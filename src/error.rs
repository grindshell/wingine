use std::path::PathBuf;

use thiserror::Error;

/// Errors from starting the engine, loading or saving files, saves, audio, meshes, headless
/// rendering, Luau scripts, native libraries, or scripted runs, and a game's own as it starts.
///
/// Errors from winit and wgpu are boxed, so their types stay out of the engine's API.
#[derive(Debug, Error)]
pub enum Error {
    #[error("event loop error: {0}")]
    EventLoop(#[source] BoxedError),
    #[error("failed to create window: {0}")]
    CreateWindow(#[source] BoxedError),
    #[error("failed to create rendering surface: {0}")]
    CreateSurface(#[source] BoxedError),
    #[error("no suitable GPU adapter: {0}")]
    RequestAdapter(#[source] BoxedError),
    #[error("failed to open GPU device: {0}")]
    RequestDevice(#[source] BoxedError),
    #[error("failed to load image {}: {source}", .path.display())]
    LoadImage {
        path: PathBuf,
        source: image::ImageError,
    },
    /// An image was read, but can't be a texture: it's larger than the GPU takes.
    #[error("image {}: {message}", .path.display())]
    Image { path: PathBuf, message: String },
    /// Pixels a game worked out can't be a texture: they aren't four bytes for each pixel, or
    /// their size is empty or larger than the GPU takes.
    #[error("invalid texture: {0}")]
    Texture(String),
    /// A window's configuration asks for what the GPU can't do, such as a fixed resolution larger
    /// than it renders.
    #[error("invalid window configuration: {0}")]
    WindowConfig(String),
    /// An image can't be a window's icon.
    #[error("invalid icon: {0}")]
    Icon(String),
    #[error("failed to save image {}: {source}", .path.display())]
    SaveImage {
        path: PathBuf,
        source: image::ImageError,
    },
    #[error("failed to load audio {}: {source}", .path.display())]
    LoadAudio {
        path: PathBuf,
        source: kira::sound::FromFileError,
    },
    /// Samples can't be a sound: there are none, they aren't numbers, or their rate or channels
    /// aren't ones a sound has.
    #[error("invalid sound: {0}")]
    Sound(String),
    #[error("failed to play audio: {0}")]
    PlayAudio(String),
    #[error("failed to read {}: {source}", .path.display())]
    ReadFile {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("failed to write {}: {source}", .path.display())]
    WriteFile {
        path: PathBuf,
        source: std::io::Error,
    },
    /// A scene file couldn't be read, or what it describes couldn't be loaded.
    #[error("scene {}: {message}", .path.display())]
    Scene { path: PathBuf, message: String },
    /// A tileset file couldn't be read, or what it describes couldn't be loaded.
    #[error("tileset {}: {message}", .path.display())]
    Tileset { path: PathBuf, message: String },
    /// A font file couldn't be read, or what it describes couldn't be drawn.
    #[error("font {}: {message}", .path.display())]
    Font { path: PathBuf, message: String },
    /// A scene or tileset couldn't be written as a file.
    #[error("failed to write a scene: {0}")]
    WriteScene(String),
    /// A song file couldn't be read, or what it describes can't be played.
    #[error("song {}: {message}", .path.display())]
    Song { path: PathBuf, message: String },
    /// A song can't be played: it names an instrument, pattern or section it doesn't have, or
    /// can't be written as a file.
    #[error("invalid song: {0}")]
    InvalidSong(String),
    /// A save couldn't be read or written, other than by failing to read or write its file: its
    /// name isn't one, its data isn't plain, or there's nowhere to keep it.
    #[error("save `{name}`: {message}")]
    Save { name: String, message: String },
    /// A path in a [folder the player picked](crate::folders) can't be used: it isn't a path
    /// there, a link on the way leads out of the folder, or it names something other than what
    /// was asked for, such as a folder where a file was wanted.
    #[error("folder `{folder}`, path `{path}`: {message}")]
    Folder {
        folder: String,
        path: String,
        message: String,
    },
    /// The [git repository](crate::folders::repository) a folder the player picked is in can't
    /// be read: it's kept in a way this doesn't read, or what it holds isn't a repository's.
    #[error("the repository folder `{folder}` is in: {message}")]
    Repository { folder: String, message: String },
    /// A dialog to pick a folder can't open: one already is, or there's no such dialog.
    #[error("can't pick a folder: {0}")]
    PickFolder(String),
    /// A mesh's data couldn't be drawn.
    #[error("invalid mesh: {0}")]
    Mesh(String),
    /// A model file couldn't be read, or what it holds couldn't be drawn.
    #[error("model {}: {message}", .path.display())]
    Model { path: PathBuf, message: String },
    #[error("failed to read a rendered frame back from the GPU: {0}")]
    ReadFrame(#[source] BoxedError),
    /// A Luau script failed to compile or raised an error.
    #[error("Luau: {0}")]
    Lua(#[from] mlua::Error),
    #[error("script {}: {message}", .path.display())]
    Script { path: PathBuf, message: String },
    /// A native library failed to load, or one of its hooks failed.
    #[error("native library `{name}`: {message}")]
    NativeLibrary { name: String, message: String },
    /// A game couldn't be exported to ship.
    #[error("can't export {}: {message}", .game.display())]
    Export { game: PathBuf, message: String },
    /// A game's own failure, which the engine knows nothing of: content it couldn't read as it
    /// started, a server it couldn't reach. Made with [`Error::game`], it reads as the game's
    /// error does, and holds it to downcast.
    #[error(transparent)]
    Game(BoxedError),
}

impl Error {
    /// A game's own error, for the `init` it gives [`run`](crate::run) to return, so what stopped
    /// a game starting comes back from `run` whether it was the engine's or the game's: any
    /// error, or a string.
    pub fn game(error: impl Into<BoxedError>) -> Self {
        Self::Game(error.into())
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// An error from a library whose types the engine doesn't expose, or a game's own.
pub type BoxedError = Box<dyn std::error::Error + Send + Sync>;

#[cfg(test)]
mod tests {
    use std::fmt;

    use super::*;

    #[derive(Debug, PartialEq)]
    struct NoServer(u16);

    impl fmt::Display for NoServer {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "no server answers on port {}", self.0)
        }
    }

    impl std::error::Error for NoServer {}

    #[test]
    fn a_games_own_error_reads_as_it_does_and_is_there_to_downcast() {
        let error = Error::game(NoServer(7777));
        assert_eq!(error.to_string(), "no server answers on port 7777");
        let Error::Game(held) = &error else {
            panic!("{error:?}");
        };
        assert_eq!(held.downcast_ref(), Some(&NoServer(7777)));

        assert_eq!(
            Error::game("the map has no tiles").to_string(),
            "the map has no tiles"
        );
        assert_eq!(Error::game(format!("{} tiles", 3)).to_string(), "3 tiles");
    }
}
