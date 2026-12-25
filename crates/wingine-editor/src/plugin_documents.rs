//! The files editor plugins edit, as documents the editor holds: one for each file, by its path in
//! the game's folder, shared by every plugin and screen, and kept as plugins load again. A
//! document is plain values, read as a save is, with nothing in scope, and written in the
//! canonical layout saves are written in ([`Value::to_luau`]).
//!
//! A plugin reaches one through `editor.open(path)`, as a [`Handle`]: `doc:data()` returns a copy
//! of its values, and `doc:change(f)` gives `f` a copy to change, making what `f` leaves, or
//! returns, the document's, if `f` doesn't fail, it's plain values, and the plugin's check for the
//! file finds nothing wrong. Each document has its own undo history of whole-file snapshots, a
//! change lasting until a frame with no button held and no field focused, as the editor's other
//! files' do, and each screen keeps the order of the changes made from it, so undo on a screen
//! undoes its last change, in whichever document.
//!
//! A document with no unsaved changes is read again when its file changes on disk. One with
//! unsaved changes is kept, and marked as conflicting, until the person chooses to replace the
//! file or read it again.

use std::{
    cell::RefCell,
    collections::{BTreeSet, HashMap},
    fs,
    path::{Component, Path, PathBuf},
    rc::Rc,
};

use wingine::{
    lua::mlua::{self, Function, IntoLua, UserData, UserDataMethods, Value as LuaValue},
    save::write_replacing,
    scene::Value,
};

use crate::{docks::output::Level, history::History};

/// A screen of a plugin, which changes are made from: its plugin's folder and its id.
pub type ScreenKey = String;

/// A file a plugin edits.
pub struct PluginDocument {
    /// Its path in the game's folder, with `/` between folders.
    pub path: String,
    value: Value,
    /// What's in the file, as last read or saved: an empty table if there's no file yet.
    saved: Value,
    /// The file's text as last read or written, or none if there was no file, to tell when it
    /// changes on disk.
    disk: Option<String>,
    history: History<Value>,
    /// Whether its file changed on disk while it had unsaved changes.
    conflict: bool,
    /// The screens that have opened or changed it, which show its conflicts.
    screens: BTreeSet<ScreenKey>,
}

impl PluginDocument {
    pub fn value(&self) -> &Value {
        &self.value
    }

    pub fn is_dirty(&self) -> bool {
        self.value != self.saved
    }

    pub fn has_conflict(&self) -> bool {
        self.conflict
    }

    /// Its file's name, for lists of what has unsaved changes.
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }
}

/// The order of the changes made from a screen, by the documents they were made in.
#[derive(Default)]
struct ScreenHistory {
    undo: Vec<String>,
    redo: Vec<String>,
}

/// Every document plugins have opened, in the game's folder.
pub struct Documents {
    folder: PathBuf,
    documents: Vec<PluginDocument>,
    screens: HashMap<ScreenKey, ScreenHistory>,
    /// The screen being laid out, which changes are made from, if one is.
    current: Option<ScreenKey>,
    /// The changes begun since they last ended, by screen and document.
    begun: Vec<(Option<ScreenKey>, String)>,
    /// What to write to Output.
    messages: Vec<(Level, String)>,
}

impl Documents {
    pub fn new(folder: &Path) -> Self {
        Self {
            folder: folder.to_owned(),
            documents: Vec::new(),
            screens: HashMap::new(),
            current: None,
            begun: Vec::new(),
            messages: Vec::new(),
        }
    }

    pub fn documents(&self) -> &[PluginDocument] {
        &self.documents
    }

    pub fn get(&self, path: &str) -> Option<&PluginDocument> {
        self.documents.iter().find(|document| document.path == path)
    }

    fn get_mut(&mut self, path: &str) -> Option<&mut PluginDocument> {
        self.documents
            .iter_mut()
            .find(|document| document.path == path)
    }

    /// Makes changes from now on the screen `screen`'s, or nobody's.
    pub fn set_screen(&mut self, screen: Option<ScreenKey>) {
        self.current = screen;
    }

    /// What's to be written to Output, taken.
    pub fn take_messages(&mut self) -> Vec<(Level, String)> {
        std::mem::take(&mut self.messages)
    }

    /// Opens the document at `path`, a path in the game's folder, reading its file if it hasn't
    /// been, and returns its path as documents know it.
    pub fn open(&mut self, path: &str) -> Result<String, String> {
        let path = normalize(path)?;
        let file = self.folder.join(&path);
        check_inside(&self.folder, &file)?;
        let screen = self.current.clone();
        if let Some(document) = self.get_mut(&path) {
            document.screens.extend(screen);
            return Ok(path);
        }
        let (value, disk) = read(&file)?;
        self.documents.push(PluginDocument {
            path: path.clone(),
            saved: value.clone(),
            value,
            disk,
            history: History::default(),
            conflict: false,
            screens: screen.into_iter().collect(),
        });
        Ok(path)
    }

    /// Makes `value` the document `path`'s, as a change made from the screen being laid out.
    pub fn change(&mut self, path: &str, value: Value) {
        let screen = self.current.clone();
        let Some(document) = self.get_mut(path) else {
            return;
        };
        if !document.history.is_changing() {
            self.begun.push((screen.clone(), path.to_owned()));
        }
        let document = self.get_mut(path).expect("it was just found");
        let before = document.value.clone();
        document.history.begin(|| before);
        document.value = value;
        document.screens.extend(screen);
    }

    /// Ends the changes being made, keeping those that changed something to undo, each in the
    /// order of the screen it was made from.
    pub fn end_changes(&mut self) {
        for (screen, path) in std::mem::take(&mut self.begun) {
            let Some(document) = self.get_mut(&path) else {
                continue;
            };
            let mut kept = false;
            let value = &document.value;
            document.history.end(|before| {
                kept = before != value;
                kept
            });
            if kept && let Some(screen) = screen {
                let history = self.screens.entry(screen).or_default();
                history.undo.push(path);
                history.redo.clear();
            }
        }
    }

    pub fn can_undo(&self, screen: &str) -> bool {
        self.screens
            .get(screen)
            .is_some_and(|history| !history.undo.is_empty())
    }

    pub fn can_redo(&self, screen: &str) -> bool {
        self.screens
            .get(screen)
            .is_some_and(|history| !history.redo.is_empty())
    }

    /// Undoes the last change made from `screen`, in whichever document it was.
    pub fn undo(&mut self, screen: &str) {
        self.end_changes();
        let Some(path) = self
            .screens
            .get_mut(screen)
            .and_then(|history| history.undo.pop())
        else {
            return;
        };
        if let Some(document) = self.get_mut(&path) {
            let value = &mut document.value;
            document
                .history
                .undo(|before| std::mem::replace(value, before));
        }
        let history = self.screens.entry(screen.to_owned()).or_default();
        history.redo.push(path);
    }

    /// Makes the last change undone from `screen` again.
    pub fn redo(&mut self, screen: &str) {
        self.end_changes();
        let Some(path) = self
            .screens
            .get_mut(screen)
            .and_then(|history| history.redo.pop())
        else {
            return;
        };
        if let Some(document) = self.get_mut(&path) {
            let value = &mut document.value;
            document
                .history
                .redo(|after| std::mem::replace(value, after));
        }
        let history = self.screens.entry(screen.to_owned()).or_default();
        history.undo.push(path);
    }

    /// Whether any document has changes that aren't saved.
    pub fn is_dirty(&self) -> bool {
        self.documents.iter().any(PluginDocument::is_dirty)
    }

    /// Whether any document `screen` has opened or changed has changes that aren't saved.
    pub fn is_screen_dirty(&self, screen: &str) -> bool {
        self.documents
            .iter()
            .any(|document| document.is_dirty() && document.screens.contains(screen))
    }

    /// The documents `screen` has opened or changed whose files changed on disk while they had
    /// unsaved changes.
    pub fn conflicts(&self, screen: &str) -> Vec<String> {
        self.documents
            .iter()
            .filter(|document| document.conflict && document.screens.contains(screen))
            .map(|document| document.path.clone())
            .collect()
    }

    /// Saves the document `path`, unless its file changed on disk while it had unsaved changes,
    /// which only [`Documents::replace`] saves over. It looks at the file first, since the
    /// folder's watcher may not have said yet that it changed.
    pub fn save(&mut self, path: &str) -> Result<(), String> {
        let folder = self.folder.clone();
        let document = self
            .get_mut(path)
            .ok_or_else(|| format!("{path} isn't open"))?;
        let looked = look(&folder, document);
        if document.conflict {
            return Err(format!(
                "{path} changed on disk while it had unsaved changes here: choose whether to \
                 replace the file or read it again, above the screen"
            ));
        }
        // What can't be read isn't written over either: it's not what the document read.
        let said =
            looked.map_err(|err| format!("its file changed on disk, and can't be read: {err}"))?;
        write(&folder, document)?;
        self.messages.extend(said);
        Ok(())
    }

    /// Saves every document with unsaved changes, or those `screen` has opened or changed, and
    /// says what happened in Output.
    pub fn save_all(&mut self, screen: Option<&str>) {
        let paths: Vec<String> = self
            .documents
            .iter()
            .filter(|document| document.is_dirty())
            .filter(|document| screen.is_none_or(|screen| document.screens.contains(screen)))
            .map(|document| document.path.clone())
            .collect();
        for path in paths {
            let message = match self.save(&path) {
                Ok(()) => (Level::Info, format!("Saved {path}")),
                Err(err) => (Level::Error, format!("Couldn't save {path}: {err}")),
            };
            self.messages.push(message);
        }
    }

    /// Settles the conflict over the document `path` by writing it over its file.
    pub fn replace(&mut self, path: &str) {
        let folder = self.folder.clone();
        let Some(document) = self.get_mut(path) else {
            return;
        };
        document.conflict = false;
        let message = match write(&folder, document) {
            Ok(()) => (Level::Info, format!("Saved {path}, replacing the file")),
            Err(err) => (Level::Error, format!("Couldn't save {path}: {err}")),
        };
        self.messages.push(message);
    }

    /// Settles the conflict over the document `path` by reading its file again, dropping its
    /// changes here, which undo brings back.
    pub fn read_again(&mut self, path: &str) {
        let message = match self.reread(path) {
            Ok(()) => (Level::Info, format!("Read {path} again")),
            Err(err) => (Level::Error, format!("Couldn't read {path} again: {err}")),
        };
        self.messages.push(message);
    }

    /// Drops the unsaved changes to the document `path`, as its tab closes without saving them,
    /// by reading its file again. Undo brings them back.
    pub fn discard(&mut self, path: &str) {
        if let Err(err) = self.reread(path) {
            let message = format!("Couldn't drop the changes to {path}: {err}");
            self.messages.push((Level::Error, message));
        }
    }

    /// Reads the document `path`'s file again, in place of what it has, as a change to undo.
    fn reread(&mut self, path: &str) -> Result<(), String> {
        let file = self.folder.join(path);
        let Some(document) = self.get_mut(path) else {
            return Ok(());
        };
        let (value, disk) = read(&file)?;
        document.conflict = false;
        let before = document.value.clone();
        document.history.begin(|| before);
        document.value = value.clone();
        document.saved = value;
        document.disk = disk;
        let value = &document.value;
        document.history.end(|before| before != value);
        Ok(())
    }

    /// Reads again each document whose file has changed on disk since it was last read or
    /// saved, or marks it as conflicting if it has unsaved changes.
    pub fn reload_changed(&mut self) {
        let folder = self.folder.clone();
        for document in &mut self.documents {
            let said = look(&folder, document).unwrap_or_else(|err| {
                let path = &document.path;
                Some((Level::Warning, format!("Couldn't read {path} again: {err}")))
            });
            self.messages.extend(said);
        }
    }
}

/// Looks at `document`'s file in `folder`: if it has changed since it was last read or saved,
/// reads it again, or marks the document as conflicting if it has unsaved changes. Returns what
/// to tell Output, if anything, or why the file couldn't be read again.
fn look(folder: &Path, document: &mut PluginDocument) -> Result<Option<(Level, String)>, String> {
    let file = folder.join(&document.path);
    let disk = fs::read_to_string(&file).ok();
    if disk == document.disk {
        return Ok(None);
    }
    let path = &document.path;
    if document.is_dirty() {
        if document.conflict {
            return Ok(None);
        }
        document.conflict = true;
        return Ok(Some((
            Level::Warning,
            format!(
                "{path} changed on disk, but has unsaved changes here: choose whether to keep \
                 them or read it again"
            ),
        )));
    }
    let (value, disk) = read(&file)?;
    document.value = value.clone();
    document.saved = value;
    document.disk = disk;
    Ok(Some((
        Level::Info,
        format!("Read {path} again: it changed on disk."),
    )))
}

/// Writes `document` to its file in `folder`, as saved: the whole of it to a new file that then
/// takes the old one's place, so a save that stops partway leaves the file as it was.
fn write(folder: &Path, document: &mut PluginDocument) -> Result<(), String> {
    let text = document.value.to_luau()?;
    let file = folder.join(&document.path);
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }
    write_replacing(&file, text.as_bytes()).map_err(|err| err.to_string())?;
    document.saved = document.value.clone();
    document.disk = Some(text);
    document.conflict = false;
    Ok(())
}

/// The plain values in the file at `file`, and its text, or an empty table and none if there's
/// no file.
fn read(file: &Path) -> Result<(Value, Option<String>), String> {
    match fs::read_to_string(file) {
        Ok(text) => Ok((Value::parse(&text, file)?, Some(text))),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            Ok((Value::List(Vec::new()), None))
        }
        Err(err) => Err(format!("{}: {err}", file.display())),
    }
}

/// `path`, a path in the game's folder, with `/` between folders and nothing but names, or why
/// it isn't one.
fn normalize(path: &str) -> Result<String, String> {
    let mut names = Vec::new();
    for component in Path::new(path).components() {
        match component {
            Component::Normal(name) => names.push(
                name.to_str()
                    .ok_or_else(|| format!("{path} isn't a path a document can have"))?,
            ),
            Component::CurDir => {}
            _ => {
                return Err(format!(
                    "{path} isn't a path in the game's folder: documents are named from it, \
                     without `..`"
                ));
            }
        }
    }
    if names.is_empty() {
        return Err("a document needs a file's path".to_owned());
    }
    Ok(names.join("/"))
}

/// Fails unless `file` is in `folder` once every link on the way to it, or to the nearest
/// folder of it there is, is followed.
fn check_inside(folder: &Path, file: &Path) -> Result<(), String> {
    let root = fs::canonicalize(folder).map_err(|err| err.to_string())?;
    let mut there = Some(file);
    while let Some(path) = there {
        if let Ok(real) = fs::canonicalize(path) {
            if real.starts_with(&root) {
                return Ok(());
            }
            break;
        }
        there = path.parent();
    }
    Err(format!(
        "{} is outside the game's folder, where plugins' documents must be",
        file.display()
    ))
}

/// What a plugin holds of a document: its path, through which it reaches the editor's
/// documents.
pub struct Handle {
    pub path: String,
    pub documents: Rc<RefCell<Documents>>,
    /// The plugin's checks, by the pattern of the paths they check.
    pub checks: Rc<Vec<(String, Function)>>,
    /// Where it writes to Output.
    pub messages: Rc<RefCell<Vec<(Level, String)>>>,
}

impl Handle {
    /// The document's values, as Luau values.
    fn data(&self, lua: &mlua::Lua) -> mlua::Result<LuaValue> {
        let documents = self.documents.borrow();
        let document = documents
            .get(&self.path)
            .ok_or_else(|| mlua::Error::runtime(format!("{} isn't open", self.path)))?;
        document.value.into_lua(lua)
    }

    /// Changes the document by `f`, or says in Output why it didn't.
    fn change(&self, lua: &mlua::Lua, f: Function) -> mlua::Result<bool> {
        let data = self.data(lua)?;
        let result = f.call::<LuaValue>(data.clone()).and_then(|returned| {
            let changed = if returned.is_nil() { data } else { returned };
            Value::from_luau(changed, "the document").map_err(mlua::Error::runtime)
        });
        let value = match result {
            Ok(value) => value,
            Err(err) => return Ok(self.refuse(format!("the change failed: {err}"))),
        };
        for (pattern, check) in self.checks.iter() {
            if !matches(pattern, &self.path) {
                continue;
            }
            match check.call::<Option<String>>(&value) {
                Ok(None) => {}
                Ok(Some(why)) => return Ok(self.refuse(why)),
                Err(err) => return Ok(self.refuse(format!("its check failed: {err}"))),
            }
        }
        self.documents.borrow_mut().change(&self.path, value);
        Ok(true)
    }

    /// Says in Output why a change to the document wasn't made.
    fn refuse(&self, why: String) -> bool {
        let path = &self.path;
        self.messages
            .borrow_mut()
            .push((Level::Error, format!("{path} wasn't changed: {why}")));
        false
    }

    fn save(&self) -> mlua::Result<bool> {
        let saved = self.documents.borrow_mut().save(&self.path);
        let path = &self.path;
        let message = match &saved {
            Ok(()) => (Level::Info, format!("Saved {path}")),
            Err(err) => (Level::Error, format!("Couldn't save {path}: {err}")),
        };
        self.messages.borrow_mut().push(message);
        Ok(saved.is_ok())
    }
}

impl UserData for Handle {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("data", |lua, handle, ()| handle.data(lua));
        methods.add_method("change", |lua, handle, f: Function| handle.change(lua, f));
        methods.add_method("save", |_, handle, ()| handle.save());
        methods.add_method("is_dirty", |_, handle, ()| {
            let documents = handle.documents.borrow();
            Ok(documents
                .get(&handle.path)
                .is_some_and(PluginDocument::is_dirty))
        });
        methods.add_method("path", |_, handle, ()| Ok(handle.path.clone()));
    }
}

/// Whether `path` matches `pattern`, in which `*` stands for any run of characters.
pub fn matches(pattern: &str, path: &str) -> bool {
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or_default();
    let Some(mut rest) = path.strip_prefix(first) else {
        return false;
    };
    let parts: Vec<&str> = parts.collect();
    let Some((last, middle)) = parts.split_last() else {
        return rest.is_empty();
    };
    for part in middle {
        match rest.find(part) {
            Some(at) => rest = &rest[at + part.len()..],
            None => return false,
        }
    }
    rest.ends_with(last)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns_match_paths() {
        assert!(matches("*.story.luau", "beats/camp.story.luau"));
        assert!(!matches("*.story.luau", "beats/camp.luau"));
        assert!(matches(
            ".editor/story/layout.luau",
            ".editor/story/layout.luau"
        ));
        assert!(matches("maps/*/*.luau", "maps/a/b.luau"));
        assert!(!matches("maps/*", "beats/a"));
    }

    #[test]
    fn paths_are_kept_to_the_game_s_folder() {
        assert_eq!(
            normalize("./.editor/story/layout.luau").unwrap(),
            ".editor/story/layout.luau"
        );
        assert!(normalize("../outside.luau").is_err());
        assert!(normalize("/etc/passwd").is_err());
        assert!(normalize("").is_err());
    }
}
