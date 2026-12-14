//! The FileSystem dock: the files in the game's folder, its plugins' among them, though not other
//! hidden ones, whose names start with `.`. Double-clicking a scene opens it, and
//! dragging one into the viewport or onto a node of the Scene dock places it there. Dragging a
//! model file into a 3D view in the viewport adds a model node showing it. Double-clicking a song
//! opens it in the Music screen, and any other Luau file in the Script screen. A file a plugin of
//! the game's opens, by its `opens`, opens in a tab of the plugin's screen instead, and its menu
//! still opens it in the Script screen.

use wingine::gui::egui;

use crate::{
    plugins,
    project::{Entry, is_model_file},
    theme,
};

/// A scene file being dragged, by its path in the project.
pub struct ScenePath(pub String);

/// A model file being dragged, by its path in the project.
pub struct ModelPath(pub String);

/// What the dock asks of the editor.
pub enum Action {
    /// Open the scene file at this path.
    Open(String),
    /// Open the script at this path in the Script screen.
    OpenScript(String),
    /// Open the song at this path in the Music screen.
    OpenSong(String),
    /// Open the file at this path in a tab of the plugin's screen that opens it.
    OpenInPlugin(String),
    /// Place the scene file at this path in the open scene.
    Instance(String),
    /// Read the folder again.
    Refresh,
}

/// How the dock says a file opens elsewhere than where the editor opens files of its kind.
pub struct Opens {
    /// What the file says when the pointer rests on it, as "Opens in 🔌 Cards".
    pub hint: String,
    /// The file's menu's button that opens it there, as "Open in 🔌 Cards".
    pub button: String,
}

impl Opens {
    /// Opening in a tab of the plugin's screen titled `title`.
    pub fn in_plugin(title: &str) -> Self {
        Self {
            hint: format!("Opens in 🔌 {title}"),
            button: format!("Open in 🔌 {title}"),
        }
    }
}

#[derive(Default)]
pub struct FileSystem {
    filter: String,
    /// The file last clicked.
    selected: Option<String>,
}

impl FileSystem {
    /// Lays out the dock, of the game `name`'s `files`, where `opener` says how a file opens
    /// elsewhere, by its path, if it does, as in the screen of a plugin of the game's.
    /// Double-clicking such a file asks for [`Action::OpenInPlugin`].
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        name: &str,
        files: &[Entry],
        opener: &dyn Fn(&str) -> Option<Opens>,
    ) -> Option<Action> {
        let mut action = None;
        ui.horizontal(|ui| {
            ui.strong("FileSystem");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .small_button("⟳")
                    .on_hover_text("Read the folder again")
                    .clicked()
                {
                    action = Some(Action::Refresh);
                }
            });
        });
        ui.add(
            egui::TextEdit::singleline(&mut self.filter)
                .hint_text("Filter files")
                .desired_width(f32::INFINITY),
        );
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                egui::CollapsingHeader::new(format!("📁 {name}"))
                    .id_salt("project folder")
                    .default_open(true)
                    .show(ui, |ui| {
                        let filter = self.filter.to_lowercase();
                        for entry in files {
                            self.entry(ui, entry, &filter, opener, &mut action);
                        }
                    });
            });
        action
    }

    fn entry(
        &mut self,
        ui: &mut egui::Ui,
        entry: &Entry,
        filter: &str,
        opener: &dyn Fn(&str) -> Option<Opens>,
        action: &mut Option<Action>,
    ) {
        if !matches(entry, filter) {
            return;
        }
        if let Some(children) = &entry.children {
            let folder = egui::CollapsingHeader::new(format!("📁 {}", entry.name))
                .id_salt(&entry.path)
                // While filtering, show what matched.
                .open((!filter.is_empty()).then_some(true))
                .show(ui, |ui| {
                    for child in children {
                        self.entry(ui, child, filter, opener, action);
                    }
                });
            if entry.path == plugins::FOLDER {
                folder.header_response.on_hover_text(
                    "The game's editor plugins, which it leaves out as it's exported",
                );
            }
            return;
        }
        let is_scene = entry.name.ends_with(".scene.luau");
        let is_model = is_model_file(&entry.name);
        let is_luau = entry.name.ends_with(".luau");
        let opens_in = opener(&entry.path);
        let selected = self.selected.as_deref() == Some(entry.path.as_str());
        let response = ui
            .horizontal(|ui| {
                ui.label(theme::file_icon(&entry.name));
                let label = ui.selectable_label(selected, &entry.name);
                if is_scene || is_model {
                    label.interact(egui::Sense::click_and_drag())
                } else {
                    label
                }
            })
            .inner;
        if is_model {
            response.dnd_set_drag_payload(ModelPath(entry.path.clone()));
            dragged_name(ui, &response, &entry.name);
        }
        if response.clicked() {
            self.selected = Some(entry.path.clone());
        }
        let path = || entry.path.clone();
        if opens_in.is_some() && response.double_clicked() {
            *action = Some(Action::OpenInPlugin(path()));
        } else if is_scene && response.double_clicked() {
            *action = Some(Action::Open(path()));
        } else if entry.name.ends_with(".song.luau") && response.double_clicked() {
            *action = Some(Action::OpenSong(path()));
        } else if is_luau && response.double_clicked() {
            *action = Some(Action::OpenScript(path()));
        }
        if is_scene {
            response.dnd_set_drag_payload(ScenePath(path()));
            dragged_name(ui, &response, &entry.name);
        }
        let response = match &opens_in {
            Some(opens) => response.on_hover_text(&opens.hint),
            None => response,
        };
        if is_scene || opens_in.is_some() {
            response.context_menu(|ui| {
                if let Some(opens) = &opens_in
                    && ui.button(&opens.button).clicked()
                {
                    *action = Some(Action::OpenInPlugin(path()));
                }
                if is_scene {
                    if ui.button("Open").clicked() {
                        *action = Some(Action::Open(path()));
                    }
                    if ui.button("Instance in the open scene").clicked() {
                        *action = Some(Action::Instance(path()));
                    }
                }
                if opens_in.is_some() && is_luau && ui.button("Open as a Script").clicked() {
                    *action = Some(Action::OpenScript(path()));
                }
            });
        }
    }
}

/// The name of the file being dragged, by the pointer, while `response`'s drags it.
fn dragged_name(ui: &egui::Ui, response: &egui::Response, name: &str) {
    if response.dragged()
        && let Some(pointer) = ui.ctx().pointer_interact_pos()
    {
        egui::Area::new(ui.make_persistent_id("dragged file"))
            .order(egui::Order::Tooltip)
            .fixed_pos(pointer + egui::vec2(12.0, 4.0))
            .interactable(false)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| ui.label(name));
            });
    }
}

/// Whether `entry`, or something inside it, has `filter` in its name.
fn matches(entry: &Entry, filter: &str) -> bool {
    filter.is_empty()
        || entry.name.to_lowercase().contains(filter)
        || entry
            .children
            .as_ref()
            .is_some_and(|children| children.iter().any(|child| matches(child, filter)))
}
