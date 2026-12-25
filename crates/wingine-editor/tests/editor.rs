//! Tests for the editor, driven through `Simulation` as the examples' games are: by clicking its
//! widgets by their labels, typing, and pressing keys.

use std::{
    f32::consts::FRAC_PI_2,
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::{Duration, Instant, SystemTime},
};

use wingine::{
    Redraw, WindowConfig,
    audio::Sound,
    graphics::{Blend, Color, Fog, Highlights, Sky, SunShadows},
    headless::{Headless, Simulation},
    input::{Key, MouseButton},
    music::{Pitch, SongFile},
    scene::{
        Assets, Clip, Interpolation, KeyValue, Keys, KindDef, MeshDef, Placement3, Property,
        SceneFile, Shape, TileLayerDef, Value,
    },
};
use wingine_editor::{
    Editor, clips,
    docks::{output::Level, tiles::TileTool},
    document::{Timeline, View},
    edit,
    editor::{BottomTab, MainScreen},
    lsp::{self, Severity},
    play::Play,
    project::AssetCache,
    songs,
    viewport::Tool,
};

fn examples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples")
}

/// A copy of the example game `name` in a folder of the test's own, to change.
fn copy_of(name: &str, test: &str) -> PathBuf {
    let to = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("editor")
        .join(test);
    let _ = fs::remove_dir_all(&to);
    copy_folder(&examples().join(name), &to);
    to
}

fn copy_folder(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_folder(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn editor(folder: Option<PathBuf>) -> Simulation<Editor> {
    let config = WindowConfig {
        width: 1600,
        height: 900,
        redraw: Redraw::OnDemand,
        ..Default::default()
    };
    let mut simulation = Simulation::new(&config, |ctx| Ok(Editor::new(ctx, folder)))
        .expect("a GPU adapter is available");
    simulation.run_frames(2);
    simulation
}

/// The editor with the garden's scene open.
fn garden(folder: PathBuf) -> Simulation<Editor> {
    let mut simulation = editor(Some(folder));
    simulation
        .game_mut()
        .open_scene("garden.scene.luau")
        .unwrap();
    simulation.run_frames(2);
    simulation
}

/// Runs the frames the editor wants until it wants none, as its window would before it waits
/// for input, and how many that was.
///
/// # Panics
///
/// If it still wants frames after two seconds' worth.
fn settle(simulation: &mut Simulation<Editor>) -> u32 {
    let mut frames = 0;
    while simulation.next_frame_in().is_some() {
        assert!(frames < 120, "the editor still wants frames");
        simulation.step();
        frames += 1;
    }
    frames
}

/// Runs frames as the editor's window would, until `done` is true of the editor: when it wants
/// one, and otherwise not until another thread wakes it, as luau-lsp, a game played and the
/// project's watcher do when there's something new. Frames it wants later run at once, since a
/// simulation's time is its own.
///
/// # Panics
///
/// After 30 seconds.
fn wait_for(simulation: &mut Simulation<Editor>, what: &str, done: impl Fn(&Editor) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !done(simulation.game()) {
        let lines = simulation.game().output().lines();
        let script = simulation.game().scripts().script();
        let text = script.map(|script| (&script.text, &script.diagnostics));
        assert!(
            Instant::now() < deadline,
            "waited for {what}: {lines:?}\n{text:#?}"
        );
        if simulation.next_frame_in().is_some() {
            simulation.step();
        } else {
            thread::sleep(Duration::from_millis(10));
        }
    }
}

fn file(simulation: &Simulation<Editor>) -> &SceneFile {
    simulation.game().document().unwrap().file()
}

/// The node of the open scene at `names`.
fn node<'a>(simulation: &'a Simulation<Editor>, names: &str) -> &'a wingine::scene::NodeDef {
    let file = file(simulation);
    edit::node(file, &edit::path_of(file, names)).unwrap()
}

fn selected_name(simulation: &Simulation<Editor>) -> Option<String> {
    let document = simulation.game().document()?;
    let path = document.selected.as_ref()?;
    edit::name_path(document.file(), path)
}

/// Presses `key` with Control held.
fn control(simulation: &mut Simulation<Editor>, key: Key) {
    simulation.key_down(Key::LeftControl);
    simulation.tap(key);
    simulation.key_up(Key::LeftControl);
    simulation.step();
}

/// Double-clicks the widget labelled `label`, long enough after any click before it that egui
/// doesn't count that one in, as part of a triple click.
fn double_click_gui(simulation: &mut Simulation<Editor>, label: &str) {
    simulation.run_frames(40);
    simulation.click_gui(label);
    simulation.click_gui(label);
}

/// Presses the left button at `from`, moves to `to` over a few frames, as a hand does, and lets
/// go there.
fn drag(simulation: &mut Simulation<Editor>, from: [f32; 2], to: [f32; 2]) {
    simulation.move_mouse(from[0], from[1]);
    simulation.mouse_down(MouseButton::Left);
    simulation.step();
    for i in 1..=6 {
        let t = i as f32 / 6.0;
        simulation.move_mouse(
            from[0] + (to[0] - from[0]) * t,
            from[1] + (to[1] - from[1]) * t,
        );
        simulation.step();
    }
    simulation.mouse_up(MouseButton::Left);
    simulation.run_frames(2);
}

fn middle(rect: wingine::math::Rect) -> [f32; 2] {
    [rect.x + rect.w / 2.0, rect.y + rect.h / 2.0]
}

/// The editor with the RPG's village open, and its layer `floor` selected, in a copy of the game
/// of the test's own.
fn village(test: &str) -> Simulation<Editor> {
    let mut simulation = editor(Some(copy_of("rpg", test)));
    simulation
        .game_mut()
        .open_scene("maps/village.scene.luau")
        .unwrap();
    simulation.run_frames(2);
    select(&mut simulation, "map/floor");
    simulation
}

fn select(simulation: &mut Simulation<Editor>, names: &str) {
    let path = edit::path_of(file(simulation), names);
    simulation
        .game_mut()
        .document_mut()
        .unwrap()
        .select(Some(path));
    simulation.run_frames(2);
}

fn floor(simulation: &Simulation<Editor>) -> &TileLayerDef {
    match &node(simulation, "map/floor").kind {
        KindDef::TileLayer(layer) => layer,
        _ => panic!("the floor is a tile layer"),
    }
}

/// The tile in `cell` of the village's floor.
fn floor_cell(simulation: &Simulation<Editor>, cell: [i32; 2]) -> Option<String> {
    edit::cell(floor(simulation), cell).map(str::to_owned)
}

/// The middle of `cell` of the village's map, in the window.
fn cell_middle(simulation: &Simulation<Editor>, [column, row]: [i32; 2]) -> [f32; 2] {
    simulation
        .game()
        .scene_to_window([column as f32 * 16.0 + 8.0, row as f32 * 16.0 + 8.0])
        .unwrap()
}

/// Clicks the tile `name` in the Tiles panel's palette, at the bottom, rather than its line in the
/// layer's legend in the Inspector.
fn choose_tile(simulation: &mut Simulation<Editor>, name: &str) {
    let rects = simulation.gui_rects(name);
    let tile = rects
        .iter()
        .max_by(|a, b| a.y.total_cmp(&b.y))
        .unwrap_or_else(|| panic!("no tile `{name}`"));
    let [x, y] = middle(*tile);
    simulation.click(MouseButton::Left, x, y);
    simulation.step();
    assert_eq!(simulation.game().tiles().tile.as_deref(), Some(name));
}

#[test]
fn double_clicking_a_scene_opens_it_in_a_tab() {
    let mut simulation = editor(Some(examples().join("garden")));
    assert!(simulation.gui_rect("garden.scene.luau").is_some());
    double_click_gui(&mut simulation, "garden.scene.luau");
    simulation.step();
    let document = simulation.game().document().expect("the scene is open");
    assert_eq!(document.path, "garden.scene.luau");
    assert!(document.preview.is_some());
    assert!(document.error.is_none(), "{:?}", document.error);
    // Its nodes are in the Scene dock.
    assert!(simulation.gui_rect("duck").is_some());
}

/// The errors in Output.
fn output_errors(simulation: &Simulation<Editor>) -> Vec<String> {
    let lines = simulation.game().output().lines();
    lines
        .iter()
        .filter(|line| line.level == Level::Error)
        .map(|line| line.text.clone())
        .collect()
}

#[test]
#[cfg_attr(
    not(debug_assertions),
    ignore = "only an editor built for development trusts the repository's examples"
)]
fn an_example_s_plugin_adds_a_screen_without_asking() {
    let mut simulation = editor(Some(examples().join("rpg")));
    simulation.run_frames(2);
    // The repository's examples are trusted, by an editor built without optimizations.
    assert!(simulation.gui_rect("Trust Folder").is_none());
    simulation.click_gui("🔌 Items");
    simulation.run_frames(2);
    assert_eq!(simulation.game().screen(), MainScreen::Plugin(0));
    assert!(simulation.gui_rect("Every Item").is_some());
    // The items, as `items.luau` defines them, with what they do.
    assert!(simulation.gui_rect("Swift Feather").is_some());
    assert!(
        simulation
            .gui_rect("A grey feather, light as air. Speed +3.")
            .is_some()
    );
    assert_eq!(output_errors(&simulation), Vec::<String>::new());
    // It draws only when something changes, as the rest of the editor does.
    settle(&mut simulation);
}

#[test]
fn a_game_s_plugins_run_only_once_its_folder_is_trusted() {
    let folder = copy_of("rpg", "plugins_trusted");
    let mut simulation = editor(Some(folder.clone()));
    simulation.run_frames(2);
    assert!(simulation.gui_rect("🔌 Items").is_none());
    simulation.click_gui("Not Now");
    simulation.run_frames(2);
    assert!(simulation.gui_rect("Trust Folder").is_none());
    assert!(simulation.gui_rect("🔌 Items").is_none());

    // Opened again, it asks again, and trusting it runs them.
    simulation.game_mut().open_project(&folder).unwrap();
    simulation.run_frames(2);
    simulation.click_gui("Trust Folder");
    simulation.run_frames(2);
    assert!(simulation.gui_rect("Trust Folder").is_none());
    simulation.click_gui("🔌 Items");
    simulation.run_frames(2);
    assert!(simulation.gui_rect("Swift Feather").is_some());

    // The editor remembers it.
    simulation.game_mut().open_project(&folder).unwrap();
    simulation.run_frames(2);
    assert!(simulation.gui_rect("Trust Folder").is_none());
    assert!(simulation.gui_rect("🔌 Items").is_some());
}

/// Runs frames as [`wait_for`] does, until the last laid out a widget labelled `label`.
fn wait_for_gui(simulation: &mut Simulation<Editor>, label: &str) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while simulation.gui_rect(label).is_none() {
        let lines = simulation.game().output().lines();
        assert!(Instant::now() < deadline, "waited for {label}: {lines:?}");
        if simulation.next_frame_in().is_some() {
            simulation.step();
        } else {
            thread::sleep(Duration::from_millis(10));
        }
    }
}

#[test]
fn plugins_load_again_as_the_game_changes_showing_errors_until_fixed() {
    let folder = copy_of("rpg", "plugins_reload");
    let mut simulation = editor(Some(folder.clone()));
    simulation.run_frames(2);
    simulation.click_gui("Trust Folder");
    simulation.run_frames(2);
    simulation.click_gui("🔌 Items");
    simulation.run_frames(2);
    assert!(simulation.gui_rect("Swift Feather").is_some());

    // The game's own module, which the plugin reads.
    let items = folder.join("items.luau");
    let original = fs::read_to_string(&items).unwrap();
    fs::write(&items, original.replace("Swift Feather", "Swift Plume")).unwrap();
    wait_for_gui(&mut simulation, "Swift Plume");

    // An error in it shows in the screen's place, naming the file and line, until it's fixed.
    let broken = original.replace("local items = {}", "local items = {} }");
    assert_eq!(broken.lines().nth(4), Some("local items = {} }"));
    fs::write(&items, broken).unwrap();
    wait_for_gui(&mut simulation, "The plugin Items stopped:");
    assert_eq!(simulation.game().screen(), MainScreen::Plugin(0));
    let plugins = simulation.game().plugins().unwrap();
    let error = plugins.loaded()[0].error().unwrap_or_default();
    assert!(error.contains("items:5:"), "{error}");
    fs::write(&items, &original).unwrap();
    wait_for_gui(&mut simulation, "Swift Feather");
    let lines = simulation.game().output().lines();
    assert!(
        lines
            .iter()
            .any(|line| line.text == "The plugin Items runs again."),
        "{lines:?}"
    );

    // The plugin's own files, in a folder the project's watcher leaves out.
    let plugin = folder.join(".editor/items/plugin.luau");
    let source = fs::read_to_string(&plugin).unwrap();
    fs::write(&plugin, source.replace("Every Item", "All the Items")).unwrap();
    wait_for_gui(&mut simulation, "All the Items");
}

#[test]
fn a_game_s_plugins_are_edited_as_scripts_from_the_file_system_dock() {
    let folder = copy_of("rpg", "plugins_as_scripts");
    // An image of the plugin's, which the game leaves out, and a hidden folder of another sort.
    fs::copy(
        folder.join("frame.png"),
        folder.join(".editor/items/look.png"),
    )
    .unwrap();
    fs::create_dir_all(folder.join(".notes")).unwrap();
    fs::write(folder.join(".notes/todo.luau"), "").unwrap();
    let mut simulation = editor(Some(folder.clone()));
    simulation.game_mut().scripts_mut().set_program(None);
    simulation.click_gui("Trust Folder");
    simulation.run_frames(2);
    assert!(simulation.gui_rect("📁 .editor").is_some());
    assert!(simulation.gui_rect("📁 .notes").is_none());
    // What panels offer scenes is only the game's.
    let images = &simulation.game().project().unwrap().listed().images;
    assert!(images.contains(&"frame.png".to_owned()), "{images:?}");
    assert!(
        !images.iter().any(|image| image.starts_with(".editor")),
        "{images:?}"
    );

    simulation.click_gui("📁 .editor");
    simulation.run_frames(2);
    simulation.click_gui("📁 items");
    double_click_gui(&mut simulation, "plugin.luau");
    simulation.run_frames(2);
    assert_eq!(simulation.game().screen(), MainScreen::Script);
    let plugin = folder.join(".editor/items/plugin.luau");
    let source = fs::read_to_string(&plugin).unwrap().replace("\r\n", "\n");
    assert_eq!(script_text(&simulation), source);

    // Saved there, it loads again.
    let at = source.find("Every Item").unwrap() + "Every ".len();
    let at = source[..at].chars().count();
    simulation.game_mut().scripts_mut().go_to(at);
    simulation.run_frames(2);
    simulation.type_text("Single ");
    simulation.run_frames(2);
    control(&mut simulation, Key::S);
    let saved = fs::read_to_string(&plugin).unwrap();
    let heading = saved.lines().find(|line| line.contains("heading"));
    assert_eq!(heading, Some("    ui:heading(\"Every Single Item\")"));
    simulation.click_gui("🔌 Items");
    wait_for_gui(&mut simulation, "Every Single Item");

    // A file added to the plugins' folder shows, though the project's watcher leaves it out.
    fs::write(folder.join(".editor/items/more.luau"), "return {}\n").unwrap();
    wait_for_gui(&mut simulation, "more.luau");
}

/// A plugin editing two documents: buttons that change the first, and a canvas whose drags
/// change the second, a change each frame.
const NOTES_PLUGIN: &str = r#"
local function gui(ui, editor)
    local a = editor.open("notes/a.luau")
    local b = editor.open("notes/b.luau")
    if ui:button("Add to A") then
        a:change(function(data)
            data.count = (data.count or 0) + 1
        end)
    end
    if ui:button("Overflow A") then
        a:change(function(data)
            data.count = 100
        end)
    end
    if ui:button("Mix A") then
        a:change(function(data)
            data[1] = "first"
        end)
    end
    ui:canvas({ label = "Drag B", height = 200 }, function(paint, input)
        if input.dragged_x ~= 0 then
            b:change(function(data)
                data.x = (data.x or 0) + input.dragged_x
            end)
        end
    end)
end

return {
    name = "Notes",
    api = 1,
    screens = { notes = { title = "Notes", gui = gui } },
    checks = {
        ["notes/*.luau"] = function(data)
            if (data.count or 0) > 99 then
                return "a count is at most 99"
            end
            return nil
        end,
    },
}
"#;

/// The plain values of the plugins' document at `path`.
fn document_value(simulation: &Simulation<Editor>, path: &str) -> Value {
    let plugins = simulation.game().plugins().unwrap();
    let documents = plugins.documents();
    documents.get(path).unwrap().value().clone()
}

/// Plain values: a table with strings for keys.
fn map(entries: &[(&str, f64)]) -> Value {
    Value::Map(
        entries
            .iter()
            .map(|(key, number)| (key.to_string(), Value::Number(*number)))
            .collect(),
    )
}

#[test]
fn plugins_edit_documents_with_undo_saving_and_conflicts() {
    let folder = copy_of("rpg", "plugins_documents");
    let notes = folder.join(".editor/notes");
    fs::create_dir_all(&notes).unwrap();
    fs::write(notes.join("plugin.luau"), NOTES_PLUGIN).unwrap();
    let mut simulation = editor(Some(folder.clone()));
    simulation.run_frames(2);
    simulation.click_gui("Trust Folder");
    simulation.run_frames(2);
    simulation.click_gui("🔌 Notes");
    simulation.run_frames(2);
    let empty = Value::List(Vec::new());
    assert_eq!(document_value(&simulation, "notes/a.luau"), empty);

    // A click is a change, and a drag, a change each frame, is one too.
    simulation.click_gui("Add to A");
    simulation.run_frames(2);
    let canvas = middle(simulation.gui_rect("Drag B").unwrap());
    drag(&mut simulation, canvas, [canvas[0] + 60.0, canvas[1]]);
    let dragged = document_value(&simulation, "notes/b.luau");
    assert!(
        matches!(&dragged, Value::Map(map) if map.contains_key("x")),
        "{dragged:?}"
    );
    assert_eq!(
        document_value(&simulation, "notes/a.luau"),
        map(&[("count", 1.0)])
    );
    assert!(simulation.gui_rect("🔌 Notes*").is_some());

    // Undo on the screen undoes its last change, in whichever document, then the one before.
    control(&mut simulation, Key::Z);
    assert_eq!(document_value(&simulation, "notes/b.luau"), empty);
    assert_eq!(
        document_value(&simulation, "notes/a.luau"),
        map(&[("count", 1.0)])
    );
    control(&mut simulation, Key::Z);
    assert_eq!(document_value(&simulation, "notes/a.luau"), empty);
    control(&mut simulation, Key::Y);
    control(&mut simulation, Key::Y);
    assert_eq!(document_value(&simulation, "notes/b.luau"), dragged);
    assert_eq!(
        document_value(&simulation, "notes/a.luau"),
        map(&[("count", 1.0)])
    );

    // A change the plugin's check finds wrong, or that isn't plain values, isn't made.
    simulation.click_gui("Overflow A");
    simulation.click_gui("Mix A");
    simulation.run_frames(2);
    assert_eq!(
        document_value(&simulation, "notes/a.luau"),
        map(&[("count", 1.0)])
    );
    let errors = output_errors(&simulation);
    assert!(
        errors
            .iter()
            .any(|line| line == "notes/a.luau wasn't changed: a count is at most 99"),
        "{errors:#?}"
    );
    assert!(
        errors.iter().any(|line| line.contains("the change failed")),
        "{errors:#?}"
    );

    // Saving writes both, in the canonical layout.
    control(&mut simulation, Key::S);
    simulation.run_frames(2);
    let a = folder.join("notes/a.luau");
    assert_eq!(fs::read_to_string(&a).unwrap(), "return { count = 1 }\n");
    assert!(folder.join("notes/b.luau").is_file());
    assert!(simulation.gui_rect("🔌 Notes").is_some());
    assert!(!simulation.game().has_unsaved_changes());

    // A file changed on disk while its document has unsaved changes keeps both until the person
    // chooses: reading it again drops the change here...
    simulation.click_gui("Add to A");
    simulation.run_frames(2);
    fs::write(&a, "return { count = 10 }").unwrap();
    wait_for_gui(&mut simulation, "Replace the File");
    assert_eq!(
        document_value(&simulation, "notes/a.luau"),
        map(&[("count", 2.0)])
    );
    assert_eq!(fs::read_to_string(&a).unwrap(), "return { count = 10 }");
    simulation.click_gui("Read It Again");
    simulation.run_frames(2);
    assert_eq!(
        document_value(&simulation, "notes/a.luau"),
        map(&[("count", 10.0)])
    );
    assert!(simulation.gui_rect("Replace the File").is_none());

    // ...and replacing the file keeps it.
    simulation.click_gui("Add to A");
    simulation.run_frames(2);
    fs::write(&a, "return { count = 20 }").unwrap();
    wait_for_gui(&mut simulation, "Replace the File");
    // Saving doesn't choose for the person.
    control(&mut simulation, Key::S);
    assert_eq!(fs::read_to_string(&a).unwrap(), "return { count = 20 }");
    simulation.click_gui("Replace the File");
    simulation.run_frames(2);
    assert_eq!(fs::read_to_string(&a).unwrap(), "return { count = 11 }\n");

    // A document with no unsaved changes is read again as its file changes, and a game opened
    // again reads its documents as they were saved.
    fs::write(&a, "return { count = 30 }").unwrap();
    wait_for(&mut simulation, "the document read again", |editor| {
        let documents = editor.plugins().unwrap().documents();
        documents.get("notes/a.luau").unwrap().value() == &map(&[("count", 30.0)])
    });
    simulation.game_mut().open_project(&folder).unwrap();
    simulation.run_frames(2);
    simulation.click_gui("🔌 Notes");
    simulation.run_frames(2);
    assert_eq!(
        document_value(&simulation, "notes/a.luau"),
        map(&[("count", 30.0)])
    );
    assert_eq!(document_value(&simulation, "notes/b.luau"), dragged);
}

/// A plugin whose screen scrolls a long list, the same in each of its tabs.
const SCROLLS_PLUGIN: &str = r#"
local function gui(ui, editor, doc)
    ui:scroll(function(ui)
        for i = 1, 200 do
            ui:label(`{if doc then doc:path() else "none"} {i}`)
        end
    end)
end

return {
    name = "Scrolls",
    api = 1,
    screens = { scrolls = { title = "Scrolls", gui = gui } },
    opens = { ["*.card.luau"] = "scrolls" },
}
"#;

#[test]
fn each_tab_of_a_plugin_s_screen_keeps_its_own_scroll() {
    let folder = copy_of("rpg", "plugins_tab_scroll");
    let plugin = folder.join(".editor/scrolls");
    fs::create_dir_all(&plugin).unwrap();
    fs::write(plugin.join("plugin.luau"), SCROLLS_PLUGIN).unwrap();
    let cards = folder.join("cards");
    fs::create_dir_all(&cards).unwrap();
    fs::write(cards.join("a.card.luau"), "return {}").unwrap();
    fs::write(cards.join("b.card.luau"), "return {}").unwrap();
    let mut simulation = editor(Some(folder));
    simulation.run_frames(2);
    simulation.click_gui("Trust Folder");
    simulation.run_frames(2);
    simulation.click_gui("📁 cards");
    double_click_gui(&mut simulation, "a.card.luau");
    simulation.run_frames(2);
    let top = simulation.gui_rect("cards/a.card.luau 1").unwrap();
    let [x, y] = middle(top);
    simulation.move_mouse(x, y + 100.0);
    simulation.scroll(0.0, -20.0);
    simulation.run_frames(30);
    let scrolled = simulation.gui_rect("cards/a.card.luau 1").unwrap();
    assert!(scrolled.y < top.y - 100.0, "{top:?} {scrolled:?}");

    // Each tab lays out in the same place, but the other is at its top, as it was.
    double_click_gui(&mut simulation, "b.card.luau");
    simulation.run_frames(30);
    assert_eq!(simulation.gui_rect("cards/b.card.luau 1").unwrap().y, top.y);
    double_click_gui(&mut simulation, "a.card.luau");
    simulation.run_frames(30);
    assert_eq!(
        simulation.gui_rect("cards/a.card.luau 1").unwrap().y,
        scrolled.y
    );
}

/// A plugin that opens cards, files of a kind, each in a tab of its screen, and one card in a
/// screen of its own, and requires another as a module.
const CARDS_PLUGIN: &str = r#"
local deck = require("../../cards/deck.card")

local function gui(ui, editor, doc)
    if doc == nil then
        ui:label("Double-click a card to open it.")
        ui:label(`The deck has {deck.count}.`)
        return
    end
    ui:label(`Card {doc:path()}: {doc:data().count or 0}`)
    if ui:button("Add to the Card") then
        doc:change(function(data)
            data.count = (data.count or 0) + 1
        end)
    end
end

return {
    name = "Cards",
    api = 1,
    screens = {
        cards = { title = "Cards", gui = gui },
        big = { title = "Big Card", gui = function(ui) ui:label("The big card") end },
    },
    opens = {
        ["*.card.luau"] = "cards",
        ["cards/big.card.luau"] = "big",
    },
}
"#;

/// Clicks the button labelled `button` just after the widget labelled `label`, in its row.
fn click_after(simulation: &mut Simulation<Editor>, label: &str, button: &str) {
    let of = simulation
        .gui_rect(label)
        .unwrap_or_else(|| panic!("no widget labelled `{label}`"));
    let after = simulation
        .gui_rects(button)
        .into_iter()
        .filter(|rect| (rect.y - of.y).abs() < of.h && rect.x > of.x)
        .min_by(|a, b| a.x.total_cmp(&b.x))
        .unwrap_or_else(|| panic!("no `{button}` after `{label}`"));
    let [x, y] = middle(after);
    simulation.click(MouseButton::Left, x, y);
    simulation.run_frames(2);
}

/// The plugins' screen showing, by its title.
fn plugin_screen(simulation: &Simulation<Editor>) -> Option<String> {
    let MainScreen::Plugin(index) = simulation.game().screen() else {
        return None;
    };
    let plugins = simulation.game().plugins()?;
    let (_, screen) = plugins.screens().nth(index)?;
    Some(screen.title.clone())
}

#[test]
fn files_a_plugin_opens_open_in_tabs_of_its_screen() {
    let folder = copy_of("rpg", "plugins_open");
    let plugin = folder.join(".editor/cards");
    fs::create_dir_all(&plugin).unwrap();
    fs::write(plugin.join("plugin.luau"), CARDS_PLUGIN).unwrap();
    let cards = folder.join("cards");
    fs::create_dir_all(&cards).unwrap();
    fs::write(cards.join("a.card.luau"), "return { count = 1 }").unwrap();
    fs::write(cards.join("b.card.luau"), "return { count = 5 }").unwrap();
    fs::write(cards.join("big.card.luau"), "return {}").unwrap();
    fs::write(cards.join("bad.card.luau"), "return { count = }").unwrap();
    fs::write(cards.join("deck.card.luau"), "return { count = 3 }").unwrap();
    let mut simulation = editor(Some(folder.clone()));
    simulation.run_frames(2);
    simulation.click_gui("Trust Folder");
    simulation.run_frames(2);
    simulation.click_gui("📁 cards");

    // Double-clicking a card opens it in a tab of the screen, whose gui is given its document.
    double_click_gui(&mut simulation, "a.card.luau");
    simulation.run_frames(2);
    assert_eq!(plugin_screen(&simulation).as_deref(), Some("Cards"));
    assert!(simulation.gui_rect("Card cards/a.card.luau: 1").is_some());
    simulation.click_gui("Add to the Card");
    simulation.run_frames(2);
    assert!(simulation.gui_rect("Card cards/a.card.luau: 2").is_some());
    assert!(simulation.gui_rect("a.card.luau*").is_some());
    assert!(simulation.gui_rect("🔌 Cards*").is_some());

    // Each tab undoes its own changes.
    double_click_gui(&mut simulation, "b.card.luau");
    simulation.run_frames(2);
    assert!(simulation.gui_rect("Card cards/b.card.luau: 5").is_some());
    simulation.click_gui("Add to the Card");
    simulation.run_frames(2);
    control(&mut simulation, Key::Z);
    control(&mut simulation, Key::Z);
    assert_eq!(
        document_value(&simulation, "cards/b.card.luau"),
        map(&[("count", 5.0)])
    );
    assert_eq!(
        document_value(&simulation, "cards/a.card.luau"),
        map(&[("count", 2.0)])
    );

    // The screen as the top bar opens it shows no file.
    simulation.click_gui("Cards");
    simulation.run_frames(2);
    assert!(
        simulation
            .gui_rect("Double-click a card to open it.")
            .is_some()
    );

    // Saving in a card's tab saves its file.
    simulation.click_gui("a.card.luau*");
    simulation.run_frames(2);
    control(&mut simulation, Key::S);
    simulation.run_frames(2);
    let a = cards.join("a.card.luau");
    assert_eq!(fs::read_to_string(&a).unwrap(), "return { count = 2 }\n");
    assert!(simulation.gui_rect("🔌 Cards").is_some());

    // Closing a tab with unsaved changes asks first, and not saving drops them.
    simulation.click_gui("Add to the Card");
    simulation.run_frames(2);
    click_after(&mut simulation, "a.card.luau*", "✖");
    assert!(simulation.gui_rect("Unsaved Changes").is_some());
    simulation.click_gui("Don't Save");
    simulation.run_frames(2);
    assert_eq!(
        document_value(&simulation, "cards/a.card.luau"),
        map(&[("count", 2.0)])
    );
    assert!(simulation.gui_rect("Card cards/b.card.luau: 5").is_some());
    assert!(!simulation.game().has_unsaved_changes());

    // Tabs stay open as the plugin loads again.
    let source = CARDS_PLUGIN.replace("`Card {", "`The card {");
    fs::write(plugin.join("plugin.luau"), source).unwrap();
    wait_for_gui(&mut simulation, "The card cards/b.card.luau: 5");

    // A file it requires as a module as well as editing it loads it again once it's saved.
    double_click_gui(&mut simulation, "deck.card.luau");
    simulation.run_frames(2);
    simulation.click_gui("Add to the Card");
    simulation.run_frames(2);
    control(&mut simulation, Key::S);
    simulation.click_gui("Cards");
    wait_for_gui(&mut simulation, "The deck has 4.");

    // The longest pattern that matches says which screen a file opens in.
    double_click_gui(&mut simulation, "big.card.luau");
    simulation.run_frames(2);
    assert_eq!(plugin_screen(&simulation).as_deref(), Some("Big Card"));
    assert!(simulation.gui_rect("The big card").is_some());

    // One that isn't plain values doesn't open, and Output says why.
    double_click_gui(&mut simulation, "bad.card.luau");
    simulation.run_frames(2);
    assert_eq!(plugin_screen(&simulation).as_deref(), Some("Big Card"));
    let errors = output_errors(&simulation);
    assert!(
        errors
            .iter()
            .any(|line| line.starts_with("Couldn't open cards/bad.card.luau:")),
        "{errors:#?}"
    );

    // Its menu still opens it in the Script screen, to fix.
    let [x, y] = middle(simulation.gui_rect("bad.card.luau").unwrap());
    simulation.click(MouseButton::Right, x, y);
    simulation.run_frames(2);
    assert!(simulation.gui_rect("Open in 🔌 Cards").is_some());
    simulation.click_gui("Open as a Script");
    simulation.run_frames(2);
    assert_eq!(simulation.game().screen(), MainScreen::Script);
    let script = simulation.game().scripts().script().unwrap();
    assert_eq!(script.path, "cards/bad.card.luau");
}

#[test]
fn a_screen_s_tabs_scroll_rather_than_widen_it() {
    let folder = copy_of("rpg", "plugins_many_tabs");
    let plugin = folder.join(".editor/cards");
    fs::create_dir_all(&plugin).unwrap();
    fs::write(
        plugin.join("plugin.luau"),
        "return { name = 'Cards', api = 1, opens = { ['*.card.luau'] = 'cards' }, screens = { \
         cards = { title = 'Cards', gui = function(ui) ui:progress(0.5, { label = 'Room' }) end } } }",
    )
    .unwrap();
    let cards = folder.join("cards");
    fs::create_dir_all(&cards).unwrap();
    let names: Vec<_> = (1..=12)
        .map(|i| format!("cards/a-card-with-a-long-name-{i}.card.luau"))
        .collect();
    for name in &names {
        fs::write(folder.join(name), "return {}").unwrap();
    }
    let mut simulation = editor(Some(folder));
    simulation.run_frames(2);
    simulation.click_gui("Trust Folder");
    simulation.run_frames(2);
    let room = |simulation: &Simulation<Editor>| simulation.gui_rect("Room").expect("the bar");
    simulation.game_mut().open_in_plugin(&names[0]).unwrap();
    simulation.run_frames(4);
    let one = room(&simulation);

    // More tabs than fit across leave the screen as wide as it was.
    for name in &names[1..] {
        simulation.game_mut().open_in_plugin(name).unwrap();
        simulation.run_frames(4);
    }
    let many = room(&simulation);
    assert!((many.w - one.w).abs() < 1.0, "{one:?} became {many:?}");

    // And the tab of the file opened last scrolls into view.
    simulation.run_frames(30);
    let last = simulation
        .gui_rect("a-card-with-a-long-name-12.card.luau")
        .expect("its tab");
    assert!(
        last.x + last.w <= many.x + many.w + 1.0,
        "{last:?} is past {many:?}"
    );
}

#[test]
fn plugins_are_kept_from_the_game_and_the_editor() {
    let folder = copy_of("rpg", "plugins_kept");
    let outside = folder.with_file_name("plugins_kept_outside.luau");
    fs::write(&outside, "return 'outside'").unwrap();
    let plugins = [
        (
            "broken",
            "return { name = 'Broken', api = 1, screens = { broken = { title = 'Broken', gui = \
             function(ui)\n    ui:label('Before')\n    error('oops')\nend } } }",
        ),
        (
            "outside",
            "require('../../../plugins_kept_outside')\nreturn {}",
        ),
        (
            "loads",
            "require('@wingine').graphics.load_font('title.font.luau')\nreturn {}",
        ),
        (
            "saves",
            "require('@wingine').save.write('a', {})\nreturn {}",
        ),
        ("loops", "while true do end"),
        (
            "restyles",
            "return { name = 'Restyles', api = 1, screens = { restyles = { title = \
             'Restyles', gui = function(ui) ui:set_theme({}) end } } }",
        ),
        ("future", "return { name = 'Future', api = 2 }"),
        (
            "opens",
            "return { name = 'Opens', api = 1, opens = { ['*.x.luau'] = 'nowhere' } }",
        ),
    ];
    for (name, source) in plugins {
        let plugin = folder.join(".editor").join(name);
        fs::create_dir_all(&plugin).unwrap();
        fs::write(plugin.join("plugin.luau"), source).unwrap();
    }
    let mut simulation = editor(Some(folder));
    simulation.run_frames(2);
    simulation.click_gui("Trust Folder");
    simulation.run_frames(2);
    // The screens that fail say so in their place, and stop.
    for screen in ["🔌 Broken", "🔌 Restyles"] {
        simulation.click_gui(screen);
        simulation.run_frames(2);
    }
    assert!(
        simulation
            .gui_rect("The plugin Restyles stopped:")
            .is_some()
    );

    let errors: Vec<(String, String)> = simulation
        .game()
        .plugins()
        .unwrap()
        .loaded()
        .iter()
        .filter_map(|plugin| Some((plugin.folder.clone(), plugin.error()?.to_owned())))
        .collect();
    let error = |folder: &str| {
        let found = errors
            .iter()
            .find(|(of, _)| of == &format!(".editor/{folder}"));
        found.map(|(_, err)| err.as_str()).unwrap_or_default()
    };
    // Errors name the file and line, in the game's folder.
    assert!(
        error("broken").contains(".editor/broken/plugin.luau:3: oops"),
        "{errors:#?}"
    );
    assert!(
        error("outside").contains("is outside the game's folder"),
        "{errors:#?}"
    );
    assert!(
        error("loads").contains("`graphics.load_font` needs a running game"),
        "{errors:#?}"
    );
    assert!(
        error("saves").contains("`save.write` needs a running game"),
        "{errors:#?}"
    );
    assert!(error("loops").contains("ran too long"), "{errors:#?}");
    assert!(
        error("restyles").contains("`ui:set_theme` would restyle the whole editor"),
        "{errors:#?}"
    );
    assert!(
        error("future").contains("version 2 of the editor's API"),
        "{errors:#?}"
    );
    assert!(
        error("opens").contains("`opens[\"*.x.luau\"]` is `nowhere`, which isn't one of"),
        "{errors:#?}"
    );
    // The RPG's own plugin carries on, and Output has each failure.
    assert_eq!(error("items"), "");
    assert_eq!(
        output_errors(&simulation).len(),
        8,
        "{:#?}",
        output_errors(&simulation)
    );
}

#[test]
fn every_example_scene_opens_without_errors() {
    for game in [
        "garden",
        "orchard",
        "rpg",
        "shmup",
        "cellar",
        "course",
        "lettering",
        "quarry",
        "bonfire",
    ] {
        let mut simulation = editor(Some(examples().join(game)));
        let scenes = simulation
            .game()
            .project()
            .unwrap()
            .files_ending(".scene.luau");
        assert!(!scenes.is_empty());
        for scene in scenes {
            simulation.game_mut().open_scene(&scene).unwrap();
            simulation.step();
            let document = simulation.game().document().unwrap();
            assert!(document.preview.is_some(), "{game}/{scene} shows nothing");
            assert_eq!(document.error, None, "{game}/{scene}");
        }
        assert!(
            !simulation
                .game()
                .output()
                .lines()
                .iter()
                .any(|line| line.level == Level::Error),
            "{game}: {:?}",
            simulation.game().output().lines()
        );
    }
}

#[test]
fn the_inspector_chooses_the_font_text_is_in() {
    let mut simulation = editor(Some(copy_of("rpg", "fonts_chosen")));
    simulation
        .game_mut()
        .open_scene("title.scene.luau")
        .unwrap();
    simulation.run_frames(2);
    select(&mut simulation, "tagline");
    let height = |simulation: &Simulation<Editor>| {
        let scene = simulation
            .game()
            .document()
            .unwrap()
            .preview
            .as_ref()
            .unwrap();
        let id = scene.find(scene.root(), "tagline").unwrap();
        scene.bounds(id).unwrap().h
    };
    assert_eq!(height(&simulation), 10.0, "the built-in font's line");

    // The font's choice, after its label, offers the built-in font and the game's font files.
    let choices = simulation.gui_rects("font");
    let [x, y] = middle(*choices.last().expect("a choice of font"));
    simulation.click(MouseButton::Left, x, y);
    simulation.run_frames(2);
    let offered = simulation.gui_rects("title.font.luau");
    let title = offered.iter().find(|rect| rect.x > x - 100.0);
    let [x, y] = middle(*title.expect("the title's font is offered"));
    simulation.click(MouseButton::Left, x, y);
    simulation.run_frames(2);

    let KindDef::Text(text) = &node(&simulation, "tagline").kind else {
        panic!("the tagline is text");
    };
    assert_eq!(text.font.as_deref(), Some("title.font.luau"));
    assert_eq!(height(&simulation), 15.0, "the title font's line");
    control(&mut simulation, Key::Z);
    let KindDef::Text(text) = &node(&simulation, "tagline").kind else {
        panic!("the tagline is text");
    };
    assert_eq!(text.font, None, "back to the built-in font");
}

#[test]
fn clicking_a_node_in_the_tree_shows_it_in_the_inspector() {
    let mut simulation = garden(examples().join("garden"));
    simulation.click_gui("duck");
    assert_eq!(selected_name(&simulation).as_deref(), Some("pond/duck"));
    simulation.step();
    // Its sprite's fields.
    assert!(simulation.gui_rect("sheet").is_some());
    assert!(simulation.gui_rect("tint").is_some());

    simulation.click_gui("garden");
    assert_eq!(selected_name(&simulation).as_deref(), Some(""));
    simulation.step();
    assert!(simulation.gui_rect("Sheets").is_some());
}

#[test]
fn typing_a_field_changes_the_scene_and_undo_restores_it() {
    let mut simulation = garden(examples().join("garden"));
    simulation.click_gui("duck");
    let x = node(&simulation, "pond/duck").x;
    // The field after the label `x`.
    let field = simulation.gui_rects("x")[1];
    simulation.click(
        MouseButton::Left,
        field.x + field.w / 2.0,
        field.y + field.h / 2.0,
    );
    simulation.step();
    control(&mut simulation, Key::A);
    simulation.type_text("123");
    simulation.tap(Key::Enter);
    simulation.run_frames(2);
    assert_eq!(node(&simulation, "pond/duck").x, 123.0);
    assert!(simulation.game().document().unwrap().is_dirty());
    assert!(simulation.gui_rect("garden.scene.luau*").is_some());

    control(&mut simulation, Key::Z);
    assert_eq!(node(&simulation, "pond/duck").x, x);
    assert!(!simulation.game().document().unwrap().is_dirty());
    control(&mut simulation, Key::Y);
    assert_eq!(node(&simulation, "pond/duck").x, 123.0);
}

#[test]
fn dragging_with_the_move_tool_moves_the_selected_node_in_one_change() {
    let mut simulation = garden(examples().join("garden"));
    simulation.click_gui("duck");
    simulation.tap(Key::W);
    assert_eq!(simulation.game().tool(), Tool::Move);
    let start = node(&simulation, "pond/duck").clone();

    // Across the viewport, from anywhere: the Move tool moves what's selected.
    simulation.move_mouse(700.0, 400.0);
    simulation.mouse_down(MouseButton::Left);
    simulation.step();
    for x in [710.0, 720.0, 730.0, 740.0] {
        simulation.move_mouse(x, 410.0);
        simulation.step();
    }
    simulation.mouse_up(MouseButton::Left);
    simulation.run_frames(2);
    // 40 points right and 10 down, at the view's zoom.
    let zoom = simulation.game().document().unwrap().view.unwrap().zoom;
    let moved = node(&simulation, "pond/duck");
    assert!(
        (moved.x - (start.x + 40.0 / zoom)).abs() < 0.01,
        "{}",
        moved.x
    );
    assert!(
        (moved.y - (start.y + 10.0 / zoom)).abs() < 0.01,
        "{}",
        moved.y
    );

    control(&mut simulation, Key::Z);
    assert_eq!(node(&simulation, "pond/duck").x, start.x);
}

#[test]
fn clicking_in_the_viewport_selects_what_is_there() {
    let mut simulation = garden(examples().join("garden"));
    let point_on = |simulation: &Simulation<Editor>, names: &str| {
        let document = simulation.game().document().unwrap();
        let scene = document.preview.as_ref().unwrap();
        let id = document
            .live_node(&edit::path_of(document.file(), names))
            .unwrap();
        let bounds = scene.bounds(id).unwrap();
        // Just inside its top-left corner.
        simulation
            .game()
            .scene_to_window([bounds.x + 1.0, bounds.y + 1.0])
            .unwrap()
    };
    // The water, under the shore, an area that doesn't draw: what can be seen comes first.
    let [x, y] = point_on(&simulation, "pond/water");
    simulation.click(MouseButton::Left, x, y);
    simulation.step();
    assert_eq!(selected_name(&simulation).as_deref(), Some("pond/water"));

    // The duck swims on the water, so it's picked over it.
    let [x, y] = point_on(&simulation, "pond/duck");
    simulation.click(MouseButton::Left, x + 8.0, y + 8.0);
    simulation.step();
    assert_eq!(selected_name(&simulation).as_deref(), Some("pond/duck"));

    // Clicking again in the same place picks what's under it: what can be seen, down to the
    // ground, then the areas, then round again.
    let [x, y] = point_on(&simulation, "pond/water");
    let mut picked = Vec::new();
    for _ in 0..5 {
        simulation.click(MouseButton::Left, x, y);
        simulation.step();
        picked.push(selected_name(&simulation).unwrap());
    }
    assert_eq!(
        picked,
        [
            "pond/water",
            "ground",
            "pond/shore",
            "pond/edge",
            "pond/water"
        ]
    );

    // Nothing there, just off the canvas's right edge: nothing selected.
    let [x, y] = simulation.game().scene_to_window([321.0, 90.0]).unwrap();
    simulation.click(MouseButton::Left, x, y);
    simulation.step();
    assert_eq!(selected_name(&simulation), None);
}

#[test]
fn adding_renaming_and_deleting_nodes() {
    let mut simulation = garden(examples().join("garden"));
    simulation.click_gui("garden");
    simulation.click_gui("➕");
    // Menus are sized in their first frame, and shown in the next.
    simulation.step();
    simulation.click_gui("■ rect");
    assert_eq!(selected_name(&simulation).as_deref(), Some("rect"));
    assert!(matches!(node(&simulation, "rect").kind, KindDef::Rect(_)));

    simulation.tap(Key::F2);
    simulation.step();
    control(&mut simulation, Key::A);
    simulation.type_text("banner");
    simulation.tap(Key::Enter);
    simulation.run_frames(2);
    assert_eq!(selected_name(&simulation).as_deref(), Some("banner"));

    control(&mut simulation, Key::D);
    assert_eq!(selected_name(&simulation).as_deref(), Some("banner2"));
    simulation.tap(Key::Delete);
    simulation.step();
    let names: Vec<_> = file(&simulation)
        .children
        .iter()
        .map(|node| node.name.as_str())
        .collect();
    assert!(names.contains(&"banner") && !names.contains(&"banner2"));

    // Each was a change of its own: adding, renaming, duplicating and deleting.
    for _ in 0..4 {
        control(&mut simulation, Key::Z);
    }
    assert!(!simulation.game().document().unwrap().is_dirty());
}

#[test]
fn saving_writes_the_canonical_layout() {
    let folder = copy_of("garden", "saving");
    let mut simulation = garden(folder.clone());
    let path = edit::path_of(file(&simulation), "pond/duck");
    let document = simulation.game_mut().document_mut().unwrap();
    edit::node_mut(document.edit(), &path).unwrap().x += 4.0;
    document.end_change();
    control(&mut simulation, Key::S);

    let written = fs::read_to_string(folder.join("garden.scene.luau")).unwrap();
    let document = simulation.game().document().unwrap();
    assert!(!document.is_dirty());
    assert_eq!(written, document.file().to_luau().unwrap());
    let original = fs::read_to_string(examples().join("garden/garden.scene.luau")).unwrap();
    // One line changed: the duck's x.
    let changed = written
        .lines()
        .zip(original.lines())
        .filter(|(a, b)| a != b)
        .count();
    assert_eq!(changed, 1);
}

#[test]
fn painting_a_tile_layer_in_strokes() {
    let mut simulation = village("painting");
    // Selecting the layer shows its tileset's tiles.
    assert_eq!(simulation.game().bottom_tab(), BottomTab::Tiles);
    choose_tile(&mut simulation, "water");

    // A stroke along the row, across grass and the path.
    let (from, to) = (
        cell_middle(&simulation, [2, 1]),
        cell_middle(&simulation, [5, 1]),
    );
    drag(&mut simulation, from, to);
    for column in 2..=5 {
        assert_eq!(
            floor_cell(&simulation, [column, 1]).as_deref(),
            Some("water")
        );
    }
    assert_eq!(floor_cell(&simulation, [6, 1]).as_deref(), Some("grass"));
    // The preview has it too, without the scene being built again.
    let document = simulation.game().document().unwrap();
    let layer = document
        .live_node(&edit::path_of(document.file(), "map/floor"))
        .unwrap();
    let scene = document.preview.as_ref().unwrap();
    assert_eq!(scene.tile(layer, [3, 1]), Some("water"));

    // The right button empties a cell, and Control picks the tile in one.
    let [x, y] = cell_middle(&simulation, [2, 1]);
    simulation.click(MouseButton::Right, x, y);
    simulation.step();
    assert_eq!(floor_cell(&simulation, [2, 1]), None);
    let [x, y] = cell_middle(&simulation, [6, 1]);
    simulation.key_down(Key::LeftControl);
    simulation.click(MouseButton::Left, x, y);
    simulation.key_up(Key::LeftControl);
    simulation.step();
    assert_eq!(simulation.game().tiles().tile.as_deref(), Some("grass"));
    assert_eq!(floor_cell(&simulation, [6, 1]).as_deref(), Some("grass"));

    // Each stroke is a change of its own.
    control(&mut simulation, Key::Z);
    assert_eq!(floor_cell(&simulation, [2, 1]).as_deref(), Some("water"));
    control(&mut simulation, Key::Z);
    assert_eq!(floor_cell(&simulation, [3, 1]).as_deref(), Some("grass"));
    assert!(!simulation.game().document().unwrap().is_dirty());
}

/// A stroke whose layer stops being selected while it's painted ends there, rather than drawing a
/// line from its last cell when the layer is painted again.
#[test]
fn strokes_end_when_their_layer_is_deselected() {
    let mut simulation = village("stroke_deselected");
    choose_tile(&mut simulation, "water");
    let [x, y] = cell_middle(&simulation, [2, 1]);
    simulation.move_mouse(x, y);
    simulation.mouse_down(MouseButton::Left);
    simulation.step();
    assert_eq!(floor_cell(&simulation, [2, 1]).as_deref(), Some("water"));
    simulation.tap(Key::Escape);
    simulation.step();
    assert_eq!(simulation.game().document().unwrap().selected, None);
    // Let go off the viewport, so it's no click that selects.
    simulation.move_mouse(4.0, 4.0);
    simulation.step();
    simulation.mouse_up(MouseButton::Left);
    simulation.run_frames(2);
    assert_eq!(simulation.game().document().unwrap().selected, None);

    // Selected again as it's pressed, in the same frame.
    let path = edit::path_of(file(&simulation), "map/floor");
    simulation
        .game_mut()
        .document_mut()
        .unwrap()
        .select(Some(path));
    let [x, y] = cell_middle(&simulation, [6, 1]);
    simulation.move_mouse(x, y);
    simulation.mouse_down(MouseButton::Left);
    simulation.step();
    simulation.mouse_up(MouseButton::Left);
    simulation.run_frames(2);
    assert_eq!(floor_cell(&simulation, [6, 1]).as_deref(), Some("water"));
    for column in 3..=5 {
        assert_eq!(
            floor_cell(&simulation, [column, 1]).as_deref(),
            Some("grass"),
            "column {column}"
        );
    }
}

#[test]
fn filling_rectangles_and_regions_of_tiles() {
    let mut simulation = village("filling");
    choose_tile(&mut simulation, "water");
    simulation.click_gui("Rect");
    assert_eq!(simulation.game().tiles().tool, TileTool::Rect);
    // Dragged out from its bottom-right corner to its top-left.
    let (from, to) = (
        cell_middle(&simulation, [3, 4]),
        cell_middle(&simulation, [1, 3]),
    );
    drag(&mut simulation, from, to);
    let pond: Vec<[i32; 2]> = (3..=4)
        .flat_map(|row| (1..=3).map(move |column| [column, row]))
        .collect();
    for &cell in &pond {
        assert_eq!(floor_cell(&simulation, cell).as_deref(), Some("water"));
    }
    assert_eq!(floor_cell(&simulation, [4, 3]).as_deref(), Some("grass"));

    // Filling the water fills what joins it, and nothing else.
    simulation.click_gui("Fill");
    choose_tile(&mut simulation, "path");
    let mut joined = edit::flood(floor(&simulation), [2, 3], [40, 26]);
    joined.sort();
    let [x, y] = cell_middle(&simulation, [2, 3]);
    simulation.click(MouseButton::Left, x, y);
    simulation.step();
    for &cell in &joined {
        assert_eq!(floor_cell(&simulation, cell).as_deref(), Some("path"));
    }
    assert!(pond.iter().all(|cell| joined.contains(cell)));
    assert_eq!(floor_cell(&simulation, [4, 3]).as_deref(), Some("grass"));
}

#[test]
fn dragging_a_handle_resizes_a_tilemap() {
    let mut simulation = village("resizing");
    select(&mut simulation, "map");
    // Zoomed out, with the whole map in view: 40 columns by 26 rows of 16.
    simulation.game_mut().document_mut().unwrap().view = Some(View {
        center: [320.0, 208.0],
        zoom: 1.0,
    });
    simulation.step();
    let from = simulation.game().scene_to_window([640.0, 208.0]).unwrap();
    // Two columns wider.
    drag(&mut simulation, from, [from[0] + 33.0, from[1]]);
    let KindDef::Tilemap(map) = &node(&simulation, "map").kind else {
        panic!("the map is a tilemap");
    };
    assert_eq!([map.columns, map.rows], [42, 26]);
    assert!(floor(&simulation).tiles.iter().all(|row| row.len() == 42));
    assert_eq!(simulation.game().document().unwrap().error, None);

    control(&mut simulation, Key::Z);
    assert!(!simulation.game().document().unwrap().is_dirty());
}

#[test]
fn dragging_a_scene_in_places_it_where_it_is_dropped() {
    let mut simulation = garden(examples().join("garden"));
    let row = middle(simulation.gui_rect("flower.scene.luau").unwrap());
    let to = simulation.game().scene_to_window([100.0, 50.0]).unwrap();
    drag(&mut simulation, row, to);

    let document = simulation.game().document().unwrap();
    let path = document.selected.clone().expect("the new node is selected");
    let placed = edit::node(document.file(), &path).unwrap();
    assert_eq!(path.len(), 1, "it's at the top of the scene");
    assert_eq!(placed.name, "flower");
    assert!(
        matches!(&placed.kind, KindDef::Instance(def) if def.scene == "flower.scene.luau"),
        "{:?}",
        placed.kind
    );
    let zoom = document.view.unwrap().zoom;
    assert!((placed.x - 100.0).abs() <= 1.0 / zoom, "{}", placed.x);
    assert!((placed.y - 50.0).abs() <= 1.0 / zoom, "{}", placed.y);
}

#[test]
fn the_inspector_overrides_nodes_inside_instances_and_reverts_them() {
    let mut simulation = garden(examples().join("garden"));
    select(&mut simulation, "flowers/2");
    let overrides = |simulation: &Simulation<Editor>| match &node(simulation, "flowers/2").kind {
        KindDef::Instance(def) => def.overrides.get("flower").cloned().unwrap_or_default(),
        _ => panic!("the flower is an instance"),
    };
    // The instance lists what it overrides, and clicking one selects it.
    simulation.click_gui("flower");
    assert_eq!(
        simulation.game().document().unwrap().inner(),
        Some("flower")
    );
    simulation.run_frames(2);

    // Its cell and tint are marked, each with a button to put it back; the cell's is first.
    let reverts = simulation.gui_rects("⟲");
    assert_eq!(reverts.len(), 2);
    let [x, y] = middle(reverts[0]);
    simulation.click(MouseButton::Left, x, y);
    simulation.run_frames(2);
    let tint: Vec<String> = overrides(&simulation).into_keys().collect();
    assert_eq!(tint, ["tint"]);

    // Changing a field overrides it.
    let field = simulation.gui_rects("x")[1];
    let [x, y] = middle(field);
    simulation.click(MouseButton::Left, x, y);
    simulation.step();
    control(&mut simulation, Key::A);
    simulation.type_text("5");
    simulation.tap(Key::Enter);
    simulation.run_frames(2);
    assert_eq!(overrides(&simulation)["x"], Value::Number(5.0));

    simulation.click_gui("Revert All");
    assert!(
        matches!(&node(&simulation, "flowers/2").kind, KindDef::Instance(def) if def.overrides.is_empty())
    );
    // Each was a change of its own.
    for _ in 0..3 {
        control(&mut simulation, Key::Z);
    }
    assert!(!simulation.game().document().unwrap().is_dirty());
}

/// The editor with the cellar's level open, in a copy of the game of the test's own.
fn cellar(test: &str) -> (Simulation<Editor>, PathBuf) {
    let folder = copy_of("cellar", test);
    let mut simulation = editor(Some(folder.clone()));
    simulation
        .game_mut()
        .open_scene("cellar.scene.luau")
        .unwrap();
    simulation.run_frames(2);
    (simulation, folder)
}

/// The middle of the box around what the open scene's node at `names` shows, in its view's
/// world.
fn center_3d(simulation: &Simulation<Editor>, names: &str) -> [f32; 3] {
    let document = simulation.game().document().unwrap();
    let id = document
        .live_node(&edit::path_of(document.file(), names))
        .unwrap();
    document
        .preview
        .as_ref()
        .unwrap()
        .bounds_3d(id)
        .unwrap()
        .center()
}

/// Where `point` in the world of the open scene's 3D view at `view` shows in the window.
fn world_to_window(simulation: &Simulation<Editor>, view: &str, point: [f32; 3]) -> [f32; 2] {
    let document = simulation.game().document().unwrap();
    let scene = document.preview.as_ref().unwrap();
    let id = document
        .live_node(&edit::path_of(document.file(), view))
        .unwrap();
    let at = scene
        .project(id, point)
        .expect("the point shows in the view");
    simulation.game().scene_to_window(at).unwrap()
}

/// Types `text` into the number field named `name` in the Inspector, the one after its label.
fn set_field(simulation: &mut Simulation<Editor>, name: &str, text: &str) {
    let fields = simulation.gui_rects(name);
    let field = fields.last().unwrap_or_else(|| panic!("no field `{name}`"));
    let [x, y] = middle(*field);
    simulation.click(MouseButton::Left, x, y);
    simulation.step();
    control(simulation, Key::A);
    simulation.type_text(text);
    simulation.tap(Key::Enter);
    simulation.run_frames(2);
}

#[test]
fn views_and_their_nodes_are_added_and_inspected() {
    let mut simulation = garden(copy_of("garden", "views_added"));
    simulation.click_gui("garden");
    menu(&mut simulation, "➕", "📷 view3d");
    assert_eq!(selected_name(&simulation).as_deref(), Some("view3d"));
    assert!(matches!(
        node(&simulation, "view3d").kind,
        KindDef::View3d(_)
    ));

    // Inside a view, only what's placed in 3D can be added, and a model needs a model file.
    simulation.click_gui("➕");
    simulation.step();
    assert!(simulation.gui_rect("■ rect").is_none());
    assert!(simulation.gui_rect("👤 billboard").is_some());
    simulation.click_gui("⬛ mesh");
    simulation.run_frames(2);
    assert_eq!(selected_name(&simulation).as_deref(), Some("view3d/mesh"));
    let mesh = node(&simulation, "view3d/mesh");
    assert_eq!(mesh.placement3, Some(Placement3::default()));
    assert!(simulation.game().document().unwrap().error.is_none());

    // Its fields are 3D: no rotation, but a z and turns about each axis.
    assert!(simulation.gui_rect("rotation").is_none());
    set_field(&mut simulation, "z", "2.5");
    set_field(&mut simulation, "yaw", "90");
    let placement = node(&simulation, "view3d/mesh").placement3.unwrap();
    assert_eq!(placement.z, 2.5);
    assert!(
        (placement.yaw - FRAC_PI_2).abs() < 1e-5,
        "{}",
        placement.yaw
    );
    set_field(&mut simulation, "size y", "3");
    assert!(matches!(
        node(&simulation, "view3d/mesh").kind,
        KindDef::Mesh(MeshDef { shape: Shape::Cuboid([_, height, _]), .. }) if height == 3.0
    ));
    // It can glow, and doesn't to begin with.
    assert!(simulation.gui_rect("glow").is_some());
    assert!(matches!(
        node(&simulation, "view3d/mesh").kind,
        KindDef::Mesh(MeshDef { glow, .. }) if glow == Color::BLACK
    ));
    // Its sprite shows once across each face, until its tile's box is ticked: then it repeats
    // every world unit, or as often as it's given.
    assert!(simulation.gui_rect("tile size").is_none());
    let tick = *simulation.gui_rects("tile").last().expect("a box for tile");
    simulation.click(
        MouseButton::Left,
        tick.x + tick.w / 2.0,
        tick.y + tick.h / 2.0,
    );
    simulation.run_frames(3);
    assert!(matches!(
        node(&simulation, "view3d/mesh").kind,
        KindDef::Mesh(MeshDef {
            tile: Some(1.0),
            ..
        })
    ));
    set_field(&mut simulation, "tile size", "0.5");
    assert!(matches!(
        node(&simulation, "view3d/mesh").kind,
        KindDef::Mesh(MeshDef {
            tile: Some(0.5),
            ..
        })
    ));
    assert!(simulation.game().document().unwrap().error.is_none());

    // The view's camera.
    select(&mut simulation, "view3d");
    set_field(&mut simulation, "camera position y", "6");
    let KindDef::View3d(view) = &node(&simulation, "view3d").kind else {
        unreachable!()
    };
    assert_eq!(view.camera.position, [0.0, 6.0, 5.0]);
    assert_eq!(view.fog, None);

    // Its fog, which it has once the box is ticked: then its color and how far off it is.
    assert!(simulation.gui_rect("fog's far").is_none());
    // The box is to the right of its label, which is called the same.
    let tick = *simulation.gui_rects("fog").last().expect("a box for fog");
    simulation.click(
        MouseButton::Left,
        tick.x + tick.w / 2.0,
        tick.y + tick.h / 2.0,
    );
    simulation.run_frames(3);
    set_field(&mut simulation, "fog's far", "30");
    let KindDef::View3d(view) = &node(&simulation, "view3d").kind else {
        unreachable!()
    };
    assert_eq!(view.fog, Some(Fog::new(Color::WHITE, 0.0, 30.0)));
    assert_eq!(view.sky, None);

    // Its sky, which it has once its box is ticked: the fog's color every way, and then its
    // colors and its band.
    assert!(simulation.gui_rect("sky's band").is_none());
    let tick = *simulation
        .gui_rects("sky")
        .last()
        .expect("a box for the sky");
    simulation.click(
        MouseButton::Left,
        tick.x + tick.w / 2.0,
        tick.y + tick.h / 2.0,
    );
    simulation.run_frames(3);
    // The Inspector is longer than the window is tall by now, and the sky's fields are at its
    // end: it scrolls, the cursor being over it.
    simulation.scroll(0.0, -10.0);
    simulation.run_frames(2);
    set_field(&mut simulation, "sky's band", "0.5");
    let KindDef::View3d(view) = &node(&simulation, "view3d").kind else {
        unreachable!()
    };
    let sky = Sky {
        band: 0.5,
        ..Sky::flat(Color::WHITE)
    };
    assert_eq!(view.sky, Some(sky));
    assert_eq!(view.lighting.shadows, None);

    // Its sun's shadows, which it has once their box is ticked: then how far they reach. They're
    // with its lighting, back up the Inspector.
    simulation.scroll(0.0, 10.0);
    simulation.run_frames(2);
    assert!(simulation.gui_rect("shadows' reach").is_none());
    let tick = *simulation
        .gui_rects("sun's shadows")
        .last()
        .expect("a box for the sun's shadows");
    simulation.click(
        MouseButton::Left,
        tick.x + tick.w / 2.0,
        tick.y + tick.h / 2.0,
    );
    simulation.run_frames(3);
    set_field(&mut simulation, "shadows' reach", "12");
    let KindDef::View3d(view) = &node(&simulation, "view3d").kind else {
        unreachable!()
    };
    assert_eq!(view.lighting.shadows, Some(SunShadows::new(12.0)));

    // Its highlights, which it has once their box is ticked: then how many times white its
    // light can be.
    assert!(simulation.gui_rect("highlights' most").is_none());
    assert_eq!(view.lighting.highlights, None);
    let tick = *simulation
        .gui_rects("highlights")
        .last()
        .expect("a box for the highlights");
    simulation.click(
        MouseButton::Left,
        tick.x + tick.w / 2.0,
        tick.y + tick.h / 2.0,
    );
    simulation.run_frames(3);
    set_field(&mut simulation, "highlights' most", "3");
    let KindDef::View3d(view) = &node(&simulation, "view3d").kind else {
        unreachable!()
    };
    assert_eq!(view.lighting.highlights, Some(Highlights::new(3.0)));

    // Each was a change of its own.
    for _ in 0..16 {
        control(&mut simulation, Key::Z);
    }
    assert!(!simulation.game().document().unwrap().is_dirty());
}

#[test]
fn stacks_and_panels_are_added_and_inspected() {
    let mut simulation = garden(copy_of("garden", "panels_added"));
    simulation.click_gui("garden");
    menu(&mut simulation, "➕", "▣ panel");
    assert_eq!(selected_name(&simulation).as_deref(), Some("panel"));
    let KindDef::Panel(panel) = &node(&simulation, "panel").kind else {
        panic!("a panel");
    };
    assert_eq!(panel.stack.size, [None, None], "fitting what it holds");

    // What's added inside it is laid out by it: new rects are 16 square, one under the other
    // inside the panel's padding of 4.
    menu(&mut simulation, "➕", "■ rect");
    select(&mut simulation, "panel");
    menu(&mut simulation, "➕", "■ rect");
    let names: Vec<String> = node(&simulation, "panel")
        .children
        .iter()
        .map(|child| child.name.clone())
        .collect();
    assert_eq!(names.len(), 2);
    let bounds = |simulation: &Simulation<Editor>, path: &str| {
        let scene = simulation
            .game()
            .document()
            .unwrap()
            .preview
            .as_ref()
            .unwrap();
        let id = scene.find(scene.root(), path).unwrap();
        scene.bounds(id).unwrap()
    };
    let panel = bounds(&simulation, "panel");
    let first = bounds(&simulation, &format!("panel/{}", names[0]));
    let second = bounds(&simulation, &format!("panel/{}", names[1]));
    assert_eq!([first.x, first.y], [panel.x + 4.0, panel.y + 4.0]);
    assert_eq!([second.x, second.y], [first.x, first.bottom()]);
    assert_eq!([panel.w, panel.h], [24.0, 40.0]);

    // A gap between them, and a width of its own.
    select(&mut simulation, "panel");
    set_field(&mut simulation, "gap", "3");
    simulation.click_gui("fit width");
    simulation.run_frames(2);
    set_field(&mut simulation, "width", "40");
    let stack = node(&simulation, "panel").kind.stack().unwrap();
    assert_eq!((stack.gap, stack.size), (3.0, [Some(40.0), None]));
    let panel = bounds(&simulation, "panel");
    assert_eq!([panel.w, panel.h], [40.0, 43.0]);
    assert!(simulation.game().document().unwrap().error.is_none());
}

#[test]
fn particles_are_added_inspected_and_shown_moving_while_selected() {
    let mut simulation = garden(copy_of("garden", "particles_added"));
    simulation.click_gui("garden");
    menu(&mut simulation, "➕", "✨ particles");
    assert_eq!(selected_name(&simulation).as_deref(), Some("particles"));
    set_field(&mut simulation, "rate", "25");
    set_field(&mut simulation, "lifetime most", "2");
    let combo = *simulation
        .gui_rects("blend")
        .last()
        .expect("a blend mode to choose");
    let [x, y] = middle(combo);
    simulation.click(MouseButton::Left, x, y);
    simulation.run_frames(2);
    simulation.click_gui("add");
    simulation.run_frames(2);
    let KindDef::Particles(particles) = &node(&simulation, "particles").kind else {
        panic!("particles");
    };
    assert_eq!(particles.settings.rate, 25.0);
    assert_eq!(particles.settings.lifetime, [1.0, 2.0]);
    assert_eq!(particles.settings.blend, Blend::Add);

    // While it's selected, its particles move, so the editor keeps drawing.
    let count = |simulation: &Simulation<Editor>| {
        let scene = simulation
            .game()
            .document()
            .unwrap()
            .preview
            .as_ref()
            .unwrap();
        scene.particle_count(scene.root())
    };
    simulation.step();
    assert_eq!(simulation.next_frame_in(), Some(0.0));
    assert!(count(&simulation) > 0, "shown as they are once going");
    // With nothing holding particles selected, they're still, and the editor waits again.
    simulation.game_mut().document_mut().unwrap().select(None);
    settle(&mut simulation);
    assert_eq!(simulation.next_frame_in(), None);
    let still = count(&simulation);
    simulation.step();
    assert_eq!(count(&simulation), still);

    // Adding it and each change are undone one by one.
    for _ in 0..4 {
        control(&mut simulation, Key::Z);
    }
    assert!(!simulation.game().document().unwrap().is_dirty());
}

#[test]
fn dragging_a_node_moves_it_in_the_preview_without_building_it_again() {
    let mut simulation = garden(examples().join("garden"));
    simulation.click_gui("duck");
    simulation.tap(Key::W);
    let document = simulation.game().document().unwrap();
    let id = document.selected_live().unwrap();
    let before = document.preview.as_ref().unwrap().node(id).position();

    drag(&mut simulation, [700.0, 400.0], [740.0, 410.0]);
    let scene = simulation
        .game()
        .document()
        .unwrap()
        .preview
        .as_ref()
        .unwrap();
    assert!(scene.contains_node(id), "the preview is the one it was");
    let moved = node(&simulation, "pond/duck");
    assert_ne!([moved.x, moved.y], before);
    assert_eq!(scene.node(id).position(), [moved.x, moved.y]);

    // Undoing it builds the scene again, as it was.
    control(&mut simulation, Key::Z);
    let document = simulation.game().document().unwrap();
    let scene = document.preview.as_ref().unwrap();
    let again = document.selected_live().unwrap();
    assert!(!scene.contains_node(id));
    assert_eq!(scene.node(again).position(), before);
}

#[test]
fn a_preview_built_again_keeps_its_particles_going() {
    let mut simulation = editor(Some(examples().join("bonfire")));
    simulation
        .game_mut()
        .open_scene("bonfire.scene.luau")
        .unwrap();
    simulation.run_frames(2);
    let sparks = |simulation: &Simulation<Editor>| {
        let scene = simulation
            .game()
            .document()
            .unwrap()
            .preview
            .as_ref()
            .unwrap();
        let id = scene.find(scene.root(), "camp/sparks").unwrap();
        let wingine::scene::Kind::Particles(node) = scene.node(id).kind() else {
            panic!("sparks are particles");
        };
        let particles = node.particles.flat().expect("2D sparks");
        let positions: Vec<[f32; 2]> = particles.positions().collect();
        (id, positions)
    };
    let (id, before) = sparks(&simulation);
    assert!(!before.is_empty(), "shown as they are once going");

    simulation.game_mut().document_mut().unwrap().rebuild();
    simulation.step();
    let (again, after) = sparks(&simulation);
    assert_ne!(id, again, "built again");
    assert_eq!(after, before);
}

#[test]
fn instance_panels_keep_appearance_and_fitting_overrides() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("editor/panel-overrides");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("main.luau"), "").unwrap();
    fs::copy(examples().join("rpg/frame.png"), folder.join("frame.png")).unwrap();
    fs::write(
        folder.join("base.scene.luau"),
        "return { format = 3,
        sheets = { ui = { path = 'frame.png', tile_width = 5, tile_height = 5 } },
        children = {
            { name = 'filled', kind = 'panel', width = 40, height = 30, color = '#123456',
              children = {{ name = 'child', kind = 'rect', width = 20, height = 10 }} },
            { name = 'framed', kind = 'panel', sheet = 'ui', cell = { 0, 0 }, slice = 1,
              width = 40, height = 30 },
        } }",
    )
    .unwrap();
    fs::write(
        folder.join("screen.scene.luau"),
        "return { format = 3, children = {
        { name = 'instance', kind = 'instance', scene = 'base.scene.luau' }
    } }",
    )
    .unwrap();
    let mut simulation = editor(Some(folder.clone()));
    simulation
        .game_mut()
        .open_scene("screen.scene.luau")
        .unwrap();
    simulation.run_frames(2);
    for (name, choice, field, value) in [
        ("filled", "sprite", "border", "3"),
        ("framed", "fill", "slice left", "2"),
    ] {
        simulation
            .game_mut()
            .document_mut()
            .unwrap()
            .select_inner(vec![0], name.into());
        simulation.run_frames(2);
        // An override of the old appearance must go when the look changes.
        set_field(&mut simulation, field, value);
        menu(&mut simulation, "Panel look", choice);
        let document = simulation.game().document().unwrap();
        assert!(document.error.is_none(), "{:?}", document.error);
        let scene = document.preview.as_ref().unwrap();
        let id = scene
            .find(scene.root(), &format!("instance/{name}"))
            .unwrap();
        let wingine::scene::Kind::Panel(panel) = scene.node(id).kind() else {
            unreachable!()
        };
        assert_eq!(
            matches!(panel.look, wingine::scene::PanelLook::Sprite { .. }),
            choice == "sprite"
        );
    }
    simulation
        .game_mut()
        .document_mut()
        .unwrap()
        .select_inner(vec![0], "filled".into());
    simulation.run_frames(2);
    simulation.click_gui("fit width");
    simulation.run_frames(2);
    simulation.click_gui("fit height");
    simulation.run_frames(2);
    let document = simulation.game().document().unwrap();
    let KindDef::Instance(instance) = &document.file().children[0].kind else {
        unreachable!()
    };
    assert_eq!(instance.overrides["filled"]["width"], Value::Bool(false));
    assert_eq!(instance.overrides["filled"]["height"], Value::Bool(false));
    let scene = document.preview.as_ref().unwrap();
    let id = scene.find(scene.root(), "instance/filled").unwrap();
    let rect = scene.bounds(id).unwrap();
    assert_eq!([rect.w, rect.h], [20.0, 10.0]);
    simulation
        .game_mut()
        .document_mut()
        .unwrap()
        .save(&folder)
        .unwrap();
    drop(simulation);

    // A saved override loads into a fresh editor, with fitting still following its content.
    let mut simulation = editor(Some(folder));
    simulation
        .game_mut()
        .open_scene("screen.scene.luau")
        .unwrap();
    simulation.run_frames(2);
    let document = simulation.game_mut().document_mut().unwrap();
    assert!(document.error.is_none(), "{:?}", document.error);
    let scene = document.preview.as_mut().unwrap();
    let panel = scene.find(scene.root(), "instance/filled").unwrap();
    assert_eq!(scene.node(panel).kind().stack().unwrap().size, [None, None]);
    let child = scene.find(panel, "child").unwrap();
    let wingine::scene::Kind::Rect(rect) = scene.node_mut(child).kind_mut() else {
        unreachable!()
    };
    rect.size = [60.0, 25.0];
    let rect = scene.bounds(panel).unwrap();
    assert_eq!([rect.w, rect.h], [60.0, 25.0]);
}

#[test]
fn clicking_in_a_view_picks_its_nodes_nearest_first() {
    let (mut simulation, _) = cellar("views_picked");
    let crate_ = world_to_window(
        &simulation,
        "view",
        center_3d(&simulation, "view/props/crate_2"),
    );
    let mut picked = Vec::new();
    for _ in 0..3 {
        simulation.click(MouseButton::Left, crate_[0], crate_[1]);
        simulation.step();
        picked.push(selected_name(&simulation).unwrap());
    }
    assert_eq!(picked, ["view/props/crate_2", "view/floor", "view"]);
}

#[test]
fn the_move_tool_drags_nodes_across_the_ground_and_up() {
    let (mut simulation, _) = cellar("views_dragged");
    select(&mut simulation, "view/props/crate_2");
    simulation.tap(Key::W);
    let start = node(&simulation, "view/props/crate_2").clone();
    let from = world_to_window(&simulation, "view", [8.5, 0.0, 3.5]);
    let to = world_to_window(&simulation, "view", [9.5, 0.0, 3.0]);
    drag(&mut simulation, from, to);
    let moved = node(&simulation, "view/props/crate_2").clone();
    assert!((moved.x - (start.x + 1.0)).abs() < 0.05, "{}", moved.x);
    assert!(
        (moved.placement3.unwrap().z - (start.placement3.unwrap().z - 0.5)).abs() < 0.05,
        "{:?}",
        moved.placement3
    );
    assert_eq!(moved.y, start.y, "across the ground");

    // With Shift, up and down.
    let from = world_to_window(&simulation, "view", [9.5, 0.0, 3.0]);
    let to = world_to_window(&simulation, "view", [9.5, 1.0, 3.0]);
    simulation.key_down(Key::LeftShift);
    drag(&mut simulation, from, to);
    simulation.key_up(Key::LeftShift);
    let lifted = node(&simulation, "view/props/crate_2").clone();
    assert!((lifted.y - 1.0).abs() < 0.05, "{}", lifted.y);
    assert_eq!(lifted.x, moved.x);

    // The Rotate tool leaves nodes in views alone: the Inspector turns them.
    simulation.tap(Key::E);
    drag(&mut simulation, from, to);
    assert_eq!(*node(&simulation, "view/props/crate_2"), lifted);

    // Each drag was a change of its own.
    control(&mut simulation, Key::Z);
    control(&mut simulation, Key::Z);
    assert_eq!(*node(&simulation, "view/props/crate_2"), start);
}

#[test]
fn model_files_dropped_in_a_view_are_placed_on_the_ground() {
    let (mut simulation, folder) = cellar("models_dropped");
    simulation.click_gui("📁 models");
    simulation.run_frames(2);
    let row = middle(simulation.gui_rect("barrel.glb").unwrap());
    let to = world_to_window(&simulation, "view", [6.5, 0.0, 5.5]);
    drag(&mut simulation, row, to);

    assert_eq!(selected_name(&simulation).as_deref(), Some("view/barrel"));
    let barrel = node(&simulation, "view/barrel").clone();
    assert!(
        matches!(&barrel.kind, KindDef::Model(def) if def.model == "models/barrel.glb"),
        "{:?}",
        barrel.kind
    );
    let z = barrel.placement3.unwrap().z;
    assert!(
        (barrel.x - 6.5).abs() < 0.05 && barrel.y == 0.0 && (z - 5.5).abs() < 0.05,
        "{barrel:?}"
    );
    assert!(simulation.game().document().unwrap().error.is_none());

    // Saved, the file holds it, and reads back as it is.
    control(&mut simulation, Key::S);
    let saved = SceneFile::read(folder.join("cellar.scene.luau")).unwrap();
    let path = edit::path_of(&saved, "view/barrel");
    assert_eq!(edit::node(&saved, &path), Some(&barrel));

    control(&mut simulation, Key::Z);
    let view = node(&simulation, "view");
    assert!(!view.children.iter().any(|child| child.name == "barrel"));
}

/// The Inspector's fields drag only within their ranges, but showing a value outside one, as a
/// file may hold, leaves it as it is.
#[test]
fn showing_a_node_changes_nothing() {
    let folder = copy_of("garden", "showing_changes_nothing");
    let odd = "return { format = 4, children = { \
               { name = 'flag', kind = 'rect', anchor = { 1.5, 0 }, width = 8, height = 4 }, \
               { name = 'sign', kind = 'text', text = 'Hi', font_scale = 100 } } }";
    fs::write(folder.join("odd.scene.luau"), odd).unwrap();
    let mut simulation = editor(Some(folder));
    simulation.game_mut().open_scene("odd.scene.luau").unwrap();
    simulation.run_frames(2);
    for names in ["flag", "sign"] {
        select(&mut simulation, names);
        simulation.run_frames(2);
        let document = simulation.game().document().unwrap();
        assert!(!document.is_dirty() && !document.can_undo(), "{names}");
    }
    assert_eq!(node(&simulation, "flag").anchor, Some([1.5, 0.0]));
}

#[test]
fn scenes_that_cannot_go_in_a_view_are_refused() {
    let folder = copy_of("cellar", "scenes_refused");
    let sign = "return { format = 2, children = { \
                { name = 'board', kind = 'rect', width = 8, height = 4 } } }";
    fs::write(folder.join("sign.scene.luau"), sign).unwrap();
    let mut simulation = editor(Some(folder));
    simulation
        .game_mut()
        .open_scene("cellar.scene.luau")
        .unwrap();
    simulation.run_frames(2);
    let row = middle(simulation.gui_rect("sign.scene.luau").unwrap());
    let to = world_to_window(&simulation, "view", [6.5, 0.0, 5.5]);
    drag(&mut simulation, row, to);

    let view = node(&simulation, "view");
    assert!(!view.children.iter().any(|child| child.name == "sign"));
    let lines = simulation.game().output().lines();
    assert!(
        lines.iter().any(|line| line.level == Level::Error
            && line.text
                == "`sign.scene.luau` can't be placed in a 3D view: its node `board` is a rect \
                    node, which a 3D view can't hold"),
        "{:?}",
        lines.iter().map(|line| &line.text).collect::<Vec<_>>()
    );
    assert!(!simulation.game().has_unsaved_changes());
    assert!(simulation.game().document().unwrap().error.is_none());
}

#[test]
fn particles_are_added_to_views_and_placed_in_them() {
    let folder = copy_of("cellar", "particles_in_views");
    let smoke = "return { format = 2, children = { \
                 { name = 'smoke', kind = 'particles', look = 'streak' } } }";
    fs::write(folder.join("smoke.scene.luau"), smoke).unwrap();
    let mut simulation = editor(Some(folder));
    simulation
        .game_mut()
        .open_scene("cellar.scene.luau")
        .unwrap();
    simulation.run_frames(2);
    // Whether the node at `names` of the preview is an emitter in a view, and how many
    // particles it has.
    let emitter = |simulation: &Simulation<Editor>, names: &str| {
        let scene = simulation
            .game()
            .document()
            .unwrap()
            .preview
            .as_ref()
            .unwrap();
        let id = scene.find(scene.root(), names).unwrap();
        let wingine::scene::Kind::Particles(node) = scene.node(id).kind() else {
            panic!("`{names}` is particles");
        };
        node.particles.view().map(|particles| particles.count())
    };

    // ➕ inside the view adds an emitter, turned to rise, which the preview sets going.
    select(&mut simulation, "view");
    menu(&mut simulation, "➕", "✨ particles");
    assert_eq!(
        selected_name(&simulation).as_deref(),
        Some("view/particles")
    );
    let wisp = node(&simulation, "view/particles");
    assert!(matches!(wisp.kind, KindDef::Particles(_)), "{wisp:?}");
    let pitch = wisp.placement3.map(|placement| placement.pitch);
    assert_eq!(pitch, Some(-FRAC_PI_2));
    assert!(simulation.game().document().unwrap().error.is_none());
    let count = emitter(&simulation, "view/particles");
    assert!(count.is_some_and(|count| count > 0), "{count:?}");

    // A scene of particles dropped in the view is placed there.
    let row = middle(simulation.gui_rect("smoke.scene.luau").unwrap());
    let to = world_to_window(&simulation, "view", [6.5, 0.0, 5.5]);
    drag(&mut simulation, row, to);
    assert_eq!(selected_name(&simulation).as_deref(), Some("view/smoke"));
    let placed = node(&simulation, "view/smoke");
    assert!(matches!(placed.kind, KindDef::Instance(_)), "{placed:?}");
    assert!(placed.placement3.is_some());
    let lines = simulation.game().output().lines();
    assert!(
        !lines.iter().any(|line| line.level == Level::Error),
        "{:?}",
        lines.iter().map(|line| &line.text).collect::<Vec<_>>()
    );
    assert!(simulation.game().document().unwrap().error.is_none());
    assert!(emitter(&simulation, "view/smoke/smoke").is_some());
}

#[test]
fn models_are_read_again_when_files_beside_them_change() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("editor")
        .join("model_files_changed");
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    // A triangle `size` across, in a buffer beside the model.
    let write_triangle = |size: f32| {
        let corners = [0.0, 0.0, 0.0, size, 0.0, 0.0, 0.0, size, 0.0f32];
        let bytes: Vec<u8> = corners.iter().flat_map(|v| v.to_le_bytes()).collect();
        fs::write(folder.join("tri.bin"), bytes).unwrap();
    };
    write_triangle(1.0);
    let gltf = r#"{"asset":{"version":"2.0"},"buffers":[{"byteLength":36,"uri":"tri.bin"}],
        "bufferViews":[{"buffer":0,"byteLength":36}],
        "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[0,0,0],"max":[1,1,0]}],
        "meshes":[{"primitives":[{"attributes":{"POSITION":0}}]}],"nodes":[{"mesh":0}]}"#;
    fs::write(folder.join("tri.gltf"), gltf).unwrap();

    let mut headless = Headless::new().expect("a GPU adapter is available");
    let mut cache = AssetCache::default();
    let mut loader = cache.loader(headless.context(), &folder);
    let mut width = || loader.model("tri.gltf").unwrap().bounds().unwrap().max[0];
    assert_eq!(width(), 1.0);
    write_triangle(2.0);
    // Later than it was, however coarsely the file system keeps times.
    let buffer = fs::File::options()
        .write(true)
        .open(folder.join("tri.bin"))
        .unwrap();
    buffer
        .set_modified(SystemTime::now() + Duration::from_secs(10))
        .unwrap();
    assert_eq!(width(), 2.0, "the buffer changed, though the .gltf didn't");
}

/// Adds a 16 by 16 rect named `box` at the top of the open scene, at `x`, `y`, and selects it.
fn add_box(simulation: &mut Simulation<Editor>, x: f32, y: f32) {
    let document = simulation.game_mut().document_mut().unwrap();
    let mut node = edit::new_node("rect", edit::Showing::default());
    node.name = "box".into();
    node.x = x;
    node.y = y;
    let path = edit::add(document.edit(), &[], node).unwrap();
    document.end_change();
    document.select(Some(path));
    simulation.run_frames(2);
}

/// Where the open scene's node at `names` is drawn, in the scene.
fn bounds(simulation: &Simulation<Editor>, names: &str) -> wingine::math::Rect {
    let document = simulation.game().document().unwrap();
    let id = document
        .live_node(&edit::path_of(document.file(), names))
        .unwrap();
    document.preview.as_ref().unwrap().bounds(id).unwrap()
}

fn assert_bounds(simulation: &Simulation<Editor>, names: &str, [x, y, w, h]: [f32; 4]) {
    let rect = bounds(simulation, names);
    assert_eq!([rect.x, rect.y, rect.w, rect.h], [x, y, w, h]);
}

/// Opens the menu `menu` and clicks its item `item`: menus are sized in their first frame, and
/// shown in the next.
fn menu(simulation: &mut Simulation<Editor>, menu: &str, item: &str) {
    simulation.click_gui(menu);
    simulation.step();
    simulation.click_gui(item);
    simulation.run_frames(2);
}

#[test]
fn anchor_presets_lay_nodes_out_on_canvases_of_any_size() {
    let mut simulation = garden(examples().join("garden"));
    add_box(&mut simulation, 40.0, 30.0);

    // Into the canvas's corner, and its middle.
    menu(&mut simulation, "Anchors", "Bottom Right");
    assert_bounds(&simulation, "box", [304.0, 164.0, 16.0, 16.0]);
    menu(&mut simulation, "Anchors", "Center");
    assert_bounds(&simulation, "box", [152.0, 82.0, 16.0, 16.0]);

    // Without an anchor, it stays where it is.
    menu(&mut simulation, "Anchors", "No Anchor");
    assert_eq!(node(&simulation, "box").anchor, None);
    assert_bounds(&simulation, "box", [152.0, 82.0, 16.0, 16.0]);

    // Stretched across the canvas, and on a bigger one, stretched with it.
    menu(&mut simulation, "Anchors", "Full Rect");
    assert_bounds(&simulation, "box", [0.0, 0.0, 320.0, 180.0]);
    menu(&mut simulation, "canvas 320 x 180", "640 x 360");
    assert_eq!(
        simulation
            .game()
            .document()
            .unwrap()
            .preview
            .as_ref()
            .unwrap()
            .size(),
        [640.0, 360.0]
    );
    assert_bounds(&simulation, "box", [0.0, 0.0, 640.0, 360.0]);
    menu(
        &mut simulation,
        "preview 640 x 360",
        "The game's, 320 x 180",
    );
    assert_bounds(&simulation, "box", [0.0, 0.0, 320.0, 180.0]);

    // Each was a change of its own, back to where it was added.
    for _ in 0..4 {
        control(&mut simulation, Key::Z);
    }
    assert_eq!(node(&simulation, "box").anchor, None);
    assert_bounds(&simulation, "box", [40.0, 30.0, 16.0, 16.0]);
}

#[test]
fn handles_resize_nodes_with_the_select_tool() {
    let mut simulation = garden(examples().join("garden"));
    add_box(&mut simulation, 100.0, 60.0);
    let zoom = simulation.game().document().unwrap().view.unwrap().zoom;
    let size = |simulation: &Simulation<Editor>| match &node(simulation, "box").kind {
        KindDef::Rect(rect) => rect.size,
        _ => panic!("the box is a rect"),
    };
    let near = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3;

    // Its right edge, 24 points further right.
    let from = simulation.game().scene_to_window([116.0, 68.0]).unwrap();
    drag(&mut simulation, from, [from[0] + 24.0, from[1]]);
    let wider = size(&simulation);
    assert!(near(wider, [16.0 + 24.0 / zoom, 16.0]), "{wider:?}");
    assert_eq!(node(&simulation, "box").x, 100.0);

    // Its top-left corner, out by 8 points each way: it grows, and moves with the corner.
    let from = simulation.game().scene_to_window([100.0, 60.0]).unwrap();
    drag(&mut simulation, from, [from[0] - 8.0, from[1] - 8.0]);
    let bigger = size(&simulation);
    assert!(
        near(bigger, [16.0 + 32.0 / zoom, 16.0 + 8.0 / zoom]),
        "{bigger:?}"
    );
    let moved = node(&simulation, "box");
    let at = [moved.x, moved.y];
    assert!(near(at, [100.0 - 8.0 / zoom, 60.0 - 8.0 / zoom]), "{at:?}");

    control(&mut simulation, Key::Z);
    control(&mut simulation, Key::Z);
    assert_eq!(size(&simulation), [16.0, 16.0]);
}

#[test]
fn dragging_the_canvas_corner_previews_another_size() {
    let mut simulation = garden(examples().join("garden"));
    let zoom = simulation.game().document().unwrap().view.unwrap().zoom;
    let from = simulation.game().scene_to_window([320.0, 180.0]).unwrap();
    drag(&mut simulation, from, [from[0] + 40.0, from[1] + 20.0]);
    let size = simulation
        .game()
        .document()
        .unwrap()
        .preview
        .as_ref()
        .unwrap()
        .size();
    assert_eq!(
        size,
        [320.0 + 40.0 / zoom, 180.0 + 20.0 / zoom].map(f32::round)
    );
    // Only a preview: the scene hasn't changed.
    assert!(!simulation.game().document().unwrap().is_dirty());
}

/// The editor with the orchard's picker open and the Animation panel showing its clip `clip`, in
/// a copy of the game of the test's own.
fn picker(test: &str, clip: &str) -> Simulation<Editor> {
    let mut simulation = editor(Some(copy_of("orchard", test)));
    simulation
        .game_mut()
        .open_scene("picker.scene.luau")
        .unwrap();
    simulation.run_frames(2);
    simulation.click_gui("Animation");
    simulation.run_frames(2);
    assert_eq!(simulation.game().bottom_tab(), BottomTab::Animation);
    menu(&mut simulation, "Clip", clip);
    assert_eq!(timeline(&simulation).clip.as_deref(), Some(clip));
    simulation
}

fn timeline(simulation: &Simulation<Editor>) -> &Timeline {
    &simulation.game().document().unwrap().timeline
}

/// Moves the playhead to `time` seconds.
fn set_time(simulation: &mut Simulation<Editor>, time: f32) {
    simulation.game_mut().document_mut().unwrap().timeline.time = time;
    simulation.run_frames(2);
}

fn clip<'a>(simulation: &'a Simulation<Editor>, name: &str) -> &'a Clip {
    &file(simulation).clips[name]
}

/// The keys of the track of `property` of the node at `names` in the clip `clip`.
fn keys(simulation: &Simulation<Editor>, clip_name: &str, names: &str, property: &str) -> Keys {
    let clip = clip(simulation, clip_name);
    let track = clips::track(clip, names, property)
        .unwrap_or_else(|| panic!("`{clip_name}` has no track of {names}'s {property}"));
    clip.tracks[track].keys.clone()
}

/// The node of the preview made from the node at `names`, as it's posed.
fn live<'a>(simulation: &'a Simulation<Editor>, names: &str) -> &'a wingine::scene::Node {
    let document = simulation.game().document().unwrap();
    let scene = document.preview.as_ref().unwrap();
    scene.node(scene.find(scene.root(), names).unwrap())
}

/// Where the ruler puts `time` seconds of a clip `duration` long, in the window, on the row
/// whose middle is at `y`.
fn on_timeline(simulation: &Simulation<Editor>, time: f32, duration: f32, y: f32) -> [f32; 2] {
    let ruler = simulation.gui_rect("Timeline").unwrap();
    // As far in from its ends as the panel leaves room.
    let pad = 10.0;
    [ruler.x + pad + time / duration * (ruler.w - 2.0 * pad), y]
}

/// Clicks the field named `name` in the Inspector, and types `text` into it.
fn type_into(simulation: &mut Simulation<Editor>, name: &str, text: &str) {
    // The field after the label.
    let field = *simulation.gui_rects(name).last().unwrap();
    let [x, y] = middle(field);
    simulation.click(MouseButton::Left, x, y);
    simulation.step();
    control(simulation, Key::A);
    simulation.type_text(text);
    simulation.tap(Key::Enter);
    simulation.run_frames(2);
}

#[test]
fn scrubbing_and_playing_a_clip_poses_the_preview() {
    let mut simulation = picker("scrubbing", "walk");
    let rest = node(&simulation, "hips/body/head").rotation;
    let head = keys(&simulation, "walk", "hips/body/head", "rotation");
    let duration = clip(&simulation, "walk").duration;

    // Halfway along the ruler, snapped to its step.
    let ruler = simulation.gui_rect("Timeline").unwrap();
    let [x, y] = on_timeline(
        &simulation,
        duration / 2.0 + 0.01,
        duration,
        middle(ruler)[1],
    );
    simulation.click(MouseButton::Left, x, y);
    simulation.run_frames(2);
    let time = timeline(&simulation).time;
    assert_eq!(time, duration / 2.0);
    let Some(KeyValue::Number(posed)) = head.value_at(time) else {
        panic!("the head turns")
    };
    assert_eq!(live(&simulation, "hips/body/head").rotation(), posed);
    assert_ne!(posed, rest);
    // Only the preview is posed.
    assert_eq!(node(&simulation, "hips/body/head").rotation, rest);
    assert!(!simulation.game().document().unwrap().is_dirty());

    // Playing moves the playhead on from the next frame, and the walk loops. The editor wants
    // frames as long as it plays.
    simulation.click_gui("Play Clip");
    simulation.run_frames(30);
    assert!(simulation.game().animation().playing);
    let played = timeline(&simulation).time;
    let expected = (time + 30.0 / 60.0) % duration;
    assert!((played - expected).abs() < 0.001, "{played} {expected}");
    assert_eq!(simulation.next_frame_in(), Some(0.0));
    simulation.click_gui("Pause Clip");
    simulation.step();
    assert!(!simulation.game().animation().playing);
    settle(&mut simulation);

    // Another panel puts the preview back as the file has it.
    simulation.click_gui("Output");
    simulation.run_frames(2);
    assert_eq!(live(&simulation, "hips/body/head").rotation(), rest);
}

#[test]
fn keying_from_the_inspector_puts_keys_at_the_playhead() {
    // Blink changes only the face, so the rest of the picker is free to key.
    let mut simulation = picker("keying", "blink");
    select(&mut simulation, "hips/body/head");
    let rest = node(&simulation, "hips/body/head").clone();
    set_time(&mut simulation, 1.2);

    simulation.click_gui("Key x");
    simulation.run_frames(2);
    assert_eq!(
        keys(&simulation, "blink", "hips/body/head", "x"),
        Keys::Number {
            property: Property::X,
            interpolation: Interpolation::Linear,
            keys: vec![(1.2, rest.x)],
        }
    );

    // A field the clip keys changes its key at the playhead, or adds one there, not the node.
    type_into(&mut simulation, "x", "5");
    set_time(&mut simulation, 0.6);
    type_into(&mut simulation, "x", "9");
    assert_eq!(
        keys(&simulation, "blink", "hips/body/head", "x").times(),
        [0.6, 1.2]
    );
    assert_eq!(
        keys(&simulation, "blink", "hips/body/head", "x").value_at(1.2),
        Some(KeyValue::Number(5.0))
    );
    assert_eq!(node(&simulation, "hips/body/head").x, rest.x);
    assert_eq!(live(&simulation, "hips/body/head").position()[0], 9.0);

    // One it doesn't key changes the node.
    type_into(&mut simulation, "y", "-20");
    assert_eq!(node(&simulation, "hips/body/head").y, -20.0);
    assert!(clips::track(clip(&simulation, "blink"), "hips/body/head", "y").is_none());

    // Each was a change of its own.
    control(&mut simulation, Key::Z);
    control(&mut simulation, Key::Z);
    assert_eq!(
        keys(&simulation, "blink", "hips/body/head", "x").times(),
        [1.2]
    );

    // Keys belong to the clip on the timeline, so without it, there's nothing to key.
    simulation.click_gui("Output");
    simulation.run_frames(2);
    assert!(simulation.gui_rect("Key x").is_none());
}

#[test]
fn turning_a_keyed_node_in_the_viewport_keys_it() {
    let mut simulation = picker("turning", "walk");
    select(&mut simulation, "hips/body/head");
    set_time(&mut simulation, 0.2);
    let rest = node(&simulation, "hips/body/head").rotation;
    let Some(KeyValue::Number(before)) =
        keys(&simulation, "walk", "hips/body/head", "rotation").value_at(0.2)
    else {
        panic!("the head turns")
    };
    simulation.tap(Key::E);
    assert_eq!(simulation.game().tool(), Tool::Rotate);

    // An eighth of a turn about its origin, from below and right of it to straight below.
    let document = simulation.game().document().unwrap();
    let id = document
        .live_node(&edit::path_of(document.file(), "hips/body/head"))
        .unwrap();
    let origin = document.preview.as_ref().unwrap().transform(id).translation;
    let center = simulation.game().scene_to_window(origin).unwrap();
    drag(
        &mut simulation,
        [center[0] + 200.0, center[1] + 200.0],
        [center[0], center[1] + 280.0],
    );
    let turned = keys(&simulation, "walk", "hips/body/head", "rotation");
    let Some(KeyValue::Number(after)) = turned.value_at(0.2) else {
        panic!("the head turns")
    };
    let eighth = std::f32::consts::FRAC_PI_4;
    assert!((after - (before + eighth)).abs() < 1e-3, "{after} {before}");
    assert!(turned.times().contains(&0.2));
    assert_eq!(node(&simulation, "hips/body/head").rotation, rest);
}

#[test]
fn keys_move_and_go_on_the_timeline() {
    let mut simulation = picker("timeline", "blink");
    let times = |simulation: &Simulation<Editor>| {
        keys(simulation, "blink", "hips/body/head/face", "cell").times()
    };
    let start = times(&simulation);
    assert_eq!(start.len(), 3);
    let duration = clip(&simulation, "blink").duration;

    // Dragging the second key to 2 seconds in.
    let key = simulation.gui_rect("face:cell key 2").unwrap();
    let from = middle(key);
    let to = on_timeline(&simulation, 2.0, duration, from[1]);
    drag(&mut simulation, from, to);
    assert_eq!(times(&simulation), [start[0], 2.0, start[2]]);

    // Its menu takes it out.
    let [x, y] = middle(simulation.gui_rect("face:cell key 2").unwrap());
    simulation.click(MouseButton::Right, x, y);
    simulation.run_frames(2);
    simulation.click_gui("Delete Key");
    simulation.run_frames(2);
    assert_eq!(times(&simulation), [start[0], start[2]]);

    // A key selected where undo puts another back is forgotten, not left on the other.
    simulation.click_gui("face:cell key 2");
    simulation.step();
    assert_eq!(simulation.game().animation().selected_key(), Some((0, 1)));
    control(&mut simulation, Key::Z);
    simulation.step();
    assert_eq!(times(&simulation), [start[0], 2.0, start[2]]);
    assert_eq!(simulation.game().animation().selected_key(), None);
    control(&mut simulation, Key::Y);
    assert_eq!(times(&simulation), [start[0], start[2]]);

    // Over the timeline, Delete takes out the selected key rather than the selected node.
    select(&mut simulation, "hips/body/head/face");
    simulation.click_gui("face:cell key 2");
    simulation.step();
    assert_eq!(timeline(&simulation).time, start[2]);
    simulation.tap(Key::Delete);
    simulation.run_frames(2);
    assert_eq!(times(&simulation), [start[0]]);
    assert!(
        edit::node(
            file(&simulation),
            &edit::path_of(file(&simulation), "hips/body/head/face")
        )
        .is_some()
    );

    // Each was a change of its own.
    for _ in 0..3 {
        control(&mut simulation, Key::Z);
    }
    assert_eq!(times(&simulation), start);
    assert!(!simulation.game().document().unwrap().is_dirty());
}

#[test]
fn a_clip_keeps_its_length_until_it_is_changed() {
    let folder = copy_of("orchard", "clip_length");
    // Longer than the editor writes lengths, and its last key at its end.
    fs::write(
        folder.join("wave.scene.luau"),
        r#"return {
            format = 1,
            children = { { name = "arm", kind = "node" } },
            clips = { wave = { duration = 0.12344, tracks = {
                { node = "arm", property = "x", keys = { { 0, 0 }, { 0.12344, 1 } } },
            } } },
        }"#,
    )
    .unwrap();
    let mut simulation = editor(Some(folder));
    simulation.game_mut().open_scene("wave.scene.luau").unwrap();
    simulation.run_frames(2);
    simulation.click_gui("Animation");
    simulation.run_frames(2);
    assert_eq!(timeline(&simulation).clip.as_deref(), Some("wave"));
    assert_eq!(clip(&simulation, "wave").duration, 0.12344);
    assert!(!simulation.game().has_unsaved_changes());

    type_into(&mut simulation, "duration", "0.5");
    assert_eq!(clip(&simulation, "wave").duration, 0.5);
}

#[test]
fn clips_are_made_named_lengthened_looped_and_saved() {
    let folder = copy_of("orchard", "clips");
    let mut simulation = editor(Some(folder.clone()));
    simulation
        .game_mut()
        .open_scene("orchard.scene.luau")
        .unwrap();
    simulation.run_frames(2);
    simulation.click_gui("Animation");
    simulation.run_frames(2);
    assert!(file(&simulation).clips.is_empty());

    simulation.click_gui("New Clip");
    simulation.run_frames(2);
    assert_eq!(timeline(&simulation).clip.as_deref(), Some("clip"));
    type_into(&mut simulation, "duration", "2.5");
    simulation.click_gui("Loop");
    simulation.run_frames(2);
    simulation.click_gui("Rename Clip");
    simulation.run_frames(2);
    control(&mut simulation, Key::A);
    simulation.type_text("sway");
    simulation.tap(Key::Enter);
    simulation.run_frames(2);
    assert_eq!(timeline(&simulation).clip.as_deref(), Some("sway"));
    let sway = clip(&simulation, "sway");
    assert_eq!((sway.duration, sway.looping), (2.5, true));

    // Keying the picker the scene places, at the end of the clip.
    select(&mut simulation, "picker");
    set_time(&mut simulation, 2.5);
    simulation.click_gui("Key rotation");
    simulation.run_frames(2);
    assert_eq!(
        keys(&simulation, "sway", "picker", "rotation").times(),
        [2.5]
    );

    // Saved in the canonical layout, it reads back the same.
    control(&mut simulation, Key::S);
    let saved = SceneFile::read(folder.join("orchard.scene.luau")).unwrap();
    assert_eq!(&saved, file(&simulation));
    assert_eq!(
        fs::read_to_string(folder.join("orchard.scene.luau")).unwrap(),
        saved.to_luau().unwrap()
    );

    simulation.click_gui("Delete Clip");
    simulation.run_frames(2);
    assert!(file(&simulation).clips.is_empty());
    assert_eq!(timeline(&simulation).clip, None);
}

#[test]
fn closing_with_unsaved_changes_asks_first() {
    let mut simulation = garden(examples().join("garden"));
    let document = simulation.game_mut().document_mut().unwrap();
    edit::node_mut(document.edit(), &[0]).unwrap().x += 1.0;
    document.end_change();
    assert!(!simulation.request_close());
    simulation.run_frames(2);
    assert!(simulation.gui_rect("Unsaved Changes").is_some());
    simulation.click_gui("Cancel");
    assert!(!simulation.has_quit());
    // Once it has faded out.
    simulation.run_for(0.5);
    assert!(simulation.gui_rect("Unsaved Changes").is_none());

    assert!(!simulation.request_close());
    simulation.run_frames(2);
    simulation.click_gui("Don't Save");
    assert!(simulation.has_quit());
}

#[test]
fn what_fails_to_save_on_closing_stays_open() {
    let folder = copy_of("garden", "failing_save");
    let mut simulation = garden(folder.clone());
    let document = simulation.game_mut().document_mut().unwrap();
    edit::node_mut(document.edit(), &[0]).unwrap().x += 1.0;
    document.end_change();
    // A folder where the file was, which can't be written over.
    let path = folder.join("garden.scene.luau");
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();

    assert!(!simulation.request_close());
    simulation.run_frames(2);
    simulation.click_gui("Save");
    assert!(!simulation.has_quit());
    assert!(simulation.game().has_unsaved_changes());
    let lines = simulation.game().output().lines();
    assert!(
        lines
            .iter()
            .any(|line| line.level == Level::Error && line.text.contains("garden.scene.luau")),
        "{lines:?}"
    );
}

#[test]
fn opening_another_game_with_unsaved_changes_asks_first() {
    let mut simulation = garden(examples().join("garden"));
    let document = simulation.game_mut().document_mut().unwrap();
    edit::node_mut(document.edit(), &[0]).unwrap().x += 1.0;
    document.end_change();
    let project =
        |simulation: &Simulation<Editor>| simulation.game().project().unwrap().name.clone();

    simulation.game_mut().open_folder(examples().join("pong"));
    simulation.run_frames(2);
    assert!(simulation.gui_rect("Unsaved Changes").is_some());
    simulation.click_gui("Cancel");
    assert_eq!(project(&simulation), "garden");
    assert!(simulation.game().has_unsaved_changes());
    simulation.run_for(0.5);

    simulation.game_mut().open_folder(examples().join("pong"));
    simulation.run_frames(2);
    simulation.click_gui("Don't Save");
    assert_eq!(project(&simulation), "pong");
    assert!(simulation.game().documents().is_empty());
}

#[test]
fn playing_runs_the_game_in_its_own_process() {
    let script = Path::new(env!("CARGO_TARGET_TMPDIR")).join("editor/play.txt");
    fs::create_dir_all(script.parent().unwrap()).unwrap();
    fs::write(&script, "wait 0.1s\n").unwrap();
    let mut simulation = editor(Some(examples().join("pong")));
    simulation.game_mut().set_runner(
        env!("CARGO_BIN_EXE_wingine-editor"),
        vec![("WINGINE_SCRIPT".into(), script.into())],
    );
    simulation.click_gui("▶ Play");
    assert!(simulation.game().is_playing());
    // The game ending wakes the editor.
    wait_for(&mut simulation, "the game to end", |editor| {
        !editor.is_playing()
    });
    let lines = simulation.game().output().lines();
    assert!(
        lines.iter().any(|line| line.text == "The game ended."),
        "{lines:?}"
    );
}

/// Everything a game prints as it ends is read, though it ends before the editor reads it.
#[test]
fn the_last_lines_a_game_prints_are_read() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("editor/last_lines");
    fs::create_dir_all(&folder).unwrap();
    let main = "for i = 1, 500 do print(`line {i}`) end\n";
    fs::write(folder.join("main.luau"), main).unwrap();
    // Run headless, as long as it takes to start.
    let script = folder.join("run.txt");
    fs::write(&script, "wait 0.01s\n").unwrap();
    let waker = Headless::new().unwrap().context().waker();
    let mut play = Play::start(
        Path::new(env!("CARGO_BIN_EXE_wingine-editor")),
        &folder,
        [(OsStr::new("WINGINE_SCRIPT"), script.as_os_str())],
        waker,
    )
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    while play.exited().is_none() {
        assert!(Instant::now() < deadline, "the game never ended");
        thread::sleep(Duration::from_millis(10));
    }
    let lines = play.last_lines(Duration::from_secs(5));
    let printed = lines.iter().filter(|line| line.contains("line ")).count();
    assert_eq!(printed, 500, "{lines:?}");
    assert!(play.is_closed());
}

#[test]
fn the_editor_runs_frames_only_when_something_changes() {
    let mut simulation = garden(examples().join("garden"));
    settle(&mut simulation);

    // The pointer moving over the viewport wants a frame, then the editor waits again.
    let [x, y] = simulation.game().scene_to_window([100.0, 100.0]).unwrap();
    simulation.move_mouse(x, y);
    assert_eq!(simulation.next_frame_in(), Some(0.0));
    settle(&mut simulation);
    assert_eq!(simulation.next_frame_in(), None);
}

#[test]
fn files_changed_elsewhere_wake_the_editor_to_read_them() {
    let folder = copy_of("pong", "watching");
    let mut simulation = editor(Some(folder.clone()));
    simulation.game_mut().scripts_mut().set_program(None);
    simulation.game_mut().open_script("opponent.luau").unwrap();
    settle(&mut simulation);

    fs::write(folder.join("opponent.luau"), "-- changed\n").unwrap();
    fs::write(folder.join("extra.luau"), "").unwrap();
    wait_for(&mut simulation, "the files to be read again", |editor| {
        script_is(editor, "-- changed\n")
    });
    simulation.step();
    assert!(simulation.gui_rect("extra.luau").is_some());
}

#[test]
fn scenes_changed_elsewhere_are_read_again_or_kept_until_the_person_chooses() {
    let folder = copy_of("garden", "scene_changed");
    let mut simulation = garden(folder.clone());
    settle(&mut simulation);
    let path = folder.join("garden.scene.luau");
    let mut changed = SceneFile::read(&path).unwrap();
    changed.children[0].x += 10.0;
    let x = changed.children[0].x;
    changed.write(&path).unwrap();
    wait_for(&mut simulation, "the scene to be read again", |editor| {
        editor.document().unwrap().file().children[0].x == x
    });
    assert!(!simulation.game().has_unsaved_changes());

    // With changes of its own, it's kept as it is here until the person chooses, and Output
    // says so.
    let document = simulation.game_mut().document_mut().unwrap();
    edit::node_mut(document.edit(), &[0]).unwrap().y += 1.0;
    document.end_change();
    let y = file(&simulation).children[0].y;
    changed.children[0].x += 10.0;
    changed.write(&path).unwrap();
    wait_for(
        &mut simulation,
        "the change on disk to be noticed",
        |editor| {
            editor.output().lines().iter().any(|line| {
                line.level == Level::Warning && line.text.contains("has unsaved changes here")
            })
        },
    );
    assert_eq!(file(&simulation).children[0].x, x);
    assert!(simulation.game().has_unsaved_changes());
    wait_for_gui(&mut simulation, "Replace the File");
    // Saving doesn't choose for the person.
    control(&mut simulation, Key::S);
    let on_disk = |path: &Path| {
        let node = &SceneFile::read(path).unwrap().children[0];
        [node.x, node.y]
    };
    assert_eq!(on_disk(&path), [x + 10.0, y - 1.0]);
    assert!(simulation.game().has_unsaved_changes());
    let errors = output_errors(&simulation);
    assert!(
        errors.iter().any(|line| line.contains("changed on disk")),
        "{errors:#?}"
    );

    // Reading it again drops the change here, which undo brings back...
    simulation.click_gui("Read It Again");
    simulation.run_frames(2);
    let node = &file(&simulation).children[0];
    assert_eq!([node.x, node.y], [x + 10.0, y - 1.0]);
    assert!(!simulation.game().has_unsaved_changes());
    assert!(simulation.gui_rect("Replace the File").is_none());
    control(&mut simulation, Key::Z);
    let node = &file(&simulation).children[0];
    assert_eq!([node.x, node.y], [x, y]);
    assert!(simulation.game().has_unsaved_changes());

    // ...and replacing the file keeps it. Saving looks at the file itself, so it writes over
    // nothing whether or not the folder's watcher has said yet that the file changed.
    changed.children[0].x += 10.0;
    changed.write(&path).unwrap();
    control(&mut simulation, Key::S);
    assert_eq!(on_disk(&path), [x + 20.0, y - 1.0]);
    wait_for_gui(&mut simulation, "Replace the File");
    simulation.click_gui("Replace the File");
    simulation.run_frames(2);
    assert_eq!(on_disk(&path), [x, y]);
    assert!(!simulation.game().has_unsaved_changes());
    assert!(simulation.gui_rect("Replace the File").is_none());
}

fn script_is(editor: &Editor, text: &str) -> bool {
    editor
        .scripts()
        .script()
        .is_some_and(|script| script.text == text)
}

/// The text of the script shown.
fn script_text(simulation: &Simulation<Editor>) -> &str {
    &simulation.game().scripts().script().unwrap().text
}

/// Whether luau-lsp can be run, so tests that need it can say they're skipped if not. CI installs
/// it, and sets `WINGINE_LUAU_LSP` to it, which makes it a failure to be without it.
fn luau_lsp_runs() -> bool {
    let runs = Command::new(lsp::program())
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success());
    if !runs {
        assert!(
            std::env::var_os("WINGINE_LUAU_LSP").is_none(),
            "WINGINE_LUAU_LSP is set, but doesn't run"
        );
        eprintln!("luau-lsp isn't installed, so this test checks nothing");
    }
    runs
}

#[test]
fn double_clicking_a_script_opens_it_to_edit_and_save() {
    let folder = copy_of("pong", "script-edit");
    let mut simulation = editor(Some(folder.clone()));
    simulation.game_mut().scripts_mut().set_program(None);
    double_click_gui(&mut simulation, "opponent.luau");
    simulation.run_frames(2);
    assert_eq!(simulation.game().screen(), MainScreen::Script);
    let on_disk = fs::read_to_string(folder.join("opponent.luau")).unwrap();
    assert_eq!(script_text(&simulation), on_disk.replace("\r\n", "\n"));

    // Typing at the end, where Enter keeps the indentation and indents blocks.
    let end = script_text(&simulation).chars().count();
    simulation.game_mut().scripts_mut().go_to(end);
    simulation.run_frames(2);
    simulation.type_text("if ready then");
    simulation.tap(Key::Enter);
    simulation.type_text("serve()");
    simulation.tap(Key::Enter);
    simulation.run_frames(2);
    assert!(
        script_text(&simulation).ends_with("\nif ready then\n    serve()\n    "),
        "{:?}",
        script_text(&simulation)
    );
    assert!(simulation.gui_rect("opponent.luau*").is_some());

    control(&mut simulation, Key::S);
    let saved = fs::read_to_string(folder.join("opponent.luau")).unwrap();
    assert_eq!(saved.replace("\r\n", "\n"), script_text(&simulation));
    assert!(!simulation.game().scripts().is_dirty());
    assert!(simulation.gui_rect("opponent.luau").is_some());

    // The 2D screen is a click away, and the script stays open.
    simulation.click_gui("🖼 2D");
    assert_eq!(simulation.game().screen(), MainScreen::TwoD);
    assert_eq!(simulation.game().scripts().scripts().len(), 1);
}

#[test]
fn scripts_changed_elsewhere_are_read_again_or_kept_until_the_person_chooses() {
    let folder = copy_of("pong", "script-changed");
    let mut simulation = editor(Some(folder.clone()));
    simulation.game_mut().scripts_mut().set_program(None);
    simulation.game_mut().open_script("opponent.luau").unwrap();
    simulation.run_frames(3);
    let file = folder.join("opponent.luau");
    let type_at_start = |simulation: &mut Simulation<Editor>| {
        simulation.game_mut().scripts_mut().go_to(0);
        simulation.run_frames(2);
        simulation.type_text("--mine ");
        simulation.run_frames(2);
    };

    // With no changes of its own, a script is read again as its file changes.
    fs::write(&file, "return 1\n").unwrap();
    wait_for(&mut simulation, "the script to be read again", |editor| {
        script_is(editor, "return 1\n")
    });
    assert!(!simulation.game().scripts().is_dirty());
    assert!(simulation.gui_rect("Replace the File").is_none());

    // With some, both are kept until the person chooses, and Output says so.
    type_at_start(&mut simulation);
    assert_eq!(script_text(&simulation), "--mine return 1\n");
    fs::write(&file, "return 2\n").unwrap();
    wait_for_gui(&mut simulation, "Replace the File");
    let lines = simulation.game().output().lines();
    assert!(
        lines.iter().any(|line| {
            line.level == Level::Warning && line.text.contains("has unsaved changes here")
        }),
        "{lines:?}"
    );
    assert_eq!(script_text(&simulation), "--mine return 1\n");
    // Saving doesn't choose for the person.
    control(&mut simulation, Key::S);
    assert_eq!(fs::read_to_string(&file).unwrap(), "return 2\n");
    assert!(simulation.game().scripts().is_dirty());
    let errors = output_errors(&simulation);
    assert!(
        errors.iter().any(|line| line.contains("changed on disk")),
        "{errors:#?}"
    );

    // Reading it again drops the changes here...
    simulation.click_gui("Read It Again");
    simulation.run_frames(2);
    assert_eq!(script_text(&simulation), "return 2\n");
    assert!(!simulation.game().scripts().is_dirty());
    assert!(simulation.gui_rect("Replace the File").is_none());

    // ...and replacing the file keeps them. Saving looks at the file itself, so it writes over
    // nothing whether or not the folder's watcher has said yet that the file changed.
    type_at_start(&mut simulation);
    fs::write(&file, "return 3\n").unwrap();
    control(&mut simulation, Key::S);
    assert_eq!(fs::read_to_string(&file).unwrap(), "return 3\n");
    wait_for_gui(&mut simulation, "Replace the File");
    simulation.click_gui("Replace the File");
    simulation.run_frames(2);
    assert_eq!(fs::read_to_string(&file).unwrap(), "--mine return 2\n");
    assert!(!simulation.game().scripts().is_dirty());
    assert!(simulation.gui_rect("Replace the File").is_none());
}

#[test]
fn scripts_edited_from_outside_keep_the_cursor_with_its_text() {
    let mut simulation = editor(Some(copy_of("pong", "script-edited-outside")));
    simulation
        .game_mut()
        .scripts_mut()
        .set_program(Some("no-such-luau-lsp".into()));
    simulation.game_mut().open_script("main.luau").unwrap();
    simulation.run_frames(3);
    simulation.game_mut().scripts_mut().go_to(2);
    simulation.run_frames(2);
    simulation.type_text("A");
    simulation.run_frames(2);
    assert!(script_text(&simulation).starts_with("--A Pong"));

    // Text put in before the cursor, and replaced after it, as a tool would, leaves the
    // person's unsaved typing in place and the cursor beside it.
    let scripts = simulation.game_mut().scripts_mut();
    assert!(scripts.edit("main.luau", 0..0, "XY"));
    assert!(scripts.edit("main.luau", 6..10, "Ping"));
    assert!(!scripts.edit("nowhere.luau", 0..0, "lost"));
    assert_eq!(scripts.cursor(), 5);
    simulation.run_frames(2);
    simulation.type_text("B");
    simulation.run_frames(2);
    assert!(
        script_text(&simulation).starts_with("XY--AB Ping against"),
        "{}",
        &script_text(&simulation)[..30]
    );
    assert!(simulation.game().scripts().script().unwrap().is_dirty());
}

#[test]
fn without_luau_lsp_scripts_are_edited_unchecked() {
    let mut simulation = editor(Some(copy_of("pong", "script-unchecked")));
    simulation
        .game_mut()
        .scripts_mut()
        .set_program(Some("no-such-luau-lsp".into()));
    simulation.game_mut().open_script("main.luau").unwrap();
    simulation.run_frames(3);
    let lines = simulation.game().output().lines();
    assert!(
        lines
            .iter()
            .any(|line| line.level == Level::Warning && line.text.contains("isn't installed")),
        "{lines:?}"
    );
    simulation.game_mut().scripts_mut().go_to(0);
    simulation.run_frames(2);
    simulation.type_text("--");
    simulation.run_frames(2);
    assert!(script_text(&simulation).starts_with("---- Pong"));
}

#[test]
fn luau_lsp_checks_scripts_as_they_are_typed() {
    if !luau_lsp_runs() {
        return;
    }
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("editor/script-checked");
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    let main = "local wg = require(\"@wingine\")\nlocal font = wg.graphics.default_font()\n\nfunction draw()\n    wg.graphics.draw_text(font, \"hi\", 0, 0, \"#ffffff\")\nend\n";
    fs::write(folder.join("main.luau"), main).unwrap();
    let mut simulation = editor(Some(folder));
    simulation.game_mut().open_script("main.luau").unwrap();
    wait_for(&mut simulation, "luau-lsp to start", |editor| {
        editor.scripts().is_checking()
    });
    simulation.run_frames(10);
    assert!(
        simulation
            .game()
            .scripts()
            .script()
            .unwrap()
            .diagnostics
            .is_empty()
    );

    // Resting the pointer on a name shows its type and docs, from the engine's definitions.
    let at = main.find("default_font").unwrap() + 3;
    let [x, y] = simulation.game().scripts().screen_pos(at).unwrap();
    simulation.move_mouse(x, y);
    wait_for(&mut simulation, "the hover", |editor| {
        editor
            .scripts()
            .hover_text()
            .is_some_and(|text| text.contains("built-in pixel font"))
    });
    let hover = simulation.game().scripts().hover_text().unwrap();
    assert!(hover.contains("default_font(): Font"), "{hover}");
    // A keyword the server says nothing about isn't asked about again and again.
    let at = main.find("local").unwrap() + 2;
    let [x, y] = simulation.game().scripts().screen_pos(at).unwrap();
    simulation.move_mouse(x, y);
    simulation.run_frames(1);
    wait_for(&mut simulation, "the keyword's hover", |editor| {
        editor.scripts().hover_answered()
    });
    assert_eq!(simulation.game().scripts().hover_text(), None);
    settle(&mut simulation);
    simulation.move_mouse(1.0, 1.0);

    // Typing a field of the engine's tables offers them, narrowed as more is typed.
    let end = main.chars().count();
    simulation.game_mut().scripts_mut().go_to(end);
    simulation.run_frames(2);
    simulation.type_text("wg.graphics.draw_t");
    wait_for(&mut simulation, "completions", |editor| {
        !editor.scripts().completions().is_empty()
    });
    let offered = simulation.game().scripts().completions();
    assert!(offered.contains(&"draw_text"), "{offered:?}");
    assert!(
        offered.iter().all(|label| label.contains("draw_t")),
        "{offered:?}"
    );
    simulation.type_text("e");
    simulation.run_frames(2);
    assert_eq!(
        simulation.game().scripts().completions(),
        ["draw_text", "draw_text_3d", "draw_text_layout"]
    );
    simulation.tap(Key::Enter);
    simulation.run_frames(2);
    assert!(script_text(&simulation).ends_with("wg.graphics.draw_text"));

    // Opening its call shows its parameters.
    simulation.type_text("(");
    wait_for(&mut simulation, "the signature", |editor| {
        editor.scripts().signature_text().is_some()
    });
    let signature = simulation.game().scripts().signature_text().unwrap();
    assert!(signature.contains("font: Font"), "{signature}");

    // A mistake is found, and shown where it is.
    simulation.type_text("1)");
    let wrong_font = |editor: &Editor| {
        let problems = &editor.scripts().script().unwrap().diagnostics;
        problems
            .iter()
            .find(|problem| problem.message.contains("Expected this to be 'Font'"))
            .cloned()
    };
    wait_for(&mut simulation, "the problem", |editor| {
        wrong_font(editor).is_some()
    });
    let problem = wrong_font(simulation.game()).unwrap();
    assert_eq!((problem.start.line, problem.start.character), (6, 22));
    assert_eq!(problem.severity, Severity::Error);
}

#[test]
fn the_examples_scripts_check_against_the_engines_definitions() {
    if !luau_lsp_runs() {
        return;
    }
    let (definitions, luaurc) = lsp::support_files().unwrap();
    for game in [
        "pong", "rpg", "shmup", "garden", "orchard", "cellar", "course",
    ] {
        let folder = examples().join(game);
        let scripts: Vec<String> = project_scripts(&folder, "");
        let output = Command::new(lsp::program())
            .arg("analyze")
            .arg("--platform=standard")
            .arg(format!("--definitions=@wingine={}", definitions.display()))
            .arg(format!("--base-luaurc={}", luaurc.display()))
            .args(&scripts)
            .current_dir(&folder)
            .output()
            .unwrap();
        let printed = String::from_utf8_lossy(&output.stdout).into_owned()
            + &String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{game}:\n{printed}");
    }
}

/// The scripts in the game in `folder`, apart from scene and tileset files, by their paths in it.
fn project_scripts(folder: &Path, path: &str) -> Vec<String> {
    let mut scripts = Vec::new();
    for entry in fs::read_dir(folder.join(path)).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().into_string().unwrap();
        let inside = if path.is_empty() {
            name.clone()
        } else {
            format!("{path}/{name}")
        };
        if entry.file_type().unwrap().is_dir() {
            scripts.extend(project_scripts(folder, &inside));
        } else if name.ends_with(".luau")
            && !name.ends_with(".scene.luau")
            && !name.ends_with(".tileset.luau")
        {
            scripts.push(inside);
        }
    }
    scripts
}

/// A song for the Music screen's tests: a section of two bars looping a pattern with a note.
const SONG: &str = r#"return {
    format = 1,
    start = "verse",
    instruments = { lead = { wave = "square", decay = 0.2, sustain = 0.5 } },
    tracks = { { name = "melody", instrument = "lead" } },
    patterns = { tune = { bars = 1, notes = { { 0, "C5", 1 } } } },
    sections = { verse = { bars = 2, tracks = { melody = "tune" }, next = "verse" } },
}"#;

/// A copy of Pong with [`SONG`] beside its scripts, as `tune.song.luau`.
fn song_game(test: &str) -> PathBuf {
    let folder = copy_of("pong", test);
    let song = SongFile::parse(SONG, "tune.song.luau").unwrap();
    song.write(folder.join("tune.song.luau")).unwrap();
    folder
}

/// The editor of `folder`, with its song open on the Music screen.
fn song_editor(folder: &Path) -> Simulation<Editor> {
    let mut simulation = editor(Some(folder.to_owned()));
    double_click_gui(&mut simulation, "tune.song.luau");
    simulation.run_frames(3);
    simulation
}

fn pitch(name: &str) -> Pitch {
    Pitch::from_name(name).unwrap()
}

#[test]
fn scene_and_song_tabs_scroll_rather_than_widen_their_screens() {
    let folder = copy_of("garden", "many_tabs");
    let song = SongFile::parse(SONG, "tune.song.luau").unwrap();
    for i in 1..=12 {
        let scene = format!("a-scene-with-a-long-name-{i}.scene.luau");
        fs::copy(folder.join("garden.scene.luau"), folder.join(scene)).unwrap();
        let tune = folder.join(format!("a-song-with-a-long-name-{i}.song.luau"));
        song.write(tune).unwrap();
    }
    let mut simulation = editor(Some(folder));

    // More scenes than fit across leave the Inspector where it was, and the tab of the one
    // opened last scrolls into view.
    for i in 1..=12 {
        let scene = format!("a-scene-with-a-long-name-{i}.scene.luau");
        simulation.game_mut().open_scene(&scene).unwrap();
        simulation.run_frames(4);
    }
    simulation.run_frames(30);
    let inspector = simulation.gui_rect("Inspector").expect("the Inspector");
    let last = simulation
        .gui_rect("a-scene-with-a-long-name-12.scene.luau")
        .expect("its tab");
    assert!(
        last.x + last.w <= inspector.x,
        "{last:?} is under {inspector:?}"
    );

    // And so with songs, whose screen is the window's width.
    for i in 1..=12 {
        let tune = format!("a-song-with-a-long-name-{i}.song.luau");
        simulation.game_mut().open_song(&tune).unwrap();
        simulation.run_frames(4);
    }
    simulation.run_frames(30);
    let last = simulation
        .gui_rect("a-song-with-a-long-name-12.song.luau")
        .expect("its tab");
    assert!(last.x + last.w <= 1600.0, "{last:?} is past the window");
}

/// Where `beat` of `pitch`'s row is in the piano roll.
fn roll_point(simulation: &Simulation<Editor>, beat: f64, pitch: Pitch) -> [f32; 2] {
    simulation
        .game()
        .music()
        .roll_point(beat, pitch)
        .expect("the piano roll shows")
}

/// The notes of the pattern `tune` of the song shown, as beats, pitches and lengths.
fn tune(simulation: &Simulation<Editor>) -> Vec<(f64, String, f64)> {
    let song = simulation.game().music().song().expect("a song is open");
    song.file().patterns["tune"]
        .notes
        .iter()
        .map(|note| (note.beat, note.pitch.to_string(), note.length))
        .collect()
}

fn click_at(simulation: &mut Simulation<Editor>, button: MouseButton, [x, y]: [f32; 2]) {
    simulation.click(button, x, y);
    simulation.run_frames(2);
}

#[test]
fn double_clicking_a_song_opens_it_on_the_music_screen() {
    let folder = song_game("song-open");
    let mut simulation = song_editor(&folder);
    assert_eq!(simulation.game().screen(), MainScreen::Music);
    let music = simulation.game().music();
    assert_eq!(music.songs().len(), 1);
    let song = music.song().unwrap();
    assert_eq!(song.selection.pattern.as_deref(), Some("tune"));
    assert_eq!(song.selection.section.as_deref(), Some("verse"));
    for label in [
        "Piano Roll",
        "Tempo",
        "Play Song",
        "Section verse",
        "melody in verse",
    ] {
        assert!(simulation.gui_rect(label).is_some(), "{label}");
    }
    // The other screens are a click away, and the song stays open.
    simulation.click_gui("🖼 2D");
    assert_eq!(simulation.game().screen(), MainScreen::TwoD);
    simulation.click_gui("🎵 Music");
    simulation.run_frames(2);
    assert_eq!(simulation.game().screen(), MainScreen::Music);
    assert!(simulation.gui_rect("tune.song.luau").is_some());
}

#[test]
fn notes_are_added_moved_lengthened_and_removed_in_the_piano_roll() {
    let folder = song_game("song-notes");
    let mut simulation = song_editor(&folder);
    let c5 = (0.0, "C5".to_owned(), 1.0);

    // A click adds a note a step long, on the step it's in.
    let at = roll_point(&simulation, 1.1, pitch("E5"));
    click_at(&mut simulation, MouseButton::Left, at);
    assert_eq!(tune(&simulation), [c5.clone(), (1.0, "E5".into(), 0.25)]);
    assert!(simulation.gui_rect("tune.song.luau*").is_some());

    // Dragging it moves it, by steps and rows.
    let from = roll_point(&simulation, 1.05, pitch("E5"));
    let to = roll_point(&simulation, 2.05, pitch("D5"));
    drag(&mut simulation, from, to);
    assert_eq!(tune(&simulation), [c5.clone(), (2.0, "D5".into(), 0.25)]);

    // Dragging its right end lengthens it.
    let [x, y] = roll_point(&simulation, 2.25, pitch("D5"));
    let to = roll_point(&simulation, 3.0, pitch("D5"));
    drag(&mut simulation, [x - 2.0, y], to);
    assert_eq!(tune(&simulation), [c5.clone(), (2.0, "D5".into(), 1.0)]);

    // A right-click removes it; undo puts it back, and redo takes it away again.
    let on = roll_point(&simulation, 2.5, pitch("D5"));
    click_at(&mut simulation, MouseButton::Right, on);
    assert_eq!(tune(&simulation), std::slice::from_ref(&c5));
    control(&mut simulation, Key::Z);
    assert_eq!(tune(&simulation), [c5.clone(), (2.0, "D5".into(), 1.0)]);
    simulation.key_down(Key::LeftControl);
    simulation.tap(Key::Y);
    simulation.key_up(Key::LeftControl);
    simulation.run_frames(2);
    assert_eq!(tune(&simulation), std::slice::from_ref(&c5));

    // Saving writes the song as the engine writes songs.
    click_at(&mut simulation, MouseButton::Left, at);
    control(&mut simulation, Key::S);
    let text = fs::read_to_string(folder.join("tune.song.luau")).unwrap();
    let saved = SongFile::parse(&text, "tune.song.luau").unwrap();
    assert_eq!(saved.to_luau().unwrap(), text.replace("\r\n", "\n"));
    assert_eq!(&saved, simulation.game().music().song().unwrap().file());
    assert!(!simulation.game().has_unsaved_changes());
}

#[test]
fn songs_changed_elsewhere_are_read_again_or_kept_until_the_person_chooses() {
    let folder = song_game("song-changed");
    let mut simulation = song_editor(&folder);
    let path = folder.join("tune.song.luau");
    let mut changed = SongFile::read(&path).unwrap();
    let tempo = |simulation: &Simulation<Editor>| {
        let song = simulation.game().music().song().expect("a song is open");
        song.file().tempo
    };
    let on_disk = |path: &Path| {
        let file = SongFile::read(path).unwrap();
        (file.tempo, file.patterns["tune"].notes.len())
    };

    // With no changes of its own, a song is read again as its file changes.
    changed.tempo = 90.0;
    changed.write(&path).unwrap();
    wait_for(&mut simulation, "the song to be read again", |editor| {
        editor.music().song().unwrap().file().tempo == 90.0
    });
    assert!(!simulation.game().has_unsaved_changes());
    assert!(simulation.gui_rect("Replace the File").is_none());

    // With some, both are kept until the person chooses, and Output says so.
    let at = roll_point(&simulation, 1.1, pitch("E5"));
    click_at(&mut simulation, MouseButton::Left, at);
    assert_eq!(tune(&simulation).len(), 2);
    changed.tempo = 100.0;
    changed.write(&path).unwrap();
    wait_for_gui(&mut simulation, "Replace the File");
    let lines = simulation.game().output().lines();
    assert!(
        lines.iter().any(|line| {
            line.level == Level::Warning && line.text.contains("has unsaved changes here")
        }),
        "{lines:?}"
    );
    assert_eq!((tempo(&simulation), tune(&simulation).len()), (90.0, 2));
    // Saving doesn't choose for the person.
    control(&mut simulation, Key::S);
    assert_eq!(on_disk(&path), (100.0, 1));
    assert!(simulation.game().has_unsaved_changes());

    // Reading it again drops the change here, which undo brings back...
    simulation.click_gui("Read It Again");
    simulation.run_frames(2);
    assert_eq!((tempo(&simulation), tune(&simulation).len()), (100.0, 1));
    assert!(!simulation.game().has_unsaved_changes());
    assert!(simulation.gui_rect("Replace the File").is_none());
    control(&mut simulation, Key::Z);
    assert_eq!((tempo(&simulation), tune(&simulation).len()), (90.0, 2));
    assert!(simulation.game().has_unsaved_changes());

    // ...and replacing the file keeps it. Saving looks at the file itself, so it writes over
    // nothing whether or not the folder's watcher has said yet that the file changed.
    changed.tempo = 110.0;
    changed.write(&path).unwrap();
    control(&mut simulation, Key::S);
    assert_eq!(on_disk(&path), (110.0, 1));
    wait_for_gui(&mut simulation, "Replace the File");
    simulation.click_gui("Replace the File");
    simulation.run_frames(2);
    assert_eq!(on_disk(&path), (90.0, 2));
    assert!(!simulation.game().has_unsaved_changes());
    assert!(simulation.gui_rect("Replace the File").is_none());
}

#[test]
fn songs_play_change_as_they_play_and_stop() {
    let folder = song_game("song-play");
    let mut simulation = song_editor(&folder);
    simulation.click_gui("Play Song");
    simulation.run_frames(30);
    let music = simulation.game().music();
    assert!(music.is_playing());
    let performance = music.performance().unwrap();
    assert_eq!(
        simulation.next_frame_in(),
        Some(0.0),
        "it draws while it plays"
    );
    let beat = simulation
        .context()
        .audio()
        .song(performance)
        .unwrap()
        .position()
        .beat;
    assert!(beat > 0.5, "{beat}");

    // A note added as it plays plays the changed song from where it was.
    let at = roll_point(&simulation, 3.0, pitch("E5"));
    click_at(&mut simulation, MouseButton::Left, at);
    assert_eq!(tune(&simulation).len(), 2);
    let changed = simulation.game().music().performance().unwrap();
    assert_ne!(changed, performance);
    let position = simulation
        .context()
        .audio()
        .song(changed)
        .unwrap()
        .position();
    assert!(position.beat >= beat, "{} after {beat}", position.beat);
    assert!(simulation.context().audio().song(performance).is_none());

    simulation.click_gui("Stop Song");
    assert!(!simulation.game().music().is_playing());
    settle(&mut simulation);
    assert_eq!(simulation.next_frame_in(), None);
}

#[test]
fn instruments_tracks_and_sections_are_added_and_changed() {
    let folder = song_game("song-parts");
    let mut simulation = song_editor(&folder);
    simulation.click_gui("Add Instrument");
    simulation.run_frames(2);
    type_into(&mut simulation, "Attack", "0.5");
    type_into(&mut simulation, "Tempo", "90");
    simulation.click_gui("+ Track");
    simulation.run_frames(2);
    simulation.click_gui("+ Section");
    simulation.run_frames(2);
    type_into(&mut simulation, "Section Bars", "3");
    let song = simulation.game().music().song().unwrap();
    let file = song.file();
    assert_eq!(file.instruments["instrument"].attack, 0.5);
    assert_eq!(file.tempo, 90.0);
    assert_eq!(file.tracks[1].name, "track");
    assert_eq!(file.tracks[1].instrument, "instrument");
    assert_eq!(file.sections["section"].bars, 3);
    assert_eq!(file.sections["verse"].next.as_deref(), Some("section"));
    assert_eq!(songs::section_order(file), ["verse", "section"]);
    assert!(simulation.gui_rect("track in section").is_some());

    // Each was a change of its own.
    control(&mut simulation, Key::Z);
    let song = simulation.game().music().song().unwrap();
    assert_eq!(song.file().sections["section"].bars, 4);
    assert!(
        simulation
            .game_mut()
            .music_mut()
            .song_mut()
            .unwrap()
            .song()
            .is_ok()
    );
}

#[test]
fn songs_are_made_baked_and_closed_from_the_file_menu() {
    let folder = copy_of("pong", "song-new");
    let mut simulation = editor(Some(folder.clone()));
    simulation.click_gui("🎵 Music");
    simulation.run_frames(2);
    menu(&mut simulation, "File", "New Song…");
    simulation.run_frames(2);
    simulation.click_gui("Create");
    simulation.run_frames(2);
    let path = folder.join("music/new.song.luau");
    assert_eq!(SongFile::read(&path).unwrap(), songs::new_song());
    assert_eq!(simulation.game().music().songs().len(), 1);

    menu(&mut simulation, "File", "Bake to WAV");
    let baked = Sound::load(folder.join("music/new.wav")).unwrap();
    // Four bars of four beats at 120 a minute, looping.
    assert!(
        (baked.duration() - 8.0).abs() < 0.01,
        "{}",
        baked.duration()
    );
    let lines = simulation.game().output().lines();
    assert!(
        lines
            .iter()
            .any(|line| line.text.contains("Baked music/new.wav")),
        "{lines:?}"
    );

    // Closing a song with changes asks first.
    let at = roll_point(&simulation, 0.0, pitch("C5"));
    click_at(&mut simulation, MouseButton::Left, at);
    menu(&mut simulation, "File", "Close Song");
    simulation.run_frames(2);
    assert_eq!(simulation.game().music().songs().len(), 1);
    simulation.click_gui("Don't Save");
    simulation.run_frames(2);
    assert!(simulation.game().music().songs().is_empty());
    assert!(!simulation.game().has_unsaved_changes());
}
