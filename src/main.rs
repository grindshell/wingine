//! The `wingine` executable, which runs a game written in Luau from its folder, its tests, or
//! exports it to ship:
//!
//! ```text
//! wingine [--log path/to/file] [--watch] path/to/game [-- arguments...]
//! wingine [--log path/to/file] test [--update] [--ignored] path/to/game [filter] [-- arguments...]
//! wingine export path/to/game path/to/out
//! wingine bake path/to/song.song.luau path/to/out.wav [section]
//! wingine definitions [--check] path/to/game path/to/out
//! wingine [--log path/to/file] [-- arguments...]
//! ```
//!
//! With `--log`, what scripts and native libraries print goes to that file instead, a line each
//! as printed, without the tag standard error gives it: made afresh, with the folders it's in, and
//! each line written as it's printed. The engine's warnings and errors still go to standard
//! error. With `--watch`, the game reloads whenever a file in its folder changes. `test` runs the tests
//! in its `*.test.luau` files, or those whose files and names contain `filter`; with `--update`,
//! it saves screenshots that don't match as their references, and with `--ignored`, it runs only
//! the tests declared `ignored`, which it otherwise leaves out. `export` makes a folder to
//! ship, whose executable, a copy of this one, runs the game beside it when it's started without
//! a folder, as by double-clicking. `bake` renders a song to a WAV file, once through, or one of
//! its sections as a loop. `definitions` writes a definitions file of each native library the
//! game lists, `<library>.d.luau`, for a language server to check the game's scripts against;
//! with `--check`, it writes nothing, and fails if a file isn't what it would write. Everything
//! after the first `--` is the game's, which its scripts' `arguments()` returns. See the
//! `runtime` module for what the folder holds, `runtime::testing` for tests, `runtime::export`
//! for exports, and `music` for songs.

use std::{
    ffi::OsString,
    fs::{self, File},
    io::{LineWriter, Write},
    path::Path,
    process::ExitCode,
    sync::Mutex,
};

use wingine::{
    music::Song,
    runtime::{self, testing},
};

const USAGE: &str = "usage: wingine [--log <file>] [--watch] <game folder> [-- arguments...]
       wingine [--log <file>] test [--update] [--ignored] <game folder> [filter] [-- arguments...]
       wingine export <game folder> <out folder>
       wingine bake <song file> <out wav> [section]
       wingine definitions [--check] <game folder> <out folder>";

/// The file `--log` named, which what scripts and native libraries print goes to, if it named one.
static PRINTS: Mutex<Option<LineWriter<File>>> = Mutex::new(None);

/// Frames a second songs bake at.
const BAKE_RATE: u32 = 48_000;

fn main() -> ExitCode {
    static LOGGER: Logger = Logger;
    log::set_logger(&LOGGER).expect("nothing else sets a logger");
    log::set_max_level(log::LevelFilter::Info);

    let args: Vec<_> = std::env::args_os().skip(1).collect();
    // The game's, after the first `--`, whatever they look like.
    let (args, arguments) = match args.iter().position(|arg| arg == "--") {
        Some(at) => (&args[..at], Some(game_arguments(&args[at + 1..]))),
        None => (&args[..], None),
    };
    let args = match args {
        [flag, file, rest @ ..] if flag == "--log" => {
            if let Err(err) = log_to(Path::new(file)) {
                eprintln!("error: can't log to {}: {err}", Path::new(file).display());
                return ExitCode::FAILURE;
            }
            rest
        }
        _ => args,
    };
    let result = match (args, arguments) {
        // As a game shipped to players starts, by double-clicking it.
        ([], arguments) => match runtime::shipped_game() {
            Some(game) => runtime::run_shipped(game, arguments.unwrap_or_default()),
            None => {
                eprintln!("{USAGE}");
                return ExitCode::FAILURE;
            }
        },
        // A game in a folder called `test` or `export` runs as `wingine ./test`.
        ([command, rest @ ..], arguments) if command == "test" && !rest.is_empty() => {
            return test(rest, arguments.unwrap_or_default());
        }
        ([command, game, out], None) if command == "export" => return export(game, out),
        ([command, song, out, section @ ..], None) if command == "bake" && section.len() <= 1 => {
            return bake(song, out, section.first());
        }
        ([command, game, out], None) if command == "definitions" => {
            return definitions(game, out, false);
        }
        ([command, flag, game, out], None) if command == "definitions" && flag == "--check" => {
            return definitions(game, out, true);
        }
        ([flag, folder], arguments) if flag == "--watch" => {
            runtime::run_watching(folder, arguments.unwrap_or_default())
        }
        ([folder], arguments) if folder != "--watch" && folder != "--log" => {
            runtime::run(folder, arguments.unwrap_or_default())
        }
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::FAILURE;
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

/// Exports the game in `game` to the folder `out` with this executable, as `wingine export`
/// does, saying what it made and what might be wrong with it.
fn export(game: &OsString, out: &OsString) -> ExitCode {
    let exported = std::env::current_exe()
        .map_err(|err| format!("can't find this executable to copy: {err}"))
        .and_then(|executable| {
            runtime::export::export(game, out, executable).map_err(|err| err.to_string())
        });
    match exported {
        Ok(exported) => {
            for warning in &exported.warnings {
                eprintln!("warning: {warning}");
            }
            println!(
                "exported {} to {}, {} files of the game: players start {}",
                Path::new(game).display(),
                exported.folder.display(),
                exported.files,
                exported.executable.display()
            );
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

/// Bakes the song in the file `song` to the WAV file `out`, or its section `section`, as
/// `wingine bake` does, saying what it made.
fn bake(song: &OsString, out: &OsString, section: Option<&OsString>) -> ExitCode {
    let section = section.map(|section| section.to_string_lossy().into_owned());
    let baked = Song::load(song).and_then(|song| song.bake(out, BAKE_RATE, section.as_deref()));
    match baked {
        Ok(rendered) => {
            let looping = if rendered.loops { ", looping" } else { "" };
            println!(
                "baked {} to {}: {:.2} seconds{looping}",
                Path::new(song).display(),
                Path::new(out).display(),
                rendered.duration()
            );
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

/// Writes the definitions file of each native library the game in `game` lists to the folder
/// `out`, as `wingine definitions` does, saying what it wrote; or, to `check`, writes nothing,
/// and fails unless each file is there and is what it would write.
fn definitions(game: &OsString, out: &OsString, check: bool) -> ExitCode {
    let all = match runtime::definitions(game) {
        Ok(all) => all,
        Err(err) => {
            eprintln!("error: {err}");
            return ExitCode::FAILURE;
        }
    };
    if all.is_empty() {
        println!(
            "{} lists no native libraries in its conf.luau",
            Path::new(game).display()
        );
    }
    let mut code = ExitCode::SUCCESS;
    for definitions in all {
        let path = Path::new(out).join(format!("{}.d.luau", definitions.library));
        let result = if check {
            // As checked out, which may have turned line endings into CRLF.
            match fs::read_to_string(&path).map(|text| text.replace("\r\n", "\n")) {
                Ok(text) if text == definitions.text => Ok("is up to date"),
                Ok(_) => Err(format!(
                    "isn't what the `{}` library says of itself: write it again with `wingine \
                     definitions`",
                    definitions.library
                )),
                Err(err) => Err(format!("couldn't be read: {err}")),
            }
        } else {
            fs::create_dir_all(out)
                .and_then(|()| fs::write(&path, &definitions.text))
                .map(|()| "written")
                .map_err(|err| format!("couldn't be written: {err}"))
        };
        match result {
            Ok(done) => println!("{} {done}", path.display()),
            Err(err) => {
                eprintln!("error: {} {err}", path.display());
                code = ExitCode::FAILURE;
            }
        }
    }
    code
}

/// The words a command gave the game, as strings for its scripts: what isn't Unicode in one
/// becomes U+FFFD.
fn game_arguments(args: &[OsString]) -> Vec<String> {
    args.iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect()
}

/// Runs a game's tests, as `wingine test` does with `args`, their games' `arguments()` returning
/// `arguments`, printing each as it finishes, then the failures and a summary, as `cargo test`
/// does.
fn test(mut args: &[OsString], arguments: Vec<String>) -> ExitCode {
    let (mut update_screenshots, mut ignored) = (false, false);
    while let [flag, rest @ ..] = args {
        if flag == "--update" {
            update_screenshots = true;
        } else if flag == "--ignored" {
            ignored = true;
        } else {
            break;
        }
        args = rest;
    }
    let (folder, filter) = match args {
        [folder] => (folder, None),
        [folder, filter] => (folder, Some(filter.to_string_lossy().into_owned())),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::FAILURE;
        }
    };
    let options = testing::Options {
        filter,
        update_screenshots,
        ignored,
        arguments,
    };
    println!("running the tests of {}", Path::new(folder).display());
    let report = testing::run(folder, &options, |outcome| {
        let result = if outcome.passed() { "ok" } else { "FAILED" };
        println!("test {} ... {result}", outcome.title());
        for path in &outcome.written {
            println!("    saved {path}");
        }
    });
    match report {
        Ok(report) => {
            if report.outcomes.is_empty() && report.filtered_out == 0 && report.ignored == 0 {
                println!("no tests: they go in files named *.test.luau in the game's folder");
            }
            println!("\n{report}");
            if report.passed() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

/// Sends what scripts and native libraries print to the file at `path` from now on, made
/// afresh, with the folders it's in.
fn log_to(path: &Path) -> std::io::Result<()> {
    if let Some(folder) = path
        .parent()
        .filter(|folder| !folder.as_os_str().is_empty())
    {
        fs::create_dir_all(folder)?;
    }
    let file = File::create(path)?;
    *PRINTS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(LineWriter::new(file));
    Ok(())
}

/// Logs to standard error: whatever scripts and native libraries print, the engine's warnings,
/// and errors from anywhere. What scripts and native libraries print goes to the file `--log`
/// named instead, if it named one, untagged; should writing it fail, to standard error after all.
struct Logger;

impl log::Log for Logger {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        let target = metadata.target();
        let level = if target == "lua" || target == "native" {
            log::Level::Info
        } else if target.starts_with("wingine") {
            log::Level::Warn
        } else {
            log::Level::Error
        };
        metadata.level() <= level
    }

    fn log(&self, record: &log::Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let target = record.target();
        if record.level() == log::Level::Info && (target == "lua" || target == "native") {
            let mut prints = PRINTS
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(file) = prints.as_mut() {
                if writeln!(file, "{}", record.args()).is_ok() {
                    return;
                }
                // Once it fails, everything goes to standard error, as without the file.
                *prints = None;
                eprintln!("[WARN wingine] the log file can't be written: printing here instead");
            }
        }
        eprintln!("[{} {}] {}", record.level(), target, record.args());
    }

    fn flush(&self) {
        if let Some(file) = PRINTS
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_mut()
        {
            let _ = file.flush();
        }
    }
}
