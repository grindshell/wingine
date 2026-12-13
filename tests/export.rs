//! Tests for exporting games to ship, end to end: `wingine export`, then the exported executable
//! started with nothing, as a player double-clicking it starts it, run headlessly by a script;
//! and what the executable takes before a game's arguments, as `--log`.

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

use wingine::headless::Image;

/// A fresh folder for `test`, holding a game of `files`, by their paths in its `game` folder.
fn folder(test: &str, files: &[(&str, &str)]) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("export-tests")
        .join(test);
    if folder.exists() {
        fs::remove_dir_all(&folder).unwrap();
    }
    for (path, contents) in files {
        let path = folder.join("source").join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
    folder
}

/// A game called `tiny`, its 20x20 canvas the window, so screenshots are canvas pixels.
const CONF: &str = "return {
    identity = 'tiny',
    width = 20,
    height = 20,
    resolution = { width = 20, height = 20 },
}";

/// Exports the game in `folder`'s `source` to its `shipped`, with the `wingine` built for tests.
fn export(folder: &Path) -> Output {
    let output = Command::new(env!("CARGO_BIN_EXE_wingine"))
        .arg("export")
        .arg(folder.join("source"))
        .arg(folder.join("shipped"))
        .output()
        .unwrap();
    let printed = String::from_utf8_lossy(&output.stdout).into_owned()
        + &String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{printed}");
    output
}

/// Starts the exported executable in `folder` with no arguments, running a script that takes a
/// screenshot after a few frames, and returns the screenshot.
fn play(folder: &Path) -> Image {
    let executable = folder
        .join("shipped")
        .join(format!("tiny{}", std::env::consts::EXE_SUFFIX));
    play_with(folder, Command::new(&executable))
}

/// Runs `command` from `folder`, running a script that takes a screenshot after a few frames, and
/// returns the screenshot.
fn play_with(folder: &Path, command: Command) -> Image {
    run_with(folder, command);
    Image::load_png(folder.join("check/shot.png")).unwrap()
}

/// Runs `command` from `folder`, as `play_with` does, and returns what it printed to standard
/// error.
fn run_with(folder: &Path, mut command: Command) -> String {
    let script = folder.join("check/play.txt");
    fs::create_dir_all(script.parent().unwrap()).unwrap();
    fs::write(&script, "wait 3\nscreenshot shot.png\n").unwrap();
    // From somewhere else, as a double-click starts it, so it finds the game beside itself.
    let output = command
        .current_dir(folder)
        .env("WINGINE_SCRIPT", &script)
        .output()
        .unwrap();
    let printed = String::from_utf8_lossy(&output.stdout).into_owned()
        + &String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{printed}");
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn exported_games_start_with_nothing_but_a_double_click() {
    let folder = folder(
        "plays",
        &[
            ("conf.luau", CONF),
            (
                "main.luau",
                "local wg = require('@wingine') function draw() wg.graphics.clear(require('./look').background) end",
            ),
            ("look.luau", "return { background = '#336699' }"),
            ("look.test.luau", "test('left out', function() end)"),
        ],
    );
    let output = export(&folder);
    let printed = String::from_utf8_lossy(&output.stdout);
    assert!(printed.contains("3 files of the game"), "{printed}");
    let game = folder.join("shipped/game");
    assert!(game.join("look.luau").is_file());
    assert!(!game.join("look.test.luau").exists());

    let shot = play(&folder);
    assert_eq!(shot.width(), 20);
    assert_eq!(shot.pixel(10, 10), [0x33, 0x66, 0x99, 0xff]);
}

#[test]
fn games_get_the_words_after_their_commands_double_dash() {
    let folder = folder(
        "arguments",
        &[
            ("conf.luau", CONF),
            (
                "main.luau",
                "local wg = require('@wingine')
                local background = wg.arguments()[1] or '#336699'
                function draw() wg.graphics.clear(background) end",
            ),
        ],
    );
    let mut run = Command::new(env!("CARGO_BIN_EXE_wingine"));
    run.arg(folder.join("source")).args(["--", "#993366"]);
    assert_eq!(
        play_with(&folder, run).pixel(10, 10),
        [0x99, 0x33, 0x66, 0xff]
    );

    export(&folder);
    let executable = folder
        .join("shipped")
        .join(format!("tiny{}", std::env::consts::EXE_SUFFIX));
    let mut shipped = Command::new(&executable);
    shipped.args(["--", "#669933"]);
    assert_eq!(
        play_with(&folder, shipped).pixel(10, 10),
        [0x66, 0x99, 0x33, 0xff],
        "an exported game started from a command"
    );
    assert_eq!(
        play(&folder).pixel(10, 10),
        [0x33, 0x66, 0x99, 0xff],
        "and none, by a double-click"
    );
}

#[test]
fn what_a_game_prints_goes_to_the_file_log_names() {
    let folder = folder(
        "logged",
        &[
            ("conf.luau", CONF),
            (
                "main.luau",
                "local wg = require('@wingine')
                print('loaded', wg.arguments()[1], nil)
                local said = false
                function update()
                    if not said then
                        said = true
                        print('updated')
                    end
                end",
            ),
        ],
    );
    let log = folder.join("logs/runs/played.log");
    let mut run = Command::new(env!("CARGO_BIN_EXE_wingine"));
    run.arg("--log")
        .arg(&log)
        .arg(folder.join("source"))
        .args(["--", "first"]);
    let printed = run_with(&folder, run);
    assert_eq!(
        fs::read_to_string(&log).unwrap(),
        "loaded\tfirst\tnil\nupdated\n",
        "made with its folders, untagged"
    );
    assert!(!printed.contains("loaded"), "{printed}");

    // Afresh each run, and by an exported game started from a command.
    export(&folder);
    let executable = folder
        .join("shipped")
        .join(format!("tiny{}", std::env::consts::EXE_SUFFIX));
    let mut shipped = Command::new(&executable);
    shipped.arg("--log").arg(&log).args(["--", "second"]);
    run_with(&folder, shipped);
    assert_eq!(
        fs::read_to_string(&log).unwrap(),
        "loaded\tsecond\tnil\nupdated\n"
    );
}

#[test]
fn exported_games_show_errors_loading_them_in_their_windows() {
    // The color the engine shows errors on.
    const ERROR: [u8; 4] = [0x30, 0x10, 0x18, 0xff];
    let folder = folder(
        "broken",
        &[("conf.luau", CONF), ("main.luau", "error('no game today')")],
    );
    export(&folder);
    assert_eq!(play(&folder).pixel(1, 1), ERROR);

    // Settings that don't read show in a window with the default settings.
    let game = folder.join("shipped/game");
    fs::write(game.join("conf.luau"), "return { colour = 'red' }").unwrap();
    let shot = play(&folder);
    assert_eq!((shot.width(), shot.height()), (1280, 720));
    assert_eq!(shot.pixel(1, 1), ERROR);
}

#[test]
fn exports_refuse_folders_in_use() {
    let folder = folder("refused", &[("conf.luau", CONF), ("main.luau", "")]);
    fs::create_dir_all(folder.join("shipped")).unwrap();
    fs::write(folder.join("shipped/notes.txt"), "mine").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_wingine"))
        .arg("export")
        .arg(folder.join("source"))
        .arg(folder.join("shipped"))
        .output()
        .unwrap();
    assert!(!output.status.success());
    let printed = String::from_utf8_lossy(&output.stderr);
    assert!(printed.contains("isn't an empty folder"), "{printed}");
    assert_eq!(
        fs::read_to_string(folder.join("shipped/notes.txt")).unwrap(),
        "mine"
    );
}
