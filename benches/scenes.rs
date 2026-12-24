//! What scenes cost: posing a rigged character by its clips, adding copies of it, loading a level
//! that places it many times, and moving particles on in stacks; and from Luau, writing to a node
//! a few nodes down, adding copies of the character, and a menu over a long stack's items. Run
//! with `cargo bench --bench scenes`.
//!
//! The character is the orchard's picker. Each case reports the median of [`BATCHES`] batches, per
//! operation; the Luau cases the median time `update` took over [`FRAMES`] updates, per operation.

use std::{
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use wingine::{
    WindowConfig,
    headless::{Headless, Simulation},
    runtime::LuauGame,
    scene::{Scene, SceneFile},
};

const BATCHES: usize = 15;
/// Updates a Luau case runs before measuring, and those it measures.
const WARMUP: u32 = 30;
const FRAMES: u32 = 120;
/// Writes to a node an update of the Luau cases makes.
const WRITES: usize = 1000;
/// Items of the menu, in a stack.
const ITEMS: usize = 100;
/// Poses a batch.
const POSES: usize = 1000;
/// Copies of the picker a batch adds.
const COPIES: usize = 100;
/// Pickers the level places.
const PICKERS: usize = 50;
/// Stacks of particles, each of [`EMITTERS`] emitters, two deep, in the particles case.
const STACKS: usize = 20;
const EMITTERS: usize = 10;

fn main() {
    let orchard = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/orchard");
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("scenes-bench");
    fs::create_dir_all(&folder).unwrap();
    for file in ["orchard.png", "picker.scene.luau"] {
        fs::copy(orchard.join(file), folder.join(file)).unwrap();
    }
    fs::write(folder.join("level.scene.luau"), level()).unwrap();
    fs::write(folder.join("particles.scene.luau"), particles()).unwrap();

    let mut headless = Headless::new().expect("a GPU adapter is available");
    let ctx = headless.context();
    let picker = Scene::load(ctx, &folder, "picker.scene.luau").unwrap();
    let clips: Vec<_> = SceneFile::read(folder.join("picker.scene.luau"))
        .unwrap()
        .clips
        .into_values()
        .collect();
    let tracks: usize = clips.iter().map(|clip| clip.tracks.len()).sum();
    println!(
        "The median of {BATCHES} batches, the picker having {} nodes and {} clips of {tracks} \
         tracks in all:",
        picker.descendants(picker.root()).len(),
        clips.len(),
    );

    let mut posed = picker.clone();
    let root = posed.root();
    report(
        "Scene::pose, the picker, by each of its clips in turn",
        POSES,
        || {
            for i in 0..POSES {
                let clip = &clips[i % clips.len()];
                posed.pose(root, clip, i as f32 * 0.013, 1.0).unwrap();
            }
        },
    );

    // As a scene a 3D physics world follows is posed.
    posed.keep_changes();
    report(
        "Scene::pose, the same, the scene keeping which nodes change",
        POSES,
        || {
            for i in 0..POSES {
                let clip = &clips[i % clips.len()];
                posed.pose(root, clip, i as f32 * 0.013, 1.0).unwrap();
            }
        },
    );

    report("Scene::add, a copy of the picker", COPIES, || {
        let mut scene = picker.clone();
        let root = scene.root();
        for i in 0..COPIES {
            let name = format!("copy{i}");
            scene
                .add(root, &picker, picker.root(), Some(&name))
                .unwrap();
        }
    });

    report(
        &format!("Scene::load, a level placing {PICKERS} pickers"),
        1,
        || {
            Scene::load(ctx, &folder, "level.scene.luau").unwrap();
        },
    );

    let mut particles = Scene::load(ctx, &folder, "particles.scene.luau").unwrap();
    let root = particles.root();
    report(
        &format!(
            "Scene::advance_particles, {} emitters in fitting stacks",
            STACKS * EMITTERS
        ),
        1,
        || particles.advance_particles(root, 1.0 / 60.0),
    );

    fs::write(folder.join("view.scene.luau"), VIEW).unwrap();
    fs::write(folder.join("menu.scene.luau"), menu()).unwrap();
    println!("Luau, the median of {FRAMES} updates:");
    for (name, case, count, main) in [
        (
            "set-tint",
            "node:set_tint, a sprite five nodes down",
            WRITES,
            format!(
                "local wg = require('@wingine')
                local level = wg.scene.load('level.scene.luau')
                local node = level:find('picker7/hips/body/arm_b/forearm_b')
                function update(dt)
                    for i = 1, {WRITES} do
                        node:set_tint(0xffffffff)
                    end
                end"
            ),
        ),
        (
            "set-position-3d",
            "node:set_position_3d, a mesh five nodes down",
            WRITES,
            format!(
                "local wg = require('@wingine')
                local level = wg.scene.load('view.scene.luau')
                local node = level:find('view/a/b/c/box')
                local at = vector.create(1, 2, 3)
                function update(dt)
                    for i = 1, {WRITES} do
                        node:set_position_3d(at)
                    end
                end"
            ),
        ),
        (
            "add-loaded",
            "node:add(scene.load(the picker)), and its removal",
            COPIES,
            format!(
                "local wg = require('@wingine')
                local level = wg.scene.load('level.scene.luau')
                function update(dt)
                    for i = 1, {COPIES} do
                        level:add(wg.scene.load('picker.scene.luau'), 'copy'):remove()
                    end
                end"
            ),
        ),
        (
            "add-kept",
            "node:add(the picker, loaded once), and its removal",
            COPIES,
            format!(
                "local wg = require('@wingine')
                local level = wg.scene.load('level.scene.luau')
                local picker = wg.scene.load('picker.scene.luau')
                function update(dt)
                    for i = 1, {COPIES} do
                        level:add(picker, 'copy'):remove()
                    end
                end"
            ),
        ),
        (
            "menu",
            "menu:update, a menu of 100 items in a stack",
            1,
            "local wg = require('@wingine')
            local scene = wg.scene.load('menu.scene.luau')
            local menu = wg.ui.menu(scene:find('menu'))
            function update(dt)
                menu:update()
            end"
            .to_owned(),
        ),
    ] {
        let game = folder.join(name);
        fs::create_dir_all(&game).unwrap();
        for file in [
            "orchard.png",
            "picker.scene.luau",
            "level.scene.luau",
            "view.scene.luau",
            "menu.scene.luau",
        ] {
            fs::copy(folder.join(file), game.join(file)).unwrap();
        }
        fs::write(game.join("main.luau"), main).unwrap();
        let each = update_time(&game) / count as f64 * 1e6;
        println!("  {case:<62}{each:>9.2} us each");
    }

    if cfg!(debug_assertions) {
        println!("(a debug build: run `cargo bench` for one built for speed)");
    }
}

/// The median time the Luau game in `game` took to update, in seconds, once it's warmed up.
fn update_time(game: &Path) -> f64 {
    let config = WindowConfig {
        width: 320,
        height: 180,
        ..Default::default()
    };
    let mut simulation = Simulation::new(&config, |ctx| LuauGame::load(ctx, game))
        .expect("a GPU adapter is available");
    simulation.run_frames(WARMUP);
    let mut times: Vec<f32> = (0..FRAMES)
        .map(|_| {
            simulation.step();
            simulation.context().frame_stats().update
        })
        .collect();
    if let Some(err) = simulation.game().error() {
        panic!("{}: {err}", game.display());
    }
    times.sort_by(f32::total_cmp);
    f64::from(times[times.len() / 2])
}

/// A 3D view of a box three plain nodes down.
const VIEW: &str = "return {
    format = 4,
    children = {
        {
            name = \"view\", kind = \"view3d\", width = 320, height = 180,
            camera = { position = { 0, 30, 40 }, target = { 0, 0, 0 } },
            children = {
                { name = \"a\", kind = \"node\", children = {
                    { name = \"b\", kind = \"node\", children = {
                        { name = \"c\", kind = \"node\", children = {
                            { name = \"box\", kind = \"mesh\", shape = \"cuboid\" },
                        } },
                    } },
                } },
            },
        },
    },
}
";

/// A stack of [`ITEMS`] rows, each a plain node holding a label, as a menu's items are.
fn menu() -> String {
    let mut text = String::from(
        "return {\n    format = 4,\n    children = {\n        { name = \"menu\", kind = \
         \"stack\", gap = 2, children = {\n",
    );
    for i in 0..ITEMS {
        writeln!(
            text,
            "            {{ name = \"row{i}\", kind = \"node\", children = {{ {{ name = \
             \"label\", kind = \"text\", text = \"Item {i}\" }} }} }},"
        )
        .unwrap();
    }
    text.push_str("        } },\n    },\n}\n");
    text
}

/// Runs `batch`, which does `count` of what's measured, [`BATCHES`] times, and reports the median
/// time each took.
fn report(case: &str, count: usize, mut batch: impl FnMut()) {
    batch();
    let mut times: Vec<Duration> = (0..BATCHES)
        .map(|_| {
            let start = Instant::now();
            batch();
            start.elapsed()
        })
        .collect();
    times.sort();
    let each = times[BATCHES / 2].as_secs_f64() / count as f64 * 1e6;
    println!("  {case:<62}{each:>9.2} us each");
}

/// A level placing [`PICKERS`] pickers in a row.
fn level() -> String {
    let mut text = String::from("return {\n    format = 4,\n    children = {\n");
    for i in 0..PICKERS {
        writeln!(
            text,
            "        {{ name = \"picker{i}\", kind = \"instance\", x = {}, y = 100, \
             scene = \"picker.scene.luau\" }},",
            i * 20
        )
        .unwrap();
    }
    text.push_str("    },\n}\n");
    text
}

/// [`STACKS`] stacks in a stack, each of [`EMITTERS`] emitters in areas, all fitting what they
/// hold.
fn particles() -> String {
    let mut text = String::from(
        "return {\n    format = 4,\n    children = {\n        { name = \"column\", kind = \
         \"stack\", gap = 2, children = {\n",
    );
    for i in 0..STACKS {
        writeln!(
            text,
            "            {{ name = \"row{i}\", kind = \"stack\", direction = \"row\", gap = 2, \
             children = {{"
        )
        .unwrap();
        for j in 0..EMITTERS {
            writeln!(
                text,
                "                {{ name = \"emitter{j}\", kind = \"particles\", width = 8, \
                 height = 8, rate = 20, lifetime = {{ 0.5, 1 }}, speed = {{ 10, 20 }} }},"
            )
            .unwrap();
        }
        text.push_str("            } },\n");
    }
    text.push_str("        } },\n    },\n}\n");
    text
}
