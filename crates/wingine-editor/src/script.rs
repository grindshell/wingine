//! A script open in the Script screen: its text as the editor has it, what's on disk, and what
//! the language server has found wrong with it.
//!
//! A script with no unsaved changes is read again when its file changes on disk. One with
//! unsaved changes is kept, and in conflict until the person chooses to replace the file or read
//! it again, as every file open in the editor is (`disk.rs`): saving doesn't choose for them.

use std::{fs, io, ops::Range, path::Path, time::SystemTime};

use wingine::save::write_replacing;

use crate::{
    disk::{Reloaded, Saved, modified},
    lsp::{self, Diagnostic},
};

pub struct Script {
    /// Its path in the project, with `/` between names.
    pub path: String,
    /// Its URI, as the language server names it.
    pub uri: String,
    /// What's in it now, with `\n` ending its lines whatever the file uses.
    pub text: String,
    /// What's in its file, as of the last time it was read or saved.
    saved: String,
    /// Whether its file ends lines with `\r\n`, which saving keeps.
    crlf: bool,
    modified: Option<SystemTime>,
    /// Whether its file changed on disk while it had unsaved changes, and the person hasn't
    /// chosen between them yet.
    conflict: bool,
    /// Counts its changes, for the language server.
    pub version: i64,
    /// The version the language server last heard of, if it has the script open.
    pub synced: Option<i64>,
    /// What the language server found wrong with it, last it said.
    pub diagnostics: Vec<Diagnostic>,
    /// The edits made to it from outside the editor since it was last shown, oldest first: the
    /// characters each replaced, and how many it put in their place. Its cursor moves with the
    /// text around them when it's next shown.
    pub(crate) edits: Vec<(Range<usize>, usize)>,
}

impl Script {
    /// Opens the script at `path` in the game in `folder`.
    pub fn open(folder: &Path, path: &str) -> io::Result<Self> {
        let file = folder.join(path);
        // Before it's read, so a change made as it's read is seen as one.
        let modified = modified(&file);
        let (text, crlf) = read(&file)?;
        Ok(Self {
            path: path.to_owned(),
            uri: lsp::uri(&file),
            saved: text.clone(),
            text,
            crlf,
            modified,
            conflict: false,
            version: 1,
            synced: None,
            diagnostics: Vec::new(),
            edits: Vec::new(),
        })
    }

    /// Its file's name.
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }

    pub fn is_dirty(&self) -> bool {
        self.text != self.saved
    }

    /// Whether its file changed on disk while it had unsaved changes, and the person hasn't
    /// chosen between them yet ([`Script::replace`], [`Script::read_again`]).
    pub fn has_conflict(&self) -> bool {
        self.conflict
    }

    /// Notes that its text has changed.
    pub fn changed(&mut self) {
        self.version += 1;
    }

    /// Writes it to its file in the game in `folder`, unless the file has changed since the
    /// script read or wrote it, which it looks for first, since the folder's watcher may not
    /// have said so yet. With no changes of its own, the script is then read again instead. With
    /// some, it's in conflict, which fails, as saving does until the person has chosen.
    pub fn save(&mut self, folder: &Path) -> Result<Saved, String> {
        let file = folder.join(&self.path);
        let looked = self.look(&file);
        if self.conflict {
            return Err(format!(
                "{} changed on disk while it had unsaved changes here: choose whether to \
                 replace the file or read it again, in the bar over it",
                self.path
            ));
        }
        match looked {
            Ok(Some(Reloaded::Read)) => return Ok(Saved::Read),
            Ok(_) => {}
            // There's nothing there to write over.
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => {
                return Err(format!(
                    "{}: its file can't be read, to tell whether it changed: {err}",
                    self.path
                ));
            }
        }
        self.write(&file)?;
        Ok(Saved::Written)
    }

    /// Settles its conflict by writing it over its file in the game in `folder`.
    pub fn replace(&mut self, folder: &Path) -> Result<(), String> {
        self.write(&folder.join(&self.path))
    }

    /// Settles its conflict by reading its file in the game in `folder` again, dropping its
    /// changes here.
    pub fn read_again(&mut self, folder: &Path) -> io::Result<()> {
        let file = folder.join(&self.path);
        let now = modified(&file);
        let (text, crlf) = read(&file)?;
        self.modified = now;
        self.take(text, crlf);
        Ok(())
    }

    /// Reads its file in the game in `folder` again if it has changed on disk since it was last
    /// looked at, unless the script has changes of its own, which puts it in conflict: `None` if
    /// there's nothing to say, as when it hasn't changed.
    pub fn reload_if_changed(&mut self, folder: &Path) -> Option<Reloaded> {
        let file = folder.join(&self.path);
        if modified(&file) == self.modified {
            return None;
        }
        match self.look(&file) {
            Ok(reloaded) => reloaded,
            Err(err) => Some(Reloaded::Failed(err.to_string())),
        }
    }

    /// Looks at what's in `file`, its file, now. If that's neither what the script last read or
    /// wrote nor what it has, a script with no changes of its own takes it, and one with some is
    /// in conflict, which is said the first time. Fails if the file can't be read, which puts a
    /// script with changes of its own in conflict too, unless there's no file: whatever is there
    /// may not be what it read.
    fn look(&mut self, file: &Path) -> io::Result<Option<Reloaded>> {
        // Before it's read, so a change made as it's read is seen as one.
        let now = modified(file);
        let read = read(file);
        self.modified = now;
        let (text, crlf) = match read {
            Ok(read) => read,
            Err(err) => {
                if err.kind() != io::ErrorKind::NotFound && self.is_dirty() {
                    self.conflict = true;
                }
                return Err(err);
            }
        };
        if text == self.saved || text == self.text {
            // As the script read it, or with the script's own changes: nothing to choose between.
            self.saved = text;
            self.crlf = crlf;
            self.conflict = false;
            Ok(None)
        } else if self.is_dirty() {
            let first = !self.conflict;
            self.conflict = true;
            Ok(first.then_some(Reloaded::Kept))
        } else {
            self.take(text, crlf);
            Ok(Some(Reloaded::Read))
        }
    }

    /// Makes `text`, read from its file, its own, with nothing unsaved.
    fn take(&mut self, text: String, crlf: bool) {
        if text != self.text {
            self.text.clone_from(&text);
            self.changed();
        }
        self.saved = text;
        self.crlf = crlf;
        self.conflict = false;
    }

    /// Writes its text to `file`, its file, whatever is there: the whole of it to a new file
    /// that then takes the old one's place, so a save that stops partway leaves the file as it
    /// was.
    fn write(&mut self, file: &Path) -> Result<(), String> {
        let text = if self.crlf {
            self.text.replace('\n', "\r\n")
        } else {
            self.text.clone()
        };
        write_replacing(file, text.as_bytes()).map_err(|err| err.to_string())?;
        self.saved.clone_from(&self.text);
        self.modified = modified(file);
        self.conflict = false;
        Ok(())
    }
}

/// The text of the file at `path`, with its lines ended by `\n`, and whether they were ended by
/// `\r\n`.
fn read(path: &Path) -> io::Result<(String, bool)> {
    let text = fs::read_to_string(path)?;
    let crlf = text.contains("\r\n");
    Ok((text.replace("\r\n", "\n"), crlf))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of a test's own, holding `main.luau`, which goes when it does.
    struct Folder(std::path::PathBuf);

    impl std::ops::Deref for Folder {
        type Target = Path;

        fn deref(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// An empty folder of this test's own, holding `main.luau` with `text`.
    fn folder(name: &str, text: &str) -> Folder {
        let process = std::process::id();
        let folder = std::env::temp_dir().join(format!("wingine-editor-script-{process}-{name}"));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("main.luau"), text).unwrap();
        Folder(folder)
    }

    fn on_disk(folder: &Path) -> String {
        fs::read_to_string(folder.join("main.luau")).unwrap()
    }

    #[test]
    fn saving_keeps_line_endings_and_leaves_nothing_else_behind() {
        let folder = folder("saving", "local a = 1\r\nreturn a\r\n");
        let mut script = Script::open(&folder, "main.luau").unwrap();
        assert_eq!(script.text, "local a = 1\nreturn a\n");
        script.text.push_str("-- done\n");
        assert_eq!(script.save(&folder), Ok(Saved::Written));
        assert_eq!(on_disk(&folder), "local a = 1\r\nreturn a\r\n-- done\r\n");
        assert!(!script.is_dirty());
        // The file it was written to first took the old one's place.
        let names: Vec<_> = fs::read_dir(&*folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, ["main.luau"]);
        // Nothing has changed on disk since, whatever its time says.
        assert_eq!(script.reload_if_changed(&folder), None);
        assert_eq!(script.save(&folder), Ok(Saved::Written));
    }

    #[test]
    fn a_file_changed_on_disk_is_read_again_by_a_script_without_changes() {
        let folder = folder("read-again", "return 1\n");
        let mut script = Script::open(&folder, "main.luau").unwrap();
        let version = script.version;
        fs::write(folder.join("main.luau"), "return 2\n").unwrap();
        // Saving looks at the file itself, so it's the same before the watcher has said so.
        assert_eq!(script.save(&folder), Ok(Saved::Read));
        assert_eq!(script.text, "return 2\n");
        assert_eq!(on_disk(&folder), "return 2\n");
        assert!(!script.is_dirty() && !script.has_conflict());
        assert!(script.version > version, "the language server hears of it");
    }

    #[test]
    fn a_file_changed_on_disk_isn_t_saved_over_until_the_person_chooses() {
        let folder = folder("conflict", "return 1\n");
        let file = folder.join("main.luau");
        let mut script = Script::open(&folder, "main.luau").unwrap();
        script.text = "return 1 -- mine\n".into();
        fs::write(&file, "return 2\n").unwrap();

        // Saving doesn't choose, whether or not the watcher has said the file changed.
        let err = script.save(&folder).unwrap_err();
        assert!(err.contains("changed on disk"), "{err}");
        assert!(script.has_conflict());
        assert_eq!(on_disk(&folder), "return 2\n");
        assert_eq!(script.text, "return 1 -- mine\n");
        assert!(script.save(&folder).is_err());
        assert_eq!(on_disk(&folder), "return 2\n");

        // Reading it again drops the changes here.
        script.read_again(&folder).unwrap();
        assert_eq!(script.text, "return 2\n");
        assert!(!script.is_dirty() && !script.has_conflict());

        // The watcher's rescan says so once, and replacing the file keeps the changes here.
        script.text = "return 2 -- mine\n".into();
        fs::write(&file, "return 3\n").unwrap();
        script.modified = None;
        assert_eq!(script.reload_if_changed(&folder), Some(Reloaded::Kept));
        script.modified = None;
        assert_eq!(script.reload_if_changed(&folder), None);
        assert!(script.has_conflict());
        script.replace(&folder).unwrap();
        assert_eq!(on_disk(&folder), "return 2 -- mine\n");
        assert!(!script.is_dirty() && !script.has_conflict());
    }

    #[test]
    fn a_file_put_back_or_changed_alike_is_no_conflict() {
        let folder = folder("settled", "return 1\n");
        let file = folder.join("main.luau");
        let mut script = Script::open(&folder, "main.luau").unwrap();
        script.text = "return 1 -- mine\n".into();
        fs::write(&file, "return 2\n").unwrap();
        assert!(script.save(&folder).is_err());

        // Put back as the script read it, the file is the script's to save over again.
        fs::write(&file, "return 1\n").unwrap();
        assert_eq!(script.save(&folder), Ok(Saved::Written));
        assert_eq!(on_disk(&folder), "return 1 -- mine\n");

        // Changed on disk to what the script has, there's nothing left to save.
        script.text = "return 3\n".into();
        fs::write(&file, "return 3\n").unwrap();
        script.modified = None;
        assert_eq!(script.reload_if_changed(&folder), None);
        assert!(!script.is_dirty() && !script.has_conflict());
    }

    #[test]
    fn a_file_that_s_gone_is_made_again_by_saving() {
        let folder = folder("gone", "return 1\n");
        let file = folder.join("main.luau");
        let mut script = Script::open(&folder, "main.luau").unwrap();
        fs::remove_file(&file).unwrap();
        assert!(matches!(
            script.reload_if_changed(&folder),
            Some(Reloaded::Failed(_))
        ));
        assert_eq!(script.text, "return 1\n");
        script.text.push_str("-- kept\n");
        assert_eq!(script.save(&folder), Ok(Saved::Written));
        assert_eq!(on_disk(&folder), "return 1\n-- kept\n");
    }

    #[test]
    fn a_file_that_can_t_be_read_isn_t_saved_over_unasked() {
        let folder = folder("unreadable", "return 1\n");
        let file = folder.join("main.luau");
        let mut script = Script::open(&folder, "main.luau").unwrap();
        // Not text, as another program's encoding of it may not be.
        fs::write(&file, [0xff, 0xfe, b'r', 0]).unwrap();
        let err = script.save(&folder).unwrap_err();
        assert!(err.contains("can't be read"), "{err}");
        assert_eq!(fs::read(&file).unwrap(), [0xff, 0xfe, b'r', 0]);

        // With changes of its own, the person chooses, as for any other change on disk.
        script.text.push_str("-- mine\n");
        let err = script.save(&folder).unwrap_err();
        assert!(err.contains("changed on disk"), "{err}");
        assert!(script.read_again(&folder).is_err());
        assert!(script.has_conflict());
        script.replace(&folder).unwrap();
        assert_eq!(on_disk(&folder), "return 1\n-- mine\n");
    }
}
