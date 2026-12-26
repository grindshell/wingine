//! Tests for the runtime that runs games written in Luau, with small games written to temporary
//! folders.

use std::{
    f32::consts::FRAC_PI_2,
    fs,
    path::{Path, PathBuf},
};

use wingine::{
    Error, Fullscreen, WindowIcon,
    graphics::{Resolution, Scaling},
    headless::Simulation,
    input::{GamepadButton, Key, MouseButton, Stick},
    runtime::{self, LibraryConfig, LuauGame},
};

/// Writes a game made of `files`, each a path in the game's folder and its contents, to a fresh
/// folder named after `test`.
fn game(test: &str, files: &[(&str, &str)]) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("runtime-tests")
        .join(test);
    if folder.exists() {
        fs::remove_dir_all(&folder).unwrap();
    }
    for (path, contents) in files {
        let path = folder.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
    folder
}

/// A 20x20 canvas in a 20x20 window, so screenshots are canvas pixels.
const SMALL_WINDOW: &str =
    "return { width = 20, height = 20, resolution = { width = 20, height = 20 } }";

fn simulation(folder: &Path) -> Simulation<LuauGame> {
    let config = runtime::config(folder).expect("settings load");
    Simulation::new(&config.window, |ctx| {
        LuauGame::load_with(ctx, folder, &config)
    })
    .expect("game starts")
}

/// The error that stopped the game, which a test expects there to be.
fn stopped_with(simulation: &Simulation<LuauGame>) -> String {
    let err = simulation.game().error().expect("the game stopped");
    err.to_string()
}

#[test]
fn settings_come_from_conf_luau() {
    let folder = game(
        "settings",
        &[(
            "conf.luau",
            "return {
                title = 'Settings',
                width = 640,
                height = 480,
                resizable = false,
                fullscreen = 'exclusive',
                resolution = { width = 160, height = 120 },
                scaling = 'stretch',
                density = 2,
                vsync = false,
                update_rate = 60,
                debug_key = 'F3',
                identity = 'settings-test',
                libraries = { 'physics', { name = 'particle_fx', optional = true } },
            }",
        )],
    );
    let config = runtime::config(&folder).unwrap();
    let window = &config.window;
    assert_eq!(window.title, "Settings");
    assert_eq!([window.width, window.height], [640, 480]);
    assert!(!window.resizable);
    assert_eq!(window.fullscreen, Fullscreen::Exclusive);
    assert_eq!(window.scaling, Scaling::Stretch);
    assert_eq!(window.density, 2);
    assert!(!window.vsync);
    assert_eq!(window.update_rate, Some(60.0));
    assert_eq!(window.debug_key, Some(Key::F3));
    assert_eq!(window.identity, "settings-test");
    assert_eq!(
        window.resolution,
        Resolution::Fixed {
            width: 160,
            height: 120
        }
    );
    let library = |name: &str, optional| LibraryConfig {
        name: name.into(),
        optional,
    };
    assert_eq!(
        config.libraries,
        [library("physics", false), library("particle_fx", true)]
    );
}

#[test]
fn icons_are_square_pngs_in_the_games_folder() {
    let folder = game(
        "icon",
        &[
            ("conf.luau", "return { icon = 'art/icon.png' }"),
            ("main.luau", ""),
        ],
    );
    fs::create_dir_all(folder.join("art")).unwrap();
    write_png(&folder.join("art/icon.png"), 2, 2, &[RED, BLUE, BLUE, RED]);
    let config = runtime::config(&folder).unwrap();
    let icon = config.window.icon.expect("an icon");
    assert_eq!(icon.size(), 2);
    assert_eq!(
        icon,
        WindowIcon::from_rgba([RED, BLUE, BLUE, RED].concat(), 2, 2).unwrap()
    );
    // A game with an icon runs as any other, without a window to show it.
    simulation(&folder).step();

    write_png(&folder.join("art/icon.png"), 2, 1, &[RED, BLUE]);
    let err = runtime::config(&folder).unwrap_err().to_string();
    assert!(err.contains("`icon`"), "{err}");
    assert!(err.contains("must be square, not 2x1"), "{err}");
    fs::write(folder.join("art/icon.png"), "not a picture").unwrap();
    let err = runtime::config(&folder).unwrap_err().to_string();
    assert!(err.contains("icon.png"), "{err}");
    fs::remove_file(folder.join("art/icon.png")).unwrap();
    let err = runtime::config(&folder).unwrap_err().to_string();
    assert!(err.contains("failed to read"), "{err}");

    // An icon outside the folder isn't read, though it's there.
    let above = folder.parent().unwrap().join("icon-above.png");
    write_png(&above, 1, 1, &[RED]);
    let rooted = above.display().to_string().replace('\\', "/");
    for path in ["../icon-above.png", "art/../../icon-above.png", &rooted] {
        let conf = format!("return {{ icon = '{path}' }}");
        fs::write(folder.join("conf.luau"), conf).unwrap();
        let err = runtime::config(&folder).unwrap_err().to_string();
        assert!(err.contains("`icon`"), "{path}: {err}");
        assert!(err.contains("the folder it's loaded from"), "{path}: {err}");
    }
}

#[test]
fn conf_luau_is_text_that_stops_and_requires_nothing() {
    // An editor reads a game's settings before anyone has trusted the game, so they're held to
    // what a scene file is: they can't loop for long, fill memory, be bytecode or read modules.
    let folder = game(
        "conf_bounded",
        &[("settings.luau", "return { title = 'Elsewhere' }")],
    );
    let conf = folder.join("conf.luau");
    let failure = |source: &str| {
        fs::write(&conf, source).unwrap();
        runtime::config(&folder).unwrap_err().to_string()
    };
    let err = failure("while true do end");
    assert!(err.contains("it runs too long"), "{err}");
    let err = failure("return { title = ('x'):rep(1e9) }");
    assert!(err.contains("MiB of memory"), "{err}");
    let err = failure("return require('./settings')");
    assert!(err.contains("requires no modules"), "{err}");

    let compiled = wingine::lua::mlua::chunk::Compiler::new()
        .compile("return { title = 'Compiled' }")
        .unwrap();
    fs::write(&conf, compiled).unwrap();
    assert!(runtime::config(&folder).is_err(), "bytecode isn't run");

    // Settings worked out with Luau's own libraries are still settings.
    let worked_out = "local scale = math.max(2, 3)
        return { width = 160 * scale, title = string.upper('pong') }";
    fs::write(&conf, worked_out).unwrap();
    let config = runtime::config(&folder).unwrap();
    assert_eq!(config.window.width, 480);
    assert_eq!(config.window.title, "PONG");
}

/// Why the game in `folder` didn't load, whether it failed to start or started stopped.
fn load_failure(folder: &Path) -> String {
    let config = runtime::config(folder).expect("settings load");
    let started = Simulation::new(&config.window, |ctx| {
        LuauGame::load_with(ctx, folder, &config)
    });
    match started {
        Ok(simulation) => stopped_with(&simulation),
        Err(err) => err.to_string(),
    }
}

#[test]
fn scripts_of_bytecode_arent_loaded() {
    // Luau runs bytecode without checking it, so only text is a script.
    let compiled = wingine::lua::mlua::chunk::Compiler::new()
        .compile("loaded = true")
        .unwrap();
    let folder = game(
        "bytecode",
        &[(
            "main.luau",
            "local ok, why = pcall(require, './blob')
            refused = not ok and tostring(why)",
        )],
    );
    fs::write(folder.join("blob.luau"), &compiled).unwrap();
    let mut simulation = simulation(&folder);
    let refused: String = simulation.eval("refused");
    assert!(refused.contains("binary chunk"), "{refused}");
    assert!(simulation.eval::<bool>("loaded == nil"));
    drop(simulation);

    fs::write(folder.join("main.luau"), &compiled).unwrap();
    let err = load_failure(&folder);
    assert!(err.contains("binary chunk"), "{err}");
}

#[test]
fn scripts_require_only_modules_in_the_games_folder() {
    let folder = game(
        "kept_in/game",
        &[
            (
                "main.luau",
                "above = select(2, pcall(require, '../libs/outside'))
                aliased = select(2, pcall(require, '@up/outside'))
                rooted = select(2, pcall(require, '@rooted/outside'))
                inner = require('./lib/inner')",
            ),
            // `..` is a path like any other while it stays in the folder.
            ("lib/inner.luau", "return require('../shared') + 1"),
            ("shared.luau", "return 6"),
        ],
    );
    let libs = folder.parent().unwrap().join("libs");
    fs::create_dir_all(&libs).unwrap();
    fs::write(libs.join("outside.luau"), "return 'read'").unwrap();
    let rooted = libs.display().to_string().replace('\\', "/");
    let aliases = format!(r#"{{ "aliases": {{ "up": "../libs", "rooted": "{rooted}" }} }}"#);
    fs::write(folder.join(".luaurc"), aliases).unwrap();

    let mut simulation = simulation(&folder);
    assert_eq!(simulation.eval::<u32>("inner"), 7);
    for attempt in ["above", "aliased", "rooted"] {
        let why: String = simulation.eval(&format!("tostring({attempt})"));
        assert!(
            why.contains("is outside the game's folder"),
            "{attempt}: {why}"
        );
    }
}

#[test]
fn games_load_files_only_from_their_folder() {
    let main = "local wg = require('@wingine')
        why = {}
        local function refused(name, load, ...)
            local ok, err = pcall(load, ...)
            why[name] = if ok then 'loaded' else tostring(err)
        end
        refused('sheet', wg.graphics.load_sprite_sheet, '../sheet.png', 1, 1)
        refused('rooted', wg.graphics.load_sprite_sheet, 'ROOTED', 1, 1)
        refused('font', wg.graphics.load_font, '../ab.font.luau')
        refused('model', wg.graphics.load_model, '../crate.glb')
        refused('sound', wg.audio.load, '../beep.wav')
        refused('music', wg.audio.play_music, 'art/../../theme.ogg')
        refused('song', wg.audio.load_song, '../theme.song.luau')
        refused('scene', wg.scene.load, '../room.scene.luau')
        refused('a scene names', wg.scene.load, 'out.scene.luau')
        refused('a font file names', wg.graphics.load_font, 'fonts/out.font.luau')
        refused('inside', wg.graphics.load_sprite_sheet, 'art/../sheet.png', 1, 1)";
    let folder = game(
        "contained/game",
        &[
            ("conf.luau", SMALL_WINDOW),
            ("art/readme.txt", ""),
            // A font file's image is in the font file's folder, not just the game's.
            (
                "fonts/out.font.luau",
                &AB_FONT.replace("ab.png", "../ab.png"),
            ),
            (
                "out.scene.luau",
                r#"return {
                    format = 1,
                    sheets = { colors = { path = "../sheet.png", tile_width = 1, tile_height = 1 } },
                    children = { { name = "hand", kind = "sprite", sheet = "colors", cell = { 0, 0 } } },
                }"#,
            ),
        ],
    );
    // What the paths name is there to read, inside the folder and above it.
    let above = folder.parent().unwrap();
    write_png(&above.join("sheet.png"), 1, 1, &[RED]);
    write_png(&folder.join("sheet.png"), 1, 1, &[BLUE]);
    write_ab_font_image(&folder);
    fs::write(above.join("ab.font.luau"), AB_FONT).unwrap();
    write_ab_font_image(above);
    let rooted = above.join("sheet.png").display().to_string();
    let main = main.replace("ROOTED", &rooted.replace('\\', "/"));
    fs::write(folder.join("main.luau"), main).unwrap();

    let mut simulation = simulation(&folder);
    let mut why = |name: &str| simulation.eval::<String>(&format!("why['{name}']"));
    assert_eq!(why("inside"), "loaded", "`..` that stays in the folder");
    for name in [
        "sheet",
        "font",
        "model",
        "sound",
        "music",
        "song",
        "scene",
        "a scene names",
        "a font file names",
    ] {
        let why = why(name);
        assert!(why.contains("leads out of the folder"), "{name}: {why}");
    }
    let rooted = why("rooted");
    assert!(
        rooted.contains("from a root, a drive or a server"),
        "{rooted}"
    );
}

#[test]
fn without_settings_the_title_is_the_folders_name() {
    let folder = game("untitled", &[("main.luau", "")]);
    let config = runtime::config(&folder).unwrap();
    assert_eq!(config.window.title, "untitled");
    assert_eq!(config.window.icon, None);
    assert_eq!(config.window.identity, "untitled");
    assert_eq!(config.window.resolution, Resolution::Window);
    assert_eq!(config.window.fullscreen, Fullscreen::Off);
    assert_eq!(config.window.scaling, Scaling::Whole);
    assert_eq!(config.window.density, 1);
    assert!(config.window.vsync);
    assert_eq!(config.window.update_rate, None);
    assert!(config.libraries.is_empty());

    // An identity names a folder, so it keeps to characters any system takes.
    let folder = game("Café Quest 2!", &[("main.luau", "")]);
    let config = runtime::config(&folder).unwrap();
    assert_eq!(config.window.title, "Café Quest 2!");
    assert_eq!(config.window.identity, "Caf__Quest_2_");
}

#[test]
fn shortcut_presses_keep_their_order_and_the_modifiers_held() {
    let folder = game(
        "shortcut_keys",
        &[(
            "main.luau",
            "local wg = require('@wingine')
            keys = {}
            total = 0
            function update()
                keys = wg.input.key_presses()
                total += #keys
            end
            function draw()
                drawn = wg.input.key_name('Digit2')
            end",
        )],
    );
    let mut sim = simulation(&folder);
    assert!(sim.eval::<bool>(
        "(function()
            local input = require('@wingine').input
            return input.key_name('Digit1') == '1' and input.key_name('Numpad1') == '1'
                and input.key_name('-') == 'Minus' and input.key_name('a') == 'A'
                and input.key_name('KeyQ') == 'Q' and input.key_name('esc') == 'Escape'
                and input.key_name('LeftBracket') == 'OpenBracket'
                and input.key_name('LeftShift') == nil and input.key_name('unknown key') == nil
        end)()"
    ));
    // Names are read anywhere, even in `draw`, where `input` lends nothing.
    sim.screenshot().unwrap();
    assert_eq!(sim.eval::<String>("drawn"), "2");
    sim.key_down(Key::LeftControl);
    sim.key_down(Key::K);
    sim.key_up(Key::K);
    sim.key_up(Key::LeftControl);
    sim.key_down(Key::LeftShift);
    sim.key_down(Key::J);
    sim.key_down(Key::Digit1);
    sim.key_up(Key::Digit1);
    sim.key_up(Key::LeftShift);
    sim.step();
    assert!(sim.eval::<bool>(
        "#keys == 3 and keys[1].key == 'K' and keys[1].ctrl and not keys[1].shift
         and keys[2].key == 'J' and keys[2].shift and not keys[2].ctrl and not keys[2].alt
         and keys[3].key == '1' and keys[3].shift"
    ));
    sim.run_frames(45);
    assert_eq!(
        sim.eval::<usize>("total"),
        3,
        "a key held isn't pressed again"
    );
    sim.key_up(Key::J);
    sim.key_down(Key::B);
    sim.set_focused(false);
    sim.set_focused(true);
    sim.step();
    assert_eq!(
        sim.eval::<usize>("total"),
        3,
        "losing focus drops what was pressed"
    );
    sim.tap(Key::F2);
    assert!(sim.eval::<bool>("#keys == 1 and keys[1].key == 'F2'"));
}

#[test]
fn games_read_the_wheel_what_was_pressed_and_what_actions_are_bound_to() {
    let folder = game(
        "pressed_controls",
        &[(
            "main.luau",
            "local wg = require('@wingine')
            wg.input.bind('jump', { 'South', 'Space', 'W' }, 2)
            pressed = {}
            turned = {}
            function update()
                local x, y = wg.input.wheel()
                if x ~= 0 or y ~= 0 then
                    table.insert(turned, { x, y })
                end
                for _, control in wg.input.pressed_controls() do
                    table.insert(pressed, control)
                end
            end",
        )],
    );
    let mut simulation = simulation(&folder);
    let (controls, gamepad): (Vec<String>, Option<u32>) =
        simulation.eval("require('@wingine').input.bindings('jump')");
    assert_eq!(
        (controls, gamepad),
        (vec!["South".into(), "Space".into(), "W".into()], Some(2))
    );
    let (controls, gamepad): (Vec<String>, Option<u32>) =
        simulation.eval("require('@wingine').input.bindings('fly')");
    assert!(controls.is_empty() && gamepad.is_none());

    // Keys, gamepad buttons and mouse buttons, in the order they're pressed.
    let pad = simulation.connect_gamepad("Pad");
    simulation.key_down(Key::K);
    simulation.button_down(pad, GamepadButton::Start);
    simulation.mouse_down(MouseButton::Left);
    simulation.step();
    simulation.key_up(Key::K);
    simulation.button_up(pad, GamepadButton::Start);
    simulation.mouse_up(MouseButton::Left);
    simulation.step();
    assert_eq!(
        simulation.eval::<Vec<String>>("pressed"),
        ["K", "Start", "MouseLeft"]
    );

    // The wheel's turns between two updates add up.
    simulation.scroll(0.0, 1.5);
    simulation.scroll(-1.0, 0.0);
    simulation.run_frames(2);
    assert_eq!(simulation.eval::<usize>("#turned"), 1);
    assert_eq!(
        simulation.eval::<(f32, f32)>("turned[1][1], turned[1][2]"),
        (-1.0, 1.5)
    );
}

#[test]
fn games_capture_the_mouse_and_read_how_far_it_moved() {
    let folder = game(
        "mouse_capture",
        &[(
            "main.luau",
            "local wg = require('@wingine')
            wg.input.bind('fire', { 'LeftControl', 'mouseleft' })
            wg.input.bind('aim', { 'MouseRight' })
            moved = {}
            seen = { fires = 0, aimed = 0 }
            function update()
                if wg.input.key_pressed('Escape') then
                    wg.input.set_mouse_captured(false)
                elseif wg.input.mouse_pressed('left') and not wg.input.mouse_captured() then
                    wg.input.set_mouse_captured(true)
                elseif wg.input.pressed('fire') then
                    seen.fires += 1
                end
                if wg.input.held('aim') then
                    seen.aimed += 1
                end
                seen.strength = wg.input.strength('aim')
                seen.captured = wg.input.mouse_captured()
                seen.x, seen.y = wg.input.mouse_position()
                local x, y = wg.input.mouse_motion()
                if x ~= 0 or y ~= 0 then
                    table.insert(moved, { x, y })
                end
            end",
        )],
    );
    let mut simulation = simulation(&folder);
    assert_eq!(
        simulation.eval::<Vec<String>>("(require('@wingine').input.bindings('fire'))"),
        ["LeftControl", "MouseLeft"]
    );

    // Until the game captures the mouse, moving it is nothing to the game.
    simulation.move_mouse(10.0, 20.0);
    simulation.move_mouse_by(5.0, 5.0);
    simulation.step();
    assert!(!simulation.eval::<bool>("seen.captured"));
    assert_eq!(
        simulation.eval::<(f32, f32)>("seen.x, seen.y"),
        (10.0, 20.0)
    );
    assert_eq!(simulation.eval::<usize>("#moved"), 0);

    // The click that captures it fires nothing, and then there's no cursor.
    simulation.tap_mouse(MouseButton::Left);
    simulation.step();
    assert!(simulation.eval::<bool>("seen.captured"));
    assert_eq!(simulation.eval::<u32>("seen.fires"), 0);
    assert!(simulation.eval::<bool>("seen.x == nil and seen.y == nil"));

    // Moves between two updates add up, and one update sees them.
    simulation.move_mouse_by(30.0, -4.0);
    simulation.move_mouse_by(1.5, 1.0);
    simulation.run_frames(2);
    assert_eq!(simulation.eval::<usize>("#moved"), 1);
    assert_eq!(
        simulation.eval::<(f32, f32)>("moved[1][1], moved[1][2]"),
        (31.5, -3.0)
    );

    // Actions follow the mouse buttons they're bound to, which `tap_action` presses for want
    // of a key.
    simulation.tap_mouse(MouseButton::Left);
    simulation.step();
    assert_eq!(simulation.eval::<u32>("seen.fires"), 1);
    simulation.action_down("aim");
    simulation.run_frames(3);
    assert_eq!(simulation.eval::<f32>("seen.strength"), 1.0);
    simulation.action_up("aim");
    simulation.step();
    assert_eq!(simulation.eval::<u32>("seen.aimed"), 3);

    // Released, the cursor is where it was, and the mouse's moves are nothing again.
    simulation.tap(Key::Escape);
    simulation.move_mouse_by(8.0, 8.0);
    simulation.step();
    assert!(!simulation.eval::<bool>("seen.captured"));
    assert_eq!(
        simulation.eval::<(f32, f32)>("seen.x, seen.y"),
        (10.0, 20.0)
    );
    assert_eq!(simulation.eval::<usize>("#moved"), 1);
}

#[test]
fn games_cover_the_screen_and_scale_as_they_say() {
    let folder = game(
        "fullscreen",
        &[
            (
                "conf.luau",
                "return { fullscreen = 'borderless', resolution = { width = 20, height = 20 } }",
            ),
            (
                "main.luau",
                "local wg = require('@wingine')
                opened = { wg.window.fullscreen(), wg.window.scaling() }
                function draw()
                    local _, err = pcall(wg.window.set_fullscreen, 'exclusive')
                    drawing = tostring(err)
                end",
            ),
        ],
    );
    let mut simulation = simulation(&folder);
    assert_eq!(
        simulation.eval::<(String, String)>("opened[1], opened[2]"),
        ("borderless".into(), "whole".into())
    );
    simulation.exec("local wg = require('@wingine') wg.window.set_fullscreen('exclusive')");
    assert_eq!(simulation.context().fullscreen(), Fullscreen::Exclusive);
    assert_eq!(
        simulation.eval::<String>("require('@wingine').window.fullscreen()"),
        "exclusive"
    );
    simulation.exec("local wg = require('@wingine') wg.window.set_fullscreen(nil)");
    assert_eq!(simulation.context().fullscreen(), Fullscreen::Off);
    assert!(simulation.eval::<bool>("require('@wingine').window.fullscreen() == nil"));
    simulation.exec("local wg = require('@wingine') wg.window.set_fullscreen('borderless') wg.window.set_fullscreen(false)");
    assert_eq!(simulation.context().fullscreen(), Fullscreen::Off);

    simulation.exec("local wg = require('@wingine') wg.window.set_scaling('fit')");
    assert_eq!(simulation.context().scaling(), Scaling::Fit);
    assert_eq!(
        simulation.eval::<String>("require('@wingine').window.scaling()"),
        "fit"
    );

    // Not while the game draws, and only as there are.
    simulation.step();
    let drawing: String = simulation.eval("drawing");
    assert!(drawing.contains("not in `draw`"), "{drawing}");
    assert_eq!(simulation.context().fullscreen(), Fullscreen::Off);
    let err = simulation
        .try_exec("local wg = require('@wingine') wg.window.set_scaling('smooth')")
        .unwrap_err()
        .to_string();
    assert!(
        err.contains(r#"expected "whole", "fit" or "stretch""#),
        "{err}"
    );
    let err = simulation
        .try_exec("local wg = require('@wingine') wg.window.set_fullscreen('windowed')")
        .unwrap_err()
        .to_string();
    assert!(
        err.contains(r#"expected "borderless", "exclusive" or nil"#),
        "{err}"
    );
}

#[test]
fn scripts_see_the_stats_of_the_frame_before() {
    let folder = game(
        "frame_stats",
        &[(
            "main.luau",
            "local wg = require('@wingine')
            loading = wg.graphics.frame_stats()
            seen = {}
            function update()
                table.insert(seen, wg.graphics.frame_stats())
            end
            function draw()
                drawing = wg.graphics.frame_stats()
                wg.graphics.fill_rect(0, 0, 1, 1, '#ffffff')
                wg.graphics.fill_rect(1, 1, 1, 1, '#ffffff')
            end",
        )],
    );
    let mut simulation = simulation(&folder);
    simulation.run_frames(2);
    assert_eq!(simulation.eval::<u32>("loading.quads"), 0);
    assert_eq!(simulation.eval::<f32>("seen[1].frame"), 0.0);
    assert_eq!(
        simulation.eval::<(u32, u32)>("seen[2].quads, seen[2].draw_calls"),
        (2, 1)
    );
    assert!(simulation.eval::<f32>("seen[2].frame") > 0.0);
    assert_eq!(simulation.eval::<u32>("drawing.quads"), 2);
    assert!(
        simulation.eval::<bool>("next(seen[2].libraries) == nil"),
        "a game without native libraries has none to cost it anything"
    );
}

#[test]
fn frames_without_updates_draw_with_the_stats_of_the_frame_before() {
    let folder = game(
        "frame_stats_between_updates",
        &[
            // Half as many updates as frames, so every other frame has none.
            ("conf.luau", "return { update_rate = 30 }"),
            (
                "main.luau",
                "local wg = require('@wingine')
                seen = {}
                function draw()
                    table.insert(seen, wg.graphics.frame_stats().quads)
                    for _ = 1, #seen do
                        wg.graphics.fill_rect(0, 0, 1, 1, '#ffffff')
                    end
                end",
            ),
        ],
    );
    let mut simulation = simulation(&folder);
    simulation.run_frames(4);
    assert_eq!(simulation.eval::<Vec<u32>>("seen"), [0, 1, 2, 3]);
}

#[test]
fn unknown_or_invalid_settings_are_errors() {
    let folder = game(
        "misspelled_setting",
        &[("conf.luau", "return { titel = 'x' }")],
    );
    let err = runtime::config(&folder).unwrap_err().to_string();
    assert!(
        err.contains("`titel`: runtime error: unknown setting"),
        "{err}"
    );

    let folder = game(
        "empty_resolution",
        &[(
            "conf.luau",
            "return { resolution = { width = 0, height = 10 } }",
        )],
    );
    let err = runtime::config(&folder).unwrap_err().to_string();
    assert!(err.contains("must be at least 1"), "{err}");

    for (test, conf, message) in [
        (
            "library_path",
            "return { libraries = { '../physics' } }",
            "`../physics` is not a library name",
        ),
        (
            "library_setting",
            "return { libraries = { { name = 'physics', optinal = true } } }",
            "not `optinal`",
        ),
        (
            "zero_update_rate",
            "return { update_rate = 0 }",
            "`update_rate`: runtime error: must be above 0",
        ),
        (
            "debug_key",
            "return { debug_key = 'Hyper' }",
            "unknown key `Hyper`",
        ),
        (
            "identity",
            "return { identity = '../elsewhere' }",
            "`identity`: runtime error: use only letters, digits",
        ),
        (
            "device_identity",
            "return { identity = 'Con' }",
            "`identity`: runtime error: Windows keeps that name for a device",
        ),
        (
            "editor_identity",
            "return { identity = 'Wingine-Editor' }",
            "`identity`: runtime error: that's the editor's own",
        ),
        (
            "device_library",
            "return { libraries = { 'nul' } }",
            "`nul` is not a library name: Windows keeps that name for a device",
        ),
        (
            "fullscreen",
            "return { fullscreen = true }",
            r#"expected "borderless", "exclusive" or nil"#,
        ),
        (
            "scaling_name",
            "return { resolution = { width = 10, height = 10 }, scaling = 'pixel' }",
            r#"expected "whole", "fit" or "stretch""#,
        ),
        (
            "scaling_without_resolution",
            "return { scaling = 'fit' }",
            "`scaling`: it scales a fixed `resolution`, and there's none",
        ),
        (
            "density_without_resolution",
            "return { density = 2 }",
            "`density`: it renders a fixed `resolution` finer, and there's none",
        ),
        (
            "density_zero",
            "return { resolution = { width = 10, height = 10 }, density = 0 }",
            "`density`: runtime error: must be at least 1",
        ),
    ] {
        let folder = game(test, &[("conf.luau", conf)]);
        let err = runtime::config(&folder).unwrap_err().to_string();
        assert!(err.contains(message), "{err}");
    }
}

#[test]
fn an_update_rate_updates_by_the_same_dt() {
    let folder = game(
        "update_rate",
        &[
            ("conf.luau", "return { update_rate = 30 }"),
            (
                "main.luau",
                "updates, draws, dts = 0, 0, {}
                function update(dt)
                    updates += 1
                    dts[dt] = true
                end
                function draw() draws += 1 end",
            ),
        ],
    );
    let mut simulation = simulation(&folder);
    simulation.run_frames(4);
    assert_eq!(simulation.eval::<(u32, u32)>("updates, draws"), (2, 4));
    let dt: f32 = simulation.eval("next(dts)");
    assert!((dt - 1.0 / 30.0).abs() < 1e-6, "{dt}");
    assert!(simulation.eval::<bool>("next(dts, next(dts)) == nil"));
}

#[test]
fn update_and_tasks_run_each_frame_and_draw_draws() {
    let folder = game(
        "frames",
        &[
            ("conf.luau", SMALL_WINDOW),
            (
                "main.luau",
                "local wg = require('@wingine')
                frames = 0
                ticks = 0
                jumped = false
                wg.input.bind('jump', { 'Space' })
                wg.spawn(function()
                    while true do
                        ticks += 1
                        wg.wait()
                    end
                end)

                function update(dt)
                    frames += 1
                    if wg.input.pressed('jump') then
                        jumped = true
                    end
                end

                function draw()
                    wg.graphics.clear('#ff0000')
                    wg.graphics.fill_rect(0, 0, 10, 10, { r = 0, g = 0, b = 1 })
                end",
            ),
        ],
    );
    let mut simulation = simulation(&folder);
    simulation.run_frames(3);
    assert!(!simulation.eval::<bool>("jumped"));
    simulation.tap(Key::Space);
    assert!(simulation.eval::<bool>("jumped"));
    assert_eq!(simulation.eval::<u32>("frames"), 4);
    assert_eq!(
        simulation.eval::<u32>("ticks"),
        5,
        "once when spawned, then after each update"
    );

    let image = simulation.screenshot().unwrap();
    assert_eq!(image.pixel(5, 5), [0, 0, 255, 255]);
    assert_eq!(image.pixel(15, 15), [255, 0, 0, 255]);
}

#[test]
fn tasks_started_in_update_resume_on_the_next_frame() {
    let folder = game(
        "spawn_in_update",
        &[(
            "main.luau",
            "local wg = require('@wingine')
            frames = 0
            resumed_on = nil
            function update()
                frames += 1
                if frames == 2 then
                    wg.spawn(function()
                        wg.wait()
                        resumed_on = frames
                    end)
                end
            end",
        )],
    );
    let mut simulation = simulation(&folder);
    simulation.run_frames(2);
    assert_eq!(simulation.eval::<Option<u32>>("resumed_on"), None);
    simulation.step();
    assert_eq!(simulation.eval::<Option<u32>>("resumed_on"), Some(3));
}

#[test]
fn a_task_failing_as_it_starts_does_not_stop_the_game() {
    let folder = game(
        "spawn_failing",
        &[(
            "main.luau",
            "local wg = require('@wingine')
            frames = 0
            function update()
                frames += 1
                if frames == 1 then
                    wg.spawn(function() error('lost the map') end)
                end
            end",
        )],
    );
    let mut simulation = simulation(&folder);
    simulation.run_frames(3);
    assert!(simulation.game().error().is_none());
    assert_eq!(simulation.eval::<u32>("frames"), 3);
}

#[test]
fn an_error_stops_the_game_and_shows_it() {
    let folder = game(
        "failing_update",
        &[
            ("conf.luau", SMALL_WINDOW),
            (
                "main.luau",
                "frames = 0
                function update()
                    frames += 1
                    if frames == 2 then
                        error('out of cheese')
                    end
                end",
            ),
        ],
    );
    let mut simulation = simulation(&folder);
    simulation.run_frames(5);
    assert_eq!(simulation.eval::<u32>("frames"), 2, "stopped at the error");
    let err = stopped_with(&simulation);
    assert!(err.contains("main.luau:5: out of cheese"), "{err}");

    let image = simulation.screenshot().unwrap();
    assert_eq!(
        image.pixel(19, 19),
        [0x30, 0x10, 0x18, 255],
        "the error's background"
    );
}

#[test]
fn drawing_only_works_in_draw() {
    let folder = game(
        "drawing_in_update",
        &[(
            "main.luau",
            "local wg = require('@wingine') function update() wg.graphics.fill_rect(0, 0, 1, 1, '#ffffff') end",
        )],
    );
    let mut simulation = simulation(&folder);
    simulation.step();
    let err = stopped_with(&simulation);
    assert!(err.contains("drawing only works in `draw`"), "{err}");
}

#[test]
fn input_and_audio_do_not_work_in_draw() {
    let folder = game(
        "input_in_draw",
        &[(
            "main.luau",
            "local wg = require('@wingine') function draw() wg.input.held('jump') end",
        )],
    );
    let mut simulation = simulation(&folder);
    simulation.step();
    let err = stopped_with(&simulation);
    assert!(err.contains("not in `draw`"), "{err}");
}

#[test]
fn scripts_quit_the_game() {
    let folder = game(
        "quitting",
        &[(
            "main.luau",
            "local wg = require('@wingine')
            wg.input.bind('quit', { 'Escape' })
            function update()
                if wg.input.pressed('quit') then
                    wg.window.quit()
                end
            end",
        )],
    );
    let mut quitting = simulation(&folder);
    quitting.step();
    assert!(!quitting.has_quit());
    quitting.tap(Key::Escape);
    assert!(quitting.has_quit());

    // The window closes after the frame has drawn, so quitting while drawing would be too late.
    let folder = game(
        "quitting_in_draw",
        &[(
            "main.luau",
            "local wg = require('@wingine') function draw() wg.window.quit() end",
        )],
    );
    let mut drawing = simulation(&folder);
    drawing.step();
    let err = stopped_with(&drawing);
    assert!(err.contains("not in `draw`"), "{err}");
    assert!(!drawing.has_quit());
}

#[test]
fn close_requested_decides_whether_the_window_closes() {
    let folder = game("closing_unasked", &[("main.luau", "")]);
    assert!(simulation(&folder).request_close(), "without asking");

    let folder = game(
        "closing_asked",
        &[(
            "main.luau",
            "local wg = require('@wingine')
            asked = 0
            willing = false
            wg.input.bind('yes', { 'Y' })
            function close_requested()
                asked += 1
                -- What's lent to `update` is lent here too.
                wg.input.held('yes')
                if willing then
                    return nil
                end
                return false
            end
            function update()
                if asked > 0 and wg.input.pressed('yes') then
                    wg.window.quit()
                end
            end",
        )],
    );
    let mut asking = simulation(&folder);
    assert!(!asking.request_close(), "false keeps it open");
    assert_eq!(asking.eval::<u32>("asked"), 1);
    asking.step();
    assert!(!asking.has_quit());
    asking.tap(Key::Y);
    assert!(asking.has_quit(), "the game closes it once answered");
    asking.exec("(function() willing = true end)()");
    assert!(asking.request_close(), "anything but false closes it");

    // A game that can't answer can't keep its window open.
    let folder = game(
        "closing_failing",
        &[("main.luau", "function close_requested() error('no') end")],
    );
    let mut failing = simulation(&folder);
    assert!(failing.request_close());
    let err = stopped_with(&failing);
    assert!(err.contains("main.luau:1: no"), "{err}");
    assert!(failing.request_close(), "nor once it has stopped");
}

#[test]
fn scripts_require_modules_relative_to_themselves() {
    let folder = game(
        "modules",
        &[
            (
                "main.luau",
                "local numbers = require('./lib/numbers')
                doubled = numbers.double(21)",
            ),
            (
                "lib/numbers.luau",
                "local wg = require('@wingine')
                -- Modules see the engine's tables too.
                wg.input.bind('confirm', { 'Enter' })
                return { double = function(n) return n * 2 end }",
            ),
        ],
    );
    let mut simulation = simulation(&folder);
    assert_eq!(simulation.eval::<u32>("doubled"), 42);
    simulation.tap(Key::Enter);
    assert!(simulation.context().input().released("confirm"));
}

#[test]
fn tests_run_luau_in_the_game_between_frames() {
    let folder = game(
        "test_chunks",
        &[
            (
                "main.luau",
                "local counter = require('./lib/counter')
                function update()
                    counter.add(1)
                end",
            ),
            (
                "lib/counter.luau",
                "local counter = { count = 0 }
                function counter.add(n)
                    counter.count += n
                end
                return counter",
            ),
        ],
    );
    let mut simulation = simulation(&folder);
    simulation.run_frames(2);

    // A test's chunk requires from the game's folder, getting the module the game has.
    simulation.exec("require('./lib/counter').add(10)");
    assert_eq!(simulation.eval::<u32>("require('./lib/counter').count"), 12);
    simulation.step();
    assert_eq!(simulation.eval::<u32>("require('./lib/counter').count"), 13);

    // It's lent the context, so the engine's functions work in it.
    simulation.exec("local wg = require('@wingine') wg.input.bind('jump', { 'Space' })");
    simulation.key_down(Key::Space);
    assert!(simulation.eval::<bool>("require('@wingine').input.held('jump')"));
    assert_eq!(
        simulation.eval::<(f32, f32)>("require('@wingine').graphics.size()"),
        (1280.0, 720.0)
    );

    // Its errors say where they are and what failed, without stopping the game.
    let err = simulation
        .try_exec("local t = nil\nreturn t.x")
        .unwrap_err();
    assert!(err.to_string().contains("test:2:"), "{err}");
    let err = simulation
        .try_exec("local wg = require('@wingine') wg.graphics.clear('#000000')")
        .unwrap_err();
    assert!(err.to_string().contains("only works in `draw`"), "{err}");
    simulation.step();
    assert!(simulation.game().error().is_none());
}

#[test]
fn held_keys_repeat_for_scripts() {
    let folder = game(
        "key_repeat",
        &[(
            "main.luau",
            "local wg = require('@wingine')
            wg.input.bind('east', { 'L', 'DPadRight' })
            steps = 0
            repeats = 0
            function update()
                if wg.input.pressed('east') or wg.input.repeated('east') then
                    steps += 1
                end
                if wg.input.key_repeated('L') then
                    repeats += 1
                end
            end",
        )],
    );
    let mut simulation = simulation(&folder);
    // Pressed, then repeated after half a second, 30 times a second.
    simulation.hold(Key::L, 1.0);
    assert_eq!(simulation.eval::<u32>("steps"), 16);
    assert_eq!(simulation.eval::<u32>("repeats"), 15);

    // The D-pad doesn't repeat.
    simulation.connect_gamepad("Pad");
    simulation.hold_button(1, GamepadButton::DPadRight, 1.0);
    assert_eq!(simulation.eval::<u32>("steps"), 17);
}

#[test]
fn scripts_read_what_is_typed() {
    let folder = game(
        "typed",
        &[(
            "main.luau",
            "local wg = require('@wingine')
            typed = ''
            composing = ''
            function update()
                typed ..= wg.input.text()
                composing = wg.input.composition()
                if wg.input.key_pressed('Tab') then
                    wg.input.set_input_method({ x = 2, y = 2, width = 40, height = 10 })
                end
            end",
        )],
    );
    let mut simulation = simulation(&folder);
    simulation.key_down(Key::LeftShift);
    simulation.tap(Key::Period);
    simulation.key_up(Key::LeftShift);
    simulation.type_text("ß");
    simulation.step();
    assert_eq!(simulation.eval::<String>("typed"), ">ß");

    simulation.tap(Key::Tab);
    simulation.compose("にほ");
    simulation.step();
    assert_eq!(simulation.eval::<String>("composing"), "にほ");
    simulation.type_text("日本");
    simulation.step();
    assert_eq!(simulation.eval::<String>("typed"), ">ß日本");
    assert_eq!(simulation.eval::<String>("composing"), "");
}

#[test]
fn gamepads_are_read_by_number_and_through_actions() {
    let folder = game(
        "gamepads",
        &[(
            "main.luau",
            "local wg = require('@wingine')
            wg.input.bind('jump', { 'Space', 'South' })
            wg.input.bind('p2_jump', { 'South' }, 2)
            wg.input.bind('left', { 'A', 'LeftStickLeft' })
            wg.input.bind('right', { 'D', 'LeftStickRight' })
            wg.input.bind('shield', { 'RightTrigger' })
            local _, err = pcall(wg.input.bind, 'dodge', { 'Shift' })
            bind_error = tostring(err)
            seen = nil
            function update()
                seen = {
                    gamepads = wg.input.gamepads(),
                    name = wg.input.gamepad_name(1),
                    unknown = wg.input.gamepad_name(3),
                    jump = wg.input.pressed('jump'),
                    p2_jump = wg.input.held('p2_jump'),
                    axis = wg.input.axis('left', 'right'),
                    shield = wg.input.strength('shield'),
                    shield_held = wg.input.held('shield'),
                    south_on_1 = wg.input.button_pressed('South', 1),
                    south_on_2 = wg.input.button_held('South', 2),
                    south_released = wg.input.button_released('South'),
                    trigger = wg.input.button_strength('rightTrigger'),
                }
            end",
        )],
    );
    let mut simulation = simulation(&folder);
    assert!(
        simulation
            .eval::<String>("bind_error")
            .contains("unknown key, mouse button or gamepad button `Shift`")
    );
    let one = simulation.connect_gamepad("Left Hand");
    let two = simulation.connect_gamepad("Right Hand");
    assert_eq!((one, two), (1, 2));

    simulation.button_down(1, GamepadButton::South);
    simulation.push_button(1, GamepadButton::RightTrigger, 0.3);
    simulation.move_stick(1, Stick::Left, -0.55, 0.0);
    simulation.step();
    assert_eq!(simulation.eval::<Vec<u32>>("seen.gamepads"), [1, 2]);
    assert_eq!(simulation.eval::<String>("seen.name"), "Left Hand");
    assert!(simulation.eval::<Option<String>>("seen.unknown").is_none());
    assert!(simulation.eval::<bool>("seen.jump"));
    assert!(simulation.eval::<bool>("seen.south_on_1"));
    assert!(
        !simulation.eval::<bool>("seen.p2_jump"),
        "gamepad 1 isn't 2"
    );
    assert!(!simulation.eval::<bool>("seen.south_on_2"));
    let axis: f64 = simulation.eval("seen.axis");
    assert!((axis + 0.5).abs() < 1e-6, "{axis}");
    assert!((simulation.eval::<f64>("seen.shield") - 0.3).abs() < 1e-6);
    assert!(!simulation.eval::<bool>("seen.shield_held"));
    assert!((simulation.eval::<f64>("seen.trigger") - 0.3).abs() < 1e-6);

    simulation.button_down(2, GamepadButton::South);
    simulation.disconnect_gamepad(1);
    simulation.step();
    assert_eq!(simulation.eval::<Vec<u32>>("seen.gamepads"), [2]);
    assert!(simulation.eval::<bool>("seen.p2_jump"));
    assert!(
        simulation.eval::<bool>("seen.south_released"),
        "disconnecting releases it"
    );
    assert_eq!(simulation.eval::<f64>("seen.axis"), 0.0);
}

/// The fields of the table type `name` the definitions file exports, a line each.
fn declared_fields(name: &str) -> Vec<String> {
    let start = format!("\nexport type {name} = {{\n");
    // As checked out, which may have turned line endings into CRLF.
    let definitions = runtime::DEFINITIONS.replace("\r\n", "\n");
    let block = definitions
        .split_once(&start)
        .and_then(|(_, rest)| rest.split_once("\n}"))
        .unwrap_or_else(|| panic!("the definitions export `{name}`"))
        .0;
    let mut fields: Vec<String> = block
        .lines()
        .filter_map(|line| line.strip_prefix("    "))
        .filter(|line| !line.starts_with("--"))
        .filter_map(|line| line.split_once(": ").map(|(name, _)| name))
        .map(str::to_owned)
        .collect();
    fields.sort();
    fields
}

#[test]
fn the_definitions_declare_every_function_of_the_engine() {
    let folder = game(
        "definitions",
        &[(
            "main.luau",
            "local wg = require('@wingine')
            local function names_of(t)
                local found = {}
                for name in t do
                    table.insert(found, name)
                end
                table.sort(found)
                return found
            end
            api = names_of(wg)
            names = {}
            kinds = {}
            for name, value in wg do
                kinds[name] = type(value)
                if type(value) == 'table' then
                    names[name] = names_of(value)
                end
            end",
        )],
    );
    let mut simulation = simulation(&folder);
    assert_eq!(
        declared_fields("Wingine"),
        simulation.eval::<Vec<String>>("api"),
        "what `require('@wingine')` holds"
    );
    let tables = [
        ("graphics", "GraphicsApi"),
        ("input", "InputApi"),
        ("audio", "AudioApi"),
        ("tilemap", "TilemapApi"),
        ("grid", "GridApi"),
        ("physics", "PhysicsApi"),
        ("scene", "SceneApi"),
        ("save", "SaveApi"),
        ("files", "FilesApi"),
        ("exact", "ExactApi"),
        ("rect", "RectApi"),
        ("window", "WindowApi"),
        ("ui", "UiApi"),
    ];
    for (table, declared) in tables {
        let functions: Vec<String> = simulation.eval(&format!("names.{table}"));
        assert_eq!(
            declared_fields(declared),
            functions,
            "the fields of `{table}`"
        );
    }
    for built_in in ["spawn", "wait", "wait_until", "approach", "arguments"] {
        assert_eq!(
            simulation.eval::<String>(&format!("kinds.{built_in}")),
            "function"
        );
    }
}

#[test]
fn the_api_is_a_module_and_not_globals() {
    let folder = game(
        "api_module",
        &[
            (
                "main.luau",
                "local wg = require('@wingine')
                local hud = require('./hud')
                same = hud.wg == wg and require('@WINGINE') == wg
                frozen = table.isfrozen(wg) and table.isfrozen(wg.exact) and table.isfrozen(wg.rect)
                changed = pcall(function() wg.graphics = nil end)
                globals = {}
                for _, name in { 'graphics', 'input', 'exact', 'rect', 'approach', 'wait', 'spawn' } do
                    if _G[name] ~= nil then
                        table.insert(globals, name)
                    end
                end
                nested = select(2, pcall(require, '@wingine/graphics'))",
            ),
            ("hud.luau", "return { wg = require('@wingine') }"),
            // An alias of the same name, as a game gives its language server, isn't followed.
            (".luaurc", r#"{ "aliases": { "wingine": "./types" } }"#),
            ("types.luau", "error('the alias was followed')"),
        ],
    );
    let mut simulation = simulation(&folder);
    assert!(
        simulation.eval::<bool>("same"),
        "every script gets the same table"
    );
    assert!(simulation.eval::<bool>("frozen"));
    assert!(!simulation.eval::<bool>("changed"));
    assert_eq!(
        simulation.eval::<Vec<String>>("globals"),
        Vec::<String>::new(),
        "the API isn't in the globals"
    );
    let nested: String = simulation.eval("nested");
    assert!(nested.contains("@wingine/graphics"), "{nested}");
    assert_eq!(
        simulation.eval::<f64>("require('@wingine').approach(0, 1, 0.25)"),
        0.25,
        "and a chunk of its own requires it too"
    );
}

#[test]
fn games_read_the_words_their_run_hands_them() {
    let folder = game(
        "arguments",
        &[(
            "main.luau",
            "local wg = require('@wingine')
            got = wg.arguments()
            table.insert(got, 'changed')
            again = wg.arguments()",
        )],
    );
    let config = runtime::Config {
        arguments: vec!["urban".into(), "7".into(), "--".into(), "-x=1".into()],
        ..runtime::config(&folder).unwrap()
    };
    let mut given = Simulation::new(&config.window, |ctx| {
        LuauGame::load_with(ctx, &folder, &config)
    })
    .unwrap();
    assert_eq!(
        given.eval::<Vec<String>>("again"),
        ["urban", "7", "--", "-x=1"],
        "in order, whatever they look like, and a new table each call"
    );

    assert_eq!(
        simulation(&folder).eval::<Vec<String>>("again"),
        Vec::<String>::new(),
        "none, without any"
    );
}

/// What `library`, `exact` or `math`, gives for a spread of arguments to each of its functions,
/// hashed together bit for bit.
fn math_fingerprint(simulation: &mut Simulation<LuauGame>, library: &str) -> u64 {
    let results: Vec<f64> = simulation.eval(&format!(
        "(function()
                local m = {library}
                local results = {{}}
                for i = -500, 500 do
                    local x = i * 0.0137 + 0.001
                    local unit = i / 500.5
                    local positive = (i + 501) * 0.731
                    for _, value in {{
                        m.sin(x), m.cos(x), m.tan(x), m.asin(unit), m.acos(unit), m.atan(x),
                        m.atan2(x, unit), m.sinh(x), m.cosh(x), m.tanh(x), m.exp(x),
                        m.log(positive), m.log(positive, 3), m.log(positive, 2),
                        m.log10(positive), m.pow(positive, x),
                    }} do
                        table.insert(results, value)
                    end
                end
                return results
            end)()"
    ));
    assert_eq!(results.len(), 1001 * 16);
    // FNV-1a over each result's bits.
    results.iter().fold(0xcbf2_9ce4_8422_2325, |hash, value| {
        (hash ^ value.to_bits()).wrapping_mul(0x100_0000_01b3)
    })
}

#[test]
fn exact_math_gives_the_same_bits_on_every_platform() {
    let folder = game("exact_math", &[("main.luau", "")]);
    let mut simulation = simulation(&folder);
    // CI checks it on Windows and Linux. `math`'s comes out differently on each, from their C
    // libraries.
    assert_eq!(
        math_fingerprint(&mut simulation, "require('@wingine').exact"),
        0x0c4f_400f_fe58_5058
    );
    simulation.exec("exact = require('@wingine').exact");
    assert_eq!(
        simulation.eval::<(f64, f64, f64)>("exact.sin(0), exact.cos(0), exact.log(8, 2)"),
        (0.0, 1.0, 3.0)
    );
}

#[test]
fn saves_last_after_the_game_ends() {
    let folder = game(
        "saves",
        &[(
            "main.luau",
            "local wg = require('@wingine') progress = wg.save.read('progress')",
        )],
    );
    let mut config = runtime::config(&folder).unwrap();
    let saves = folder.join("saves");
    config.window.save_folder = Some(saves.clone());
    let start = || {
        Simulation::new(&config.window, |ctx| {
            LuauGame::load_with(ctx, &folder, &config)
        })
        .expect("game starts")
    };

    let mut first = start();
    assert!(first.eval::<bool>("progress == nil"));
    assert!(
        first
            .eval::<Vec<String>>("require('@wingine').save.list()")
            .is_empty()
    );
    first.exec(
        "local wg = require('@wingine')
            wg.save.write('progress', {
            stage = 'hunt',
            coins = 12.5,
            items = { 'herb', 'tonic' },
            gear = { weapon = 'staff' },
            done = false,
            ['found places'] = {},
        })",
    );
    first.exec("local wg = require('@wingine') wg.save.write('best', 900)");
    assert_eq!(
        first.eval::<Vec<String>>("require('@wingine').save.list()"),
        ["best", "progress"]
    );
    drop(first);

    // Written as scene files are, a field to a line.
    let text = fs::read_to_string(saves.join("progress.luau")).unwrap();
    assert!(text.starts_with("return {\n"), "{text}");
    assert!(text.contains("\n    stage = \"hunt\",\n"), "{text}");
    assert!(text.contains("\n    [\"found places\"] = {},\n"), "{text}");

    let mut second = start();
    assert_eq!(
        second.eval::<(String, f64, String, String, bool)>(
            "progress.stage, progress.coins, progress.items[2], progress.gear.weapon, \
             progress.done"
        ),
        ("hunt".into(), 12.5, "tonic".into(), "staff".into(), false)
    );
    assert!(second.eval::<bool>("next(progress['found places']) == nil"));
    assert_eq!(
        second.eval::<u32>("require('@wingine').save.read('best')"),
        900
    );
    second.exec("local wg = require('@wingine') wg.save.remove('best')");
    second.exec("local wg = require('@wingine') wg.save.remove('never_saved')");
    assert_eq!(
        second.eval::<Vec<String>>("require('@wingine').save.list()"),
        ["progress"]
    );
    assert!(second.eval::<bool>("require('@wingine').save.read('best') == nil"));
}

#[test]
fn only_plain_data_can_be_saved() {
    let folder = game("unplain_saves", &[("main.luau", "")]);
    let mut simulation = simulation(&folder);
    for (code, message) in [
        (
            "local wg = require('@wingine') wg.save.write('slot', function() end)",
            "save `slot`: the data is a function",
        ),
        (
            "local wg = require('@wingine') wg.save.write('slot', { levels = { village = { f = print } } })",
            "`levels.village.f` is a function",
        ),
        (
            "local wg = require('@wingine') wg.save.write('slot', nil)",
            "the data is nil",
        ),
        (
            "local wg = require('@wingine') wg.save.write('slot', 0 / 0)",
            "must be a finite number",
        ),
        (
            "local wg = require('@wingine') wg.save.write('slot', { 1, nil, 3 })",
            "but not 1, 2, 3",
        ),
        (
            "local wg = require('@wingine') wg.save.write('slot', { 1, a = 2 })",
            "both strings and numbers",
        ),
        (
            "local wg = require('@wingine') local t = {} t.t = t wg.save.write('slot', t)",
            "too deep",
        ),
        (
            "local wg = require('@wingine') wg.save.write('../slot', 1)",
            "save `../slot`: not a save's name: use only letters",
        ),
        (
            "local wg = require('@wingine') wg.save.read('slot 2')",
            "use only letters",
        ),
        (
            "local wg = require('@wingine') wg.save.write('COM1', 1)",
            "save `COM1`: not a save's name: Windows keeps that name for a device",
        ),
    ] {
        let err = simulation.try_exec(code).unwrap_err().to_string();
        assert!(err.contains(message), "`{code}`: {err}");
    }
    assert!(
        simulation
            .eval::<Vec<String>>("require('@wingine').save.list()")
            .is_empty()
    );
}

#[test]
fn simulations_keep_saves_of_their_own() {
    let folder = game("own_saves", &[("main.luau", "")]);
    let mut first = simulation(&folder);
    let mut second = simulation(&folder);
    first.exec("local wg = require('@wingine') wg.save.write('slot', 1)");
    assert!(second.eval::<bool>("require('@wingine').save.read('slot') == nil"));
    let saves = first.context().saves().folder().unwrap().to_owned();
    assert!(saves.join("slot.luau").is_file());
    drop(first);
    assert!(!saves.exists());
}

/// A game that picks a folder in a task when `open()` is called, as `picked`, or `false` if none
/// was picked.
const PICKER: &str = "local wg = require('@wingine')
picked = nil
function open()
    picked = nil
    wg.spawn(function()
        picked = wg.files.pick_folder() or false
    end)
end
-- What `list` finds at `path`, as `kind path size` lines.
function listed(path)
    local found = {}
    for _, entry in picked:list(path) do
        table.insert(found, `{entry.kind} {entry.path} {entry.size}`)
    end
    return found
end
-- The names of the folders picked, as `files.folders` has them.
function names_picked()
    local names = {}
    for _, folder in wg.files.folders() do
        table.insert(names, folder:name())
    end
    return names
end
-- The error calling `f` raises.
function error_of(f, ...)
    local ok, err = pcall(f, ...)
    assert(not ok, 'it fails')
    return tostring(err)
end";

#[test]
fn folders_are_picked_in_a_task_and_their_files_read_and_written() {
    let folder = game("pick_folder", &[("main.luau", PICKER)]);
    let project = game(
        "pick_folder_project",
        &[("wanderer.md", "# Hello\r\n"), ("notes/old.md", "old")],
    );
    let mut simulation = simulation(&folder);
    simulation.exec("open()");
    simulation.run_frames(3);
    assert!(simulation.context().folders().is_picking());
    assert!(simulation.eval::<bool>("picked == nil"), "it waits");
    let copy = simulation.pick(Some(&project)).unwrap().unwrap();
    assert_ne!(copy.path(), project, "the game gets a copy");
    simulation.step();
    assert!(!simulation.context().folders().is_picking());
    assert_eq!(
        simulation.eval::<String>("picked:name()"),
        "pick_folder_project"
    );
    assert_eq!(
        simulation.eval::<String>("tostring(picked)"),
        "Folder(pick_folder_project)"
    );
    assert_eq!(
        simulation.eval::<String>("picked:read('wanderer.md')"),
        "# Hello\r\n"
    );
    assert!(simulation.eval::<bool>("picked:read('missing.md') == nil"));
    assert_eq!(
        simulation.eval::<Vec<String>>("listed()"),
        ["folder notes 0", "file wanderer.md 9"]
    );
    assert_eq!(
        simulation.eval::<Vec<String>>("listed('notes')"),
        ["file notes/old.md 3"]
    );
    assert!(simulation.eval::<bool>("picked:list('nowhere') == nil"));
    assert!(simulation.eval::<f64>("picked:list()[1].modified") > 1.0e9);

    simulation.exec(
        "picked:write('wanderer.md', '# Changed\\n')
        picked:write('drafts/new.md', 'new\\0bytes')
        picked:rename('notes/old.md', 'notes/older.md')
        picked:remove('notes/older.md')",
    );
    assert_eq!(
        fs::read(copy.path().join("wanderer.md")).unwrap(),
        b"# Changed\n"
    );
    assert_eq!(
        fs::read(copy.path().join("drafts/new.md")).unwrap(),
        b"new\0bytes"
    );
    assert_eq!(
        simulation.eval::<Vec<String>>("listed()"),
        ["folder drafts 0", "folder notes 0", "file wanderer.md 10"]
    );
    assert!(simulation.eval::<bool>("#picked:list('notes') == 0"));
    assert_eq!(
        fs::read_to_string(project.join("wanderer.md")).unwrap(),
        "# Hello\r\n",
        "the folder picked never changes"
    );
    assert!(project.join("notes/old.md").is_file());

    // Paths stay in the folder, and errors name the folder and the path.
    let err =
        simulation.eval::<String>("error_of(picked.read, picked, '../pick_folder/main.luau')");
    assert!(
        err.contains("folder `pick_folder_project`, path `../pick_folder/main.luau`")
            && err.contains("a path stays in its folder"),
        "{err}"
    );
    let err = simulation
        .eval::<String>("error_of(picked.rename, picked, 'wanderer.md', 'drafts/new.md')");
    assert!(err.contains("renaming never replaces"), "{err}");
    let err = simulation.eval::<String>("error_of(picked.remove, picked, 'drafts')");
    assert!(err.contains("is a folder"), "{err}");
}

#[test]
fn folders_picked_are_remembered_until_forgotten() {
    let folder = game("picked_folders", &[("main.luau", PICKER)]);
    let first = game("picked_folders_first", &[("a.md", "")]);
    let second = game("picked_folders_second", &[("b.md", "")]);
    let mut simulation = simulation(&folder);
    assert!(simulation.eval::<Vec<String>>("names_picked()").is_empty());
    for project in [&first, &second] {
        simulation.exec("open()");
        simulation.pick(Some(project)).unwrap();
        simulation.step();
    }
    assert_eq!(
        simulation.eval::<Vec<String>>("names_picked()"),
        ["picked_folders_second", "picked_folders_first"]
    );
    let files = "require('@wingine').files";
    assert!(simulation.eval::<bool>(&format!("{files}.folders()[1] == picked")));
    assert!(simulation.eval::<bool>(&format!("{files}.folders()[2] ~= picked")));
    simulation.exec(&format!("{files}.forget(picked)"));
    assert_eq!(
        simulation.eval::<Vec<String>>("names_picked()"),
        ["picked_folders_first"]
    );
    assert!(
        simulation.eval::<bool>("picked:read('nothing.md') == nil"),
        "a folder forgotten still works"
    );
}

/// Copies the folder `from`, and everything in it, to `to`.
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

#[test]
fn a_folder_in_a_repository_reads_what_its_files_were() {
    let folder = game("repository", &[("main.luau", PICKER)]);
    // The repository `tests/repositories/novel.sh` makes, as the `.git` of a folder to pick,
    // with a chapter changed since it was committed.
    let project = game(
        "repository_project",
        &[("chapters/01-arrival.md", "Not committed.\n")],
    );
    let novel = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/repositories/novel/git");
    copy_folder(&novel, &project.join(".git"));
    let mut simulation = simulation(&folder);
    simulation.exec("open()");
    let copy = simulation.pick(Some(&project)).unwrap().unwrap();
    simulation.step();
    simulation.exec(
        "repository = picked:repository()
        arrival = 'chapters/01-arrival.md'
        -- The summaries of `path`'s history.
        function summaries(path, limit)
            local found = {}
            for _, commit in repository:history(path, limit) do
                table.insert(found, commit.summary)
            end
            return found
        end",
    );
    assert_eq!(
        simulation.eval::<String>("tostring(repository)"),
        "Repository(repository_project)"
    );
    assert_eq!(simulation.eval::<String>("repository:branch()"), "master");
    assert_eq!(
        simulation.eval::<Vec<String>>("repository:branches()"),
        ["master", "notes/harbor", "second-draft"]
    );

    // What was committed, whatever the file holds now.
    assert_eq!(
        simulation.eval::<String>("picked:read(arrival)"),
        "Not committed.\n"
    );
    assert!(simulation.eval::<bool>(
        "string.find(repository:read('master', arrival), 'by the harbor road', 1, true) ~= nil"
    ));
    assert!(simulation.eval::<bool>(
        "string.find(repository:read('second-draft', arrival), 'The lamps were lit', 1, true) ~= nil"
    ));
    assert!(
        simulation
            .eval::<bool>("repository:read('HEAD', arrival) == repository:read('master', arrival)")
    );
    assert!(simulation.eval::<bool>("repository:read('third-draft', arrival) == nil"));
    assert!(simulation.eval::<bool>("repository:read('master', 'chapters/03-missing.md') == nil"));

    assert_eq!(
        simulation.eval::<Vec<String>>("summaries(arrival, 10)"),
        ["Arrive by the harbor road", "Begin the novel"]
    );
    assert_eq!(
        simulation.eval::<Vec<String>>("summaries('', 2)"),
        ["Merge the harbor notes", "Name the innkeeper"]
    );
    simulation.exec("first = repository:history(arrival, 10)[2]");
    assert!(simulation.eval::<bool>(
        "#first.id == 40 and first.author == 'A Writer' and first.time == 1700000000
            and repository:read(first.id, arrival) == repository:read('start', arrival)"
    ));

    // Paths stay in the folder, and errors name it.
    let err = simulation
        .eval::<String>("error_of(repository.read, repository, 'master', '../outside.md')");
    assert!(
        err.contains("folder `repository_project`, path `../outside.md`"),
        "{err}"
    );
    let err = simulation.eval::<String>("error_of(repository.history, repository, '..', 5)");
    assert!(err.contains("a path stays in its folder"), "{err}");
    assert!(
        fs::read(project.join("chapters/01-arrival.md")).unwrap() == b"Not committed.\n",
        "nothing is written"
    );

    // A repository kept another way says so, and a folder in none has none.
    let config = copy.path().join(".git/config");
    let settings = fs::read_to_string(&config).unwrap();
    fs::write(
        &config,
        format!("{settings}[extensions]\n\trefStorage = reftable\n"),
    )
    .unwrap();
    let err = simulation.eval::<String>("error_of(picked.repository, picked)");
    assert!(
        err.contains("the repository folder `repository_project` is in")
            && err.contains("reftable"),
        "{err}"
    );
    let plain = game("repository_plain", &[("a.md", "")]);
    simulation.exec("open()");
    simulation.pick(Some(&plain)).unwrap();
    simulation.step();
    assert!(simulation.eval::<bool>("picked:repository() == nil"));
}

#[test]
fn picking_a_folder_waits_so_works_only_in_tasks() {
    let folder = game("pick_folder_outside", &[("main.luau", PICKER)]);
    let mut simulation = simulation(&folder);
    let err = simulation.eval::<String>("error_of(require('@wingine').files.pick_folder)");
    assert!(err.contains("works only in a task"), "{err}");
    assert!(!simulation.context().folders().is_picking());

    // Cancelled, in a dialog open and in one answered before it opens.
    simulation.exec("open()");
    simulation.step();
    simulation.pick(None).unwrap();
    simulation.step();
    assert!(simulation.eval::<bool>("picked == false"));
    simulation.pick(None).unwrap();
    simulation.exec("open()");
    assert!(
        simulation.eval::<bool>("picked == false"),
        "answered at once"
    );

    // A second dialog while one is open fails its task, and the first is still answered.
    simulation.exec("open() open()");
    simulation.step();
    assert!(
        simulation.game().error().is_none(),
        "a task's error stops only it"
    );
    let project = game("pick_folder_outside_project", &[("a.md", "")]);
    simulation.pick(Some(&project)).unwrap();
    simulation.step();
    assert!(simulation.eval::<bool>("picked ~= false and picked ~= nil"));
}

#[test]
fn sounds_load_from_the_game_folder() {
    let folder = game(
        "sounds",
        &[(
            "main.luau",
            "local wg = require('@wingine')
            local blip = wg.audio.load('sounds/blip.wav')
            length = blip:duration()
            function update()
                if wg.input.key_pressed('Space') then
                    wg.audio.play(blip, { volume = 0.5 })
                end
            end",
        )],
    );
    let sounds = folder.join("sounds");
    fs::create_dir_all(&sounds).unwrap();
    let blip = concat!(env!("CARGO_MANIFEST_DIR"), "/examples/sounds/blip.wav");
    fs::copy(blip, sounds.join("blip.wav")).unwrap();

    let mut simulation = simulation(&folder);
    assert!(simulation.eval::<f32>("length") > 0.0);
    simulation.tap(Key::Space);
    assert_eq!(simulation.context().audio().sounds_playing(), 1);
}

#[test]
fn sounds_are_made_of_a_buffers_samples() {
    let folder = game(
        "made_sounds",
        &[(
            "main.luau",
            "local wg = require('@wingine')
                local function samples(count: number): buffer
                local made = buffer.create(count * 4)
                for i = 0, count - 1 do
                    buffer.writef32(made, i * 4, math.sin(i * 0.2))
                end
                return made
            end
            -- Half a second of one channel, and a quarter of a second of two.
            tone = wg.audio.make(samples(4000), 8000)
            wide = wg.audio.make(samples(4000), 8000, 2)
            function update()
                if wg.input.key_pressed('Space') then
                    wg.audio.play(tone, { speed = 2 })
                end
            end
            function fails(samples: buffer, rate: number, channels: number?): string
                local ok, err = pcall(wg.audio.make, samples, rate, channels)
                return if ok then 'made' else tostring(err)
            end",
        )],
    );
    let mut simulation = simulation(&folder);
    assert!(simulation.eval::<bool>("math.abs(tone:duration() - 0.5) < 1e-6"));
    assert!(simulation.eval::<bool>("math.abs(wide:duration() - 0.25) < 1e-6"));
    simulation.tap(Key::Space);
    assert_eq!(simulation.context().audio().sounds_playing(), 1);
    // At twice its speed, its half second is over in a quarter.
    simulation.run_for(0.4);
    assert_eq!(simulation.context().audio().sounds_playing(), 0);

    let mut fails = |call: &str, problem: &str| {
        let err: String = simulation.eval(&format!("fails({call})"));
        assert!(err.contains(problem), "{call}: {err}");
    };
    fails("buffer.create(0), 8000", "no samples");
    fails("buffer.create(6), 8000", "4 bytes each");
    fails("buffer.create(12), 8000, 2", "each of 2 channels");
    fails("buffer.create(4), 0", "rate");
    fails("buffer.create(4), 8000.5", "rate");
    fails("buffer.create(4), 1e9", "rate");
    fails("buffer.create(4), 8000, 3", "1 channel or 2");
    fails(
        "(function() local b = buffer.create(8) buffer.writef32(b, 4, 0/0) return b end)(), 8000",
        "sample 1 must be a number",
    );
}

#[test]
fn voices_change_pause_and_stop_the_sounds_they_play() {
    let folder = game(
        "voices",
        &[(
            "main.luau",
            "local wg = require('@wingine') blip = wg.audio.load('sounds/blip.wav')",
        )],
    );
    let sounds = folder.join("sounds");
    fs::create_dir_all(&sounds).unwrap();
    let blip = concat!(env!("CARGO_MANIFEST_DIR"), "/examples/sounds/blip.wav");
    fs::copy(blip, sounds.join("blip.wav")).unwrap();
    let mut simulation = simulation(&folder);
    let playing = |simulation: &mut Simulation<LuauGame>| -> usize {
        simulation.context().audio().sounds_playing()
    };

    simulation.exec(
        "local wg = require('@wingine')
        hum = wg.audio.play(blip, { looping = true, fade_in = 0.1 })
        once = wg.audio.play(blip)",
    );
    simulation.run_for(0.5);
    assert!(simulation.eval::<bool>("hum:is_playing() and not once:is_playing()"));
    assert_eq!(playing(&mut simulation), 1, "the blip loops");
    simulation.exec("hum:set_volume(0.5, 0.1) hum:set_speed(2) hum:set_pan(-1, 0.2)");

    simulation
        .exec("local wg = require('@wingine') wg.audio.pause_sounds() later = wg.audio.play(blip)");
    assert!(simulation.eval::<bool>("hum:is_paused() and hum:is_playing()"));
    assert!(simulation.eval::<bool>("not later:is_paused()"));
    simulation.exec("local wg = require('@wingine') wg.audio.resume_sounds(0.1)");
    assert!(simulation.eval::<bool>("not hum:is_paused()"));
    simulation.exec("hum:pause(0.1)");
    assert!(simulation.eval::<bool>("hum:is_paused()"));
    simulation.exec("hum:resume()");
    assert!(simulation.eval::<bool>("not hum:is_paused()"));

    simulation.exec("hum:stop(0.1)");
    assert!(simulation.eval::<bool>("not hum:is_playing()"));
    // A stopped voice stays stopped, whatever it's asked.
    simulation.exec("hum:resume() hum:pause() hum:set_volume(1)");
    assert!(simulation.eval::<bool>("not hum:is_playing() and not hum:is_paused()"));
    simulation.run_for(0.2);
    assert_eq!(playing(&mut simulation), 0);

    for (code, problem) in [
        ("hum:set_speed(0)", "speed must be above 0"),
        ("hum:set_volume(0/0)", "volume must be a number"),
        ("hum:set_pan(math.huge)", "pan must be a number"),
        ("hum:set_pan('left')", "number"),
        (
            "local wg = require('@wingine') wg.audio.play(blip, { looping = true, speed = -1 })",
            "speed",
        ),
        (
            "local wg = require('@wingine') wg.audio.set_volume(math.huge)",
            "volume must be a number",
        ),
        (
            "local wg = require('@wingine') wg.audio.set_sound_volume(0/0)",
            "volume must be a number",
        ),
        (
            "local wg = require('@wingine') wg.audio.set_music_volume(-math.huge)",
            "volume must be a number",
        ),
    ] {
        let err = simulation.try_exec(code).unwrap_err().to_string();
        assert!(err.contains(problem), "{code}: {err}");
    }
}

#[test]
fn streams_play_what_scripts_push_as_they_play() {
    let folder = game(
        "streams",
        &[(
            "main.luau",
            "local wg = require('@wingine')
            local RATE = 8000
            samples = buffer.create(RATE * 4)
            tone = wg.audio.play_stream(RATE, { volume = 0.5 })
            feeding = true
            -- Keeps a tenth of a second queued.
            function update()
                if feeding then
                    tone:push(samples, math.max(math.ceil((0.1 - tone:queued()) * RATE), 0))
                end
            end",
        )],
    );
    let mut simulation = simulation(&folder);
    simulation.run_for(1.0);
    let played: f64 = simulation.eval("tone:played()");
    assert!((0.95..=1.05).contains(&played), "{played} s of 1 played");
    let queued: f64 = simulation.eval("tone:queued()");
    assert!((0.05..=0.1).contains(&queued), "{queued} s queued");
    assert_eq!(simulation.context().audio().streams_playing(), 1);
    assert_eq!(simulation.context().audio().sounds_playing(), 0);

    // With nothing more pushed, it plays out what it has and waits.
    simulation.exec("feeding = false");
    simulation.run_for(0.5);
    assert!(simulation.eval::<bool>("tone:queued() == 0 and tone:is_playing()"));
    let played: f64 = simulation.eval("tone:played()");
    assert!(played < 1.2, "silence isn't played: {played}");

    simulation.exec("tone:push(samples) tone:pause(0.01)");
    simulation.run_for(0.5);
    assert!(simulation.eval::<bool>("tone:is_paused() and tone:queued() > 0.9"));
    simulation.exec("tone:resume() tone:set_volume(1, 0.1) tone:finish()");
    simulation.run_for(0.5);
    assert!(simulation.eval::<bool>("tone:is_playing() and not tone:is_paused()"));
    simulation.run_for(0.6);
    assert!(simulation.eval::<bool>("not tone:is_playing() and tone:queued() == 0"));
    assert_eq!(simulation.context().audio().streams_playing(), 0);
    // Over, it stays over, whatever it's asked.
    simulation.exec("tone:push(samples) tone:resume() tone:pause() tone:stop() tone:finish()");
    assert!(simulation.eval::<bool>("not tone:is_playing() and not tone:is_paused()"));

    simulation.exec(
        "local wg = require('@wingine')
        wide = wg.audio.play_stream(8000, { channels = 2, music = true, fade_in = 0.1 })
        wide:push(samples)
        half = wide:queued()
        wg.audio.stop_sounds()
        still = wg.audio.streams_playing()
        wg.audio.stop_streams(0.1)",
    );
    assert_eq!(simulation.eval::<f64>("half"), 0.5, "two samples a moment");
    assert_eq!(simulation.eval::<usize>("still"), 1);
    assert!(simulation.eval::<bool>("not wide:is_playing()"));

    for (code, problem) in [
        ("play_stream(0)", "rate must be a whole number"),
        ("play_stream(8000.5)", "rate must be a whole number"),
        ("play_stream(1e6)", "rate must be from 1 to 192000"),
        ("play_stream(8000, { channels = 3 })", "1 channel or 2"),
        (
            "play_stream(8000, { volume = 0/0 })",
            "volume must be a number",
        ),
        ("play_stream(8000):push(buffer.create(6))", "4 bytes"),
        (
            "play_stream(8000, { channels = 2 }):push(buffer.create(12))",
            "2 channels",
        ),
        (
            "play_stream(8000):push(buffer.create(8), 3)",
            "holds 2 samples",
        ),
        (
            "play_stream(8000):push(buffer.create(8), 0.5)",
            "whole number",
        ),
        (
            "play_stream(8000):push(buffer.create(8), 1e300)",
            "holds 2 samples",
        ),
        (
            "play_stream(8000):push(buffer.fromstring(string.rep('\\255', 4)))",
            "sample 0 must be a number",
        ),
        (
            "play_stream(8000):set_volume(math.huge)",
            "volume must be a number",
        ),
    ] {
        let code = format!("local wg = require('@wingine') wg.audio.{code}");
        let err = simulation.try_exec(&code).unwrap_err().to_string();
        assert!(err.contains(problem), "{code}: {err}");
    }
}

#[test]
fn a_stream_nothing_holds_finishes() {
    let folder = game("stream_dropped", &[("main.luau", "")]);
    let mut simulation = simulation(&folder);
    simulation.exec(
        "local wg = require('@wingine')
        wg.audio.play_stream(8000):push(buffer.create(8000))",
    );
    assert_eq!(simulation.context().audio().streams_playing(), 1);
    simulation.exec("for _ = 1, 100 do buffer.create(1000000) end");
    simulation.run_for(1.0);
    assert_eq!(simulation.context().audio().streams_playing(), 0);
}

/// A song at 120 beats a minute, so a beat is half a second: a bar of `a`, then `b`, which loops.
const SONG: &str = r#"return {
    format = 1,
    start = "a",
    instruments = { tone = { release = 0.05 }, drum = { decay = 0.05, sustain = 0 } },
    tracks = { { name = "lead", instrument = "tone" }, { name = "drums", instrument = "drum" } },
    patterns = {
        tune = { bars = 1, notes = { { 0, "C4", 1 }, { 2, "E4", 1 } } },
        beat = { bars = 1, notes = { { 0, "C2", 0.5 }, { 1, "D2", 0.5 } } },
    },
    sections = {
        a = { bars = 1, tracks = { lead = "tune", drums = "beat" }, next = "b", markers = { { 2, "half" } } },
        b = { bars = 1, tracks = { drums = "beat" }, next = "b" },
    },
}"#;

#[test]
fn songs_play_and_scripts_hear_them() {
    let folder = game(
        "songs",
        &[
            ("music/test.song.luau", SONG),
            (
                "main.luau",
                "local wg = require('@wingine')
                song = wg.audio.load_song('music/test.song.luau')
                heard = { beats = 0, bars = 0, sections = {}, markers = {}, notes = {}, events = 0 }
                band = wg.audio.play_song(song)
                band:on('beat', function() heard.beats += 1 end)
                band:on('bar', function() heard.bars += 1 end)
                band:on('section', function(event) table.insert(heard.sections, event.section) end)
                band:on('marker:half', function(event) table.insert(heard.markers, event.name) end)
                band:on('note:drums', function(event) table.insert(heard.notes, event.pitch) end)
                wg.spawn(function()
                    local event = band:wait_for('section:b')
                    heard.waited = event.section
                    heard.waited_in, heard.waited_bar = band:position()
                end)
                function update()
                    heard.events += #band:events()
                end",
            ),
        ],
    );
    let mut simulation = simulation(&folder);
    assert_eq!(
        simulation.eval::<Vec<String>>("song:sections()"),
        ["a", "b"]
    );
    assert_eq!(
        simulation.eval::<Vec<String>>("song:tracks()"),
        ["lead", "drums"]
    );
    assert_eq!(simulation.eval::<String>("song:start()"), "a");
    assert_eq!(
        simulation.eval::<(f64, u32, u32)>("song:tempo(), song:meter()"),
        (120.0, 4, 4)
    );
    assert_eq!(simulation.eval::<Option<u32>>("song:bars('a')"), Some(1));
    assert_eq!(
        simulation.eval::<Vec<String>>("song:markers('a')"),
        ["half"]
    );
    assert!(simulation.eval::<bool>("song:markers('z') == nil and song:bars('z') == nil"));

    // Beats at 0, 0.5 ... 3 seconds, each heard an update after the mixer plays it.
    simulation.run_for(3.1);
    assert_eq!(simulation.eval::<u32>("heard.beats"), 7);
    assert_eq!(simulation.eval::<u32>("heard.bars"), 2);
    assert_eq!(simulation.eval::<Vec<String>>("heard.sections"), ["a", "b"]);
    assert_eq!(simulation.eval::<Vec<String>>("heard.markers"), ["half"]);
    assert_eq!(
        simulation.eval::<Vec<String>>("heard.notes"),
        ["C2", "D2", "C2", "D2"]
    );
    assert_eq!(simulation.eval::<String>("heard.waited"), "b");
    assert_eq!(
        simulation.eval::<(String, u32)>("heard.waited_in, heard.waited_bar"),
        ("b".to_owned(), 1)
    );
    // Every event the listeners heard, and the notes they listened to.
    assert_eq!(simulation.eval::<u32>("heard.events"), 7 + 2 + 1 + 4);
    let (section, bar, beat): (String, u32, f64) = simulation.eval("band:position()");
    assert_eq!((section.as_str(), bar), ("b", 1));
    // Over a beat into , which started two seconds in: past the middle of its first bar.
    assert!((3.0..3.3).contains(&beat), "{beat}");
    assert_eq!(simulation.eval::<f64>("band:tempo()"), 120.0);
    assert_eq!(
        simulation.eval::<u32>("require('@wingine').audio.songs_playing()"),
        1
    );

    simulation.exec("band:stop()");
    assert!(simulation.eval::<bool>("not band:is_playing() and band:position() == nil"));
    simulation.run_for(0.5);
    assert_eq!(
        simulation.eval::<u32>("heard.beats"),
        7,
        "the listeners stopped"
    );
    assert!(simulation.eval::<bool>("#band:events() == 0 and band:tempo() == nil"));
    assert_eq!(simulation.context().audio().songs_playing(), 0);
}

#[test]
fn scripts_move_songs_on_and_change_their_tempo() {
    let folder = game(
        "song_changes",
        &[
            ("music/test.song.luau", SONG),
            (
                "main.luau",
                "local wg = require('@wingine')
                song = wg.audio.load_song('music/test.song.luau')
                sections = {}
                band = wg.audio.play_song(song, { section = 'a', volume = 0.5 })
                function update()
                    for _, event in band:events() do
                        if event.kind == 'section' then
                            table.insert(sections, event.section)
                        end
                    end
                end",
            ),
        ],
    );
    let mut simulation = simulation(&folder);
    simulation.run_for(0.3);
    // At the next beat, half a second in, `a` starts again.
    simulation.exec("band:go_to('a', 'beat')");
    simulation.run_for(0.3);
    assert_eq!(simulation.eval::<Vec<String>>("sections"), ["a", "a"]);
    simulation.exec("band:set_tempo(240, { at = 'bar', over = 0 })");
    simulation.run_for(2.0);
    assert_eq!(simulation.eval::<f64>("band:tempo()"), 240.0);
    simulation.exec("band:pause()");
    simulation.run_for(0.1);
    simulation.exec("paused_at = select(3, band:position())");
    simulation.run_for(0.5);
    assert!(
        simulation.eval::<bool>("band:is_paused() and select(3, band:position()) == paused_at")
    );
    simulation.exec("band:resume() band:set_volume(1, 0.5) band:set_track_volume('lead', 0, 1)");
    assert!(simulation.eval::<bool>("band:is_playing() and not band:is_paused()"));
    assert!(simulation.eval::<bool>("band:song() ~= nil and not band:has_ended()"));

    // A song that starts partway, and one that ends.
    simulation.exec(
        "local wg = require('@wingine')
        late = wg.audio.play_song(song, { section = 'b', beat = 2 })",
    );
    assert_eq!(
        simulation.eval::<(String, u32, f64)>("late:position()"),
        ("b".to_owned(), 1, 3.0)
    );
    fs::write(
        folder.join("music/once.song.luau"),
        SONG.replace("next = \"b\" }", "}"),
    )
    .unwrap();
    simulation.exec(
        "local wg = require('@wingine')
        once = wg.audio.play_song(wg.audio.load_song('music/once.song.luau'))
        wg.spawn(function()
            ended = once:wait_for('end') ~= nil
            after = once:wait_for('beat') or 'nothing'
        end)",
    );
    simulation.run_for(4.5);
    assert!(simulation.eval::<bool>("ended and after == 'nothing' and not once:is_playing()"));
}

#[test]
fn songs_say_what_scripts_get_wrong() {
    let folder = game(
        "song_errors",
        &[
            ("music/test.song.luau", SONG),
            (
                "main.luau",
                "local wg = require('@wingine')
                song = wg.audio.load_song('music/test.song.luau')
                band = wg.audio.play_song(song)",
            ),
        ],
    );
    let mut simulation = simulation(&folder);
    let audio = "local wg = require('@wingine') ";
    for (code, problem) in [
        (
            format!("{audio} wg.audio.load_song('music/missing.song.luau')"),
            "missing.song.luau",
        ),
        (
            format!("{audio} wg.audio.play_song(song, {{ section = 'z' }})"),
            "no section `z` to start with",
        ),
        (
            format!("{audio} wg.audio.play_song(song, {{ volume = 0/0 }})"),
            "volume must be a number",
        ),
        ("band:go_to('chorus')".to_owned(), "no section \"chorus\""),
        (
            "band:go_to('b', 'soon')".to_owned(),
            "\"now\", \"beat\", \"bar\" or \"section\", not \"soon\"",
        ),
        ("band:set_tempo(0/0)".to_owned(), "tempo must be a number"),
        (
            "band:set_track_volume('bass', 1)".to_owned(),
            "no track \"bass\"",
        ),
        ("band:listen('bass')".to_owned(), "no track \"bass\""),
        ("band:on('drop', print)".to_owned(), "a song's events are"),
        (
            "band:on('note', print)".to_owned(),
            "\"note\" events name the track",
        ),
        (
            "band:on('note:bass', print)".to_owned(),
            "no track \"bass\"",
        ),
        (
            "band:on('marker:nope', print)".to_owned(),
            "no marker \"nope\"",
        ),
        ("band:on('section:z', print)".to_owned(), "no section \"z\""),
        (
            "band:on('beat:one', print)".to_owned(),
            "\"beat\" events have no names",
        ),
        (
            "band:on('beat', 3)".to_owned(),
            "a song's listener is a function",
        ),
        ("band:wait_for('beat')".to_owned(), "works only in a task"),
    ] {
        let err = simulation.try_exec(&code).unwrap_err().to_string();
        assert!(err.contains(problem), "{code}: {err}");
    }
    // Names are checked even once a song is over.
    simulation.exec("band:stop()");
    let err = simulation
        .try_exec("band:go_to('z')")
        .unwrap_err()
        .to_string();
    assert!(err.contains("no section \"z\""), "{err}");
    simulation.exec("band:go_to('a') band:set_volume(1) band:on('beat', print)");
}

#[test]
fn fonts_measure_and_scale() {
    let folder = game(
        "fonts",
        &[(
            "main.luau",
            "local wg = require('@wingine')
            local font = wg.graphics.default_font()
            width, height = font:measure('Hi')
            big_width = font:scaled(2):measure('Hi')
            line_height = font:line_height()
            zero_scale_fails = not pcall(function() font:scaled(0) end)
            -- Wide enough for two of the words, a space between them.
            local lines = font:wrap('one two\\nthree', (font:measure('one two')))
            fitting = table.concat(lines, '|')
            lines = font:wrap('one two three', (font:measure('one two')))
            wrapped = table.concat(lines, '|')",
        )],
    );
    let mut simulation = simulation(&folder);
    let (width, height): (f32, f32) = simulation.eval("width, height");
    assert!(width > 0.0);
    assert_eq!(height, simulation.eval::<f32>("line_height"));
    assert_eq!(simulation.eval::<f32>("big_width"), width * 2.0);
    assert!(simulation.eval::<bool>("zero_scale_fails"));
    assert_eq!(simulation.eval::<String>("fitting"), "one two|three");
    assert_eq!(simulation.eval::<String>("wrapped"), "one two|three");
}

/// A bitmap font of two glyphs in cells 2x3: `a` covers its cell, and `b` its left column.
const AB_FONT: &str = "return {
    format = 3,
    image = 'ab.png',
    cell = { 2, 3 },
    characters = 'ab',
    space = 2,
    line_height = 4,
}";

/// Writes [`AB_FONT`]'s image to `folder`.
fn write_ab_font_image(folder: &Path) {
    let clear = [0; 4];
    let row = [WHITE, WHITE, WHITE, clear];
    write_png(&folder.join("ab.png"), 4, 3, &[row, row, row].concat());
}

#[test]
fn bitmap_fonts_load_from_font_files_and_draw() {
    let folder = game(
        "bitmap-fonts",
        &[
            ("conf.luau", SMALL_WINDOW),
            ("ab.font.luau", AB_FONT),
            (
                "label.scene.luau",
                "return { format = 3, children = {
                    { name = 'label', kind = 'text', text = 'ab a', font = 'ab.font.luau' },
                } }",
            ),
            (
                "main.luau",
                "local wg = require('@wingine')
                local font = wg.graphics.load_font('ab.font.luau')
                width, height = font:measure('ab a')
                line_height = font:line_height()
                big_width = font:scaled(2):measure('ab a')
                local label = wg.scene.load('label.scene.luau'):find('label')
                label_width, label_height = label:size()

                function draw()
                    wg.graphics.clear('#000000')
                    wg.graphics.draw_text(font, 'ab a', 1, 1, '#ffffff')
                    -- What the font lacks draws as nothing, without a `?`.
                    wg.graphics.draw_text(font, 'zz', 1, 10, '#ffffff')
                end",
            ),
        ],
    );
    write_ab_font_image(&folder);

    let mut simulation = simulation(&folder);
    // `a` 2 wide and a texel after it, `b` 1, a space of 2 after its texel, and `a`.
    assert_eq!(simulation.eval::<(f32, f32)>("width, height"), (9.0, 4.0));
    assert_eq!(simulation.eval::<f32>("line_height"), 4.0);
    assert_eq!(simulation.eval::<f32>("big_width"), 18.0);
    assert_eq!(
        simulation.eval::<(f32, f32)>("label_width, label_height"),
        (9.0, 4.0),
        "scenes' text names its font file"
    );

    simulation.step();
    let image = simulation.screenshot().unwrap();
    let row: Vec<bool> = (0..11).map(|x| image.pixel(x, 2) == WHITE).collect();
    let expected = [0, 1, 1, 0, 1, 0, 0, 0, 1, 1, 0].map(|ink| ink == 1);
    assert_eq!(row, expected);
    assert_eq!(image.pixel(1, 4), BLACK, "a cell's height");
    assert!(
        (0..20).all(|x| image.pixel(x, 11) == BLACK),
        "nothing for `z`"
    );
}

/// Hack, a TrueType font, copied into `folder` from the lettering example.
fn copy_hack(folder: &Path) {
    let hack = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/examples/lettering/fonts/Hack-Regular.ttf"
    );
    fs::copy(hack, folder.join("Hack-Regular.ttf")).unwrap();
}

#[test]
fn truetype_fonts_load_at_a_size_and_scale_sharply() {
    let folder = game(
        "truetype-fonts",
        &[
            ("conf.luau", "return { width = 64, height = 40 }"),
            (
                "hack.font.luau",
                "return { format = 3, file = 'Hack-Regular.ttf', size = 13, smooth = false }",
            ),
            (
                "main.luau",
                "local wg = require('@wingine')
                local font = wg.graphics.load_font('Hack-Regular.ttf', { size = 13 })
                local crisp = wg.graphics.load_font('hack.font.luau')
                line_height = font:line_height()
                scaled_line_height = font:scaled(2):line_height()
                loaded_line_height = wg.graphics.load_font('Hack-Regular.ttf', { size = 26 }):line_height()
                width = font:measure('Hello')
                crisp_width = crisp:measure('Hello')
                -- Hack has no Chinese, so it draws its `?`.
                missing_width = font:measure('\u{4e2d}')
                question_width = font:measure('?')

                function draw()
                    wg.graphics.clear('#000000')
                    wg.graphics.draw_text(font, 'Ωж?a', 0, 0, '#ffffff')
                    wg.graphics.draw_text(crisp, 'Ωж?a', 0, 20, '#ffffff')
                end",
            ),
        ],
    );
    copy_hack(&folder);

    let mut simulation = simulation(&folder);
    // Hack's ascent and descent are 2384 of its 2048 units to the em.
    assert_eq!(simulation.eval::<f32>("line_height"), 15.0);
    assert_eq!(simulation.eval::<f32>("scaled_line_height"), 30.0);
    assert_eq!(simulation.eval::<f32>("loaded_line_height"), 30.0);
    let width: f32 = simulation.eval("width");
    // Five glyphs, each advancing 0.6 of an em, the last's ink short of its advance.
    assert!((34.0..40.0).contains(&width), "{width}");
    assert_eq!(simulation.eval::<f32>("crisp_width"), width);
    assert_eq!(
        simulation.eval::<f32>("missing_width"),
        simulation.eval::<f32>("question_width")
    );

    simulation.step();
    let image = simulation.screenshot().unwrap();
    let pixels = |top: u32| {
        let rows = (top..top + 16).flat_map(|y| (0..64).map(move |x| (x, y)));
        rows.map(|(x, y)| image.pixel(x, y)[0]).collect::<Vec<u8>>()
    };
    let smooth = pixels(0);
    let crisp = pixels(20);
    assert!(smooth.contains(&255), "drawn");
    assert!(
        smooth.iter().any(|&v| v > 0 && v < 255),
        "smooth edges are partly covered"
    );
    assert!(crisp.contains(&255), "drawn");
    assert!(
        crisp.iter().all(|&v| v == 0 || v == 255),
        "crisp pixels are opaque or clear"
    );
}

#[test]
fn fonts_that_cannot_load_are_errors() {
    let folder = game(
        "font-errors",
        &[
            ("ab.font.luau", AB_FONT),
            (
                "no-cell.font.luau",
                "return { format = 3, image = 'ab.png' }",
            ),
            (
                "too-many.font.luau",
                "return { format = 3, image = 'ab.png', cell = { 2, 3 }, characters = 'abc' }",
            ),
            ("notes.txt", "Not a font."),
            ("main.luau", ""),
        ],
    );
    write_ab_font_image(&folder);
    copy_hack(&folder);

    let mut simulation = simulation(&folder);
    for (code, problem) in [
        (
            "local wg = require('@wingine') wg.graphics.load_font('Hack-Regular.ttf')",
            "which needs settings",
        ),
        (
            "local wg = require('@wingine') wg.graphics.load_font('ab.font.luau', { size = 3 })",
            "holds its own settings",
        ),
        (
            "local wg = require('@wingine') wg.graphics.load_font('Hack-Regular.ttf', { size = 0 })",
            "must be a positive number",
        ),
        (
            "local wg = require('@wingine') wg.graphics.load_font('Hack-Regular.ttf', {})",
            "have a `size`",
        ),
        (
            "local wg = require('@wingine') wg.graphics.load_font('Hack-Regular.ttf', { size = 12, smoth = false })",
            "not `smoth`",
        ),
        (
            "local wg = require('@wingine') wg.graphics.load_font('notes.txt', { size = 12 })",
            "isn't a TrueType or OpenType font",
        ),
        (
            "local wg = require('@wingine') wg.graphics.load_font('no-cell.font.luau')",
            "has a `cell`",
        ),
        (
            "local wg = require('@wingine') wg.graphics.load_font('too-many.font.luau')",
            "`c` would be in column 0 and row 1",
        ),
        (
            "local wg = require('@wingine') wg.graphics.load_font('missing.font.luau')",
            "missing.font.luau",
        ),
    ] {
        let err = simulation.try_exec(code).unwrap_err().to_string();
        assert!(err.contains(problem), "{code}: {err}");
    }
}

/// Writes a PNG `width` by `height` pixels to `path`, with `pixels` row by row.
fn write_png(path: &Path, width: u32, height: u32, pixels: &[[u8; 4]]) {
    let image = image::RgbaImage::from_raw(width, height, pixels.concat()).unwrap();
    image.save(path).unwrap();
}

const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];
const BLACK: [u8; 4] = [0, 0, 0, 255];

#[test]
fn sprites_load_from_sheets_and_draw() {
    let folder = game(
        "sprites",
        &[
            ("conf.luau", SMALL_WINDOW),
            (
                "main.luau",
                "local wg = require('@wingine')
                local sheet = wg.graphics.load_sprite_sheet('art/sheet.png', 1, 1)
                columns, rows = sheet:size()
                local red, blue = sheet:sprite(0, 0), sheet:sprite(1, 0)
                width, height = blue:size()
                outside_fails = not pcall(function() sheet:sprite(2, 0) end)
                empty_tiles_fail = not pcall(function()
                    wg.graphics.load_sprite_sheet('art/sheet.png', 0, 1)
                end)

                function draw()
                    wg.graphics.clear('#000000')
                    -- Stretched, then at its own size, mirrored and tinted.
                    wg.graphics.draw_sprite(blue, 0, 0, nil, 10, 20)
                    wg.graphics.draw_sprite(red:flipped_x(), 12, 0, '#ffffff')
                end",
            ),
        ],
    );
    fs::create_dir_all(folder.join("art")).unwrap();
    write_png(&folder.join("art/sheet.png"), 2, 1, &[RED, BLUE]);

    let mut simulation = simulation(&folder);
    assert_eq!(simulation.eval::<(u32, u32)>("columns, rows"), (2, 1));
    assert_eq!(simulation.eval::<(f32, f32)>("width, height"), (1.0, 1.0));
    assert!(simulation.eval::<bool>("outside_fails"));
    assert!(simulation.eval::<bool>("empty_tiles_fail"));

    simulation.step();
    let image = simulation.screenshot().unwrap();
    assert_eq!(image.pixel(9, 19), BLUE);
    assert_eq!(image.pixel(10, 19), BLACK);
    assert_eq!(image.pixel(12, 0), RED);
    assert_eq!(image.pixel(13, 0), BLACK);
}

/// A sheet loaded smooth is filtered, between its texels and between its mipmaps, where it's
/// drawn at another size; one that isn't keeps to its texels, though it's the same file.
#[test]
fn smooth_sheets_are_filtered_and_others_stay_crisp() {
    let folder = game(
        "smooth_sheet",
        &[
            ("conf.luau", SMALL_WINDOW),
            (
                "main.luau",
                "local wg = require('@wingine')
                local crisp = wg.graphics.load_sprite_sheet('checks.png', 8, 8):sprite(0, 0)
                local smooth = wg.graphics.load_sprite_sheet('checks.png', 8, 8, { smooth = true }):sprite(0, 0)
                local edge = wg.graphics.load_sprite_sheet('edge.png', 2, 1):sprite(0, 0)
                local soft_edge = wg.graphics.load_sprite_sheet('edge.png', 2, 1, { smooth = true }):sprite(0, 0)
                function draw()
                    wg.graphics.clear('#000000')
                    -- Half the size, and an eighth: a pixel.
                    wg.graphics.draw_sprite(crisp, 0, 0, nil, 4, 4)
                    wg.graphics.draw_sprite(smooth, 8, 0, nil, 4, 4)
                    wg.graphics.draw_sprite(smooth, 16, 0, nil, 1, 1)
                    -- Four times the size.
                    wg.graphics.draw_sprite(edge, 0, 10, nil, 8, 4)
                    wg.graphics.draw_sprite(soft_edge, 10, 10, nil, 8, 4)
                end",
            ),
        ],
    );
    // Black and white texels in turn, which half the size shows half of, or their gray.
    let checks: Vec<[u8; 4]> = (0..64)
        .map(|at| {
            if (at / 8 + at % 8) % 2 == 0 {
                BLACK
            } else {
                WHITE
            }
        })
        .collect();
    write_png(&folder.join("checks.png"), 8, 8, &checks);
    // Red beside a clear texel that's green underneath, as an image editor may leave it.
    write_png(&folder.join("edge.png"), 2, 1, &[RED, [0, 255, 0, 0]]);

    let mut simulation = simulation(&folder);
    simulation.step();
    let image = simulation.screenshot().unwrap();
    // Half the light of white, in sRGB.
    let gray = |pixel: [u8; 4]| pixel[..3].iter().all(|&c| (184..=192).contains(&c));
    for y in 0..4 {
        for x in 0..4 {
            let crisp = image.pixel(x, y);
            assert!(crisp == BLACK || crisp == WHITE, "{x}, {y}: {crisp:?}");
            let smooth = image.pixel(8 + x, y);
            assert!(gray(smooth), "{x}, {y}: {smooth:?}");
        }
    }
    assert!(gray(image.pixel(16, 0)), "{:?}", image.pixel(16, 0));
    assert_eq!(image.pixel(17, 0), BLACK, "a pixel, and no more");

    // The crisp edge is where its texels meet.
    assert_eq!(image.pixel(3, 12), RED);
    assert_eq!(image.pixel(4, 12), BLACK);
    // The smooth one fades across it, and to red's color, not the clear texel's green.
    assert_eq!(image.pixel(10, 12), RED);
    let fade: Vec<[u8; 4]> = (12..=16).map(|x| image.pixel(x, 12)).collect();
    assert!(
        fade.windows(2).all(|pair| pair[0][0] > pair[1][0]),
        "{fade:?}"
    );
    assert!(fade.iter().all(|pixel| pixel[1] == 0), "{fade:?}");
    assert_eq!(image.pixel(17, 12), BLACK);

    let err = simulation
        .try_exec(
            "local wg = require('@wingine')
            wg.graphics.load_sprite_sheet('checks.png', 8, 8, { smoth = true })",
        )
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("a sprite sheet's settings are `smooth`, not `smoth`"),
        "{err}"
    );
}

#[test]
fn sprites_draw_rotated_about_their_centers() {
    let folder = game(
        "rotated",
        &[
            ("conf.luau", SMALL_WINDOW),
            (
                "main.luau",
                "local wg = require('@wingine')
                local sheet = wg.graphics.load_sprite_sheet('sheet.png', 1, 1)
                local red, blue = sheet:sprite(0, 0), sheet:sprite(1, 0)
                function draw()
                    wg.graphics.clear('#000000')
                    -- 8x2, standing up as 2x8 about its center, (4, 5).
                    wg.graphics.draw_sprite_rotated(blue, 0, 4, math.pi / 2, nil, 8, 2)
                    wg.graphics.draw_sprite_rotated(red, 12, 0, 0, '#ffffff')
                end",
            ),
        ],
    );
    write_png(&folder.join("sheet.png"), 2, 1, &[RED, BLUE]);

    let mut simulation = simulation(&folder);
    simulation.step();
    let image = simulation.screenshot().unwrap();
    assert_eq!(image.pixel(3, 1), BLUE);
    assert_eq!(image.pixel(4, 8), BLUE);
    assert_eq!(image.pixel(0, 4), BLACK);
    assert_eq!(image.pixel(5, 5), BLACK);
    assert_eq!(image.pixel(12, 0), RED);
    assert_eq!(image.pixel(13, 0), BLACK);
}

#[test]
fn colors_can_be_made_numbers() {
    let folder = game(
        "color_numbers",
        &[
            ("conf.luau", SMALL_WINDOW),
            (
                "main.luau",
                "local wg = require('@wingine')
                hex = wg.graphics.color('#ff804080')
                table = wg.graphics.color({ r = 0, g = 0, b = 1 })
                function draw()
                    wg.graphics.clear(0x000000ff)
                    wg.graphics.fill_rect(0, 0, 1, 1, table)
                end",
            ),
        ],
    );
    let mut simulation = simulation(&folder);
    assert_eq!(
        simulation.eval::<(u32, u32)>("hex, table"),
        (0xff804080, 0x0000ffff)
    );
    // An opacity multiplies the alpha, keeping it from 0 to 1.
    let faded = [
        ("0xf2c14eff, 0.5", 0xf2c14e80),
        ("'#00000080', 0.5", 0x00000040),
        ("{ r = 1, g = 1, b = 1, a = 0.25 }, 2", 0xffffff80),
        ("'#ffffff', 2", 0xffffffff),
        ("'#ffffff', -1", 0xffffff00),
        ("0x12345678, 1", 0x12345678),
    ];
    for (arguments, color) in faded {
        let found =
            simulation.eval::<u32>(&format!("require('@wingine').graphics.color({arguments})"));
        assert_eq!(found, color, "{arguments}: {found:08x}");
    }
    simulation.step();
    let image = simulation.screenshot().unwrap();
    assert_eq!(image.pixel(0, 0), BLUE);
    assert_eq!(image.pixel(1, 0), BLACK);
}

#[test]
fn animations_show_their_frames_in_turn() {
    let folder = game(
        "animations",
        &[
            ("conf.luau", SMALL_WINDOW),
            (
                "main.luau",
                "local wg = require('@wingine')
                local sheet = wg.graphics.load_sprite_sheet('sheet.png', 1, 1)
                local red, blue = sheet:sprite(0, 0), sheet:sprite(1, 0)
                blink = wg.graphics.new_animation({ red, blue, red }, 0.25)
                once = blink:once()
                mirrored = blink:flipped_x():flipped_y()
                no_frames_fail = not pcall(wg.graphics.new_animation, {}, 0.25)
                no_time_fails = not pcall(wg.graphics.new_animation, { red }, 0)
                local time = 0

                function update(dt)
                    time += dt
                end

                function draw()
                    wg.graphics.draw_sprite(blink:frame(time), 0, 0)
                end",
            ),
        ],
    );
    write_png(&folder.join("sheet.png"), 2, 1, &[RED, BLUE]);

    let mut simulation = simulation(&folder);
    let indices = "blink:frame_index(0), blink:frame_index(0.3), blink:frame_index(0.6), \
                   blink:frame_index(0.8)";
    assert_eq!(
        simulation.eval::<(u32, u32, u32, u32)>(indices),
        (1, 2, 3, 1)
    );
    assert_eq!(simulation.eval::<u32>("once:frame_index(10)"), 3);
    assert_eq!(
        simulation.eval::<(u32, f32)>("blink:frame_count(), blink:duration()"),
        (3, 0.75)
    );
    assert_eq!(simulation.eval::<u32>("mirrored:frame_count()"), 3);
    assert!(simulation.eval::<bool>(
        "once:is_finished(0.75) and not once:is_finished(0.7) and not blink:is_finished(100)"
    ));
    assert!(simulation.eval::<bool>("no_frames_fail and no_time_fails"));

    simulation.step();
    assert_eq!(simulation.screenshot().unwrap().pixel(0, 0), RED);
    simulation.run_for(0.3);
    assert_eq!(simulation.screenshot().unwrap().pixel(0, 0), BLUE);
}

#[test]
fn sprite_sheets_only_load_while_the_game_loads_or_updates() {
    let folder = game(
        "sprites_in_draw",
        &[(
            "main.luau",
            "local wg = require('@wingine') function draw() wg.graphics.load_sprite_sheet('sheet.png', 1, 1) end",
        )],
    );
    let mut simulation = simulation(&folder);
    simulation.step();
    assert!(stopped_with(&simulation).contains("not in `draw`"));
}

/// A room: a floor, an arm turned a quarter holding a blue hand, and a door.
const ROOM: &str = r##"return {
    format = 1,
    sheets = { colors = { path = "sheet.png", tile_width = 1, tile_height = 1 } },
    props = { title = "Room" },
    children = {
        { name = "floor", kind = "rect", y = 16, width = 20, height = 4, color = "#00ff00" },
        {
            name = "arm", kind = "node", x = 10, y = 10, rotation = 1.5707964,
            children = {
                {
                    name = "hand", kind = "sprite", x = 4, sheet = "colors", cell = { 1, 0 },
                    width = 2, height = 2, pivot = { 1, 1 }, tags = { "held" },
                    props = { weight = 3, names = { "a", "b" } },
                },
            },
        },
        { name = "door", kind = "area", width = 4, height = 4, tags = { "held" } },
    },
}"##;

#[test]
fn scenes_load_and_their_nodes_are_found() {
    let folder = game(
        "scenes",
        &[
            ("conf.luau", SMALL_WINDOW),
            ("room.scene.luau", ROOM),
            (
                "main.luau",
                "local wg = require('@wingine')
                room = wg.scene.load('room.scene.luau')
                again = wg.scene.load('room.scene.luau')
                hand = room:find('arm/hand')",
            ),
        ],
    );
    write_png(&folder.join("sheet.png"), 2, 1, &[RED, BLUE]);
    let mut simulation = simulation(&folder);
    assert_eq!(simulation.eval::<String>("room:props().title"), "Room");
    assert_eq!(
        simulation.eval::<(String, String, String)>("hand:name(), hand:kind(), hand:path()"),
        ("hand".into(), "sprite".into(), "arm/hand".into())
    );
    assert_eq!(
        simulation.eval::<(f64, String)>("hand:props().weight, hand:props().names[2]"),
        (3.0, "b".into())
    );
    assert_eq!(
        simulation.eval::<(f32, f32)>("hand:world_position()"),
        (10.0, 14.0),
        "4 along the arm, which points down"
    );
    assert_eq!(simulation.eval::<(f32, f32)>("hand:size()"), (2.0, 2.0));
    assert!(simulation.eval::<bool>(
        "room:find('arm/hand') == hand and room:tagged('held')[1] == hand
         and #room:tagged('held') == 2 and again:find('arm/hand') ~= hand
         and room:find('nothing') == nil and hand:parent():name() == 'arm'
         and #room:children() == 3 and hand:has_tag('held') and hand:tags()[1] == 'held'"
    ));
    assert!(
        simulation
            .eval::<String>("tostring(hand)")
            .contains("arm/hand")
    );
    assert!(simulation.eval::<bool>(
        "room:find('door'):contains(1, 1) and not room:find('door'):contains(5, 5)
         and room:find('door'):bounds().width == 4 and room:bounds() == nil"
    ));
}

#[test]
fn unloading_forgets_what_was_loaded_and_leaves_what_is_held() {
    let folder = game(
        "unload",
        &[
            ("conf.luau", SMALL_WINDOW),
            ("room.scene.luau", ROOM),
            (
                "main.luau",
                "local wg = require('@wingine')
                held = wg.graphics.load_sprite_sheet('sheet.png', 1, 1)
                room = wg.scene.load('room.scene.luau')
                local level
                local function enter(name: string)
                    level = nil
                    wg.graphics.unload()
                    level = wg.scene.load(`{name}.scene.luau`)
                    title = level:props().title
                end
                local function look()
                    columns = wg.graphics.load_sprite_sheet('sheet.png', 1, 1):size()
                    title = wg.scene.load('room.scene.luau'):props().title
                end
                look()
                function update()
                    if entering then
                        entering = false
                        enter('room')
                    end
                    if looking then
                        looking = false
                        look()
                    end
                end
                function draw()
                    wg.graphics.clear('#000000')
                    wg.graphics.draw_scene(room)
                    if unload_in_draw then
                        unload_in_draw = false
                        wg.graphics.unload()
                    end
                end",
            ),
        ],
    );
    let sheet = folder.join("sheet.png");
    write_png(&sheet, 2, 1, &[RED, BLUE]);
    let mut simulation = simulation(&folder);
    simulation.step();
    assert_eq!(simulation.game().error().map(ToString::to_string), None);
    assert_eq!(
        simulation.eval::<(u32, String)>("columns, title"),
        (2, "Room".into())
    );

    // Each file is read once, so changes to them aren't seen.
    write_png(&sheet, 3, 1, &[RED, BLUE, RED]);
    fs::write(
        folder.join("room.scene.luau"),
        ROOM.replace("\"Room\"", "\"Hall\""),
    )
    .unwrap();
    simulation.exec("looking = true");
    simulation.step();
    assert_eq!(
        simulation.eval::<(u32, String)>("columns, title"),
        (2, "Room".into())
    );

    // Until they're unloaded, when they're read again.
    simulation.exec("entering = true looking = true");
    simulation.step();
    assert_eq!(simulation.game().error().map(ToString::to_string), None);
    assert_eq!(
        simulation.eval::<(u32, String)>("columns, title"),
        (3, "Hall".into())
    );

    // What the game held stays as it was, and draws as it did, unloaded while drawing too.
    simulation.exec("unload_in_draw = true");
    simulation.step();
    simulation.step();
    assert_eq!(simulation.game().error().map(ToString::to_string), None);
    assert_eq!(
        simulation.eval::<(u32, String)>("(held:size()), room:props().title"),
        (2, "Room".into())
    );
    let image = simulation.screenshot().unwrap();
    assert_eq!(image.pixel(10, 14), BLUE);
    assert_eq!(image.pixel(8, 13), BLACK);
}

#[test]
fn scenes_draw_and_change() {
    let folder = game(
        "scenes_draw",
        &[
            ("conf.luau", SMALL_WINDOW),
            ("room.scene.luau", ROOM),
            (
                "main.luau",
                "local wg = require('@wingine')
                room = wg.scene.load('room.scene.luau')
                red = wg.graphics.load_sprite_sheet('sheet.png', 1, 1):sprite(0, 0)
                function draw()
                    wg.graphics.clear('#000000')
                    wg.graphics.draw_scene(room)
                end",
            ),
        ],
    );
    write_png(&folder.join("sheet.png"), 2, 1, &[RED, BLUE]);
    let mut simulation = simulation(&folder);
    simulation.step();
    let image = simulation.screenshot().unwrap();
    assert_eq!(image.pixel(0, 19), [0, 255, 0, 255]);
    // The hand covers (9, 13) to (11, 15).
    assert_eq!(image.pixel(9, 13), BLUE);
    assert_eq!(image.pixel(10, 14), BLUE);
    assert_eq!(image.pixel(8, 13), BLACK);

    simulation.exec(
        "room:find('arm'):set_rotation(0)
         room:find('arm/hand'):set_sprite(red)
         room:find('floor'):set_color('#0000ff')
         room:find('floor'):set_size(10, 4)",
    );
    simulation.step();
    let image = simulation.screenshot().unwrap();
    // 4 along the arm, which now points right: (13, 9) to (15, 11).
    assert_eq!(image.pixel(13, 9), RED);
    assert_eq!(image.pixel(9, 13), BLACK);
    assert_eq!(image.pixel(0, 19), BLUE);
    assert_eq!(image.pixel(10, 19), BLACK);

    simulation.exec("room:find('arm'):set_visible(false)");
    simulation.step();
    let image = simulation.screenshot().unwrap();
    assert_eq!(image.pixel(13, 9), BLACK);
}

#[test]
fn scenes_lay_out_on_the_canvas() {
    let folder = game(
        "scenes_lay_out",
        &[
            // The canvas is the window's size.
            ("conf.luau", "return { width = 40, height = 20 }"),
            (
                "screen.scene.luau",
                r##"return {
                    format = 1,
                    children = {
                        {
                            name = "corner", kind = "rect", anchor = { 1, 1 }, width = 2,
                            height = 2, pivot = { 2, 2 }, color = "#ff0000",
                        },
                        { name = "label", kind = "text", text = "Hi", align = "right" },
                    },
                }"##,
            ),
            (
                "main.luau",
                "local wg = require('@wingine')
                screen = wg.scene.load('screen.scene.luau')
                corner = screen:find('corner')
                label = screen:find('label')
                function draw()
                    wg.graphics.clear('#000000')
                    wg.graphics.draw_scene(screen)
                end",
            ),
        ],
    );
    let mut simulation = simulation(&folder);
    let bounds = "corner:bounds().x, corner:bounds().y";
    assert_eq!(
        simulation.eval::<(f32, f32)>(bounds),
        (38.0, 18.0),
        "laid out on the canvas once loaded"
    );
    assert_eq!(simulation.eval::<(f32, f32)>("corner:anchor()"), (1.0, 1.0));
    simulation.resize(60, 30);
    simulation.step();
    assert_eq!(simulation.eval::<(f32, f32)>(bounds), (58.0, 28.0));
    let image = simulation.screenshot().unwrap();
    assert_eq!(image.pixel(59, 29), [255, 0, 0, 255]);

    simulation.exec("corner:set_anchor(0.5, 0) label:set_anchor(nil)");
    assert_eq!(simulation.eval::<(f32, f32)>(bounds), (28.0, -2.0));
    assert!(
        simulation
            .eval::<bool>("label:anchor() == nil and label:bounds().x + label:bounds().width == 0")
    );
    let err = simulation
        .try_exec("corner:set_anchor(1)")
        .unwrap_err()
        .to_string();
    assert!(err.contains("set_anchor takes fractions"), "{err}");
}

#[test]
fn menus_pick_among_the_nodes_shown() {
    let folder = game(
        "menus",
        &[
            ("conf.luau", "return { width = 100, height = 60 }"),
            (
                "screen.scene.luau",
                r##"return {
                    format = 3,
                    children = {
                        {
                            name = "list", kind = "stack", x = 10, y = 10, gap = 2,
                            children = {
                                { name = "a", kind = "area", width = 40, height = 10 },
                                { name = "b", kind = "area", width = 40, height = 10 },
                                {
                                    name = "hidden", kind = "area", visible = false, width = 40,
                                    height = 10,
                                },
                                { name = "c", kind = "area", width = 40, height = 10 },
                            },
                        },
                        {
                            name = "row", kind = "node", y = 50,
                            children = {
                                {
                                    name = "one", kind = "area", tags = { "cell" }, width = 20,
                                    height = 10,
                                },
                                { name = "label", kind = "text", text = "x" },
                                {
                                    name = "two", kind = "area", tags = { "cell" }, x = 30,
                                    width = 20, height = 10,
                                },
                            },
                        },
                    },
                }"##,
            ),
            (
                "main.luau",
                "local wg = require('@wingine')
                screen = wg.scene.load('screen.scene.luau')
                list = wg.ui.menu(screen:find('list'))
                cells = wg.ui.menu(screen:find('row'), { tag = 'cell', wrap = false, confirm = 'pick' })
                wg.input.bind('up', { 'Up' })
                wg.input.bind('down', { 'Down' })
                wg.input.bind('right', { 'Right' })
                wg.input.bind('confirm', { 'Z' })
                wg.input.bind('cancel', { 'X' })
                wg.input.bind('pick', { 'Space' })
                -- What each menu said last, as `what item`.
                said = {}
                local function hear(name, happened, item)
                    if happened then
                        said[name] = `{happened} {item or ''}`
                    end
                end
                function update()
                    hear('list', list:update())
                    hear('cells', cells:update())
                end
                function names(menu)
                    local found = {}
                    for _, item in menu:items() do
                        table.insert(found, item:name())
                    end
                    return found
                end",
            ),
        ],
    );
    let mut simulation = simulation(&folder);
    let said = |simulation: &mut Simulation<LuauGame>, menu: &str| -> Option<String> {
        let said = simulation.eval(&format!("said.{menu}"));
        simulation.exec(&format!("said.{menu} = nil"));
        said
    };
    assert_eq!(
        simulation.eval::<Vec<String>>("names(list)"),
        ["a", "b", "c"],
        "those shown"
    );
    assert_eq!(simulation.eval::<u32>("list:selected()"), 1);
    simulation.tap(Key::Down);
    assert_eq!(said(&mut simulation, "list").as_deref(), Some("moved 2"));
    simulation.tap(Key::Down);
    simulation.tap(Key::Down);
    assert_eq!(
        said(&mut simulation, "list").as_deref(),
        Some("moved 1"),
        "it wraps"
    );

    simulation.exec("list:set_enabled(2, false)");
    assert!(!simulation.eval::<bool>("list:is_enabled(2)"));
    simulation.tap(Key::Down);
    assert_eq!(said(&mut simulation, "list").as_deref(), Some("moved 3"));
    // The selection stays on its item as others come and go.
    simulation.exec("screen:find('list/hidden'):set_visible(true)");
    assert_eq!(simulation.eval::<u32>("list:selected()"), 4);
    simulation.tap(Key::Z);
    assert_eq!(said(&mut simulation, "list").as_deref(), Some("picked 4"));
    simulation.tap(Key::X);
    assert_eq!(said(&mut simulation, "list").as_deref(), Some("cancelled "));
    simulation.exec("list:select(1)");
    assert_eq!(simulation.eval::<u32>("list:selected()"), 1);

    // The mouse moving onto an item selects it, and clicking one picks it.
    simulation.move_mouse(20.0, 25.0);
    simulation.step();
    assert_eq!(
        said(&mut simulation, "list"),
        None,
        "the second can't be picked"
    );
    simulation.exec("list:set_enabled(2, true)");
    simulation.move_mouse(21.0, 25.0);
    simulation.step();
    assert_eq!(said(&mut simulation, "list").as_deref(), Some("moved 2"));
    simulation.click(MouseButton::Left, 20.0, 15.0);
    assert_eq!(said(&mut simulation, "list").as_deref(), Some("picked 1"));

    // Items by tag, which needn't be a stack's, with actions of the game's.
    assert_eq!(
        simulation.eval::<Vec<String>>("names(cells)"),
        ["one", "two"]
    );
    simulation.tap(Key::Right);
    assert_eq!(said(&mut simulation, "cells").as_deref(), Some("moved 2"));
    simulation.tap(Key::Right);
    assert_eq!(said(&mut simulation, "cells"), None, "it doesn't wrap");
    simulation.tap(Key::Z);
    assert_eq!(said(&mut simulation, "cells"), None);
    simulation.tap(Key::Space);
    assert_eq!(said(&mut simulation, "cells").as_deref(), Some("picked 2"));

    let err = simulation
        .try_exec("local wg = require('@wingine') wg.ui.menu(screen, { colour = 'red' })")
        .unwrap_err()
        .to_string();
    assert!(err.contains("not `colour`"), "{err}");
    let err = simulation
        .try_exec("list:select(5)")
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("the menu has no item 5: it has 4 shown"),
        "{err}"
    );
}

#[test]
fn menus_choose_among_items_a_script_says_where_are() {
    let folder = game(
        "rect_menu",
        &[(
            "main.luau",
            "local wg = require('@wingine')
            wg.input.bind('up', { 'Up' })
            wg.input.bind('down', { 'Down' })
            wg.input.bind('pick', { 'Space' })
            wg.input.bind('cancel', { 'X' })
            menu = wg.ui.new_menu({ confirm = 'pick' })
            -- A list of five rows 10 tall, of which three show at a time, from `top`: the rest
            -- are where they'd be, above and below.
            top = 1
            disabled = {}
            local clip = { x = 10, y = 20, width = 60, height = 30 }
            function items()
                local found = {}
                for index = 1, 5 do
                    found[index] = {
                        x = 10, y = 20 + (index - top) * 10, width = 60, height = 10,
                        enabled = not disabled[index],
                    }
                end
                return found
            end
            said = nil
            function update()
                local happened, item = menu:update(items(), clip)
                if happened then
                    said = `{happened} {item or ''}`
                    -- As a list scrolls to keep its selection showing.
                    if item and item >= top + 3 then
                        top = item - 2
                    elseif item and item < top then
                        top = item
                    end
                end
            end",
        )],
    );
    let mut simulation = simulation(&folder);
    let said = |simulation: &mut Simulation<LuauGame>| -> Option<String> {
        let said = simulation.eval("said");
        simulation.exec("said = nil");
        said
    };
    simulation.step();
    assert_eq!(simulation.eval::<u32>("menu:selected()"), 1);
    simulation.tap(Key::Down);
    assert_eq!(said(&mut simulation).as_deref(), Some("moved 2"));
    simulation.tap(Key::Down);
    simulation.tap(Key::Down);
    assert_eq!(
        said(&mut simulation).as_deref(),
        Some("moved 4"),
        "to an item past what shows"
    );
    assert_eq!(simulation.eval::<u32>("top"), 2);

    // Items the game says can't be picked are passed over.
    simulation.exec("disabled[5] = true");
    simulation.tap(Key::Down);
    assert_eq!(said(&mut simulation).as_deref(), Some("moved 1"), "round");
    simulation.exec("disabled[5] = nil");

    // The mouse selects and picks what's inside the clip: the second row shown is item 2.
    simulation.move_mouse(30.0, 35.0);
    simulation.step();
    assert_eq!(said(&mut simulation).as_deref(), Some("moved 2"));
    simulation.click(MouseButton::Left, 30.0, 45.0);
    assert_eq!(said(&mut simulation).as_deref(), Some("picked 3"));
    // Item 4 is where a fourth row would be, under the clip, where the mouse does nothing.
    simulation.click(MouseButton::Left, 30.0, 55.0);
    assert_eq!(said(&mut simulation), None);
    assert_eq!(simulation.eval::<u32>("menu:selected()"), 3);

    simulation.tap(Key::Space);
    assert_eq!(said(&mut simulation).as_deref(), Some("picked 3"));
    simulation.tap(Key::X);
    assert_eq!(said(&mut simulation).as_deref(), Some("cancelled "));

    // The game moves the selection too, and may leave nothing selected until the next update.
    simulation.exec("menu:select(5)");
    assert_eq!(simulation.eval::<u32>("menu:selected()"), 5);
    simulation.exec("menu:select(nil)");
    assert!(simulation.eval::<bool>("menu:selected() == nil"));
    simulation.step();
    assert_eq!(simulation.eval::<u32>("menu:selected()"), 1);

    let mut error = |code: &str| simulation.try_exec(code).unwrap_err().to_string();
    let err = error("require('@wingine').ui.new_menu({ tag = 'row' })");
    assert!(err.contains("not `tag`"), "{err}");
    let err = error("menu:select(0)");
    assert!(err.contains("items count from 1"), "{err}");
    let err = error("menu:update({ { x = 0, y = 0, width = 10 } })");
    assert!(err.contains("item 1: `height`"), "{err}");
}

#[test]
fn scene_nodes_refuse_what_they_do_not_have() {
    let folder = game(
        "scene_errors",
        &[
            ("room.scene.luau", ROOM),
            (
                "main.luau",
                "local wg = require('@wingine') room = wg.scene.load('room.scene.luau')",
            ),
        ],
    );
    write_png(&folder.join("sheet.png"), 2, 1, &[RED, BLUE]);
    let mut simulation = simulation(&folder);
    let mut error = |code: &str| -> String {
        simulation.eval(&format!(
            "tostring(select(2, pcall(function() {code} end)))"
        ))
    };
    let err = error("room:find('floor'):set_tint('#ff0000')");
    assert!(
        err.contains("node `floor` is a rect node, which has no tint"),
        "{err}"
    );
    let err = error("room:size()");
    assert!(
        err.contains("the scene's root is a plain node, which has no size"),
        "{err}"
    );
    let err = error("room:find('door'):set_position(0/0, 0)");
    assert!(err.contains("must be finite"), "{err}");
    let err = error("room:find('door'):text()");
    assert!(
        err.contains("node `door` is an area node, which has no text"),
        "{err}"
    );
}

#[test]
fn clips_pose_scene_nodes() {
    let folder = game(
        "clips",
        &[
            ("conf.luau", SMALL_WINDOW),
            (
                "puppet.scene.luau",
                r##"return {
                    format = 1,
                    sheets = { colors = { path = "sheet.png", tile_width = 1, tile_height = 1 } },
                    children = {
                        {
                            name = "arm", kind = "node", x = 10,
                            children = {
                                { name = "hand", kind = "sprite", x = 4, sheet = "colors", cell = { 0, 0 } },
                            },
                        },
                    },
                    clips = {
                        wave = {
                            duration = 1, loop = true,
                            tracks = {
                                { node = "arm", property = "rotation", keys = { { 0, 0 }, { 0.5, 1 }, { 1, 0 } } },
                                { node = "arm/hand", property = "cell", keys = { { 0, { 0, 0 } }, { 0.5, { 1, 0 } } } },
                            },
                        },
                        drop = {
                            duration = 0.5,
                            tracks = { { node = "arm", property = "y", keys = { { 0, 0 }, { 0.5, 8 } } } },
                        },
                        lost = { duration = 1, tracks = { { node = "leg", property = "x", keys = { { 0, 1 } } } } },
                    },
                }"##,
            ),
            (
                "main.luau",
                "local wg = require('@wingine')
                puppet = wg.scene.load('puppet.scene.luau')
                clips = wg.scene.clips('puppet.scene.luau')
                arm = puppet:find('arm')
                hand = puppet:find('arm/hand')
                function draw()
                    wg.graphics.clear('#000000')
                    wg.graphics.draw_scene(puppet)
                end",
            ),
        ],
    );
    write_png(&folder.join("sheet.png"), 2, 1, &[RED, BLUE]);
    let mut simulation = simulation(&folder);
    assert_eq!(
        simulation.eval::<(f32, bool, bool, bool)>(
            "clips.wave:duration(), clips.wave:is_looping(), clips.drop:is_finished(0.4), \
             clips.drop:is_finished(0.5)"
        ),
        (1.0, true, false, true)
    );

    simulation.exec("puppet:pose(clips.wave, 1.25)");
    assert_eq!(simulation.eval::<f32>("arm:rotation()"), 0.5, "looped");
    // Halfway there from 2, at 4 for the clip.
    simulation.exec("arm:set_position(10, 2) puppet:pose(clips.drop, 0.25, 0.5)");
    assert_eq!(simulation.eval::<(f32, f32)>("arm:position()"), (10.0, 3.0));

    // The hand shows the clip's cell, the blue one.
    simulation.exec("puppet:pose(clips.wave, 0.5) arm:set_rotation(0)");
    simulation.step();
    let image = simulation.screenshot().unwrap();
    assert_eq!(image.pixel(14, 3), BLUE);
    simulation.exec("hand:set_cell(0, 0)");
    simulation.step();
    let image = simulation.screenshot().unwrap();
    assert_eq!(image.pixel(14, 3), RED);

    let mut error = |code: &str| -> String {
        simulation.eval(&format!(
            "tostring(select(2, pcall(function() {code} end)))"
        ))
    };
    let err = error("puppet:pose(clips.lost, 0)");
    assert!(
        err.contains("there's no node `leg` in the scene's root for the clip to pose"),
        "{err}"
    );
    let err = error("puppet:pose(clips.wave, 0/0)");
    assert!(err.contains("a time must be finite"), "{err}");
    let err = error("puppet:pose('wave', 0)");
    assert!(err.contains("Clip"), "{err}");
    let err = error("hand:set_cell(2, 0)");
    assert!(
        err.contains("sprite (2, 0) is outside a 2x1 sprite sheet"),
        "{err}"
    );
    let err = error("arm:set_cell(0, 0)");
    assert!(
        err.contains("node `arm` is a plain node, which has no cell"),
        "{err}"
    );
    let err = error("local wg = require('@wingine') wg.scene.clips('missing.scene.luau')");
    assert!(err.contains("missing.scene.luau"), "{err}");
}

/// A tileset of red and blue tiles, the blue ones solid.
const COLORS_TILESET: &str = r##"return {
    format = 1, tile_width = 2, tile_height = 2,
    sheets = { colors = { path = "sheet.png", tile_width = 1, tile_height = 1 } },
    tiles = {
        red = { sheet = "colors", cell = { 0, 0 } },
        blue = { sheet = "colors", cell = { 1, 0 }, solid = true, props = { cold = true } },
    },
}"##;

/// A 4x3 map of 2x2 tiles at (4, 2), red with a blue wall on a layer above, and a villager from
/// another file.
const LEVEL: &str = r##"return {
    format = 1,
    children = {
        {
            name = "map", kind = "tilemap", x = 4, y = 2, tileset = "colors.tileset.luau",
            columns = 4, rows = 3,
            children = {
                { name = "floor", kind = "tile_layer", legend = { r = "red" }, tiles = { "rrrr", "rrrr", "rrrr" } },
                { name = "walls", kind = "tile_layer", legend = { b = "blue" }, tiles = { "    ", " b  ", "    " } },
            },
        },
        {
            name = "guide", kind = "instance", x = 1, scene = "people/villager.scene.luau",
            overrides = { body = { color = "#00ff00" } },
        },
    },
}"##;

const VILLAGER: &str = r##"return {
    format = 1,
    props = { talk = "hello" },
    children = { { name = "body", kind = "rect", width = 1, height = 1 } },
}"##;

#[test]
fn scene_tilemaps_and_instances_work_from_luau() {
    let folder = game(
        "scene_tilemaps",
        &[
            ("conf.luau", SMALL_WINDOW),
            ("colors.tileset.luau", COLORS_TILESET),
            ("level.scene.luau", LEVEL),
            ("people/villager.scene.luau", VILLAGER),
            (
                "main.luau",
                "local wg = require('@wingine')
                level = wg.scene.load('level.scene.luau')
                map = level:find('map')
                walls = level:find('map/walls')
                function draw()
                    wg.graphics.clear('#000000')
                    wg.graphics.draw_scene(level)
                end",
            ),
        ],
    );
    write_png(&folder.join("sheet.png"), 2, 1, &[RED, BLUE]);
    let mut simulation = simulation(&folder);
    assert!(simulation.eval::<bool>(
        "map:is_solid(1, 1) and not map:is_solid(0, 0) and map:is_solid(-1, 0)
         and walls:is_solid(1, 1)"
    ));
    assert_eq!(
        simulation.eval::<(f32, f32)>("map:tile_to_world(1, 1)"),
        (6.0, 4.0)
    );
    assert_eq!(
        simulation.eval::<(i32, i32)>("map:world_to_tile(7, 5)"),
        (1, 1)
    );
    assert_eq!(simulation.eval::<(u32, u32)>("map:grid_size()"), (4, 3));
    assert_eq!(simulation.eval::<(u32, u32)>("map:tile_size()"), (2, 2));
    assert!(simulation.eval::<bool>("map:tile_props('blue').cold"));
    assert_eq!(
        simulation.eval::<(Option<String>, Option<String>)>("walls:tile(1, 1), walls:tile(0, 0)"),
        (Some("blue".into()), None)
    );
    assert_eq!(
        simulation.eval::<String>("level:find('guide'):props().talk"),
        "hello"
    );

    simulation.step();
    let image = simulation.screenshot().unwrap();
    // The map covers (4, 2) to (12, 8), its wall (6, 4) to (8, 6).
    assert_eq!(image.pixel(4, 2), RED);
    assert_eq!(image.pixel(6, 4), BLUE);
    assert_eq!(image.pixel(3, 2), BLACK);
    assert_eq!(
        image.pixel(1, 0),
        [0, 255, 0, 255],
        "the guide's body, overridden"
    );

    simulation.exec("walls:set_tile(1, 1, nil) walls:set_tile(0, 0, 'blue')");
    simulation.step();
    let image = simulation.screenshot().unwrap();
    assert_eq!(image.pixel(6, 4), RED);
    assert_eq!(image.pixel(4, 2), BLUE);

    let mut error = |code: &str| -> String {
        simulation.eval(&format!(
            "tostring(select(2, pcall(function() {code} end)))"
        ))
    };
    let err = error("walls:set_tile(0, 0, 'green')");
    assert!(err.contains("there's no tile `green`"), "{err}");
    let err = error("map:set_tile(0, 0, 'red')");
    assert!(
        err.contains("node `map` is a tilemap node, which has no tiles"),
        "{err}"
    );
    let err = error("level:is_solid(0, 0)");
    assert!(err.contains("which has no tilemap"), "{err}");
}

#[test]
fn scene_nodes_are_added_and_removed_from_luau() {
    let folder = game(
        "scene_add_remove",
        &[
            ("conf.luau", SMALL_WINDOW),
            ("room.scene.luau", ROOM),
            (
                "main.luau",
                "local wg = require('@wingine')
                room = wg.scene.load('room.scene.luau')
                spare = room:find('floor'):add(wg.scene.load('room.scene.luau'), 'spare')
                hand = room:find('arm/hand')
                twin = room:add(hand, 'twin')
                function draw()
                    wg.graphics.clear('#000000')
                    wg.graphics.draw_scene(room)
                end",
            ),
        ],
    );
    write_png(&folder.join("sheet.png"), 2, 1, &[RED, BLUE]);
    let mut simulation = simulation(&folder);
    assert!(simulation.eval::<bool>(
        "room:find('floor/spare/arm/hand') ~= nil and twin:path() == 'twin'
         and twin ~= hand and spare:props().title == 'Room'"
    ));
    let error = |simulation: &mut Simulation<LuauGame>, code: &str| -> String {
        simulation.eval(&format!(
            "tostring(select(2, pcall(function() {code} end)))"
        ))
    };
    let err = error(&mut simulation, "room:add(twin)");
    assert!(err.contains("a node named `twin` there already"), "{err}");
    let err = error(&mut simulation, "room:add(room)");
    assert!(err.contains("takes a name"), "{err}");

    simulation.step();
    // The twin, at the hand's position in the arm but in the room, covers (3, -1) to (5, 1).
    assert_eq!(simulation.screenshot().unwrap().pixel(4, 0), BLUE);
    assert_eq!(simulation.screenshot().unwrap().pixel(2, 0), BLACK);

    simulation.exec("twin:remove()");
    simulation.step();
    assert_eq!(simulation.screenshot().unwrap().pixel(4, 0), BLACK);
    assert!(simulation.eval::<bool>("twin:is_removed() and not hand:is_removed()"));
    let err = error(&mut simulation, "twin:position()");
    assert!(err.contains("has been removed"), "{err}");
    assert_eq!(
        simulation.eval::<String>("tostring(twin)"),
        "SceneNode(removed)"
    );
    let err = error(&mut simulation, "room:remove()");
    assert!(err.contains("root can't be removed"), "{err}");
}

#[test]
fn scenes_only_load_while_the_game_loads_or_updates() {
    let folder = game(
        "scenes_in_draw",
        &[
            ("room.scene.luau", ROOM),
            (
                "main.luau",
                "local wg = require('@wingine') function draw() wg.scene.load('room.scene.luau') end",
            ),
        ],
    );
    let mut simulation = simulation(&folder);
    simulation.step();
    assert!(stopped_with(&simulation).contains("not in `draw`"));
}

#[test]
fn scene_errors_name_the_file_and_node() {
    let folder = game(
        "scene_broken",
        &[
            (
                "broken.scene.luau",
                &ROOM.replace("cell = { 1, 0 }", "cell = { 1, 0 }, colour = 'red'"),
            ),
            (
                "main.luau",
                "local wg = require('@wingine') wg.scene.load('broken.scene.luau')",
            ),
        ],
    );
    write_png(&folder.join("sheet.png"), 2, 1, &[RED, BLUE]);
    let config = runtime::config(&folder).unwrap();
    let err = Simulation::new(&config.window, |ctx| {
        LuauGame::load_with(ctx, &folder, &config)
    })
    .err()
    .expect("the scene fails to load");
    let message = err.to_string();
    assert!(message.contains("broken.scene.luau"), "{message}");
    assert!(
        message.contains("node `arm/hand`: a sprite node has no field `colour`"),
        "{message}"
    );
}

#[test]
fn tilemaps_hold_tiles_in_layers_and_draw_them() {
    let folder = game(
        "tilemaps",
        &[
            (
                "conf.luau",
                "return { width = 30, height = 20, resolution = { width = 30, height = 20 } }",
            ),
            (
                "main.luau",
                "local wg = require('@wingine')
                local white = wg.graphics.load_sprite_sheet('white.png', 1, 1):sprite(0, 0)
                local tileset = wg.tilemap.new_tileset(10, 10)
                local grass = tileset:add({ sprite = white, tint = '#ff0000' })
                local wall = tileset:add({ sprite = white, tint = '#0000ff', solid = true })
                map = wg.tilemap.new(tileset, 3, 2)
                ground = map:add_layer()
                walls = map:add_layer()
                for row = 0, 1 do
                    for column = 0, 2 do
                        map:set(ground, column, row, grass)
                    end
                end
                map:set(walls, 1, 0, wall)
                map:set(walls, 2, 1, wall)
                map:set(walls, 2, 1, nil)

                function fails(f)
                    local ok, err = pcall(f)
                    return if ok then nil else tostring(err)
                end
                outside = fails(function() map:set(ground, 3, 0, grass) end)
                no_tile = fails(function() map:set(ground, 0, 0, 7) end)
                no_layer = fails(function() map:get(2, 0, 0) end)

                only_ground = false
                function draw()
                    wg.graphics.clear('#000000')
                    wg.graphics.draw_tilemap(map, if only_ground then ground else nil)
                end",
            ),
        ],
    );
    write_png(&folder.join("white.png"), 1, 1, &[WHITE]);

    let mut simulation = simulation(&folder);
    let mut check = |expression: &str| simulation.eval::<bool>(expression);
    assert!(check(
        "map:get(walls, 1, 0) ~= nil and map:get(walls, 2, 1) == nil"
    ));
    assert!(check("map:is_solid(1, 0) and not map:is_solid(2, 1)"));
    assert!(check("map:is_solid(-1, 0) and not map:contains(-1, 0)"));
    assert_eq!(simulation.eval::<(u32, u32)>("map:size()"), (3, 2));
    assert_eq!(simulation.eval::<usize>("map:layer_count()"), 2);
    let bounds: (f32, f32, f32, f32) =
        simulation.eval("map:bounds().x, map:bounds().y, map:bounds().width, map:bounds().height");
    assert_eq!(bounds, (0.0, 0.0, 30.0, 20.0));
    assert_eq!(
        simulation.eval::<(i32, i32)>("map:world_to_tile(15, 19.5)"),
        (1, 1)
    );
    assert_eq!(
        simulation.eval::<(f32, f32)>("map:tile_to_world(1.5, 1)"),
        (15.0, 10.0)
    );
    for (name, message) in [
        ("outside", "tile (3, 0) is outside a 3x2 map"),
        ("no_tile", "the map's tileset has no tile 7"),
        ("no_layer", "there's no layer 2 in a map of 2 layers"),
    ] {
        let err: String = simulation.eval(name);
        assert!(err.contains(message), "{name}: {err}");
    }

    simulation.step();
    let image = simulation.screenshot().unwrap();
    assert_eq!(image.pixel(15, 5), BLUE, "the wall, over the ground");
    assert_eq!(image.pixel(25, 15), RED);
    simulation.exec("only_ground = true");
    simulation.step();
    let image = simulation.screenshot().unwrap();
    assert_eq!(image.pixel(15, 5), RED);
}

#[test]
fn grid_movers_walk_from_tile_to_tile() {
    let folder = game(
        "grid_movers",
        &[(
            "main.luau",
            "local wg = require('@wingine')
            local mover = wg.grid.new_mover(2, 2, 0.5)
            started = mover:step('right')
            column, row = mover:tile()
            mover:update(0.25)
            x, y = mover:position()
            moving = mover:is_moving()
            mover:update(0.25)
            arrived = not mover:is_moving()

            -- The blocked function sees where the mover would go, and may look at the mover.
            blocked_step = mover:step('up', function(c, r)
                checked = { c, r }
                local mc, mr = mover:tile()
                from = { mc, mr }
                return true
            end)
            facing = mover:facing()
            neighbor = { wg.grid.neighbor('left', 0, 0) }
            opposite = wg.grid.opposite('up')
            zero_step_time_fails = not pcall(function() wg.grid.new_mover(0, 0, 0) end)
            bad_frame_times_fail = not pcall(function() mover:update(0 / 0) end)
                and not pcall(function() mover:update(-0.1) end)

            -- There are no tiles past the edge of the numbers.
            past_the_edge_fails = not pcall(function() wg.grid.neighbor('right', 2147483647, 0) end)
            local edge = wg.grid.new_mover(2147483647, 0, 0.5)
            edge_step = edge:step('right', function() edge_asked = true return false end)
            edge_facing = edge:facing()",
        )],
    );
    let mut simulation = simulation(&folder);
    assert!(simulation.eval::<bool>("started"));
    assert_eq!(simulation.eval::<(i32, i32)>("column, row"), (3, 2));
    assert_eq!(simulation.eval::<(f32, f32)>("x, y"), (2.5, 2.0));
    assert!(simulation.eval::<bool>("moving and arrived"));
    assert!(!simulation.eval::<bool>("blocked_step"));
    assert_eq!(
        simulation.eval::<(i32, i32, i32, i32)>("checked[1], checked[2], from[1], from[2]"),
        (3, 1, 3, 2)
    );
    assert_eq!(simulation.eval::<String>("facing"), "up", "turned");
    assert_eq!(
        simulation.eval::<(i32, i32)>("neighbor[1], neighbor[2]"),
        (-1, 0)
    );
    assert_eq!(simulation.eval::<String>("opposite"), "down");
    assert!(simulation.eval::<bool>("zero_step_time_fails"));
    assert!(simulation.eval::<bool>("bad_frame_times_fail"));
    assert!(simulation.eval::<bool>("past_the_edge_fails"));
    assert!(simulation.eval::<bool>("not edge_step and edge_asked == nil"));
    assert_eq!(simulation.eval::<String>("edge_facing"), "right");
}

#[test]
fn tilemaps_too_big_to_hold_are_errors() {
    let folder = game(
        "huge_tilemaps",
        &[(
            "main.luau",
            "local wg = require('@wingine')
            local tileset = wg.tilemap.new_tileset(1, 1)
            local ok, err = pcall(function() wg.tilemap.new(tileset, 100000, 100000) end)
            too_big = tostring(err)
            -- One layer of this fits, but not two.
            local map = wg.tilemap.new(tileset, 4096, 2049)
            map:add_layer()
            ok, err = pcall(function() map:add_layer() end)
            second_layer = tostring(err)
            layers = map:layer_count()",
        )],
    );
    let mut simulation = simulation(&folder);
    let too_big: String = simulation.eval("too_big");
    assert!(too_big.contains("more than the 16777216"), "{too_big}");
    let second_layer: String = simulation.eval("second_layer");
    assert!(second_layer.contains("with 2 layers"), "{second_layer}");
    assert_eq!(simulation.eval::<usize>("layers"), 1);
}

#[test]
fn each_image_is_loaded_once() {
    let folder = game(
        "cached_images",
        &[(
            "main.luau",
            "local wg = require('@wingine')
            wg.graphics.load_sprite_sheet('sheet.png', 1, 1)
            function update()
                if reload then
                    reload = false
                    -- The same image, divided differently.
                    again = wg.graphics.load_sprite_sheet('sheet.png', 2, 1)
                end
            end",
        )],
    );
    let sheet = folder.join("sheet.png");
    write_png(&sheet, 2, 1, &[RED, BLUE]);
    let mut simulation = simulation(&folder);
    // Gone from disk, it loads all the same.
    fs::remove_file(&sheet).unwrap();
    simulation.exec("reload = true");
    simulation.step();
    assert!(simulation.game().error().is_none());
    assert_eq!(simulation.eval::<(u32, u32)>("again:size()"), (1, 1));
}

#[test]
fn text_layouts_reveal_their_glyphs() {
    let folder = game(
        "text_layouts",
        &[
            ("conf.luau", SMALL_WINDOW),
            (
                "main.luau",
                "local wg = require('@wingine')
                local font = wg.graphics.default_font()
                -- Just too narrow for the text on one line.
                max_width = font:measure('Hi there') - 1
                layout = font:layout('Hi there', max_width)
                lines = layout:line_count()
                glyphs = layout:glyph_count()
                width, height = layout:size()
                line_height = font:line_height()
                shown = 0

                function draw()
                    wg.graphics.clear('#000000')
                    wg.graphics.draw_text_layout(layout, 0, 0, '#ffffff', shown)
                end",
            ),
        ],
    );
    let mut simulation = simulation(&folder);
    assert_eq!(simulation.eval::<usize>("lines"), 2, "wrapped");
    assert_eq!(simulation.eval::<usize>("glyphs"), 7, "spaces don't count");
    let (width, height): (f32, f32) = simulation.eval("width, height");
    assert!(width <= simulation.eval::<f32>("max_width"));
    assert_eq!(height, 2.0 * simulation.eval::<f32>("line_height"));

    let lit = |simulation: &mut Simulation<LuauGame>| {
        simulation.step();
        let image = simulation.screenshot().unwrap();
        image.pixels().chunks(4).filter(|p| p[0] > 0).count()
    };
    assert_eq!(lit(&mut simulation), 0, "none shown");
    simulation.exec("shown = 1.9");
    let one = lit(&mut simulation);
    simulation.exec("shown = nil");
    let all = lit(&mut simulation);
    assert!(0 < one && one < all, "{one} of {all}");
}

#[test]
fn the_camera_stays_inside_its_bounds() {
    let folder = game(
        "camera_bounds",
        &[
            ("conf.luau", SMALL_WINDOW),
            (
                "main.luau",
                "local wg = require('@wingine')
                    function draw()
                    wg.graphics.clear('#000000')
                    -- Centered on the world's corner, the view would show half off the world.
                    wg.graphics.set_camera(0, 0, { x = 0, y = 0, width = 40, height = 40 })
                    wg.graphics.fill_rect(0, 0, 2, 2, '#ff0000')
                end",
            ),
        ],
    );
    let mut simulation = simulation(&folder);
    simulation.step();
    let image = simulation.screenshot().unwrap();
    assert_eq!(image.pixel(1, 1), RED);
    assert_eq!(image.pixel(11, 11), BLACK);
}

#[test]
fn outlines_lines_and_circles_draw_where_they_are_given() {
    let folder = game(
        "shapes",
        &[
            ("conf.luau", SMALL_WINDOW),
            (
                "main.luau",
                "local wg = require('@wingine')
                    function draw()
                    wg.graphics.clear('#000000')
                    wg.graphics.outline_rect(0, 0, 10, 10, '#ff0000')
                    wg.graphics.fill_circle(5, 5, 2, '#0000ff')
                    wg.graphics.outline_rect(12, 0, 8, 8, '#ff0000', 2)
                    wg.graphics.outline_circle(16, 4, 2, '#0000ff')
                    wg.graphics.draw_line(0, 12.5, 20, 12.5, '#0000ff')
                    wg.graphics.draw_line(0, 16, 20, 16, '#ff0000', 2)
                end",
            ),
        ],
    );
    let mut simulation = simulation(&folder);
    simulation.step();
    let image = simulation.screenshot().unwrap();
    // A thin outline, with a circle inside it.
    assert_eq!(image.pixel(0, 0), RED);
    assert_eq!(image.pixel(9, 9), RED);
    assert_eq!(image.pixel(1, 1), BLACK);
    assert_eq!(image.pixel(4, 4), BLUE);
    assert_eq!(image.pixel(3, 5), BLUE);
    assert_eq!(image.pixel(2, 5), BLACK);
    // A thick outline, with a ring inside it.
    assert_eq!(image.pixel(13, 1), RED);
    assert_eq!(image.pixel(14, 3), BLUE);
    assert_eq!(image.pixel(15, 3), BLACK);
    // A thin line along the middles of row 12, and a thick one over rows 15 and 16.
    assert_eq!(image.pixel(10, 11), BLACK);
    assert_eq!(image.pixel(10, 12), BLUE);
    assert_eq!(image.pixel(10, 13), BLACK);
    assert_eq!(image.pixel(3, 14), BLACK);
    assert_eq!(image.pixel(3, 15), RED);
    assert_eq!(image.pixel(3, 16), RED);
    assert_eq!(image.pixel(3, 17), BLACK);
}

#[test]
fn the_camera_zooms_about_the_middle_of_the_view() {
    let folder = game(
        "camera_zoom",
        &[
            ("conf.luau", SMALL_WINDOW),
            (
                "main.luau",
                "local wg = require('@wingine')
                zoom = 2
                function draw()
                    wg.graphics.clear('#000000')
                    wg.graphics.set_camera(10, 10, nil, zoom)
                    wg.graphics.fill_rect(10, 10, 2, 2, '#ff0000')
                end",
            ),
        ],
    );
    let mut simulation = simulation(&folder);
    simulation.step();
    let image = simulation.screenshot().unwrap();
    // From the middle, (10, 10), twice the size.
    assert_eq!(image.pixel(10, 10), RED);
    assert_eq!(image.pixel(13, 13), RED);
    assert_eq!(image.pixel(14, 14), BLACK);
    assert_eq!(image.pixel(9, 9), BLACK);

    simulation.exec("zoom = 0.5");
    simulation.step();
    let image = simulation.screenshot().unwrap();
    assert_eq!(image.pixel(10, 10), RED);
    assert_eq!(image.pixel(11, 11), BLACK);

    for zoom in ["0", "-1", "0 / 0", "math.huge"] {
        let code =
            format!("local wg = require('@wingine') wg.graphics.set_camera(0, 0, nil, {zoom})");
        let err = simulation.try_exec(&code).unwrap_err().to_string();
        assert!(err.contains("zoom must be above 0"), "{zoom}: {err}");
    }
}

#[test]
fn blend_modes_last_until_the_frame_ends() {
    let folder = game(
        "blend_modes",
        &[
            ("conf.luau", SMALL_WINDOW),
            (
                "main.luau",
                "local wg = require('@wingine')
                blend = 'add'
                function draw()
                    wg.graphics.clear('#ff0000')
                    if blend then
                        wg.graphics.set_blend(blend)
                    end
                    wg.graphics.fill_rect(0, 0, 10, 20, '#0000ff')
                end",
            ),
        ],
    );
    let mut simulation = simulation(&folder);
    simulation.step();
    let image = simulation.screenshot().unwrap();
    assert_eq!(image.pixel(5, 5), [255, 0, 255, 255], "added");
    assert_eq!(image.pixel(15, 5), RED);

    simulation.exec("blend = 'multiply'");
    simulation.step();
    let image = simulation.screenshot().unwrap();
    assert_eq!(image.pixel(5, 5), BLACK, "red times blue");

    // The next frame blends normally again.
    simulation.exec("blend = nil");
    simulation.step();
    let image = simulation.screenshot().unwrap();
    assert_eq!(image.pixel(5, 5), BLUE);

    let err = simulation
        .try_exec("local wg = require('@wingine') wg.graphics.set_blend('alpha')")
        .unwrap_err()
        .to_string();
    assert!(
        err.contains(r#"expected "normal", "add", "multiply" or "screen""#),
        "{err}"
    );
    let err = simulation
        .try_exec("local wg = require('@wingine') wg.graphics.set_blend('add')")
        .unwrap_err()
        .to_string();
    assert!(err.contains("drawing only works in `draw`"), "{err}");
}

#[test]
fn games_make_particles_advance_and_draw_them() {
    let folder = game(
        "particles",
        &[
            ("conf.luau", SMALL_WINDOW),
            (
                "main.luau",
                "local wg = require('@wingine')
                    sparks = wg.graphics.new_particles({
                    rate = 0, speed = 0, lifetime = 1, scales = { 4 }, colors = { '#ff0000' },
                })
                sparks:set_position(10, 10)
                sparks:emit(3)
                function draw()
                    wg.graphics.clear('#000000')
                    wg.graphics.draw_particles(sparks)
                end",
            ),
        ],
    );
    let mut simulation = simulation(&folder);
    simulation.step();
    let image = simulation.screenshot().unwrap();
    // Squares 4 wide, centered on 10, 10.
    assert_eq!(image.pixel(8, 8), RED);
    assert_eq!(image.pixel(11, 11), RED);
    assert_eq!(image.pixel(12, 12), BLACK);
    assert_eq!(image.pixel(7, 7), BLACK);
    assert_eq!(
        simulation.eval::<(u32, bool, f32, f32)>(
            "sparks:count(), sparks:is_emitting(), sparks:position()"
        ),
        (3, true, 10.0, 10.0)
    );
    // Advanced past their lives, they're gone.
    simulation.exec("sparks:advance(2)");
    assert_eq!(simulation.eval::<u32>("sparks:count()"), 0);
    // Thirty a second, for a second.
    simulation.exec("sparks:set_settings({ rate = 30 }) sparks:advance(1)");
    assert_eq!(
        simulation.eval::<(u32, f32, f32)>(
            "sparks:count(), sparks:settings().rate, sparks:settings().lifetime"
        ),
        (30, 30.0, 1.0)
    );
    simulation.exec("sparks:set_emitting(false) sparks:clear() sparks:advance(1)");
    assert_eq!(simulation.eval::<u32>("sparks:count()"), 0);

    for (code, expected) in [
        (
            "local wg = require('@wingine') wg.graphics.new_particles({ colour = '#ff0000' })",
            "a particle emitter has no field `colour`",
        ),
        (
            "local wg = require('@wingine') wg.graphics.new_particles({ lifetime = 0 })",
            "`lifetime` must be above 0",
        ),
        (
            "local wg = require('@wingine') wg.graphics.new_particles({ blend = 'alpha' })",
            r#"`blend` must be "normal", "add", "multiply" or "screen""#,
        ),
        (
            "sparks:set_settings({ scales = {} })",
            "`scales` must have at least one scale",
        ),
        ("sparks:advance(-1)", "dt must be a number of seconds"),
        (
            "local wg = require('@wingine') wg.graphics.draw_particles(sparks)",
            "drawing only works in `draw`",
        ),
    ] {
        let err = simulation.try_exec(code).unwrap_err().to_string();
        assert!(err.contains(expected), "{code}: {err}");
    }
}

/// A scene with a sprite in a blend mode of its own, and a fire of particles inside a node, rising
/// straight up from the middle of a pixel near the bottom.
const CAMP: &str = r##"return {
    format = 4,
    sheets = { colors = { path = "sheet.png", tile_width = 1, tile_height = 1 } },
    children = {
        {
            name = "glow", kind = "sprite", sheet = "colors", cell = { 0, 0 }, width = 20,
            height = 4, blend = "add",
        },
        {
            name = "camp", kind = "node", x = 10.5, y = 18,
            children = {
                {
                    name = "fire", kind = "particles", rate = 60, speed = 10,
                    direction = -1.5707964, spread = 0, lifetime = 0.5, scales = { 1 },
                    colors = { "#0000ff" },
                },
            },
        },
    },
}"##;

#[test]
fn scenes_blend_their_nodes_and_advance_their_particles() {
    let folder = game(
        "particle_nodes",
        &[
            ("conf.luau", SMALL_WINDOW),
            ("camp.scene.luau", CAMP),
            (
                "main.luau",
                "local wg = require('@wingine')
                camp = wg.scene.load('camp.scene.luau')
                fire = camp:find('camp/fire')
                glow = camp:find('glow')
                function update(dt)
                    camp:advance_particles(dt)
                end
                function draw()
                    wg.graphics.clear('#00ff00')
                    wg.graphics.draw_scene(camp)
                    -- The scene's blend modes stay in it.
                    wg.graphics.fill_rect(0, 0, 1, 1, '#ff000080')
                end",
            ),
        ],
    );
    write_png(&folder.join("sheet.png"), 1, 1, &[RED]);
    let mut simulation = simulation(&folder);
    simulation.run_frames(30);
    let image = simulation.screenshot().unwrap();
    // Red added to green.
    assert_eq!(image.pixel(15, 2), [255, 255, 0, 255]);
    // Normal blending again after the scene: half red over yellow, which adding wouldn't dim.
    let [red, green, ..] = image.pixel(0, 0);
    assert!(red == 255 && (120..250).contains(&green), "{red}, {green}");
    // Particles rise from 18 to 13, along the middles of column 10.
    assert_eq!(image.pixel(10, 17), BLUE);
    assert_eq!(image.pixel(10, 14), BLUE);
    assert_eq!(image.pixel(10, 11), [0, 255, 0, 255]);
    assert_eq!(image.pixel(11, 15), [0, 255, 0, 255]);
    let count = simulation.eval::<u32>("camp:particle_count()");
    assert!((28..=31).contains(&count), "{count}");
    assert_eq!(
        simulation.eval::<(String, String, bool)>("glow:blend(), fire:blend(), fire:is_emitting()"),
        ("add".into(), "normal".into(), true)
    );
    simulation.exec(
        "fire:set_emitting(false)
        glow:set_blend('multiply')
        fire:set_particle_settings({ colors = { '#ffffff' } })
        fire:set_blend('add')",
    );
    assert_eq!(
        simulation.eval::<(String, String)>(
            "fire:particle_settings().blend, fire:particle_settings().colors[1]"
        ),
        ("add".into(), "#ffffffff".into())
    );
    simulation.run_frames(31);
    assert_eq!(simulation.eval::<u32>("camp:particle_count()"), 0);
    simulation.exec("fire:emit(5)");
    assert_eq!(simulation.eval::<u32>("camp:particle_count()"), 5);
    simulation.exec("camp:clear_particles()");
    assert_eq!(simulation.eval::<u32>("fire:particle_count()"), 0);

    for (code, expected) in [
        ("glow:emit(1)", "which has no particles"),
        ("glow:set_emitting(true)", "which has no particles"),
        ("camp:set_blend('add')", "which has no blend mode"),
        (
            "fire:set_particle_settings({ rate = -1 })",
            "`rate` must be 0 or more",
        ),
        (
            "camp:advance_particles(-1)",
            "dt must be a number of seconds",
        ),
    ] {
        let err = simulation.try_exec(code).unwrap_err().to_string();
        assert!(err.contains(expected), "{code}: {err}");
    }
}

#[test]
fn games_that_fail_to_load_are_errors() {
    let config = wingine::WindowConfig::default();
    let missing = game("no_main", &[]);
    let result = Simulation::new(&config, |ctx| LuauGame::load(ctx, &missing));
    assert!(matches!(result, Err(Error::ReadFile { .. })));

    let failing = game(
        "failing_main",
        &[(
            "main.luau",
            "local wg = require('@wingine') wg.audio.load('nope.wav')",
        )],
    );
    let result = Simulation::new(&config, |ctx| LuauGame::load(ctx, &failing));
    let err = result.err().expect("loading fails").to_string();
    assert!(err.contains("nope.wav"), "{err}");
}

/// A view of the middle of the world, 2 units across, looking along -z without perspective or
/// shading, for 3D tests on the 20x20 canvas of `SMALL_WINDOW`.
const FLAT_VIEW: &str = "view = {
    camera = { position = vector.create(0, 0, 5), target = vector.zero, height = 2 },
    lighting = { color = '#000000', ambient = '#ffffff' },
}";

#[test]
fn luau_games_draw_meshes_and_billboards_in_3d_views() {
    let folder = game(
        "meshes",
        &[
            ("conf.luau", SMALL_WINDOW),
            (
                "main.luau",
                &format!(
                    "local wg = require('@wingine')
                    {FLAT_VIEW}
                    cube = wg.graphics.new_cube(1)
                    hero = wg.graphics.load_sprite_sheet('tiles.png', 16, 16):sprite(27, 0)
                    seen = {{}}
                    function update()
                        table.insert(seen, wg.graphics.frame_stats())
                    end
                    function draw()
                        wg.graphics.begin_3d(view)
                        -- Half the view across: the middle 10 pixels.
                        wg.graphics.draw_mesh(cube, vector.zero, {{ tint = '#ff0000' }})
                        -- A quarter of it across, nearer the camera, its bottom at the middle.
                        wg.graphics.draw_billboard(hero, vector.create(-0.75, 0, 1), '#00ff00', 0.5)
                        -- Over the view, across the cube.
                        wg.graphics.fill_rect(0, 12, 20, 2, '#0000ff')
                    end"
                ),
            ),
        ],
    );
    fs::copy(
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/examples/kenney_1-bit-pack_transparent-packed.png"
        ),
        folder.join("tiles.png"),
    )
    .unwrap();
    let mut simulation = simulation(&folder);
    simulation.run_frames(2);
    assert_eq!(simulation.game().error().map(ToString::to_string), None);
    let stats = "seen[2].triangles, seen[2].draw_calls";
    // The cube's 12 and the billboard's 2; the two meshes, then the rect.
    assert_eq!(simulation.eval::<(u32, u32)>(stats), (14, 3));

    let frame = simulation.screenshot().unwrap();
    assert_eq!(frame.pixel(10, 7), [255, 0, 0, 255], "the cube");
    assert_eq!(frame.pixel(17, 7), [0, 0, 0, 255], "beside it");
    assert_eq!(
        frame.pixel(10, 13),
        [0, 0, 255, 255],
        "the rect over the view"
    );
    // The hero's sprite is mostly transparent, so the canvas shows through it, apart from its
    // green pixels, all left of the cube, above the middle.
    let green = (0..20)
        .flat_map(|x| (0..20).map(move |y| (x, y)))
        .filter(|&(x, y)| {
            let [r, g, b, _] = frame.pixel(x, y);
            g > 128 && r < 32 && b < 32
        })
        .collect::<Vec<_>>();
    assert!(!green.is_empty());
    assert!(green.iter().all(|&(x, y)| x < 5 && y < 10), "{green:?}");
}

#[test]
fn luau_games_draw_text_standing_in_3d_views() {
    let folder = game(
        "text_3d",
        &[
            ("conf.luau", "return { width = 200, height = 100 }"),
            (
                "main.luau",
                "local wg = require('@wingine')
                -- 4 units tall, so 25 pixels a unit, the origin in the middle, without shading.
                view = {
                    camera = { position = vector.create(0, 0, 5), target = vector.zero, height = 4 },
                    lighting = { color = '#000000', ambient = '#ffffff' },
                }
                font = wg.graphics.default_font()
                cube = wg.graphics.new_cube(0.5)
                seen = {}
                function update()
                    table.insert(seen, wg.graphics.frame_stats())
                end
                function draw()
                    wg.graphics.begin_3d(view)
                    -- Centred on the middle, its bottom a unit up: the top quarter.
                    wg.graphics.draw_text_3d(font, 'HI', vector.create(0, 1, 0), { color = '#ff0000' })
                    -- Its left end at the middle, below it, a cube in front of its middle.
                    wg.graphics.draw_text_3d(font, 'HI', vector.create(0, -1.5, 0), {
                        color = '#00ff00',
                        align = 'left',
                    })
                    wg.graphics.draw_mesh(cube, vector.create(0.6, -1, 2), { tint = '#0000ff' })
                end",
            ),
        ],
    );
    let mut simulation = simulation(&folder);
    simulation.run_frames(2);
    assert_eq!(simulation.game().error().map(ToString::to_string), None);
    // Two glyphs a sign, each a billboard of two triangles, and the cube's 12.
    assert_eq!(simulation.eval::<u32>("seen[2].triangles"), 4 * 2 + 12);

    let frame = simulation.screenshot().unwrap();
    let all = |wanted: fn([u8; 4]) -> bool| {
        (0..200)
            .flat_map(|x| (0..100).map(move |y| (x, y)))
            .filter(|&(x, y)| wanted(frame.pixel(x, y)))
            .collect::<Vec<(u32, u32)>>()
    };
    let span = |pixels: &[(u32, u32)]| {
        let xs = pixels.iter().map(|&(x, _)| x);
        let ys = pixels.iter().map(|&(_, y)| y);
        (
            xs.clone().min().unwrap(),
            xs.max().unwrap(),
            ys.clone().min().unwrap(),
            ys.max().unwrap(),
        )
    };
    let red = all(|[r, g, b, _]| r > 200 && g < 50 && b < 50);
    assert!(!red.is_empty(), "the red sign");
    let (left, right, top, bottom) = span(&red);
    // Within its line, a unit tall above y = 1: rows 0 to 25. Centred across the middle.
    assert!(top < 25 && bottom < 25, "{red:?}");
    assert!(left < 100 && right > 100, "{left} {right}");
    assert!(((left + right) as i32 - 200).abs() <= 4, "{left} {right}");

    let green = all(|[r, g, b, _]| g > 200 && r < 50 && b < 50);
    assert!(!green.is_empty(), "the green sign");
    let (left, _, top, bottom) = span(&green);
    // From the middle rightward, between y = -1.5 and -0.5: rows 62 to 88.
    assert!(left >= 99, "{left}");
    assert!(top >= 62 && bottom <= 88, "{top} {bottom}");
    // The cube is in front of it, and hides what's behind it.
    assert_eq!(
        frame.pixel(115, 75),
        [0, 0, 255, 255],
        "the cube over the sign"
    );
}

#[test]
fn text_in_3d_views_says_what_it_was_given_wrong() {
    for (test, call, said) in [
        (
            "text_3d_no_view",
            "wg.graphics.draw_text_3d(font, 'Hi', vector.zero)",
            "draw_text_3d draws in a 3D view",
        ),
        (
            "text_3d_align",
            "wg.graphics.begin_3d(view)
            wg.graphics.draw_text_3d(font, 'Hi', vector.zero, { align = 'middle' })",
            r#"not "middle""#,
        ),
        (
            "text_3d_height",
            "wg.graphics.begin_3d(view)
            wg.graphics.draw_text_3d(font, 'Hi', vector.zero, { height = 0 })",
            "above 0, not 0",
        ),
    ] {
        let main = format!(
            "local wg = require('@wingine')
            {FLAT_VIEW}
            font = wg.graphics.default_font()
            function draw()
                {call}
            end"
        );
        let folder = game(test, &[("conf.luau", SMALL_WINDOW), ("main.luau", &main)]);
        let mut simulation = simulation(&folder);
        simulation.run_frames(2);
        let err = stopped_with(&simulation);
        assert!(err.contains(said), "{test}: {err}");
    }
}

#[test]
fn meshes_draw_only_in_an_open_3d_view() {
    let draw = |test: &str, body: &str| {
        let main = format!(
            "local wg = require('@wingine')
            {FLAT_VIEW}
            cube = wg.graphics.new_cube(1)
            function draw()
                {body}
            end"
        );
        let mut simulation = simulation(&game(test, &[("main.luau", &main)]));
        simulation.run_frames(1);
        simulation.game().error().map(ToString::to_string)
    };
    let without = draw(
        "mesh_without_view",
        "local wg = require('@wingine') wg.graphics.draw_mesh(cube, vector.zero)",
    )
    .unwrap();
    assert!(
        without.contains("call graphics.begin_3d first"),
        "{without}"
    );
    let after_2d = draw(
        "mesh_after_2d",
        "local wg = require('@wingine')
        wg.graphics.begin_3d(view)
        wg.graphics.fill_rect(0, 0, 1, 1, '#ffffff')
        wg.graphics.draw_mesh(cube, vector.zero)",
    );
    assert!(after_2d.unwrap().contains("begin_3d"));
    let in_view = draw(
        "mesh_in_view",
        "local wg = require('@wingine')
        wg.graphics.begin_3d(view)
        wg.graphics.set_camera(5, 5)
        wg.graphics.draw_mesh(cube, vector.zero)
        wg.graphics.draw_mesh(cube, vector.zero, { yaw = 1, scale = vector.create(1, 2, 1) })",
    );
    assert_eq!(in_view, None);
}

#[test]
fn luau_games_make_meshes() {
    let folder = game(
        "making_meshes",
        &[(
            "main.luau",
            "local wg = require('@wingine')
                counts = {
                wg.graphics.new_cube(1):triangle_count(),
                wg.graphics.new_cuboid(1, 2, 3):triangle_count(),
                wg.graphics.new_plane(2, 2):triangle_count(),
                wg.graphics.new_sphere(1):triangle_count(),
                wg.graphics.new_sphere(1, 4, 2):triangle_count(),
                wg.graphics.new_mesh({
                    vertices = {
                        { position = vector.create(0, 0, 0) },
                        { position = vector.create(1, 0, 0), u = 1, color = '#ff0000' },
                        { position = vector.create(1, 0, -1), normal = vector.create(0, 1, 0) },
                    },
                    indices = { 1, 2, 3 },
                }):triangle_count(),
            }
            from_zero = pcall(wg.graphics.new_mesh, {
                vertices = { { position = vector.zero } },
                indices = { 0, 1, 1 },
            })
            _, too_few = pcall(wg.graphics.new_mesh, {
                vertices = { { position = vector.zero } },
                indices = { 1, 1 },
            })
            _, infinite = pcall(wg.graphics.new_cube, math.huge)
            _, negative = pcall(wg.graphics.new_cuboid, -1, 1, 1)
            _, flat = pcall(wg.graphics.new_plane, 2, 0)
            _, no_radius = pcall(wg.graphics.new_sphere, 0)
            -- Far more slices and rings than a sphere needs get the most it has, not a crash.
            most = wg.graphics.new_sphere(1, 4000000000, 4000000000):triangle_count()",
        )],
    );
    let mut simulation = simulation(&folder);
    assert_eq!(
        simulation.eval::<Vec<u32>>("counts"),
        [12, 12, 2, 16 * 2 * 6 + 16 * 2, 4 * 2, 1]
    );
    assert!(!simulation.eval::<bool>("from_zero"));
    let too_few: String = simulation.eval("tostring(too_few)");
    assert!(too_few.contains("2 indices"), "{too_few}");
    for name in ["infinite", "negative", "flat", "no_radius"] {
        let err: String = simulation.eval(&format!("tostring({name})"));
        assert!(err.contains("must be above 0 and finite"), "{name}: {err}");
    }
    // The poles' rings are a triangle a slice, and the rest two.
    let most = 512;
    assert_eq!(
        simulation.eval::<u32>("most"),
        most * 2 + most * (most - 2) * 2
    );
}

#[test]
fn cameras_place_points_on_the_canvas_and_rays_into_the_world() {
    let folder = game(
        "projecting",
        &[
            ("conf.luau", SMALL_WINDOW),
            (
                "main.luau",
                &format!(
                    "local wg = require('@wingine')
                    {FLAT_VIEW}
                    -- The middle, and the top-right corner of the view, which a rect moves.
                    middle = {{ wg.graphics.project(view, vector.zero) }}
                    corner = {{ wg.graphics.project({{ camera = view.camera, rect = {{ x = 4, y = 6, width = 10, height = 10 }} }}, vector.create(1, 1, 0)) }}
                    behind = {{ wg.graphics.project(view, vector.create(0, 0, 10)) }}
                    origin, direction = wg.graphics.ray(view, 15, 10)
                    _, both = pcall(wg.graphics.project, {{ camera = {{ position = vector.one, target = vector.zero, fov = 1, height = 2 }} }}, vector.zero)"
                ),
            ),
        ],
    );
    let mut simulation = simulation(&folder);
    assert_eq!(
        simulation.eval::<(f32, f32)>("middle[1], middle[2]"),
        (10.0, 10.0)
    );
    assert_eq!(
        simulation.eval::<(f32, f32)>("corner[1], corner[2]"),
        (14.0, 6.0)
    );
    assert_eq!(simulation.eval::<usize>("#behind"), 0);
    // Half way from the middle to the right edge, a unit to the right; without perspective, rays
    // all go the way the camera looks.
    let ray: (f32, f32, f32, f32) = simulation.eval("origin.x, origin.z, direction.x, direction.z");
    assert_eq!(ray, (0.5, 4.9, 0.0, -1.0));
    let both: String = simulation.eval("tostring(both)");
    assert!(both.contains("not both"), "{both}");
}

/// A white wall seen from the front, a unit 10 pixels with the world's origin in the middle, in a
/// view with no sun and no ambient light: lit only by a lamp in front of its left half, inside a
/// plain node.
const LAMPLIT: &str = r##"return {
    format = 4,
    children = {
        {
            name = "view", kind = "view3d", width = 0, height = 0, stretch = { 1, 1 },
            camera = { position = { 0, 0, 5 }, target = { 0, 0, 0 }, height = 2 },
            lighting = { color = "#000000", ambient = "#000000" },
            children = {
                { name = "wall", kind = "mesh", shape = "cuboid", z = -1, size = { 2, 2, 0.1 } },
                {
                    name = "post", kind = "node", x = -0.5,
                    children = { { name = "lamp", kind = "light", range = 2 } },
                },
            },
        },
    },
}"##;

#[test]
fn scene_lights_work_from_luau() {
    let folder = game(
        "scene_lights",
        &[
            ("conf.luau", SMALL_WINDOW),
            ("lamplit.scene.luau", LAMPLIT),
            (
                "main.luau",
                "local wg = require('@wingine')
                level = wg.scene.load('lamplit.scene.luau')
                view = level:find('view')
                lamp = view:find('post/lamp')
                function draw()
                    wg.graphics.clear('#000000')
                    wg.graphics.draw_scene(level)
                    stats = wg.graphics.frame_stats()
                end",
            ),
        ],
    );
    let mut simulation = simulation(&folder);
    simulation.step();
    assert_eq!(simulation.game().error().map(ToString::to_string), None);
    // In front of the lamp, 0.95 away of its 2, the wall is lit a little over half, and to the
    // right, farther off and turned from it, less.
    let lit = |simulation: &mut Simulation<LuauGame>| {
        simulation.step();
        let image = simulation.screenshot().unwrap();
        (image.pixel(5, 10), image.pixel(15, 10))
    };
    let (near, far) = lit(&mut simulation);
    assert!(
        (185..=200).contains(&near[0]) && near[0] == near[2],
        "{near:?}"
    );
    assert!(far[0] > 100 && far[0] < near[0] - 40, "{far:?}");
    simulation.step();
    assert_eq!(
        simulation.eval::<(u32, u32)>("stats.lights, stats.lights_left_out"),
        (1, 0)
    );

    assert_eq!(simulation.eval::<String>("lamp:kind()"), "light");
    assert_eq!(
        simulation.eval::<(String, f32, f32, bool, f32)>(
            "(function() local light = lamp:light() return string.format('%08x', light.color), \
             light.range, light.energy, light.cone == nil, light.edge end)()"
        ),
        ("ffffffff".into(), 2.0, 1.0, true, 0.0)
    );
    assert!(simulation.eval::<bool>("lamp:bounds_3d() == nil"));
    assert_eq!(
        simulation.eval::<f32>("lamp:world_position_3d().x"),
        -0.5,
        "it's where its node is"
    );

    // Recolored, the wall shows its color, and the settings left out stay as they were.
    simulation.exec("lamp:set_light({ color = '#ff0000' })");
    let (near, _) = lit(&mut simulation);
    assert!(near[0] > 185 && near[1] == 0 && near[2] == 0, "{near:?}");
    assert_eq!(simulation.eval::<f32>("lamp:light().range"), 2.0);
    assert!(simulation.eval::<bool>("lamp:light().bounds == nil"));

    // Kept to a box, in its parent's coordinates, it lights only the wall's left half; and
    // moved with its parent, the box goes with it. `false` takes the box away.
    simulation.exec("lamp:set_light({ color = '#ffffff', bounds = { -0.5, -2, -2, 0.5, 2, 2 } })");
    let (near, far) = lit(&mut simulation);
    assert!(near[0] > 185, "{near:?}");
    assert_eq!(far, BLACK);
    assert_eq!(
        simulation.eval::<Vec<f32>>("lamp:light().bounds"),
        [-0.5, -2.0, -2.0, 0.5, 2.0, 2.0]
    );
    simulation.exec("view:find('post'):set_position_3d(vector.create(0.5, 0, 0))");
    let (near, far) = lit(&mut simulation);
    assert_eq!(near, BLACK);
    assert!(far[0] > 185, "{far:?}");
    simulation.exec("lamp:set_light({ bounds = false })");
    let (near, _) = lit(&mut simulation);
    assert!(near[0] > 100, "{near:?}");
    assert!(simulation.eval::<bool>("lamp:light().bounds == nil"));
    simulation.exec("view:find('post'):set_position_3d(vector.create(-0.5, 0, 0))");

    // With a cone it shines along its node's `+z`, away from the wall, until it's turned round:
    // then on what's within its cone, with a hard rim.
    simulation.exec("lamp:set_light({ color = '#ffffff', cone = 0.3 })");
    assert_eq!(lit(&mut simulation), (BLACK, BLACK));
    simulation.exec("lamp:set_orientation(math.pi)");
    let (near, far) = lit(&mut simulation);
    assert!(near[0] > 185, "{near:?}");
    assert_eq!(far, BLACK);
    assert_eq!(simulation.eval::<f32>("lamp:light().cone"), 0.3);

    // Hidden, or inside a hidden node, it's out.
    simulation.exec("view:find('post'):set_visible(false)");
    assert_eq!(lit(&mut simulation), (BLACK, BLACK));
    simulation.step();
    assert_eq!(simulation.eval::<u32>("stats.lights"), 0);

    for (code, message) in [
        ("lamp:set_light({ range = 0 })", "`range` must be above 0"),
        (
            "lamp:set_light({ energy = -1 })",
            "`energy` can't be less than 0",
        ),
        (
            "lamp:set_light({ cone = 4 })",
            "`cone` is an angle above 0, up to pi",
        ),
        ("lamp:set_light({ edge = 2 })", "`edge` is from 0 to 1"),
        (
            "lamp:set_light({ bounds = { 1, 0, 0, 0, 1, 1 } })",
            "each less than the other every way",
        ),
        (
            "lamp:set_light({ bounds = { 0, 0, 0, 1, 1 } })",
            "six finite numbers",
        ),
        ("lamp:set_light({ bounds = 3 })", "six numbers"),
        ("view:find('wall'):light()", "light"),
        ("view:find('wall'):set_light({})", "light"),
        ("view:set_lighting({ lights = {} })", "its light nodes"),
    ] {
        let err: String = simulation.eval(&format!(
            "tostring(select(2, pcall(function() {code} end)))"
        ));
        assert!(err.contains(message), "{code}: {err}");
    }
    // A setting that failed changed nothing.
    assert_eq!(simulation.eval::<f32>("lamp:light().range"), 2.0);
}

#[test]
fn views_take_lights_from_luau() {
    let folder = game(
        "view_lights",
        &[
            ("conf.luau", SMALL_WINDOW),
            (
                "main.luau",
                "local wg = require('@wingine')
                wall = wg.graphics.new_cuboid(2, 2, 0.1)
                lights = { { position = vector.create(-0.5, 0, 0), range = 2 } }
                function draw()
                    wg.graphics.clear('#000000')
                    ok, problem = pcall(wg.graphics.begin_3d, {
                        camera = { position = vector.create(0, 0, 5), target = vector.zero, height = 2 },
                        lighting = { color = '#000000', ambient = '#000000', lights = lights },
                    })
                    if ok then
                        wg.graphics.draw_mesh(wall, vector.create(0, 0, -1))
                    end
                end",
            ),
        ],
    );
    let mut simulation = simulation(&folder);
    simulation.step();
    assert_eq!(simulation.game().error().map(ToString::to_string), None);
    let lit = |simulation: &mut Simulation<LuauGame>| {
        simulation.step();
        let image = simulation.screenshot().unwrap();
        (image.pixel(5, 10), image.pixel(15, 10))
    };
    let (near, far) = lit(&mut simulation);
    assert!((185..=200).contains(&near[0]), "{near:?}");
    assert!(far[0] > 100 && far[0] < near[0] - 40, "{far:?}");

    // A spot light shining at the wall's left half, and a blue one adding to it there.
    simulation.exec(
        "lights = {
            { position = vector.create(-0.5, 0, 0), direction = vector.create(0, 0, -1),
              cone = 0.3, range = 2, color = '#ff0000' },
            { position = vector.create(-0.5, 0, 0), range = 2, color = '#0000ff', energy = 0.5 },
        }",
    );
    let (near, far) = lit(&mut simulation);
    assert!(near[0] > 185 && near[1] == 0 && near[2] > 100, "{near:?}");
    assert!(far[0] == 0 && far[2] > 0, "{far:?}");

    // Kept to a box, in the world's coordinates: the wall's left half.
    simulation.exec(
        "lights = { { position = vector.create(-0.5, 0, 0), range = 2, bounds = { -1, -2, -2, 0, 2, 2 } } }",
    );
    let (near, far) = lit(&mut simulation);
    assert!(near[0] > 185, "{near:?}");
    assert_eq!(far, BLACK);

    for (light, message) in [
        (
            "{ position = vector.zero, bounds = { 1, 0, 0, 0, 1, 1 } }",
            "each less than the other every way",
        ),
        ("{ range = 2 }", "a light has a `position`"),
        (
            "{ position = vector.zero, cone = 0.5 }",
            "has a `direction`",
        ),
        (
            "{ position = vector.zero, range = -1 }",
            "`range` must be above 0",
        ),
        (
            "{ position = vector.zero, cone = 0.5, direction = vector.zero }",
            "direction",
        ),
        ("5", "Light"),
    ] {
        simulation.exec(&format!("lights = {{ {light} }}"));
        simulation.step();
        let err: String = simulation.eval("tostring(problem)");
        assert!(err.contains(message), "{light}: {err}");
    }
}

/// A white wall seen from the front, shown as it is, its front 5.95 units ahead of the camera, in
/// red fog from 4 units ahead to 8; and a lamp, a unit before it.
const FOGGY: &str = r##"return {
    format = 4,
    children = {
        {
            name = "view", kind = "view3d", width = 0, height = 0, stretch = { 1, 1 },
            camera = { position = { 0, 0, 5 }, target = { 0, 0, 0 }, height = 2 },
            lighting = { color = "#000000", ambient = "#ffffff" },
            fog = { color = "#ff0000", near = 4, far = 8 },
            children = {
                { name = "wall", kind = "mesh", shape = "cuboid", z = -1, size = { 2, 2, 0.1 } },
                { name = "lamp", kind = "light", range = 2 },
            },
        },
    },
}"##;

#[test]
fn scene_fog_works_from_luau() {
    let folder = game(
        "scene_fog",
        &[
            ("conf.luau", SMALL_WINDOW),
            ("foggy.scene.luau", FOGGY),
            (
                "main.luau",
                "local wg = require('@wingine')
                level = wg.scene.load('foggy.scene.luau')
                view = level:find('view')
                function draw()
                    wg.graphics.clear('#000000')
                    wg.graphics.draw_scene(level)
                    stats = wg.graphics.frame_stats()
                end",
            ),
        ],
    );
    let mut simulation = simulation(&folder);
    simulation.step();
    assert_eq!(simulation.game().error().map(ToString::to_string), None);
    // The wall's middle, and then how many lights lit the view.
    let shown = |simulation: &mut Simulation<LuauGame>| {
        simulation.step();
        let pixel = simulation.screenshot().unwrap().pixel(10, 10);
        simulation.step();
        (pixel, simulation.eval::<u32>("stats.lights"))
    };
    // Nearly half of the way through the fog, the wall is that much of the fog's red, in
    // linear light: its green and blue a little over half, which shows as 190.
    let (pixel, lights) = shown(&mut simulation);
    assert!(
        pixel[0] == 255 && (186..=194).contains(&pixel[1]) && pixel[1] == pixel[2],
        "{pixel:?}"
    );
    assert_eq!(lights, 1);
    assert_eq!(
        simulation.eval::<(String, f32, f32)>(
            "(function() local fog = view:fog() return string.format('%08x', fog.color), \
             fog.near, fog.far end)()"
        ),
        ("ff0000ff".into(), 4.0, 8.0)
    );

    // Fog that's whole before the wall leaves nothing of it, and the lamp, all of whose reach
    // is past it, isn't one of the view's lights.
    simulation.exec("view:set_fog({ color = '#0000ff', far = 2.5 })");
    assert_eq!(shown(&mut simulation), ([0, 0, 255, 255], 0));
    assert_eq!(simulation.eval::<f32>("view:fog().near"), 0.0);

    // Without fog, the wall shows as it is.
    simulation.exec("view:set_fog(nil)");
    assert_eq!(shown(&mut simulation), ([255, 255, 255, 255], 1));
    assert!(simulation.eval::<bool>("view:fog() == nil"));

    for (code, message) in [
        ("view:set_fog({ near = 2 })", "a fog has a `far`"),
        (
            "view:set_fog({ near = 2, far = 1 })",
            "a fog's far must be more than its near",
        ),
        (
            "view:set_fog({ near = -1, far = 1 })",
            "a fog's near can't be less than 0",
        ),
        ("view:set_fog(5)", "Fog"),
        ("view:find('wall'):fog()", "which has no fog"),
        ("view:find('wall'):set_fog(nil)", "which has no fog"),
    ] {
        let err: String = simulation.eval(&format!(
            "tostring(select(2, pcall(function() {code} end)))"
        ));
        assert!(err.contains(message), "{code}: {err}");
    }
    // A fog that failed changed nothing.
    assert!(simulation.eval::<bool>("view:fog() == nil"));
}

#[test]
fn views_take_fog_from_luau() {
    let folder = game(
        "view_fog",
        &[
            ("conf.luau", SMALL_WINDOW),
            (
                "main.luau",
                "local wg = require('@wingine')
                wall = wg.graphics.new_cuboid(8, 8, 0.1)
                fog = { color = '#ff0000', near = 5, far = 7 }
                -- A lamp far behind the wall, past the fog.
                lights = { { position = vector.create(0, 0, -20), range = 2 } }
                function draw()
                    wg.graphics.clear('#000000')
                    ok, problem = pcall(wg.graphics.begin_3d, {
                        camera = { position = vector.create(0, 0, 5), target = vector.zero },
                        lighting = { color = '#000000', ambient = '#ffffff', lights = lights },
                        fog = fog,
                    })
                    if ok then
                        wg.graphics.draw_mesh(wall, vector.create(0, 0, -1))
                    end
                    stats = wg.graphics.frame_stats()
                end",
            ),
        ],
    );
    let mut simulation = simulation(&folder);
    simulation.step();
    assert_eq!(simulation.game().error().map(ToString::to_string), None);
    // The wall's middle and its corner, and then how many lights lit the view.
    let shown = |simulation: &mut Simulation<LuauGame>| {
        simulation.step();
        let image = simulation.screenshot().unwrap();
        simulation.step();
        let lights = simulation.eval::<u32>("stats.lights");
        (image.pixel(10, 10), image.pixel(0, 0), lights)
    };
    // In perspective, fog is by how far a place is from the camera: the wall's middle is 5.95
    // away, nearly half of the way through the fog, and its corner 6.8, nearly all of it.
    let (middle, corner, lights) = shown(&mut simulation);
    assert!(
        middle[0] == 255 && (186..=196).contains(&middle[1]),
        "{middle:?}"
    );
    assert!(corner[0] == 255 && corner[1] < middle[1] - 60, "{corner:?}");
    assert_eq!(lights, 0);

    simulation.exec("fog = nil");
    let white = [255, 255, 255, 255];
    assert_eq!(shown(&mut simulation), (white, white, 1));

    for (fog, message) in [
        ("{ near = 1 }", "a fog has a `far`"),
        ("{ near = 2, far = 1 }", "more than its near"),
        ("5", "Fog"),
    ] {
        simulation.exec(&format!("fog = {fog}"));
        simulation.step();
        let err: String = simulation.eval("tostring(problem)");
        assert!(err.contains(message), "{fog}: {err}");
    }
}

/// A view looking level along `-z`, its sky blue overhead, red at the horizon and green
/// underfoot, from half a radian up and down; and a white wall ahead, 6 units off, in black fog
/// whole at 5.
const SKIED: &str = r##"return {
    format = 4,
    children = {
        {
            name = "view", kind = "view3d", width = 0, height = 0, stretch = { 1, 1 },
            camera = { position = { 0, 0, 0 }, target = { 0, 0, -1 } },
            lighting = { color = "#000000", ambient = "#ffffff" },
            fog = { near = 1, far = 5, color = "#000000" },
            sky = { zenith = "#0000ff", horizon = "#ff0000", ground = "#00ff00", band = 0.5 },
            children = {
                { name = "wall", kind = "mesh", shape = "cuboid", z = -6, size = { 4, 4, 0.1 } },
            },
        },
    },
}"##;

#[test]
fn scene_skies_work_from_luau() {
    let folder = game(
        "scene_sky",
        &[
            ("conf.luau", SMALL_WINDOW),
            ("skied.scene.luau", SKIED),
            (
                "main.luau",
                "local wg = require('@wingine')
                level = wg.scene.load('skied.scene.luau')
                view = level:find('view')
                wall = view:find('wall')
                function draw()
                    wg.graphics.clear('#ffffff')
                    wg.graphics.draw_scene(level)
                    stats = wg.graphics.frame_stats()
                end",
            ),
        ],
    );
    let mut simulation = simulation(&folder);
    simulation.step();
    assert_eq!(simulation.game().error().map(ToString::to_string), None);
    let shot = |simulation: &mut Simulation<LuauGame>| {
        simulation.step();
        simulation.screenshot().unwrap()
    };
    assert_eq!(
        simulation.eval::<(String, String, String, f32)>(
            "(function() local sky = view:sky() return string.format('%08x', sky.zenith), \
             string.format('%08x', sky.horizon), string.format('%08x', sky.ground), \
             sky.band end)()"
        ),
        ("0000ffff".into(), "ff0000ff".into(), "00ff00ff".into(), 0.5)
    );

    // Its top edge looks 0.4 of a radian up, most of the way to the zenith's blue; its bottom
    // edge as far down, most of the way to the ground's green; and between, the horizon's red,
    // where the wall in the fog is the very sky behind it.
    let frame = shot(&mut simulation);
    let [top, middle, bottom] = [0, 10, 19].map(|y| frame.pixel(0, y));
    assert!(top[2] > 200 && top[0] < 160 && top[1] == 0, "{top:?}");
    assert!(
        bottom[1] > 200 && bottom[0] < 160 && bottom[2] == 0,
        "{bottom:?}"
    );
    assert!(middle[0] > 240 && middle[2] == 0, "{middle:?}");
    let walled = frame.pixel(10, 10);
    simulation.exec("wall:set_visible(false)");
    let behind = shot(&mut simulation).pixel(10, 10);
    for channel in 0..3 {
        assert!(
            walled[channel].abs_diff(behind[channel]) <= 2,
            "{walled:?} {behind:?}"
        );
    }
    // The sky is a draw call of its own, and the view draws it with nothing in it.
    simulation.step();
    assert_eq!(simulation.eval::<u32>("stats.draw_calls"), 1);

    // One color every way, if it says only its horizon.
    simulation.exec("view:set_sky({ horizon = '#00ff00' })");
    let flat = shot(&mut simulation);
    for point in [[0, 0], [10, 10], [19, 19]] {
        assert_eq!(flat.pixel(point[0], point[1]), [0, 255, 0, 255]);
    }
    assert_eq!(simulation.eval::<f32>("view:sky().band"), FRAC_PI_2);

    // Without a sky, what the canvas was cleared to shows, and nothing is drawn.
    simulation.exec("view:set_sky(nil)");
    assert_eq!(shot(&mut simulation).pixel(0, 0), [255, 255, 255, 255]);
    assert!(simulation.eval::<bool>("view:sky() == nil"));
    simulation.step();
    assert_eq!(simulation.eval::<u32>("stats.draw_calls"), 0);

    for (code, message) in [
        ("view:set_sky({ band = 0 })", "a sky's band must be above 0"),
        ("view:set_sky({ horizon = 'sky blue' })", "sky blue"),
        ("view:set_sky(5)", "Sky"),
        ("wall:sky()", "which has no sky"),
        ("wall:set_sky(nil)", "which has no sky"),
    ] {
        let err: String = simulation.eval(&format!(
            "tostring(select(2, pcall(function() {code} end)))"
        ));
        assert!(err.contains(message), "{code}: {err}");
    }
    // A sky that failed changed nothing.
    assert!(simulation.eval::<bool>("view:sky() == nil"));
}

#[test]
fn views_take_skies_from_luau() {
    let folder = game(
        "view_sky",
        &[
            ("conf.luau", SMALL_WINDOW),
            (
                "main.luau",
                "local wg = require('@wingine')
                sky = { horizon = '#ff0000', zenith = '#0000ff' }
                function draw()
                    wg.graphics.clear('#ffffff')
                    ok, problem = pcall(wg.graphics.begin_3d, {
                        camera = { position = vector.zero, target = vector.create(0, 1, -1) },
                        sky = sky,
                    })
                end",
            ),
        ],
    );
    let mut simulation = simulation(&folder);
    simulation.step();
    assert_eq!(simulation.game().error().map(ToString::to_string), None);
    let shot = |simulation: &mut Simulation<LuauGame>| {
        simulation.step();
        simulation.screenshot().unwrap()
    };
    // Looking an eighth of a turn up, with a band of a quarter turn: bluer up the view, and
    // redder down it, with no ground in sight.
    let frame = shot(&mut simulation);
    let [top, bottom] = [frame.pixel(10, 0), frame.pixel(10, 19)];
    assert!(
        top[2] > bottom[2] && top[0] < bottom[0],
        "{top:?} {bottom:?}"
    );
    assert_eq!(top[1], 0);

    simulation.exec("sky = nil");
    assert_eq!(shot(&mut simulation).pixel(10, 10), [255, 255, 255, 255]);

    for (sky, message) in [
        ("{ band = -1 }", "a sky's band must be above 0"),
        ("5", "Sky"),
    ] {
        simulation.exec(&format!("sky = {sky}"));
        simulation.step();
        let err: String = simulation.eval("tostring(problem)");
        assert!(err.contains(message), "{sky}: {err}");
    }
}

/// The wall of `LAMPLIT`, lit by a lamp with shadows a unit before its middle, and between them,
/// to the left, a screen: twice as far from the lamp, the wall is in the screen's shadow from its
/// left edge to 0.6 left of its middle, and the screen itself shows from 0.7 left to 0.3.
const SHADED: &str = r##"return {
    format = 4,
    children = {
        {
            name = "view", kind = "view3d", width = 0, height = 0, stretch = { 1, 1 },
            camera = { position = { 0, 0, 5 }, target = { 0, 0, 0 }, height = 2 },
            lighting = { color = "#000000", ambient = "#000000" },
            children = {
                {
                    name = "wall", kind = "mesh", shape = "cuboid", z = -1, size = { 2, 2, 0.1 },
                    casts_shadow = false,
                },
                { name = "screen", kind = "mesh", shape = "cuboid", x = -0.5, size = { 0.4, 0.4, 0.02 } },
                { name = "lamp", kind = "light", z = 1, range = 6, shadows = true },
            },
        },
    },
}"##;

#[test]
fn scene_shadows_work_from_luau() {
    let folder = game(
        "scene_shadows",
        &[
            ("conf.luau", SMALL_WINDOW),
            ("shaded.scene.luau", SHADED),
            (
                "main.luau",
                "local wg = require('@wingine')
                level = wg.scene.load('shaded.scene.luau')
                view = level:find('view')
                lamp, screen, wall = view:find('lamp'), view:find('screen'), view:find('wall')
                function draw()
                    wg.graphics.clear('#000000')
                    wg.graphics.draw_scene(level)
                    stats = wg.graphics.frame_stats()
                end",
            ),
        ],
    );
    let mut simulation = simulation(&folder);
    simulation.step();
    assert_eq!(simulation.game().error().map(ToString::to_string), None);
    // The wall left of the screen, in its shadow, and right of its middle, in the light; then
    // the shadow maps the frame took.
    let shown = |simulation: &mut Simulation<LuauGame>| {
        simulation.step();
        let image = simulation.screenshot().unwrap();
        simulation.step();
        let maps = simulation.eval::<u32>("stats.shadow_maps");
        (image.pixel(1, 10), image.pixel(15, 10), maps)
    };
    let (shaded, lit, maps) = shown(&mut simulation);
    assert_eq!(shaded, BLACK);
    assert!(lit[0] > 100, "{lit:?}");
    assert_eq!(maps, 6, "a point light's");
    assert_eq!(simulation.eval::<u32>("stats.shadows_left_out"), 0);
    assert!(simulation.eval::<bool>("lamp:light().shadows"));
    assert_eq!(
        simulation.eval::<(bool, bool)>("screen:casts_shadow(), wall:casts_shadow()"),
        (true, false)
    );

    // A mesh told not to shades nothing.
    simulation.exec("screen:set_casts_shadow(false)");
    let (shaded, _, maps) = shown(&mut simulation);
    assert!(shaded[0] > 100, "{shaded:?}");
    assert_eq!(maps, 6);
    assert!(!simulation.eval::<bool>("screen:casts_shadow()"));
    simulation.exec("screen:set_casts_shadow(true)");

    // Nor does anything from a light without shadows, which takes no maps.
    simulation.exec("lamp:set_light({ shadows = false })");
    let (shaded, _, maps) = shown(&mut simulation);
    assert!(shaded[0] > 100, "{shaded:?}");
    assert_eq!(maps, 0);
    assert!(!simulation.eval::<bool>("lamp:light().shadows"));

    // A spot light's shadows are in one map.
    simulation.exec("lamp:set_light({ shadows = true, cone = 0.9 })");
    simulation.exec("lamp:set_orientation(math.pi)");
    let (shaded, lit, maps) = shown(&mut simulation);
    assert_eq!(shaded, BLACK);
    assert!(lit[0] > 100, "{lit:?}");
    assert_eq!(maps, 1);

    for code in ["lamp:casts_shadow()", "lamp:set_casts_shadow(true)"] {
        let err: String = simulation.eval(&format!(
            "tostring(select(2, pcall(function() {code} end)))"
        ));
        assert!(err.contains("which has no shadow"), "{code}: {err}");
    }
}

/// A dark view with a mesh that glows red, and room for meshes and billboards drawn after it.
const GLOWING: &str = r##"return {
    format = 4,
    children = {
        {
            name = "view", kind = "view3d", width = 0, height = 0, stretch = { 1, 1 },
            camera = { position = { 0, 0, 5 }, target = { 0, 0, 0 }, height = 2 },
            lighting = { color = "#000000", ambient = "#000000" },
            children = {
                {
                    name = "panel", kind = "mesh", shape = "cuboid", x = -0.5, size = { 0.8, 1.6, 0.1 },
                    tint = "#ff0000", glow = "#ffffff",
                },
                { name = "lamp", kind = "light", z = 1, energy = 0 },
            },
        },
    },
}"##;

#[test]
fn glow_works_from_luau() {
    let folder = game(
        "glow",
        &[
            ("conf.luau", SMALL_WINDOW),
            ("glowing.scene.luau", GLOWING),
            (
                "main.luau",
                "local wg = require('@wingine')
                level = wg.scene.load('glowing.scene.luau')
                view = level:find('view')
                panel, lamp = view:find('panel'), view:find('lamp')
                cube = wg.graphics.new_cuboid(0.8, 1.6, 0.1)
                options = { tint = '#0000ff', glow = '#ffffff' }
                function draw()
                    wg.graphics.clear('#000000')
                    wg.graphics.draw_scene(level)
                    wg.graphics.draw_mesh(cube, vector.create(0.5, 0, 0), options)
                end",
            ),
        ],
    );
    let mut simulation = simulation(&folder);
    simulation.step();
    assert_eq!(simulation.game().error().map(ToString::to_string), None);
    // The panel, left, and the cube drawn after the scene, right, in a view lit by nothing.
    let shown = |simulation: &mut Simulation<LuauGame>| {
        simulation.step();
        let image = simulation.screenshot().unwrap();
        let [width, height] = [image.width(), image.height()];
        let at = |x: u32| image.pixel(x, height / 2);
        (at(width / 4), at(width * 3 / 4))
    };
    let (panel, cube) = shown(&mut simulation);
    assert_eq!(panel, [255, 0, 0, 255]);
    assert_eq!(cube, [0, 0, 255, 255]);
    assert_eq!(simulation.eval::<u32>("panel:glow()"), 0xffffffff);

    // The blue tint and its glow remain intact when the mesh also gives off green.
    simulation.exec("options.emission = '#00ff00'");
    assert_eq!(shown(&mut simulation).1, [0, 255, 255, 255]);
    simulation.exec("options.emission = nil");

    // Glowing grey, a little; not glowing, nothing.
    simulation.exec("panel:set_glow('#808080')");
    simulation.exec("options.glow = nil");
    let (panel, cube) = shown(&mut simulation);
    assert!(panel[0] > 40 && panel[0] < 255, "{panel:?}");
    assert_eq!(cube, BLACK);
    // Black base color leaves only the green emission. Alpha still blends it over black.
    simulation
        .exec("options.emission = '#00ff00'; options.tint = '#00000080'; options.blend = 'normal'");
    let (_, [r, g, b, _]) = shown(&mut simulation);
    assert!(r == 0 && b == 0 && g > 80 && g < 250, "green channel {g}");
    simulation.exec("panel:set_glow('#000000')");
    let (panel, _) = shown(&mut simulation);
    assert_eq!(panel, BLACK);
    assert_eq!(simulation.eval::<u32>("panel:glow()"), 0x000000ff);

    for code in ["lamp:glow()", "lamp:set_glow('#ffffff')"] {
        let err: String = simulation.eval(&format!(
            "tostring(select(2, pcall(function() {code} end)))"
        ));
        assert!(err.contains("which has no glow"), "{code}: {err}");
    }
}

/// A view in full light, filled by the front of a wall 2 across, from `x = -1` to 1, which shows
/// a sprite half red, half blue, repeating every world unit.
const TILED: &str = r##"return {
    format = 4,
    sheets = { stripes = { path = "stripes.png", tile_width = 2, tile_height = 1 } },
    children = {
        {
            name = "view", kind = "view3d", width = 0, height = 0, stretch = { 1, 1 },
            camera = { position = { 0, 0, 5 }, target = { 0, 0, 0 }, height = 2 },
            lighting = { color = "#000000", ambient = "#ffffff" },
            children = {
                {
                    name = "wall", kind = "mesh", shape = "cuboid", size = { 2, 2, 0.1 },
                    sheet = "stripes", cell = { 0, 0 }, tile = 1,
                },
                { name = "lamp", kind = "light", z = 1, energy = 0 },
            },
        },
    },
}"##;

#[test]
fn tiling_works_from_luau() {
    let folder = game(
        "tiling",
        &[
            ("conf.luau", SMALL_WINDOW),
            ("tiled.scene.luau", TILED),
            (
                "main.luau",
                "local wg = require('@wingine')
                level = wg.scene.load('tiled.scene.luau')
                view = level:find('view')
                wall, lamp = view:find('wall'), view:find('lamp')
                stripes = wg.graphics.load_sprite_sheet('stripes.png', 2, 1):sprite(0, 0)
                wide = wg.graphics.new_cuboid(2, 2, 0.1)
                options = nil
                function draw()
                    wg.graphics.clear('#000000')
                    wg.graphics.draw_scene(level)
                    if options then
                        wg.graphics.begin_3d({
                            camera = { position = vector.create(0, 0, 5), target = vector.zero, height = 2 },
                            lighting = { color = '#000000', ambient = '#ffffff' },
                        })
                        wg.graphics.draw_mesh(wide, vector.create(0, 0, 0.5), options)
                    end
                end
                function attempt(tile)
                    local options = { sprite = stripes, tile = tile }
                    return select(2, pcall(wg.graphics.draw_mesh, wide, vector.zero, options))
                end",
            ),
        ],
    );
    write_png(&folder.join("stripes.png"), 2, 1, &[RED, BLUE]);
    let mut simulation = simulation(&folder);
    simulation.step();
    assert_eq!(simulation.game().error().map(ToString::to_string), None);
    // The wall's colors across its middle row, at x = -0.75, -0.25, 0.25 and 0.75.
    let shown = |simulation: &mut Simulation<LuauGame>| {
        simulation.step();
        let image = simulation.screenshot().unwrap();
        [2, 7, 12, 17].map(|x| image.pixel(x, 10))
    };
    // Repeating every world unit from the world's origin: red, then blue, twice across.
    assert_eq!(shown(&mut simulation), [RED, BLUE, RED, BLUE]);
    assert_eq!(simulation.eval::<Option<f32>>("wall:tiling()"), Some(1.0));

    // Every 2: its left half is the right half of one, blue, and its right the left of the next.
    simulation.exec("wall:set_tiling(2)");
    assert_eq!(shown(&mut simulation), [BLUE, BLUE, RED, RED]);
    assert_eq!(simulation.eval::<Option<f32>>("wall:tiling()"), Some(2.0));

    // Once across it, as its corners say, by `nil` or 0.
    for off in ["nil", "0"] {
        simulation.exec(&format!("wall:set_tiling({off})"));
        assert_eq!(shown(&mut simulation), [RED, RED, BLUE, BLUE], "{off}");
        assert_eq!(simulation.eval::<Option<f32>>("wall:tiling()"), None);
    }

    // `draw_mesh` tiles a mesh in front of it as the scene would, every world unit, and with 0
    // or none, shows it once across.
    simulation.exec("options = { sprite = stripes, tile = 1 }");
    assert_eq!(shown(&mut simulation), [RED, BLUE, RED, BLUE]);
    for off in ["0", "nil"] {
        simulation.exec(&format!("options.tile = {off}"));
        assert_eq!(shown(&mut simulation), [RED, RED, BLUE, BLUE], "{off}");
    }
    // Nor does a mesh drawn untiled after the scene's tiled one take its tiling.
    simulation.exec("wall:set_tiling(1)");
    assert_eq!(shown(&mut simulation), [RED, RED, BLUE, BLUE]);
    simulation.exec("options = nil");
    assert_eq!(shown(&mut simulation), [RED, BLUE, RED, BLUE]);

    for (tile, said) in [
        ("-1", "0 or more, not -1"),
        ("0/0", "0 or more, not NaN"),
        ("math.huge", "0 or more, not inf"),
    ] {
        let err: String = simulation.eval(&format!("tostring(attempt({tile}))"));
        assert!(err.contains(said), "{tile}: {err}");
        let err: String = simulation.eval(&format!(
            "tostring(select(2, pcall(function() wall:set_tiling({tile}) end)))"
        ));
        assert!(err.contains(said), "{tile}: {err}");
    }
    for code in ["lamp:tiling()", "lamp:set_tiling(2)"] {
        let err: String = simulation.eval(&format!(
            "tostring(select(2, pcall(function() {code} end)))"
        ));
        assert!(err.contains("which has no tiling"), "{code}: {err}");
    }
}

#[test]
fn meshes_blend_from_luau() {
    let folder = game(
        "blend",
        &[
            ("conf.luau", SMALL_WINDOW),
            (
                "main.luau",
                "local wg = require('@wingine')
                -- A plane stood up to face the camera: one layer, where a box, blended, would
                -- show its far side through its near one.
                pane = wg.graphics.new_plane(0.8, 1.6)
                -- White, half see-through.
                options = { tint = '#ffffff80', blend = 'normal', pitch = math.pi / 2 }
                view = {
                    camera = { position = vector.create(0, 0, 5), target = vector.zero, height = 2 },
                    lighting = { color = '#000000', ambient = '#ffffff' },
                }
                function draw()
                    wg.graphics.clear('#000000')
                    wg.graphics.begin_3d(view)
                    wg.graphics.draw_mesh(pane, vector.create(-0.5, 0, 0), options)
                    -- With no blend, the same tint is opaque, whatever was drawn before it.
                    local plain = { tint = '#ffffff80', pitch = math.pi / 2 }
                    wg.graphics.draw_mesh(pane, vector.create(0.5, 0, 0), plain)
                end",
            ),
        ],
    );
    let mut simulation = simulation(&folder);
    let shown = |simulation: &mut Simulation<LuauGame>| {
        simulation.step();
        assert_eq!(simulation.game().error().map(ToString::to_string), None);
        let image = simulation.screenshot().unwrap();
        let [width, height] = [image.width(), image.height()];
        let at = |x: u32| image.pixel(x, height / 2);
        (at(width / 4), at(width * 3 / 4))
    };
    // Blended over black, half of white's light is the grey sRGB shows it as.
    let white = [255; 4];
    let half = |[r, g, b, a]: [u8; 4]| r.abs_diff(188) <= 2 && r == g && g == b && a == 255;
    let (left, right) = shown(&mut simulation);
    assert!(half(left), "{left:?}");
    assert_eq!(right, white);
    // Added to black, it's the same light.
    simulation.exec("options.blend = 'add'");
    let (left, right) = shown(&mut simulation);
    assert!(half(left), "{left:?}");
    assert_eq!(right, white);
    // Multiplied into black, nothing.
    simulation.exec("options.blend = 'multiply'");
    assert_eq!(shown(&mut simulation), (BLACK, white));
    simulation.exec("options.blend = nil");
    assert_eq!(shown(&mut simulation), (white, white));

    simulation.exec("options.blend = 'alpha'");
    simulation.step();
    let err = stopped_with(&simulation);
    assert!(
        err.contains(r#"expected "normal", "add", "multiply" or "screen""#),
        "{err}"
    );
}

#[test]
fn views_take_shadows_from_luau() {
    let folder = game(
        "view_shadows",
        &[
            ("conf.luau", SMALL_WINDOW),
            (
                "main.luau",
                "local wg = require('@wingine')
                wall = wg.graphics.new_cuboid(2, 2, 0.1)
                screen = wg.graphics.new_cuboid(0.4, 0.4, 0.02)
                lamp = { position = vector.create(0, 0, 1), range = 6, shadows = true }
                options = nil
                function draw()
                    wg.graphics.clear('#000000')
                    wg.graphics.begin_3d({
                        camera = { position = vector.create(0, 0, 5), target = vector.zero, height = 2 },
                        lighting = { color = '#000000', ambient = '#000000', lights = { lamp } },
                    })
                    wg.graphics.draw_mesh(wall, vector.create(0, 0, -1))
                    wg.graphics.draw_mesh(screen, vector.create(-0.5, 0, 0), options)
                    stats = wg.graphics.frame_stats()
                end",
            ),
        ],
    );
    let mut simulation = simulation(&folder);
    simulation.step();
    assert_eq!(simulation.game().error().map(ToString::to_string), None);
    let shaded = |simulation: &mut Simulation<LuauGame>| {
        simulation.step();
        simulation.screenshot().unwrap().pixel(1, 10)
    };
    assert_eq!(shaded(&mut simulation), BLACK);
    simulation.step();
    assert_eq!(
        simulation.eval::<(u32, u32)>("stats.shadow_maps, stats.shadows_left_out"),
        (6, 0)
    );
    // Drawn as casting none, the screen leaves the wall lit, and so does a light without shadows.
    simulation.exec("options = { casts_shadow = false }");
    assert!(shaded(&mut simulation)[0] > 100);
    simulation.exec("options = { casts_shadow = true } lamp.shadows = false");
    assert!(shaded(&mut simulation)[0] > 100);
    simulation.exec("lamp.shadows = true");
    assert_eq!(shaded(&mut simulation), BLACK);

    // Five point lights with shadows want thirty maps of the view's twenty-four.
    simulation.exec(
        "local wg = require('@wingine')
        local draw_one = draw
        function draw()
            wg.graphics.clear('#000000')
            local lights = {}
            for x = -2, 2 do
                table.insert(lights, { position = vector.create(x / 4, 0, 1), range = 6, shadows = true })
            end
            wg.graphics.begin_3d({
                camera = { position = vector.create(0, 0, 5), target = vector.zero, height = 2 },
                lighting = { lights = lights },
            })
            wg.graphics.draw_mesh(wall, vector.create(0, 0, -1))
            stats = wg.graphics.frame_stats()
        end",
    );
    simulation.step();
    simulation.step();
    assert_eq!(
        simulation
            .eval::<(u32, u32, u32)>("stats.lights, stats.shadow_maps, stats.shadows_left_out"),
        (5, 24, 1)
    );
}

/// A floor seen from above, 10 pixels a world unit, and a slab a unit over it to the left, under
/// a sun shining down and to the right: the slab's shadow is on the floor in the middle.
#[test]
fn views_take_a_suns_shadows_from_luau() {
    let folder = game(
        "view_sun_shadows",
        &[
            ("conf.luau", SMALL_WINDOW),
            (
                "main.luau",
                "local wg = require('@wingine')
                floor = wg.graphics.new_cuboid(6, 0.1, 6)
                slab = wg.graphics.new_cuboid(1, 0.1, 1)
                shadows = { reach = 5 }
                options = nil
                function draw()
                    wg.graphics.clear('#000000')
                    wg.graphics.begin_3d({
                        camera = { position = vector.create(0, 5, 0), target = vector.zero, height = 2 },
                        lighting = {
                            direction = vector.create(1, -1, 0),
                            color = '#ffffff',
                            ambient = '#000000',
                            shadows = shadows,
                        },
                    })
                    wg.graphics.draw_mesh(floor, vector.create(0, -0.05, 0))
                    wg.graphics.draw_mesh(slab, vector.create(-1, 1, 0), options)
                    stats = wg.graphics.frame_stats()
                end",
            ),
        ],
    );
    let mut simulation = simulation(&folder);
    simulation.step();
    assert_eq!(simulation.game().error().map(ToString::to_string), None);
    // The floor in the middle, under the slab's shadow, and right of it, in the sun; then the
    // shadow maps the frame took.
    let shown = |simulation: &mut Simulation<LuauGame>| {
        simulation.step();
        let image = simulation.screenshot().unwrap();
        simulation.step();
        let maps = simulation.eval::<u32>("stats.shadow_maps");
        (image.pixel(10, 10), image.pixel(17, 10), maps)
    };
    let (shaded, lit, maps) = shown(&mut simulation);
    assert_eq!(shaded, BLACK);
    assert!(lit[0] > 200, "{lit:?}");
    assert_eq!(maps, 1, "the sun's");
    assert_eq!(simulation.eval::<u32>("stats.shadows_left_out"), 0);

    // A shadow that takes less of the sun's light leaves the rest.
    simulation.exec("shadows = { reach = 5, darkness = 0.5 }");
    let (shaded, sunlit, maps) = shown(&mut simulation);
    assert!(shaded[0] > 100 && shaded[0] < lit[0] - 20, "{shaded:?}");
    assert_eq!((sunlit, maps), (lit, 1));

    // Drawn as casting none, the slab leaves the floor lit, and so does a sun without shadows,
    // or one whose shadows don't reach it, which take no map or still take one.
    simulation.exec("shadows = { reach = 5 } options = { casts_shadow = false }");
    assert_eq!(shown(&mut simulation), (lit, lit, 1));
    simulation.exec("options = nil shadows = nil");
    assert_eq!(shown(&mut simulation), (lit, lit, 0));
    simulation.exec("shadows = { reach = 0.25 }");
    let (near, _, maps) = shown(&mut simulation);
    assert_eq!((near, maps), (BLACK, 1), "within a quarter of a unit");
    simulation.exec(
        "local wg = require('@wingine')
        function draw()
            wg.graphics.clear('#000000')
            wg.graphics.begin_3d({
                camera = { position = vector.create(0.6, 5, 0), target = vector.create(0.6, 0, 0), height = 2 },
                lighting = {
                    direction = vector.create(1, -1, 0),
                    color = '#ffffff',
                    ambient = '#000000',
                    shadows = shadows,
                },
            })
            wg.graphics.draw_mesh(floor, vector.create(0, -0.05, 0))
            wg.graphics.draw_mesh(slab, vector.create(-1, 1, 0))
        end",
    );
    // The camera looks 0.6 to the right, so the shadow's middle is 6 pixels left of the view's,
    // and past the shadows' reach.
    simulation.step();
    let image = simulation.screenshot().unwrap();
    assert_eq!(image.pixel(4, 10), lit, "past the reach");
    // The table this `draw` found as it loaded, which a new one wouldn't replace for it.
    simulation.exec("shadows.reach = 5");
    simulation.step();
    assert_eq!(simulation.screenshot().unwrap().pixel(4, 10), BLACK);

    // Shadows have a reach, above 0.
    simulation.exec("shadows.reach = nil");
    simulation.step();
    let err = stopped_with(&simulation);
    assert!(err.contains("`reach`"), "{err}");
}

/// A lamp 4 over a floor, shining straight down on a cone half a radian either way, 6 far, so
/// its shadow map sees 2.3 from under it on the floor; a sun whose shadows reach 5 from the
/// middle; and blocks a unit across. A shadow map draws the blocks that reach into what it takes
/// in, and the frame's stats count them.
#[test]
fn shadow_maps_draw_the_meshes_that_reach_into_them() {
    let folder = game(
        "shadow_meshes",
        &[
            ("conf.luau", SMALL_WINDOW),
            (
                "main.luau",
                "local wg = require('@wingine')
                floor = wg.graphics.new_cuboid(40, 0.1, 40)
                block = wg.graphics.new_cuboid(1, 1, 1)
                lamp = {
                    position = vector.create(0, 4, 0), direction = vector.create(0, -1, 0),
                    cone = 0.5, range = 6, shadows = true,
                }
                blocks = {}
                sun = nil
                away = false
                function draw()
                    wg.graphics.clear('#000000')
                    wg.graphics.begin_3d({
                        camera = if away
                            then { position = vector.create(0, 30, 100), target = vector.create(0, 30, 200), height = 40 }
                            else { position = vector.create(0, 30, 0), target = vector.zero, height = 40 },
                        sky = if away then { horizon = '#204080' } else nil,
                        lighting = {
                            direction = vector.create(1, -1, 0),
                            color = '#ffffff',
                            ambient = '#000000',
                            lights = { lamp },
                            shadows = sun,
                        },
                    })
                    wg.graphics.draw_mesh(floor, vector.create(0, -0.05, 0))
                    for _, at in blocks do
                        wg.graphics.draw_mesh(block, at)
                    end
                    stats = wg.graphics.frame_stats()
                end",
            ),
        ],
    );
    let mut simulation = simulation(&folder);
    simulation.set_render_every_frame(true);
    simulation.step();
    assert_eq!(simulation.game().error().map(ToString::to_string), None);
    // The shadow maps a frame took with one more block, and the meshes it drew into them.
    let mut blocks = String::new();
    let mut drawn = |simulation: &mut Simulation<LuauGame>, [x, y, z]: [f32; 3]| {
        blocks += &format!("vector.create({x}, {y}, {z}),");
        simulation.exec(&format!("blocks = {{ {blocks} }}"));
        simulation.step();
        let stats = simulation.context().frame_stats();
        (stats.shadow_maps, stats.shadow_meshes)
    };
    // The floor and a block under the lamp.
    assert_eq!(drawn(&mut simulation, [0.0, 0.5, 0.0]), (1, 2));
    assert_eq!(
        drawn(&mut simulation, [3.0, 0.5, 0.0]),
        (1, 2),
        "past its edge"
    );
    assert_eq!(
        drawn(&mut simulation, [2.5, 0.5, 0.0]),
        (1, 3),
        "astride it"
    );
    assert_eq!(drawn(&mut simulation, [0.0, 5.0, 0.0]), (1, 3), "behind it");
    assert_eq!(
        drawn(&mut simulation, [0.0, -3.0, 0.0]),
        (1, 3),
        "past its range"
    );

    // The sun's map takes in all six of those, the lamp's still its three.
    simulation.exec("sun = { reach = 5 }");
    assert_eq!(
        drawn(&mut simulation, [0.0, 0.5, 8.0]),
        (2, 9),
        "beside both"
    );
    // Over the camera, out of sight, far up the sunlight from the middle: it may shade it.
    assert_eq!(drawn(&mut simulation, [-40.0, 40.5, 0.0]), (2, 10));
    // Scripts read the frame before's.
    simulation.step();
    assert_eq!(
        simulation.eval::<(u32, u32)>("stats.shadow_maps, stats.shadow_meshes"),
        (2, 10)
    );
    assert_eq!(simulation.game().error().map(ToString::to_string), None);

    // Looking away, it shows only its sky, which nothing lights or shades: no lights, no maps,
    // and nothing drawn into them.
    simulation.exec("away = true");
    simulation.step();
    let stats = simulation.context().frame_stats();
    let counts = [stats.lights, stats.shadow_maps, stats.shadow_meshes];
    assert_eq!(counts, [0, 0, 0], "lights, maps and meshes in them");
    simulation.exec("away = false");
    simulation.step();

    // A frame that isn't rendered draws nothing into them.
    simulation.set_render_every_frame(false);
    simulation.step();
    let stats = simulation.context().frame_stats();
    assert_eq!((stats.shadow_maps, stats.shadow_meshes), (2, 0));
}

/// A 3D view filling the canvas, seen from the front through an orthographic camera 2 units high,
/// unlit, so a unit is 10 pixels with the world's origin in the middle: a red box to the left in
/// front of a blue wall, and a red billboard to the right, inside a plain node.
const STAGE: &str = r##"return {
    format = 2,
    sheets = { colors = { path = "sheet.png", tile_width = 1, tile_height = 1 } },
    children = {
        {
            name = "view", kind = "view3d", width = 0, height = 0, stretch = { 1, 1 },
            camera = { position = { 0, 0, 5 }, target = { 0, 0, 0 }, height = 2 },
            lighting = { color = "#000000", ambient = "#ffffff" },
            children = {
                { name = "wall", kind = "mesh", shape = "cuboid", z = -1, size = { 2, 2, 0.1 }, tint = "#0000ff" },
                { name = "box", kind = "mesh", shape = "cuboid", x = -0.5, z = 1, size = { 0.4, 0.4, 0.4 }, tint = "#ff0000" },
                {
                    name = "group", kind = "node", x = 0.5, z = 1,
                    children = {
                        { name = "hero", kind = "billboard", y = -0.2, sheet = "colors", cell = { 0, 0 }, width = 0.4, height = 0.4 },
                    },
                },
            },
        },
        { name = "label", kind = "rect", width = 1, height = 1, color = "#00000000" },
    },
}"##;

#[test]
fn scene_views_work_from_luau() {
    let folder = game(
        "scene_views",
        &[
            ("conf.luau", SMALL_WINDOW),
            ("stage.scene.luau", STAGE),
            (
                "main.luau",
                "local wg = require('@wingine')
                stage = wg.scene.load('stage.scene.luau')
                view = stage:find('view')
                box = view:find('box')
                hero = view:find('group/hero')
                function draw()
                    wg.graphics.clear('#000000')
                    wg.graphics.draw_scene(stage)
                end",
            ),
        ],
    );
    write_png(&folder.join("sheet.png"), 2, 1, &[RED, BLUE]);
    let mut simulation = simulation(&folder);
    simulation.step();
    assert_eq!(simulation.game().error().map(ToString::to_string), None);
    let image = simulation.screenshot().unwrap();
    assert_eq!(image.pixel(5, 10), RED, "the box");
    assert_eq!(image.pixel(15, 10), RED, "the hero");
    assert_eq!(image.pixel(10, 2), BLUE, "the wall");

    assert_eq!(
        simulation.eval::<(String, String, String)>("view:kind(), box:kind(), hero:kind()"),
        ("view3d".into(), "mesh".into(), "billboard".into())
    );
    assert_eq!(
        simulation.eval::<(f32, f32, f32)>(
            "box:position_3d().x, box:position_3d().y, box:position_3d().z"
        ),
        (-0.5, 0.0, 1.0)
    );
    assert_eq!(
        simulation.eval::<(f32, f32, f32)>(
            "hero:world_position_3d().x, hero:world_position_3d().y, hero:world_position_3d().z"
        ),
        (0.5, -0.2, 1.0)
    );
    let bounds: [f32; 6] = simulation.eval::<(f32, f32, f32, f32, f32, f32)>("(function() local low, high = box:bounds_3d() return low.x, low.y, low.z, high.x, high.y, high.z end)()",
    )
    .into();
    let expected = [-0.7, -0.2, 0.8, -0.3, 0.2, 1.2];
    assert!(
        bounds
            .iter()
            .zip(expected)
            .all(|(a, b)| (a - b).abs() < 1e-6),
        "{bounds:?}"
    );
    // Picked nearest first, and placed on the canvas.
    let mut picked = |x: f32, y: f32| {
        simulation.eval::<Vec<String>>(&format!(
            "(function() local names = {{}} for _, node in view:pick({x}, {y}) do \
                 table.insert(names, node:name()) end return names end)()"
        ))
    };
    assert_eq!(picked(5.0, 10.0), ["box", "wall"]);
    assert_eq!(picked(15.0, 10.0), ["hero", "wall"]);
    assert_eq!(picked(10.0, 2.0), ["wall"]);
    assert_eq!(
        simulation.eval::<(f32, f32)>("view:project(vector.create(-0.5, 0, 1))"),
        (5.0, 10.0)
    );
    assert_eq!(
        simulation.eval::<(f32, f32, String)>("view:camera().height, view:camera().target.z, string.format('%08x', view:lighting().ambient)"
        ),
        (2.0, 0.0, "ffffffff".into())
    );
    // Its sun casts no shadows until it's given some, which it then says.
    assert!(simulation.eval::<bool>("view:lighting().shadows == nil"));
    simulation.exec(
        "view:set_lighting({ color = '#000000', ambient = '#ffffff', shadows = { reach = 6 } })",
    );
    assert_eq!(
        simulation
            .eval::<(f32, f32)>("view:lighting().shadows.reach, view:lighting().shadows.darkness"),
        (6.0, 1.0)
    );
    // Its light stops at white until it has highlights, which then say how far past it.
    assert!(simulation.eval::<bool>("view:lighting().highlights == nil"));
    simulation.exec("view:set_lighting({ highlights = { most = 3 } })");
    assert_eq!(
        simulation
            .eval::<(f32, f32)>("view:lighting().highlights.most, view:lighting().highlights.knee"),
        (3.0, 0.8)
    );
    let mut refused = |highlights: &str| {
        simulation.eval::<String>(&format!(
            "tostring(select(2, pcall(view.set_lighting, view, {{ highlights = {highlights} }})))"
        ))
    };
    let said = refused("{ most = 0.5 }");
    assert!(said.contains("1 or more"), "{said}");
    let said = refused("{}");
    assert!(said.contains("`most`"), "{said}");
    simulation.exec(
        "view:set_lighting({ color = '#000000', ambient = '#ffffff', shadows = { reach = 6 } })",
    );

    // Moved, turned, stretched and recolored, as the next frame shows.
    simulation.exec(
        "box:set_position_3d(vector.create(0, 0.5, 1))
         box:set_orientation(0.25)
         box:set_scale_3d(0.5)
         hero:set_tint('#0000ff')
         hero:set_size(-0.4, 0.4)
         view:set_lighting({ ambient = '#808080', color = '#000000' })
         view:set_camera({ position = vector.create(0, 0, 5), target = vector.zero, height = 4 })",
    );
    assert_eq!(
        simulation.eval::<(f32, f32, f32)>("box:orientation()"),
        (0.25, 0.0, 0.0)
    );
    assert_eq!(
        simulation.eval::<(f32, f32)>("box:scale_3d().x, box:scale_3d().z"),
        (0.5, 0.5)
    );
    assert_eq!(simulation.eval::<(f32, f32)>("hero:size()"), (-0.4, 0.4));
    assert_eq!(simulation.eval::<f32>("view:camera().height"), 4.0);

    // What nodes in 3D views don't have, and what other nodes don't.
    let mut error = |code: &str| {
        simulation.eval::<String>(&format!(
            "tostring(select(2, pcall(function() return {code} end)))"
        ))
    };
    assert!(
        error("box:rotation()").contains("is placed in 3D, in a 3D view, so it has no rotation"),
        "{}",
        error("box:rotation()")
    );
    assert!(error("box:set_anchor(0, 0)").contains("has no anchor"));
    assert!(
        error("box:world_position()").contains("has no world position in the scene"),
        "{}",
        error("box:world_position()")
    );
    assert!(
        error("stage:find('label'):position_3d()")
            .contains("node `label` isn't in a 3D view, so it isn't placed in 3D")
    );
    assert!(error("box:camera()").contains("node `view/box` is a mesh node, which has no camera"));
    assert!(error("box:pick(1, 1)").contains("which has no nodes to pick"));
}

/// Copies the example props, `table.glb` and `crate.glb` and the crate's texture, into `models`
/// in `folder`.
#[cfg(feature = "models")]
fn copy_props(folder: &Path) {
    let models = folder.join("models");
    fs::create_dir_all(&models).unwrap();
    for file in ["table.glb", "crate.glb", "crate.png"] {
        let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/models");
        fs::copy(from.join(file), models.join(file)).unwrap();
    }
}

#[test]
#[cfg(feature = "models")]
fn luau_games_load_and_draw_models() {
    let folder = game(
        "models",
        &[
            ("conf.luau", SMALL_WINDOW),
            (
                "main.luau",
                &format!(
                    "local wg = require('@wingine')
                    {FLAT_VIEW}
                    desk = wg.graphics.load_model('models/table.glb')
                    box = wg.graphics.load_model('models/crate.glb')
                    low, high = desk:bounds()
                    _, missing = pcall(wg.graphics.load_model, 'models/none.glb')
                    local texture = wg.graphics.load_sprite_sheet('models/crate.png', 12, 12):sprite(0, 0)
                    _, with_sprite = pcall(wg.graphics.draw_model, box, vector.zero, {{ sprite = texture }})
                    _, with_tile = pcall(wg.graphics.draw_model, box, vector.zero, {{ tile = 2 }})
                    local glowing = {{ emission = '#ffffff' }}
                    _, with_emission = pcall(wg.graphics.draw_model, box, vector.zero, glowing)
                    _, part_with_emission = pcall(wg.graphics.draw_model_part, box:parts()[1], vector.zero, glowing)
                    seen = {{}}
                    function update()
                        table.insert(seen, wg.graphics.frame_stats())
                        if reload then
                            reload = false
                            again = wg.graphics.load_model('models/crate.glb')
                        end
                    end
                    function draw()
                        wg.graphics.begin_3d(view)
                        wg.graphics.draw_model(desk, vector.zero, {{ tint = '#ff0000' }})
                        wg.graphics.draw_model(box, vector.create(0, -1, -2), {{ yaw = 0.5, scale = 0.5 }})
                    end"
                ),
            ),
        ],
    );
    copy_props(&folder);
    let mut simulation = simulation(&folder);
    simulation.run_frames(2);
    assert_eq!(simulation.game().error().map(ToString::to_string), None);

    // A top and four legs, each a box.
    assert_eq!(simulation.eval::<u32>("desk:triangle_count()"), 60);
    // Its parts are each placed whole by a node, which a pose moves, though it has no skin.
    assert!(simulation.eval::<bool>("desk:new_pose() ~= nil and #desk:clips() == 0"));
    assert!(simulation.eval::<bool>("#desk:joints() == 0 and desk:parts()[1]:has_binding()"));
    let bounds: [f32; 6] = simulation
        .eval::<(f32, f32, f32, f32, f32, f32)>("low.x, low.y, low.z, high.x, high.y, high.z")
        .into();
    let expected = [-0.5, 0.0, -0.3, 0.5, 0.5, 0.3];
    assert!(
        bounds
            .iter()
            .zip(expected)
            .all(|(a, b)| (a - b).abs() < 1e-6),
        "{bounds:?}"
    );
    let stats = "seen[2].triangles, seen[2].draw_calls";
    // The table's top, its four legs, one mesh, in a draw call, and the crate.
    assert_eq!(simulation.eval::<(u32, u32)>(stats), (72, 3));
    let frame = simulation.screenshot().unwrap();
    // Seen from the front, the table's top is a row of pixels from 0.4 to 0.5 up, tinted red.
    let [r, g, b, _] = frame.pixel(10, 5);
    assert!(r > 100 && g < 20 && b < 20, "{:?}", [r, g, b]);

    let missing: String = simulation.eval("tostring(missing)");
    assert!(missing.contains("none.glb"), "{missing}");
    let with_sprite: String = simulation.eval("tostring(with_sprite)");
    assert!(with_sprite.contains("no sprite"), "{with_sprite}");
    // Nor a tile: parts show their textures as modelled.
    let with_tile: String = simulation.eval("tostring(with_tile)");
    assert!(with_tile.contains("no tile"), "{with_tile}");
    // Nor emission, which only `draw_mesh` adds: parts give off their materials'.
    for name in ["with_emission", "part_with_emission"] {
        let error: String = simulation.eval(&format!("tostring({name})"));
        assert!(error.contains("no emission"), "{name}: {error}");
    }

    // Gone from disk, it loads all the same.
    fs::remove_file(folder.join("models/crate.glb")).unwrap();
    simulation.exec("reload = true");
    simulation.step();
    assert!(simulation.game().error().is_none());
    assert_eq!(simulation.eval::<u32>("again:triangle_count()"), 12);
}

/// The reference is the Rust scene in screenshots::models_posed. Luau draws the right figure
/// part by part, including a hat from another file bound to the body's pose.
#[test]
#[cfg(feature = "models")]
fn luau_games_pose_and_dress_models() {
    let folder = game(
        "posed_models",
        &[
            (
                "conf.luau",
                "return { width = 192, height = 96, resolution = { width = 192, height = 96 } }",
            ),
            (
                "main.luau",
                "local g = require('@wingine').graphics
            local v = vector.create
            local body = g.load_model('scarecrow.glb')
            local hat = g.load_model('scarecrow_hat.glb')
            local parts, brim = body:parts(), hat:parts()[1]
            assert(brim:node() == 'Scarecrow hat' and brim:material() == 'Hat')
            assert(brim:has_binding() and #hat:joints() > 0 and not body:has_node('absent'))
            for _, joint in hat:joints() do assert(body:has_node(joint)) end
            assert(type(brim:color()) == 'number')
            local sway, droop = body:clip('Sway'), body:clip('Droop')
            assert(#body:clips() == 2 and body:clip('absent') == nil)
            assert(sway:name() == 'Sway' and sway:duration() >= 0.5)
            local moving, mixed, lowered = body:new_pose(), body:new_pose(), body:new_pose()
            assert(not pcall(function() moving:sample(sway, 0/0) end))
            assert(not pcall(function() mixed:mix(lowered, 2) end))
            moving:sample(sway, 0.5)
            moving:mix(moving, 0.25)
            mixed:sample(sway, 0.5)
            lowered:sample(droop, 0)
            mixed:mix(lowered, 0.5)
            local low, high = body:bounds(mixed)
            assert(low.x < high.x and low.y < high.y)
            local hatLow, hatHigh = hat:bounds(mixed)
            local center = (hatLow + hatHigh) / 2
            local above = v(center.x, hatHigh.y + 2, center.z)
            assert(brim:hit_posed(mixed, above, v(0,-1,0)) ~= nil)
            assert(brim:hit_posed(mixed, above + v(20,0,0), v(0,-1,0)) == nil)
            local floor = g.new_plane(9, 5)
            function draw()
                g.clear('#101018')
                g.begin_3d({
                    camera = { position = v(0, 2.4, 6), target = v(0, 0.9, 0), fov = 0.8 },
                    lighting = { direction = v(0.3, -1, 0.5), shadows = { reach = 6 } },
                })
                g.draw_mesh(floor, vector.zero, { tint = '#384858' })
                g.draw_model(body, v(-2, 0, 0))
                g.draw_model(body, vector.zero, { pose = moving })
                g.draw_model(hat, vector.zero, { pose = moving })
                for _, part in parts do
                    g.draw_model_part(part, v(2, 0, 0), { pose = mixed })
                end
                g.draw_model_part(brim, v(2, 0, 0), { pose = mixed, color = hat_color })
            end
            function reset_pose() moving:reset() end",
            ),
        ],
    );
    let models = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/models");
    for name in ["scarecrow.glb", "scarecrow_hat.glb"] {
        fs::copy(models.join(name), folder.join(name)).unwrap();
    }
    let mut simulation = simulation(&folder);
    simulation.step();
    let frame = simulation.screenshot().unwrap();
    assert_eq!(simulation.game().error().map(ToString::to_string), None);
    let reference = wingine::headless::Image::load_png(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/screenshots/models_posed.png"),
    )
    .unwrap();
    let diff = frame.compare(&reference, 2);
    if !diff.differs_by_at_most(16) {
        frame.save_png(folder.join("actual.png")).unwrap();
        panic!("Luau posed models differ from the Rust reference: {diff:?}");
    }
    simulation.exec("hat_color = '#ff00ff'");
    simulation.step();
    let dyed = simulation.screenshot().unwrap();
    assert!(!dyed.compare(&frame, 2).differs_by_at_most(16));
    simulation.exec("reset_pose()");
    simulation.step();
    let reset = simulation.screenshot().unwrap();
    assert!(!reset.compare(&dyed, 2).differs_by_at_most(16));
    assert_eq!(simulation.game().error().map(ToString::to_string), None);
}

/// A pose's nodes, found by name, placed in the model, turned and moved there, the docs'
/// example among them.
#[test]
#[cfg(feature = "models")]
fn luau_poses_place_turn_and_shift_nodes() {
    let folder = game(
        "bent_poses",
        &[(
            "main.luau",
            "local g = require('@wingine').graphics
            local v = vector.create
            local function near(a, b) return vector.magnitude(a - b) < 1e-4 end
            local body = g.load_model('scarecrow.glb')
            local sway = assert(body:clip('Sway'))
            local pose = assert(body:new_pose())
            assert(pose:placed('absent') == nil)
            local function fails(f, expected)
                local ok, err = pcall(f)
                assert(not ok and string.find(tostring(err), expected, 1, true), tostring(err))
            end
            fails(function() pose:turn('absent', v(0, 1, 0), 1) end, 'no node named `absent`')
            fails(function() pose:shift('absent', v(0, 1, 0)) end, 'no node named `absent`')
            fails(function() pose:turn('arm.L', vector.zero, 1) end, 'have a direction')
            fails(function() pose:turn('arm.L', v(0, 1, 0), 0/0) end, 'angle must be finite')
            fails(function() pose:shift('arm.L', v(1/0, 0, 0)) end, 'offset must be finite')

            -- Half a turn about the upright through the shoulder takes the elbow round it, and
            -- the forearm's axes with it.
            local shoulder = pose:placed('arm.L')
            local elbow, x, y, z = pose:placed('forearm.L')
            local function round(a) return v(-a.x, a.y, -a.z) end
            pose:turn('arm.L', v(0, 2, 0), math.pi)
            local turned, tx, ty, tz = pose:placed('forearm.L')
            assert(near(pose:placed('arm.L'), shoulder))
            assert(near(turned, shoulder + round(elbow - shoulder)))
            assert(near(tx, round(x)) and near(ty, round(y)) and near(tz, round(z)))
            -- Moving the shoulder moves the elbow as far.
            pose:shift('arm.L', v(0, 1, 0))
            assert(near(pose:placed('forearm.L'), turned + v(0, 1, 0)))
            pose:reset()
            assert(near(pose:placed('forearm.L'), elbow))

            -- The scarecrow above, swaying, with its chest lifted and its left forearm bent up
            -- about its own `x` axis.
            pose:sample(sway, 0.5)
            local swaying = pose:placed('forearm.L')
            pose:shift('chest', vector.create(0, 0.1, 0))
            local _, across = pose:placed('forearm.L')
            pose:turn('forearm.L', across, math.pi / 2)
            assert(near(pose:placed('forearm.L'), swaying + v(0, 0.1, 0)))
            checked = true",
        )],
    );
    let models = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/models");
    fs::copy(models.join("scarecrow.glb"), folder.join("scarecrow.glb")).unwrap();
    let mut simulation = simulation(&folder);
    simulation.step();
    assert_eq!(simulation.game().error().map(ToString::to_string), None);
    assert!(simulation.eval::<bool>("checked"));
}

/// A model's nodes as modelled, placed in the world as a draw places the model; a pose's copy;
/// a mix of one node and those in it; and placing by axes.
#[test]
#[cfg(feature = "models")]
fn luau_poses_copy_mix_in_part_and_place_in_the_world() {
    let folder = game(
        "placed_poses",
        &[(
            "main.luau",
            "local g = require('@wingine').graphics
            local v = vector.create
            local function near(a, b) return vector.magnitude(a - b) < 1e-4 end
            local function fails(f, expected)
                local ok, err = pcall(f)
                assert(not ok and string.find(tostring(err), expected, 1, true), tostring(err))
            end
            local body = g.load_model('scarecrow.glb')
            local sway = assert(body:clip('Sway'))
            local rest = assert(body:new_pose())

            -- As modelled, where a pose at rest has it.
            local at, x, y, z = body:node('forearm.L')
            local posed, px, py, pz = rest:placed('forearm.L')
            assert(near(at, posed) and near(x, px) and near(y, py) and near(z, pz))
            assert(body:node('absent') == nil)

            -- In the world, as draw_model places the model: scaled, turned, then moved.
            local function yawed(a) return v(a.z, a.y, -a.x) end
            local options = { yaw = math.pi / 2, scale = 2 }
            local placed, placed_x = body:node('forearm.L', v(1, 2, 3), options)
            assert(near(placed, v(1, 2, 3) + yawed(at) * 2))
            assert(near(placed_x, yawed(x) * 2))
            assert(near(body:node('forearm.L', v(1, 2, 3)), at + v(1, 2, 3)))
            assert(near(rest:placed('forearm.L', v(1, 2, 3), options), placed))
            -- Axes say the same as that yaw and scale.
            local axes = { v(0, 0, -2), v(0, 2, 0), v(2, 0, 0) }
            assert(near(body:node('forearm.L', v(1, 2, 3), { axes = axes }), placed))
            fails(function() body:node('arm.L', vector.zero, { axes = { v(1, 0, 0) } }) end,
                'three vectors')
            fails(function() body:node('arm.L', vector.zero, { axes = axes, yaw = 1 }) end,
                'not both')
            fails(function() body:node('arm.L', vector.zero, { axes = { 1, 2, 3 } }) end,
                'three vectors')

            -- A copy stays as the pose was.
            local pose = body:new_pose()
            pose:sample(sway, 0.5)
            local swaying = pose:placed('forearm.L')
            assert(not near(swaying, at))
            local copy = pose:copy()
            pose:reset()
            assert(near(copy:placed('forearm.L'), swaying))
            assert(near(pose:placed('forearm.L'), at))

            -- Mixed from the left arm down, the right stays as it was.
            local bent = body:new_pose()
            bent:turn('arm.L', v(0, 1, 0), 1)
            bent:turn('arm.R', v(0, 1, 0), 1)
            assert(not near((bent:placed('forearm.R')), (rest:placed('forearm.R'))))
            local mixed = body:new_pose()
            mixed:mix(bent, 1, 'arm.L')
            assert(near((mixed:placed('forearm.L')), (bent:placed('forearm.L'))))
            assert(near((mixed:placed('forearm.R')), (rest:placed('forearm.R'))))
            fails(function() mixed:mix(bent, 1, 'absent') end, 'no node named `absent`')
            checked = true",
        )],
    );
    let models = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/models");
    fs::copy(models.join("scarecrow.glb"), folder.join("scarecrow.glb")).unwrap();
    let mut simulation = simulation(&folder);
    simulation.step();
    assert_eq!(simulation.game().error().map(ToString::to_string), None);
    assert!(simulation.eval::<bool>("checked"));
}

#[test]
fn rays_hit_boxes_from_luau() {
    let folder = game(
        "hitting_boxes",
        &[(
            "main.luau",
            "local wg = require('@wingine')
            local from, ahead = vector.create(0, 0, 5), vector.create(0, 0, -1)
            low, high = wg.graphics.new_cuboid(2, 4, 2):bounds()
            hits = {
                wg.graphics.hit_box(from, ahead, low, high),
                -- The corners either way round.
                wg.graphics.hit_box(from, ahead, high, low),
                -- From inside.
                wg.graphics.hit_box(vector.zero, ahead, low, high),
                -- Twice as far, in lengths of a direction half as long.
                wg.graphics.hit_box(from, ahead / 2, low, high),
            }
            miss = wg.graphics.hit_box(vector.create(3, 0, 5), ahead, low, high)
            empty = { wg.graphics.new_mesh({ vertices = {}, indices = {} }):bounds() }",
        )],
    );
    let mut simulation = simulation(&folder);
    assert_eq!(
        simulation
            .eval::<(f32, f32, f32, f32, f32, f32)>("low.x, low.y, low.z, high.x, high.y, high.z"),
        (-1.0, -2.0, -1.0, 1.0, 2.0, 1.0)
    );
    assert_eq!(simulation.eval::<Vec<f32>>("hits"), [4.0, 4.0, 0.0, 8.0]);
    assert!(simulation.eval::<bool>("miss == nil"));
    assert_eq!(simulation.eval::<usize>("#empty"), 0);
}

/// Physics worlds of a scene's nodes.
#[cfg(feature = "physics")]
mod physics {
    use super::*;

    /// A yard fenced in 100 by 60, a wall from 10 to 20 across and 0 to 40 down, a cart scaled 2
    /// with a rider, and a walker.
    const YARD: &str = r##"return {
    format = 2,
    children = {
        { name = "fence", kind = "area", width = 100, height = 60 },
        { name = "wall", kind = "area", x = 10, width = 10, height = 40 },
        {
            name = "cart", kind = "node", x = 60, y = 20, scale_x = 2, scale_y = 2,
            children = { { name = "rider", kind = "node" } },
        },
        { name = "walker", kind = "node", x = 2, y = 10 },
    },
}"##;

    /// The yard, loaded as `yard`, with its fence's edges and its wall in `world`, and a 2 by 2
    /// box around a node's position, `BOX`.
    fn yard(test: &str) -> Simulation<LuauGame> {
        let main = "local wg = require('@wingine')
            yard = wg.scene.load('yard.scene.luau')
            walker = yard:find('walker')
            BOX = { x = -1, y = -1, width = 2, height = 2 }
            world = wg.physics.world()
            world:add(yard:find('fence'), { edges = true })
            world:add(yard:find('wall'))";
        let folder = game(test, &[("yard.scene.luau", YARD), ("main.luau", main)]);
        simulation(&folder)
    }

    fn near(actual: f32, expected: f32) -> bool {
        (actual - expected).abs() < 0.02
    }

    #[test]
    fn nodes_stop_at_colliders_and_slide_along_them() {
        let mut simulation = yard("physics_stop");
        // The walker's box's right edge, at 3, reaches the wall at 10.
        let (dx, dy): (f32, f32) = simulation.eval("world:move(walker, 20, 0, BOX)");
        assert!(near(dx, 7.0) && dy == 0.0, "{dx}, {dy}");
        assert_eq!(
            simulation.eval::<(f32, f32)>("walker:position()"),
            (2.0 + dx, 10.0)
        );

        // Down and into the wall, it slides down beside it.
        let (dx, dy): (f32, f32) = simulation.eval("world:move(walker, 5, 20, BOX)");
        assert!(near(dx, 0.0) && near(dy, 20.0), "{dx}, {dy}");

        // The fence keeps it in.
        simulation.exec("world:move(walker, -20, 0, BOX)");
        let (x, y): (f32, f32) = simulation.eval("walker:position()");
        assert!(near(x, 1.0) && near(y, 30.0), "{x}, {y}");
    }

    #[test]
    fn colliders_follow_their_nodes() {
        let mut simulation = yard("physics_follow");
        simulation.exec("yard:find('wall'):set_position(30, 0)");
        let (dx, _): (f32, f32) = simulation.eval("world:move(walker, 50, 0, BOX)");
        assert!(near(dx, 27.0), "stopped at the wall where it went: {dx}");

        // Once it's gone, nothing but the fence is in the way.
        simulation.exec("yard:find('wall'):remove()");
        simulation.exec("world:move(walker, 100, 0, BOX)");
        let (x, _): (f32, f32) = simulation.eval("walker:position()");
        assert!(near(x, 99.0), "stopped at the fence's far side: {x}");

        // Nor the fence, once the world has no collider of it.
        simulation.exec("world:remove(yard:find('fence'))");
        assert_eq!(
            simulation.eval::<(f32, f32)>("world:move(walker, 10, 0, BOX)"),
            (10.0, 0.0)
        );
    }

    #[test]
    fn colliders_are_passed_by_their_nodes_tags_as_by_a_list_of_them() {
        // Areas 4 across, scattered by a seed over 100 by 100, tagged by turns with nothing,
        // `a`, `b`, and both.
        let mut state: u64 = 5;
        let mut roll = move || {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (state >> 40) as f32 / (1u64 << 24) as f32
        };
        let mut areas = String::new();
        for i in 0..40 {
            let (x, y) = (roll() * 100.0, roll() * 100.0);
            let tags = [
                "",
                r#", tags = { "a" }"#,
                r#", tags = { "b" }"#,
                r#", tags = { "a", "b" }"#,
            ][i % 4];
            areas += &format!(
                r#"{{ name = "area{i}", kind = "area", x = {x}, y = {y}, width = 4, height = 4{tags} }},
                "#
            );
        }
        let scene = format!("return {{ format = 2, children = {{ {areas} }} }}");
        let main = "local wg = require('@wingine')
            field = wg.scene.load('field.scene.luau')
            world = wg.physics.world()
            for i = 0, 39 do
                world:add(field:find('area' .. i))
            end
            seed = 3
            function roll()
                seed = (seed * 1103515245 + 12345) % 2147483648
                return seed / 2147483648
            end
            function tagged(tags)
                local found = {}
                for _, tag in tags do
                    for _, node in field:tagged(tag) do
                        table.insert(found, node)
                    end
                end
                return found
            end
            function same(a, b)
                if a == nil or b == nil then
                    return a == b
                end
                return a.node == b.node and a.distance == b.distance and a.x == b.x and a.y == b.y
            end
            function listed(nodes)
                local found = {}
                for _, node in nodes do
                    table.insert(found, node:name())
                end
                return table.concat(found, ' ')
            end
            function check(rays)
                local differed, passed = 0, 0
                for _ = 1, rays do
                    local x, y = roll() * 100, roll() * 100
                    local turn = roll() * 2 * math.pi
                    local dx, dy = math.cos(turn), math.sin(turn)
                    for _, tags in { { 'a' }, { 'b' }, { 'a', 'b' } } do
                        local by_tag, by_list = { except_tagged = tags }, { except = tagged(tags) }
                        local hit = world:ray(x, y, dx, dy, by_tag)
                        differed += if same(hit, world:ray(x, y, dx, dy, by_list)) then 0 else 1
                        passed += if same(hit, world:ray(x, y, dx, dy)) then 0 else 1
                        local circle = listed(world:overlap_circle(x, y, 8, by_tag))
                        differed += if circle == listed(world:overlap_circle(x, y, 8, by_list)) then 0 else 1
                        local area = { x = x - 8, y = y - 8, width = 16, height = 16 }
                        local box = listed(world:overlap_box(area, by_tag))
                        differed += if box == listed(world:overlap_box(area, by_list)) then 0 else 1
                    end
                end
                return differed, passed
            end";
        let folder = game(
            "physics_tagged",
            &[("field.scene.luau", &scene), ("main.luau", main)],
        );
        let mut simulation = simulation(&folder);
        let (differed, passed): (u32, u32) = simulation.eval("check(40)");
        assert_eq!(differed, 0);
        assert!(passed > 0, "nothing was passed");
        // Reshaped, and one removed just before a tag is first named.
        simulation.exec(
            "field:find('area1'):set_size(12, 12)
            field:find('area2'):remove()",
        );
        simulation.exec("world:ray(0, 0, 1, 1, { except_tagged = { 'c' } })");
        let (differed, _): (u32, u32) = simulation.eval("check(40)");
        assert_eq!(differed, 0, "reshaped and removed");
    }

    #[test]
    fn adding_a_node_again_changes_how_solid_it_is() {
        let mut simulation = yard("physics_again");
        // Inside the wall, only its edges are in the way.
        simulation.exec(
            "world:add(yard:find('wall'), { edges = true })
            walker:set_position(15, 10)",
        );
        assert_eq!(
            simulation.eval::<(f32, f32)>("world:move(walker, 0, 5, BOX)"),
            (0.0, 5.0)
        );
        let (dx, _): (f32, f32) = simulation.eval("world:move(walker, 10, 0, BOX)");
        assert!(near(dx, 4.0), "stopped at the wall's right edge: {dx}");
    }

    #[test]
    fn a_solid_node_is_not_in_its_own_way() {
        let mut simulation = yard("physics_own_way");
        // A box inside the wall, which is solid, moves it as freely as anything.
        let moved: (f32, f32) = simulation
            .eval("world:move(yard:find('wall'), 0, 15, { x = 1, y = 1, width = 8, height = 8 })");
        assert_eq!(moved, (0.0, 15.0));
        // And it's solid where it's gone, from 15 to 55 down.
        simulation.exec("walker:set_position(2, 30)");
        let (_, dy): (f32, f32) = simulation.eval("world:move(walker, 10, 0, BOX)");
        assert_eq!(dy, 0.0);
        let (x, _): (f32, f32) = simulation.eval("walker:position()");
        assert!(near(x, 9.0), "stopped at the wall: {x}");
    }

    #[test]
    fn nodes_move_in_the_scene_however_their_parents_stretch_them() {
        let mut simulation = yard("physics_parents");
        assert_eq!(
            simulation.eval::<(f32, f32)>("world:move(yard:find('cart/rider'), 10, -4, BOX)"),
            (10.0, -4.0)
        );
        assert_eq!(
            simulation.eval::<(f32, f32)>("yard:find('cart/rider'):world_position()"),
            (70.0, 16.0)
        );
        assert_eq!(
            simulation.eval::<(f32, f32)>("yard:find('cart/rider'):position()"),
            (5.0, -2.0),
            "half as far in the cart, which doubles what's in it"
        );
    }

    #[test]
    fn a_world_is_of_one_scene() {
        let mut simulation = yard("physics_one_scene");
        let err = simulation
            .try_exec("local wg = require('@wingine') world:add(wg.scene.load('yard.scene.luau'):find('wall'))")
            .unwrap_err()
            .to_string();
        assert!(err.contains("another scene"), "{err}");
        let err = simulation
            .try_exec("world:move(walker, 1, 0, { x = 0, y = 0, width = 0, height = 2 })")
            .unwrap_err()
            .to_string();
        assert!(err.contains("wider and taller than 0"), "{err}");
        // Removing a node of another scene, or one with no collider, does nothing.
        simulation.exec(
            "local wg = require('@wingine')
            world:remove(wg.scene.load('yard.scene.luau'):find('wall'))
            world:remove(walker)",
        );
        let (dx, _): (f32, f32) = simulation.eval("world:move(walker, 20, 0, BOX)");
        assert!(near(dx, 7.0), "{dx}");
    }

    /// A lot fenced in 100 by 60, a wall from 10 to 20 across and 0 to 40 down, a post 4 across
    /// at 40, 20, a pad 20 across at 60, 10, and a walker 2 across at 2, 10.
    const LOT: &str = r##"return {
    format = 2,
    children = {
        { name = "fence", kind = "area", width = 100, height = 60 },
        { name = "wall", kind = "area", x = 10, width = 10, height = 40 },
        { name = "post", kind = "area", x = 40, y = 20, width = 4, height = 4 },
        { name = "pad", kind = "area", x = 60, y = 10, width = 20, height = 20 },
        { name = "walker", kind = "area", x = 2, y = 10, width = 2, height = 2 },
    },
}"##;

    /// The lot, loaded as `lot`, with its fence's edges, its wall, its post and its walker in
    /// `world`, in that order but for the pad, a sensor, added after the post, and `names`.
    fn lot(test: &str) -> Simulation<LuauGame> {
        let main = format!(
            "local wg = require('@wingine')
            lot = wg.scene.load('lot.scene.luau')
            walker = lot:find('walker')
            world = wg.physics.world()
            world:add(lot:find('fence'), {{ edges = true }})
            world:add(lot:find('wall'))
            world:add(lot:find('post'))
            world:add(lot:find('pad'), {{ sensor = true }})
            world:add(walker)
            {NAMES}"
        );
        let folder = game(test, &[("lot.scene.luau", LOT), ("main.luau", &main)]);
        simulation(&folder)
    }

    /// Where `ray`, a Luau expression for a 2D ray's hit, hit: its node's name, distance, point and
    /// normal; or `None` if it hit nothing.
    fn hit_2d(simulation: &mut Simulation<LuauGame>, ray: &str) -> Option<(String, f32, [f32; 4])> {
        let (name, distance, x, y, normal_x, normal_y): (Option<String>, f32, f32, f32, f32, f32) =
            simulation.eval(&format!(
                "(function()
                    local hit = {ray}
                    if hit == nil then
                        return nil, 0, 0, 0, 0, 0
                    end
                    return hit.node:name(), hit.distance, hit.x, hit.y, hit.normal_x, hit.normal_y
                end)()"
            ));
        name.map(|name| (name, distance, [x, y, normal_x, normal_y]))
    }

    fn near_4(actual: [f32; 4], expected: [f32; 4]) -> bool {
        actual
            .iter()
            .zip(expected)
            .all(|(&a, e)| (a - e).abs() < 1.0e-3)
    }

    #[test]
    fn rays_hit_colliders_where_they_are() {
        let mut simulation = lot("physics_rays");
        let (name, distance, at) = hit_2d(&mut simulation, "world:ray(5, 5, 1, 0)").unwrap();
        assert_eq!(name, "wall");
        assert!(
            near(distance, 5.0) && near_4(at, [10.0, 5.0, -1.0, 0.0]),
            "{distance}, {at:?}"
        );
        // In lengths of the direction.
        let (_, distance, _) = hit_2d(&mut simulation, "world:ray(5, 5, 2, 0)").unwrap();
        assert!(near(distance, 2.5), "{distance}");
        // Past the wall, through the pad, a sensor, to the fence, from inside it.
        let past = "world:ray(5, 15, 1, 0, { except = lot:find('wall') })";
        let (name, distance, at) = hit_2d(&mut simulation, past).unwrap();
        assert_eq!(name, "fence");
        assert!(
            near(distance, 95.0) && near_4(at, [100.0, 15.0, -1.0, 0.0]),
            "{at:?}"
        );
        let short = "world:ray(5, 5, 1, 0, { distance = 4 })";
        assert_eq!(hit_2d(&mut simulation, short), None);
        // From inside the walker, at once.
        let (name, distance, at) = hit_2d(&mut simulation, "world:ray(3, 11, 1, 0)").unwrap();
        assert_eq!(name, "walker");
        assert!(distance == 0.0 && at[2..] == [0.0; 2], "{distance}, {at:?}");
        let through = "world:ray(3, 11, 1, 0, { except = { walker, lot:find('wall') } })";
        assert_eq!(hit_2d(&mut simulation, through).unwrap().0, "fence");
        // Where scripts have put nodes since.
        simulation.exec("lot:find('wall'):set_position(30, 0)");
        let (_, distance, _) = hit_2d(&mut simulation, "world:ray(5, 5, 1, 0)").unwrap();
        assert!(near(distance, 25.0), "{distance}");
        // A world with no nodes hits nothing.
        assert_eq!(
            hit_2d(
                &mut simulation,
                "require('@wingine').physics.world():ray(0, 0, 1, 0)"
            ),
            None
        );
    }

    #[test]
    fn overlaps_find_the_nodes_whose_colliders_they_touch() {
        let mut simulation = lot("physics_overlaps");
        let names = |simulation: &mut Simulation<LuauGame>, overlap: &str| -> String {
            simulation.eval(&format!("names({overlap})"))
        };
        assert_eq!(
            names(&mut simulation, "world:overlap_circle(42, 17, 4)"),
            "post"
        );
        assert_eq!(
            names(&mut simulation, "world:overlap_circle(42, 17, 2)"),
            ""
        );
        // In the order they were added: the fence's corner, the wall and the walker.
        let corner = "world:overlap_circle(5, 5, 6";
        assert_eq!(
            names(&mut simulation, &format!("{corner})")),
            "fence wall walker"
        );
        let but = format!("{corner}, {{ except = {{ lot:find('fence'), walker }} }})");
        assert_eq!(names(&mut simulation, &but), "wall");
        // Boxes: the pad's, a sensor, doesn't count, and nor does the fence it's inside.
        let pad = "world:overlap_box({ x = 55, y = 5, width = 30, height = 30 })";
        assert_eq!(names(&mut simulation, pad), "");
        let across = "world:overlap_box({ x = 90, y = 5, width = 20, height = 10 })";
        assert_eq!(names(&mut simulation, across), "fence");
    }

    #[test]
    fn sensors_in_2d_say_what_is_in_them_and_stop_nothing() {
        let mut simulation = lot("physics_sensors");
        let inside = |simulation: &mut Simulation<LuauGame>| -> String {
            simulation.eval("names(world:inside(lot:find('pad')))")
        };
        assert_eq!(inside(&mut simulation), "");
        simulation.exec("walker:set_position(65, 15)");
        assert_eq!(inside(&mut simulation), "walker");
        // Nothing stops the walker moving into it.
        let walk = "world:move(walker, 25, 0, { x = 0, y = 0, width = 2, height = 2 })";
        simulation.exec("walker:set_position(50, 15)");
        let (dx, _): (f32, f32) = simulation.eval(walk);
        assert_eq!(dx, 25.0);
        assert_eq!(inside(&mut simulation), "walker");
        // Made solid, the pad stops it, and nothing's in it.
        simulation.exec(
            "world:add(lot:find('pad'))
            walker:set_position(50, 15)",
        );
        let (dx, _): (f32, f32) = simulation.eval(walk);
        assert!(near(dx, 7.99), "{dx}");
        let err = simulation
            .try_exec("world:inside(lot:find('pad'))")
            .unwrap_err()
            .to_string();
        assert!(err.contains("isn't a sensor"), "{err}");
    }

    #[test]
    fn queries_in_2d_say_what_is_wrong() {
        let mut simulation = lot("physics_query_errors");
        let error = |simulation: &mut Simulation<LuauGame>, code: &str| {
            simulation.try_exec(code).unwrap_err().to_string()
        };
        let err = error(&mut simulation, "world:ray(0, 0, 0, 0)");
        assert!(err.contains("can't be zero"), "{err}");
        let err = error(&mut simulation, "world:ray(0, 0, 1, 0, { distance = -1 })");
        assert!(err.contains("0 or more"), "{err}");
        let err = error(
            &mut simulation,
            "world:ray(0, 0, 1, 0, { except = 'wall' })",
        );
        assert!(err.contains("a node or a list of nodes"), "{err}");
        let err = error(&mut simulation, "world:overlap_circle(0, 0, 0)");
        assert!(err.contains("more than 0"), "{err}");
        let err = error(
            &mut simulation,
            "world:overlap_box({ x = 0, y = 0, width = 0, height = 2 })",
        );
        assert!(err.contains("wider and taller than 0"), "{err}");
        let err = error(&mut simulation, "world:inside(lot:find('wall'))");
        assert!(err.contains("isn't a sensor"), "{err}");
        let err = error(
            &mut simulation,
            "local wg = require('@wingine') world:inside(wg.scene.load('lot.scene.luau'):find('pad'))",
        );
        assert!(err.contains("isn't in the physics world"), "{err}");
        let err = error(
            &mut simulation,
            "world:add(lot:find('post'), { edges = true, sensor = true })",
        );
        assert!(err.contains("not both"), "{err}");
    }

    /// A building site seen from the side: a tile map 128 by 64 with a wall of stone down its left
    /// 16 and a floor whose top is at 48, and on a layer of its own, a stone from 112 to 128 across
    /// and 16 to 32 down; a crate 16 across standing at 40, 20; a ball 16 across around 64, 20; a
    /// lift 32 across, its top at 34, its middle at 96; a pebble in a group at 20; a stone in a
    /// turned node; a walker on the floor; and a plain node.
    const SITE: &str = r##"return {
    format = 3,
    children = {
        {
            name = "map", kind = "tilemap", tileset = "stone.tileset.luau", columns = 8, rows = 4,
            children = {
                {
                    name = "ground", kind = "tile_layer", legend = { X = "stone", ["."] = "sand" },
                    tiles = { "X.......", "X.......", "X.......", "XXXXXXXX" },
                },
                {
                    name = "moss", kind = "tile_layer", legend = { X = "stone" },
                    tiles = { "        ", "       X", "        ", "        " },
                },
            },
        },
        { name = "crate", kind = "area", x = 40, y = 20, width = 16, height = 16, pivot = { 8, 16 } },
        { name = "ball", kind = "area", x = 64, y = 20, width = 16, height = 16, pivot = { 8, 8 } },
        { name = "lift", kind = "area", x = 96, y = 34, width = 32, height = 4, pivot = { 16, 0 } },
        {
            name = "group", kind = "node", x = 20,
            children = {
                { name = "pebble", kind = "area", y = 10, width = 4, height = 4, pivot = { 2, 4 } },
            },
        },
        {
            name = "turned", kind = "node", rotation = 0.5,
            children = { { name = "stone", kind = "area", width = 4, height = 4 } },
        },
        { name = "walker", kind = "node", x = 24, y = 48 },
        { name = "label", kind = "node" },
    },
}"##;

    const STONE: &str = r##"return {
    format = 3,
    tile_width = 16,
    tile_height = 16,
    sheets = { tiles = { path = "stone.png", tile_width = 16, tile_height = 16 } },
    tiles = {
        stone = { sheet = "tiles", cell = { 0, 0 }, solid = true },
        sand = { sheet = "tiles", cell = { 0, 0 } },
    },
}"##;

    /// The site, loaded as `site`, its crate, ball, lift and walker as globals, and its map in
    /// `world`, whose gravity pulls down at 160, after which `setup` runs.
    fn site(test: &str, setup: &str) -> Simulation<LuauGame> {
        let main = format!(
            "local wg = require('@wingine')
            site = wg.scene.load('site.scene.luau')
            crate = site:find('crate')
            ball = site:find('ball')
            lift = site:find('lift')
            walker = site:find('walker')
            world = wg.physics.world({{ gravity = 160 }})
            world:add(site:find('map'))
            function run(frames)
                for _ = 1, frames do
                    world:step(1 / 60)
                end
            end
            {setup}"
        );
        let folder = game(
            test,
            &[
                ("site.scene.luau", SITE),
                ("stone.tileset.luau", STONE),
                ("main.luau", &main),
            ],
        );
        write_png(&folder.join("stone.png"), 16, 16, &[RED; 256]);
        simulation(&folder)
    }

    #[test]
    fn tilemaps_are_solid_where_their_tiles_are() {
        let mut simulation = site("physics_tiles", "");
        // The wall down the map's left, its floor, and the stone on its other layer.
        let (name, distance, at) = hit_2d(&mut simulation, "world:ray(60, 5, -1, 0)").unwrap();
        assert_eq!(name, "map");
        assert!(
            near(distance, 44.0) && near_4(at, [16.0, 5.0, 1.0, 0.0]),
            "{at:?}"
        );
        let (_, distance, _) = hit_2d(&mut simulation, "world:ray(60, 5, 0, 1)").unwrap();
        assert!(near(distance, 43.0), "{distance}");
        let (_, distance, _) = hit_2d(&mut simulation, "world:ray(60, 24, 1, 0)").unwrap();
        assert!(near(distance, 52.0), "{distance}");
        // Its tiles as they're set, and the map where it's moved.
        simulation.exec("site:find('map/ground'):set_tile(3, 0, 'stone')");
        let (_, distance, _) = hit_2d(&mut simulation, "world:ray(100, 5, -1, 0)").unwrap();
        assert!(near(distance, 36.0), "{distance}");
        simulation.exec("site:find('map'):set_position(0, 10)");
        let (_, distance, _) = hit_2d(&mut simulation, "world:ray(100, 5, 0, 1)").unwrap();
        assert!(near(distance, 53.0), "{distance}");
        // A layer is solid only where its own tiles are.
        simulation.exec(
            "world:remove(site:find('map'))
            world:add(site:find('map/moss'))",
        );
        assert_eq!(hit_2d(&mut simulation, "world:ray(100, 5, 0, 1)"), None);
        let (name, distance, _) = hit_2d(&mut simulation, "world:ray(60, 34, 1, 0)").unwrap();
        assert!(name == "moss" && near(distance, 52.0), "{name}, {distance}");
        let err = simulation
            .try_exec("world:add(site:find('map'), { body = 'dynamic' })")
            .unwrap_err()
            .to_string();
        assert!(err.contains("takes no options"), "{err}");
    }

    #[test]
    fn dynamic_nodes_fall_and_turn_their_nodes() {
        let mut simulation = site(
            "physics_dynamic_2d",
            "world:add(crate, { body = 'dynamic' })
            world:add(ball, { body = 'dynamic', shape = 'circle' })",
        );
        simulation.exec("run(180)");
        // On the floor: the crate stands on its position, and the ball's is its middle.
        let (x, y): (f32, f32) = simulation.eval("crate:position()");
        assert!(near(x, 40.0) && (y - 48.0).abs() < 0.3, "{x}, {y}");
        let (_, y): (f32, f32) = simulation.eval("ball:position()");
        assert!((y - 40.0).abs() < 0.3, "{y}");
        let (vx, vy): (f32, f32) = simulation.eval("world:velocity(crate)");
        assert!(vx.abs() < 0.5 && vy.abs() < 0.5, "{vx}, {vy}");
        // Rolled to the right, the ball turns clockwise; pushed, the crate slides.
        simulation.exec(
            "world:set_velocity(ball, 40, 0)
            world:push(crate, -30, 0)
            run(20)",
        );
        let (x, _): (f32, f32) = simulation.eval("ball:position()");
        assert!(x > 70.0, "{x}");
        assert!(simulation.eval::<f32>("ball:rotation()") > 0.1);
        let (x, _): (f32, f32) = simulation.eval("crate:position()");
        assert!(x < 39.0, "{x}");
        // Put back up by a script, it falls from there.
        simulation.exec(
            "crate:set_position(40, 10)
            run(1)",
        );
        let (_, y): (f32, f32) = simulation.eval("crate:position()");
        assert!(y < 12.0, "{y}");
        simulation.exec("run(300)");
        assert!(simulation.eval::<bool>("world:is_resting(crate)"));
    }

    /// Tiles set where the map stays as solid as it was leave what rests on it at rest: the map's
    /// collider is reshaped only when its solid tiles change.
    #[test]
    fn tiles_that_change_nothing_solid_leave_bodies_at_rest() {
        let mut simulation = site(
            "physics_tiles_at_rest",
            "world:add(crate, { body = 'dynamic' })",
        );
        simulation.exec("run(300)");
        assert!(simulation.eval::<bool>("world:is_resting(crate)"));
        simulation.exec(
            "local ground = site:find('map/ground')
            ground:set_tile(5, 0, nil)
            ground:set_tile(6, 1, 'sand')
            ground:set_tile(0, 3, 'stone')
            run(1)",
        );
        assert!(simulation.eval::<bool>("world:is_resting(crate)"));
        // Still solid where it was.
        let (_, distance, _) = hit_2d(&mut simulation, "world:ray(60, 5, 0, 1)").unwrap();
        assert!(near(distance, 43.0), "{distance}");
    }

    #[test]
    fn bodies_in_2d_follow_the_nodes_they_are_in() {
        let mut simulation = site(
            "physics_dynamic_parents",
            "world:add(site:find('group/pebble'), { body = 'dynamic' })",
        );
        simulation.exec(
            "site:find('group'):set_position(30, 0)
            run(1)",
        );
        let (x, y): (f32, f32) = simulation.eval("site:find('group/pebble'):world_position()");
        assert!(near(x, 30.0) && y > 10.0, "{x}, {y}");
        let err = simulation
            .try_exec("world:add(site:find('turned/stone'), { body = 'dynamic' })")
            .unwrap_err()
            .to_string();
        assert!(err.contains("turns or stretches"), "{err}");
        // A fixed one can be anywhere.
        simulation.exec("world:add(site:find('turned/stone'))");
    }

    #[test]
    fn kinematic_nodes_go_where_they_are_put_carrying_what_is_on_them() {
        let mut simulation = site(
            "physics_kinematic_2d",
            "world:add(lift, { body = 'kinematic' })
            ball:set_position(96, 20)
            world:add(ball, { body = 'dynamic', shape = 'circle' })
            world:add(walker, { character = { width = 8, height = 14 } })
            walker:set_position(84, 34)",
        );
        simulation.exec("run(120)");
        let (_, y): (f32, f32) = simulation.eval("ball:position()");
        assert!((y - 26.0).abs() < 0.3, "{y}");
        // Up by 15, carrying the ball, and the walker standing on it, by its walks.
        simulation.exec(
            "for i = 1, 30 do
                lift:set_position(96, 34 - i / 2)
                world:walk(walker, 0, 1)
                world:step(1 / 60)
            end",
        );
        let (_, y): (f32, f32) = simulation.eval("ball:position()");
        assert!((y - 11.0).abs() < 1.0, "{y}");
        let (x, y): (f32, f32) = simulation.eval("walker:position()");
        assert!(
            near(x, 84.0) && (y - 19.5).abs() < 0.1,
            "a frame behind: {x}, {y}"
        );
    }

    #[test]
    fn characters_walk_stop_and_land_in_2d() {
        let mut simulation = site(
            "physics_characters_2d",
            "world:add(walker, { character = { width = 8, height = 14 } })",
        );
        let (dx, dy, grounded): (f32, f32, bool) = simulation.eval("world:walk(walker, 20, 1)");
        assert!(near(dx, 20.0) && near(dy, 0.0) && grounded, "{dx}, {dy}");
        // Into the wall down the map's left, its side a hundredth of a pixel from it.
        simulation.exec("world:walk(walker, -40, 1)");
        let (x, _): (f32, f32) = simulation.eval("walker:position()");
        assert!(near(x, 20.01), "{x}");
        // Off the ground, it falls, and lands.
        simulation.exec("walker:set_position(60, 10)");
        let (_, _, grounded): (f32, f32, bool) = simulation.eval("world:walk(walker, 0, 10)");
        assert!(!grounded);
        let (_, dy, grounded): (f32, f32, bool) = simulation.eval("world:walk(walker, 0, 50)");
        assert!(grounded && near(dy, 28.0 - 0.01), "{dy}");
        let err = simulation
            .try_exec("world:add(crate) world:walk(crate, 1, 0)")
            .unwrap_err()
            .to_string();
        assert!(err.contains("isn't a character"), "{err}");
    }

    #[test]
    fn fixed_nodes_can_be_circles_and_of_materials() {
        let mut simulation = site(
            "physics_fixed_2d",
            "world:add(ball, { shape = 'circle' })
            world:add(crate, { friction = 0, bounce = 1 })",
        );
        let (name, distance, at) = hit_2d(&mut simulation, "world:ray(64, 0, 0, 1)").unwrap();
        assert_eq!(name, "ball");
        assert!(
            near(distance, 12.0) && near_4(at, [64.0, 12.0, 0.0, -1.0]),
            "{at:?}"
        );
        let err = simulation
            .try_exec("world:add(crate, { friction = -1 })")
            .unwrap_err()
            .to_string();
        assert!(err.contains("friction must be 0 or more"), "{err}");
    }

    #[test]
    fn bodies_in_2d_say_what_is_wrong() {
        let mut simulation = site("physics_body_errors_2d", "");
        let error = |simulation: &mut Simulation<LuauGame>, code: &str| {
            simulation.try_exec(code).unwrap_err().to_string()
        };
        for (code, expected) in [
            (
                "world:add(crate, { body = 'floating' })",
                "\"fixed\", \"dynamic\"",
            ),
            (
                "world:add(crate, { shape = 'ball' })",
                "\"box\" or \"circle\"",
            ),
            (
                "world:add(crate, { body = 'dynamic', edges = true })",
                "only a fixed box",
            ),
            (
                "world:add(crate, { body = 'dynamic', sensor = true })",
                "doesn't fall",
            ),
            (
                "world:add(crate, { body = 'dynamic', density = 0 })",
                "density must be more than 0",
            ),
            (
                "world:add(walker, { character = { width = 8, height = 8 }, body = 'fixed' })",
                "kinematic",
            ),
            (
                "world:add(walker, { character = { width = 8, height = 8 }, shape = 'circle' })",
                "not a shape",
            ),
            (
                "world:add(walker, { character = { width = 8, height = 8 }, sensor = true })",
                "can't be a sensor",
            ),
            ("world:add(walker, { character = {} })", "give it a width"),
            (
                "world:add(site:find('label'), { body = 'dynamic' })",
                "covers nothing",
            ),
            ("world:velocity(crate)", "isn't in the physics world"),
            ("world:walk(walker, 0 / 0, 0)", "finite"),
            (
                "local wg = require('@wingine') wg.physics.world({ metre = 0 })",
                "more than 0",
            ),
            (
                "local wg = require('@wingine') wg.physics.world({ gravity = 1 / 0 })",
                "finite",
            ),
        ] {
            let err = error(&mut simulation, code);
            assert!(err.contains(expected), "{code}: {err}");
        }
    }

    /// A works seen from the side: a tile map 256 by 128, walled at both ends, its floor's top at
    /// 112, with a ledge on a layer of its own; shelves stacked in a column, among them a plain
    /// node holding a peg, a label, a row of two bins and a loose block; a sign, a panel that
    /// fits its words; a yard of a post, a gate, a load and a stone in a nook; a slab in a turned
    /// node; four crates and a ball; a lift; a walker under a pack; a scout; a room to copy, and
    /// somewhere to put the copies; and a kite with a tail, which nothing is solid in.
    const WORKS: &str = r##"return {
    format = 3,
    children = {
        {
            name = "map", kind = "tilemap", tileset = "stone.tileset.luau", columns = 16, rows = 8,
            children = {
                {
                    name = "ground", kind = "tile_layer", legend = { X = "stone", ["."] = "sand" },
                    tiles = {
                        "X..............X", "X..............X", "X..............X",
                        "X..............X", "X..............X", "X..............X",
                        "X..............X", "XXXXXXXXXXXXXXXX",
                    },
                },
                {
                    name = "moss", kind = "tile_layer", legend = { X = "stone" },
                    tiles = {
                        "                ", "                ", "                ",
                        "                ", "          XX    ", "                ",
                        "                ", "                ",
                    },
                },
            },
        },
        {
            name = "shelves", kind = "stack", x = 176, y = 8, gap = 4,
            children = {
                { name = "top", kind = "area", width = 30, height = 6 },
                {
                    name = "holder", kind = "node",
                    children = { { name = "peg", kind = "area", width = 6, height = 6 } },
                },
                { name = "label", kind = "text", text = "one" },
                { name = "low", kind = "area", width = 20, height = 6 },
                {
                    name = "bins", kind = "stack", direction = "row", gap = 2,
                    children = {
                        { name = "left", kind = "area", width = 8, height = 8 },
                        { name = "right", kind = "area", width = 8, height = 8 },
                    },
                },
                { name = "loose", kind = "area", width = 6, height = 6, pivot = { 3, 3 } },
            },
        },
        {
            name = "sign", kind = "panel", x = 100, y = 6, padding = 2,
            children = { { name = "words", kind = "text", text = "sign" } },
        },
        {
            name = "yard", kind = "node", x = 30,
            children = {
                { name = "post", kind = "area", y = 96, width = 6, height = 16 },
                { name = "gate", kind = "area", x = 20, y = 80, width = 16, height = 4 },
                { name = "load", kind = "area", x = 24, y = 60, width = 8, height = 8, pivot = { 4, 4 } },
                {
                    name = "nook", kind = "node", x = 44,
                    children = { { name = "stone", kind = "area", y = 100, width = 10, height = 12 } },
                },
            },
        },
        {
            name = "turned", kind = "node", x = 140, y = 100, rotation = 0.5,
            children = { { name = "slab", kind = "area", width = 12, height = 4 } },
        },
        { name = "crate_1", kind = "area", x = 60, y = 30, width = 10, height = 10, pivot = { 5, 5 } },
        { name = "crate_2", kind = "area", x = 80, y = 30, width = 10, height = 10, pivot = { 5, 5 } },
        { name = "crate_3", kind = "area", x = 82, y = 10, width = 10, height = 10, pivot = { 5, 5 } },
        { name = "crate_4", kind = "area", x = 150, y = 60, width = 10, height = 10, pivot = { 5, 5 } },
        { name = "ball", kind = "area", x = 120, y = 40, width = 10, height = 10, pivot = { 5, 5 } },
        { name = "lift", kind = "area", x = 216, y = 90, width = 24, height = 4, pivot = { 12, 0 } },
        {
            name = "walker", kind = "node", x = 100, y = 112,
            children = { { name = "pack", kind = "area", x = -3, y = -30, width = 6, height = 6 } },
        },
        { name = "scout", kind = "node", x = 60, y = 60 },
        {
            name = "room", kind = "node", x = 600,
            children = {
                { name = "a", kind = "area", width = 12, height = 6 },
                { name = "b", kind = "area", x = 14, width = 6, height = 6 },
                { name = "c", kind = "area", y = -20, width = 6, height = 6, pivot = { 3, 3 } },
            },
        },
        { name = "rooms", kind = "node", y = 40 },
        {
            name = "kite", kind = "node", x = 5, y = 5,
            children = { { name = "tail", kind = "area", width = 2, height = 2 } },
        },
    },
}"##;

    /// The works' game: its world, and `run(steps)`, which changes the works at random by the
    /// seed in `state`, slides the scout, walks the walker and steps the world, and returns
    /// everything asked of the world on the way, as numbers: what `velocity` and `is_resting`
    /// say as `walk` and `step` return, before anything is asked that follows the nodes, where
    /// nodes then are, and what rays and overlaps find.
    const WORKS_GAME: &str = r#"local wg = require("@wingine")

        works = wg.scene.load('works.scene.luau')
        walker = works:find('walker')
        scout = works:find('scout')
        yard = works:find('yard')
        rooms = works:find('rooms')
        shelves = works:find('shelves')
        loose = shelves:find('loose')
        kite = works:find('kite')
        lift = works:find('lift')
        ball = works:find('ball')
        world = wg.physics.world({ gravity = 300 })
        world:add(works:find('map'))
        for _, name in { 'top', 'holder/peg', 'low', 'bins/left', 'bins/right' } do
            world:add(shelves:find(name))
        end
        world:add(shelves:find('bins'), { edges = true })
        world:add(works:find('sign'))
        world:add(yard:find('post'))
        world:add(yard:find('gate'), { body = 'kinematic' })
        world:add(yard:find('load'), { body = 'dynamic' })
        world:add(yard:find('nook/stone'), { shape = 'circle' })
        world:add(works:find('turned/slab'))
        crates = {}
        for i = 1, 4 do
            crates[i] = works:find('crate_' .. i)
            world:add(crates[i], { body = 'dynamic' })
        end
        world:add(ball, { body = 'dynamic', shape = 'circle' })
        world:add(lift, { body = 'kinematic' })
        world:add(walker, { character = { width = 8, height = 14 } })
        world:add(walker:find('pack'))

        state = 1
        made = 0
        -- The rooms there are, each `{ node, a, b, c }`, a part `false` once it has no collider.
        built = {}
        -- Whether the loose block of the shelves has a body, which the stack then lays out the
        -- rest by as it falls.
        loosed = false

        -- A whole number from 0 to `n - 1`, by Lehmer's generator, exact in doubles.
        local function roll(n)
            state = state * 48271 % 2147483647
            return state % n
        end

        local results = {}
        local function note(...)
            for _, value in { ... } do
                table.insert(results, if value == true then 1 elseif value == false then 0 else value)
            end
        end

        local function code(name)
            local sum = 0
            for i = 1, #name do
                sum = (sum * 31 + string.byte(name, i)) % 1000003
            end
            return sum
        end

        -- Every node with a body that moves, in a fixed order.
        local function movers()
            local found = { walker, yard:find('gate'), yard:find('load'), ball, lift }
            for _, crate in crates do
                table.insert(found, crate)
            end
            if loosed then
                table.insert(found, loose)
            end
            for _, room in built do
                if room.c then
                    table.insert(found, room.c)
                end
            end
            return found
        end

        -- What the world says without following its nodes.
        local function unfollowed()
            for _, node in movers() do
                local vx, vy = world:velocity(node)
                note(vx, vy, world:is_resting(node))
            end
        end

        local function placed()
            for _, node in movers() do
                local x, y = node:position()
                note(x, y, node:rotation())
            end
        end

        local function ask()
            local hit = world:ray(roll(250) + 3, 2, 0, 1)
            note(hit ~= nil)
            if hit then
                note(code(hit.node:name()), hit.distance, hit.x, hit.y)
            end
            local across = world:ray(18, roll(108) + 2, 1, 0, { except = walker })
            note(across ~= nil)
            if across then
                note(code(across.node:name()), across.distance)
            end
            for _, node in world:overlap_circle(roll(25) * 10 + 5, roll(11) * 10 + 5, 30) do
                note(code(node:name()))
            end
            -- Where the shelves are.
            for _, node in world:overlap_box({ x = 165, y = 0, width = 70, height = 90 }) do
                note(code(node:name()))
            end
            note(-1)
        end

        local changes = {
            function()
                yard:set_position(24 + roll(9) * 2, roll(5) - 2)
            end,
            function()
                works:find('turned'):set_rotation(roll(13) / 8)
            end,
            function()
                works:find('turned/slab'):set_scale(1 + roll(3) / 2, 1)
            end,
            function()
                yard:find('nook'):set_position(40 + roll(9), roll(5))
            end,
            function()
                crates[roll(4) + 1]:set_position(30 + roll(40) * 5, 10 + roll(8) * 5)
            end,
            -- What the shelves hold, which lays out the rest of what they hold.
            function()
                shelves:find('label'):set_text(({ 'one', 'two\nlines', 'three\nlines\nhere', '' })[roll(4) + 1])
            end,
            function()
                shelves:find('top'):set_visible(roll(2) == 0)
            end,
            function()
                shelves:find('low'):set_size(10 + roll(4) * 6, 4 + roll(3) * 2)
            end,
            function()
                shelves:find('holder/peg'):set_position(roll(5), roll(7))
            end,
            function()
                shelves:find('bins/left'):set_size(4 + roll(5) * 2, 8)
            end,
            function()
                shelves:set_position(170 + roll(9) * 2, 4 + roll(5) * 2)
            end,
            -- The loose block given a body, which falls out of the shelves, or none.
            function()
                loosed = roll(2) == 0
                if loosed then
                    world:add(loose, { body = 'dynamic' })
                else
                    world:remove(loose)
                end
            end,
            function()
                loose:set_position(roll(9) - 4, roll(5))
            end,
            function()
                works:find('sign/words'):set_text(({ 'sign', 'a longer sign', 'two\nlines' })[roll(3) + 1])
            end,
            -- Tiles set, solid and not, on either layer, and the map moved.
            function()
                local layer = works:find(if roll(2) == 0 then 'map/ground' else 'map/moss')
                local tile = roll(3)
                layer:set_tile(1 + roll(14), roll(7), if tile == 0 then 'stone' elseif tile == 1 then 'sand' else nil)
            end,
            function()
                works:find('map'):set_position(roll(3) - 1, roll(3) - 1)
            end,
            -- A room built, its blocks solid: sometimes placed only once they are.
            function()
                if #built >= 6 then
                    return
                end
                made += 1
                local node = rooms:add(works:find('room'), 'room_' .. made)
                local x, y = 30 + roll(20) * 10, roll(4) * 8
                local late = roll(2) == 0
                if not late then
                    node:set_position(x, y)
                end
                local room = { node = node, a = node:find('a'), b = node:find('b'), c = node:find('c') }
                world:add(room.a)
                world:add(room.b, { body = 'kinematic' })
                world:add(room.c, { body = 'dynamic' })
                if late then
                    node:set_position(x, y)
                end
                table.insert(built, room)
            end,
            -- A room gone, colliders and all.
            function()
                if #built == 0 then
                    return
                end
                table.remove(built, roll(#built) + 1).node:remove()
            end,
            -- A block of a room no longer solid.
            function()
                if #built == 0 then
                    return
                end
                local room = built[roll(#built) + 1]
                local part = ({ 'a', 'b', 'c' })[roll(3) + 1]
                if room[part] then
                    world:remove(room[part])
                    room[part] = false
                end
            end,
            -- A block of a room given another collider, or one again.
            function()
                if #built == 0 then
                    return
                end
                local room = built[roll(#built) + 1]
                local node = room.node:find('b')
                world:add(node, if roll(2) == 0 then { edges = true } else { body = 'kinematic' })
                room.b = node
            end,
            -- The group of rooms moved, and a collider added in it before anything is asked.
            function()
                rooms:set_position(roll(5) * 4 - 8, 40 + roll(5) * 2)
                if #built == 0 then
                    return
                end
                local room = built[roll(#built) + 1]
                world:add(room.node:find('a'))
                room.a = room.node:find('a')
            end,
            -- Changes that place nothing solid.
            function()
                kite:set_position(roll(200), roll(50))
                kite:find('tail'):set_position(roll(5), roll(5))
                crates[roll(4) + 1]:set_visible(roll(2) == 0)
            end,
            -- More of them than a scene keeps, now and then.
            function()
                if roll(6) == 0 then
                    for _ = 1, 9000 do
                        kite:set_visible(true)
                    end
                end
            end,
            function()
                walker:set_position(30 + roll(40) * 5, 112 - roll(3) * 10)
            end,
            function()
                world:push(crates[roll(4) + 1], roll(5) * 20 - 40, -roll(3) * 20)
            end,
            function()
                lift:set_position(216, 60 + roll(8) * 5)
            end,
            function()
                yard:find('gate'):set_position(20 + roll(5), 76 + roll(5) * 2)
            end,
        }

        local BOX = { x = -2, y = -2, width = 4, height = 4 }

        function run(steps)
            results = {}
            for _ = 1, steps do
                for _ = 1, 1 + roll(3) do
                    changes[roll(#changes) + 1]()
                    if roll(3) == 0 then
                        ask()
                    end
                end
                note(world:move(scout, roll(9) - 4, roll(9) - 4, BOX))
                note(world:walk(walker, (roll(5) - 2) / 2, 2))
                unfollowed()
                world:step(1 / 60)
                unfollowed()
                placed()
                if roll(2) == 0 then
                    ask()
                end
            end
            return results
        end
    "#;

    /// The works' game, loaded.
    fn works(test: &str) -> Simulation<LuauGame> {
        let folder = game(
            test,
            &[
                ("works.scene.luau", WORKS),
                ("stone.tileset.luau", STONE),
                ("main.luau", WORKS_GAME),
            ],
        );
        write_png(&folder.join("stone.png"), 16, 16, &[RED; 256]);
        let mut simulation = simulation(&folder);
        simulation.step();
        assert_eq!(simulation.game().error().map(ToString::to_string), None);
        simulation
    }

    /// What three hundred steps of the works from `seed` come to, a hash of the bits of each
    /// hundred's answers after the one before's.
    fn works_run(seed: u32) -> [u64; 3] {
        let mut simulation = works(&format!("physics_works_{seed}"));
        simulation.exec(&format!("state = {seed}"));
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        let hashes = [(); 3].map(|()| {
            let results: Vec<f64> = simulation.eval("run(100)");
            assert!(results.len() > 5000, "{}", results.len());
            for value in results {
                hash = (hash ^ value.to_bits()).wrapping_mul(0x100_0000_01b3);
            }
            hash
        });
        // Rooms came and went on the way.
        let (made, standing): (u32, u32) = simulation.eval("made, #built");
        assert!(made > 5 && standing < made, "{made}, {standing}");
        hashes
    }

    /// 2D worlds follow their nodes by what changed, and these runs were pinned when they read
    /// every collider's node again instead: nodes moved, turned, stretched, resized, hidden,
    /// added and removed at random, in stacks and out of them, tiles set, colliders added and
    /// removed, and everything a world can be asked hashed, bit for bit. A change to how worlds
    /// follow their nodes mustn't change them; one to how bodies move changes these with the
    /// quarry's.
    #[test]
    fn worlds_in_2d_follow_changed_nodes_as_they_followed_every_node() {
        let expected = [
            (
                1,
                [
                    0xa475_41ff_5f9e_cf4f,
                    0x1ed9_85c5_2909_7a37,
                    0xc2ba_c362_4f9c_5b4f,
                ],
            ),
            (
                7,
                [
                    0xe61b_86ad_b1d8_5e37,
                    0x8da0_dde7_4766_b547,
                    0xa8cf_2f15_f77c_7825,
                ],
            ),
            (
                2026,
                [
                    0x6a83_6e52_b2a0_823f,
                    0x33ec_5548_4c62_ad0d,
                    0x4d18_40c6_b2f7_631d,
                ],
            ),
        ];
        let found = expected.map(|(seed, _)| (seed, works_run(seed)));
        assert_eq!(found, expected, "{found:#x?}");
    }

    #[test]
    fn colliders_in_stacks_follow_what_is_laid_out_with_them() {
        let mut simulation = works("physics_stacked");
        // What's first under 190 across, past the peg's right side, but the map's ledge, and how
        // far down.
        let under = |simulation: &mut Simulation<LuauGame>| {
            let ray = "world:ray(190, 0, 0, 1, { distance = 100, except = works:find('map') })";
            let (name, distance, _) = hit_2d(simulation, ray).expect("a shelf is under it");
            (name, distance)
        };
        let (name, top) = under(&mut simulation);
        assert!(name == "top" && near(top, 8.0), "{name}, {top}");
        // Without the top shelf, the low one: under the top shelf, the peg and the label.
        simulation.exec("world:remove(shelves:find('top'))");
        let (name, low) = under(&mut simulation);
        assert!(name == "low" && low > 28.0, "{name}, {low}");
        // Each thing the stack lays out moves it, with no write to it: the top shelf hidden,
        // which then takes no room, nor its gap;
        simulation.exec("shelves:find('top'):set_visible(false)");
        let (name, distance) = under(&mut simulation);
        assert!(name == "low" && near(distance, low - 10.0), "{distance}");
        simulation.exec("shelves:find('top'):set_visible(true)");
        assert!(near(under(&mut simulation).1, low));
        // the label a line longer;
        simulation.exec("shelves:find('label'):set_text('two\\nlines')");
        let (name, lower) = under(&mut simulation);
        assert!(name == "low" && lower > low + 1.0, "{lower}, {low}");
        // and the peg lower in the node that holds it, which reaches as far as the peg does.
        simulation.exec("shelves:find('holder/peg'):set_position(0, 5)");
        assert!(near(under(&mut simulation).1, lower + 5.0));
        // After more changes than a scene keeps, too.
        simulation.exec(
            "shelves:set_position(176, 20)
            for _ = 1, 10000 do
                kite:set_visible(true)
            end",
        );
        let (name, distance) = under(&mut simulation);
        assert!(name == "low" && near(distance, lower + 17.0), "{distance}");
    }

    #[test]
    fn colliders_follow_nodes_anchored_to_a_scene_that_changes_size() {
        let folder = game(
            "physics_resized",
            &[
                (
                    "edge.scene.luau",
                    r#"return {
    format = 3,
    children = {
        { name = "edge", kind = "area", anchor = { 1, 0 }, x = -10, width = 10, height = 50 },
        { name = "kite", kind = "node" },
    },
}"#,
                ),
                (
                    "main.luau",
                    "local wg = require('@wingine')
                    level = wg.scene.load('edge.scene.luau')
                    world = wg.physics.world()
                    world:add(level:find('edge'))
                    function draw()
                        wg.graphics.draw_scene(level)
                    end",
                ),
            ],
        );
        let mut simulation = simulation(&folder);
        simulation.step();
        let [width, _] = simulation.context().canvas_size();
        let (_, distance, _) = hit_2d(&mut simulation, "world:ray(5, 5, 1, 0)").unwrap();
        assert!(near(distance, width - 15.0), "{distance}, {width}");
        // Drawn in a window half as wide again, the scene is as wide as it, which puts the edge
        // elsewhere, though no node changed: the world finds it there all the same.
        let wider = (width * 1.5) as u32;
        simulation.resize(wider, 200);
        simulation.screenshot().unwrap();
        let (_, distance, _) = hit_2d(&mut simulation, "world:ray(5, 5, 1, 0)").unwrap();
        assert!(near(distance, wider as f32 - 15.0), "{distance}, {wider}");
        // And once a node has changed, whichever, and the scene is drawn again as wide.
        simulation.exec("level:find('kite'):set_position(1, 1)");
        simulation.step();
        let (_, distance, _) = hit_2d(&mut simulation, "world:ray(5, 5, 1, 0)").unwrap();
        assert!(near(distance, wider as f32 - 15.0), "{distance}, {wider}");
    }

    /// A 3D view of a pen: a floor whose top is at `y` 0, a wall across `x` from 2 to 2.5, a crate
    /// half a unit across held up at 2, a turned group with a box in it, a group at -4 with a
    /// block half a unit across standing in it, and a walker.
    const PEN: &str = r##"return {
    format = 2,
    children = {
        {
            name = "view", kind = "view3d", width = 0, height = 0, stretch = { 1, 1 },
            camera = { position = { 0, 4, 8 }, target = { 0, 0, 0 } },
            children = {
                { name = "floor", kind = "mesh", shape = "cuboid", y = -0.5, size = { 20, 1, 20 } },
                { name = "wall", kind = "mesh", shape = "cuboid", x = 2.25, y = 1, size = { 0.5, 2, 20 } },
                { name = "crate", kind = "mesh", shape = "cuboid", x = -2, y = 2, size = { 0.5, 0.5, 0.5 } },
                {
                    name = "turned", kind = "node", z = -3, yaw = 0.5,
                    children = {
                        { name = "box", kind = "mesh", shape = "cuboid", y = 0.25, size = { 0.5, 0.5, 0.5 } },
                    },
                },
                {
                    name = "group", kind = "node", x = -4,
                    children = {
                        { name = "block", kind = "mesh", shape = "cuboid", y = 0.25, size = { 0.5, 0.5, 0.5 } },
                    },
                },
                { name = "walker", kind = "node", y = 0.002 },
            },
        },
        { name = "flat", kind = "rect", width = 1, height = 1 },
    },
}"##;

    /// The pen, loaded as `pen`, its view `view`, with the floor and the wall fixed and the crate
    /// dynamic in `world`, and the walker a character 0.4 across and 1 tall.
    fn pen(test: &str) -> Simulation<LuauGame> {
        let main = "local wg = require('@wingine')
            pen = wg.scene.load('pen.scene.luau')
            view = pen:find('view')
            walker = view:find('walker')
            crate = view:find('crate')
            world = wg.physics.world_3d()
            world:add(view:find('floor'))
            world:add(view:find('wall'))
            world:add(crate, { body = 'dynamic', shape = 'box' })
            world:add(walker, { character = { radius = 0.2, height = 1 } })";
        let folder = game(test, &[("pen.scene.luau", PEN), ("main.luau", main)]);
        let mut simulation = simulation(&folder);
        simulation.step();
        simulation
    }

    /// Walks the walker by `motion` once a frame for `frames`, stepping the world, and returns
    /// where it ends up and whether it's on the ground.
    fn walk(simulation: &mut Simulation<LuauGame>, motion: &str, frames: u32) -> ([f32; 3], bool) {
        simulation.exec(&format!(
            "on_ground = false
            for _ = 1, {frames} do
                local _, grounded = world:walk(walker, {motion})
                on_ground = grounded
                world:step(1 / 60)
            end"
        ));
        let (x, y, z): (f32, f32, f32) = simulation
            .eval("walker:position_3d().x, walker:position_3d().y, walker:position_3d().z");
        ([x, y, z], simulation.eval("on_ground"))
    }

    #[test]
    fn dynamic_bodies_fall_and_move_their_nodes() {
        let mut simulation = pen("physics_3d_fall");
        assert!(!simulation.eval::<bool>("world:is_resting(crate)"));
        simulation.exec("for _ = 1, 240 do world:step(1 / 60) end");
        // Its middle half its height up, resting on the floor where it fell.
        let (x, y, z): (f32, f32, f32) =
            simulation.eval("crate:position_3d().x, crate:position_3d().y, crate:position_3d().z");
        assert!(
            near(x, -2.0) && near(y, 0.25) && near(z, 0.0),
            "{x}, {y}, {z}"
        );
        assert!(simulation.eval::<bool>("world:is_resting(crate)"));
        assert!(simulation.eval::<bool>("world:is_resting(view:find('floor'))"));

        // Pushed, it slides along the floor, slowing.
        simulation.exec("world:push(crate, vector.create(0.25, 0, 0))");
        let vx: f32 = simulation.eval("world:velocity(crate).x");
        assert!(vx > 1.0, "{vx}");
        simulation.exec("for _ = 1, 30 do world:step(1 / 60) end");
        let (x, slower): (f32, f32) =
            simulation.eval("crate:position_3d().x, world:velocity(crate).x");
        assert!(x > -1.9 && slower < vx, "{x}, {slower}");
        simulation.exec("world:set_velocity(crate, vector.create(0, 5, 0))");
        assert_eq!(simulation.eval::<f32>("world:velocity(crate).y"), 5.0);
    }

    #[test]
    fn moving_a_dynamic_body_s_node_moves_the_body() {
        let mut simulation = pen("physics_3d_teleport");
        simulation.exec(
            "crate:set_position_3d(vector.create(0, 5, 1))
            world:step(1 / 60)",
        );
        let (x, y, z): (f32, f32, f32) =
            simulation.eval("crate:position_3d().x, crate:position_3d().y, crate:position_3d().z");
        assert!(x == 0.0 && y < 5.0 && y > 4.9 && z == 1.0, "{x}, {y}, {z}");
    }

    #[test]
    fn bodies_that_move_follow_the_nodes_they_are_in() {
        let mut simulation = pen("physics_3d_carried");
        // A kinematic block, carried in front of the walker by the group it's in.
        simulation.exec(
            "world:add(view:find('group/block'), { body = 'kinematic' })
            view:find('group'):set_position_3d(vector.create(1, 0, 0))",
        );
        let (feet, _) = walk(&mut simulation, "vector.create(0.05, -0.01, 0)", 60);
        // Its side, at 0.2 from its middle, a hair from the block's at 0.75.
        assert!(near(feet[0], 0.55) && feet[0] < 0.55, "{feet:?}");

        // A dynamic one goes with its group too, staying where it is in it.
        simulation.exec(
            "world:add(view:find('group/block'), { body = 'dynamic', shape = 'box' })
            for _ = 1, 10 do world:step(1 / 60) end
            view:find('group'):set_position_3d(vector.create(-4, 0, 2))
            world:step(1 / 60)",
        );
        let (x, z): (f32, f32) = simulation.eval(
            "view:find('group/block'):position_3d().x, view:find('group/block'):position_3d().z",
        );
        assert!(near(x, 0.0) && near(z, 0.0), "{x}, {z}");
    }

    #[test]
    fn characters_walk_and_stop_at_what_is_solid() {
        let mut simulation = pen("physics_3d_walk");
        let (feet, grounded) = walk(&mut simulation, "vector.create(0.05, -0.01, 0)", 60);
        // Its side, at 0.2 from its middle, a hair from the wall's at 2.
        assert!(grounded);
        assert!(near(feet[0], 1.8) && feet[0] < 1.8, "{feet:?}");
        assert!(near(feet[1], 0.0) && feet[2] == 0.0, "{feet:?}");
        let (moved, grounded): (f32, bool) =
            simulation.eval("(function() local moved, grounded = world:walk(walker, vector.create(1, 0, 0)) return moved.x, grounded end)()");
        assert!(moved.abs() < 1.0e-3 && grounded, "{moved}");

        // Off the ground, it falls as it's told to.
        simulation.exec("walker:set_position_3d(vector.create(0, 1, 0))");
        let (feet, grounded) = walk(&mut simulation, "vector.create(0, -0.1, 0)", 5);
        assert!(!grounded && near(feet[1], 0.5), "{feet:?}");
    }

    #[test]
    fn characters_go_where_they_walk_and_are_put_where_scripts_put_them() {
        let mut simulation = pen("physics_3d_put");
        // Walked, its body goes there over the step, as fast as it walked, pushing what's in
        // its way.
        walk(&mut simulation, "vector.create(0.05, -0.01, 0)", 1);
        let vx: f32 = simulation.eval("world:velocity(walker).x");
        assert!(near(vx, 3.0), "{vx}");
        // Put somewhere by a script, as it starts over, it's there at once, sweeping through
        // nothing between.
        simulation.exec(
            "walker:set_position_3d(vector.create(-6, 0.002, 0))
            world:step(1 / 60)",
        );
        let vx: f32 = simulation.eval("world:velocity(walker).x");
        assert_eq!(vx, 0.0);
        let (feet, grounded) = walk(&mut simulation, "vector.create(0, -0.01, 0)", 1);
        assert!(grounded && near(feet[0], -6.0), "{feet:?}");
    }

    #[test]
    fn fixed_bodies_follow_their_nodes_and_go_with_them() {
        let mut simulation = pen("physics_3d_follow");
        simulation.exec("view:find('wall'):set_position_3d(vector.create(1.25, 1, 0))");
        let (feet, _) = walk(&mut simulation, "vector.create(0.05, -0.01, 0)", 60);
        assert!(
            near(feet[0], 0.8),
            "stopped at the wall where it went: {feet:?}"
        );

        // Once it's gone, nothing's in the way.
        simulation.exec("view:find('wall'):remove()");
        let (feet, _) = walk(&mut simulation, "vector.create(0.05, -0.01, 0)", 20);
        assert!(near(feet[0], 1.8), "{feet:?}");
        // Nor once the world has no body of it.
        simulation.exec("world:remove(view:find('floor'))");
        let (feet, grounded) = walk(&mut simulation, "vector.create(0, -0.1, 0)", 5);
        assert!(!grounded && near(feet[1], -0.5), "{feet:?}");
    }

    #[test]
    fn fixed_bodies_are_placed_however_their_parents_turn_them() {
        let mut simulation = pen("physics_3d_turned");
        // Two units out from the box's left side, turned as it is, walking straight at it.
        simulation.exec(
            "world:add(view:find('turned/box'), { shape = 'box' })
            walker:set_position_3d(vector.create(-2 * math.cos(0.5), 0.002, -3 + 2 * math.sin(0.5)))",
        );
        let (feet, _) = walk(
            &mut simulation,
            "vector.create(0.05 * math.cos(0.5), -0.01, -0.05 * math.sin(0.5))",
            60,
        );
        // Stopped its radius from the side, a quarter from the box's middle, and no farther along.
        let (sin, cos) = 0.5_f32.sin_cos();
        let (out, along) = (
            feet[0] * cos - (feet[2] + 3.0) * sin,
            feet[0] * sin + (feet[2] + 3.0) * cos,
        );
        assert!(
            near(out, -0.45) && along.abs() < 1.0e-3,
            "{feet:?}: {out}, {along}"
        );
    }

    #[test]
    fn worlds_are_of_one_view_and_say_what_is_wrong() {
        let mut simulation = pen("physics_3d_errors");
        let error = |simulation: &mut Simulation<LuauGame>, code: &str| {
            simulation.try_exec(code).unwrap_err().to_string()
        };
        let err = error(&mut simulation, "world:add(pen:find('flat'))");
        assert!(err.contains("isn't in a 3D view"), "{err}");
        let err = error(
            &mut simulation,
            "local wg = require('@wingine') wg.physics.world():add(walker)",
        );
        assert!(err.contains("physics.world_3d()"), "{err}");
        let err = error(
            &mut simulation,
            "local wg = require('@wingine') world:add(wg.scene.load('pen.scene.luau'):find('view/wall'))",
        );
        assert!(err.contains("another 3D view"), "{err}");
        let err = error(
            &mut simulation,
            "world:add(view:find('wall'), { body = 'dynamic', shape = 'triangles' })",
        );
        assert!(err.contains("only fixed bodies"), "{err}");
        let err = error(
            &mut simulation,
            "world:add(view:find('turned/box'), { body = 'dynamic' })",
        );
        assert!(err.contains("turns or stretches"), "{err}");
        let err = error(&mut simulation, "world:add(view:find('turned'))");
        assert!(err.contains("shows nothing"), "{err}");
        let err = error(
            &mut simulation,
            "world:add(view:find('turned'), { character = {} })",
        );
        assert!(err.contains("give it a radius"), "{err}");
        let err = error(&mut simulation, "world:add(crate, { body = 'floating' })");
        assert!(err.contains("not \"floating\""), "{err}");
        let err = error(&mut simulation, "world:add(crate, { shape = 'cone' })");
        assert!(err.contains("not \"cone\""), "{err}");
        let err = error(
            &mut simulation,
            "world:add(crate, { body = 'dynamic', density = 0 })",
        );
        assert!(err.contains("density must be more than 0"), "{err}");
        let err = error(&mut simulation, "world:add(crate, { friction = -1 })");
        assert!(err.contains("friction must be 0 or more"), "{err}");
        // A character whose group is turned once it's been added can't walk in it.
        simulation.exec(
            "world:add(view:find('group/block'), { character = {} })
            view:find('group'):set_orientation(0.5)",
        );
        let err = error(
            &mut simulation,
            "world:walk(view:find('group/block'), vector.create(0.1, 0, 0))",
        );
        assert!(err.contains("turns or stretches"), "{err}");
        let err = error(&mut simulation, "world:walk(crate, vector.create(1, 0, 0))");
        assert!(err.contains("isn't a character"), "{err}");
        let err = error(&mut simulation, "world:velocity(view:find('turned'))");
        assert!(err.contains("has no body"), "{err}");
        // Removing a node with no body does nothing.
        simulation.exec("world:remove(view:find('turned'))");
    }

    #[test]
    #[cfg(feature = "models")]
    fn models_are_solid_where_their_triangles_are() {
        let main = "local wg = require('@wingine')
            pen = wg.scene.load('pen.scene.luau')
            view = pen:find('view')
            walker = view:find('walker')
            world = wg.physics.world_3d()
            world:add(view:find('floor'))
            world:add(walker, { character = { radius = 0.2, height = 1 } })";
        let pen = PEN.replace(
            r#"{ name = "walker", kind = "node", y = 0.002 },"#,
            r#"{ name = "walker", kind = "node", y = 0.002 },
                { name = "crate_model", kind = "model", x = 1.5, model = "models/crate.glb" },"#,
        );
        let folder = game(
            "physics_3d_models",
            &[("pen.scene.luau", &pen), ("main.luau", main)],
        );
        copy_props(&folder);
        let mut simulation = simulation(&folder);
        simulation.exec("world:add(view:find('crate_model'))");
        let (feet, _) = walk(&mut simulation, "vector.create(0.05, -0.01, 0)", 60);
        let near_side: f32 = simulation.eval("({view:find('crate_model'):bounds_3d()})[1].x");
        assert!(
            feet[0] < near_side - 0.2 && feet[0] > near_side - 0.21,
            "{feet:?}, {near_side}"
        );
    }

    /// Defines `names(nodes)`, the names of nodes, a space between each.
    const NAMES: &str = "function names(nodes)
        local found = {}
        for _, node in nodes do
            table.insert(found, node:name())
        end
        return table.concat(found, ' ')
    end";

    /// Where `ray`, a Luau expression for a ray's hit, hit: its node's name, distance, point and
    /// normal; or `None` if it hit nothing.
    fn hit(simulation: &mut Simulation<LuauGame>, ray: &str) -> Option<(String, f32, [f32; 6])> {
        let (name, distance, px, py, pz, nx, ny, nz): (
            Option<String>,
            f32,
            f32,
            f32,
            f32,
            f32,
            f32,
            f32,
        ) = simulation.eval(&format!(
            "(function()
                local hit = {ray}
                if hit == nil then
                    return nil, 0, 0, 0, 0, 0, 0, 0
                end
                local p, n = hit.point, hit.normal
                return hit.node:name(), hit.distance, p.x, p.y, p.z, n.x, n.y, n.z
            end)()"
        ));
        name.map(|name| (name, distance, [px, py, pz, nx, ny, nz]))
    }

    fn near_all(actual: [f32; 6], expected: [f32; 6]) -> bool {
        actual
            .iter()
            .zip(expected)
            .all(|(&a, e)| (a - e).abs() < 1.0e-4)
    }

    #[test]
    fn rays_hit_bodies_by_their_shapes() {
        let mut simulation = pen("physics_3d_rays");
        let down = "world:ray(vector.create(0, 5, 0), vector.create(0, -1, 0))";
        let (name, distance, at) = hit(&mut simulation, down).expect("it hit the walker");
        // The walker's cylinder, standing a hair over the floor, is a unit tall.
        assert_eq!(name, "walker");
        assert!(near(distance, 3.998), "{distance}");
        assert!(near_all(at, [0.0, 1.002, 0.0, 0.0, 1.0, 0.0]), "{at:?}");
        let past =
            "world:ray(vector.create(0, 5, 0), vector.create(0, -1, 0), { except = walker })";
        let (name, distance, at) = hit(&mut simulation, past).expect("it hit the floor");
        assert_eq!(name, "floor");
        assert!(near(distance, 5.0), "{distance}");
        assert!(near_all(at, [0.0, 0.0, 0.0, 0.0, 1.0, 0.0]), "{at:?}");
        // The crate, held up at 2, half a unit across, from above; in lengths of the direction.
        let crate_ray = "world:ray(vector.create(-2, 5, 0), vector.create(0, -2, 0))";
        let (name, distance, _) = hit(&mut simulation, crate_ray).expect("it hit the crate");
        assert_eq!(name, "crate");
        assert!(near(distance, 1.375), "{distance}");

        // Across to the wall's side, at 2, from inside the walker, which it starts in.
        let across = "world:ray(vector.create(0, 0.5, 0), vector.create(1, 0, 0)";
        let (name, distance, at) = hit(&mut simulation, &format!("{across})")).unwrap();
        assert_eq!(name, "walker");
        assert!(distance == 0.0 && at[3..] == [0.0; 3], "{distance}, {at:?}");
        let except = format!("{across}, {{ except = {{ walker }} }})");
        let (name, distance, at) = hit(&mut simulation, &except).expect("it hit the wall");
        assert_eq!(name, "wall");
        assert!(near(distance, 2.0), "{distance}");
        assert!(near_all(at, [2.0, 0.5, 0.0, -1.0, 0.0, 0.0]), "{at:?}");
        // Not as far as it, or past what it goes through.
        let short = format!("{across}, {{ except = walker, distance = 1.5 }})");
        assert_eq!(hit(&mut simulation, &short), None);
        let through = format!("{across}, {{ except = {{ walker, view:find('wall') }} }})");
        assert_eq!(hit(&mut simulation, &through), None);

        // A world with no nodes hits nothing.
        let empty =
            "require('@wingine').physics.world_3d():ray(vector.zero, vector.create(0, -1, 0))";
        assert_eq!(hit(&mut simulation, empty), None);
    }

    #[test]
    fn overlaps_find_the_nodes_whose_bodies_they_touch() {
        let mut simulation = pen("physics_3d_overlaps");
        simulation.exec(NAMES);
        let names = |simulation: &mut Simulation<LuauGame>, overlap: &str| -> String {
            simulation.eval(&format!("names({overlap})"))
        };
        let around_crate = "world:overlap_ball(vector.create(-2, 2, 0), 0.5)";
        assert_eq!(names(&mut simulation, around_crate), "crate");
        // In the order they were added.
        let wide = "world:overlap_ball(vector.create(0, 0.5, 0), 3";
        assert_eq!(
            names(&mut simulation, &format!("{wide})")),
            "floor wall crate walker"
        );
        let but = format!("{wide}, {{ except = {{ view:find('floor'), walker }} }})");
        assert_eq!(names(&mut simulation, &but), "wall crate");
        // A box, its corners either way round.
        let across_wall =
            "world:overlap_box(vector.create(3, 0.5, 1), vector.create(1.5, 1.5, -1))";
        assert_eq!(names(&mut simulation, across_wall), "wall");
        let over = "world:overlap_box(vector.create(-1, 3, -1), vector.create(1, 4, 1))";
        assert_eq!(names(&mut simulation, over), "");

        // They see nodes where scripts have put them since the last step.
        simulation.exec("crate:set_position_3d(vector.create(5, 5, 5))");
        let moved = "world:overlap_ball(vector.create(5, 5, 5), 0.1)";
        assert_eq!(names(&mut simulation, moved), "crate");
    }

    /// A 3D view of `count` boxes half a unit across, `box0` and on, scattered by `seed` over 20
    /// by 20 and up to 4 up, tagged by turns with nothing, `a`, `b`, and both; a floor; and
    /// `holder`, tagged `a`, with `held`, an untagged box, in it.
    fn tagged_boxes(seed: u64, count: usize) -> String {
        let mut state = seed;
        let mut roll = move || {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (state >> 40) as f32 / (1u64 << 24) as f32
        };
        let mut boxes = String::new();
        for i in 0..count {
            let (x, y, z) = (roll() * 20.0 - 10.0, roll() * 4.0, roll() * 20.0 - 10.0);
            let tags = [
                "",
                r#", tags = { "a" }"#,
                r#", tags = { "b" }"#,
                r#", tags = { "a", "b" }"#,
            ][i % 4];
            boxes += &format!(
                r#"{{ name = "box{i}", kind = "mesh", shape = "cuboid", x = {x}, y = {y}, z = {z}, size = {{ 0.5, 0.5, 0.5 }}{tags} }},
                "#
            );
        }
        format!(
            r##"return {{
    format = 2,
    children = {{
        {{
            name = "view", kind = "view3d", width = 0, height = 0, stretch = {{ 1, 1 }},
            camera = {{ position = {{ 0, 4, 8 }}, target = {{ 0, 0, 0 }} }},
            children = {{
                {{ name = "floor", kind = "mesh", shape = "cuboid", y = -0.5, size = {{ 30, 1, 30 }} }},
                {boxes}
                {{
                    name = "holder", kind = "node", x = 11, tags = {{ "a" }},
                    children = {{ {{ name = "held", kind = "mesh", shape = "cuboid", y = 1, size = {{ 0.5, 0.5, 0.5 }} }} }},
                }},
            }},
        }},
    }},
}}"##
        )
    }

    /// Luau that compares queries passing by `except_tagged` with the same queries passing by
    /// `except` every node with those tags, in `world`, of `view`: `check(rays)` casts `rays`
    /// rays, balls and boxes from places a seed picks, and returns how many differed, and how
    /// many passing by tag found something other than passing nothing, which says the check
    /// passed something.
    const COMPARE: &str = "seed = 7
        function roll()
            seed = (seed * 1103515245 + 12345) % 2147483648
            return seed / 2147483648
        end
        function tagged(tags, also)
            local found = {}
            for _, tag in tags do
                for _, node in view:tagged(tag) do
                    table.insert(found, node)
                end
            end
            if also then
                table.insert(found, also)
            end
            return found
        end
        function same(a, b)
            if a == nil or b == nil then
                return a == b
            end
            return a.node == b.node and a.distance == b.distance and a.point == b.point
                and a.normal == b.normal
        end
        function listed(nodes)
            local found = {}
            for _, node in nodes do
                table.insert(found, node:path())
            end
            return table.concat(found, ' ')
        end
        function check(rays)
            local differed, passed = 0, 0
            local also = view:find('box0')
            for _ = 1, rays do
                local origin = vector.create(roll() * 24 - 12, roll() * 5, roll() * 24 - 12)
                local way = vector.normalize(vector.create(roll() * 2 - 1, roll() * 2 - 1, roll() * 2 - 1))
                for _, tags in { { 'a' }, { 'b' }, { 'a', 'b' } } do
                    for _, with in { false, true } do
                        local one = if with then also else nil
                        local by_tag = { except = one, except_tagged = tags }
                        local by_list = { except = tagged(tags, one) }
                        local hit = world:ray(origin, way, by_tag)
                        differed += if same(hit, world:ray(origin, way, by_list)) then 0 else 1
                        passed += if same(hit, world:ray(origin, way)) then 0 else 1
                        local ball = listed(world:overlap_ball(origin, 2, by_tag))
                        differed += if ball == listed(world:overlap_ball(origin, 2, by_list)) then 0 else 1
                        passed += if ball == listed(world:overlap_ball(origin, 2)) then 0 else 1
                        local low, high = origin - vector.create(2, 1, 2), origin + vector.create(2, 1, 2)
                        local box = listed(world:overlap_box(low, high, by_tag))
                        differed += if box == listed(world:overlap_box(low, high, by_list)) then 0 else 1
                    end
                end
            end
            return differed, passed
        end";

    /// The tagged boxes' scene, `seed`'s, loaded as `boxes` with its view `view`, the floor in
    /// `world`, and [`COMPARE`]'s `check`.
    fn boxes(test: &str, seed: u64) -> Simulation<LuauGame> {
        let main = "local wg = require('@wingine')
            boxes = wg.scene.load('boxes.scene.luau')
            view = boxes:find('view')
            world = wg.physics.world_3d()
            world:add(view:find('floor'))";
        let scene = tagged_boxes(seed, 40);
        let folder = game(test, &[("boxes.scene.luau", &scene), ("main.luau", main)]);
        let mut simulation = simulation(&folder);
        simulation.exec(COMPARE);
        simulation
    }

    #[test]
    fn queries_pass_tagged_bodies_as_they_pass_a_list_of_them() {
        for seed in [1, 2, 3] {
            let mut simulation = boxes(&format!("physics_3d_tagged_{seed}"), seed);
            // Half the boxes, then the tags are first named.
            simulation.exec(
                "for i = 0, 19 do
                    world:add(view:find('box' .. i))
                end",
            );
            let (differed, passed): (u32, u32) = simulation.eval("check(20)");
            assert_eq!(differed, 0, "seed {seed}, named with half the boxes");
            assert!(passed > 0, "seed {seed}: nothing was passed");
            // The rest, after: each given its bits as it's added. And the untagged box held by
            // a node tagged `a`, which isn't passed by `a`.
            simulation.exec(
                "for i = 20, 39 do
                    world:add(view:find('box' .. i))
                end
                world:add(view:find('holder/held'))",
            );
            let (differed, passed): (u32, u32) = simulation.eval("check(20)");
            assert_eq!(differed, 0, "seed {seed}, added after");
            assert!(passed > 0, "seed {seed}: nothing was passed after");
            // A body replaced, as solid as a box, and a copy of a tagged box with its tags.
            simulation.exec(
                "world:add(view:find('box1'), { shape = 'box' })
                local copy = view:add(view:find('box3'), 'copy')
                copy:set_position_3d(vector.create(0, 1, 0))
                world:add(copy)",
            );
            let (differed, _): (u32, u32) = simulation.eval("check(20)");
            assert_eq!(differed, 0, "seed {seed}, replaced and copied");
        }

        // What's held by a node with the tag isn't passed by it.
        let mut simulation = boxes("physics_3d_tagged_held", 1);
        simulation.exec("world:add(view:find('holder/held'))");
        let name: Option<String> = simulation.eval(
            "(function()
                local hit = world:ray(vector.create(11, 5, 0), vector.create(0, -1, 0), { except_tagged = { 'a' } })
                return hit and hit.node:name()
            end)()",
        );
        assert_eq!(name.as_deref(), Some("held"));
    }

    #[test]
    fn a_tagged_body_is_passed_by_its_tag_after_it_is_reshaped() {
        let mut simulation = boxes("physics_3d_tagged_reshaped", 1);
        simulation.exec(
            "lifted = view:find('box1')
            lifted:set_position_3d(vector.create(0, 2, 0))
            world:add(lifted)",
        );
        let down = "world:ray(vector.create(0, 5, 0), vector.create(0, -1, 0)";
        let distance = |simulation: &mut Simulation<LuauGame>, options: &str| -> (String, f32) {
            simulation.eval(&format!(
                "(function()
                    local hit = {down}{options})
                    return hit.node:name(), hit.distance
                end)()"
            ))
        };
        assert_eq!(
            distance(&mut simulation, ", { except_tagged = { 'a' } }").0,
            "floor"
        );
        let (name, before) = distance(&mut simulation, "");
        assert_eq!(name, "box1");
        // Stretched, it's made a new collider, and keeps its tags.
        simulation.exec("lifted:set_scale_3d(4)");
        let (name, after) = distance(&mut simulation, "");
        assert_eq!(name, "box1");
        assert!(after < before - 0.5, "reshaped: {before}, then {after}");
        assert_eq!(
            distance(&mut simulation, ", { except_tagged = { 'a' } }").0,
            "floor"
        );
    }

    #[test]
    fn a_tag_first_named_after_a_node_is_removed_passes_what_is_left() {
        let mut simulation = boxes("physics_3d_tagged_removed", 1);
        // Two boxes tagged `b`, one over the other; the lower one goes, and the next thing
        // asked is a query naming `b` for the first time.
        simulation.exec(
            "upper, lower = view:find('box2'), view:find('box6')
            upper:set_position_3d(vector.create(0, 3, 0))
            lower:set_position_3d(vector.create(0, 1.5, 0))
            world:add(upper)
            world:add(lower)
            world:ray(vector.create(0, 5, 0), vector.create(0, -1, 0))
            lower:remove()",
        );
        let name: String = simulation.eval(
            "world:ray(vector.create(0, 5, 0), vector.create(0, -1, 0), { except_tagged = { 'b' } }).node:name()",
        );
        assert_eq!(name, "floor");
        let name: String = simulation
            .eval("world:ray(vector.create(0, 5, 0), vector.create(0, -1, 0)).node:name()");
        assert_eq!(name, "box2");
    }

    #[test]
    fn tags_past_the_ones_with_bits_are_passed_the_same() {
        let mut simulation = boxes("physics_3d_tagged_past", 2);
        simulation.exec(
            "for i = 0, 39 do
                world:add(view:find('box' .. i))
            end",
        );
        // 128 tags named first, which nothing has, take every bit: `a` and `b` come after.
        simulation.exec(
            "for i = 1, 128 do
                world:ray(vector.create(0, 5, 0), vector.create(0, -1, 0), { except_tagged = { 'none' .. i } })
            end",
        );
        let (differed, passed): (u32, u32) = simulation.eval("check(20)");
        assert_eq!(differed, 0, "past the bits");
        assert!(passed > 0, "nothing was passed");
        // The 128th, and a 129th named among them, the same.
        let (differed, _): (u32, u32) = simulation.eval(
            "(function()
                local differed = 0
                local down = vector.create(0, -1, 0)
                for i = 0, 39 do
                    local node = view:find('box' .. i)
                    local over = node:position_3d() + vector.create(0, 3, 0)
                    for _, tags in { { 'none128', 'a' }, { 'a', 'none128' }, { 'none129', 'b' } } do
                        local by_tag = world:ray(over, down, { except_tagged = tags })
                        differed += if same(by_tag, world:ray(over, down, { except = tagged(tags) })) then 0 else 1
                    end
                end
                return differed, 0
            end)()",
        );
        assert_eq!(differed, 0, "at the boundary");
    }

    #[test]
    fn except_tagged_is_a_list_of_tags() {
        let mut simulation = pen("physics_3d_tagged_errors");
        let error = |simulation: &mut Simulation<LuauGame>, code: &str| -> String {
            simulation.eval(&format!(
                "tostring(select(2, pcall(function() {code} end)))"
            ))
        };
        let down = "world:ray(vector.zero, vector.create(0, -1, 0)";
        for (code, expected) in [
            (
                format!("{down}, {{ except_tagged = 'a' }})"),
                "not a string",
            ),
            (
                format!("{down}, {{ except_tagged = {{ 'a', 3 }} }})"),
                "holding a number",
            ),
            (
                "world:overlap_ball(vector.zero, 1, { except_tagged = walker })".to_string(),
                "not a userdata",
            ),
        ] {
            let err = error(&mut simulation, &code);
            assert!(
                err.contains("`except_tagged` is a list of tags"),
                "{code}: {err}"
            );
            assert!(err.contains(expected), "{code}: {err}");
        }
    }

    #[test]
    fn sensors_say_what_is_in_them_and_stop_nothing() {
        let mut simulation = pen("physics_3d_sensors");
        simulation.exec(NAMES);
        // A kinematic sensor carried by the group, held up in the air.
        simulation.exec(
            "block = view:find('group/block')
            view:find('group'):set_position_3d(vector.create(-4, 1, 0))
            world:add(block, { sensor = true, body = 'kinematic', shape = 'box' })",
        );
        assert_eq!(simulation.eval::<String>("names(world:inside(block))"), "");
        // The walker put in it is in it at once.
        simulation.exec("walker:set_position_3d(vector.create(-4, 0.5, 0))");
        assert_eq!(
            simulation.eval::<String>("names(world:inside(block))"),
            "walker"
        );
        // Carried around the crate, which then falls through it to the floor.
        simulation.exec("view:find('group'):set_position_3d(vector.create(-2, 1.75, 0))");
        assert_eq!(
            simulation.eval::<String>("names(world:inside(block))"),
            "crate"
        );
        simulation.exec("for _ = 1, 90 do world:step(1 / 60) end");
        assert!(near(simulation.eval("crate:position_3d().y"), 0.25));
        assert_eq!(simulation.eval::<String>("names(world:inside(block))"), "");
        // Rays and overlaps don't find it.
        let down = "world:ray(vector.create(-2, 5, 0), vector.create(0, -1, 0))";
        let (name, _, _) = hit(&mut simulation, down).unwrap();
        assert_eq!(name, "crate");
        let around = "names(world:overlap_ball(vector.create(-2, 2, 0), 0.1))";
        assert_eq!(simulation.eval::<String>(around), "");

        // A fixed one is a hull by default, and the walker walks into it, past where the wall
        // stopped it.
        simulation.exec(
            "world:add(view:find('wall'), { sensor = true })
            walker:set_position_3d(vector.create(0, 0.002, 0))",
        );
        let (feet, _) = walk(&mut simulation, "vector.create(0.05, -0.01, 0)", 50);
        assert!(near(feet[0], 2.5), "{feet:?}");
        // The floor it stands on touches it too.
        assert_eq!(
            simulation.eval::<String>("names(world:inside(view:find('wall')))"),
            "floor walker"
        );
    }

    #[test]
    fn queries_say_what_is_wrong() {
        let mut simulation = pen("physics_3d_query_errors");
        let error = |simulation: &mut Simulation<LuauGame>, code: &str| {
            simulation.try_exec(code).unwrap_err().to_string()
        };
        let down = "vector.create(0, -1, 0)";
        let err = error(&mut simulation, "world:ray(vector.zero, vector.zero)");
        assert!(err.contains("can't be zero"), "{err}");
        let err = error(
            &mut simulation,
            &format!("world:ray(vector.zero, {down}, {{ distance = -1 }})"),
        );
        assert!(err.contains("0 or more"), "{err}");
        let err = error(
            &mut simulation,
            &format!("world:ray(vector.zero, {down}, {{ except = 5 }})"),
        );
        assert!(err.contains("a node or a list of nodes"), "{err}");
        let err = error(&mut simulation, "world:overlap_ball(vector.zero, 0)");
        assert!(err.contains("more than 0"), "{err}");
        let err = error(&mut simulation, "world:inside(crate)");
        assert!(err.contains("isn't a sensor"), "{err}");
        let err = error(
            &mut simulation,
            "world:add(view:find('group/block'), { sensor = true, body = 'dynamic' })",
        );
        assert!(err.contains("doesn't fall"), "{err}");
        let err = error(
            &mut simulation,
            "world:add(view:find('wall'), { sensor = true, shape = 'triangles' })",
        );
        assert!(err.contains("triangles aren't"), "{err}");
        let err = error(
            &mut simulation,
            "world:add(walker, { sensor = true, character = { radius = 0.2, height = 1 } })",
        );
        assert!(err.contains("can't be a sensor"), "{err}");
    }

    #[test]
    fn views_cast_rays_through_points_of_the_scene() {
        let mut simulation = pen("physics_3d_view_rays");
        // Through the middle of the canvas, which the view fills, to the camera's target.
        simulation.exec(
            "local wg = require('@wingine')
            local width, height = wg.graphics.size()
            middle_x, middle_y = width / 2, height / 2
            origin, direction = view:ray(middle_x, middle_y)",
        );
        let (x, y, z): (f32, f32, f32) = simulation.eval("direction.x, direction.y, direction.z");
        let length = 5.0_f32.sqrt();
        assert!(
            near(x, 0.0) && near(y, -1.0 / length) && near(z, -2.0 / length),
            "{x}, {y}, {z}"
        );
        // Where it meets the floor is what's picked there.
        let ray = "world:ray(origin, direction, { except = walker })";
        let (name, _, at) = hit(&mut simulation, ray).expect("it hit the floor");
        assert_eq!(name, "floor");
        assert!(near_all(at, [0.0, 0.0, 0.0, 0.0, 1.0, 0.0]), "{at:?}");
        assert!(simulation.eval::<bool>("view:pick(middle_x, middle_y)[1] == view:find('floor')"));
        // Nothing outside the view, and only views cast them.
        assert!(simulation.eval::<bool>("view:ray(-10, -10) == nil"));
        let err = simulation
            .try_exec("walker:ray(0, 0)")
            .unwrap_err()
            .to_string();
        assert!(err.contains("which has no camera"), "{err}");
    }

    /// A 3D view of some grounds, for worlds that follow many nodes: a floor and a wall, four crates,
    /// one with a lid; a group `yard` holding a post, a gate, a load and a nook with a stone in
    /// it; a turned group with a box; a `room` of three blocks to copy into `rooms`; and a walker
    /// with a pack beside it.
    const GROUNDS: &str = r##"return {
    format = 2,
    children = {
        {
            name = "view", kind = "view3d", width = 0, height = 0, stretch = { 1, 1 },
            camera = { position = { 0, 6, 12 }, target = { 0, 0, 0 } },
            children = {
                { name = "floor", kind = "mesh", shape = "cuboid", y = -0.5, size = { 40, 1, 40 } },
                { name = "wall", kind = "mesh", shape = "cuboid", x = 4.25, y = 1, size = { 0.5, 2, 40 } },
                { name = "crate_1", kind = "mesh", shape = "cuboid", x = -2, y = 0.5, size = { 0.5, 0.5, 0.5 } },
                { name = "crate_2", kind = "mesh", shape = "cuboid", x = -2, y = 1.25, size = { 0.5, 0.5, 0.5 } },
                {
                    name = "crate_3", kind = "mesh", shape = "cuboid", x = -1.75, y = 2.5, size = { 0.5, 0.5, 0.5 },
                    children = {
                        { name = "lid", kind = "mesh", shape = "cuboid", y = 0.3, size = { 0.5, 0.1, 0.5 } },
                    },
                },
                { name = "crate_4", kind = "mesh", shape = "cuboid", x = 1, y = 3, z = 1, size = { 0.5, 0.5, 0.5 } },
                {
                    name = "yard", kind = "node", x = -6,
                    children = {
                        { name = "post", kind = "mesh", shape = "cuboid", y = 0.5, size = { 0.5, 1, 0.5 } },
                        { name = "gate", kind = "mesh", shape = "cuboid", x = 1, y = 0.5, size = { 0.5, 1, 0.5 } },
                        { name = "load", kind = "mesh", shape = "cuboid", y = 1, z = 1.5, size = { 0.5, 0.5, 0.5 } },
                        {
                            name = "nook", kind = "node", z = -2,
                            children = {
                                { name = "stone", kind = "mesh", shape = "cuboid", y = 0.25, size = { 0.5, 0.5, 0.5 } },
                            },
                        },
                    },
                },
                {
                    name = "turned", kind = "node", z = -5, yaw = 0.5,
                    children = {
                        { name = "box", kind = "mesh", shape = "cuboid", y = 0.25, size = { 0.5, 0.5, 0.5 } },
                    },
                },
                {
                    name = "room", kind = "node", x = 100,
                    children = {
                        { name = "a", kind = "mesh", shape = "cuboid", y = 0.5, size = { 1, 1, 1 } },
                        { name = "b", kind = "mesh", shape = "cuboid", x = 1.5, y = 0.25, size = { 0.5, 0.5, 0.5 } },
                        { name = "c", kind = "mesh", shape = "cuboid", y = 2, z = 1.5, size = { 0.5, 0.5, 0.5 } },
                    },
                },
                { name = "rooms", kind = "node", z = 6 },
                {
                    name = "walker", kind = "node", y = 0.002,
                    children = {
                        { name = "pack", kind = "mesh", shape = "cuboid", x = 0.8, y = 0.25, size = { 0.5, 0.5, 0.5 } },
                    },
                },
            },
        },
    },
}"##;

    /// The grounds' game: its world, and `run(steps)`, which changes the grounds at random by the
    /// seed in `state`, walks the walker and steps the world, and returns everything asked of
    /// the world on the way, as numbers: what `velocity` and `is_resting` say as `walk` and
    /// `step` return, before anything is asked that follows the nodes, where nodes then are, and
    /// what rays and overlaps find.
    const GROUNDS_GAME: &str = r#"local wg = require("@wingine")
        
        yard_scene = wg.scene.load('grounds.scene.luau')
        view = yard_scene:find('view')
        walker = view:find('walker')
        pack = view:find('walker/pack')
        yard = view:find('yard')
        rooms = view:find('rooms')
        world = wg.physics.world_3d()
        world:add(view:find('floor'))
        world:add(view:find('wall'))
        crates = {}
        for i = 1, 4 do
            crates[i] = view:find('crate_' .. i)
            world:add(crates[i], { body = 'dynamic', shape = 'box' })
        end
        world:add(view:find('crate_3/lid'), { shape = 'box' })
        world:add(view:find('yard/post'))
        world:add(view:find('yard/gate'), { body = 'kinematic', shape = 'box' })
        world:add(view:find('yard/load'), { body = 'dynamic', shape = 'box' })
        world:add(view:find('yard/nook/stone'), { shape = 'box' })
        world:add(view:find('turned/box'), { shape = 'box' })
        world:add(walker, { character = { radius = 0.2, height = 1 } })
        world:add(pack, { body = 'dynamic', shape = 'box' })

        state = 1
        made = 0
        -- The rooms there are, each `{ node, a, b, c }`, a part `false` once it has no body.
        built = {}

        -- A whole number from 0 to `n - 1`, by Lehmer's generator, exact in doubles.
        local function roll(n)
            state = state * 48271 % 2147483647
            return state % n
        end

        local results = {}
        local function note(...)
            for _, value in { ... } do
                table.insert(results, if value == true then 1 elseif value == false then 0 else value)
            end
        end

        local function code(name)
            local sum = 0
            for i = 1, #name do
                sum = (sum * 31 + string.byte(name, i)) % 1000003
            end
            return sum
        end

        -- Every node with a body that moves, in a fixed order.
        local function movers()
            local found = { walker, pack, view:find('yard/gate'), view:find('yard/load') }
            for _, crate in crates do
                table.insert(found, crate)
            end
            for _, room in built do
                if room.c then
                    table.insert(found, room.c)
                end
            end
            return found
        end

        -- What the world says without following its nodes.
        local function unfollowed()
            for _, node in movers() do
                local velocity = world:velocity(node)
                note(velocity.x, velocity.y, velocity.z, world:is_resting(node))
            end
        end

        local function placed()
            for _, node in movers() do
                local at = node:position_3d()
                local yaw, pitch, roll_ = node:orientation()
                note(at.x, at.y, at.z, yaw, pitch, roll_)
            end
        end

        local function ask()
            local from = vector.create(roll(41) / 2 - 10, 8, roll(41) / 2 - 10)
            local hit = world:ray(from, vector.create(0, -1, 0))
            note(hit ~= nil)
            if hit then
                note(code(hit.node:name()), hit.distance, hit.point.x, hit.point.y, hit.point.z)
            end
            local across = world:ray(
                vector.create(-12, 0.5, roll(21) / 2 - 5),
                vector.create(1, 0, 0),
                { except = walker }
            )
            note(across ~= nil)
            if across then
                note(code(across.node:name()), across.distance)
            end
            local middle = vector.create(roll(17) / 2 - 6, 0.5, roll(17) / 2 - 2)
            for _, node in world:overlap_ball(middle, 2.5) do
                note(code(node:name()))
            end
            note(-1)
        end

        local changes = {
            function()
                yard:set_position_3d(vector.create(-6 + roll(9) / 4, 0, roll(9) / 4 - 1))
            end,
            function()
                view:find('turned'):set_orientation(roll(13) / 8)
            end,
            function()
                view:find('yard/nook'):set_position_3d(vector.create(roll(5) / 4, 0, -2 - roll(5) / 4))
            end,
            function()
                local crate = crates[roll(4) + 1]
                crate:set_position_3d(vector.create(roll(9) / 2 - 2, 2 + roll(5) / 2, roll(9) / 2 - 2))
            end,
            -- A room built, its blocks solid: sometimes placed only once they are.
            function()
                if #built >= 6 then
                    return
                end
                made += 1
                local node = rooms:add(view:find('room'), 'room_' .. made)
                local at = vector.create(roll(9) * 2 - 8, 0, roll(5) * 2)
                local late = roll(2) == 0
                if not late then
                    node:set_position_3d(at)
                end
                local room = { node = node, a = node:find('a'), b = node:find('b'), c = node:find('c') }
                world:add(room.a)
                world:add(room.b, { body = 'kinematic', shape = 'box' })
                world:add(room.c, { body = 'dynamic', shape = 'box' })
                if late then
                    node:set_position_3d(at)
                end
                table.insert(built, room)
            end,
            -- A room gone, bodies and all.
            function()
                if #built == 0 then
                    return
                end
                table.remove(built, roll(#built) + 1).node:remove()
            end,
            -- A block of a room no longer solid.
            function()
                if #built == 0 then
                    return
                end
                local room = built[roll(#built) + 1]
                local part = ({ 'a', 'b', 'c' })[roll(3) + 1]
                if room[part] then
                    world:remove(room[part])
                    room[part] = false
                end
            end,
            -- Changes that place nothing.
            function()
                view:set_camera({ position = vector.create(roll(5), 6, 12), target = vector.zero })
                crates[roll(4) + 1]:set_visible(roll(2) == 0)
            end,
            function()
                walker:set_position_3d(vector.create(roll(9) / 2 - 3, 0.002, roll(9) / 2 - 2))
            end,
            function()
                world:push(crates[roll(4) + 1], vector.create(roll(5) / 8 - 0.25, roll(3) / 8, roll(5) / 8 - 0.25))
            end,
            function()
                rooms:set_position_3d(vector.create(roll(5) / 2 - 1, 0, 6 + roll(5) / 2))
            end,
            -- A block of a room given another body, or one again.
            function()
                if #built == 0 then
                    return
                end
                local room = built[roll(#built) + 1]
                local node = room.node:find('b')
                world:add(node, if roll(2) == 0 then { shape = 'box' } else { body = 'kinematic', shape = 'box' })
                room.b = node
            end,
            -- The group of rooms moved, and a body added in it before anything is asked.
            function()
                if #built == 0 then
                    return
                end
                rooms:set_position_3d(vector.create(roll(5) / 2 - 1, 0, 6 + roll(5) / 2))
                local room = built[roll(#built) + 1]
                world:add(room.node:find('a'))
                room.a = room.node:find('a')
            end,
        }

        function run(steps)
            results = {}
            for _ = 1, steps do
                for _ = 1, 1 + roll(3) do
                    changes[roll(#changes) + 1]()
                    if roll(3) == 0 then
                        ask()
                    end
                end
                local moved, grounded =
                    world:walk(walker, vector.create((roll(5) - 2) / 40, -0.01, (roll(5) - 2) / 40))
                note(moved.x, moved.y, moved.z, grounded)
                unfollowed()
                world:step(1 / 60)
                unfollowed()
                placed()
                if roll(2) == 0 then
                    ask()
                end
            end
            return results
        end
    "#;

    /// The grounds' game, loaded.
    fn grounds(test: &str) -> Simulation<LuauGame> {
        let folder = game(
            test,
            &[("grounds.scene.luau", GROUNDS), ("main.luau", GROUNDS_GAME)],
        );
        let mut simulation = simulation(&folder);
        simulation.step();
        simulation
    }

    /// What three hundred steps of the grounds from `seed` come to, a hash of the bits of each
    /// hundred's answers after the one before's.
    fn grounds_run(seed: u32) -> [u64; 3] {
        let mut simulation = grounds(&format!("physics_3d_grounds_{seed}"));
        simulation.exec(&format!("state = {seed}"));
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        let hashes = [(); 3].map(|()| {
            let results: Vec<f64> = simulation.eval("run(100)");
            assert!(results.len() > 5000, "{}", results.len());
            for value in results {
                hash = (hash ^ value.to_bits()).wrapping_mul(0x100_0000_01b3);
            }
            hash
        });
        // Rooms came and went on the way.
        let (made, standing): (u32, u32) = simulation.eval("made, #built");
        assert!(made > 20 && standing < made, "{made}, {standing}");
        hashes
    }

    /// Worlds follow their nodes by what changed, and these runs were pinned when they read every
    /// node again instead: nodes moved, turned, added and removed at random, bodies added and
    /// removed, and everything a world can be asked hashed, bit for bit. A change to how worlds
    /// follow their nodes mustn't change them; one to how bodies move changes these with the
    /// course's and the quarry's. They were pinned again when fixed bodies were posed where
    /// their nodes are: these grounds are of bodies that start out touching, at Rapier's margin
    /// for contacts or flush, which the least change tips one way or the other, so from the
    /// first steps they went otherwise.
    #[test]
    fn worlds_follow_changed_nodes_as_they_followed_every_node() {
        let expected = [
            (
                1,
                [
                    0x98c9_43d3_87c0_61e7,
                    0xa6cb_f752_a348_898d,
                    0x08aa_9c3f_f915_254f,
                ],
            ),
            (
                7,
                [
                    0x8c58_ef88_0fe4_c037,
                    0xb7d4_b763_6d54_ef3d,
                    0x5a0b_6cdc_b5c3_66b7,
                ],
            ),
            (
                2026,
                [
                    0xd8cb_03e6_b99a_bbef,
                    0x6cb3_4ece_cfe3_c4f7,
                    0x6105_9a46_f08d_b017,
                ],
            ),
        ];
        let found = expected.map(|(seed, _)| (seed, grounds_run(seed)));
        assert_eq!(found, expected, "{found:#x?}");
    }

    #[test]
    fn a_walk_wakes_what_is_inside_the_character_before_it_returns() {
        let mut simulation = grounds("physics_3d_wake");
        simulation.exec("for _ = 1, 240 do world:step(1 / 60) end");
        assert!(simulation.eval::<bool>("world:is_resting(pack)"));
        // Nothing is asked between the walk and what `is_resting` says, which follows nothing.
        simulation.exec("world:walk(walker, vector.create(0.05, -0.01, 0))");
        assert!(!simulation.eval::<bool>("world:is_resting(pack)"));
        // A step follows the nodes as it begins, so one put elsewhere wakes it too.
        simulation.exec(
            "for _ = 1, 240 do world:step(1 / 60) end
            rested = world:is_resting(pack)
            walker:set_position_3d(vector.create(1, 0.002, 1))
            world:step(1 / 60)",
        );
        assert!(simulation.eval::<bool>("rested"));
        assert!(!simulation.eval::<bool>("world:is_resting(pack)"));
    }

    /// What the game's `world`, or another it names, keeps to follow its nodes by.
    fn following(simulation: &mut Simulation<LuauGame>, world: &str) -> wingine::lua::Following {
        let world: wingine::lua::mlua::AnyUserData = simulation.eval(world);
        let world = world
            .borrow::<wingine::lua::PhysicsWorld3d>()
            .expect("a 3D physics world");
        world.following()
    }

    /// What a ray straight down from 5 up over `x`, `z` hits first, but the walker, and how far
    /// down.
    fn under(simulation: &mut Simulation<LuauGame>, x: f32, z: f32) -> (String, f32) {
        let ray = format!(
            "world:ray(vector.create({x}, 5, {z}), vector.create(0, -1, 0), {{ except = walker }})"
        );
        let (name, distance, _) = hit(simulation, &ray).expect("the floor is under everything");
        (name, distance)
    }

    #[test]
    fn following_looks_only_at_the_bodies_of_nodes_placed_anew() {
        let mut simulation = grounds("physics_3d_looks");
        // Asked first, the world looks at every body.
        assert_eq!(under(&mut simulation, 8.0, 8.0).0, "floor");
        let all = following(&mut simulation, "world");
        assert_eq!((all.bodies, all.looked), (14, 14));
        let looked = |simulation: &mut Simulation<LuauGame>, change: &str| {
            let before = following(simulation, "world").looked;
            simulation.exec(change);
            under(simulation, 8.0, 8.0);
            following(simulation, "world").looked - before
        };

        // Nothing placed, nodes with no bodies placed, and a node put where it is: no body.
        let nothing =
            "view:set_camera({ position = vector.create(1, 6, 12), target = vector.zero })
            crates[1]:set_visible(false)
            view:find('room'):set_position_3d(vector.create(90, 0, 0))
            view:find('room/a'):set_orientation(1)
            rooms:add(view:find('room'), 'spare'):set_position_3d(vector.create(3, 0, 0))
            yard:set_position_3d(yard:position_3d())";
        assert_eq!(looked(&mut simulation, nothing), 0);
        // A node placed anew: its body, and those inside it, however deep.
        assert_eq!(
            looked(
                &mut simulation,
                "crates[1]:set_position_3d(vector.create(0, 3, 0))"
            ),
            1
        );
        assert_eq!(
            looked(
                &mut simulation,
                "yard:set_position_3d(vector.create(-8, 0, 0))"
            ),
            4
        );
        assert_eq!(under(&mut simulation, -8.0, 0.0), ("post".into(), 4.0));
        assert_eq!(under(&mut simulation, -8.0, -2.0), ("stone".into(), 4.5));
        assert_eq!(under(&mut simulation, -6.0, 0.0).0, "floor");
        let nook = "view:find('yard/nook'):set_position_3d(vector.create(0, 0, -3))";
        assert_eq!(looked(&mut simulation, nook), 1);
        assert_eq!(under(&mut simulation, -8.0, -3.0).0, "stone");
        assert_eq!(
            looked(&mut simulation, "view:find('turned'):set_orientation(1)"),
            1
        );
        // Written many times over, and with another, each body is still looked at once.
        let often = "for i = 1, 5 do
                yard:set_position_3d(vector.create(-8 - i, 0, 0))
                crates[2]:set_visible(true)
            end";
        assert_eq!(looked(&mut simulation, often), 4);
        assert_eq!(under(&mut simulation, -13.0, 0.0).0, "post");
        // A walk follows what it moved, the walker and its pack, and leaves nothing to follow.
        assert_eq!(
            looked(
                &mut simulation,
                "world:walk(walker, vector.create(0.05, -0.01, 0))"
            ),
            2
        );
        // Nor does a body that goes cost the others anything.
        assert_eq!(looked(&mut simulation, "crates[4]:remove()"), 1);
        assert_eq!(following(&mut simulation, "world").bodies, 13);
    }

    #[test]
    fn a_body_added_inside_a_moved_node_leaves_the_others_to_follow_it() {
        let mut simulation = grounds("physics_3d_added_inside");
        // A room in the group of them, at 6 along `z`, its block `a` solid.
        simulation.exec(
            "room = rooms:add(view:find('room'), 'room_1')
            room:set_position_3d(vector.zero)
            world:add(room:find('a'))",
        );
        assert_eq!(under(&mut simulation, 0.0, 6.0), ("a".into(), 4.0));
        // The group moves, and before anything is asked another of its blocks is made solid,
        // where the group now has it.
        simulation.exec(
            "rooms:set_position_3d(vector.create(10, 0, 6))
            world:add(room:find('b'), { shape = 'box' })",
        );
        let before = following(&mut simulation, "world").looked;
        assert_eq!(under(&mut simulation, 10.0, 6.0), ("a".into(), 4.0));
        assert_eq!(under(&mut simulation, 11.5, 6.0), ("b".into(), 4.5));
        assert_eq!(under(&mut simulation, 0.0, 6.0).0, "floor");
        assert_eq!(under(&mut simulation, 1.5, 6.0).0, "floor");
        // Both blocks were looked at, the one there already having moved.
        assert_eq!(following(&mut simulation, "world").looked - before, 2);
    }

    #[test]
    fn a_world_left_behind_by_its_scene_s_changes_follows_every_node() {
        let mut simulation = grounds("physics_3d_left_behind");
        simulation.exec(
            "room = rooms:add(view:find('room'), 'room_1')
            room:set_position_3d(vector.zero)
            world:add(room:find('a'))",
        );
        assert_eq!(under(&mut simulation, 0.0, 6.0).0, "a");
        let bodies = following(&mut simulation, "world").bodies as u64;
        // The group moves, among more changes than a scene keeps.
        let before = following(&mut simulation, "world").looked;
        simulation.exec(
            "rooms:set_position_3d(vector.create(10, 0, 6))
            for _ = 1, 10000 do
                crates[1]:set_visible(true)
            end",
        );
        assert_eq!(under(&mut simulation, 10.0, 6.0).0, "a");
        assert_eq!(following(&mut simulation, "world").looked - before, bodies);
        // Moved back to where it was when the world last followed it by the scene's changes,
        // it's followed there: every body's look took the group's place too.
        let before = following(&mut simulation, "world").looked;
        simulation.exec("rooms:set_position_3d(vector.create(0, 0, 6))");
        assert_eq!(under(&mut simulation, 0.0, 6.0).0, "a");
        assert_eq!(under(&mut simulation, 10.0, 6.0).0, "floor");
        assert_eq!(following(&mut simulation, "world").looked - before, 1);
    }

    #[test]
    fn rooms_that_come_and_go_leave_a_world_as_it_was() {
        let mut simulation = grounds("physics_3d_come_and_go");
        under(&mut simulation, 8.0, 8.0);
        let start = following(&mut simulation, "world");
        simulation.exec(
            "for i = 1, 101 do
                local room = rooms:add(view:find('room'), 'room_' .. i)
                room:set_position_3d(vector.create(i % 5 * 3, 0, 0))
                world:add(room:find('a'))
                world:add(room:find('b'), { body = 'kinematic', shape = 'box' })
                world:add(room:find('c'), { body = 'dynamic', shape = 'box' })
                world:step(1 / 60)
                -- With its node, with the node it's in, and by the world alone.
                if i % 3 == 0 then
                    room:find('a'):remove()
                elseif i % 3 == 1 then
                    world:remove(room:find('b'))
                    world:remove(room:find('a'))
                    world:remove(room:find('c'))
                end
                if i % 2 == 0 then
                    world:step(1 / 60)
                end
                room:remove()
            end",
        );
        // Unasked since the last went, whole, the world still has its three bodies.
        assert_eq!(following(&mut simulation, "world").bodies, start.bodies + 3);
        assert_eq!(under(&mut simulation, 0.0, 6.0).0, "floor");
        let end = following(&mut simulation, "world");
        assert_eq!((end.bodies, end.holders), (start.bodies, start.holders));
    }

    #[test]
    fn worlds_of_one_scene_each_follow_it_at_their_own_pace() {
        let mut simulation = grounds("physics_3d_two_worlds");
        simulation.exec(
            "local wg = require('@wingine')
            other = wg.physics.world_3d()
            other:add(view:find('yard/post'), { shape = 'box' })
            function other_under(x, z)
                local hit = other:ray(vector.create(x, 5, z), vector.create(0, -1, 0))
                return hit and hit.node:name()
            end",
        );
        assert_eq!(
            simulation
                .eval::<Option<String>>("other_under(-6, 0)")
                .as_deref(),
            Some("post")
        );
        // The first follows the yard twice over while the other is asked nothing.
        simulation.exec("yard:set_position_3d(vector.create(-8, 0, 0))");
        assert_eq!(under(&mut simulation, -8.0, 0.0).0, "post");
        simulation.exec("yard:set_position_3d(vector.create(-10, 0, 0))");
        assert_eq!(under(&mut simulation, -10.0, 0.0).0, "post");
        let before = following(&mut simulation, "other").looked;
        assert_eq!(
            simulation
                .eval::<Option<String>>("other_under(-10, 0)")
                .as_deref(),
            Some("post")
        );
        assert_eq!(
            simulation.eval::<Option<String>>("other_under(-6, 0)"),
            None
        );
        assert_eq!(following(&mut simulation, "other").looked - before, 1);
    }

    /// A 3D view to fill with copies of the example props: a template of each, far off, and the
    /// groups their copies go in, one turned and one stretched.
    #[cfg(feature = "models")]
    const COPIES: &str = r##"return {
    format = 2,
    children = {
        {
            name = "view", kind = "view3d", width = 0, height = 0, stretch = { 1, 1 },
            camera = { position = { 0, 8, 14 }, target = { 0, 0, 0 } },
            children = {
                { name = "crate", kind = "model", x = 100, model = "models/crate.glb" },
                { name = "table", kind = "model", x = 100, model = "models/table.glb" },
                { name = "barrel", kind = "model", x = 100, model = "models/barrel.glb" },
                { name = "ground", kind = "node" },
                { name = "things", kind = "node" },
                { name = "terrace", kind = "node", x = 4, z = -6, yaw = 0.25 },
                { name = "skewed", kind = "node", x = 7, z = 2.5, scale_x = 2 },
                { name = "falling", kind = "node" },
                { name = "walker", kind = "node", x = -7, y = 0.002, z = -6.5 },
            },
        },
    },
}"##;

    /// What every game of the copies starts with: the scene, a world, and `copy`, which copies a
    /// template into a group, placed, turned and stretched; and `tiles()`, which lays a floor of
    /// crates stretched into tiles 3 across, their tops at 0, turned by quarter turns, in the
    /// world.
    #[cfg(feature = "models")]
    const COPIES_MAIN: &str = r#"local wg = require("@wingine")
        
        copies_scene = wg.scene.load('copies.scene.luau')
        view = copies_scene:find('view')
        walker = view:find('walker')
        world = wg.physics.world_3d()
        QUARTER = 1.5707964

        function copy(template, parent, name, at, turned, stretched)
            local node = view:find(parent):add(view:find(template), name)
            node:set_position_3d(at)
            local yaw, pitch, roll = table.unpack(turned or { 0, 0, 0 })
            node:set_orientation(yaw, pitch, roll)
            node:set_scale_3d(stretched or vector.one)
            return node
        end

        function tiles()
            for i = 0, 5 do
                for j = 0, 5 do
                    local tile = copy(
                        'crate', 'ground', 'tile_' .. i .. '_' .. j,
                        vector.create(-7.5 + 3 * i, -0.75, -7.5 + 3 * j),
                        { (i + j) % 4 * QUARTER, 0, 0 }, vector.create(4, 1, 4)
                    )
                    world:add(tile)
                end
            end
        end
    "#;

    /// The copies' game, for a run pinned bit for bit: the floor, tables and barrels turned
    /// every way, stretched, mirrored, tilted, and sheared by the group they're in, shaped by
    /// their triangles and otherwise, two sensors, crates and barrels falling onto them, and a
    /// walker. `run(steps)` moves some of them now and then, walks the walker, steps the world,
    /// and returns everything asked of it on the way, as numbers.
    #[cfg(feature = "models")]
    const COPIES_GAME: &str = r#"
        step = 0
        tiles()

        things = {}
        local function thing(template, name, at, turned, stretched, options)
            things[name] = copy(template, 'things', name, at, turned, stretched)
            world:add(things[name], options)
        end
        thing('table', 't1', vector.create(-6, 0, -2))
        thing('table', 't2', vector.create(-3, 0, -2), { QUARTER, 0, 0 })
        thing('table', 't3', vector.create(0, 0, -2), { 2 * QUARTER, 0, 0 })
        thing('table', 't4', vector.create(3, 0, -2), { 0.3, 0, 0 })
        thing('table', 't5', vector.create(-6, 0, 2), { 1.1, 0, 0 }, vector.create(1.5, 1, 1))
        thing('table', 't6', vector.create(-3, 0, 2), nil, vector.create(1, 2, 1))
        thing('table', 't7', vector.create(0, 0, 2), { 3 * QUARTER, 0, 0 }, vector.create(-1, 1, 1))
        thing('table', 't8', vector.create(3, 0.05, 2), { 0.7, 0.15, -0.1 })
        thing('barrel', 'b1', vector.create(-7, 0, 6))
        thing('barrel', 'b2', vector.create(-4, 0, 6.2), { 0.4, 0, 0 })
        thing('barrel', 'b3', vector.create(-1, 0, 6.5), nil, nil, { shape = 'hull' })
        thing('barrel', 'b4', vector.create(2, 0, 6), { 0.9, 0, 0 }, nil, { shape = 'box' })
        thing('barrel', 'b5', vector.create(5, 0, 6.1), nil, nil, { shape = 'ball' })
        thing('barrel', 'b6', vector.create(7.5, 0, -7.5), { 2 * QUARTER, 0, 0 }, vector.create(1.5, 1.5, 1.5))
        thing('crate', 'ramp', vector.create(7, -0.3, -2), { -QUARTER, 0.25, 0 }, vector.create(2, 0.6, 4))
        thing('crate', 'pit', vector.create(-1.5, 0, 4.2), nil, vector.create(2, 1, 2), { sensor = true, shape = 'box' })
        thing('barrel', 'gate', vector.create(-6, 0, 0), nil, nil, { sensor = true, body = 'kinematic' })

        local terrace = {
            copy('table', 'terrace', 'top', vector.zero),
            copy('barrel', 'terrace', 'keg', vector.create(1.2, 0, 0.3)),
            copy('crate', 'terrace', 'box', vector.create(-1, 0, 0.2), { 0.5, 0, 0 }),
        }
        for _, node in terrace do
            world:add(node)
        end
        world:add(copy('barrel', 'skewed', 'skew', vector.zero, { 0.7, 0, 0 }))

        falling = {}
        for i = 1, 9 do
            local template = if i <= 6 then 'crate' else 'barrel'
            local at = vector.create(-6.2 + (i - 1) % 6 * 3.05, 1.5 + i * 0.4, if i <= 6 then -1.9 else 5.5)
            if i == 6 then
                at = vector.create(-3.1, 2.5, 2.1)
            end
            falling[i] = copy(template, 'falling', 'falling_' .. i, at, { i * 0.3, i * 0.1, 0 })
            world:add(falling[i], { body = 'dynamic', shape = if i <= 6 then 'box' else 'hull' })
        end
        world:add(walker, { character = { radius = 0.3, height = 1.6 } })
        movers = table.clone(falling)
        table.insert(movers, walker)

        local results = {}
        local function note(...)
            for _, value in { ... } do
                table.insert(results, if value == true then 1 elseif value == false then 0 else value)
            end
        end

        local function code(name)
            local sum = 0
            for i = 1, #name do
                sum = (sum * 31 + string.byte(name, i)) % 1000003
            end
            return sum
        end

        local function noted_hit(hit)
            note(hit ~= nil)
            if hit then
                local p, n = hit.point, hit.normal
                note(code(hit.node:name()), hit.distance, p.x, p.y, p.z, n.x, n.y, n.z)
            end
        end

        local function noted_nodes(nodes)
            for _, node in nodes do
                note(code(node:name()))
            end
            note(-1)
        end

        -- Queries of what's fixed pass what moves, which tumbles otherwise for the least change.
        local function ask()
            local still = { except = movers }
            for i = 0, 23 do
                local x = -8.3 + 0.73 * i
                local z = -7.9 + (step * 0.37 + i * 1.13) % 15.8
                noted_hit(world:ray(vector.create(x, 5, z), vector.create(0, -1, 0), still))
            end
            for i = 0, 5 do
                local z = -6.8 + i * 2.31 + step % 7 * 0.05
                noted_hit(world:ray(vector.create(-9, 0.3 + i % 2 * 0.17, z), vector.create(1, 0, 0.05 * (i - 2)), still))
            end
            noted_hit(world:ray(vector.create(8.5, 3, -8.5), vector.create(-1, -0.4, 1), { distance = 20, except = movers }))
            local around = vector.create(-6.03 + step % 13, 0.6, -2.03 + step % 5)
            noted_nodes(world:overlap_ball(around, 1.2, still))
            noted_nodes(world:overlap_ball(vector.create(3, 0.4, 2), 0.9, still))
            noted_nodes(world:overlap_box(vector.create(-4.03, 0.02, 5), vector.create(0.47 + step % 3, 1, 7), still))
            noted_nodes(world:inside(things.pit))
            noted_nodes(world:inside(things.gate))
        end

        local function placed()
            for _, node in falling do
                local at = node:position_3d()
                local yaw, pitch, roll = node:orientation()
                note(at.x, at.y, at.z, yaw, pitch, roll, world:is_resting(node))
            end
        end

        local WALKS = {
            vector.create(0.04, -0.01, 0),
            vector.create(0, -0.01, 0.04),
            vector.create(-0.03, -0.01, 0.01),
            vector.create(0.02, -0.01, -0.035),
        }

        function run(steps)
            results = {}
            for _ = 1, steps do
                step += 1
                if step % 60 == 0 then
                    local k = step // 60
                    view:find('terrace'):set_position_3d(vector.create(4 + 0.25 * k, 0, -6))
                    view:find('terrace'):set_orientation(0.25 + 0.1 * k)
                end
                if step == 90 then
                    things.t6:set_scale_3d(vector.create(1, 1.5, 1))
                end
                if step == 140 then
                    things.t7:set_orientation(0.6)
                end
                if step == 200 then
                    world:remove(things.t1)
                end
                if step == 230 then
                    world:add(things.t1)
                end
                if step % 100 == 50 then
                    local i = step // 100 + 1
                    falling[i]:set_position_3d(vector.create(-6.1 + i * 3, 3, -2))
                end
                things.gate:set_position_3d(vector.create(-6 + step % 240 / 20, 0, 0))
                local moved, grounded = world:walk(walker, WALKS[step // 75 % 4 + 1])
                note(moved.x, moved.y, moved.z, grounded)
                world:step(1 / 60)
                placed()
                ask()
            end
            return results
        end
    "#;

    /// A game of the copies, `COPIES_MAIN` and then `main`, loaded, with the example props it
    /// copies.
    #[cfg(feature = "models")]
    fn copies(test: &str, main: &str) -> Simulation<LuauGame> {
        let main = format!("{COPIES_MAIN}\n{main}");
        let folder = game(test, &[("copies.scene.luau", COPIES), ("main.luau", &main)]);
        let models = folder.join("models");
        fs::create_dir_all(&models).unwrap();
        for file in ["table.glb", "crate.glb", "crate.png", "barrel.glb"] {
            let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/models");
            fs::copy(from.join(file), models.join(file)).unwrap();
        }
        let mut simulation = simulation(&folder);
        simulation.step();
        if let Some(err) = simulation.game().error() {
            panic!("the game stopped: {err}");
        }
        simulation
    }

    /// Fixed bodies are posed where their nodes are, their shapes shared by copies of a model, so
    /// what's asked of them is worked out in their own coordinates: these were pinned when that
    /// began, against what they were when each fixed body was shaped where it is in the world.
    /// Then, every answer of a ray, an overlap and a sensor was the same, or within 8 millionths,
    /// over the 300 steps, but for three rays down a seam between two tiles, which hit the one or
    /// the other, and one along an edge of the ramp, which passed it; walks were within a
    /// millionth; and what fell was the same until it landed on a table, and then within 3
    /// millimetres, and from there as anything tumbling is for the least change, which isn't
    /// what's pinned. A change to how bodies move or are shaped changes this with the course's
    /// and the quarry's.
    #[test]
    #[cfg(feature = "models")]
    fn worlds_of_copies_of_models_end_the_same_to_the_bit_on_every_platform() {
        let mut simulation = copies("physics_3d_copies", COPIES_GAME);
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        let mut count = 0;
        for _ in 0..3 {
            let results: Vec<f64> = simulation.eval("run(100)");
            count += results.len();
            for value in results {
                hash = (hash ^ value.to_bits()).wrapping_mul(0x100_0000_01b3);
            }
        }
        assert!(count > 50_000, "{count}");
        assert_eq!(hash, 0x4032_eee5_4791_aa7d, "{hash:#x}");
    }

    /// How many shapes the game's `world` has made.
    #[cfg(feature = "models")]
    fn shapes(simulation: &mut Simulation<LuauGame>) -> u64 {
        following(simulation, "world").shapes
    }

    #[test]
    #[cfg(feature = "models")]
    fn copies_of_a_model_share_its_shape() {
        let mut simulation = copies("physics_3d_shared", "tiles()");
        // Thirty-six crates stretched alike, turned by quarter turns: a shape each way they're
        // turned, since a body turned by quarter turns has its shape turned.
        assert_eq!(shapes(&mut simulation), 4);
        // A hundred tables turned by quarter turns, and ten barrels.
        simulation.exec(
            "for i = 1, 100 do
                local at = vector.create(i % 10 - 5, 0, i // 10 - 5)
                world:add(copy('table', 'things', 'table_' .. i, at, { i % 4 * QUARTER, 0, 0 }))
            end
            for i = 1, 10 do
                world:add(copy('barrel', 'things', 'barrel_' .. i, vector.create(i - 5, 0, 7)))
            end",
        );
        assert_eq!(shapes(&mut simulation), 9);
        // Stretched, mirrored, or shaped as a box, another each, and again none; turned other
        // than by quarter turns, the same as not turned.
        simulation.exec(
            "for i = 1, 3 do
                local turned = { i * 0.4, 0, 0 }
                world:add(copy('table', 'things', 'tall_' .. i, vector.create(i, 0, 8), turned, vector.create(1, 2, 1)))
                world:add(copy('table', 'things', 'mirrored_' .. i, vector.create(i, 0, -8), turned, vector.create(-1, 1, 1)))
                world:add(copy('table', 'things', 'boxed_' .. i, vector.create(i, 2, -8)), { shape = 'box' })
                world:add(copy('table', 'things', 'turned_' .. i, vector.create(i, 2, 8), turned))
            end",
        );
        assert_eq!(shapes(&mut simulation), 12);
        // Stretched across how it's turned, a body is shaped where it is, each its own.
        simulation.exec(
            "for i = 1, 2 do
                world:add(copy('barrel', 'skewed', 'skew_' .. i, vector.create(0, 0, i), { 0.7, 0, 0 }))
            end",
        );
        assert_eq!(shapes(&mut simulation), 14);
        // Moved, turned other than by quarter turns, and taken out and put back, they make none.
        simulation.exec(
            "view:find('things'):set_position_3d(vector.create(0.5, 0, 0))
            view:find('things'):set_orientation(0.4)
            world:remove(view:find('things/table_7'))
            world:add(view:find('things/table_7'))",
        );
        let (name, distance, _) = hit(
            &mut simulation,
            "world:ray(vector.create(0.5, 5, 0), vector.create(0, -1, 0))",
        )
        .expect("it hit a table");
        // Table 55, which was in the middle of the group, and is still.
        assert_eq!(name, "table_55");
        assert!((distance - 4.5).abs() < 1.0e-5, "{distance}");
        assert_eq!(shapes(&mut simulation), 14);
        assert_eq!(
            following(&mut simulation, "world").bodies,
            36 + 100 + 10 + 12 + 2
        );
    }

    #[test]
    #[cfg(feature = "models")]
    fn rays_hit_copies_where_they_are() {
        let mut simulation = copies(
            "physics_3d_posed",
            "tiles()
            for i = 0, 3 do
                local turned = { i * QUARTER, 0, 0 }
                world:add(copy('table', 'things', 'table_' .. i, vector.create(i * 2 - 3, 0, 0), turned))
                world:add(copy('table', 'things', 'mirrored_' .. i, vector.create(i * 2 - 3, 0, 3), turned, vector.create(-1, 1, 1)))
                world:add(copy('table', 'things', 'tall_' .. i, vector.create(i * 2 - 3, 0, -3), turned, vector.create(1, 2, 1)))
            end
            world:add(copy('table', 'things', 'tilted', vector.create(5, 1, 5), { 0, 0, QUARTER }))
            world:add(copy('barrel', 'skewed', 'skew', vector.zero, { 0.7, 0, 0 }))",
        );
        let down = |simulation: &mut Simulation<LuauGame>, x: f32, z: f32| {
            let ray = format!("world:ray(vector.create({x}, 5, {z}), vector.create(0, -1, 0))");
            hit(simulation, &ray).expect("the floor is under everything")
        };
        // Each tile, turned each quarter turn, at the top of the floor, facing up.
        for i in 0..6 {
            for j in 0..6 {
                let (x, z) = (i as f32 * 3.0 - 7.9, j as f32 * 3.0 - 7.2);
                let (name, distance, at) = down(&mut simulation, x, z);
                if name.starts_with("tile") {
                    assert_eq!(name, format!("tile_{i}_{j}"));
                    assert!((distance - 5.0).abs() < 1.0e-5, "{distance}");
                    assert_eq!(at[3..], [0.0, 1.0, 0.0]);
                }
            }
        }
        // Each table, turned each quarter turn, mirrored or stretched, at the top of its top.
        for i in 0..4 {
            let x = i as f32 * 2.0 - 3.0 + 0.2;
            for (name, z, top) in [
                ("table", 0.1, 0.5),
                ("mirrored", 3.1, 0.5),
                ("tall", -2.9, 1.0),
            ] {
                let (found, distance, at) = down(&mut simulation, x, z);
                assert_eq!(found, format!("{name}_{i}"));
                assert!(
                    (distance - (5.0 - top)).abs() < 1.0e-5,
                    "{name}_{i}: {distance}"
                );
                assert_eq!(at[3..], [0.0, 1.0, 0.0], "{name}_{i}");
            }
        }
        // Rolled onto its side, standing at 5 along x, the table's legs reach toward x and the
        // underside of its top, 0.44 up them, faces that way, between them.
        let side = "world:ray(vector.create(8, 1.3, 5), vector.create(-1, 0, 0))";
        let (name, distance, at) = hit(&mut simulation, side).expect("it hit the tilted table");
        assert_eq!(name, "tilted");
        assert!((distance - 3.44).abs() < 1.0e-5, "{distance}");
        assert_eq!(at[3..], [1.0, 0.0, 0.0]);
        // The barrel in a group stretched along x, across how it's turned: twice as wide along x.
        let skew = "world:ray(vector.create(4, 0.35, 2.5), vector.create(1, 0, 0))";
        let (name, distance, _) = hit(&mut simulation, skew).expect("it hit the barrel");
        assert_eq!(name, "skew");
        assert!(distance > 2.3 && distance < 2.42, "{distance}");
    }

    #[test]
    #[cfg(feature = "models")]
    fn rays_along_the_seams_between_copies_hit_them() {
        // Far from the middle of the world, where numbers are coarser: a floor, and a wall of
        // crates stretched into blocks 3 long, 2 high and 6 deep, their faces meeting edge to
        // edge 3 from their middles, each turned a quarter turn one way or the other. Turned by
        // quarter turns, a body is only moved, its shape turned, so where two meet, a ray turned
        // into each one's coordinates isn't rounded otherwise in each, and finds no crack.
        let mut simulation = copies(
            "physics_3d_watertight",
            "view:find('ground'):set_position_3d(vector.create(800, 0, -600))
            tiles()
            for k = 0, 9 do
                local at = vector.create(812.15, 0, -600 + 3 * k)
                local turned = { (1 + 2 * (k % 2)) * QUARTER, 0, 0 }
                world:add(copy('crate', 'things', 'panel_' .. k, at, turned, vector.create(4, 2.6666667, 8)))
            end",
        );
        // Down the floor's seams, and at the wall's.
        let mut rays = Vec::new();
        for seam in 0..5 {
            let on = seam as f32 * 3.0 - 6.0;
            for along in 0..12 {
                let off = along as f32 * 1.5 - 8.25;
                for (x, z) in [(800.0 + on, off - 600.0), (800.0 + off, on - 600.0)] {
                    rays.push(([x, 5.0, z], [0.0, -1.0, 0.0], "tile", 5.0));
                }
            }
        }
        for seam in 0..9 {
            let z = seam as f32 * 3.0 + 1.5 - 600.0;
            for y in [0.3, 1.0, 1.7] {
                rays.push(([816.5, y, z], [-1.0, 0.0, 0.0], "panel", 1.35));
            }
        }
        for ([x, y, z], [dx, dy, dz], name, expected) in rays {
            let ray =
                format!("world:ray(vector.create({x}, {y}, {z}), vector.create({dx}, {dy}, {dz}))");
            let (found, distance, _) =
                hit(&mut simulation, &ray).unwrap_or_else(|| panic!("{x}, {y}, {z}"));
            assert!(
                found.starts_with(name) && (distance - expected).abs() < 1.0e-4,
                "{x}, {y}, {z}: {found} at {distance}"
            );
        }
    }

    #[test]
    #[cfg(feature = "models")]
    fn characters_walk_across_copies_without_catching_on_their_seams() {
        let mut simulation = copies(
            "physics_3d_seams",
            "tiles()
            walker:set_position_3d(vector.create(-8.6, 0.002, -4.4))
            world:add(walker, { character = { radius = 0.3, height = 1.6 } })",
        );
        // Along x across five seams, between tiles turned each quarter turn, then along z across
        // four.
        for (motion, steps) in [([0.05, 0.0], 340), ([0.0, 0.05], 260)] {
            for _ in 0..steps {
                let walk = format!(
                    "(function()
                        local moved, grounded = world:walk(walker, vector.create({}, -0.01, {}))
                        world:step(1 / 60)
                        return moved.x, moved.y, moved.z, grounded
                    end)()",
                    motion[0], motion[1]
                );
                let (x, y, z, grounded): (f32, f32, f32, bool) = simulation.eval(&walk);
                assert!(grounded);
                assert!(
                    (x - motion[0]).abs() < 1.0e-5
                        && y.abs() < 1.0e-5
                        && (z - motion[1]).abs() < 1.0e-5,
                    "{x}, {y}, {z}"
                );
            }
        }
        let feet: (f32, f32, f32) = simulation
            .eval("(function() local at = walker:position_3d() return at.x, at.y, at.z end)()");
        assert!(
            (feet.0 - 8.4).abs() < 1.0e-3 && (feet.2 - 8.6).abs() < 1.0e-3,
            "{feet:?}"
        );
        assert!((feet.1 - 0.002).abs() < 1.0e-4, "{feet:?}");
    }

    #[test]
    #[cfg(feature = "models")]
    fn fixed_bodies_follow_their_nodes_posed_anew() {
        // A table in the group turned a little, at 4 along x and -6 along z.
        let mut simulation = copies(
            "physics_3d_posed_anew",
            "tiles()
            top = copy('table', 'terrace', 'top', vector.zero)
            world:add(top)
            mirrored = copy('table', 'things', 'mirrored', vector.create(-5, 0, 5), nil, vector.create(-1, 1, 1))
            world:add(mirrored)
            fallen = copy('crate', 'falling', 'fallen', vector.create(-5, 1.5, 5), nil, vector.create(0.3, 0.3, 0.3))
            world:add(fallen, { body = 'dynamic', shape = 'box' })",
        );
        let down = |simulation: &mut Simulation<LuauGame>, x: f32, z: f32| {
            let ray = format!("world:ray(vector.create({x}, 5, {z}), vector.create(0, -1, 0))");
            hit(simulation, &ray).map(|(name, distance, _)| (name, distance))
        };
        let (name, distance) = down(&mut simulation, 4.0, -5.9).expect("it hit the table");
        assert!(
            name == "top" && (distance - 4.5).abs() < 1.0e-5,
            "{name}, {distance}"
        );
        let made = shapes(&mut simulation);
        // The group moved and turned: the table is posed where it put it, and no shape made.
        let before = following(&mut simulation, "world").looked;
        simulation.exec(
            "view:find('terrace'):set_position_3d(vector.create(-2, 0, -2))
            view:find('terrace'):set_orientation(2.4)",
        );
        let (name, distance) = down(&mut simulation, -2.0, -2.0).expect("it hit the table");
        assert!(
            name == "top" && (distance - 4.5).abs() < 1.0e-5,
            "{name}, {distance}"
        );
        assert_eq!(down(&mut simulation, 4.0, -5.9).unwrap().0, "tile_4_1");
        assert_eq!(shapes(&mut simulation), made);
        assert_eq!(following(&mut simulation, "world").looked - before, 1);
        // Stretched, it's shaped anew, and as high as it stretches.
        simulation.exec("top:set_scale_3d(vector.create(1, 2, 1))");
        let (_, distance) = down(&mut simulation, -2.0, -2.0).expect("it hit the table");
        assert!((distance - 4.0).abs() < 1.0e-5, "{distance}");
        assert_eq!(shapes(&mut simulation), made + 1);
        // A crate dropped onto the mirrored table rests on its top, which faces up.
        simulation.exec("for _ = 1, 120 do world:step(1 / 60) end");
        let y: f32 = simulation.eval("fallen:position_3d().y");
        assert!((y - 0.5).abs() < 0.01, "{y}");
    }
}

/// Interfaces Luau games lay out in `gui(ui)`, driven by clicking their widgets by label.
#[cfg(feature = "egui")]
mod gui {
    use super::*;
    use wingine::{input::MouseButton, math::Rect};

    /// A 400x300 window whose canvas is the window, so canvas pixels are points.
    const WINDOW: &str = "return { width = 400, height = 300 }";

    /// A game whose `gui` is `gui`, with its globals `state` set up first, run for two frames so
    /// its windows show.
    fn interface(test: &str, state: &str, gui: &str) -> Simulation<LuauGame> {
        let main = format!("{state}\nfunction gui(ui: Ui)\n{gui}\nend");
        let folder = game(test, &[("conf.luau", WINDOW), ("main.luau", &main)]);
        let mut simulation = simulation(&folder);
        simulation.run_frames(2);
        if let Some(err) = simulation.game().error() {
            panic!("the game stopped: {err}");
        }
        simulation
    }

    #[test]
    fn shortcut_presses_are_the_keys_the_game_hears() {
        let mut sim = interface(
            "gui_shortcut_heard",
            "name = ''; heard = {}
             function update()
                 for _, press in require('@wingine').input.key_presses() do
                     table.insert(heard, press.key)
                 end
             end",
            "ui:panel('top', function(bar) name = bar:text_input(name, 'Name') end)",
        );
        let heard = |sim: &mut Simulation<LuauGame>| sim.eval::<String>("table.concat(heard, ' ')");
        sim.click_gui("Name");
        sim.tap(Key::Enter);
        sim.step();
        assert_eq!(heard(&mut sim), "", "the field took Enter");
        sim.click_gui("Name");
        sim.tap(Key::Escape);
        sim.step();
        assert_eq!(heard(&mut sim), "", "the field took Escape");
        sim.click_gui("Name");
        sim.tap(Key::A);
        sim.tap(Key::Enter);
        sim.step();
        assert_eq!(
            heard(&mut sim),
            "",
            "what's typed into a field is no shortcut"
        );
        // With no widget focused they're the game's, as Tab is, and Ctrl+C.
        sim.tap(Key::Enter);
        sim.tap(Key::Tab);
        sim.key_down(Key::LeftControl);
        sim.tap(Key::C);
        sim.key_up(Key::LeftControl);
        sim.step();
        assert_eq!(heard(&mut sim), "Enter Tab C");
    }

    #[test]
    fn a_zoomed_themed_canvas_still_matches_its_widget_and_pointer() {
        let mut sim = interface(
            "gui_theme_scale",
            "pressed = false",
            "zoom = ui:scale(1.5)
             ui:set_theme({panel='#192625', window='#25342f', field='#15201e',
                control='#40514c', hover='#50605a', active='#62725e', text='#efeedd',
                muted='#aaada0', border='#768377', accent='#e5bc77'})
             ui:panel('top', function(bar) bar:label('Watch') end)
             ui:canvas({label='Meter', width=100, height=40}, function(p, input)
                bounds = p:bounds()
                if input.clicked then pressed = true end
             end)",
        );
        sim.run_frames(3);
        assert_eq!(sim.eval::<f32>("zoom"), 1.5);
        let rect = sim.gui_rect("Meter").unwrap();
        assert_eq!((rect.w, rect.h), (150.0, 60.0));
        assert_eq!(sim.eval::<f32>("bounds.width"), rect.w);
        let covers = |sim: &mut Simulation<LuauGame>, x, y| {
            sim.eval::<bool>(&format!("require('@wingine').input.gui_covers({x}, {y})"))
        };
        assert!(covers(&mut sim, 350.0, 8.0));
        assert!(!covers(&mut sim, 350.0, 280.0));
        let pixel = sim.screenshot().unwrap().pixel(350, 8);
        assert_eq!(pixel, [0x19, 0x26, 0x25, 255]);
        sim.click_gui("Meter");
        assert!(sim.eval::<bool>("pressed"));
    }

    #[test]
    fn text_is_drawn_in_the_fonts_the_game_sets() {
        // A label laid out before the fonts are set, so they show from the frame after.
        let main = "fonts = nil
            function gui(ui: Ui)
                ui:label('Before')
                if fonts then
                    ui:set_fonts(fonts)
                end
                ui:heading('Wingine')
                ui:label('Wingine')
                ui:monospace('Wingine')
            end";
        let folder = game("gui_fonts", &[("conf.luau", WINDOW), ("main.luau", main)]);
        copy_hack(&folder);
        let mut sim = simulation(&folder);
        sim.run_frames(2);
        // The heading, the label and the monospace text, in that order down the panel.
        let rows = |sim: &Simulation<LuauGame>| -> [Rect; 3] {
            sim.gui_rects("Wingine")
                .try_into()
                .expect("three rows of text")
        };
        // In egui's fonts, a label is narrower than monospace text, at the same size.
        let [_, label, monospace] = rows(&sim);
        assert!(label.w < monospace.w, "{label:?}, {monospace:?}");
        let hack_width = monospace.w;

        // Hack, which is egui's monospace font too, for the body and headings, at its size.
        sim.exec(
            "fonts = { body = 'Hack-Regular.ttf', heading = { file = 'Hack-Regular.ttf', size = 13 } }",
        );
        sim.run_frames(2);
        assert!(sim.game().error().is_none(), "{:?}", sim.game().error());
        let [heading, label, monospace] = rows(&sim);
        assert_eq!((heading.w, heading.h), (monospace.w, monospace.h));
        assert_eq!((label.w, label.h), (monospace.w, monospace.h));
        // And drawn as egui draws its own monospace text, to the pixel.
        let image = sim.screenshot().unwrap();
        let pixels = |rect: Rect| -> Vec<[u8; 4]> {
            let (x, y) = (rect.x.round() as u32, rect.y.round() as u32);
            (0..rect.h as u32)
                .flat_map(|dy| (0..rect.w as u32).map(move |dx| (x + dx, y + dy)))
                .map(|(x, y)| image.pixel(x, y))
                .collect()
        };
        let drawn = pixels(monospace);
        assert!(
            drawn.iter().any(|&pixel| pixel != drawn[0]),
            "no text drawn"
        );
        assert_eq!(pixels(heading), drawn);
        assert_eq!(pixels(label), drawn);

        // Sizes change without fonts, and `{}` goes back to egui's.
        sim.exec("fonts = { monospace = { size = 26 } }");
        sim.run_frames(2);
        let [heading, label, monospace] = rows(&sim);
        assert!(
            heading.h > label.h && label.w < heading.w,
            "{heading:?}, {label:?}"
        );
        assert!(
            (monospace.w - 2.0 * hack_width).abs() <= 3.0,
            "{monospace:?}, {hack_width}"
        );

        // A reloaded game starts in egui's fonts again.
        sim.exec("fonts = { body = 'Hack-Regular.ttf' }");
        sim.run_frames(2);
        let [_, label, monospace] = rows(&sim);
        assert_eq!(label.w, monospace.w);
        sim.reload();
        sim.run_frames(2);
        let [_, label, monospace] = rows(&sim);
        assert!(label.w < monospace.w, "{label:?}, {monospace:?}");
    }

    #[test]
    fn fonts_that_cant_be_set_stop_the_game_saying_why() {
        for (fonts, problem) in [
            ("{ title = 'Hack-Regular.ttf' }", "not `title`"),
            (
                "{ body = { file = 'Hack-Regular.ttf', sise = 12 } }",
                "not `sise`",
            ),
            ("{ heading = { size = 0 } }", "above 0, not 0"),
            (
                "{ monospace = true }",
                "its file or a table of options, not boolean",
            ),
            ("{ body = 'Missing.ttf' }", "Missing.ttf"),
            (
                "{ body = 'main.luau' }",
                "isn't a TrueType or OpenType font",
            ),
        ] {
            let main = format!("function gui(ui: Ui) ui:set_fonts({fonts}) end");
            let folder = game(
                "gui_fonts_wrong",
                &[("conf.luau", WINDOW), ("main.luau", &main)],
            );
            copy_hack(&folder);
            let mut sim = simulation(&folder);
            sim.run_frames(2);
            let error = stopped_with(&sim);
            assert!(error.contains(problem), "{fonts}: {error}");
        }
    }

    #[test]
    fn tab_is_the_games_unless_a_field_has_focus() {
        // In a panel, whose first widget that takes focus is a field, as an editor's might be.
        let mut simulation = interface(
            "gui_tab",
            "local wg = require('@wingine')
            tabs = 0
            presses = 0
            first = ''
            second = ''
            function update()
                if wg.input.key_pressed('Tab') then
                    tabs += 1
                end
                if wg.input.key_pressed('A') then
                    presses += 1
                end
            end",
            "ui:panel('left', function(ui)
                first = ui:text_input(first, 'First')
                second = ui:text_input(second, 'Second')
            end)",
        );
        // With no field focused, Tab is the game's, and focuses nothing: the keys after it are
        // the game's too, and type into no field.
        simulation.tap(Key::Tab);
        simulation.step();
        simulation.tap(Key::A);
        simulation.step();
        assert_eq!(simulation.eval::<u32>("tabs"), 1);
        assert_eq!(simulation.eval::<u32>("presses"), 1);
        assert_eq!(simulation.eval::<String>("first"), "");

        // With one focused, Tab moves to the next, and the game doesn't see it.
        simulation.click_gui("First");
        simulation.type_text("a");
        simulation.step();
        simulation.tap(Key::Tab);
        simulation.step();
        simulation.type_text("b");
        simulation.step();
        assert_eq!(simulation.eval::<u32>("tabs"), 1);
        assert_eq!(simulation.eval::<String>("first"), "a");
        assert_eq!(simulation.eval::<String>("second"), "b");
    }

    #[test]
    fn widgets_return_what_they_were_changed_to() {
        let mut simulation = interface(
            "gui_widgets",
            "clicks = 0
            checked = false
            mode = 'easy'
            name = ''
            submitted = nil",
            "ui:window({ title = 'Tools', x = 10, y = 10 }, function(ui)
                if ui:button('Press me') then
                    clicks += 1
                end
                checked = ui:checkbox('Checked', checked)
                ui:horizontal(function(ui)
                    mode = ui:radio(mode, 'easy', 'Easy')
                    mode = ui:radio(mode, 'hard', 'Hard')
                end)
                local entered
                name, entered = ui:text_input(name, 'Your name')
                if entered then
                    submitted = name
                end
            end)",
        );
        simulation.click_gui("Press me");
        assert_eq!(simulation.eval::<u32>("clicks"), 1);
        simulation.click_gui("Checked");
        assert!(simulation.eval::<bool>("checked"));
        simulation.click_gui("Hard");
        assert_eq!(simulation.eval::<String>("mode"), "hard");
        simulation.click_gui("Easy");
        assert_eq!(simulation.eval::<String>("mode"), "easy");

        simulation.click_gui("Your name");
        simulation.type_text("Ada");
        simulation.step();
        assert_eq!(simulation.eval::<String>("name"), "Ada");
        assert_eq!(simulation.eval::<Option<String>>("submitted"), None);
        simulation.tap(Key::Enter);
        simulation.step();
        assert_eq!(
            simulation.eval::<Option<String>>("submitted").as_deref(),
            Some("Ada")
        );
    }

    #[test]
    fn a_text_edit_holds_lines_of_text_and_says_when_typing_changed_it() {
        let mut simulation = interface(
            "gui_text_edit",
            "notes = 'one'
            changes = 0",
            "ui:panel({ side = 'left', size = 300 }, function(ui)
                local changed
                notes, changed = ui:text_edit(notes, {
                    label = 'Notes',
                    hint = 'Write here',
                    rows = 6,
                    monospace = true,
                })
                if changed then
                    changes += 1
                end
            end)",
        );
        // As wide as its panel, and as tall as its rows, which its one line doesn't fill.
        let notes = simulation.gui_rect("Notes").unwrap();
        assert!(notes.w > 250.0, "{notes:?}");
        assert!(notes.h > 60.0, "{notes:?}");
        assert_eq!(simulation.eval::<u32>("changes"), 0);

        // A click below its text puts the cursor at the text's end, and Enter starts a line.
        simulation.click_gui("Notes");
        simulation.type_text("!");
        simulation.step();
        assert_eq!(simulation.eval::<String>("notes"), "one!");
        simulation.tap(Key::Enter);
        simulation.step();
        simulation.type_text("two");
        simulation.step();
        assert_eq!(simulation.eval::<String>("notes"), "one!\ntwo");

        // It says it changed in the frames typing changed it, and in no others.
        let changes = simulation.eval::<u32>("changes");
        assert!((1..=3).contains(&changes), "{changes}");
        simulation.run_frames(10);
        assert_eq!(simulation.eval::<u32>("changes"), changes);
        assert_eq!(simulation.eval::<String>("notes"), "one!\ntwo");
    }

    #[test]
    fn a_text_edit_given_an_id_keeps_each_texts_undo_history_apart() {
        let mut simulation = interface(
            "gui_text_edit_id",
            "files = { a = 'first', b = 'second' }
            open = 'a'
            by_id = true",
            "ui:panel({ side = 'left', size = 300 }, function(ui)
                if ui:button('Other') then
                    open = if open == 'a' then 'b' else 'a'
                end
                local id = if by_id then open else nil
                files[open] = ui:text_edit(files[open], { id = id, label = 'File' })
            end)",
        );
        let undo = |simulation: &mut Simulation<LuauGame>| {
            simulation.click_gui("File");
            simulation.key_down(Key::LeftControl);
            simulation.tap(Key::Z);
            simulation.key_up(Key::LeftControl);
            simulation.run_frames(2);
        };
        simulation.click_gui("File");
        simulation.type_text("!");
        simulation.step();
        assert_eq!(simulation.eval::<String>("files.a"), "first!");

        // In the other file there's nothing to undo, and the first is as it was left.
        simulation.click_gui("Other");
        simulation.step();
        undo(&mut simulation);
        assert_eq!(simulation.eval::<String>("files.b"), "second");
        assert_eq!(simulation.eval::<String>("files.a"), "first!");

        // Without ids, the field is one field, and undoes the second text into the first.
        simulation.exec("by_id = false");
        simulation.click_gui("Other");
        simulation.step();
        simulation.click_gui("File");
        simulation.type_text("?");
        simulation.step();
        simulation.click_gui("Other");
        simulation.step();
        undo(&mut simulation);
        assert_ne!(simulation.eval::<String>("files.b"), "second");
    }

    #[test]
    fn a_text_edit_that_fills_takes_the_room_its_container_has_left() {
        let mut simulation = interface(
            "gui_text_edit_fill",
            "notes = 'one'",
            "ui:panel('top', function(ui)
                ui:label('Above')
            end)
            notes = ui:text_edit(notes, { label = 'Notes', fill = true })",
        );
        // From under the panel to the bottom of the window, 300 tall, though its text is a line.
        let above = simulation.gui_rect("Above").unwrap();
        let notes = simulation.gui_rect("Notes").unwrap();
        assert!(notes.y >= above.y + above.h, "{above:?} {notes:?}");
        assert!(notes.h > 240.0, "{notes:?}");
        assert!(notes.y + notes.h <= 300.0, "{notes:?}");
        assert!(notes.w > 350.0, "{notes:?}");

        // And of the window as it's resized.
        simulation.resize(400, 200);
        simulation.run_frames(3);
        let notes = simulation.gui_rect("Notes").unwrap();
        assert!(notes.h > 140.0 && notes.y + notes.h <= 200.0, "{notes:?}");

        // Text taller than the room scrolls within it, following the cursor as it's typed at
        // the end, so the panel above stays where it was.
        simulation.exec("notes = string.rep('line\\n', 200)");
        simulation.run_frames(2);
        // In what shows of it: the field itself is as tall as its text now, and mostly out of
        // sight.
        simulation.click(MouseButton::Left, 200.0, 100.0);
        simulation.key_down(Key::LeftControl);
        simulation.tap(Key::End);
        simulation.key_up(Key::LeftControl);
        simulation.type_text("end");
        simulation.run_frames(3);
        assert!(simulation.eval::<String>("notes").ends_with("line\nend"));
        assert_eq!(simulation.gui_rect("Above").unwrap(), above);
    }

    #[test]
    fn a_text_edit_says_where_its_cursor_is() {
        let mut simulation = interface(
            "gui_text_edit_cursor",
            "notes = 'h\u{e9}llo\\nworld'
            cursor = nil",
            "ui:panel({ side = 'left', size = 300 }, function(ui)
                local text, _, where = ui:text_edit(notes, { label = 'Notes', rows = 6 })
                notes, cursor = text, where
            end)",
        );
        let cursor = |simulation: &mut Simulation<LuauGame>| {
            simulation.eval::<(u32, u32, u32, u32)>(
                "cursor.line, cursor.column, cursor.offset, cursor.anchor",
            )
        };
        // None until it has one.
        assert!(simulation.eval::<bool>("cursor == nil"));

        // A click below the text puts it at the text's end: the second line, after five
        // characters, with all the text's bytes before it, of which the accented letter is two.
        simulation.click_gui("Notes");
        simulation.step();
        assert_eq!(cursor(&mut simulation), (2, 6, 12, 12));
        assert_eq!(
            simulation.eval::<String>("string.sub(notes, 1, cursor.offset)"),
            "h\u{e9}llo\nworld"
        );

        simulation.type_text("!");
        simulation.run_frames(2);
        assert_eq!(cursor(&mut simulation), (2, 7, 13, 13));

        // To the start of the line, then of the text, then two characters along.
        simulation.tap(Key::Home);
        simulation.run_frames(2);
        assert_eq!(cursor(&mut simulation), (2, 1, 7, 7));
        simulation.key_down(Key::LeftControl);
        simulation.tap(Key::Home);
        simulation.key_up(Key::LeftControl);
        simulation.run_frames(2);
        assert_eq!(cursor(&mut simulation), (1, 1, 0, 0));
        simulation.tap(Key::Right);
        simulation.step();
        simulation.tap(Key::Right);
        simulation.run_frames(2);
        assert_eq!(cursor(&mut simulation), (1, 3, 3, 3));
        assert_eq!(
            simulation.eval::<String>("string.sub(notes, 1, cursor.offset)"),
            "h\u{e9}"
        );

        // With everything selected, the cursor and the selection's other end are the text's
        // two ends.
        simulation.key_down(Key::LeftControl);
        simulation.tap(Key::A);
        simulation.key_up(Key::LeftControl);
        simulation.run_frames(2);
        let (_, _, offset, anchor) = cursor(&mut simulation);
        assert_eq!((offset.min(anchor), offset.max(anchor)), (0, 13));
    }

    #[test]
    fn a_text_edit_given_tab_indents_by_spaces_or_types_a_tab() {
        let mut simulation = interface(
            "gui_text_edit_tab",
            "code = 'local t = {'
            tabbed = ''
            plain = ''
            changes = 0",
            "ui:panel({ side = 'left', size = 300 }, function(ui)
                local changed
                code, changed = ui:text_edit(code, { label = 'Code', tab = 4 })
                if changed then
                    changes += 1
                end
                tabbed = ui:text_edit(tabbed, { label = 'Tabbed', tab = true })
                plain = ui:text_edit(plain, { label = 'Plain' })
            end)",
        );
        let shift_tab = |simulation: &mut Simulation<LuauGame>| {
            simulation.key_down(Key::LeftShift);
            simulation.tap(Key::Tab);
            simulation.key_up(Key::LeftShift);
            simulation.run_frames(2);
        };
        // Spaces to the next stop, keeping the field focused, and saying it changed.
        simulation.click_gui("Code");
        simulation.tap(Key::Enter);
        simulation.step();
        simulation.tap(Key::Tab);
        simulation.step();
        simulation.type_text("x = 1,");
        simulation.run_frames(2);
        assert_eq!(simulation.eval::<String>("code"), "local t = {\n    x = 1,");
        assert!(simulation.eval::<u32>("changes") >= 3);
        simulation.tap(Key::Tab);
        simulation.run_frames(2);
        assert_eq!(
            simulation.eval::<String>("code"),
            "local t = {\n    x = 1,  "
        );
        // Shift+Tab takes a level off the line, wherever the cursor is in it.
        shift_tab(&mut simulation);
        assert_eq!(simulation.eval::<String>("code"), "local t = {\nx = 1,  ");
        shift_tab(&mut simulation);
        assert_eq!(simulation.eval::<String>("code"), "local t = {\nx = 1,  ");
        // Every line selected is indented, and the cursor goes to the end of what was.
        simulation.key_down(Key::LeftControl);
        simulation.tap(Key::A);
        simulation.key_up(Key::LeftControl);
        simulation.step();
        simulation.tap(Key::Tab);
        simulation.run_frames(2);
        assert_eq!(
            simulation.eval::<String>("code"),
            "    local t = {\n    x = 1,  "
        );
        simulation.type_text("!");
        simulation.run_frames(2);
        assert_eq!(
            simulation.eval::<String>("code"),
            "    local t = {\n    x = 1,  !"
        );

        // With `true`, a tab character. egui keeps Tab in a field only from its second frame
        // focused, so a Tab in the frame it's clicked would still move on.
        simulation.click_gui("Tabbed");
        simulation.run_frames(2);
        simulation.tap(Key::Tab);
        simulation.step();
        simulation.type_text("y");
        simulation.run_frames(2);
        assert_eq!(simulation.eval::<String>("tabbed"), "\ty");

        // Without it, Tab moves on, and types nothing.
        simulation.click_gui("Plain");
        simulation.run_frames(2);
        simulation.tap(Key::Tab);
        simulation.run_frames(2);
        simulation.type_text("z");
        simulation.run_frames(2);
        assert_eq!(simulation.eval::<String>("plain"), "");
    }

    #[test]
    fn a_text_input_given_an_id_keeps_each_texts_undo_history_apart() {
        let mut simulation = interface(
            "gui_text_input_id",
            "files = { a = 'first', b = 'second' }
            open = 'a'",
            "ui:panel({ side = 'left', size = 300 }, function(ui)
                if ui:button('Other') then
                    open = if open == 'a' then 'b' else 'a'
                end
                files[open] = ui:text_input(files[open], { id = open, label = 'Name', hint = 'A name' })
            end)",
        );
        // Found by its label, and by its hint, as one given only a hint is.
        assert!(simulation.gui_rect("A name").is_some());
        simulation.click_gui("Name");
        simulation.type_text("!");
        simulation.step();
        assert_eq!(simulation.eval::<String>("files.a"), "first!");

        // In the other file there's nothing to undo, and the first is as it was left.
        simulation.click_gui("Other");
        simulation.step();
        simulation.click_gui("Name");
        simulation.key_down(Key::LeftControl);
        simulation.tap(Key::Z);
        simulation.key_up(Key::LeftControl);
        simulation.run_frames(2);
        assert_eq!(simulation.eval::<String>("files.b"), "second");
        assert_eq!(simulation.eval::<String>("files.a"), "first!");
    }

    #[test]
    fn a_text_input_refuses_what_isnt_a_hint_or_its_options() {
        for (field, message) in [
            ("3", "a text input takes its hint or a table of options"),
            ("{ rows = 3 }", "a text input's options are"),
        ] {
            let main = format!("function gui(ui: Ui)\nui:text_input('', {field})\nend");
            let folder = game(
                "gui_text_input_option",
                &[("conf.luau", WINDOW), ("main.luau", &main)],
            );
            let mut simulation = simulation(&folder);
            simulation.run_frames(2);
            let error = simulation.game().error().expect("the game stopped");
            assert!(error.to_string().contains(message), "{error}");
        }
    }

    #[test]
    fn a_scroll_that_sticks_keeps_to_its_end_as_more_is_added() {
        // Whether the last of 200 lines shows, in a window that holds a dozen.
        let last_shows = |test: &str, stick: bool| {
            let state = format!("lines = 5\nstick = {stick}");
            let mut simulation = interface(
                test,
                &state,
                "ui:panel({ side = 'left', size = 200 }, function(ui)
                    ui:scroll({ stick_to_bottom = stick }, function(ui)
                        for i = 1, lines do
                            ui:label('Line ' .. i)
                        end
                    end)
                end)",
            );
            simulation.exec("lines = 200");
            simulation.run_frames(4);
            simulation
                .gui_rect("Line 200")
                .is_some_and(|line| line.y >= 0.0 && line.y + line.h <= 300.0)
        };
        assert!(last_shows("gui_scroll_stick", true));
        assert!(!last_shows("gui_scroll_loose", false));
    }

    #[test]
    fn a_scroll_takes_its_contents_alone_or_after_its_options() {
        let mut simulation = interface(
            "gui_scroll_forms",
            "",
            "ui:panel('left', function(ui)
                ui:scroll(function(ui)
                    ui:label('Alone')
                end)
                ui:scroll({}, function(ui)
                    ui:label('After options')
                end)
            end)",
        );
        assert!(simulation.gui_rect("Alone").is_some());
        assert!(simulation.gui_rect("After options").is_some());

        let folder = game(
            "gui_scroll_option",
            &[
                ("conf.luau", WINDOW),
                (
                    "main.luau",
                    "function gui(ui: Ui)
                        ui:scroll({ sticky = true }, function() end)
                    end",
                ),
            ],
        );
        let mut stopped = super::simulation(&folder);
        stopped.run_frames(2);
        let error = stopped.game().error().expect("the game stopped");
        assert!(
            error.to_string().contains("a scroll's options are"),
            "{error}"
        );
        simulation.step();
    }

    #[test]
    fn a_modal_must_be_answered_before_whats_behind_it_is_used() {
        let mut simulation = interface(
            "gui_modal",
            "asking = false
            behind = 0
            answer = nil
            dismissed = 0",
            "ui:panel('left', function(ui)
                if ui:button('Ask') then
                    asking = true
                end
                if ui:button('Behind') then
                    behind += 1
                end
            end)
            if asking then
                local gone = ui:modal('question', function(ui)
                    ui:heading('Sure?')
                    if ui:button('Yes') then
                        answer = 'yes'
                        asking = false
                    end
                end)
                if gone then
                    dismissed += 1
                    asking = false
                end
            end",
        );
        let ask = simulation.gui_rect("Ask").unwrap();
        let behind = simulation.gui_rect("Behind").unwrap();
        let click = |simulation: &mut Simulation<LuauGame>, rect: wingine::math::Rect| {
            simulation.click(
                MouseButton::Left,
                rect.x + rect.w / 2.0,
                rect.y + rect.h / 2.0,
            );
            simulation.run_frames(2);
        };
        click(&mut simulation, behind);
        assert_eq!(simulation.eval::<u32>("behind"), 1);

        // With the modal up, a click on the button behind it doesn't press it: a click outside
        // the modal is the player asking to be rid of it.
        click(&mut simulation, ask);
        assert!(simulation.gui_rect("Sure?").is_some());
        click(&mut simulation, behind);
        assert_eq!(simulation.eval::<u32>("behind"), 1);
        assert_eq!(simulation.eval::<u32>("dismissed"), 1);
        assert!(simulation.gui_rect("Sure?").is_none());

        // So is Escape.
        click(&mut simulation, ask);
        simulation.tap(Key::Escape);
        simulation.run_frames(2);
        assert_eq!(simulation.eval::<u32>("dismissed"), 2);
        assert!(simulation.gui_rect("Sure?").is_none());

        // Its own widgets work, and what's behind it does again once it's gone.
        click(&mut simulation, ask);
        simulation.click_gui("Yes");
        simulation.run_frames(2);
        assert_eq!(simulation.eval::<String>("answer"), "yes");
        assert_eq!(simulation.eval::<u32>("dismissed"), 2);
        click(&mut simulation, behind);
        assert_eq!(simulation.eval::<u32>("behind"), 2);
    }

    #[test]
    fn a_text_edit_refuses_an_option_it_doesnt_know() {
        let folder = game(
            "gui_text_edit_option",
            &[
                ("conf.luau", WINDOW),
                (
                    "main.luau",
                    "function gui(ui: Ui)
                        ui:text_edit('', { lines = 3 })
                    end",
                ),
            ],
        );
        let mut simulation = simulation(&folder);
        simulation.run_frames(2);
        let error = simulation.game().error().expect("the game stopped");
        assert!(
            error.to_string().contains("a text edit's options are"),
            "{error}"
        );
    }

    #[test]
    fn a_gui_defined_while_playing_is_laid_out() {
        let folder = game(
            "gui_later",
            &[
                ("conf.luau", WINDOW),
                (
                    "main.luau",
                    "local wg = require('@wingine')
                        function update(dt: number)
                        if wg.input.key_pressed('G') then
                            function gui(ui: Ui)
                                ui:window('Later', function(ui)
                                    ui:label('Defined later')
                                end)
                            end
                        end
                    end",
                ),
            ],
        );
        let mut simulation = simulation(&folder);
        // Long enough for frames to stop running an interface the game has none of.
        simulation.run_frames(5);
        simulation.tap(Key::G);
        simulation.run_frames(3);
        assert!(simulation.game().error().is_none());
        assert!(simulation.gui_rect("Defined later").is_some());
    }

    #[test]
    fn a_combo_returns_the_choice_picked() {
        let mut simulation = interface(
            "gui_combo",
            "stage = 'start'",
            "ui:window('Quest', function(ui)
                stage = ui:combo('Stage', stage, { 'start', 'middle', 'end' })
            end)",
        );
        simulation.click_gui("Stage");
        simulation.run_frames(2);
        simulation.click_gui("middle");
        simulation.step();
        assert_eq!(simulation.eval::<String>("stage"), "middle");
    }

    #[test]
    fn combos_with_the_same_label_are_told_apart() {
        let mut simulation = interface(
            "gui_combo_twice",
            "first = 'start'
            second = 'start'",
            "ui:window('Quests', function(ui)
                ui:horizontal(function(ui)
                    first = ui:combo('Stage', first, { 'start', 'middle', 'end' })
                end)
                ui:horizontal(function(ui)
                    second = ui:combo('Stage', second, { 'start', 'middle', 'end' })
                end)
            end)",
        );
        // The second's list, below the first's, each named by its label.
        let rects = simulation.gui_rects("Stage");
        let second = *rects
            .iter()
            .find(|rect| rect.y > rects[0].y + rects[0].h)
            .expect("a second list");
        simulation.click(MouseButton::Left, second.x + 4.0, second.y + second.h / 2.0);
        simulation.run_frames(2);
        assert_eq!(simulation.gui_rects("end").len(), 1, "one list is open");
        simulation.click_gui("end");
        simulation.step();
        assert_eq!(simulation.eval::<String>("first"), "start");
        assert_eq!(simulation.eval::<String>("second"), "end");
    }

    #[test]
    fn sliders_and_number_fields_change_numbers() {
        let mut simulation = interface(
            "gui_numbers",
            "speed = 0
            coins = 5",
            "ui:panel({ side = 'left', size = 250 }, function(ui)
                speed = ui:slider('Speed', speed, 0, 10, 1)
                coins = ui:drag('Coins', coins, 1, 0, 9)
                ui:progress(speed / 10, 'How fast')
            end)",
        );
        // Dragged from its track's start to past its end. It shows its value after its track.
        let speed = simulation.gui_rect("Speed").unwrap();
        let y = speed.y + speed.h / 2.0;
        simulation.move_mouse(speed.x + 2.0, y);
        simulation.mouse_down(MouseButton::Left);
        simulation.step();
        simulation.move_mouse(speed.x + 300.0, y);
        simulation.step();
        simulation.mouse_up(MouseButton::Left);
        simulation.step();
        assert_eq!(simulation.eval::<f64>("speed"), 10.0);

        // Typed into, and kept within its range.
        let coins = *simulation.gui_rects("Coins").first().unwrap();
        simulation.click(
            MouseButton::Left,
            coins.x + coins.w / 2.0,
            coins.y + coins.h / 2.0,
        );
        simulation.step();
        simulation.key_down(Key::LeftControl);
        simulation.tap(Key::A);
        simulation.key_up(Key::LeftControl);
        simulation.type_text("42");
        simulation.tap(Key::Enter);
        simulation.run_frames(2);
        assert_eq!(simulation.eval::<f64>("coins"), 9.0);
    }

    #[test]
    fn a_progress_bar_shows_its_hover_text_while_the_pointer_is_over_it() {
        let mut simulation = interface(
            "gui_progress_hover",
            "",
            "ui:panel({ side = 'left', size = 250 }, function(ui)
                ui:progress(0.25, 'Plain')
                ui:progress(0.5, { label = 'Charge', hover = '50 of 100' })
                ui:progress(1, { text = 'Full', label = 'Tank' })
                ui:progress(0.5, { label = 'Narrow', width = 40 })
            end)",
        );
        // Found by its text, or by its label in place of it.
        assert!(simulation.gui_rect("Plain").is_some());
        assert!(simulation.gui_rect("Tank").is_some());
        assert!(simulation.gui_rect("Full").is_none());
        // As wide as the room left, or as asked, if less than egui's least.
        let plain = simulation.gui_rect("Plain").unwrap();
        let narrow = simulation.gui_rect("Narrow").unwrap();
        assert!(plain.w > 200.0, "{plain:?}");
        assert!((narrow.w - 40.0).abs() < 1.0, "{narrow:?}");
        // Its hover text shows once the pointer has been still over it a moment, and goes when
        // the pointer leaves.
        let charge = simulation.gui_rect("Charge").unwrap();
        assert!(simulation.gui_rect("50 of 100").is_none());
        let [x, y] = [charge.x + charge.w / 2.0, charge.y + charge.h / 2.0];
        simulation.move_mouse(x, y);
        simulation.run_frames(60);
        let hover = simulation
            .gui_rect("50 of 100")
            .expect("the hover text shows");
        let under = hover.y - (charge.y + charge.h);
        assert!(
            (0.0..30.0).contains(&under) && hover.x < x,
            "under the bar: {hover:?} {charge:?}"
        );
        simulation.move_mouse(x, y + 200.0);
        simulation.run_frames(10);
        assert!(simulation.gui_rect("50 of 100").is_none());
    }

    #[test]
    fn hover_shows_its_text_over_whatever_it_holds() {
        let mut simulation = interface(
            "gui_hover",
            "volume = 0.5; clicks = 0",
            "ui:panel({ side = 'left', size = 250 }, function(ui)
                ui:hover('How loud', function(ui) volume = ui:slider('Music', volume, 0, 1) end)
                ui:hover('Says hello', function(ui)
                    if ui:button('Hello') then clicks += 1 end
                end)
                ui:hover(nil, function(ui) ui:label('Quiet') end)
            end)",
        );
        for (widget, text) in [("Music", "How loud"), ("Hello", "Says hello")] {
            let rect = simulation.gui_rect(widget).unwrap();
            assert!(simulation.gui_rect(text).is_none(), "{text}");
            simulation.move_mouse(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
            simulation.run_frames(60);
            assert!(
                simulation.gui_rect(text).is_some(),
                "{text} shows over {widget}"
            );
            simulation.move_mouse(350.0, rect.y);
            simulation.run_frames(10);
            assert!(simulation.gui_rect(text).is_none(), "{text}");
        }
        // What it holds works as it would without it.
        simulation.click_gui("Hello");
        assert_eq!(simulation.eval::<u32>("clicks"), 1);
    }

    #[test]
    fn points_and_canvas_pixels_map_through_the_bars_and_the_zoom() {
        // A canvas twice its size in the window, with bars 40 across and 60 down.
        let folder = game(
            "gui_to_points",
            &[
                (
                    "conf.luau",
                    "return { width = 400, height = 300, resolution = { width = 160, height = 90 } }",
                ),
                (
                    "main.luau",
                    "local wg = require('@wingine')
                    zoom = 1
                    function update()
                        covered = wg.input.gui_covers(80, 75)
                        open = wg.input.gui_covers(80, 30)
                    end
                    function gui(ui: Ui)
                        ui:scale(zoom)
                        corner = { ui:to_points(0, 0) }
                        far = { ui:to_points(160, 90) }
                        middle = { ui:to_canvas(200 / zoom, 150 / zoom) }
                        -- Along the bottom third of the canvas.
                        local left, top = ui:to_points(0, 60)
                        local right, bottom = ui:to_points(160, 90)
                        ui:area({ id = 'bar', x = left, y = top, width = right - left,
                            height = bottom - top }, function(ui) ui:label('Bar') end)
                    end",
                ),
            ],
        );
        let mut simulation = simulation(&folder);
        simulation.run_frames(3);
        if let Some(err) = simulation.game().error() {
            panic!("the game stopped: {err}");
        }
        let near = |simulation: &mut Simulation<LuauGame>, table: &str, [x, y]: [f32; 2]| {
            let (at_x, at_y): (f32, f32) = simulation.eval(&format!("{table}[1], {table}[2]"));
            assert!(
                (at_x - x).abs() < 1.0e-3 && (at_y - y).abs() < 1.0e-3,
                "{table}: {at_x}, {at_y}"
            );
        };
        near(&mut simulation, "corner", [40.0, 60.0]);
        near(&mut simulation, "far", [360.0, 240.0]);
        near(&mut simulation, "middle", [80.0, 45.0]);
        // The area covers what it was placed over on the canvas, and only that.
        assert!(simulation.eval::<bool>("covered and not open"));
        // Zoomed, points are larger.
        simulation.exec("zoom = 2");
        simulation.run_frames(3);
        near(&mut simulation, "corner", [20.0, 30.0]);
        near(&mut simulation, "far", [180.0, 120.0]);
        near(&mut simulation, "middle", [80.0, 45.0]);
        assert!(simulation.eval::<bool>("covered and not open"));
    }

    #[test]
    fn a_grid_that_knows_its_columns_gives_its_last_the_rest_of_each_row() {
        let mut simulation = interface(
            "gui_grid_columns",
            "",
            "ui:panel({ side = 'left', size = 250 }, function(ui)
                ui:separator()
                ui:grid({ name = 'filled', columns = 2 }, function(ui)
                    for _, name in { 'Short', 'A good deal longer' } do
                        ui:label(name)
                        ui:progress(0.5, { label = name .. ' bar', width = ui:available_size() })
                        ui:end_row()
                    end
                end)
                ui:grid('unknown', function(ui)
                    ui:label('Plain')
                    ui:label('Narrow')
                    ui:end_row()
                end)
            end)",
        );
        // From the frame after the first, which doesn't yet know its columns' widths.
        simulation.run_frames(2);
        let short = simulation.gui_rect("Short bar").unwrap();
        let long = simulation.gui_rect("A good deal longer bar").unwrap();
        assert_eq!(short.x, long.x, "they line up after the longer name");
        assert!(
            (short.x + short.w - 242.0).abs() < 2.0,
            "to the panel's edge, less its margin: {short:?}"
        );
        assert!((long.w - short.w).abs() < 1.0, "{short:?} {long:?}");
        // A grid told nothing is as before.
        assert!(simulation.gui_rect("Narrow").unwrap().w < 100.0);
    }

    #[test]
    fn a_grid_refuses_columns_that_arent_a_whole_number() {
        for (grid, message) in [
            (
                "{ name = 'g', columns = 0 }",
                "a grid's columns are a whole number",
            ),
            (
                "{ name = 'g', columns = 1.5 }",
                "a grid's columns are a whole number",
            ),
            ("{ name = 'g', rows = 2 }", "a grid's options are"),
            ("{ columns = 2 }", "a grid's options need its `name`"),
        ] {
            let main = format!("function gui(ui: Ui)\nui:grid({grid}, function() end)\nend");
            let folder = game(
                "gui_grid_option",
                &[("conf.luau", WINDOW), ("main.luau", &main)],
            );
            let mut simulation = simulation(&folder);
            simulation.run_frames(2);
            let error = simulation.game().error().expect("the game stopped");
            assert!(error.to_string().contains(message), "{error}");
        }
    }

    #[test]
    fn a_progress_bar_refuses_what_it_doesnt_take() {
        for (bar, message) in [
            ("{ tooltip = 'No' }", "a progress bar's options are"),
            (
                "{ width = -1 }",
                "a progress bar's width is a number of points",
            ),
            ("3", "a progress bar takes its text or a table of options"),
        ] {
            let main = format!("function gui(ui: Ui)\nui:progress(0.5, {bar})\nend");
            let folder = game(
                "gui_progress_option",
                &[("conf.luau", WINDOW), ("main.luau", &main)],
            );
            let mut simulation = simulation(&folder);
            simulation.run_frames(2);
            let error = simulation.game().error().expect("the game stopped");
            assert!(error.to_string().contains(message), "{error}");
        }
    }

    #[test]
    fn sprites_show_in_the_interface() {
        let folder = game(
            "gui_sprite",
            &[
                ("conf.luau", WINDOW),
                (
                    "main.luau",
                    "local wg = require('@wingine')
                    local red = wg.graphics.load_sprite_sheet('sheet.png', 1, 1):sprite(0, 0)
                    function draw()
                        wg.graphics.clear('#000000')
                    end
                    function gui(ui: Ui)
                        ui:panel('left', function(ui)
                            ui:horizontal(function(ui)
                                ui:sprite(red, nil, 32, 32)
                                ui:label('Beside')
                            end)
                        end)
                    end",
                ),
            ],
        );
        write_png(&folder.join("sheet.png"), 2, 1, &[RED, BLUE]);
        let mut simulation = simulation(&folder);
        simulation.run_frames(2);
        // Left of the label beside it, in the middle of its row.
        let beside = simulation.gui_rect("Beside").unwrap();
        let [x, y] = [beside.x - 20.0, beside.y + beside.h / 2.0];
        let image = simulation.screenshot().unwrap();
        assert_eq!(image.pixel(x as u32, y as u32), RED);
    }

    /// A smooth sheet's sprite is filtered in the interface too, from its mipmaps, where one
    /// that isn't shows some of its texels and not the rest.
    #[test]
    fn smooth_sprites_are_filtered_in_the_interface() {
        let folder = game(
            "gui_smooth_sprite",
            &[
                ("conf.luau", WINDOW),
                (
                    "main.luau",
                    "local wg = require('@wingine')
                    local crisp = wg.graphics.load_sprite_sheet('checks.png', 64, 64):sprite(0, 0)
                    local smooth = wg.graphics.load_sprite_sheet('checks.png', 64, 64, { smooth = true }):sprite(0, 0)
                    function draw()
                        wg.graphics.clear('#000000')
                    end
                    function gui(ui: Ui)
                        ui:panel('left', function(ui)
                            ui:horizontal(function(ui)
                                ui:sprite(crisp, nil, 16, 16)
                                ui:label('Crisp')
                            end)
                            ui:horizontal(function(ui)
                                ui:sprite(smooth, nil, 16, 16)
                                ui:label('Smooth')
                            end)
                        end)
                    end",
                ),
            ],
        );
        // Black and white texels in turn, shown a quarter the size.
        let checks: Vec<[u8; 4]> = (0..64 * 64)
            .map(|at| {
                if (at / 64 + at % 64) % 2 == 0 {
                    BLACK
                } else {
                    WHITE
                }
            })
            .collect();
        write_png(&folder.join("checks.png"), 64, 64, &checks);
        let mut simulation = simulation(&folder);
        simulation.run_frames(2);
        // A few pixels in the middle of each sprite, left of the label beside it.
        let shown = |simulation: &mut Simulation<LuauGame>, label: &str| -> Vec<[u8; 4]> {
            let beside = simulation.gui_rect(label).unwrap();
            let [x, y] = [beside.x - 20.0, beside.y + beside.h / 2.0];
            let image = simulation.screenshot().unwrap();
            (0..4)
                .map(|dx| image.pixel(x as u32 + dx, y as u32))
                .collect()
        };
        let crisp = shown(&mut simulation, "Crisp");
        assert!(
            crisp.iter().all(|&pixel| pixel == BLACK || pixel == WHITE),
            "{crisp:?}"
        );
        // Half the light of white, in sRGB.
        let smooth = shown(&mut simulation, "Smooth");
        assert!(
            smooth
                .iter()
                .flat_map(|pixel| &pixel[..3])
                .all(|c| (184..=192).contains(c)),
            "{smooth:?}"
        );
    }

    /// A texture a script makes of pixels shows what it wrote last, drawn and in the interface,
    /// and refuses pixels that don't fit it.
    #[test]
    fn textures_from_pixels_show_as_written() {
        let folder = game(
            "written_texture",
            &[
                ("conf.luau", WINDOW),
                (
                    "main.luau",
                    "local wg = require('@wingine')
                    -- One pixel of `color`, whose bytes are little-endian: 0xAABBGGRR.
                    local function pixel(color: number): buffer
                        local pixels = buffer.create(4)
                        buffer.writeu32(pixels, 0, color)
                        return pixels
                    end
                    texture = wg.graphics.new_texture(1, 1, pixel(0xff0000ff))
                    clear = wg.graphics.new_texture(2, 3)
                    local sprite = texture:sprite()
                    function paint(color: number)
                        texture:write(pixel(color))
                    end
                    function draw()
                        wg.graphics.clear('#000000')
                        wg.graphics.draw_sprite(sprite, 384, 0, nil, 16, 16)
                        wg.graphics.draw_sprite(clear:sprite(), 384, 284, nil, 16, 16)
                    end
                    function gui(ui: Ui)
                        ui:panel('left', function(ui)
                            ui:horizontal(function(ui)
                                ui:sprite(sprite, nil, 32, 32)
                                ui:label('Beside')
                            end)
                        end)
                    end",
                ),
            ],
        );
        let mut simulation = simulation(&folder);
        simulation.run_frames(2);
        // Drawn on the canvas, and beside the label.
        let shown = |simulation: &mut Simulation<LuauGame>| {
            let beside = simulation.gui_rect("Beside").unwrap();
            let [x, y] = [beside.x - 20.0, beside.y + beside.h / 2.0];
            let image = simulation.screenshot().unwrap();
            assert_eq!(image.pixel(392, 292), BLACK, "the clear texture");
            [image.pixel(392, 8), image.pixel(x as u32, y as u32)]
        };
        assert_eq!(shown(&mut simulation), [RED, RED]);
        simulation.exec("paint(0xffff0000) paint(0xffffffff) paint(0xffff0000)");
        simulation.run_frames(1);
        assert_eq!(shown(&mut simulation), [BLUE, BLUE], "the last written");
        simulation.run_frames(1);
        assert_eq!(shown(&mut simulation), [BLUE, BLUE], "and still");
        let (size, sprite): (Vec<u32>, Vec<u32>) =
            simulation.eval("{clear:size()}, {clear:sprite():size()}");
        assert_eq!((size, sprite), (vec![2, 3], vec![2, 3]));
        for (call, message) in [
            (
                "texture:write(buffer.create(3))",
                "1x1 pixels are 4 bytes of RGBA, not 3",
            ),
            (
                "wg.graphics.new_texture(2, 2, buffer.create(4))",
                "2x2 pixels are 16 bytes of RGBA, not 4",
            ),
            ("wg.graphics.new_texture(0, 2)", "a texture is from 1x1"),
            // More clear pixels than there's memory for, or a `usize` counts: refused for its
            // size before there's room made for them.
            (
                "wg.graphics.new_texture(4294967295, 4294967295)",
                "a texture is from 1x1",
            ),
        ] {
            let error: String = simulation.eval(&format!(
                "(function() local wg = require('@wingine') \
                local _, err = pcall(function() {call} end) return tostring(err) end)()"
            ));
            assert!(error.contains(message), "{call}: {error}");
        }
    }

    #[test]
    fn sprite_buttons_are_clicked_and_framed_when_chosen() {
        let folder = game(
            "gui_sprite_button",
            &[
                ("conf.luau", WINDOW),
                (
                    "main.luau",
                    "local wg = require('@wingine')
                    local sheet = wg.graphics.load_sprite_sheet('sheet.png', 1, 1)
                    local tiles = { { name = 'Red', sprite = sheet:sprite(0, 0) },
                        { name = 'Blue', sprite = sheet:sprite(1, 0) } }
                    chosen = 'Red'
                    function draw()
                        wg.graphics.clear('#000000')
                    end
                    function gui(ui: Ui)
                        ui:panel('left', function(ui)
                            ui:horizontal(function(ui)
                                for _, tile in tiles do
                                    local options = { selected = chosen == tile.name,
                                        width = 24, height = 24 }
                                    if ui:sprite_button(tile.sprite, tile.name, options) then
                                        chosen = tile.name
                                    end
                                end
                            end)
                        end)
                    end",
                ),
            ],
        );
        write_png(&folder.join("sheet.png"), 2, 1, &[RED, BLUE]);
        let mut simulation = simulation(&folder);
        simulation.run_frames(2);
        // Each shows its sprite in its middle, at the size asked for inside its frame.
        let red = simulation.gui_rect("Red").unwrap();
        let blue = simulation.gui_rect("Blue").unwrap();
        assert_eq!((red.w, red.h), (28.0, 28.0));
        let image = simulation.screenshot().unwrap();
        let pixel = |x: f32, y: f32| image.pixel(x as u32, y as u32);
        assert_eq!(pixel(red.x + red.w / 2.0, red.y + red.h / 2.0), RED);
        assert_eq!(pixel(blue.x + blue.w / 2.0, blue.y + blue.h / 2.0), BLUE);
        // The chosen one's frame is filled as a selection is, and the other's isn't.
        assert_ne!(
            pixel(red.x + 1.0, red.y + red.h / 2.0),
            pixel(blue.x + 1.0, blue.y + blue.h / 2.0)
        );

        simulation.click_gui("Blue");
        assert_eq!(simulation.eval::<String>("chosen"), "Blue");
    }

    #[test]
    fn a_sprite_buttons_options_are_in_a_table() {
        let folder = game(
            "gui_sprite_button_arguments",
            &[
                ("conf.luau", WINDOW),
                (
                    "main.luau",
                    "local wg = require('@wingine')
                    local sprite = wg.graphics.load_sprite_sheet('sheet.png', 1, 1):sprite(0, 0)
                    function gui(ui: Ui)
                        ui:sprite_button(sprite, 'Red', true, nil, 24, 24)
                    end",
                ),
            ],
        );
        write_png(&folder.join("sheet.png"), 1, 1, &[RED]);
        let mut simulation = simulation(&folder);
        simulation.run_frames(2);
        let err = simulation
            .game()
            .error()
            .expect("arguments in a row are an error")
            .to_string();
        assert!(err.contains("table of options"), "{err}");
    }

    #[test]
    fn buttons_are_as_big_as_asked_and_share_a_row_evenly() {
        let mut simulation = interface(
            "gui_button_size",
            "clicks = 0
            across = 0
            down = 0",
            "ui:horizontal(function(ui)
                across = ui:available_size()
                local width = (across - 8) / 2
                if ui:button('Left', { width = width, height = 40 }) then
                    clicks += 1
                end
                ui:button('Right', { width = width, height = 40 })
            end)
            ui:button('Plain')
            ui:button('A label far too long for the width it is given', { width = 80 })
            ui:button('Tall', { height = 30 })
            local _, room = ui:available_size()
            down = room",
        );
        let across = simulation.eval::<f32>("across");
        let left = simulation.gui_rect("Left").unwrap();
        let right = simulation.gui_rect("Right").unwrap();
        // Half the row each, less the space between them, filling it.
        assert!((left.w - (across - 8.0) / 2.0).abs() < 1.0, "{left:?}");
        assert!((left.h - 40.0).abs() < 1.0, "{left:?}");
        assert!((right.w - left.w).abs() < 1.0, "{right:?}");
        assert!(
            (right.x + right.w - (left.x + across)).abs() < 1.0,
            "{left:?} {right:?} across {across}"
        );
        // Without options, as big as its text; a long label wraps to the width, and is taller.
        let plain = simulation.gui_rect("Plain").unwrap();
        assert!(plain.w < left.w && plain.h < 30.0, "{plain:?}");
        let long = simulation
            .gui_rect("A label far too long for the width it is given")
            .unwrap();
        assert!(
            (long.w - 80.0).abs() < 1.0 && long.h > plain.h * 2.0,
            "{long:?}"
        );
        let tall = simulation.gui_rect("Tall").unwrap();
        assert!((tall.h - 30.0).abs() < 1.0 && tall.w < left.w, "{tall:?}");
        // Down, what's left of the window under the last button.
        let down = simulation.eval::<f32>("down");
        assert!(
            (tall.y + tall.h + down - 300.0).abs() < 12.0,
            "{tall:?} down {down}"
        );

        simulation.click_gui("Left");
        assert_eq!(simulation.eval::<u32>("clicks"), 1);
    }

    #[test]
    fn a_scroll_area_can_grow_a_compact_panel_and_shrink_with_its_content() {
        let mut sim = interface(
            "gui_scroll_panel",
            "lines = 1",
            "ui:panel('bottom', function(panel)
                 panel:scroll({height = 80, min_height = 80}, function(body)
                     for i = 1, lines do body:label('Line ' .. i) end
                 end)
             end)
             _, free = ui:available_size()",
        );
        let compact = sim.eval::<f32>("free");
        sim.exec("lines = 20");
        sim.run_frames(3);
        let expanded = sim.eval::<f32>("free");
        assert!(
            (50.0..80.0).contains(&(compact - expanded)),
            "{compact} to {expanded}"
        );
        sim.exec("lines = 1");
        sim.run_frames(3);
        assert_eq!(sim.eval::<f32>("free"), compact);
    }

    #[test]
    fn named_bottom_panels_keep_the_outer_controls_in_place() {
        let mut sim = interface(
            "gui_stacked_panels",
            "expanded = false; clicks = 0",
            "ui:panel({side='bottom', id='controls'}, function(bar)
                 if bar:button('Choose') then clicks += 1 end
             end)
             ui:panel({side='bottom', id='feedback'}, function(bar)
                 bar:label('Status')
                 if expanded then for i=1,4 do bar:label('More') end end
             end)",
        );
        let button = sim.gui_rect("Choose").unwrap();
        sim.exec("expanded = true");
        sim.step();
        assert_eq!(sim.gui_rect("Choose").unwrap(), button);
        sim.click_gui("Choose");
        assert_eq!(sim.eval::<usize>("clicks"), 1);
        let status = sim.gui_rect("Status").unwrap();
        assert!(status.y + status.h <= button.y);
    }

    #[test]
    fn an_area_takes_only_its_own_rectangle_from_the_game() {
        let mut sim = interface(
            "gui_area",
            "clicks = 0; tall = false",
            "ui:area({ id = 'bar', x = 0, y = 240, width = 250, height = 60 }, function(bar)
                 if bar:button('Choose') then clicks += 1 end
                 if tall then for i = 1, 8 do bar:label('More ' .. i) end end
             end)",
        );
        // It shows from the first frame it is laid out in, as a panel does.
        sim.step();
        let button = sim.gui_rect("Choose").unwrap();
        assert!(
            button.y >= 240.0 && button.x + button.w <= 250.0,
            "{button:?}"
        );
        let covers = |sim: &mut Simulation<LuauGame>, x: f32, y: f32| {
            sim.eval::<bool>(&format!("require('@wingine').input.gui_covers({x}, {y})"))
        };
        // Its own rectangle is the interface's, and beside and above it the game's.
        assert!(covers(&mut sim, 240.0, 295.0));
        assert!(!covers(&mut sim, 260.0, 295.0));
        assert!(!covers(&mut sim, 100.0, 230.0));
        let frame = sim.screenshot().unwrap();
        assert_ne!(frame.pixel(240, 295), frame.pixel(260, 295));
        sim.click_gui("Choose");
        assert_eq!(sim.eval::<u32>("clicks"), 1);

        // What doesn't fit is cut off, and the area stays as it was.
        sim.exec("tall = true");
        sim.run_frames(2);
        assert_eq!(sim.gui_rect("Choose").unwrap(), button);
        assert!(!covers(&mut sim, 100.0, 230.0));
        let frame = sim.screenshot().unwrap();
        assert_eq!(frame.pixel(100, 230), frame.pixel(100, 20));
    }

    #[test]
    fn an_area_given_a_clear_fill_shows_what_the_game_drew_under_it() {
        let mut sim = interface(
            "gui_area_fill",
            "clear = false
             function draw() require('@wingine').graphics.fill_rect(0, 0, 400, 300, '#ff0000') end",
            "ui:area({ id = 'bar', x = 0, y = 240, width = 250, height = 60,
                       fill = if clear then '#00000000' else nil }, function(bar)
                 bar:label('Over the game')
             end)",
        );
        let red = [255, 0, 0, 255];
        // By default it's filled as a panel is, over what the game drew.
        let frame = sim.screenshot().unwrap();
        assert_ne!(frame.pixel(240, 295), red);
        assert_eq!(frame.pixel(260, 295), red);
        sim.exec("clear = true");
        sim.step();
        let frame = sim.screenshot().unwrap();
        assert_eq!(frame.pixel(240, 295), red);
        assert!(sim.gui_rect("Over the game").is_some());
    }

    #[test]
    fn an_area_stays_under_windows_when_pressed() {
        // A window over the right of a red area, as a dragged tool window might be: pressing the
        // area leaves it under the window, as a panel stays.
        let mut sim = interface(
            "gui_area_under_window",
            "clicks = 0",
            "ui:window({ title = 'Tools', x = 150, y = 0, width = 200, resizable = false },
                 function(tools) for _, row in { 'a', 'b', 'c', 'd', 'e' } do tools:label(row) end end)
             ui:area({ id = 'bar', x = 0, y = 40, width = 250, height = 60, fill = '#ff0000' },
                 function(bar) if bar:button('Choose') then clicks += 1 end end)",
        );
        // Windows fade in.
        sim.run_frames(10);
        let tools = sim.gui_rect("Tools").unwrap();
        assert!(tools.x < 230.0 && tools.y + tools.h > 70.0, "{tools:?}");
        let red = [255, 0, 0, 255];
        let check = |sim: &mut Simulation<LuauGame>, when: &str| {
            let frame = sim.screenshot().unwrap();
            // Where the window is over the area, where it's alone, and where the area is alone.
            let [over, window, area] =
                [(230, 70), (330, 70), (100, 70)].map(|(x, y)| frame.pixel(x, y));
            assert_eq!(area, red, "{when}");
            assert_eq!(over, window, "{when}, the area came over the window");
        };
        check(&mut sim, "shown");
        sim.click_gui("Choose");
        sim.run_frames(2);
        assert_eq!(sim.eval::<u32>("clicks"), 1);
        check(&mut sim, "pressed");
    }

    #[test]
    fn an_area_refuses_a_place_or_size_that_isnt_points() {
        for (options, message) in [
            ("{ x = 0, y = 0, width = 10, height = 10 }", "need its `id`"),
            (
                "{ id = 'a', y = 0, width = 10, height = 10 }",
                "an area's x is",
            ),
            (
                "{ id = 'a', x = 0, y = 0, width = -1, height = 10 }",
                "an area's width is",
            ),
            (
                "{ id = 'a', x = 0, y = 0, width = 10 }",
                "need its `height`",
            ),
            (
                "{ id = 'a', x = 0, y = 0, width = 10, height = 10, side = 'top' }",
                "options are `id`, `x`",
            ),
        ] {
            let main = format!("function gui(ui: Ui)\nui:area({options}, function() end)\nend");
            let folder = game(
                "gui_area_option",
                &[("conf.luau", WINDOW), ("main.luau", &main)],
            );
            let mut simulation = simulation(&folder);
            simulation.run_frames(2);
            let error = simulation.game().error().expect("the game stopped");
            assert!(error.to_string().contains(message), "{error}");
        }
    }

    #[test]
    fn secondary_button_clicks_keep_release_modifiers_and_primary_activation() {
        let mut sim = interface(
            "gui_secondary_button",
            "primary = 0; secondary = 0; modified = false; plain = false",
            "local clicked, other, held = ui:button('Choose', { hover = 'A choice' })
             if clicked then
                 primary += 1
                 plain = not held.ctrl and not held.alt and not held.shift
             end
             if other then
                 secondary += 1
                 modified = held.ctrl and not held.alt and not held.shift
                 -- The `ui` a click was handled with still lays out.
                 ui:label('Chosen')
             end
             assert((held ~= nil) == (clicked or other))",
        );
        let r = sim.gui_rect("Choose").unwrap();
        sim.move_mouse(r.x + r.w / 2.0, r.y + r.h / 2.0);
        sim.key_down(Key::LeftControl);
        sim.mouse_down(MouseButton::Right);
        sim.step();
        assert!(sim.eval::<bool>("primary == 0 and secondary == 0"));
        sim.mouse_up(MouseButton::Right);
        sim.key_up(Key::LeftControl);
        sim.step();
        assert!(sim.eval::<bool>("primary == 0 and secondary == 1 and modified"));
        sim.click_gui("Choose");
        assert!(sim.eval::<bool>("primary == 1 and secondary == 1 and plain"));
    }

    #[test]
    fn a_selected_button_shows_as_chosen_until_the_game_says_otherwise() {
        let mut sim = interface(
            "gui_selected_button",
            "open = 'North'; clicks = 0",
            "for _, name in { 'North', 'South' } do
                 if ui:button(name, { width = 80, selected = open == name }) then clicks += 1 end
             end
             ui:button('Plain', { width = 80 })",
        );
        // Beside the text, where only the button's fill is, with the pointer off every button.
        let fill = |sim: &mut Simulation<LuauGame>, label: &str| {
            let r = sim.gui_rect(label).unwrap();
            let frame = sim.screenshot().unwrap();
            frame.pixel((r.x + 4.0) as u32, (r.y + r.h / 2.0) as u32)
        };
        sim.move_mouse(390.0, 290.0);
        sim.step();
        let plain = fill(&mut sim, "Plain");
        assert_ne!(fill(&mut sim, "North"), plain);
        assert_eq!(fill(&mut sim, "South"), plain);

        // A click is only a click: the button stays as the game says until it says otherwise.
        sim.click_gui("South");
        sim.move_mouse(390.0, 290.0);
        sim.step();
        assert_eq!(sim.eval::<u32>("clicks"), 1);
        assert_ne!(fill(&mut sim, "North"), plain);
        assert_eq!(fill(&mut sim, "South"), plain);
        sim.exec("open = 'South'");
        sim.step();
        assert_eq!(fill(&mut sim, "North"), plain);
        assert_ne!(fill(&mut sim, "South"), plain);
    }

    #[test]
    fn a_button_refuses_sizes_that_arent_points() {
        for (options, message) in [
            ("{ width = -1 }", "a button's width is a number of points"),
            (
                "{ height = math.huge }",
                "a button's height is a number of points",
            ),
            ("{ size = 3 }", "a button's options are"),
        ] {
            let main = format!("function gui(ui: Ui)\nui:button('Sized', {options})\nend");
            let folder = game(
                "gui_button_option",
                &[("conf.luau", WINDOW), ("main.luau", &main)],
            );
            let mut simulation = simulation(&folder);
            simulation.run_frames(2);
            let error = simulation.game().error().expect("the game stopped");
            assert!(error.to_string().contains(message), "{error}");
        }
    }

    #[test]
    fn containers_lay_out_what_their_functions_add() {
        let simulation = interface(
            "gui_containers",
            "",
            "ui:window('Outer', function(ui)
                ui:heading('Heading')
                ui:collapsing('Folded', function(ui)
                    ui:label('Hidden until opened')
                end)
                ui:grid('table', function(ui)
                    ui:label('Name')
                    ui:monospace('Value')
                    ui:end_row()
                end)
                ui:enabled(false, function(ui)
                    ui:button('Disabled')
                end)
                ui:group(function(ui)
                    ui:vertical(function(ui)
                        ui:small('Small')
                        ui:separator()
                        ui:space(4)
                        ui:label('Colored', '#ff0000')
                    end)
                end)
                ui:scroll(function(ui)
                    ui:label('Scrolled')
                end)
            end)",
        );
        for label in [
            "Heading", "Folded", "Name", "Value", "Disabled", "Small", "Colored", "Scrolled",
        ] {
            assert!(simulation.gui_rect(label).is_some(), "{label}");
        }
        assert!(simulation.gui_rect("Hidden until opened").is_none());
        let name = simulation.gui_rect("Name").unwrap();
        let value = simulation.gui_rect("Value").unwrap();
        assert!(
            value.x > name.x && (value.y - name.y).abs() < 4.0,
            "{name:?} {value:?}"
        );
    }

    #[test]
    fn containers_hold_others_of_their_kind() {
        let simulation = interface(
            "gui_nested",
            "",
            "ui:window('Nested', function(ui)
                ui:enabled(true, function(ui)
                    ui:enabled(false, function(ui)
                        ui:button('Twice disabled')
                    end)
                end)
                ui:horizontal(function(ui)
                    ui:horizontal(function(ui)
                        ui:label('Left')
                        ui:label('Right')
                    end)
                end)
                ui:vertical(function(ui)
                    ui:vertical(function(ui)
                        ui:group(function(ui)
                            ui:group(function(ui)
                                ui:collapsing('Outer', function(ui) end)
                                ui:scroll(function(ui)
                                    ui:scroll(function(ui)
                                        ui:label('Deep')
                                    end)
                                end)
                            end)
                        end)
                    end)
                end)
                ui:grid('outer', function(ui)
                    ui:grid('inner', function(ui)
                        ui:label('Cell')
                        ui:end_row()
                    end)
                    ui:end_row()
                end)
            end)",
        );
        for label in ["Twice disabled", "Left", "Right", "Deep", "Cell", "Outer"] {
            assert!(simulation.gui_rect(label).is_some(), "{label}");
        }
        let left = simulation.gui_rect("Left").unwrap();
        let right = simulation.gui_rect("Right").unwrap();
        assert!(
            right.x > left.x && (right.y - left.y).abs() < 4.0,
            "{left:?} {right:?}"
        );
    }

    #[test]
    fn a_ui_used_inside_its_own_container_fails() {
        let folder = game(
            "gui_outer_busy",
            &[
                ("conf.luau", WINDOW),
                (
                    "main.luau",
                    "function gui(ui: Ui)
                        ui:window('Busy', function(inner)
                            ui:label('The outer one')
                        end)
                    end",
                ),
            ],
        );
        let mut simulation = simulation(&folder);
        simulation.run_frames(2);
        let err = stopped_with(&simulation);
        assert!(err.contains("borrow"), "{err}");
    }

    #[test]
    fn errors_in_gui_stop_the_game() {
        let folder = game(
            "gui_error",
            &[
                ("conf.luau", WINDOW),
                (
                    "main.luau",
                    "function gui(ui: Ui)
                        ui:window('Broken', function(ui)
                            ui:panel('middle', function(ui) end)
                        end)
                    end",
                ),
            ],
        );
        let mut simulation = simulation(&folder);
        simulation.step();
        let err = stopped_with(&simulation);
        assert!(err.contains(r#"not "middle""#), "{err}");
    }

    #[test]
    fn a_ui_kept_after_gui_returns_fails() {
        let folder = game(
            "gui_kept",
            &[
                ("conf.luau", WINDOW),
                (
                    "main.luau",
                    "local kept = nil
                    function gui(ui: Ui)
                        kept = ui
                    end
                    function update()
                        if kept then
                            kept:label('Too late')
                        end
                    end",
                ),
            ],
        );
        let mut simulation = simulation(&folder);
        simulation.run_frames(2);
        let err = stopped_with(&simulation);
        assert!(err.contains("destructed"), "{err}");
    }

    #[test]
    fn a_canvas_scene_enlarges_its_own_pixels_under_gui_ink() {
        let mut sim = interface(
            "gui_canvas_scene",
            "g = require('@wingine').graphics
             resolution = 4
             show = true",
            "if show then
                ui:canvas({label='Scene', width=80, height=40}, function(p)
                    p:scene(resolution, 2, function()
                        local w, h = g.size()
                        assert(w == resolution and h == 2)
                        previous_quads = g.frame_stats().quads
                        g.clear('#0000ff')
                        g.fill_rect(1, 0, 1, h, '#ff0000')
                    end)
                    p:fill_rect(5, 4, 1, 16, '#00ff00')
                end)
             end
             ui:canvas({label='Other', width=20, height=20}, function(p)
                 p:scene(1, 1, function() g.clear('#ffff00') end)
             end)",
        );
        for width in [4, 8] {
            sim.exec(&format!("resolution = {width}"));
            sim.step();
            assert_eq!(sim.eval::<u32>("previous_quads"), 1);
            let r = sim.gui_rect("Scene").unwrap();
            let other = sim.gui_rect("Other").unwrap();
            let image = sim.screenshot().unwrap();
            let at = |x, y| image.pixel(r.x as u32 + x, r.y as u32 + y);
            let cell = 80 / width;
            assert_eq!(at(cell - 1, 22), [0, 0, 255, 255]);
            assert_eq!(at(cell, 22), [255, 0, 0, 255]);
            assert_eq!(at(2 * cell - 1, 22), [255, 0, 0, 255]);
            assert_eq!(at(2 * cell, 22), [0, 0, 255, 255]);
            assert_eq!(at(5, 10), [0, 255, 0, 255]);
            assert_eq!(
                image.pixel(other.x as u32 + 1, other.y as u32 + 1),
                [255, 255, 0, 255]
            );
        }
        sim.exec("show = false");
        sim.step();
        let other = sim.gui_rect("Other").unwrap();
        assert_eq!(
            sim.screenshot()
                .unwrap()
                .pixel(other.x as u32 + 1, other.y as u32 + 1),
            [255, 255, 0, 255]
        );
    }

    #[test]
    fn a_canvas_takes_the_room_left_and_paints_in_it() {
        let mut simulation = interface(
            "gui_canvas_paint",
            "size = nil
            measured = nil
            painted = nil",
            "ui:panel('top', function(ui)
                ui:label('Above')
            end)
            ui:canvas('Picture', function(paint)
                size = { paint:size() }
                paint:fill_rect(10, 10, 20, 20, '#ff0000')
                paint:fill_circle(70, 20, 10, '#0000ff')
                paint:outline_rect(100, 10, 30, 30, '#00ff00', 4)
                paint:fill_polygon({ 150, 10, 190, 10, 170, 40 }, '#ffff00')
                paint:path({ 200, 10, 220, 30, 240, 10 }, '#ff00ff', 2)
                paint:line(250, 25, 290, 25, '#00ffff', 3)
                paint:outline_circle(320, 25, 15, '#ffffff', 2)
                -- Over the panel above, which the canvas doesn't reach.
                paint:fill_rect(10, -40, 380, 45, '#ffffff')
                measured = { paint:measure('Wide words', { size = 20 }) }
                painted = { paint:text('Wide words', 200, 100, '#ffffff', { size = 20, align = 'center' }) }
            end)",
        );
        // From under the panel to the bottom and sides of the window.
        let above = simulation.gui_rect("Above").unwrap();
        let picture = simulation.gui_rect("Picture").unwrap();
        assert!(picture.y >= above.y + above.h, "{above:?} {picture:?}");
        assert!(
            picture.y + picture.h <= 300.0 && picture.h > 240.0,
            "{picture:?}"
        );
        assert!(picture.w > 380.0, "{picture:?}");
        let (width, height): (f32, f32) = simulation.eval("size[1], size[2]");
        assert!((width - picture.w).abs() < 1.0, "{width} {picture:?}");
        assert!((height - picture.h).abs() < 1.0, "{height} {picture:?}");

        let image = simulation.screenshot().unwrap();
        let at = |x: f32, y: f32| image.pixel((picture.x + x) as u32, (picture.y + y) as u32);
        let near = |pixel: [u8; 4], color: [u8; 3]| {
            pixel[..3]
                .iter()
                .zip(color)
                .all(|(&a, b)| a.abs_diff(b) <= 8)
        };
        assert!(near(at(20.0, 20.0), [255, 0, 0]), "{:?}", at(20.0, 20.0));
        assert!(near(at(70.0, 20.0), [0, 0, 255]), "{:?}", at(70.0, 20.0));
        // An outline, inside its edges, with nothing in its middle.
        assert!(near(at(101.0, 25.0), [0, 255, 0]), "{:?}", at(101.0, 25.0));
        assert!(!near(at(115.0, 25.0), [0, 255, 0]), "{:?}", at(115.0, 25.0));
        assert!(
            near(at(170.0, 20.0), [255, 255, 0]),
            "{:?}",
            at(170.0, 20.0)
        );
        assert!(
            near(at(270.0, 25.0), [0, 255, 255]),
            "{:?}",
            at(270.0, 25.0)
        );
        assert!(
            !near(at(320.0, 25.0), [255, 255, 255]),
            "{:?}",
            at(320.0, 25.0)
        );
        // Clipped to the canvas: white in it, and none over the panel.
        assert!(
            near(at(200.0, 2.0), [255, 255, 255]),
            "{:?}",
            at(200.0, 2.0)
        );
        assert!(
            !near(at(200.0, -4.0), [255, 255, 255]),
            "{:?}",
            at(200.0, -4.0)
        );

        // Text says how big it is, as measuring it does, centered on where it's painted.
        let measured: (f32, f32) = simulation.eval("measured[1], measured[2]");
        let painted: (f32, f32) = simulation.eval("painted[1], painted[2]");
        assert_eq!(measured, painted);
        assert!(measured.0 > 60.0 && measured.1 >= 20.0, "{measured:?}");
        let lit = |from: f32, to: f32| {
            (from as u32..to as u32).any(|x| {
                (100..100 + measured.1 as u32)
                    .any(|y| near(at(x as f32, y as f32), [255, 255, 255]))
            })
        };
        assert!(lit(200.0 - measured.0 / 2.0, 200.0));
        assert!(lit(200.0, 200.0 + measured.0 / 2.0));
        assert!(!lit(200.0 + measured.0 / 2.0 + 2.0, 380.0));
    }

    #[test]
    fn a_canvas_says_what_the_pointer_did_to_it() {
        let mut simulation = interface(
            "gui_canvas_input",
            "seen = nil
            clicks = 0
            dragged = { 0, 0 }
            scrolled = 0",
            "ui:panel({ side = 'left', size = 100 }, function(ui)
                ui:label('Beside')
            end)
            ui:canvas({ label = 'Board', width = 200, height = 150 }, function(paint, input)
                seen = input
                if input.clicked then
                    clicks += 1
                end
                dragged[1] += input.dragged_x
                dragged[2] += input.dragged_y
                scrolled += input.scrolled_y
            end)",
        );
        let board = simulation.gui_rect("Board").unwrap();
        assert!(
            (board.w - 200.0).abs() < 1.0 && (board.h - 150.0).abs() < 1.0,
            "{board:?}"
        );

        // Where the pointer is, from the canvas's corner, while it's over it, and nowhere once
        // it's off it.
        simulation.move_mouse(board.x + 30.0, board.y + 40.0);
        simulation.run_frames(2);
        assert!(simulation.eval::<bool>("seen.hovered"));
        let (x, y): (f32, f32) = simulation.eval("seen.x, seen.y");
        assert!((x - 30.0).abs() < 1.0 && (y - 40.0).abs() < 1.0, "{x} {y}");
        simulation.move_mouse(board.x + 250.0, board.y + 40.0);
        simulation.run_frames(2);
        assert!(simulation.eval::<bool>("not seen.hovered and seen.x == nil"));

        simulation.click(MouseButton::Left, board.x + 50.0, board.y + 50.0);
        simulation.run_frames(2);
        assert_eq!(simulation.eval::<u32>("clicks"), 1);
        assert!(simulation.eval::<bool>("not seen.clicked"));

        // Dragged, from when the pointer has moved far enough for a drag, which isn't a click.
        simulation.move_mouse(board.x + 50.0, board.y + 50.0);
        simulation.mouse_down(MouseButton::Left);
        simulation.step();
        for step in 1..=8 {
            let step = step as f32;
            simulation.move_mouse(board.x + 50.0 + 5.0 * step, board.y + 50.0 + 2.0 * step);
            simulation.step();
        }
        // Still where it is while it drags, past the canvas's edge.
        simulation.move_mouse(board.x + 250.0, board.y + 66.0);
        simulation.step();
        assert!(simulation.eval::<bool>("seen.x ~= nil"));
        simulation.mouse_up(MouseButton::Left);
        simulation.run_frames(2);
        let (dx, dy): (f32, f32) = simulation.eval("dragged[1], dragged[2]");
        assert!(dx > 180.0 && dx <= 200.0, "{dx}");
        assert!(dy > 8.0 && dy <= 16.0, "{dy}");
        assert_eq!(simulation.eval::<u32>("clicks"), 1);

        // The wheel, turned away over it, scrolls up; turned off it, nothing.
        simulation.move_mouse(board.x + 100.0, board.y + 100.0);
        simulation.step();
        simulation.scroll(0.0, 1.0);
        simulation.run_frames(30);
        let up: f32 = simulation.eval("scrolled");
        assert!(up > 0.0, "{up}");
        simulation.move_mouse(board.x + 250.0, board.y + 100.0);
        simulation.step();
        simulation.scroll(0.0, 1.0);
        simulation.run_frames(30);
        assert_eq!(simulation.eval::<f32>("scrolled"), up);
        assert!(simulation.eval::<bool>("seen.zoom == 1"));
    }

    #[test]
    fn a_canvas_says_where_it_is_for_drawing_behind_it() {
        let mut simulation = interface(
            "gui_canvas_bounds",
            "local wg = require('@wingine')
            bounds = nil
            function draw()
                wg.graphics.clear('#000000')
                if bounds then
                    wg.graphics.fill_rect(bounds.x, bounds.y, bounds.width, bounds.height, '#ff0000')
                end
            end",
            "ui:panel('top', function(ui)
                ui:label('Above')
            end)
            ui:panel({ side = 'left', size = 120 }, function(ui)
                ui:label('Beside')
            end)
            ui:canvas('Stage', function(paint)
                bounds = paint:bounds()
            end)",
        );
        let stage = simulation.gui_rect("Stage").unwrap();
        let bounds: (f32, f32, f32, f32) =
            simulation.eval("bounds.x, bounds.y, bounds.width, bounds.height");
        assert_eq!(bounds, (stage.x, stage.y, stage.w, stage.h));
        // Right of the panel beside it, which shrinks to its label, and under the one above.
        assert!(stage.x > 50.0 && stage.y > 10.0, "{stage:?}");
        // What's drawn there shows through the canvas, and the panels cover the rest.
        let frame = simulation.screenshot().unwrap();
        let (x, y) = (
            (stage.x + stage.w / 2.0) as u32,
            (stage.y + stage.h / 2.0) as u32,
        );
        assert_eq!(frame.pixel(x, y), [255, 0, 0, 255]);
        assert_ne!(frame.pixel(20, (stage.y + 20.0) as u32), [255, 0, 0, 255]);
    }

    #[test]
    fn a_paint_kept_after_its_canvas_returns_fails() {
        let folder = game(
            "gui_canvas_kept",
            &[
                ("conf.luau", WINDOW),
                (
                    "main.luau",
                    "local kept = nil
                    function gui(ui: Ui)
                        ui:canvas('Kept', function(paint)
                            kept = paint
                        end)
                        kept:fill_rect(0, 0, 10, 10, '#ffffff')
                    end",
                ),
            ],
        );
        let mut simulation = simulation(&folder);
        simulation.run_frames(2);
        let err = stopped_with(&simulation);
        assert!(err.contains("destructed"), "{err}");
    }

    #[test]
    fn a_canvas_says_what_it_was_given_wrong() {
        for (test, canvas, said) in [
            (
                "gui_canvas_option",
                "ui:canvas({ label = 'Wrong', colour = 'red' }, function() end)",
                "not `colour`",
            ),
            (
                "gui_canvas_label",
                "ui:canvas({ width = 10 }, function() end)",
                "need its `label`",
            ),
            (
                "gui_canvas_path",
                "ui:canvas('Wrong', function(paint) paint:path({ 1, 2, 3 }, '#ffffff') end)",
                "not 3 numbers",
            ),
            (
                "gui_canvas_align",
                "ui:canvas('Wrong', function(paint)
                    paint:text('Hi', 0, 0, '#ffffff', { align = 'middle' })
                end)",
                r#"not "middle""#,
            ),
        ] {
            let main = format!("function gui(ui: Ui)\n{canvas}\nend");
            let folder = game(test, &[("conf.luau", WINDOW), ("main.luau", &main)]);
            let mut simulation = simulation(&folder);
            simulation.run_frames(2);
            let err = stopped_with(&simulation);
            assert!(err.contains(said), "{test}: {err}");
        }
    }
}

/// Games reloading in place, as they do watching their folders when a file changes.
mod reload {
    use std::{
        thread,
        time::{Duration, Instant},
    };

    use super::*;

    /// A scene whose root's props have a `title`.
    fn titled(title: &str) -> String {
        format!("return {{ format = 1, props = {{ title = '{title}' }} }}")
    }

    #[test]
    fn reloading_runs_the_changed_scripts_and_reads_assets_again() {
        let folder = game(
            "reload_changes",
            &[
                (
                    "main.luau",
                    "local wg = require('@wingine')
                    value = require('./module').value
                    room = wg.scene.load('room.scene.luau')",
                ),
                ("module.luau", "return { value = 1 }"),
                ("room.scene.luau", &titled("Old")),
            ],
        );
        let mut simulation = simulation(&folder);
        simulation.step();
        assert_eq!(simulation.eval::<f64>("value"), 1.0);
        assert_eq!(simulation.eval::<String>("room:props().title"), "Old");

        fs::write(folder.join("module.luau"), "return { value = 2 }").unwrap();
        fs::write(folder.join("room.scene.luau"), titled("New")).unwrap();
        simulation.reload();
        assert!(simulation.game().error().is_none());
        assert_eq!(simulation.eval::<f64>("value"), 2.0);
        assert_eq!(simulation.eval::<String>("room:props().title"), "New");
    }

    #[test]
    fn reloaded_games_keep_their_arguments() {
        let folder = game(
            "reload_arguments",
            &[("main.luau", "got = require('@wingine').arguments()")],
        );
        let config = runtime::Config {
            arguments: vec!["urban".into()],
            ..runtime::config(&folder).unwrap()
        };
        let mut simulation = Simulation::new(&config.window, |ctx| {
            LuauGame::load_with(ctx, &folder, &config)
        })
        .unwrap();
        simulation.reload();
        assert!(simulation.game().error().is_none());
        assert_eq!(simulation.eval::<Vec<String>>("got"), ["urban"]);
    }

    #[test]
    fn what_reloading_returns_the_reloaded_game_gets() {
        let folder = game(
            "reload_kept",
            &[(
                "main.luau",
                "local wg = require('@wingine')
                count = 0
                started = wg.window.reloaded()
                function update() count += 1 end
                function reloading()
                    return { count = count, name = 'kept', list = { 1, 2 } }
                end",
            )],
        );
        let mut simulation = simulation(&folder);
        assert!(
            simulation.eval::<bool>("started == nil"),
            "it started fresh"
        );
        simulation.run_frames(3);

        simulation.reload();
        assert_eq!(
            simulation.eval::<(f64, String, f64, f64)>(
                "started.count, started.name, started.list[2], count"
            ),
            (3.0, "kept".into(), 2.0, 0.0)
        );
        // Each call returns a copy of its own.
        simulation.exec("local wg = require('@wingine') wg.window.reloaded().count = 99");
        assert_eq!(
            simulation.eval::<f64>("require('@wingine').window.reloaded().count"),
            3.0
        );

        // A game without `reloading` keeps nothing.
        fs::write(
            folder.join("main.luau"),
            "local wg = require('@wingine') started = wg.window.reloaded()",
        )
        .unwrap();
        simulation.reload();
        simulation.reload();
        assert!(simulation.eval::<bool>("started == nil"));
    }

    #[test]
    fn a_failing_reloading_keeps_nothing() {
        let folder = game(
            "reload_failing",
            &[("main.luau", "function reloading() error('no state') end")],
        );
        let mut simulation = simulation(&folder);
        // Its own `reloading` fails, then the next game's gives what saves can't hold.
        fs::write(
            folder.join("main.luau"),
            "local wg = require('@wingine')
            started = wg.window.reloaded()
            function reloading() return { act = function() end } end",
        )
        .unwrap();
        simulation.reload();
        assert!(simulation.game().error().is_none());
        assert!(simulation.eval::<bool>("started == nil"));
        simulation.reload();
        assert!(simulation.game().error().is_none());
        assert!(simulation.eval::<bool>("started == nil"));
    }

    #[test]
    fn reloaded_games_start_with_no_sounds_or_bindings() {
        let folder = game(
            "reload_reset",
            &[(
                "main.luau",
                "local wg = require('@wingine')
                wg.input.bind('jump', { 'Space' })
                wg.audio.play(wg.audio.load('sounds/blip.wav'))
                wg.audio.play_music('sounds/blip.wav')
                hum = wg.audio.play_stream(8000)",
            )],
        );
        let sounds = folder.join("sounds");
        fs::create_dir_all(&sounds).unwrap();
        let blip = concat!(env!("CARGO_MANIFEST_DIR"), "/examples/sounds/blip.wav");
        fs::copy(blip, sounds.join("blip.wav")).unwrap();
        let mut simulation = simulation(&folder);
        simulation.step();
        assert_eq!(simulation.context().audio().sounds_playing(), 1);
        assert_eq!(simulation.context().audio().streams_playing(), 1);
        assert!(simulation.context().audio().music_playing());

        fs::write(
            folder.join("main.luau"),
            "local wg = require('@wingine') function update() jumping = wg.input.held('jump') end",
        )
        .unwrap();
        simulation.reload();
        simulation.step();
        assert_eq!(simulation.context().audio().sounds_playing(), 0);
        assert!(!simulation.context().audio().music_playing());
        assert_eq!(simulation.context().audio().streams_playing(), 0);
        simulation.hold(Key::Space, 0.1);
        assert!(!simulation.eval::<bool>("jumping"), "the action is unbound");
    }

    #[test]
    fn a_game_stopped_by_an_error_reloads_once_fixed_keeping_its_state() {
        let folder = game(
            "reload_fixed",
            &[(
                "main.luau",
                "count = 5
                function reloading() return { count = count } end
                function update() error('broken') end",
            )],
        );
        let mut simulation = simulation(&folder);
        simulation.step();
        assert!(stopped_with(&simulation).contains("broken"));

        fs::write(
            folder.join("main.luau"),
            "local wg = require('@wingine')
            count = wg.window.reloaded().count
            function update() count += 1 end",
        )
        .unwrap();
        simulation.reload();
        assert!(simulation.game().error().is_none());
        simulation.step();
        assert_eq!(simulation.eval::<f64>("count"), 6.0);
    }

    #[test]
    fn a_failed_reload_shows_its_error_and_keeps_the_state_for_the_next() {
        let folder = game(
            "reload_broken",
            &[(
                "main.luau",
                "count = 7
                function reloading() return { count = count } end",
            )],
        );
        let mut simulation = simulation(&folder);

        fs::write(folder.join("main.luau"), "count = = 1").unwrap();
        simulation.reload();
        let err = stopped_with(&simulation);
        assert!(err.contains("main.luau"), "{err}");
        // The old game went with its VM.
        assert!(simulation.eval::<bool>("count == nil"));
        simulation.step();

        fs::write(
            folder.join("main.luau"),
            "local wg = require('@wingine') kept = wg.window.reloaded()",
        )
        .unwrap();
        simulation.reload();
        assert!(simulation.game().error().is_none());
        assert_eq!(simulation.eval::<f64>("kept.count"), 7.0);
    }

    #[test]
    fn settings_are_read_again_but_the_window_keeps_its_own() {
        let folder = game(
            "reload_settings",
            &[("conf.luau", SMALL_WINDOW), ("main.luau", "")],
        );
        let mut simulation = simulation(&folder);
        fs::write(
            folder.join("conf.luau"),
            "return { title = 'Bigger', resolution = { width = 40, height = 40 } }",
        )
        .unwrap();
        simulation.reload();
        assert!(simulation.game().error().is_none());
        assert_eq!(
            simulation.eval::<(f32, f32)>("require('@wingine').graphics.size()"),
            (20.0, 20.0)
        );

        fs::write(folder.join("conf.luau"), "return { colour = 'red' }").unwrap();
        simulation.reload();
        let err = stopped_with(&simulation);
        assert!(err.contains("conf.luau") && err.contains("colour"), "{err}");
    }

    #[test]
    fn games_showing_errors_start_stopped_by_them() {
        let folder = game(
            "showing_errors",
            &[("main.luau", "error('broken at start')")],
        );
        let config = runtime::config(&folder).unwrap();
        let mut simulation = Simulation::new(&config.window, |ctx| {
            LuauGame::load_showing_errors(ctx, &folder, &config)
        })
        .expect("a game that fails to load still starts");
        assert!(stopped_with(&simulation).contains("broken at start"));
        simulation.step();
        assert!(stopped_with(&simulation).contains("broken at start"));
    }

    #[test]
    fn watching_games_start_stopped_by_errors_and_reload_as_files_change() {
        let folder = game(
            "reload_watching",
            &[("main.luau", "error('broken at start')")],
        );
        let config = runtime::config(&folder).unwrap();
        let mut simulation = Simulation::new(&config.window, |ctx| {
            LuauGame::load_watching(ctx, &folder, &config)
        })
        .expect("a game that fails to load still starts");
        assert!(stopped_with(&simulation).contains("broken at start"));

        fs::write(folder.join("main.luau"), "fixed = true").unwrap();
        let start = Instant::now();
        while simulation.game().error().is_some() {
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "the game never reloaded"
            );
            thread::sleep(Duration::from_millis(20));
            simulation.step();
        }
        assert!(simulation.eval::<bool>("fixed"));
    }
}
