//! Editor plugins: Luau a game carries in `.editor/<name>/plugin.luau`, which adds screens of the
//! game's own to the editor, for authoring its content, as Godot runs a project's own editor
//! plugins. Plugins are found without running anything, and run only once the person trusts the
//! game's folder, each in a VM of its own ([`PluginVm`]), kept to the game's folder. The
//! repository's examples are trusted without asking.
//!
//! `plugin.luau` returns what the plugin adds:
//!
//! ```lua
//! return {
//!     name = "Items",
//!     api = 1,
//!     screens = {
//!         items = { title = "Items", gui = function(ui, editor, doc) ... end },
//!     },
//!     opens = {
//!         ["*.items.luau"] = "items",
//!     },
//!     checks = {
//!         ["*.items.luau"] = function(data) ... end,
//!     },
//! }
//! ```
//!
//! A screen's `gui` lays it out with the `Ui` a game's `gui(ui)` gets, less the calls that would
//! restyle the editor, and the `editor` API: `editor.print(...)` writes to Output,
//! `editor.redraw()` asks for another frame, as the editor draws only when something changes, and
//! `editor.open(path)` opens a file of the game's as a document to edit
//! ([`plugin_documents`](crate::plugin_documents)). `opens` says which screen, by id, a file
//! double-clicked in the FileSystem dock opens in, by the pattern of its path: it opens in a tab
//! of that screen, whose `gui` is given the file's document as `doc`, which is nil on the screen
//! opened from the top bar. A check, by the pattern of the paths it checks, is given a document's
//! data before each change the plugin makes to it, and returns why it's wrong, or nil.

use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, HashMap},
    fs,
    path::{Path, PathBuf},
    rc::Rc,
};

use wingine::{
    Context,
    gui::egui,
    lua::mlua::{self, AnyUserData, Function, Table, Value as LuaValue},
    runtime::PluginVm,
    scene::Value,
};

use crate::{
    docks::output::Level,
    plugin_documents::{self, Documents, Handle, ScreenKey},
};

/// The version of the editor's API for plugins. A plugin written for a newer one isn't loaded.
pub const API: u32 = 1;

/// The folder in a game's folder that holds its plugins, a folder each.
pub const FOLDER: &str = ".editor";

/// The editor's save holding the folders trusted to run their plugins.
const TRUSTED: &str = "trusted_folders";

/// What a plugin's table may hold.
const FIELDS: [&str; 5] = ["name", "api", "screens", "opens", "checks"];

/// What `plugin.luau` says a plugin adds.
struct Declared {
    name: String,
    /// Its screens, with what lays out each.
    screens: Vec<(Screen, Function)>,
    opens: Vec<Opener>,
    /// Its checks, by the pattern of the paths they check.
    checks: Vec<(String, Function)>,
}

/// Which of its screens a plugin opens files in, by the pattern of their paths.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Opener {
    pattern: String,
    /// The screen's id.
    screen: String,
}

/// The files open in tabs of a screen, and which shows.
#[derive(Default)]
struct Tabs {
    /// The files, by their paths in the game's folder, in the order they were opened.
    files: Vec<String>,
    /// The file shown, or none for the screen as the top bar opens it.
    shown: Option<String>,
    /// The tab last scrolled into view, so that the row scrolls to the one shown as that changes,
    /// and otherwise stays where it's scrolled to.
    revealed: Option<Option<String>>,
}

/// Whether the game's plugins may run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trust {
    /// Not known yet: the editor's saves are read the next frame.
    Unknown,
    /// Asking the person, as nothing has said.
    Asking,
    /// Trusted, so they run.
    Trusted,
    /// The person said not now: they don't run until the game is opened again.
    Declined,
}

/// The plugins of the game open.
pub struct Plugins {
    /// The game's folder.
    folder: PathBuf,
    /// The plugins' folders, found by their `plugin.luau`, as paths in the game's folder, such as
    /// `.editor/story`, in order.
    found: Vec<String>,
    trust: Trust,
    /// The plugins loaded, in the order they were found, once the folder is trusted.
    loaded: Vec<Plugin>,
    /// Whether to load them again the next frame.
    stale: bool,
    /// What plugins have written to Output since the editor last took it.
    messages: Rc<RefCell<Vec<(Level, String)>>>,
    /// Whether a plugin has asked for another frame.
    redraw: Rc<Cell<bool>>,
    /// The files plugins edit, which outlast the plugins as they load again.
    documents: Rc<RefCell<Documents>>,
    /// The game's Luau files, as of when the plugins last loaded.
    luau: Option<LuauFiles>,
    /// The files open in the screens' tabs, by the screens' keys, which outlast the plugins as
    /// they load again.
    tabs: HashMap<ScreenKey, Tabs>,
}

/// The sizes and modified times of Luau files, by their paths in the game's folder.
type LuauFiles = BTreeMap<String, (u64, Option<std::time::SystemTime>)>;

/// A plugin, loaded or failing to.
pub struct Plugin {
    /// Its folder in the game's, such as `.editor/story`.
    pub folder: String,
    /// What it's called: its `name`, or its folder's while it hasn't loaded.
    pub name: String,
    /// The plugin running, or why it isn't, which its screens show in their place.
    state: Result<Running, String>,
    /// Its screens, by id, which stay listed while it fails, so they show why.
    screens: Vec<Screen>,
    /// The files it opens, which stay too, so they open on its screens' errors.
    opens: Vec<Opener>,
}

struct Running {
    vm: PluginVm,
    /// The `editor` its functions are given.
    editor: Table,
    /// What lays out each of its screens, in their order.
    guis: Vec<Function>,
    /// What its documents check their changes with.
    checks: Rc<Vec<(String, Function)>>,
    /// The documents its screens' tabs have been given, by path, so a tab is given the same one
    /// each time.
    handles: HashMap<String, AnyUserData>,
}

/// A main screen a plugin adds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Screen {
    pub id: String,
    pub title: String,
}

impl Plugins {
    /// The plugins of the game in `folder`, found but not run.
    pub fn find(folder: &Path) -> Self {
        Self {
            folder: folder.to_owned(),
            found: find(folder),
            trust: Trust::Unknown,
            loaded: Vec::new(),
            stale: true,
            messages: Rc::default(),
            redraw: Rc::default(),
            documents: Rc::new(RefCell::new(Documents::new(folder))),
            luau: None,
            tabs: HashMap::new(),
        }
    }

    /// The files plugins edit.
    pub fn documents(&self) -> std::cell::Ref<'_, Documents> {
        self.documents.borrow()
    }

    /// The key of the screen at `index` among [`Plugins::screens`], as the top bar opens it,
    /// which its tabs' keys start with.
    fn own_key(&self, index: usize) -> Option<ScreenKey> {
        let (plugin, screen) = self.screens().nth(index)?;
        Some(format!("{}:{}", plugin.folder, screen.id))
    }

    /// The key of what the screen at `index` among [`Plugins::screens`] shows, the screen itself
    /// or a file in a tab of it, which changes made there are kept under.
    pub fn screen_key(&self, index: usize) -> Option<ScreenKey> {
        let key = self.own_key(index)?;
        let shown = self.tabs.get(&key).and_then(|tabs| tabs.shown.as_deref());
        Some(match shown {
            Some(path) => tab_key(&key, path),
            None => key,
        })
    }

    /// The screen, by its index among [`Plugins::screens`], that the file at `path` opens in:
    /// the one whose plugin's `opens` has the longest pattern that matches it, the first found of
    /// those as long.
    pub fn opener(&self, path: &str) -> Option<usize> {
        let mut found: Option<(usize, usize)> = None;
        for (index, (plugin, screen)) in self.screens().enumerate() {
            let patterns = plugin
                .opens
                .iter()
                .filter(|opener| opener.screen == screen.id);
            for Opener { pattern, .. } in patterns {
                let longer = found.is_none_or(|(length, _)| pattern.len() > length);
                if longer && plugin_documents::matches(pattern, path) {
                    found = Some((pattern.len(), index));
                }
            }
        }
        found.map(|(_, index)| index)
    }

    /// Opens the file at `path` in a tab of the screen it opens in, and shows the tab, returning
    /// the screen's index among [`Plugins::screens`].
    pub fn open_file(&mut self, path: &str) -> Result<usize, String> {
        let index = self
            .opener(path)
            .ok_or_else(|| format!("No plugin opens {path}."))?;
        let key = self.own_key(index).expect("the screen was just found");
        let mut documents = self.documents.borrow_mut();
        let path = documents.open(path)?;
        // As the tab's, so it shows the document's conflicts, and saves it.
        documents.set_screen(Some(tab_key(&key, &path)));
        let opened = documents.open(&path);
        documents.set_screen(None);
        opened?;
        let tabs = self.tabs.entry(key).or_default();
        if !tabs.files.contains(&path) {
            tabs.files.push(path.clone());
        }
        tabs.shown = Some(path);
        Ok(index)
    }

    /// The files open in tabs of the screen at `index`, in order, and which shows, if one does.
    pub fn tabs(&self, index: usize) -> (&[String], Option<&str>) {
        let tabs = self.own_key(index).and_then(|key| self.tabs.get(&key));
        tabs.map_or((&[], None), |tabs| (&tabs.files, tabs.shown.as_deref()))
    }

    /// Closes the tab of the file `path` on the screen at `index`, showing the one after it, or
    /// before it, or the screen itself if it was the last. Its document stays open, unsaved
    /// changes and all.
    pub fn close_tab(&mut self, index: usize, path: &str) {
        let Some(tabs) = self.own_key(index).and_then(|key| self.tabs.get_mut(&key)) else {
            return;
        };
        let Some(at) = tabs.files.iter().position(|file| file == path) else {
            return;
        };
        tabs.files.remove(at);
        if tabs.shown.as_deref() == Some(path) {
            let next = tabs.files.get(at).or(tabs.files.last());
            tabs.shown = next.cloned();
        }
    }

    /// Whether the document of the file `path` has unsaved changes.
    pub fn is_file_dirty(&self, path: &str) -> bool {
        let documents = self.documents.borrow();
        documents
            .get(path)
            .is_some_and(|document| document.is_dirty())
    }

    /// Saves the document of the file `path`, and tells whether it saved.
    pub fn save_file(&mut self, path: &str) -> bool {
        let mut documents = self.documents.borrow_mut();
        let saved = documents.save(path);
        let message = match &saved {
            Ok(()) => (Level::Info, format!("Saved {path}")),
            Err(err) => (Level::Error, format!("Couldn't save {path}: {err}")),
        };
        self.messages.borrow_mut().push(message);
        saved.is_ok()
    }

    /// Drops the unsaved changes to the document of the file `path`.
    pub fn discard(&mut self, path: &str) {
        self.documents.borrow_mut().discard(path);
    }

    /// The tabs of the screen at `index`, along its top, if it has files open in tabs: the
    /// screen itself, then each file. Returns the file whose tab was asked to close, if one was.
    pub fn tabs_ui(&mut self, ui: &mut egui::Ui, index: usize) -> Option<String> {
        let key = self.own_key(index)?;
        let (_, screen) = self.screens().nth(index)?;
        let title = screen.title.clone();
        let tabs = self.tabs.get(&key)?;
        if tabs.files.is_empty() {
            return None;
        }
        let documents = self.documents.borrow();
        let dirty = |key: &str| {
            if documents.is_screen_dirty(key) {
                "*"
            } else {
                ""
            }
        };
        let mut show = None;
        let mut close = None;
        let reveal = tabs.revealed.as_ref() != Some(&tabs.shown);
        // In a strip that scrolls sideways, by the wheel too, as more tabs than fit across would
        // otherwise widen the row, and the screen under it with the row.
        ui.scope(|ui| {
            ui.style_mut().always_scroll_the_only_direction = true;
            egui::ScrollArea::horizontal()
                .id_salt(("plugin tabs", &key))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let own = format!("{title}{}", dirty(&key));
                        let label = ui.selectable_label(tabs.shown.is_none(), own);
                        if label.clicked() {
                            show = Some(None);
                        }
                        if reveal && tabs.shown.is_none() {
                            label.scroll_to_me(None);
                        }
                        ui.separator();
                        for path in &tabs.files {
                            let name = path.rsplit('/').next().unwrap_or(path);
                            let is_dirty = documents.get(path).is_some_and(|doc| doc.is_dirty());
                            let name = if is_dirty {
                                format!("{name}*")
                            } else {
                                name.to_owned()
                            };
                            let shown = tabs.shown.as_ref() == Some(path);
                            let label = ui.selectable_label(shown, name).on_hover_text(path);
                            if label.clicked() {
                                show = Some(Some(path.clone()));
                            }
                            let closing = ui.small_button("✖").on_hover_text("Close the file");
                            if closing.clicked() {
                                close = Some(path.clone());
                            }
                            // Its close button with it.
                            if reveal && shown {
                                label.union(closing).scroll_to_me(None);
                            }
                            ui.separator();
                        }
                    });
                });
        });
        ui.separator();
        drop(documents);
        if let Some(tabs) = self.tabs.get_mut(&key) {
            if reveal {
                tabs.revealed = Some(tabs.shown.clone());
            }
            if let Some(shown) = show {
                tabs.shown = shown;
            }
        }
        close
    }

    /// Undoes the last change made from the screen at `index`.
    pub fn undo(&mut self, index: usize) {
        if let Some(key) = self.screen_key(index) {
            self.documents.borrow_mut().undo(&key);
        }
    }

    /// Makes the last change undone from the screen at `index` again.
    pub fn redo(&mut self, index: usize) {
        if let Some(key) = self.screen_key(index) {
            self.documents.borrow_mut().redo(&key);
        }
    }

    /// Ends the changes being made to documents, as a frame ends with nothing held or typed.
    pub fn end_changes(&mut self) {
        self.documents.borrow_mut().end_changes();
    }

    /// Saves the documents what the screen at `index` shows has opened or changed, the screen
    /// itself or a file in a tab of it, or every one with unsaved changes.
    pub fn save(&mut self, index: Option<usize>) {
        let key = index.and_then(|index| self.screen_key(index));
        if index.is_some() && key.is_none() {
            return;
        }
        self.documents.borrow_mut().save_all(key.as_deref());
    }

    /// Whether any document has unsaved changes.
    pub fn is_dirty(&self) -> bool {
        self.documents.borrow().is_dirty()
    }

    /// Whether a document the screen at `index` has opened or changed, itself or in a tab of it,
    /// has unsaved changes.
    pub fn is_screen_dirty(&self, index: usize) -> bool {
        let Some(key) = self.own_key(index) else {
            return false;
        };
        let documents = self.documents.borrow();
        let files = self.tabs.get(&key).map_or(&[][..], |tabs| &tabs.files);
        documents.is_screen_dirty(&key)
            || files
                .iter()
                .any(|path| documents.is_screen_dirty(&tab_key(&key, path)))
    }

    /// The names of the documents with unsaved changes, for asking whether to save them.
    pub fn dirty_names(&self) -> Vec<String> {
        let documents = self.documents.borrow();
        let dirty = documents
            .documents()
            .iter()
            .filter(|document| document.is_dirty());
        dirty.map(|document| document.name().to_owned()).collect()
    }

    /// Reads documents again whose files changed on disk, as the game's folder changes.
    pub fn reload_documents(&mut self) {
        self.documents.borrow_mut().reload_changed();
    }

    /// The plugins' folders, as paths in the game's folder, such as `.editor/story`.
    pub fn found(&self) -> &[String] {
        &self.found
    }

    pub fn trust(&self) -> Trust {
        self.trust
    }

    /// The plugins loaded, or failing to.
    pub fn loaded(&self) -> &[Plugin] {
        &self.loaded
    }

    /// Finds the plugins again, and loads them again the next frame if they may run.
    pub fn reload(&mut self) {
        self.found = find(&self.folder);
        self.stale = true;
    }

    /// Loads the plugins again, as [`Plugins::reload`] does, if a Luau file in the game's folder,
    /// theirs included, has changed since they last loaded: one of the modules they may read, but
    /// not a document they edit, whose changes they see as they ask for its data, unless one of
    /// them required it as a module too, as a story's screen may require the story whose files it
    /// edits.
    pub fn reload_if_changed(&mut self) {
        let now = luau_files(&self.folder);
        let documents = self.documents.borrow();
        let required = |path: &str| {
            let mut running = (self.loaded.iter()).filter_map(|plugin| plugin.state.as_ref().ok());
            running.any(|running| running.vm.required(path))
        };
        let read = |files: &LuauFiles| {
            files
                .iter()
                .filter(|(path, _)| documents.get(path).is_none() || required(path))
                .map(|(path, file)| (path.clone(), *file))
                .collect::<Vec<_>>()
        };
        let changed = self
            .luau
            .as_ref()
            .is_none_or(|then| read(then) != read(&now));
        drop(documents);
        if changed {
            self.reload();
        }
    }

    /// Trusts the game's folder, as the person asked, remembering it in `ctx`'s saves, and runs
    /// its plugins the next frame.
    pub fn trust_folder(&mut self, ctx: &Context) {
        self.trust = Trust::Trusted;
        self.stale = true;
        let Some(folder) = canonical(&self.folder) else {
            return;
        };
        let mut trusted = trusted(ctx);
        if !trusted.contains(&folder) {
            trusted.push(folder);
            let list = trusted.into_iter().map(Value::String).collect();
            if let Err(err) = ctx.saves().write(TRUSTED, &Value::List(list)) {
                self.messages.borrow_mut().push((
                    Level::Warning,
                    format!("Couldn't remember that the folder is trusted: {err}"),
                ));
            }
        }
    }

    /// Doesn't run the plugins until the game is opened again.
    pub fn decline(&mut self) {
        self.trust = Trust::Declined;
    }

    /// Settles whether the plugins may run, and loads them if they may and they're stale, as each
    /// frame begins.
    pub fn prepare(&mut self, ctx: &Context) {
        if self.found.is_empty() {
            self.loaded.clear();
            return;
        }
        if self.trust == Trust::Unknown {
            self.trust = if is_trusted(ctx, &self.folder) {
                Trust::Trusted
            } else {
                Trust::Asking
            };
        }
        if self.trust == Trust::Trusted && std::mem::take(&mut self.stale) {
            self.load(ctx);
        }
    }

    /// Loads every plugin found, each in a VM of its own, in place of those loaded before. One
    /// that fails keeps the screens it had, which show why.
    fn load(&mut self, ctx: &Context) {
        self.luau = Some(luau_files(&self.folder));
        let before = std::mem::take(&mut self.loaded);
        self.loaded = self
            .found
            .iter()
            .map(|folder| {
                let before = before.iter().find(|plugin| plugin.folder == *folder);
                let shared = Shared {
                    messages: &self.messages,
                    redraw: &self.redraw,
                    documents: &self.documents,
                };
                let plugin = Plugin::load(ctx, &self.folder, folder, before, shared);
                let name = &plugin.name;
                let message = match &plugin.state {
                    Err(err) => Some((Level::Error, format!("The plugin {name} failed: {err}"))),
                    Ok(_) if before.is_some_and(|before| before.state.is_err()) => {
                        Some((Level::Info, format!("The plugin {name} runs again.")))
                    }
                    Ok(_) => None,
                };
                self.messages.borrow_mut().extend(message);
                plugin
            })
            .collect();
    }

    /// The screens of the plugins loaded, in order, with the plugin each is from.
    pub fn screens(&self) -> impl Iterator<Item = (&Plugin, &Screen)> {
        self.loaded
            .iter()
            .flat_map(|plugin| plugin.screens.iter().map(move |screen| (plugin, screen)))
    }

    /// Lays out the screen at `index` among [`Plugins::screens`], or the error stopping its
    /// plugin. A plugin whose screen fails stops, until it's loaded again.
    pub fn screen_ui(&mut self, ui: &mut egui::Ui, index: usize) {
        let found = self
            .loaded
            .iter()
            .enumerate()
            .flat_map(|(p, plugin)| (0..plugin.screens.len()).map(move |s| (p, s)))
            .nth(index);
        let Some((p, screen)) = found else {
            ui.weak("The plugin that added this screen isn't loaded.");
            return;
        };
        let key = self.screen_key(index).expect("the screen was just found");
        let shown = self.tabs(index).1.map(str::to_owned);
        self.conflict_bar(ui, &key);
        let plugin = &mut self.loaded[p];
        // Changes made as it's laid out are the screen's, or its tab's, to undo from it.
        self.documents.borrow_mut().set_screen(Some(key));
        let result = match &mut plugin.state {
            Ok(running) => {
                let shared = Shared {
                    messages: &self.messages,
                    redraw: &self.redraw,
                    documents: &self.documents,
                };
                match running.document(shown, shared) {
                    Ok(doc) => {
                        let gui = &running.guis[screen];
                        let args = (running.editor.clone(), doc);
                        let called = running.vm.call_gui::<()>(ui, gui, args);
                        called.map_err(|err| err.to_string())
                    }
                    Err(err) => Err(err.to_string()),
                }
            }
            Err(err) => {
                show_error(ui, &plugin.name, err);
                Ok(())
            }
        };
        self.documents.borrow_mut().set_screen(None);
        if let Err(err) = result {
            let name = &plugin.name;
            self.messages
                .borrow_mut()
                .push((Level::Error, format!("The plugin {name} failed: {err}")));
            plugin.state = Err(err);
            self.redraw.set(true);
        }
    }

    /// Asks, over the screen `key`, what to do about each document it has opened or changed
    /// whose file changed on disk while it had unsaved changes, so neither is lost unless the
    /// person chooses.
    fn conflict_bar(&mut self, ui: &mut egui::Ui, key: &str) {
        let conflicts = self.documents.borrow().conflicts(key);
        for path in conflicts {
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
            let mut documents = self.documents.borrow_mut();
            match answer {
                Some(true) => documents.replace(&path),
                Some(false) => documents.read_again(&path),
                None => {}
            }
        }
    }

    /// What plugins and their documents have written to Output since this was last asked.
    pub fn take_messages(&self) -> Vec<(Level, String)> {
        let mut messages = std::mem::take(&mut *self.messages.borrow_mut());
        messages.extend(self.documents.borrow_mut().take_messages());
        messages
    }

    /// Whether a plugin has asked for another frame since this was last asked.
    pub fn take_redraw(&self) -> bool {
        self.redraw.take()
    }
}

/// What every plugin shares with the editor.
#[derive(Clone, Copy)]
struct Shared<'a> {
    /// What plugins write to Output.
    messages: &'a Rc<RefCell<Vec<(Level, String)>>>,
    /// Whether a plugin has asked for another frame.
    redraw: &'a Rc<Cell<bool>>,
    documents: &'a Rc<RefCell<Documents>>,
}

impl Running {
    /// The document of the file `path` for a screen's `gui`, or nil if it shows no file.
    fn document(&mut self, path: Option<String>, shared: Shared<'_>) -> mlua::Result<LuaValue> {
        let Some(path) = path else {
            return Ok(LuaValue::Nil);
        };
        if let Some(handle) = self.handles.get(&path) {
            return Ok(LuaValue::UserData(handle.clone()));
        }
        let handle = self.vm.lua().create_userdata(Handle {
            path: path.clone(),
            documents: Rc::clone(shared.documents),
            checks: Rc::clone(&self.checks),
            messages: Rc::clone(shared.messages),
        })?;
        self.handles.insert(path, handle.clone());
        Ok(LuaValue::UserData(handle))
    }
}

impl Plugin {
    /// Loads the plugin in `folder`, a folder of the game's in `game`, giving it what it shares
    /// with the editor. If it fails, it keeps the name, screens and openers it had `before`, if
    /// it was loaded before.
    fn load(
        ctx: &Context,
        game: &Path,
        folder: &str,
        before: Option<&Plugin>,
        shared: Shared<'_>,
    ) -> Self {
        let mut plugin = Self {
            folder: folder.to_owned(),
            name: before.map_or_else(
                || folder.rsplit('/').next().unwrap_or(folder).to_owned(),
                |before| before.name.clone(),
            ),
            state: Err(String::new()),
            screens: before
                .map(|before| before.screens.clone())
                .unwrap_or_default(),
            opens: before
                .map(|before| before.opens.clone())
                .unwrap_or_default(),
        };
        let path = format!("{folder}/plugin.luau");
        let loaded = PluginVm::load(ctx, game, &path)
            .map_err(|err| err.to_string())
            .and_then(|(vm, returned)| {
                let table = match returned {
                    LuaValue::Table(table) => table,
                    other => {
                        return Err(format!(
                            "{path} returns a {}, not a table of what the plugin adds",
                            other.type_name()
                        ));
                    }
                };
                let declared = read_plugin(&table).map_err(|err| format!("{path}: {err}"))?;
                plugin.name = declared.name.clone();
                let (screens, guis) = declared.screens.into_iter().unzip();
                plugin.screens = screens;
                plugin.opens = declared.opens;
                let checks = Rc::new(declared.checks);
                let editor = editor_api(vm.lua(), &declared.name, &checks, shared)
                    .map_err(|err| err.to_string())?;
                Ok(Running {
                    vm,
                    editor,
                    guis,
                    checks,
                    handles: HashMap::new(),
                })
            });
        plugin.state = loaded;
        plugin
    }

    /// Why the plugin isn't running, if it isn't.
    pub fn error(&self) -> Option<&str> {
        self.state.as_ref().err().map(String::as_str)
    }
}

/// What the plugin whose `plugin.luau` returned `table` adds.
fn read_plugin(table: &Table) -> Result<Declared, String> {
    let err = |err: mlua::Error| err.to_string();
    for pair in table.pairs::<LuaValue, LuaValue>() {
        let (key, _) = pair.map_err(err)?;
        let known = key
            .as_string()
            .and_then(|key| key.to_str().ok())
            .is_some_and(|key| FIELDS.contains(&&*key));
        if !known {
            let key = key.to_string().map_err(err)?;
            let fields = FIELDS.join("`, `");
            return Err(format!("a plugin has `{fields}`, not `{key}`"));
        }
    }
    let name: String = table
        .get::<Option<String>>("name")
        .map_err(|err| format!("`name`: {err}"))?
        .ok_or("a plugin has a `name`, which the editor calls it")?;
    let api: u32 = table
        .get::<Option<u32>>("api")
        .map_err(|err| format!("`api`: {err}"))?
        .ok_or("a plugin says which version of the editor's API it's for, in `api`")?;
    if api > API || api == 0 {
        return Err(format!(
            "it's for version {api} of the editor's API, and this editor has version {API}"
        ));
    }
    let mut screens = BTreeMap::new();
    let listed: Option<Table> = table
        .get("screens")
        .map_err(|err| format!("`screens`: {err}"))?;
    if let Some(listed) = listed {
        for pair in listed.pairs::<String, Table>() {
            let (id, screen) = pair.map_err(|err| format!("`screens`: {err}"))?;
            let at = |err: mlua::Error| format!("`screens.{id}`: {err}");
            let title: Option<String> = screen.get("title").map_err(at)?;
            let gui: Option<Function> = screen.get("gui").map_err(at)?;
            let gui = gui.ok_or_else(|| format!("`screens.{id}` has no `gui` to lay it out"))?;
            let title = title.unwrap_or_else(|| id.clone());
            screens.insert(id.clone(), (Screen { id, title }, gui));
        }
    }
    let mut opens = Vec::new();
    let listed: Option<Table> = table
        .get("opens")
        .map_err(|err| format!("`opens`: {err}"))?;
    if let Some(listed) = listed {
        for pair in listed.pairs::<String, String>() {
            let (pattern, screen) = pair.map_err(|err| format!("`opens`: {err}"))?;
            if !screens.contains_key(&screen) {
                return Err(format!(
                    "`opens[\"{pattern}\"]` is `{screen}`, which isn't one of the plugin's \
                     `screens`"
                ));
            }
            opens.push(Opener { pattern, screen });
        }
    }
    opens.sort_by(|a, b| a.pattern.cmp(&b.pattern));
    let mut checks = Vec::new();
    let listed: Option<Table> = table
        .get("checks")
        .map_err(|err| format!("`checks`: {err}"))?;
    if let Some(listed) = listed {
        for pair in listed.pairs::<String, Function>() {
            checks.push(pair.map_err(|err| format!("`checks`: {err}"))?);
        }
    }
    checks.sort_by(|(a, _), (b, _)| a.cmp(b));
    Ok(Declared {
        name,
        screens: screens.into_values().collect(),
        opens,
        checks,
    })
}

/// The `editor` the functions of the plugin `name` in `lua` are given, with its `checks`: what
/// they can ask of the editor.
fn editor_api(
    lua: &mlua::Lua,
    name: &str,
    checks: &Rc<Vec<(String, Function)>>,
    shared: Shared<'_>,
) -> mlua::Result<Table> {
    let Shared {
        messages,
        redraw,
        documents,
    } = shared;
    let editor = lua.create_table()?;
    editor.set("open", {
        let documents = Rc::clone(documents);
        let messages = Rc::clone(messages);
        let checks = Rc::clone(checks);
        lua.create_function(move |_, path: String| {
            let path = documents
                .borrow_mut()
                .open(&path)
                .map_err(mlua::Error::runtime)?;
            Ok(Handle {
                path,
                documents: Rc::clone(&documents),
                checks: Rc::clone(&checks),
                messages: Rc::clone(&messages),
            })
        })?
    })?;
    editor.set("print", {
        let messages = Rc::clone(messages);
        let name = name.to_owned();
        lua.create_function(move |_, args: mlua::MultiValue| {
            let words: Vec<String> = args
                .iter()
                .map(|value| value.to_string())
                .collect::<mlua::Result<_>>()?;
            let text = format!("[{name}] {}", words.join(" "));
            messages.borrow_mut().push((Level::Info, text));
            Ok(())
        })?
    })?;
    editor.set("redraw", {
        let redraw = Rc::clone(redraw);
        lua.create_function(move |_, ()| {
            redraw.set(true);
            Ok(())
        })?
    })?;
    editor.set_readonly(true);
    Ok(editor)
}

/// The key of the tab of the file `path` on the screen `key`.
fn tab_key(key: &str, path: &str) -> ScreenKey {
    format!("{key}:{path}")
}

/// Shows why the plugin `name` isn't running, in place of its screen.
fn show_error(ui: &mut egui::Ui, name: &str, err: &str) {
    ui.colored_label(
        ui.visuals().error_fg_color,
        format!("The plugin {name} stopped:"),
    );
    ui.monospace(err);
    ui.weak("It loads again as the game's files change, or from Project > Read Files Again.");
}

/// The plugins' folders in the game's `folder`: each folder in its `.editor` with a
/// `plugin.luau`, as a path in the game's folder, in order.
fn find(folder: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(folder.join(FOLDER)) else {
        return Vec::new();
    };
    let mut found: Vec<String> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.path().join("plugin.luau").is_file())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .map(|name| format!("{FOLDER}/{name}"))
        .collect();
    found.sort();
    found
}

/// The Luau files in `folder`, eight folders deep, those in folders whose names start with `.`
/// included, by their paths in it, with `/` between folders.
fn luau_files(folder: &Path) -> LuauFiles {
    fn visit(path: &Path, at: &str, depth: usize, files: &mut LuauFiles) {
        let Ok(read) = fs::read_dir(path) else {
            return;
        };
        for entry in read.filter_map(Result::ok) {
            let (Ok(meta), Ok(name)) = (entry.metadata(), entry.file_name().into_string()) else {
                continue;
            };
            let inside = if at.is_empty() {
                name.clone()
            } else {
                format!("{at}/{name}")
            };
            if meta.is_dir() {
                if depth < 8 {
                    visit(&entry.path(), &inside, depth + 1, files);
                }
            } else if name.ends_with(".luau") {
                files.insert(inside, (meta.len(), meta.modified().ok()));
            }
        }
    }
    let mut files = LuauFiles::new();
    visit(folder, "", 0, &mut files);
    files
}

/// `folder` made canonical, as trust remembers it.
fn canonical(folder: &Path) -> Option<String> {
    Some(fs::canonicalize(folder).ok()?.display().to_string())
}

/// The folders trusted, as `ctx`'s saves remember them.
fn trusted(ctx: &Context) -> Vec<String> {
    match ctx.saves().read(TRUSTED) {
        Ok(Some(Value::List(folders))) => folders
            .into_iter()
            .filter_map(|folder| match folder {
                Value::String(folder) => Some(folder),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Whether the plugins of the game in `folder` may run without asking: it's trusted, or one of
/// the repository's examples.
fn is_trusted(ctx: &Context, folder: &Path) -> bool {
    let Some(folder) = canonical(folder) else {
        return false;
    };
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let is_example = canonical(&examples).is_some_and(|examples| {
        Path::new(&folder).starts_with(&examples) && Path::new(&folder) != Path::new(&examples)
    });
    is_example || trusted(ctx).contains(&folder)
}
