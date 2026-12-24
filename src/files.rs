//! The files games load: scripts, scenes, images, models and sounds.
//!
//! Off the web, they're read from the file system. On the web, where there's none, they're read
//! from files the page gives the engine with [`add`] before the game starts, kept in memory by
//! their paths. Paths there are absolute, from `/`, and a relative one is taken from `/`.

use std::{
    io,
    path::{Component, Path, PathBuf},
};

/// Reads the whole file at `path`.
pub(crate) fn read(path: &Path) -> io::Result<Vec<u8>> {
    imp::read(path)
}

/// Reads the whole file at `path`, which must be UTF-8.
pub(crate) fn read_to_string(path: &Path) -> io::Result<String> {
    let bytes = read(path)?;
    String::from_utf8(bytes).map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))
}

/// Whether there's a file at `path`.
pub(crate) fn is_file(path: &Path) -> bool {
    imp::is_file(path)
}

/// Whether there's a folder at `path`, as `require` asks.
pub(crate) fn is_dir(path: &Path) -> bool {
    imp::is_dir(path)
}

/// `path` made absolute, without `.` or `..`, if there's a file or folder there.
pub(crate) fn canonicalize(path: &Path) -> io::Result<PathBuf> {
    imp::canonicalize(path)
}

/// The file `path` names in `folder`, for a path that a game's script or one of its files gave:
/// a game's files are in its folder, and the files a model or a font file names are in its own,
/// so a path that leads out of the folder isn't followed, and whatever reads it reaches nothing
/// else on the player's computer or its network.
///
/// It fails for a path from a root, a drive or a server (`/etc`, `C:\`, `\\server\share`), and
/// for one whose `..` climbs out of the folder, and the error says which. It reads the path
/// alone and asks the file system nothing, so it costs a load already cached next to nothing,
/// and a link in the folder is followed wherever it leads, as exporting a game follows it.
pub fn inside(folder: &Path, path: impl AsRef<Path>) -> io::Result<PathBuf> {
    let path = path.as_ref();
    let leads_out = |message: &str| io::Error::new(io::ErrorKind::PermissionDenied, message);
    let mut depth = 0usize;
    for component in path.components() {
        match component {
            Component::Prefix(_) | Component::RootDir => {
                return Err(leads_out(
                    "it's a path from a root, a drive or a server, not from the folder it's \
                     loaded from",
                ));
            }
            Component::CurDir => {}
            Component::ParentDir => match depth.checked_sub(1) {
                Some(above) => depth = above,
                None => {
                    return Err(leads_out(
                        "its `..` leads out of the folder it's loaded from",
                    ));
                }
            },
            Component::Normal(_) => depth += 1,
        }
    }
    Ok(folder.join(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_stay_inside_their_folder() {
        let folder = Path::new("games/pong");
        for path in ["ball.png", "art/ball.png", "./art/../ball.png", "art/.."] {
            assert_eq!(inside(folder, path).unwrap(), folder.join(path), "{path}");
        }
        for path in ["..", "../pong.png", "art/../../rpg/hero.png", "/etc/passwd"] {
            let err = inside(folder, path).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::PermissionDenied, "{path}");
        }
        let err = in_folder(folder, "../secret.png").unwrap_err().to_string();
        assert!(
            err.starts_with("failed to read ../secret.png: its `..` leads out"),
            "{err}"
        );
    }

    #[test]
    #[cfg(windows)]
    fn drives_and_servers_arent_inside_a_folder() {
        let folder = Path::new("games/pong");
        for path in [
            r"C:\Windows\win.ini",
            "C:win.ini",
            r"\Windows\win.ini",
            r"\\server\share\hero.png",
            "//server/share/hero.png",
            r"\\.\pipe\game",
            r"art\..\..\rpg\hero.png",
        ] {
            assert!(inside(folder, path).is_err(), "{path}");
        }
    }
}

/// [`inside`], as the engine's error for a file it couldn't read, naming the path as given.
pub fn in_folder(folder: &Path, path: impl AsRef<Path>) -> crate::Result<PathBuf> {
    let path = path.as_ref();
    inside(folder, path).map_err(|source| crate::Error::ReadFile {
        path: path.to_owned(),
        source,
    })
}

#[cfg(target_arch = "wasm32")]
pub use imp::add;

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use std::{
        fs, io,
        path::{Path, PathBuf},
    };

    pub fn read(path: &Path) -> io::Result<Vec<u8>> {
        fs::read(path)
    }

    pub fn is_file(path: &Path) -> bool {
        path.is_file()
    }

    pub fn is_dir(path: &Path) -> bool {
        path.is_dir()
    }

    pub fn canonicalize(path: &Path) -> io::Result<PathBuf> {
        path.canonicalize()
    }
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use std::{
        collections::BTreeMap,
        io,
        path::{Component, Path, PathBuf},
        sync::{Arc, Mutex, MutexGuard, PoisonError},
    };

    /// Every file, by its normalized path.
    static FILES: Mutex<BTreeMap<PathBuf, Arc<[u8]>>> = Mutex::new(BTreeMap::new());

    fn files() -> MutexGuard<'static, BTreeMap<PathBuf, Arc<[u8]>>> {
        FILES.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Adds a file at `path` holding `contents`, replacing any there, for the engine to read as
    /// a game loads it: a game in `/game` is a `/game/main.luau`, its other scripts, and the files
    /// they load beside them. Folders are whatever holds a file.
    pub fn add(path: impl AsRef<Path>, contents: impl Into<Arc<[u8]>>) {
        files().insert(normalize(path.as_ref()), contents.into());
    }

    /// `path` from `/`, without `.` or `..`.
    fn normalize(path: &Path) -> PathBuf {
        let mut normal = PathBuf::from("/");
        for component in path.components() {
            match component {
                Component::Normal(name) => normal.push(name),
                Component::ParentDir => {
                    normal.pop();
                }
                Component::Prefix(_) | Component::RootDir | Component::CurDir => {}
            }
        }
        normal
    }

    fn not_found(path: &Path) -> io::Error {
        io::Error::new(
            io::ErrorKind::NotFound,
            format!("there's no file {} in the page's files", path.display()),
        )
    }

    pub fn read(path: &Path) -> io::Result<Vec<u8>> {
        let file = files().get(&normalize(path)).cloned();
        file.map(|contents| contents.to_vec())
            .ok_or_else(|| not_found(path))
    }

    pub fn is_file(path: &Path) -> bool {
        files().contains_key(&normalize(path))
    }

    pub fn is_dir(path: &Path) -> bool {
        let path = normalize(path);
        // Paths order by their components, so whatever is inside a folder comes right after it.
        let files = files();
        let first = files.range(path.clone()..).next();
        first.is_some_and(|(file, _)| *file != path && file.starts_with(&path))
    }

    pub fn canonicalize(path: &Path) -> io::Result<PathBuf> {
        if is_file(path) || is_dir(path) {
            Ok(normalize(path))
        } else {
            Err(not_found(path))
        }
    }
}
