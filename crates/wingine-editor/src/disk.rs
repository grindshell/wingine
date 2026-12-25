//! Files open in the editor, as they are on disk: what becomes of one that changes there while
//! it's open, and how one is saved without losing what's there.
//!
//! A file with no unsaved changes is read again when it changes on disk. One with unsaved changes
//! is kept, and in conflict until the person chooses to replace the file or read it again, in a
//! bar over it ([`conflict_row`]): saving doesn't choose for them. Saving looks at the file
//! itself first, since the folder's watcher may not have said yet that it changed, and writes
//! the whole of it to a new file that then takes the old one's place.
//!
//! [`OnDisk`] is that for scenes and songs. Scripts (`script.rs`) and plugins' documents
//! (`plugin_documents.rs`) do the same over their own text and values.

use std::{
    fs, io,
    path::{Path, PathBuf},
    time::SystemTime,
};

use wingine::{gui::egui, music::SongFile, save::write_replacing, scene::SceneFile};

use crate::docks::output::Level;

/// What became of a file open in the editor that changed on disk.
#[derive(Clone, Debug, PartialEq)]
pub enum Reloaded {
    /// It was read again.
    Read,
    /// It has changes of its own, so it wasn't, and it's in conflict.
    Kept,
    /// Its file couldn't be read, so it wasn't, and why.
    Failed(String),
}

impl Reloaded {
    /// What to tell Output of it, for the file at `path` in the game's folder.
    pub fn said(&self, path: &str) -> (Level, String) {
        match self {
            Self::Read => (
                Level::Info,
                format!("Read {path} again: it changed on disk."),
            ),
            Self::Kept => (
                Level::Warning,
                format!(
                    "{path} changed on disk, but has unsaved changes here: choose whether to \
                     replace the file or read it again."
                ),
            ),
            Self::Failed(err) => (Level::Warning, format!("Couldn't read {path} again: {err}")),
        }
    }
}

/// What saving a file did.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Saved {
    /// It was written to its file.
    Written,
    /// It had no changes of its own, and its file had changed, so the file was read instead.
    Read,
}

impl Saved {
    /// What to tell Output of it, for the file at `path` in the game's folder.
    pub fn said(self, path: &str) -> (Level, String) {
        match self {
            Self::Written => (Level::Info, format!("Saved {path}")),
            Self::Read => Reloaded::Read.said(path),
        }
    }
}

/// What to tell Output of a conflict settled, over the file at `path` in the game's folder: by
/// replacing the file, or by reading it again, and how that went.
pub fn settled(path: &str, replace: bool, result: Result<(), String>) -> (Level, String) {
    match (result, replace) {
        (Ok(()), true) => (Level::Info, format!("Saved {path}, replacing the file")),
        (Ok(()), false) => (Level::Info, format!("Read {path} again")),
        (Err(err), true) => (Level::Error, err),
        (Err(err), false) => (Level::Error, format!("Couldn't read {path} again: {err}")),
    }
}

/// A row of the bar over files in conflict, for the file at `path` in the game's folder: what
/// the person chose this frame, to replace the file (`true`) or to read it again (`false`), if
/// they chose.
pub fn conflict_row(ui: &mut egui::Ui, path: &str) -> Option<bool> {
    let mut answer = None;
    egui::Frame::group(ui.style())
        .fill(ui.visuals().extreme_bg_color)
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    format!("{path} changed on disk, and has unsaved changes here."),
                );
                if ui.button("Replace the File").clicked() {
                    answer = Some(true);
                }
                if ui.button("Read It Again").clicked() {
                    answer = Some(false);
                }
            });
        });
    answer
}

/// When the file at `path` was last changed, if it can be told.
pub(crate) fn modified(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|meta| meta.modified()).ok()
}

/// A kind of file the editor edits whole, as what it holds: a scene or a song.
pub trait Stored: Clone + PartialEq + Sized {
    /// Reads one from `text`, the contents of the file at `path`.
    fn parse(text: &str, path: &Path) -> wingine::Result<Self>;

    /// It as the text of its file.
    fn to_luau(&self) -> wingine::Result<String>;
}

impl Stored for SceneFile {
    fn parse(text: &str, path: &Path) -> wingine::Result<Self> {
        SceneFile::parse(text, path)
    }

    fn to_luau(&self) -> wingine::Result<String> {
        SceneFile::to_luau(self)
    }
}

impl Stored for SongFile {
    fn parse(text: &str, path: &Path) -> wingine::Result<Self> {
        SongFile::parse(text, path)
    }

    fn to_luau(&self) -> wingine::Result<String> {
        SongFile::to_luau(self)
    }
}

/// What a file open in the editor is on disk, as far as the editor has seen: what it last read
/// from it or wrote to it, which is what the file here is changed from.
pub struct OnDisk<F> {
    /// The file as it was last read or saved.
    saved: F,
    /// The text that was read from or written as, if there was a file. A file that holds it
    /// still hasn't changed, whatever its time says, and one that holds other text has only if
    /// the text makes something else: written out another way, it's the same file.
    text: Option<String>,
    /// When the file was changed, as of the last look at it.
    modified: Option<SystemTime>,
    /// Whether the file changed on disk while the one here had unsaved changes, and the person
    /// hasn't chosen between them yet.
    conflict: bool,
}

/// What a look at a file on disk found, when there's something to say of it.
#[derive(Debug, PartialEq)]
pub enum Looked<F> {
    /// Something other than was read or saved, which the file here, having no changes of its
    /// own, is to become.
    Read(F),
    /// Something other than was read or saved, while the file here has changes of its own: it's
    /// in conflict, as of this look.
    Kept,
}

/// Why a look at a file on disk found nothing to compare.
#[derive(Debug)]
pub struct Unread {
    /// Whether there's no file there, rather than one that can't be read.
    gone: bool,
    why: wingine::Error,
}

impl std::fmt::Display for Unread {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.why)
    }
}

impl<F: Stored> OnDisk<F> {
    /// For `file`, which is in no file yet.
    pub fn new(file: &F) -> Self {
        Self {
            saved: file.clone(),
            text: None,
            modified: None,
            conflict: false,
        }
    }

    /// Reads the file at `path`.
    pub fn open(path: &Path) -> wingine::Result<(F, Self)> {
        // Before it's read, so a change made as it's read is seen as one.
        let modified = modified(path);
        let text = read_text(path)?;
        let file = F::parse(&text, path)?;
        let on_disk = Self {
            saved: file.clone(),
            text: Some(text),
            modified,
            conflict: false,
        };
        Ok((file, on_disk))
    }

    /// Whether `file`, the file here, differs from what was last read or saved.
    pub fn is_dirty(&self, file: &F) -> bool {
        *file != self.saved
    }

    /// Whether the file changed on disk while the one here had unsaved changes, and the person
    /// hasn't chosen between them yet ([`OnDisk::replace`], [`OnDisk::read_again`]).
    pub fn has_conflict(&self) -> bool {
        self.conflict
    }

    /// Writes `file`, the file here, to `path`, unless the file there has changed since it was
    /// read or written, which this looks for first. With no changes of its own, the file here is
    /// then to become what was read instead, which is returned. With some, it's in conflict,
    /// which fails, naming it `name`, as saving does until the person has chosen.
    pub fn save(&mut self, path: &Path, name: &str, file: &F) -> Result<Option<F>, String> {
        let looked = self.look(path, file);
        if self.conflict {
            return Err(format!(
                "{name} changed on disk while it had unsaved changes here: choose whether to \
                 replace the file or read it again, in the bar over it"
            ));
        }
        match looked {
            Ok(Some(Looked::Read(read))) => return Ok(Some(read)),
            Ok(_) => {}
            // There's nothing there to write over.
            Err(unread) if unread.gone => {}
            Err(unread) => {
                return Err(format!(
                    "{name}: its file can't be read, to tell whether it changed: {unread}"
                ));
            }
        }
        self.write(path, file)?;
        Ok(None)
    }

    /// Settles the conflict by writing `file`, the file here, over the one at `path`.
    pub fn replace(&mut self, path: &Path, file: &F) -> Result<(), String> {
        self.write(path, file)
    }

    /// Settles the conflict by reading the file at `path` again, for the file here to become.
    pub fn read_again(&mut self, path: &Path) -> wingine::Result<F> {
        let now = modified(path);
        let text = read_text(path)?;
        let read = F::parse(&text, path)?;
        self.modified = now;
        self.saved = read.clone();
        self.text = Some(text);
        self.conflict = false;
        Ok(read)
    }

    /// Looks at the file at `path` if its time has changed since the last look, as the folder's
    /// watcher says something has: `None` if there's nothing to say, as when it hasn't.
    pub fn reload_if_changed(
        &mut self,
        path: &Path,
        file: &F,
    ) -> Result<Option<Looked<F>>, Unread> {
        if modified(path) == self.modified {
            return Ok(None);
        }
        self.look(path, file)
    }

    /// Looks at what's in the file at `path` now. If that's neither what was last read or saved
    /// nor what `file`, the file here, holds, a file here with no changes of its own is to become
    /// it, and one with some is in conflict, which is said the first time. Fails if the file
    /// can't be read, which puts a file here with changes of its own in conflict too, unless
    /// there's no file: whatever is there may not be what was read.
    fn look(&mut self, path: &Path, file: &F) -> Result<Option<Looked<F>>, Unread> {
        // Before it's read, so a change made as it's read is seen as one.
        let now = modified(path);
        let text = fs::read_to_string(path);
        self.modified = now;
        let text = match text {
            Ok(text) => text,
            Err(source) => {
                let gone = source.kind() == io::ErrorKind::NotFound;
                if !gone && self.is_dirty(file) {
                    self.conflict = true;
                }
                let why = read_error(path, source);
                return Err(Unread { gone, why });
            }
        };
        if self.text.as_ref() == Some(&text) {
            // As it was read or written: nothing to choose between.
            self.conflict = false;
            return Ok(None);
        }
        let read = match F::parse(&text, path) {
            Ok(read) => read,
            Err(why) => {
                if self.is_dirty(file) {
                    self.conflict = true;
                }
                return Err(Unread { gone: false, why });
            }
        };
        if read == self.saved || read == *file {
            // Written out another way, or with the changes made here: nothing to choose between.
            self.saved = read;
            self.text = Some(text);
            self.conflict = false;
            Ok(None)
        } else if self.is_dirty(file) {
            let first = !self.conflict;
            self.conflict = true;
            Ok(first.then_some(Looked::Kept))
        } else {
            self.saved = read.clone();
            self.text = Some(text);
            self.conflict = false;
            Ok(Some(Looked::Read(read)))
        }
    }

    /// Writes `file` to `path`, whatever is there: the whole of it to a new file that then takes
    /// the old one's place, so a save that stops partway leaves the file as it was.
    fn write(&mut self, path: &Path, file: &F) -> Result<(), String> {
        let text = file.to_luau().map_err(|err| err.to_string())?;
        write_replacing(path, text.as_bytes()).map_err(|err| err.to_string())?;
        self.saved = file.clone();
        self.text = Some(text);
        self.modified = modified(path);
        self.conflict = false;
        Ok(())
    }
}

/// The text of the file at `path`.
fn read_text(path: &Path) -> wingine::Result<String> {
    fs::read_to_string(path).map_err(|source| read_error(path, source))
}

fn read_error(path: &Path, source: io::Error) -> wingine::Error {
    wingine::Error::ReadFile {
        path: PathBuf::from(path),
        source,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file of words, written with a space between them, however they were read.
    #[derive(Clone, Debug, PartialEq)]
    struct Words(Vec<String>);

    impl Words {
        fn of(text: &str) -> Self {
            Self(text.split_whitespace().map(str::to_owned).collect())
        }
    }

    impl Stored for Words {
        fn parse(text: &str, path: &Path) -> wingine::Result<Self> {
            if text.contains('!') {
                return Err(wingine::Error::Scene {
                    path: path.to_owned(),
                    message: "no words".into(),
                });
            }
            Ok(Self::of(text))
        }

        fn to_luau(&self) -> wingine::Result<String> {
            Ok(self.0.join(" "))
        }
    }

    /// A folder of a test's own, which goes when it does.
    struct Folder(PathBuf);

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// A file of this test's own holding `text`, in a folder of its own.
    fn file(name: &str, text: &str) -> (Folder, PathBuf) {
        let process = std::process::id();
        let folder = std::env::temp_dir().join(format!("wingine-editor-disk-{process}-{name}"));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("words");
        fs::write(&path, text).unwrap();
        (Folder(folder), path)
    }

    fn on_disk(path: &Path) -> String {
        fs::read_to_string(path).unwrap()
    }

    #[test]
    fn saving_writes_the_file_whole_and_leaves_nothing_else_behind() {
        let (folder, path) = file("saving", "a b");
        let (mut words, mut disk) = OnDisk::<Words>::open(&path).unwrap();
        assert!(!disk.is_dirty(&words));
        words.0.push("c".into());
        assert!(disk.is_dirty(&words));
        assert_eq!(disk.save(&path, "words", &words), Ok(None));
        assert_eq!(on_disk(&path), "a b c");
        assert!(!disk.is_dirty(&words));
        // The file it was written to first took the old one's place.
        let names: Vec<_> = fs::read_dir(&folder.0)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, ["words"]);
        // Nothing has changed on disk since, whatever its time says.
        assert_eq!(disk.reload_if_changed(&path, &words).unwrap(), None);
        disk.modified = None;
        assert_eq!(disk.reload_if_changed(&path, &words).unwrap(), None);
        assert_eq!(disk.save(&path, "words", &words), Ok(None));
    }

    #[test]
    fn a_file_in_no_file_yet_is_written_to_one() {
        let (_folder, path) = file("new", "");
        fs::remove_file(&path).unwrap();
        let words = Words::of("a");
        let mut disk = OnDisk::new(&words);
        assert_eq!(disk.save(&path, "words", &words), Ok(None));
        assert_eq!(on_disk(&path), "a");
    }

    #[test]
    fn a_file_changed_on_disk_is_read_again_without_changes_here() {
        let (_folder, path) = file("read-again", "a");
        let (words, mut disk) = OnDisk::<Words>::open(&path).unwrap();
        fs::write(&path, "b").unwrap();
        // Saving looks at the file itself, so it's the same before the watcher has said so.
        let read = disk.save(&path, "words", &words).unwrap().unwrap();
        assert_eq!(read, Words::of("b"));
        assert_eq!(on_disk(&path), "b");
        assert!(!disk.is_dirty(&read) && !disk.has_conflict());

        fs::write(&path, "c").unwrap();
        disk.modified = None;
        let looked = disk.reload_if_changed(&path, &read).unwrap();
        assert_eq!(looked, Some(Looked::Read(Words::of("c"))));
    }

    #[test]
    fn a_file_changed_on_disk_isn_t_saved_over_until_the_person_chooses() {
        let (_folder, path) = file("conflict", "a");
        let (mut words, mut disk) = OnDisk::<Words>::open(&path).unwrap();
        words.0.push("mine".into());
        fs::write(&path, "b").unwrap();

        // Saving doesn't choose, whether or not the watcher has said the file changed.
        let err = disk.save(&path, "words", &words).unwrap_err();
        assert!(err.contains("changed on disk"), "{err}");
        assert!(disk.has_conflict());
        assert_eq!(on_disk(&path), "b");
        assert!(disk.save(&path, "words", &words).is_err());
        assert_eq!(on_disk(&path), "b");

        // Reading it again gives what's there, for the file here to become.
        let mut words = disk.read_again(&path).unwrap();
        assert_eq!(words, Words::of("b"));
        assert!(!disk.is_dirty(&words) && !disk.has_conflict());

        // The watcher's look says so once, and replacing the file keeps the changes here.
        words.0.push("mine".into());
        fs::write(&path, "c").unwrap();
        disk.modified = None;
        let looked = disk.reload_if_changed(&path, &words).unwrap();
        assert_eq!(looked, Some(Looked::Kept));
        disk.modified = None;
        assert_eq!(disk.reload_if_changed(&path, &words).unwrap(), None);
        assert!(disk.has_conflict());
        disk.replace(&path, &words).unwrap();
        assert_eq!(on_disk(&path), "b mine");
        assert!(!disk.is_dirty(&words) && !disk.has_conflict());
    }

    #[test]
    fn a_file_written_another_way_put_back_or_changed_alike_is_no_conflict() {
        let (_folder, path) = file("settled", "a b");
        let (mut words, mut disk) = OnDisk::<Words>::open(&path).unwrap();
        words.0.push("mine".into());

        // Other text that makes the same file isn't a change.
        fs::write(&path, "a\nb\n").unwrap();
        disk.modified = None;
        assert_eq!(disk.reload_if_changed(&path, &words).unwrap(), None);
        assert!(!disk.has_conflict());

        // Put back as it was read, the file is the one here's to save over again.
        fs::write(&path, "z").unwrap();
        assert!(disk.save(&path, "words", &words).is_err());
        fs::write(&path, "a\nb\n").unwrap();
        assert_eq!(disk.save(&path, "words", &words), Ok(None));
        assert_eq!(on_disk(&path), "a b mine");

        // Changed on disk to what's here, there's nothing left to save.
        words.0.push("more".into());
        fs::write(&path, "a b mine more").unwrap();
        disk.modified = None;
        assert_eq!(disk.reload_if_changed(&path, &words).unwrap(), None);
        assert!(!disk.is_dirty(&words) && !disk.has_conflict());
    }

    #[test]
    fn a_file_that_s_gone_is_made_again_by_saving() {
        let (_folder, path) = file("gone", "a");
        let (mut words, mut disk) = OnDisk::<Words>::open(&path).unwrap();
        fs::remove_file(&path).unwrap();
        assert!(disk.reload_if_changed(&path, &words).is_err());
        words.0.push("kept".into());
        assert_eq!(disk.save(&path, "words", &words), Ok(None));
        assert_eq!(on_disk(&path), "a kept");
    }

    #[test]
    fn a_file_that_can_t_be_read_isn_t_saved_over_unasked() {
        let (_folder, path) = file("unreadable", "a");
        let (mut words, mut disk) = OnDisk::<Words>::open(&path).unwrap();
        fs::write(&path, "half written!").unwrap();
        let err = disk.save(&path, "words", &words).unwrap_err();
        assert!(err.contains("can't be read"), "{err}");
        assert_eq!(on_disk(&path), "half written!");

        // With changes here, the person chooses, as for any other change on disk.
        words.0.push("mine".into());
        let err = disk.save(&path, "words", &words).unwrap_err();
        assert!(err.contains("changed on disk"), "{err}");
        assert!(disk.read_again(&path).is_err());
        assert!(disk.has_conflict());
        disk.replace(&path, &words).unwrap();
        assert_eq!(on_disk(&path), "a mine");
    }
}
