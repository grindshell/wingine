//! The git repository a [`Folder`] is in, read and never changed.
//!
//! A game that works on the player's files may want what those files were: a writer's chapter on
//! another branch, or as it was three commits ago. [`Folder::repository`] finds the repository
//! the folder is in, the nearest `.git` at the folder or above it, and a [`Repository`] says which
//! branches it has ([`Repository::branches`]) and which is checked out ([`Repository::branch`]),
//! what a file in the folder held at a branch, a tag or a commit ([`Repository::read`]), and
//! which commits changed one ([`Repository::history`]).
//!
//! It only reads. Committing, switching branches and merging stay with git, and nothing here
//! writes in a repository. It reads what git keeps on disk itself and runs no program, so it
//! works where git isn't installed, and nothing a repository holds is ever run: no hook, no
//! filter, no command its settings name. A repository is someone's files, as the folder is.
//!
//! Paths are the folder's, as [`Folder::read`] takes them, and stay in it the same way. A
//! repository whose top is above the folder shows only what's under the folder: a file's path
//! there is the folder's place in the repository, then the path. Its branches and tags are all
//! of the repository's, and [`Repository::history`] of `""` is every commit that changed anything
//! in the folder.
//!
//! What's read is what git writes by default: objects on their own and in packs, branches and
//! tags as files and in `packed-refs`, a work tree linked to another's repository, and a
//! repository cloned without all its history, whose history ends where the clone's does. A
//! repository that names its objects by SHA-256, or keeps its branches in a reftable, isn't read,
//! and [`Folder::repository`] fails saying so. Nor are objects borrowed from another repository
//! (`objects/info/alternates`), which are then missing.
//!
//! Nothing is kept open between calls, since on Windows that would stop git repacking, and what's
//! kept in memory is each pack's index, by its name, and the last few histories, each good until
//! another commit is checked out. So asking again every second, as a game does that looks for
//! what changed outside it, costs reading a file or two.

use std::{
    cell::RefCell,
    cmp::Reverse,
    collections::{BTreeSet, BinaryHeap, HashMap, HashSet},
    fmt,
    fs::{self, File},
    io::{self, BufRead, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use flate2::bufread::ZlibDecoder;

use super::Folder;
use crate::{Error, Result, save};

/// The most bytes an object may hold. A repository is someone's files, read before anyone trusts
/// them, and a few bytes of one can claim to unpack to any size.
const MAX_OBJECT: u64 = 256 << 20;
/// The longest chain of deltas followed to an object. Git makes none longer than 4095.
const MAX_CHAIN: usize = 4096;
/// How many bytes of unpacked objects a call keeps, for the deltas of them it reads next.
const MAX_BASES: usize = 32 << 20;
/// How many refs one may lead through to a commit.
const MAX_SYMBOLIC: usize = 5;
/// How many tags one may lead through to a commit.
const MAX_TAGS: usize = 10;
/// How many histories are kept, to answer again without reading.
const HISTORIES: usize = 8;

/// What goes wrong reading a repository, said as what's wrong with it.
type Reading<T> = std::result::Result<T, String>;

/// The git repository a [`Folder`] is in. See the [module docs](self).
pub struct Repository {
    folder: Folder,
    /// Where its `HEAD` is: a `.git`, or a linked work tree's folder in another's.
    git: PathBuf,
    /// Where its objects and refs are: `git`, but for a linked work tree.
    common: PathBuf,
    /// The names that lead from the repository's top to the folder.
    prefix: Vec<String>,
    kept: Mutex<Kept>,
}

/// What a [`Repository`] keeps between calls.
#[derive(Default)]
struct Kept {
    /// Each pack's index, by the pack's path. A pack is named for what it holds, so its index
    /// never changes.
    indexes: HashMap<PathBuf, Arc<Index>>,
    /// The histories read last, the latest first.
    histories: Vec<History>,
}

/// A history read: of the path `names`, from the commit `head`, of at most `limit` commits.
struct History {
    head: Id,
    names: Vec<String>,
    limit: usize,
    commits: Vec<Commit>,
}

/// A commit, as [`Repository::history`] finds it.
#[derive(Clone, Debug, PartialEq)]
pub struct Commit {
    /// Its name, 40 hexadecimal digits, which [`Repository::read`] takes.
    pub id: String,
    /// The first line of its message.
    pub summary: String,
    /// Who wrote it, by name.
    pub author: String,
    /// When it was committed, in seconds since 1970 began, UTC.
    pub time: f64,
}

impl fmt::Debug for Repository {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Repository")
            .field("folder", &self.folder)
            .field("git", &self.git)
            .field("prefix", &self.prefix)
            .finish_non_exhaustive()
    }
}

impl Folder {
    /// The git repository the folder is in: the nearest at the folder or above it, or `None` if
    /// it's in none. Fails if there's one this can't read, saying why. See
    /// [`repository`](self::repository).
    pub fn repository(&self) -> Result<Option<Repository>> {
        Repository::of(self)
    }
}

impl Repository {
    fn of(folder: &Folder) -> Result<Option<Self>> {
        let mut top = folder.root.as_path();
        let git = loop {
            if let Some(git) = git_folder(top) {
                break git;
            }
            match top.parent() {
                Some(parent) => top = parent,
                None => return Ok(None),
            }
        };
        let problem = |message: String| Error::Repository {
            folder: folder.name(),
            message,
        };
        let common = match fs::read_to_string(git.join("commondir")) {
            Ok(path) => fs::canonicalize(git.join(path.trim()))
                .map_err(|err| problem(format!("the repository it's a work tree of: {err}")))?,
            Err(_) => git.clone(),
        };
        let below = folder.root.strip_prefix(top).unwrap_or(Path::new(""));
        let mut prefix = Vec::new();
        for name in below {
            match name.to_str() {
                Some(name) => prefix.push(name.to_owned()),
                None => return Err(problem("the folder's path in it isn't text".into())),
            }
        }
        if let Some(format) = unread_format(&common) {
            return Err(problem(format.into()));
        }
        Ok(Some(Self {
            folder: folder.clone(),
            git,
            common,
            prefix,
            kept: Mutex::default(),
        }))
    }

    /// The folder this is the repository of.
    pub fn folder(&self) -> &Folder {
        &self.folder
    }

    /// The branch checked out, such as `master`, or `None` with a commit checked out that's no
    /// branch's. A branch with no commit yet, as in a repository just made, is still the one
    /// checked out, though [`Repository::branches`] doesn't list it.
    pub fn branch(&self) -> Result<Option<String>> {
        let head = self.head().map_err(|message| self.problem(message))?;
        Ok(match head {
            Head::Ref(name) => name.strip_prefix("refs/heads/").map(str::to_owned),
            Head::Commit(_) => None,
        })
    }

    /// The repository's branches, in order of their names.
    pub fn branches(&self) -> Result<Vec<String>> {
        self.branch_names().map_err(|message| self.problem(message))
    }

    /// What the file at `path` in the folder held at `version`, or `None` if there was no such
    /// file there, or there's no such version. A version is a branch's name, else a tag's, a
    /// ref's whole name such as `refs/remotes/origin/master`, `HEAD` for what's checked out, or
    /// the 40 digits of a commit's id, as [`Repository::history`] gives them. Fails if `path`
    /// isn't one, or the repository can't be read.
    pub fn read(&self, version: &str, path: &str) -> Result<Option<Vec<u8>>> {
        let parts = self.folder.file_parts(path)?;
        let names = self.names(&parts);
        self.read_at(version, &names)
            .map_err(|message| self.problem(message))
    }

    /// The commits that changed the file or folder at `path`, or anything in the folder for
    /// `""`, the latest first, and at most `limit` of them, back from the commit checked out: the
    /// ones `git log` lists for a path. A merge that took one side's is left out, and only that
    /// side followed. None in a repository with no commit yet. Fails if `path` isn't one, or the
    /// repository can't be read.
    pub fn history(&self, path: &str, limit: usize) -> Result<Vec<Commit>> {
        let parts = self.folder.parts(path)?;
        let names = self.names(&parts);
        self.history_of(names, limit)
            .map_err(|message| self.problem(message))
    }

    /// An error about the repository.
    fn problem(&self, message: String) -> Error {
        Error::Repository {
            folder: self.folder.name(),
            message,
        }
    }

    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The names that lead from the repository's top to `parts` in the folder.
    fn names(&self, parts: &[&str]) -> Vec<String> {
        let parts = parts.iter().map(|part| (*part).to_owned());
        self.prefix.iter().cloned().chain(parts).collect()
    }

    /// What `HEAD` holds.
    fn head(&self) -> Reading<Head> {
        let text = fs::read(self.git.join("HEAD")).map_err(|err| format!("its HEAD: {err}"))?;
        let text = text.trim_ascii();
        if let Some(name) = text.strip_prefix(b"ref:") {
            return match std::str::from_utf8(name.trim_ascii()) {
                Ok(name) => Ok(Head::Ref(name.to_owned())),
                Err(_) => Err("its HEAD names a ref that isn't text".into()),
            };
        }
        Id::from_hex(text)
            .map(Head::Commit)
            .ok_or_else(|| "its HEAD names neither a ref nor a commit".into())
    }

    /// The commit checked out, or `None` on a branch with no commit yet.
    fn head_commit(&self) -> Reading<Option<Id>> {
        match self.head()? {
            Head::Commit(id) => Ok(Some(id)),
            Head::Ref(name) => self.resolve(&name, &self.packed_refs()?),
        }
    }

    /// The refs in `packed-refs`, by their whole names.
    fn packed_refs(&self) -> Reading<Vec<(String, Id)>> {
        let text = match fs::read(self.common.join("packed-refs")) {
            Ok(text) => text,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(format!("its packed refs: {err}")),
        };
        let mut refs = Vec::new();
        for line in text.split(|byte| *byte == b'\n') {
            let line = line.trim_ascii();
            // A comment, or what the tag on the line before leads to.
            if line.is_empty() || line[0] == b'#' || line[0] == b'^' {
                continue;
            }
            let named = line.split_at_checked(40).and_then(|(id, name)| {
                let name = std::str::from_utf8(name.trim_ascii()).ok()?;
                Some((name.to_owned(), Id::from_hex(id)?))
            });
            match named {
                Some(named) => refs.push(named),
                None => return Err("its packed refs hold a line that names no ref".into()),
            }
        }
        Ok(refs)
    }

    /// The object the ref `name`, its whole name, leads to, or `None` if there's no such ref.
    fn resolve(&self, name: &str, packed: &[(String, Id)]) -> Reading<Option<Id>> {
        let mut name = name.to_owned();
        for _ in 0..=MAX_SYMBOLIC {
            if !is_ref_name(&name) {
                return Ok(None);
            }
            let mut file = self.common.clone();
            file.extend(name.split('/'));
            // A name that's a folder of refs, such as `refs/heads`, is no ref.
            let text = match fs::read(&file) {
                Ok(text) => text,
                Err(_) if !file.is_file() => {
                    let packed = packed.iter().find(|(packed, _)| *packed == name);
                    return Ok(packed.map(|(_, id)| *id));
                }
                Err(err) => return Err(format!("its ref `{name}`: {err}")),
            };
            let text = text.trim_ascii();
            if let Some(other) = text.strip_prefix(b"ref:") {
                name = match std::str::from_utf8(other.trim_ascii()) {
                    Ok(other) => other.to_owned(),
                    Err(_) => return Err(format!("its ref `{name}` names one that isn't text")),
                };
                continue;
            }
            return match Id::from_hex(text) {
                Some(id) => Ok(Some(id)),
                None => Err(format!("its ref `{name}` names no commit")),
            };
        }
        Err(format!("its ref `{name}` leads through too many others"))
    }

    fn branch_names(&self) -> Reading<Vec<String>> {
        let mut names = BTreeSet::new();
        for (name, _) in self.packed_refs()? {
            if let Some(branch) = name.strip_prefix("refs/heads/") {
                names.insert(branch.to_owned());
            }
        }
        let heads = self.common.join("refs").join("heads");
        branch_files(&heads, "", &mut names).map_err(|err| format!("its branches: {err}"))?;
        Ok(names.into_iter().collect())
    }

    /// The object `version` names, or `None` if it names none. See [`Repository::read`].
    fn version(&self, session: &Session, version: &str) -> Reading<Option<Id>> {
        if let Some(id) = Id::from_hex(version.as_bytes()) {
            return Ok(session.object(id)?.map(|_| id));
        }
        if version == "HEAD" {
            return self.head_commit();
        }
        let packed = self.packed_refs()?;
        for kind in ["refs/heads/", "refs/tags/"] {
            if let Some(id) = self.resolve(&format!("{kind}{version}"), &packed)? {
                return Ok(Some(id));
            }
        }
        if version.starts_with("refs/") {
            return self.resolve(version, &packed);
        }
        Ok(None)
    }

    fn read_at(&self, version: &str, names: &[String]) -> Reading<Option<Vec<u8>>> {
        let session = self.session()?;
        let Some(mut id) = self.version(&session, version)? else {
            return Ok(None);
        };
        // Through the tags that lead to it, to the commit's tree.
        let mut tags = 0;
        let tree = loop {
            let object = session.wanted(id)?;
            match object.kind {
                Kind::Commit => break parse_commit(&object.data)?.tree,
                Kind::Tag if tags < MAX_TAGS => {
                    tags += 1;
                    id = tagged(&object.data)?;
                }
                _ => return Ok(None),
            }
        };
        match session.find(tree, names, 0, &mut HashMap::new())? {
            Some((id, What::File)) => Ok(Some(session.wanted(id)?.data.clone())),
            _ => Ok(None),
        }
    }

    fn history_of(&self, names: Vec<String>, limit: usize) -> Reading<Vec<Commit>> {
        let Some(head) = self.head_commit()? else {
            return Ok(Vec::new());
        };
        {
            let mut kept = self.kept();
            let histories = &mut kept.histories;
            let same = |history: &History| {
                history.head == head && history.limit == limit && history.names == names
            };
            if let Some(found) = histories.iter().position(same) {
                let history = histories.remove(found);
                let commits = history.commits.clone();
                histories.insert(0, history);
                return Ok(commits);
            }
        }
        let commits = self.session()?.history(head, &names, limit)?;
        let mut kept = self.kept();
        kept.histories.insert(
            0,
            History {
                head,
                names,
                limit,
                commits: commits.clone(),
            },
        );
        kept.histories.truncate(HISTORIES);
        Ok(commits)
    }

    /// What reads objects for one call: the packs there are now, their indexes read or kept from
    /// a call before.
    fn session(&self) -> Reading<Session> {
        let objects = self.common.join("objects");
        let folder = objects.join("pack");
        let mut paths = Vec::new();
        match fs::read_dir(&folder) {
            Ok(entries) => {
                for entry in entries {
                    let path = entry.map_err(|err| format!("its packs: {err}"))?.path();
                    if path.extension().is_some_and(|extension| extension == "idx")
                        && path.with_extension("pack").is_file()
                    {
                        paths.push(path);
                    }
                }
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(format!("its packs: {err}")),
        }
        paths.sort();
        let mut kept = self.kept();
        let mut packs = Vec::new();
        for path in paths {
            let index = match kept.indexes.get(&path) {
                Some(index) => index.clone(),
                None => Arc::new(Index::read(&path)?),
            };
            packs.push(Pack {
                file: path.with_extension("pack"),
                index: index.clone(),
                open: RefCell::new(None),
            });
            kept.indexes.insert(path, index);
        }
        kept.indexes.retain(|path, _| {
            packs
                .iter()
                .any(|pack| pack.file.with_extension("idx") == *path)
        });
        let shallow = match fs::read(self.common.join("shallow")) {
            Ok(text) => text
                .split(|byte| *byte == b'\n')
                .filter_map(|line| Id::from_hex(line.trim_ascii()))
                .collect(),
            Err(_) => HashSet::new(),
        };
        Ok(Session {
            objects,
            packs,
            shallow,
            bases: RefCell::default(),
        })
    }
}

/// The folder a repository keeps itself in, for the work tree whose top is `top`, if `top` is
/// one's: its `.git`, or what a `.git` file there names, as a linked work tree's does.
fn git_folder(top: &Path) -> Option<PathBuf> {
    let dot = top.join(".git");
    let metadata = fs::metadata(&dot).ok()?;
    let git = if metadata.is_dir() {
        dot
    } else {
        let text = fs::read_to_string(&dot).ok()?;
        let named = text.trim().strip_prefix("gitdir:")?.trim();
        fs::canonicalize(top.join(named)).ok()?
    };
    git.join("HEAD").is_file().then_some(git)
}

/// Why the repository kept in `common` isn't read, if its settings say it's kept in a way this
/// doesn't read.
fn unread_format(common: &Path) -> Option<&'static str> {
    let config = fs::read_to_string(common.join("config")).ok()?;
    let mut extensions = false;
    for line in config.lines() {
        let line = line.trim();
        if let Some(section) = line.strip_prefix('[') {
            extensions = section
                .trim_end_matches(']')
                .trim()
                .eq_ignore_ascii_case("extensions");
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let (key, value) = (key.trim().to_ascii_lowercase(), value.trim());
        if !extensions {
            continue;
        }
        if key == "objectformat" && !value.eq_ignore_ascii_case("sha1") {
            return Some("it names its objects by SHA-256, which isn't read");
        }
        if key == "refstorage" && !value.eq_ignore_ascii_case("files") {
            return Some("it keeps its branches in a reftable, which isn't read");
        }
    }
    None
}

/// Whether `name` could be a ref's whole name, by git's rules and the folder's own: nothing in it
/// leads out of the repository, or to a device.
fn is_ref_name(name: &str) -> bool {
    let part = |part: &str| {
        !part.is_empty()
            && !part.starts_with('.')
            && !part.ends_with('.')
            && !part.ends_with(".lock")
            && !part.contains("..")
            && !part.contains("@{")
            && !part.chars().any(|c| {
                c.is_control() || matches!(c, ' ' | '~' | '^' | ':' | '?' | '*' | '[' | '\\')
            })
            && !save::is_device(part)
    };
    name.split('/').all(part)
}

/// Adds the branches kept as files in `folder`, and in the folders in it, to `names`, each after
/// `prefix`.
fn branch_files(folder: &Path, prefix: &str, names: &mut BTreeSet<String>) -> io::Result<()> {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err),
    };
    for entry in entries {
        let entry = entry?;
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        let name = format!("{prefix}{name}");
        if !is_ref_name(&name) {
            continue;
        }
        if entry.file_type()?.is_dir() {
            branch_files(&entry.path(), &format!("{name}/"), names)?;
        } else {
            names.insert(name);
        }
    }
    Ok(())
}

/// What `HEAD` holds: a ref's whole name, or a commit with none checked out.
enum Head {
    Ref(String),
    Commit(Id),
}

/// An object's name: the SHA-1 of what it holds.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct Id([u8; 20]);

impl Id {
    /// The id `text` is, if it's 40 hexadecimal digits.
    fn from_hex(text: &[u8]) -> Option<Self> {
        if text.len() != 40 {
            return None;
        }
        let digit = |byte: u8| char::from(byte).to_digit(16);
        let mut id = [0; 20];
        for (byte, pair) in id.iter_mut().zip(text.as_chunks::<2>().0) {
            *byte = (digit(pair[0])? * 16 + digit(pair[1])?) as u8;
        }
        Some(Self(id))
    }

    fn hex(self) -> String {
        self.0.iter().map(|byte| format!("{byte:02x}")).collect()
    }
}

impl fmt::Debug for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.hex())
    }
}

/// What an object is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Commit,
    Tree,
    Blob,
    Tag,
}

/// An object, unpacked.
struct Object {
    kind: Kind,
    data: Vec<u8>,
}

/// What a name in a tree is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum What {
    File,
    Folder,
    /// A link, or another repository's commit.
    Other,
}

/// A commit, as it's kept.
struct Parsed {
    tree: Id,
    parents: Vec<Id>,
    author: String,
    time: i64,
    summary: String,
}

/// A pack's index, version 2: its objects' ids in order, and where each is in the pack.
struct Index {
    data: Vec<u8>,
    count: usize,
}

/// Where an index's count of ids by their first byte begins, and each of its tables after it.
const FANOUT: usize = 8;
const IDS: usize = FANOUT + 256 * 4;

impl Index {
    fn read(path: &Path) -> Reading<Self> {
        let data = fs::read(path).map_err(|err| format!("a pack's index: {err}"))?;
        if data.get(..8) != Some(&[0xff, b't', b'O', b'c', 0, 0, 0, 2]) {
            return Err("a pack's index isn't of version 2, which is all that's read".into());
        }
        let mut index = Self { data, count: 0 };
        index.count = index.word(FANOUT + 255 * 4)? as usize;
        // Each object's id, checksum and place, then the pack's checksum and the index's.
        let least = IDS as u64 + index.count as u64 * 28 + 40;
        if (index.data.len() as u64) < least {
            return Err("a pack's index is cut short".into());
        }
        Ok(index)
    }

    /// The four bytes at `at`, as a number.
    fn word(&self, at: usize) -> Reading<u32> {
        let bytes = self.data.get(at..at + 4);
        let bytes = bytes.ok_or("a pack's index is cut short")?;
        Ok(u32::from_be_bytes(bytes.try_into().expect("four bytes")))
    }

    /// Where the object `id` begins in the pack, or `None` if the pack hasn't got it.
    fn place(&self, id: Id) -> Reading<Option<u64>> {
        let first = usize::from(id.0[0]);
        let mut low = match first {
            0 => 0,
            first => self.word(FANOUT + (first - 1) * 4)? as usize,
        };
        let mut high = self.word(FANOUT + first * 4)? as usize;
        if low > high || high > self.count {
            return Err("a pack's index is out of order".into());
        }
        while low < high {
            let middle = low + (high - low) / 2;
            let at = IDS + middle * 20;
            match self.data[at..at + 20].cmp(&id.0) {
                std::cmp::Ordering::Less => low = middle + 1,
                std::cmp::Ordering::Greater => high = middle,
                std::cmp::Ordering::Equal => return self.offset(middle).map(Some),
            }
        }
        Ok(None)
    }

    /// Where the object at `position` among the ids begins in the pack.
    fn offset(&self, position: usize) -> Reading<u64> {
        let offsets = IDS + self.count * 24;
        let offset = self.word(offsets + position * 4)?;
        if offset & 0x8000_0000 == 0 {
            return Ok(u64::from(offset));
        }
        // Past 2 GiB, it's in a table of its own after the rest.
        let at = offsets + self.count * 4 + (offset & 0x7fff_ffff) as usize * 8;
        let bytes = self.data.get(at..at + 8);
        let bytes = bytes.ok_or("a pack's index is cut short")?;
        Ok(u64::from_be_bytes(bytes.try_into().expect("eight bytes")))
    }
}

/// A pack, and its file once a call has read from it.
struct Pack {
    file: PathBuf,
    index: Arc<Index>,
    open: RefCell<Option<File>>,
}

/// What's at a place in a pack: an object whole, or what changes another into it, which is
/// earlier in the pack or named.
enum Packed {
    Whole(Object),
    After(u64, Vec<u8>),
    Of(Id, Vec<u8>),
}

/// Objects unpacked from packs by where they are, a pack and a place in it, kept while a call
/// reads, since the objects a history reads one after another are mostly changes to each other.
#[derive(Default)]
struct Bases {
    objects: HashMap<(usize, u64), Rc<Object>>,
    bytes: usize,
}

/// What reads a repository's objects for one call.
struct Session {
    objects: PathBuf,
    packs: Vec<Pack>,
    /// The commits a clone without all its history ends at, whose parents it hasn't got.
    shallow: HashSet<Id>,
    bases: RefCell<Bases>,
}

impl Session {
    /// The object `id`, or `None` if the repository hasn't got it.
    fn object(&self, id: Id) -> Reading<Option<Rc<Object>>> {
        match self.place(id)? {
            Some((pack, offset)) => self.packed(pack, offset).map(Some),
            None => Ok(self.loose(id)?.map(Rc::new)),
        }
    }

    /// The object `id`, which something in the repository names.
    fn wanted(&self, id: Id) -> Reading<Rc<Object>> {
        self.object(id)?
            .ok_or_else(|| format!("it hasn't got the object {}, which it names", id.hex()))
    }

    /// The pack `id` is in, and where.
    fn place(&self, id: Id) -> Reading<Option<(usize, u64)>> {
        for (pack, held) in self.packs.iter().enumerate() {
            if let Some(offset) = held.index.place(id)? {
                return Ok(Some((pack, offset)));
            }
        }
        Ok(None)
    }

    /// The object `id` as a file of its own, if it is one.
    fn loose(&self, id: Id) -> Reading<Option<Object>> {
        let hex = id.hex();
        let file = match File::open(self.objects.join(&hex[..2]).join(&hex[2..])) {
            Ok(file) => file,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(err) => return Err(format!("its object {hex}: {err}")),
        };
        let corrupt = || format!("its object {hex} isn't one");
        // What it is and how long, then a zero, then what it holds.
        let mut data = Vec::new();
        ZlibDecoder::new(BufReader::new(file))
            .take(MAX_OBJECT + 32)
            .read_to_end(&mut data)
            .map_err(|_| corrupt())?;
        let end = data
            .iter()
            .position(|byte| *byte == 0)
            .ok_or_else(corrupt)?;
        let header = std::str::from_utf8(&data[..end]).map_err(|_| corrupt())?;
        let (kind, size) = header.split_once(' ').ok_or_else(corrupt)?;
        let kind = match kind {
            "commit" => Kind::Commit,
            "tree" => Kind::Tree,
            "blob" => Kind::Blob,
            "tag" => Kind::Tag,
            _ => return Err(corrupt()),
        };
        let size: u64 = size.parse().map_err(|_| corrupt())?;
        if size > MAX_OBJECT {
            return Err(format!("its object {hex} is larger than is read"));
        }
        data.drain(..=end);
        if data.len() as u64 != size {
            return Err(corrupt());
        }
        Ok(Some(Object { kind, data }))
    }

    /// The object at `offset` in the pack `pack`, made of the changes that lead to it.
    fn packed(&self, pack: usize, offset: u64) -> Reading<Rc<Object>> {
        // Each change on the way, with where what it makes is.
        let mut changes = Vec::new();
        let (mut pack, mut offset) = (pack, offset);
        let mut object = loop {
            if let Some(kept) = self.bases.borrow().objects.get(&(pack, offset)) {
                break kept.clone();
            }
            if changes.len() >= MAX_CHAIN {
                return Err("a pack changes an object more times over than is read".into());
            }
            match self.entry(pack, offset)? {
                Packed::Whole(object) => {
                    let object = Rc::new(object);
                    self.keep(pack, offset, &object);
                    break object;
                }
                Packed::After(base, delta) => {
                    changes.push((pack, offset, delta));
                    offset = base;
                }
                Packed::Of(id, delta) => {
                    changes.push((pack, offset, delta));
                    match self.place(id)? {
                        Some(place) => (pack, offset) = place,
                        None => {
                            break Rc::new(self.loose(id)?.ok_or_else(|| {
                                format!("it hasn't got the object {}, which it names", id.hex())
                            })?);
                        }
                    }
                }
            }
        };
        while let Some((pack, offset, delta)) = changes.pop() {
            object = Rc::new(Object {
                kind: object.kind,
                data: apply(&object.data, &delta)?,
            });
            self.keep(pack, offset, &object);
        }
        Ok(object)
    }

    /// Keeps `object`, unpacked from `offset` in the pack `pack`, for what changes it.
    fn keep(&self, pack: usize, offset: u64, object: &Rc<Object>) {
        let mut bases = self.bases.borrow_mut();
        if bases.bytes + object.data.len() > MAX_BASES {
            bases.objects.clear();
            bases.bytes = 0;
        }
        if object.data.len() <= MAX_BASES {
            bases.bytes += object.data.len();
            bases.objects.insert((pack, offset), object.clone());
        }
    }

    /// What's at `offset` in the pack `pack`.
    fn entry(&self, pack: usize, offset: u64) -> Reading<Packed> {
        let held = &self.packs[pack];
        let mut open = held.open.borrow_mut();
        if open.is_none() {
            *open = Some(File::open(&held.file).map_err(|err| format!("a pack: {err}"))?);
        }
        let file = open.as_mut().expect("it's open");
        let cut = |_| String::from("a pack is cut short");
        file.seek(SeekFrom::Start(offset)).map_err(cut)?;
        let mut pack = BufReader::new(&*file);
        let mut byte = || -> Reading<u8> {
            let mut byte = [0];
            pack.read_exact(&mut byte).map_err(cut)?;
            Ok(byte[0])
        };
        // What it is, and how long unpacked: four bits, then seven a byte while the top one's set.
        let mut first = byte()?;
        let kind = (first >> 4) & 7;
        let mut size = u64::from(first & 15);
        let mut shift = 4;
        while first & 0x80 != 0 {
            first = byte()?;
            if shift > 57 {
                return Err("a pack holds an object larger than is read".into());
            }
            size |= u64::from(first & 0x7f) << shift;
            shift += 7;
        }
        let kind = match kind {
            1 => Kind::Commit,
            2 => Kind::Tree,
            3 => Kind::Blob,
            4 => Kind::Tag,
            6 => {
                // How far back what it changes is, seven bits a byte, each byte more adding one.
                let mut next = byte()?;
                let mut back = u64::from(next & 0x7f);
                while next & 0x80 != 0 {
                    next = byte()?;
                    back = back
                        .checked_add(1)
                        .filter(|back| *back < 1 << 56)
                        .ok_or("a pack names an object outside it")?;
                    back = (back << 7) | u64::from(next & 0x7f);
                }
                let base = offset
                    .checked_sub(back)
                    .filter(|base| *base < offset)
                    .ok_or("a pack names an object outside it")?;
                return Ok(Packed::After(base, inflate(&mut pack, size)?));
            }
            7 => {
                let mut id = [0; 20];
                pack.read_exact(&mut id).map_err(cut)?;
                return Ok(Packed::Of(Id(id), inflate(&mut pack, size)?));
            }
            _ => return Err("a pack holds what's no object".into()),
        };
        let data = inflate(&mut pack, size)?;
        Ok(Packed::Whole(Object { kind, data }))
    }

    /// The tree `id`.
    fn tree(&self, id: Id) -> Reading<Rc<Object>> {
        let object = self.wanted(id)?;
        match object.kind {
            Kind::Tree => Ok(object),
            _ => Err(format!(
                "its object {} isn't the tree it's named as",
                id.hex()
            )),
        }
    }

    /// The commit `id`.
    fn commit(&self, id: Id) -> Reading<Parsed> {
        let object = self.wanted(id)?;
        match object.kind {
            Kind::Commit => parse_commit(&object.data),
            _ => Err(format!(
                "its object {} isn't the commit it's named as",
                id.hex()
            )),
        }
    }

    /// What `names`, from the one at `depth` on, lead to in the tree `tree`: the tree itself with
    /// none left. `found` remembers each tree's answer at each depth, since most commits leave
    /// most trees as they were.
    fn find(
        &self,
        tree: Id,
        names: &[String],
        depth: usize,
        found: &mut HashMap<(Id, usize), Option<(Id, What)>>,
    ) -> Reading<Option<(Id, What)>> {
        let Some(name) = names.get(depth) else {
            return Ok(Some((tree, What::Folder)));
        };
        if let Some(answer) = found.get(&(tree, depth)) {
            return Ok(*answer);
        }
        let answer = match tree_entry(&self.tree(tree)?.data, name.as_bytes())? {
            Some((id, What::Folder)) => self.find(id, names, depth + 1, found)?,
            Some(entry) if depth + 1 == names.len() => Some(entry),
            _ => None,
        };
        found.insert((tree, depth), answer);
        Ok(answer)
    }

    /// The commits that changed what `names` lead to, back from `head`. See
    /// [`Repository::history`].
    fn history(&self, head: Id, names: &[String], limit: usize) -> Reading<Vec<Commit>> {
        let mut commits: HashMap<Id, Rc<Parsed>> = HashMap::new();
        let mut commit = |id: Id| -> Reading<Rc<Parsed>> {
            if let Some(commit) = commits.get(&id) {
                return Ok(commit.clone());
            }
            let commit = Rc::new(self.commit(id)?);
            commits.insert(id, commit.clone());
            Ok(commit)
        };
        let mut found = HashMap::new();
        let mut at = |tree: Id| self.find(tree, names, 0, &mut found);
        // The commits to look at, the latest first, and of those as late, the first reached.
        let mut waiting = BinaryHeap::new();
        let mut reached = HashSet::new();
        let mut history = Vec::new();
        if limit > 0 {
            waiting.push((commit(head)?.time, Reverse(0), head));
            reached.insert(head);
        }
        while let Some((_, _, id)) = waiting.pop() {
            let this = commit(id)?;
            let here = at(this.tree)?;
            let parents: &[Id] = if self.shallow.contains(&id) {
                &[]
            } else {
                &this.parents
            };
            // A commit that left it as one of its parents had it didn't change it, and what did
            // is on that parent's side.
            let mut same = None;
            for parent in parents {
                if at(commit(*parent)?.tree)? == here {
                    same = Some(*parent);
                    break;
                }
            }
            let follow = match same {
                Some(parent) => vec![parent],
                None => {
                    // The first commit of all changed it only if it has it.
                    if here.is_some() || !parents.is_empty() {
                        history.push(Commit {
                            id: id.hex(),
                            summary: this.summary.clone(),
                            author: this.author.clone(),
                            time: this.time as f64,
                        });
                        if history.len() >= limit {
                            break;
                        }
                    }
                    parents.to_vec()
                }
            };
            for parent in follow {
                if reached.insert(parent) {
                    waiting.push((commit(parent)?.time, Reverse(reached.len()), parent));
                }
            }
        }
        Ok(history)
    }
}

/// Unpacks what's next in `pack`, which is `size` bytes unpacked.
fn inflate(pack: &mut impl BufRead, size: u64) -> Reading<Vec<u8>> {
    if size > MAX_OBJECT {
        return Err("a pack holds an object larger than is read".into());
    }
    // No room is made for more than is there, whatever the size claimed.
    let mut data = Vec::with_capacity(size.min(1 << 16) as usize);
    let read = ZlibDecoder::new(pack).take(size + 1).read_to_end(&mut data);
    if read.is_err() || data.len() as u64 != size {
        return Err("a pack holds an object that doesn't unpack".into());
    }
    Ok(data)
}

/// The bytes of a delta not yet read.
struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn next(&mut self) -> Option<u8> {
        let (first, rest) = self.0.split_first()?;
        self.0 = rest;
        Some(*first)
    }

    /// The next `count` bytes.
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(taken)
    }

    /// A size, seven bits a byte, the lowest first, while the top one's set.
    fn size(&mut self) -> Option<u64> {
        let (mut size, mut shift) = (0_u64, 0);
        loop {
            let next = self.next()?;
            if shift > 56 {
                return None;
            }
            size |= u64::from(next & 0x7f) << shift;
            shift += 7;
            if next & 0x80 == 0 {
                return Some(size);
            }
        }
    }
}

/// What `delta` makes of `base`: copies of runs of it, and bytes of the delta's own between them.
fn apply(base: &[u8], delta: &[u8]) -> Reading<Vec<u8>> {
    let corrupt = || String::from("a pack holds a change to an object that doesn't apply");
    let mut delta = Bytes(delta);
    if delta.size() != Some(base.len() as u64) {
        return Err(corrupt());
    }
    let size = delta.size().ok_or_else(corrupt)?;
    if size > MAX_OBJECT {
        return Err("a pack holds an object larger than is read".into());
    }
    let size = size as usize;
    let mut made = Vec::with_capacity(size.min(1 << 16));
    while let Some(op) = delta.next() {
        let run = if op & 0x80 != 0 {
            // A copy: where from in the base and how much, each a byte for each bit set.
            let (mut from, mut length) = (0_usize, 0_usize);
            for bit in 0..4 {
                if op & (1 << bit) != 0 {
                    from |= usize::from(delta.next().ok_or_else(corrupt)?) << (8 * bit);
                }
            }
            for bit in 0..3 {
                if op & (0x10 << bit) != 0 {
                    length |= usize::from(delta.next().ok_or_else(corrupt)?) << (8 * bit);
                }
            }
            if length == 0 {
                length = 0x10000;
            }
            base.get(from..from.saturating_add(length))
        } else {
            // Bytes of the delta's own, as many as the op says, which is never none.
            delta.take(usize::from(op)).filter(|run| !run.is_empty())
        };
        let run = run.ok_or_else(corrupt)?;
        if made.len() + run.len() > size {
            return Err(corrupt());
        }
        made.extend_from_slice(run);
    }
    if made.len() != size {
        return Err(corrupt());
    }
    Ok(made)
}

/// The lines before a commit's or a tag's message, and the message.
fn headers(data: &[u8]) -> (impl Iterator<Item = &[u8]>, &[u8]) {
    let end = data.windows(2).position(|pair| pair == b"\n\n");
    let (headers, message) = match end {
        Some(end) => (&data[..end], &data[end + 2..]),
        None => (data, &[][..]),
    };
    (headers.split(|byte| *byte == b'\n'), message)
}

fn parse_commit(data: &[u8]) -> Reading<Parsed> {
    let (lines, message) = headers(data);
    let mut tree = None;
    let mut parents = Vec::new();
    let mut author = String::new();
    let mut time = 0;
    for line in lines {
        if let Some(id) = line.strip_prefix(b"tree ") {
            tree = Id::from_hex(id);
        } else if let Some(id) = line.strip_prefix(b"parent ") {
            parents.push(Id::from_hex(id).ok_or("a commit names a parent that's no commit")?);
        } else if let Some(who) = line.strip_prefix(b"author ") {
            // A name, an address in `<>`, and when.
            let name = who
                .iter()
                .position(|byte| *byte == b'<')
                .unwrap_or(who.len());
            author = String::from_utf8_lossy(who[..name].trim_ascii()).into_owned();
        } else if let Some(who) = line.strip_prefix(b"committer ") {
            let after = who
                .iter()
                .rposition(|byte| *byte == b'>')
                .map_or(0, |at| at + 1);
            time = std::str::from_utf8(&who[after..])
                .ok()
                .and_then(|when| when.split_whitespace().next()?.parse().ok())
                .unwrap_or(0);
        }
    }
    let summary = message
        .split(|byte| *byte == b'\n')
        .map(<[u8]>::trim_ascii)
        .find(|line| !line.is_empty())
        .unwrap_or_default();
    Ok(Parsed {
        tree: tree.ok_or("a commit names no tree")?,
        parents,
        author,
        time,
        summary: String::from_utf8_lossy(summary).into_owned(),
    })
}

/// The object the tag kept as `data` is of.
fn tagged(data: &[u8]) -> Reading<Id> {
    let (mut lines, _) = headers(data);
    lines
        .find_map(|line| Id::from_hex(line.strip_prefix(b"object ")?))
        .ok_or_else(|| "a tag names no object".into())
}

/// What `name` is in the tree kept as `data`, if it's in it. Each entry is how it's kept, in
/// octal, a space, its name, a zero, and its id's twenty bytes.
fn tree_entry(data: &[u8], name: &[u8]) -> Reading<Option<(Id, What)>> {
    let corrupt = || String::from("a tree isn't one");
    let mut rest = data;
    while !rest.is_empty() {
        let space = rest.iter().position(|byte| *byte == b' ');
        let space = space.ok_or_else(corrupt)?;
        let end = rest[space..].iter().position(|byte| *byte == 0);
        let end = space + end.ok_or_else(corrupt)?;
        let id = rest.get(end + 1..end + 21).ok_or_else(corrupt)?;
        if &rest[space + 1..end] == name {
            let what = match &rest[..space] {
                b"40000" | b"040000" => What::Folder,
                mode if mode.starts_with(b"100") => What::File,
                _ => What::Other,
            };
            return Ok(Some((Id(id.try_into().expect("twenty bytes")), what)));
        }
        rest = &rest[end + 21..];
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use flate2::{Compression, write::ZlibEncoder};

    use super::*;
    use crate::{folders::copy_folder, save::TemporaryFolder};

    /// The repository the tests read, as git wrote it: `tests/repositories/novel.sh` makes it,
    /// and says what's in it.
    const NOVEL: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/repositories/novel/git");

    /// A copy of the novel's repository, as the `.git` of a folder `novel`, and the temporary
    /// folder it's in. Its work tree has only the folders `chapters` and `research`, empty.
    fn novel() -> (Folder, TemporaryFolder) {
        let temporary = TemporaryFolder::named("repository");
        let top = temporary.path().join("novel");
        copy_folder(Path::new(NOVEL), &top.join(".git")).unwrap();
        fs::create_dir_all(top.join("chapters")).unwrap();
        fs::create_dir_all(top.join("research")).unwrap();
        (Folder::at(&top).unwrap(), temporary)
    }

    fn repository(folder: &Folder) -> Repository {
        folder.repository().unwrap().expect("it's in a repository")
    }

    fn text(repository: &Repository, version: &str, path: &str) -> Option<String> {
        let contents = repository.read(version, path).unwrap()?;
        Some(String::from_utf8(contents).unwrap())
    }

    fn summaries(history: &[Commit]) -> Vec<&str> {
        history
            .iter()
            .map(|commit| commit.summary.as_str())
            .collect()
    }

    /// The git folder of `folder`'s repository.
    fn git(folder: &Folder) -> PathBuf {
        folder.path().join(".git")
    }

    const ARRIVAL: &str = "chapters/01-arrival.md";
    const INN: &str = "chapters/02-the-inn.md";
    const INNS: &str = "research/inns.md";

    #[test]
    fn a_folder_in_no_repository_has_none() {
        let temporary = TemporaryFolder::named("repository");
        fs::create_dir_all(temporary.path().join("plain/.git")).unwrap();
        let folder = Folder::at(temporary.path().join("plain")).unwrap();
        // Unless the test runs in a checkout under the system's temporary folder, which it won't.
        assert!(folder.repository().unwrap().is_none());
    }

    #[test]
    fn branches_are_listed_and_the_one_checked_out_named() {
        let (folder, _temporary) = novel();
        let repository = repository(&folder);
        assert_eq!(repository.branch().unwrap().as_deref(), Some("master"));
        assert_eq!(
            repository.branches().unwrap(),
            ["master", "notes/harbor", "second-draft"]
        );

        // A commit checked out that's no branch's.
        let first = repository.history("", 10).unwrap().pop().unwrap();
        fs::write(git(&folder).join("HEAD"), format!("{}\n", first.id)).unwrap();
        assert_eq!(repository.branch().unwrap(), None);
        assert_eq!(
            summaries(&repository.history("", 10).unwrap()),
            ["Begin the novel"]
        );

        // A branch with no commit yet, as a new repository's.
        fs::write(git(&folder).join("HEAD"), "ref: refs/heads/unborn\n").unwrap();
        assert_eq!(repository.branch().unwrap().as_deref(), Some("unborn"));
        assert!(repository.history("", 10).unwrap().is_empty());
        assert_eq!(repository.read("HEAD", ARRIVAL).unwrap(), None);
        assert_eq!(repository.branches().unwrap().len(), 3);
    }

    #[test]
    fn files_are_read_as_they_were_at_a_branch_a_tag_or_a_commit() {
        let (folder, _temporary) = novel();
        let repository = repository(&folder);
        let at = |version: &str, path: &str| text(&repository, version, path);
        // Packed, as a change to another; and on its own, written since.
        let master = at("master", ARRIVAL).unwrap();
        assert!(master.contains("by the harbor road"), "{master}");
        assert!(master.starts_with("# Arrival\n\n"), "{master}");
        let second = at("second-draft", ARRIVAL).unwrap();
        assert!(second.contains("The lamps were lit"), "{second}");
        assert!(at("master", INN).unwrap().contains("Marrow"));
        assert_eq!(at("HEAD", ARRIVAL), at("master", ARRIVAL));
        assert_eq!(at("refs/heads/second-draft", ARRIVAL).unwrap(), second);
        assert!(at("notes/harbor", INNS).unwrap().contains("a berth"));

        // Tags: one with a message of its own, and one that's only a name.
        let tagged = at("v1", INN).unwrap();
        assert!(!tagged.contains("Marrow"), "{tagged}");
        assert_eq!(at("refs/tags/v1", INN).unwrap(), tagged);
        assert_eq!(at("start", INN), None, "the inn came later");
        assert!(!at("start", ARRIVAL).unwrap().contains("harbor road"));

        // Commits, by the ids their history gives.
        let history = repository.history(ARRIVAL, 10).unwrap();
        assert_eq!(at(&history[0].id, ARRIVAL).unwrap(), master);
        assert_eq!(at(&history[1].id, ARRIVAL), at("start", ARRIVAL));

        // No such version, no such file, and a folder, which is no file.
        assert_eq!(at("third-draft", ARRIVAL), None);
        assert_eq!(at(&"0".repeat(40), ARRIVAL), None);
        assert_eq!(at(&history[0].id[..12], ARRIVAL), None, "ids are whole");
        assert_eq!(at("master", "chapters/03-missing.md"), None);
        assert_eq!(at("master", "chapters"), None);
        assert_eq!(at("master", "chapters/01-arrival.md/deeper"), None);
        for version in [
            "../HEAD",
            "refs/../HEAD",
            "master.lock",
            "a b",
            "con",
            "",
            "/",
        ] {
            assert_eq!(at(version, ARRIVAL), None, "{version:?}");
        }
    }

    #[test]
    fn paths_are_the_folders_and_stay_in_it() {
        let (folder, _temporary) = novel();
        let chapters = Folder::at(folder.path().join("chapters")).unwrap();
        let repository = repository(&chapters);
        assert_eq!(repository.folder(), &chapters);
        assert!(text(&repository, "master", "01-arrival.md").is_some());
        assert_eq!(text(&repository, "master", ARRIVAL), None);
        assert_eq!(text(&repository, "master", "inns.md"), None);
        for path in ["../research/inns.md", "", "/01-arrival.md", "a\\b"] {
            let err = repository.read("master", path).unwrap_err().to_string();
            assert!(err.contains("folder `chapters`"), "{path:?}: {err}");
        }
        assert!(repository.history("../research", 5).is_err());
        // Its history is of what's in it: not the research, nor the merge that brought it in.
        assert_eq!(
            summaries(&repository.history("", 10).unwrap()),
            [
                "Name the innkeeper",
                "Add the inn",
                "Arrive by the harbor road",
                "Begin the novel"
            ]
        );
        assert_eq!(repository.branches().unwrap().len(), 3);
    }

    #[test]
    fn history_is_the_commits_that_changed_a_path() {
        let (folder, _temporary) = novel();
        let repository = repository(&folder);
        let of = |path: &str| repository.history(path, 10).unwrap();
        let arrival = of(ARRIVAL);
        assert_eq!(
            summaries(&arrival),
            ["Arrive by the harbor road", "Begin the novel"]
        );
        assert_eq!(arrival[0].author, "A Writer");
        assert_eq!(arrival[0].time, 1_700_086_400.0);
        assert_eq!(arrival[1].time, 1_700_000_000.0);
        assert_eq!(arrival[0].id.len(), 40);
        assert_eq!(summaries(&of(INN)), ["Name the innkeeper", "Add the inn"]);
        // The merge took the notes' side, so it changed nothing, and the notes' side is followed.
        assert_eq!(
            summaries(&of(INNS)),
            ["Note what harbors charge", "Begin the novel"]
        );
        assert_eq!(
            summaries(&of("")),
            [
                "Merge the harbor notes",
                "Name the innkeeper",
                "Note what harbors charge",
                "Add the inn",
                "Arrive by the harbor road",
                "Begin the novel"
            ]
        );
        assert_eq!(summaries(&of("chapters")).len(), 4);
        assert!(of("chapters/03-missing.md").is_empty());
        assert_eq!(
            summaries(&repository.history("", 2).unwrap()),
            ["Merge the harbor notes", "Name the innkeeper"]
        );
        assert!(repository.history("", 0).unwrap().is_empty());

        // From the branch checked out, which another's commits aren't on.
        fs::write(git(&folder).join("HEAD"), "ref: refs/heads/second-draft\n").unwrap();
        assert_eq!(
            summaries(&of(ARRIVAL)),
            [
                "Light the lamps",
                "Arrive at night instead",
                "Arrive by the harbor road",
                "Begin the novel"
            ]
        );
        // And asked again, it's answered as it was.
        assert_eq!(of(ARRIVAL), of(ARRIVAL));
    }

    #[test]
    fn a_work_tree_linked_to_a_repository_reads_it() {
        let (folder, temporary) = novel();
        let linked = git(&folder).join("worktrees/linked");
        fs::create_dir_all(&linked).unwrap();
        fs::write(linked.join("HEAD"), "ref: refs/heads/second-draft\n").unwrap();
        fs::write(linked.join("commondir"), "../..\n").unwrap();
        let tree = temporary.path().join("linked");
        fs::create_dir_all(&tree).unwrap();
        fs::write(tree.join(".git"), format!("gitdir: {}\n", linked.display())).unwrap();

        let repository = repository(&Folder::at(&tree).unwrap());
        assert_eq!(
            repository.branch().unwrap().as_deref(),
            Some("second-draft")
        );
        assert_eq!(repository.branches().unwrap().len(), 3);
        assert_eq!(repository.history(ARRIVAL, 10).unwrap().len(), 4);
        assert!(text(&repository, "master", INN).is_some());
    }

    #[test]
    fn a_clone_without_all_its_history_ends_where_it_does() {
        let (folder, _temporary) = novel();
        let repository = repository(&folder);
        let history = repository.history(ARRIVAL, 10).unwrap();
        fs::write(git(&folder).join("shallow"), format!("{}\n", history[0].id)).unwrap();
        // A history kept is as it was: the commit checked out hasn't changed.
        assert_eq!(repository.history(ARRIVAL, 10).unwrap().len(), 2);
        let again = self::repository(&folder);
        assert_eq!(
            summaries(&again.history(ARRIVAL, 10).unwrap()),
            ["Arrive by the harbor road"]
        );
    }

    #[test]
    fn a_repository_kept_another_way_says_so() {
        let (folder, _temporary) = novel();
        let config = git(&folder).join("config");
        let settings = fs::read_to_string(&config).unwrap();
        for (extension, expected) in [
            ("objectFormat = sha256", "SHA-256"),
            ("refStorage = reftable", "reftable"),
        ] {
            fs::write(&config, format!("{settings}[extensions]\n\t{extension}\n")).unwrap();
            let err = folder.repository().unwrap_err().to_string();
            assert!(
                err.contains("the repository folder `novel` is in") && err.contains(expected),
                "{err}"
            );
        }
        fs::write(
            &config,
            format!("{settings}[extensions]\n\tobjectFormat = sha1\n"),
        )
        .unwrap();
        assert!(folder.repository().unwrap().is_some());
    }

    #[test]
    fn what_isnt_a_repositorys_is_an_error_and_never_a_panic() {
        let (folder, _temporary) = novel();
        let objects = git(&folder).join("objects");
        let packs: Vec<PathBuf> = fs::read_dir(objects.join("pack"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| {
                path.extension()
                    .is_some_and(|extension| extension == "pack")
            })
            .collect();
        assert_eq!(
            packs.len(),
            2,
            "one of named changes, one of changes by place"
        );

        // Packs cut short, wherever: every read fails or finds what was there.
        let whole: Vec<Vec<u8>> = packs.iter().map(|pack| fs::read(pack).unwrap()).collect();
        for cut in [600, 200, 40, 12] {
            for (pack, whole) in packs.iter().zip(&whole) {
                fs::write(pack, &whole[..cut.min(whole.len())]).unwrap();
            }
            let repository = repository(&folder);
            let _ = repository.history("", 10);
            for path in [ARRIVAL, INN, INNS] {
                let _ = repository.history(path, 10);
                for version in ["master", "second-draft", "v1", "start"] {
                    let _ = repository.read(version, path);
                }
            }
        }
        let err = repository(&folder).history("", 10).unwrap_err().to_string();
        assert!(err.contains("the repository folder `novel` is in"), "{err}");

        // Bytes of a pack changed, one at a time.
        for (pack, whole) in packs.iter().zip(&whole) {
            for at in (12..whole.len()).step_by(7) {
                let mut changed = whole.clone();
                changed[at] ^= 0x55;
                fs::write(pack, changed).unwrap();
                let repository = repository(&folder);
                let _ = repository.history("", 10);
                let _ = repository.read("second-draft", ARRIVAL);
            }
            fs::write(pack, whole).unwrap();
        }
        assert_eq!(repository(&folder).history("", 10).unwrap().len(), 6);

        // An index that's no index, and one cut short.
        let index = packs[0].with_extension("idx");
        let indexed = fs::read(&index).unwrap();
        fs::write(&index, &indexed[..1000]).unwrap();
        let err = repository(&folder).history("", 10).unwrap_err().to_string();
        assert!(err.contains("cut short"), "{err}");
        fs::write(&index, b"not an index").unwrap();
        let err = repository(&folder).history("", 10).unwrap_err().to_string();
        assert!(err.contains("version 2"), "{err}");
        fs::write(&index, indexed).unwrap();

        // Refs that name nothing.
        let master = git(&folder).join("refs/heads/master");
        let named = fs::read_to_string(&master).unwrap();
        fs::write(&master, "ref: refs/heads/master\n").unwrap();
        let err = repository(&folder).history("", 10).unwrap_err().to_string();
        assert!(err.contains("too many others"), "{err}");
        fs::write(&master, "nothing\n").unwrap();
        assert!(repository(&folder).history("", 10).is_err());
        fs::write(&master, format!("{}\n", "1".repeat(40))).unwrap();
        let err = repository(&folder).history("", 10).unwrap_err().to_string();
        assert!(err.contains("hasn't got the object 1111"), "{err}");
        fs::write(&master, named).unwrap();
        fs::write(git(&folder).join("HEAD"), "who knows\n").unwrap();
        assert!(repository(&folder).branch().is_err());
    }

    /// `data` as git keeps an object on its own.
    fn deflated(kind: &str, data: &[u8]) -> Vec<u8> {
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        write!(encoder, "{kind} {}\0", data.len()).unwrap();
        encoder.write_all(data).unwrap();
        encoder.finish().unwrap()
    }

    #[test]
    fn objects_on_their_own_are_checked_as_they_unpack() {
        let (folder, _temporary) = novel();
        let objects = git(&folder).join("objects");
        let session = repository(&folder).session().unwrap();
        let id = Id([0xab; 20]);
        let file = objects.join("ab").join("ab".repeat(19));
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        assert!(session.object(id).unwrap().is_none());

        fs::write(&file, deflated("blob", b"A chapter.\n")).unwrap();
        let object = session.object(id).unwrap().unwrap();
        assert!(object.kind == Kind::Blob && object.data == b"A chapter.\n");

        let mut wrong_size = ZlibEncoder::new(Vec::new(), Compression::default());
        wrong_size.write_all(b"blob 400\0short").unwrap();
        for contents in [
            b"not deflated".to_vec(),
            deflated("sock", b""),
            wrong_size.finish().unwrap(),
            Vec::new(),
        ] {
            fs::write(&file, contents).unwrap();
            let err = session.object(id).err().expect("it's no object");
            assert!(err.contains("isn't one"), "{err}");
        }
    }

    #[test]
    fn changes_copy_runs_of_what_they_change_and_add_their_own() {
        let base = b"The gulls were loud over the quay.";
        // 34 bytes in, 24 out: the first 9 copied, 5 of its own, then 10 from 24 on.
        let mut delta = vec![34, 24, 0x90, 9, 5];
        delta.extend_from_slice(b"boats");
        delta.extend_from_slice(&[0x91, 24, 10]);
        assert_eq!(apply(base, &delta).unwrap(), b"The gullsboats the quay.");

        let bad: [&[u8]; 8] = [
            // The wrong base, no sizes at all, and more or less made than said.
            &[33, 1, 0x90, 1],
            &[],
            &[34, 2, 0x90, 1],
            &[34, 1, 0x90, 2],
            // A copy from past the base's end, bytes of its own that aren't there, and an op
            // that's neither.
            &[34, 9, 0x91, 30, 9],
            &[34, 3, 3, b'a'],
            &[34, 1, 0],
            // A size that never ends.
            &[
                34, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 1,
            ],
        ];
        for delta in bad {
            assert!(apply(base, delta).is_err(), "{delta:?}");
        }
        // One that claims to make more than is read makes nothing.
        let huge = [34, 0xff, 0xff, 0xff, 0xff, 0x0f, 0x90, 1];
        let err = apply(base, &huge).unwrap_err();
        assert!(err.contains("larger than is read"), "{err}");
    }

    #[test]
    fn commits_and_trees_are_read_as_git_keeps_them() {
        let commit = b"tree 1111111111111111111111111111111111111111\n\
            parent 2222222222222222222222222222222222222222\n\
            parent 3333333333333333333333333333333333333333\n\
            author Ada Writer <ada@example.com> 1700000000 +0100\n\
            committer Someone Else <else@example.com> 1700000300 -0500\n\
            gpgsig -----BEGIN PGP SIGNATURE-----\n \n tree of nothing\n -----END-----\n\
            \n\n  The inn at night  \n\nA longer account.\n";
        let parsed = parse_commit(commit).unwrap();
        assert_eq!(parsed.tree, Id([0x11; 20]));
        assert_eq!(parsed.parents, [Id([0x22; 20]), Id([0x33; 20])]);
        assert_eq!(parsed.author, "Ada Writer");
        assert_eq!(parsed.time, 1_700_000_300);
        assert_eq!(parsed.summary, "The inn at night");
        assert!(parse_commit(b"author nobody\n\nNo tree.\n").is_err());
        let bare = parse_commit(b"tree 1111111111111111111111111111111111111111").unwrap();
        assert!(bare.summary.is_empty() && bare.author.is_empty() && bare.time == 0);

        let mut tree = Vec::new();
        for (mode, name, id) in [
            ("100644", "a.md", 1),
            ("40000", "chapters", 2),
            ("120000", "link", 3),
            ("100755", "run.sh", 4),
        ] {
            tree.extend_from_slice(format!("{mode} {name}\0").as_bytes());
            tree.extend_from_slice(&[id; 20]);
        }
        let entry = |name: &str| tree_entry(&tree, name.as_bytes()).unwrap();
        assert!(entry("a.md") == Some((Id([1; 20]), What::File)));
        assert!(entry("chapters") == Some((Id([2; 20]), What::Folder)));
        assert!(entry("link") == Some((Id([3; 20]), What::Other)));
        assert!(entry("run.sh") == Some((Id([4; 20]), What::File)));
        assert!(entry("a").is_none() && entry("A.md").is_none());
        assert!(tree_entry(&tree[..tree.len() - 3], b"run.sh").is_err());
        assert!(tree_entry(b"100644 no end", b"x").is_err());
    }
}
