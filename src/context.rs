use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use crate::{
    Error, Fullscreen, Result, Waker,
    app::Redraws,
    audio::Audio,
    folders::Folders,
    graphics::{
        Font, FontSettings, Mesh, MeshData, MeshVertex, Resolution, Scaling, Texture,
        TextureSettings,
        gpu::{Gpu, texture_size_problem},
        renderer::Renderer,
        screen::Screen,
    },
    input::Input,
    save::Saves,
    scene::FontFile,
};
#[cfg(feature = "models")]
use std::collections::HashMap;

#[cfg(feature = "models")]
use crate::graphics::{
    Binding, Color, Model, ModelClip, ModelPart, Skeleton, Sprite, model_file,
    pose::{self, SkeletonNode, Skin},
};

/// Engine services available to a game: input, audio, saves, folders the player picks, the canvas
/// size, the built-in font, loading textures, fonts and models, and how long frames take.
pub struct Context {
    pub(crate) gpu: Gpu,
    pub(crate) renderer: Renderer,
    pub(crate) input: Input,
    pub(crate) audio: Audio,
    pub(crate) saves: Saves,
    pub(crate) folders: Folders,
    pub(crate) canvas_size: [f32; 2],
    /// Draws the canvas onto the window, or a headless frame, at its resolution and scaling.
    pub(crate) screen: Screen,
    /// Whether the window covers the screen, or is to once the frame is done.
    pub(crate) fullscreen: Fullscreen,
    pub(crate) frame_stats: FrameStats,
    /// Whether the game has asked to close its window.
    pub(crate) quit: bool,
    /// When the game wants its next frame, if it redraws on demand.
    pub(crate) redraws: Arc<Redraws>,
    #[cfg(feature = "egui")]
    pub(crate) gui: crate::gui::Gui,
    /// The size of what the frame being run is shown on, in physical pixels, and its scale
    /// factor: with the screen, what places a canvas pixel in the interface.
    #[cfg(feature = "egui")]
    pub(crate) output: ([u32; 2], f64),
    default_font: Font,
}

/// How long the engine took over a frame, and how much it drew, for games to show how they
/// perform. Times are wall-clock seconds measured on the CPU.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FrameStats {
    /// The whole frame. In a window, from its start to the next frame's, including waiting for
    /// vsync and the GPU. In a [`Simulation`](crate::headless::Simulation), the frame alone,
    /// including waiting for the GPU when it renders every frame.
    pub frame: f32,
    /// [`Game::update`](crate::Game::update).
    pub update: f32,
    /// [`Game::draw`](crate::Game::draw), recording what to draw.
    pub draw: f32,
    /// Rendering what was drawn: uploading it and submitting draw calls to the GPU, but not the
    /// GPU's own work. Zero for a frame that wasn't rendered.
    pub render: f32,
    /// The quads the game drew: sprites, rectangles and glyphs.
    pub quads: u32,
    /// The triangles of the meshes the game drew in 3D views, less those out of sight.
    pub triangles: u32,
    /// The draw calls they took: one for each run of quads drawn with the same texture, and one
    /// for each kind of mesh each 3D view drew, the same mesh showing the same texture.
    pub draw_calls: u32,
    /// The meshes, models' parts, billboards and glyphs of 3D text the 3D views left out for
    /// being out of sight: see [`Canvas3d`](crate::graphics::Canvas3d). `triangles` and
    /// `draw_calls` don't count them.
    pub out_of_sight: u32,
    /// The [lights](crate::graphics::Light) that lit 3D views.
    pub lights: u32,
    /// The lights that reached what a 3D view saw but didn't light it, there being more than
    /// [`Light::MAX`](crate::graphics::Light::MAX) that did.
    pub lights_left_out: u32,
    /// The shadow maps those lights took, and one for each 3D view whose sun cast shadows
    /// ([`Lighting::shadows`](crate::graphics::Lighting::shadows)). Each is the meshes of its
    /// view that cast shadows drawn again, from a light or along the sun's, in draw calls
    /// `draw_calls` doesn't count.
    pub shadow_maps: u32,
    /// The meshes and models' parts drawn into those shadow maps, each counted once for each map
    /// that drew it. A map draws a mesh that casts shadows only if the box round it, as it's
    /// placed, reaches into what the map takes in: what its light sees, out to the light's
    /// range, or the box a sun's shadows fall in and everything up the sunlight from it; but a
    /// sun's map draws every one of a run drawn in sight untested
    /// ([`Canvas3d::draw_meshes_in_sight`](crate::graphics::Canvas3d::draw_meshes_in_sight)),
    /// for the GPU to leave out. Zero for a frame that wasn't rendered.
    pub shadow_meshes: u32,
    /// The lights with [shadows](crate::graphics::Light::shadows) that lit a 3D view without
    /// them, there being no more than
    /// [`Light::SHADOW_MAPS`](crate::graphics::Light::SHADOW_MAPS) maps in a view.
    pub shadows_left_out: u32,
}

impl Context {
    pub(crate) fn new(gpu: Gpu, renderer: Renderer, audio: Audio) -> Self {
        let default_font = Font::built_in(&renderer, &gpu.device, &gpu.queue);
        let redraws = Arc::<Redraws>::default();
        #[cfg(feature = "egui")]
        let gui = {
            let gui = crate::gui::Gui::new(renderer.target_format());
            // egui asks for frames as its animations and text cursors need them, and as code on
            // any thread asks it to repaint.
            let redraws = Arc::clone(&redraws);
            gui.egui
                .set_request_repaint_callback(move |info| redraws.request_after(info.delay));
            gui
        };
        Self {
            #[cfg(feature = "egui")]
            gui,
            #[cfg(feature = "egui")]
            output: ([0, 0], 1.0),
            gpu,
            renderer,
            input: Input::new(),
            audio,
            saves: Saves::default(),
            folders: Folders::default(),
            canvas_size: [0.0, 0.0],
            screen: Screen::new(Resolution::Window),
            fullscreen: Fullscreen::Off,
            frame_stats: FrameStats::default(),
            quit: false,
            redraws,
            default_font,
        }
    }

    /// Closes the window once this frame is done, ending [`run`](crate::run). A
    /// [`Simulation`](crate::headless::Simulation) only notes it: see
    /// [`Simulation::has_quit`](crate::headless::Simulation::has_quit).
    pub fn quit(&mut self) {
        self.quit = true;
    }

    /// Whether the window covers the screen: as it opened ([`WindowConfig::fullscreen`]), as
    /// the game last set it, or as the player changed it through the system, such as with
    /// macOS's green button or a browser's Escape. A window that couldn't be exclusive is
    /// [borderless](Fullscreen::Borderless).
    ///
    /// [`WindowConfig::fullscreen`]: crate::WindowConfig::fullscreen
    pub fn fullscreen(&self) -> Fullscreen {
        self.fullscreen
    }

    /// Makes the window cover the screen, or a window of its own size again, once this frame is
    /// done. The canvas changes size with it, unless it has a fixed resolution, which is
    /// [scaled](Context::set_scaling) to the screen. A
    /// [`Simulation`](crate::headless::Simulation) only notes it, keeping its frames' size.
    pub fn set_fullscreen(&mut self, fullscreen: Fullscreen) {
        self.fullscreen = fullscreen;
    }

    /// How a fixed resolution fills the window: as it opened ([`WindowConfig::scaling`]), or
    /// as the game last set it.
    ///
    /// [`WindowConfig::scaling`]: crate::WindowConfig::scaling
    pub fn scaling(&self) -> Scaling {
        self.screen.scaling()
    }

    /// Scales a fixed resolution to fill the window by `scaling`, from the frame this one draws.
    /// It changes nothing without a fixed resolution, since the canvas is the window.
    pub fn set_scaling(&mut self, scaling: Scaling) {
        self.screen.set_scaling(scaling);
    }

    /// Asks for another frame after this one, for a game that [redraws on
    /// demand](crate::Redraw::OnDemand) and has something more to show, such as an animation
    /// playing. Games whose frames come one after another needn't ask.
    pub fn request_redraw(&self) {
        self.redraws.request_after(Duration::ZERO);
    }

    /// Asks for a frame `seconds` from now, at the latest, for a game that [redraws on
    /// demand](crate::Redraw::OnDemand) and has something to show then.
    pub fn request_redraw_after(&self, seconds: f32) {
        if let Ok(delay) = Duration::try_from_secs_f32(seconds.max(0.0)) {
            self.redraws.request_after(delay);
        }
    }

    /// A [`Waker`], which asks for frames from other threads.
    pub fn waker(&self) -> Waker {
        Waker(Arc::clone(&self.redraws))
    }

    /// How long the frame before this one took, and how much it drew. All zero until a frame
    /// has finished.
    pub fn frame_stats(&self) -> FrameStats {
        self.frame_stats
    }

    /// Sound effects and music. Silent when running headless.
    pub fn audio(&mut self) -> &mut Audio {
        &mut self.audio
    }

    /// The game's saves, which last after it ends. A
    /// [`Simulation`](crate::headless::Simulation) keeps them in a folder of its own, unless its
    /// config names one: see [`save`](crate::save).
    pub fn saves(&self) -> &Saves {
        &self.saves
    }

    /// The folders the player has picked, and the dialog for picking another, which a window
    /// opens once the frame that asks for it is done. A
    /// [`Simulation`](crate::headless::Simulation) opens none: its dialogs are answered by
    /// [`Simulation::pick`](crate::headless::Simulation::pick). See [`folders`](crate::folders).
    pub fn folders(&self) -> &Folders {
        &self.folders
    }

    /// The built-in pixel font: printable ASCII and a little typographic punctuation, with
    /// capitals 7 pixels tall and lines 10 pixels apart. Characters it lacks draw as `?`.
    pub fn default_font(&self) -> &Font {
        &self.default_font
    }

    /// Keyboard and mouse state for the current frame.
    pub fn input(&self) -> &Input {
        &self.input
    }

    /// Keyboard and mouse state, for binding actions.
    pub fn input_mut(&mut self) -> &mut Input {
        &mut self.input
    }

    /// Width and height of the canvas this frame will be drawn on, in canvas pixels. While the
    /// game is being created, the size the first frame will have.
    pub fn canvas_size(&self) -> [f32; 2] {
        self.canvas_size
    }

    /// Whether the game's [interface](crate::gui) has `point` of the canvas, in canvas pixels, as
    /// the frame before laid it out: one of its windows or menus is there, or a panel, though
    /// not the space panels leave, or it's dragging something, wherever the pointer has got to.
    /// It's what the engine asks of a press, which it keeps from the game where this is true, so
    /// a game that says what's under the cursor in its world asks it too, and says nothing where
    /// the interface is. False until a frame has laid an interface out, and with the engine's
    /// own [debug window](crate::WindowConfig::debug_key) open, true over that as well.
    #[cfg(feature = "egui")]
    pub fn gui_covers(&self, point: [f32; 2]) -> bool {
        let (output, scale_factor) = self.output;
        let [x, y] = self.screen.to_output(point, output, scale_factor);
        let pixels_per_point = self.gui.egui.pixels_per_point();
        self.gui
            .wants_pointer_at(egui::pos2(x as f32, y as f32) / pixels_per_point)
    }

    /// A build without the interface leaves every canvas point to the game.
    #[cfg(not(feature = "egui"))]
    pub fn gui_covers(&self, _point: [f32; 2]) -> bool {
        false
    }

    /// Says whether the game has an interface to lay out, for a game that has one only
    /// sometimes, as while a menu is open: without, frames skip egui altogether, and
    /// [`Game::gui`](crate::Game::gui) isn't called, until the game says it has one again, from
    /// its `update`. A game that implements `gui` has one unless it says not, and the `gui` of
    /// one that doesn't implement it says not.
    ///
    /// `gui` is called once more after this is turned off, in a pass that should lay nothing
    /// out, so the interface forgets the windows it showed, and with them where it kept presses
    /// from the game. While the engine's [debug window](crate::WindowConfig::debug_key) is
    /// open, passes run and `gui` is called whatever this says.
    #[cfg(feature = "egui")]
    pub fn set_has_gui(&mut self, has_gui: bool) {
        self.gui.game_has_gui = has_gui;
    }

    /// Uploads `data` to the GPU as a mesh, to draw in 3D views. Fails if its indices aren't three
    /// for each triangle, or reach past its vertices.
    pub fn create_mesh(&mut self, data: &MeshData) -> Result<Mesh> {
        Mesh::new(self.renderer.mesh_buffers(), data).map_err(Error::Mesh)
    }

    /// Writes `vertices` over those `mesh` was made with, so a mesh whose corners move, such as
    /// a character posed each frame, a flag or water, is made once and written again, which
    /// costs much less than making it anew: about a quarter, for a mesh of 700 vertices. Its
    /// triangles stay between the same corners, wherever those now are. Fails unless there are
    /// as many vertices as the mesh was made with.
    ///
    /// Every handle to the mesh shows them, a model's parts among them, since handles share its
    /// buffers. A frame shows what was written last before it's rendered: the mesh keeps the
    /// vertices until a frame draws it, so writes between frames upload only the last, and
    /// writes with no frame rendered, as in a simulation, upload nothing.
    /// [`Mesh::bounds`] follows, worked out when it's next asked for, though a model's bounds
    /// stay as it was loaded. With the `physics` feature, colliders shaped like the mesh stay
    /// the shape it was made in.
    pub fn write_mesh(&mut self, mesh: &Mesh, vertices: &[MeshVertex]) -> Result<()> {
        self.write_mesh_from(mesh, vertices.iter().copied())
    }

    /// Writes a mesh as [`write_mesh`](Self::write_mesh) does, from vertices worked out as
    /// they're read, as a native library's are.
    pub(crate) fn write_mesh_from(
        &mut self,
        mesh: &Mesh,
        vertices: impl ExactSizeIterator<Item = MeshVertex>,
    ) -> Result<()> {
        mesh.write(vertices).map_err(Error::Mesh)
    }

    /// Loads a PNG file into a texture, sampled nearest-neighbor, so pixel art stays crisp.
    pub fn load_texture(&mut self, path: impl AsRef<Path>) -> Result<Texture> {
        self.load_texture_with(path, TextureSettings::default())
    }

    /// Loads a PNG file into a texture sampled as `settings` say: smooth, for painted art drawn
    /// at other sizes than it's painted at ([`TextureSettings::smooth`]).
    pub fn load_texture_with(
        &mut self,
        path: impl AsRef<Path>,
        settings: TextureSettings,
    ) -> Result<Texture> {
        let path = path.as_ref();
        let error = |source| Error::LoadImage {
            path: path.to_owned(),
            source,
        };
        #[cfg(not(target_arch = "wasm32"))]
        let image = image::open(path).map_err(error)?.into_rgba8();
        #[cfg(target_arch = "wasm32")]
        let image = {
            let bytes = crate::files::read(path).map_err(|err| error(err.into()))?;
            image::load_from_memory(&bytes).map_err(error)?.into_rgba8()
        };
        let size = [image.width(), image.height()];
        if let Some(message) = texture_size_problem(&self.gpu.device, "an image", size) {
            return Err(Error::Image {
                path: path.to_owned(),
                message,
            });
        }
        let (device, queue) = (&self.gpu.device, &self.gpu.queue);
        let [width, height] = size;
        Ok(if settings.smooth {
            self.renderer
                .create_smooth_texture(device, queue, width, height, image.as_raw())
        } else {
            self.renderer
                .create_texture(device, queue, width, height, image.as_raw())
        })
    }

    /// Fails for a texture `width` by `height` that's empty or larger than the GPU takes, as
    /// [`create_texture`](Self::create_texture) does, for what would make room for its pixels
    /// first.
    pub(crate) fn check_texture_size(&self, width: u32, height: u32) -> Result<()> {
        match texture_size_problem(&self.gpu.device, "a texture", [width, height]) {
            Some(problem) => Err(Error::Texture(problem)),
            None => Ok(()),
        }
    }

    /// Makes a texture of pixels the game worked out, as [`load_texture`](Self::load_texture)
    /// makes one of a file's: `width` by `height` of them, sRGB RGBA bytes, row by row from the
    /// top, sampled as a loaded texture's are. Fails unless `rgba` is four bytes for each pixel,
    /// and for a size that's empty or larger than the GPU takes.
    ///
    /// It's for what a game bakes, generates, or decodes itself, on a thread of its own if it
    /// likes, since only the upload needs the context.
    pub fn create_texture(&mut self, width: u32, height: u32, rgba: &[u8]) -> Result<Texture> {
        self.check_texture_size(width, height)?;
        let bytes = width as usize * height as usize * 4;
        if rgba.len() != bytes {
            return Err(Error::Texture(format!(
                "{width}x{height} pixels are {bytes} bytes of RGBA, not {}",
                rgba.len()
            )));
        }
        Ok(self
            .renderer
            .create_texture(&self.gpu.device, &self.gpu.queue, width, height, rgba))
    }

    /// Writes `rgba` over `texture`'s pixels, as many bytes as
    /// [`create_texture`](Self::create_texture) takes for its size, so a texture a game works out
    /// again and again, such as a minimap or fog of war, is made once and written each time
    /// instead of made anew. Fails unless there are four bytes for each pixel.
    ///
    /// Every handle to the texture shows them, every sprite cut from it among them: a texture
    /// loaded from a file is written for everything that loaded it. A frame shows what was
    /// written last before it's rendered: the texture keeps the pixels until a frame renders,
    /// so writes between frames upload only the last, and writes with no frame rendered, as in
    /// a simulation, upload nothing. [`gui_texture`](Self::gui_texture) copies it again the
    /// next time it's shown.
    pub fn write_texture(&mut self, texture: &Texture, rgba: &[u8]) -> Result<()> {
        texture.write(rgba).map_err(Error::Texture)
    }

    /// Loads a font file, `*.font.luau` by convention: a bitmap font, its glyphs drawn in a PNG
    /// divided into cells, or a TrueType or OpenType font at a size, each named by its path from
    /// the font file's folder. See [`scene`](crate::scene) for the format.
    pub fn load_font(&mut self, path: impl AsRef<Path>) -> Result<Font> {
        let path = path.as_ref();
        let folder = path.parent().unwrap_or(Path::new(""));
        // The file a font file names, which is in its folder: a path leading out isn't followed.
        let beside = |named: &str| {
            crate::files::inside(folder, named).map_err(|err| Error::Font {
                path: path.to_owned(),
                message: format!("`{named}`: {err}"),
            })
        };
        match FontFile::read(path)? {
            FontFile::Bitmap(def) => {
                let image_path = beside(&def.image)?;
                let bytes = crate::files::read(&image_path).map_err(|source| Error::ReadFile {
                    path: image_path.clone(),
                    source,
                })?;
                let image = image::load_from_memory(&bytes)
                    .map_err(|source| Error::LoadImage {
                        path: image_path.clone(),
                        source,
                    })?
                    .into_rgba8();
                let files = vec![path.to_owned(), image_path];
                Font::bitmap(
                    &self.renderer,
                    &self.gpu.device,
                    &self.gpu.queue,
                    &def,
                    &image,
                    files,
                )
                .map_err(|message| Error::Font {
                    path: path.to_owned(),
                    message,
                })
            }
            FontFile::Vector(def) => {
                let file = beside(&def.file)?;
                let settings = FontSettings {
                    size: def.size,
                    smooth: def.smooth,
                };
                let files = vec![path.to_owned(), file.clone()];
                self.vector_font(&file, settings, files)
            }
        }
    }

    /// Loads a TrueType or OpenType font file, `.ttf` or `.otf`, to draw as `settings` say. Its
    /// glyphs are rasterized as text first needs them, so it can hold as many as it likes.
    /// Characters it lacks draw as its `?`.
    pub fn load_vector_font(
        &mut self,
        path: impl AsRef<Path>,
        settings: FontSettings,
    ) -> Result<Font> {
        let path = path.as_ref();
        self.vector_font(path, settings, vec![path.to_owned()])
    }

    /// The TrueType or OpenType font at `path`, read from `files`.
    fn vector_font(
        &mut self,
        path: &Path,
        settings: FontSettings,
        files: Vec<PathBuf>,
    ) -> Result<Font> {
        let bytes = crate::files::read(path).map_err(|source| Error::ReadFile {
            path: path.to_owned(),
            source,
        })?;
        let pages = self.renderer.glyph_pages(&self.gpu.device, &self.gpu.queue);
        Font::vector(bytes, settings, files, pages).map_err(|message| Error::Font {
            path: path.to_owned(),
            message,
        })
    }

    /// Loads a model file, glTF 2.0 as `.glb` or `.gltf`, with the files it names beside it, for
    /// drawing with [`Canvas3d::draw_model`](crate::graphics::Canvas3d::draw_model).
    ///
    /// It's what the default scene's nodes place: their meshes' triangles, with their normals
    /// (flat where the file has none), first texture coordinates and vertex colors, and each
    /// material's base color and its texture, which must be a PNG, repeating or mirrored where
    /// texture coordinates leave it if its sampler says so, and moved by its
    /// `KHR_texture_transform`. A material's alpha cuts out what's less than half opaque, as
    /// meshes do, unless it's opaque, when its alpha is ignored, and a double-sided material shows
    /// from behind too. Morph targets, cameras, lights and the rest of materials are left out,
    /// and files that need an extension the engine doesn't read are refused, but for
    /// `KHR_lights_punctual`, which a file with a lamp in it says it needs: its lights are left
    /// out all the same.
    ///
    /// The model has the file's [skeleton](Model::skeleton), every node its scene reaches, and
    /// its [clips](Model::clips), each animation's tracks of translation, rotation and scale,
    /// stepped, linear or cubic splines. Its skinned meshes follow the first four joints each
    /// vertex is weighted to, of 256 a skin's vertices follow at most, and every
    /// [part](Model::parts) says how a pose moves it ([`ModelPart::binding`]), a skinned mesh by
    /// its joints and another whole, by the node that places it, drawn with
    /// [`Canvas3d::draw_model_posed`](crate::graphics::Canvas3d::draw_model_posed).
    /// [`Canvas3d::draw_model`](crate::graphics::Canvas3d::draw_model) still draws it as
    /// modelled.
    ///
    /// The file's names are kept. Each [part](Model::parts) has the name of the node that
    /// places it and of its material, with the material's base color apart from its mesh's
    /// colors, so a game can leave a part out or draw it in another color
    /// ([`Canvas3d::draw_part`](crate::graphics::Canvas3d::draw_part)); and
    /// [`Model::node`] says where a named node is, though it places no mesh.
    ///
    /// Models share textures: a file storing an image the same way as one a model loaded before
    /// does, byte for byte, and showing it the same way, opaque or not and wrapped the same, gets
    /// that model's texture, without decoding it again, while any model holds it. So a world of
    /// many files exported with the same few images holds each once, and its meshes that show
    /// one draw together.
    ///
    /// The model doesn't keep its triangles where a game can read them: to pick by them, read
    /// them with [`Model::read_triangles`].
    #[cfg(feature = "models")]
    pub fn load_model(&mut self, path: impl AsRef<Path>) -> Result<Model> {
        let path = path.as_ref();
        let bytes = crate::files::read(path).map_err(|source| Error::ReadFile {
            path: path.to_owned(),
            source,
        })?;
        let error = |message: String| Error::Model {
            path: path.to_owned(),
            message,
        };
        let folder = path.parent().unwrap_or(Path::new(""));
        // The textures other models have made that this file shows, held until it has them.
        let mut held = HashMap::new();
        let renderer = &self.renderer;
        let data = model_file::read_sharing(&bytes, folder, &mut |key| {
            let texture = renderer.model_texture(key);
            let had = texture.is_some();
            held.extend(texture.map(|texture| (*key, texture)));
            had
        })
        .map_err(error)?;
        for image in data
            .textures
            .iter()
            .filter_map(|texture| texture.image.as_ref())
        {
            let size = [image.width(), image.height()];
            if let Some(problem) = texture_size_problem(&self.gpu.device, "a texture", size) {
                return Err(error(problem));
            }
        }
        // A mesh a skin binds keeps its vertices' joints, and the box round what each moves.
        let mut bound = vec![false; data.meshes.len()];
        for part in data.parts.iter().filter(|part| part.skin.is_some()) {
            bound[part.mesh] = true;
        }
        let skinned = |mesh: usize| data.mesh_skins[mesh].as_deref().filter(|_| bound[mesh]);
        let buffers = self.renderer.mesh_buffers();
        let meshes = (data.meshes.iter().enumerate())
            .map(|(index, mesh)| match skinned(index) {
                Some(skin) => Mesh::skinned(buffers, mesh, skin),
                None => Mesh::new(buffers, mesh),
            })
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(error)?;
        let joint_boxes: Vec<_> = (data.meshes.iter().enumerate())
            .map(|(index, mesh)| {
                let positions = mesh.vertices.iter().map(|vertex| vertex.position);
                skinned(index).map(|skin| pose::joint_boxes(positions, skin))
            })
            .collect();
        let sprites: Vec<Sprite> = data
            .textures
            .iter()
            .map(|data| {
                let Some(image) = &data.image else {
                    return held[&data.key].sprite();
                };
                let address = data.wrap.map(|wrap| match wrap {
                    model_file::Wrap::Clamp => wgpu::AddressMode::ClampToEdge,
                    model_file::Wrap::Repeat => wgpu::AddressMode::Repeat,
                    model_file::Wrap::Mirror => wgpu::AddressMode::MirrorRepeat,
                });
                let texture = self.renderer.create_wrapped_texture(
                    &self.gpu.device,
                    &self.gpu.queue,
                    [image.width(), image.height()],
                    image.as_raw(),
                    address,
                );
                self.renderer.keep_model_texture(data.key, &texture);
                texture.sprite()
            })
            .collect();
        // Each name held once, however many parts and nodes have it.
        fn shared<'a>(names: &mut HashMap<&'a str, Arc<str>>, name: &'a str) -> Arc<str> {
            names.entry(name).or_insert_with(|| name.into()).clone()
        }
        let mut names = HashMap::new();
        // The file's nodes, which a pose moves, whether or not the file has a skin or an
        // animation: a turret or a door of parts is posed a node at a time.
        let skeleton = (!data.skeleton.is_empty()).then(|| {
            let nodes = data.skeleton.iter().map(|node| SkeletonNode {
                name: shared(&mut names, node.name.as_deref().unwrap_or_default()),
                parent: node.parent.unwrap_or(pose::NO_NODE),
                rest: node.rest,
            });
            Skeleton::new(nodes.collect())
        });
        let skins: Vec<Arc<Skin>> = (data.skins.iter())
            .map(|skin| {
                Arc::new(Skin {
                    joints: skin.joints.clone(),
                    inverse_binds: skin.inverse_binds.clone(),
                })
            })
            .collect();
        let binding = |part: &model_file::PartData| {
            let skeleton = skeleton.clone()?;
            let boxes = part.skin.zip(joint_boxes[part.mesh].clone());
            Some(match boxes {
                Some((skin, boxes)) => Binding::to_joints(skeleton, skins[skin].clone(), boxes),
                None => Binding::to_node(skeleton, part.placed_by, part.moved_back),
            })
        };
        let parts = data
            .parts
            .iter()
            .map(|part| {
                // Nothing is brighter than white, so a strength over 1 reaches it and no further.
                let [r, g, b] = part.emission.map(|c| c.clamp(0.0, 1.0));
                ModelPart {
                    mesh: meshes[part.mesh].clone(),
                    sprite: part.texture.map(|texture| sprites[texture].clone()),
                    transform: part.transform,
                    double_sided: part.double_sided,
                    emission: Color::from_linear([r, g, b, 1.0]),
                    emission_sprite: part
                        .emission_texture
                        .map(|texture| sprites[texture].clone()),
                    node: (part.node.as_deref()).map(|name| shared(&mut names, name)),
                    material: (part.material.as_deref()).map(|name| shared(&mut names, name)),
                    color: Color::from_linear(part.color),
                    binding: binding(part),
                }
            })
            .collect();
        let nodes = data.nodes.iter();
        let nodes: Vec<_> = nodes
            .map(|(name, at)| (shared(&mut names, name), *at))
            .collect();
        let clips = match &skeleton {
            Some(skeleton) => (data.clips.into_iter())
                .map(|clip| ModelClip::new(clip.name.into(), skeleton.clone(), clip.tracks))
                .collect(),
            None => Vec::new(),
        };
        Ok(Model::read_from(parts, nodes, data.files, skeleton, clips))
    }
}

#[cfg(test)]
mod tests {
    use image::RgbaImage;

    use crate::{Error, headless::Headless, save::TemporaryFolder};

    #[test]
    fn images_larger_than_the_gpu_takes_are_errors() {
        let mut headless = Headless::new().expect("a GPU adapter is available");
        let ctx = headless.context();
        let limit = ctx.gpu.device.limits().max_texture_dimension_2d;
        let folder = TemporaryFolder::new();
        std::fs::create_dir(folder.path()).unwrap();
        let [fits, tall] = ["fits.png", "tall.png"].map(|name| folder.path().join(name));
        RgbaImage::new(limit, 1).save(&fits).unwrap();
        RgbaImage::new(1, limit + 1).save(&tall).unwrap();
        assert_eq!(ctx.load_texture(&fits).unwrap().width(), limit);
        let err = ctx.load_texture(&tall).unwrap_err();
        assert!(matches!(err, Error::Image { .. }), "{err}");
        let message = format!(
            "an image is from 1x1 to {limit}x{limit} pixels, not 1x{}",
            limit + 1
        );
        assert!(err.to_string().ends_with(&message), "{err}");
    }

    #[cfg(feature = "models")]
    #[test]
    fn models_give_off_their_emission_no_brighter_than_white() {
        let mut headless = Headless::new().expect("a GPU adapter is available");
        let ctx = headless.context();
        let folder = TemporaryFolder::new();
        std::fs::create_dir(folder.path()).unwrap();
        let positions: [f32; 9] = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let bytes: &[u8] = bytemuck::cast_slice(&positions);
        std::fs::write(folder.path().join("tri.bin"), bytes).unwrap();
        // A quarter and a half, four times as strong: past white in red, and so white.
        let json = r#"{"asset":{"version":"2.0"},"extensionsUsed":["KHR_materials_emissive_strength"],
            "buffers":[{"byteLength":36,"uri":"tri.bin"}],
            "bufferViews":[{"buffer":0,"byteLength":36}],
            "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[0,0,0],"max":[1,1,0]}],
            "materials":[{"emissiveFactor":[0.25,0.125,0],"extensions":{"KHR_materials_emissive_strength":{"emissiveStrength":4}}}],
            "meshes":[{"primitives":[{"attributes":{"POSITION":0},"material":0}]}],
            "nodes":[{"mesh":0}]}"#;
        let path = folder.path().join("tri.gltf");
        std::fs::write(&path, json).unwrap();
        let model = ctx.load_model(&path).unwrap();
        let part = &model.parts()[0];
        // Linear 0.5 is sRGB 0.735.
        assert_eq!(part.emission.to_rgba8(), [255, 188, 0, 255]);
        assert!(part.emission_sprite.is_none());
    }

    #[cfg(feature = "models")]
    #[test]
    fn models_with_skins_keep_their_skeletons_their_clips_and_how_poses_move_them() {
        use crate::{
            Context,
            graphics::{Model, ModelClip, ModelPart, Pose},
        };
        let mut headless = Headless::new().expect("a GPU adapter is available");
        let ctx = headless.context();
        let load = |ctx: &mut Context, name: &str| -> Model {
            let models = concat!(env!("CARGO_MANIFEST_DIR"), "/examples/models");
            ctx.load_model(format!("{models}/{name}.glb")).unwrap()
        };
        let scarecrow = load(ctx, "scarecrow");
        // Its armature, the armature's seven bones, and the node of its body.
        let skeleton = scarecrow.skeleton().expect("it has a skin");
        assert_eq!(skeleton.node_count(), 9);
        let bones = [
            "arm.L",
            "arm.R",
            "chest",
            "forearm.L",
            "forearm.R",
            "head",
            "stake",
        ];
        assert!(bones.iter().all(|bone| skeleton.find(bone).is_some()));
        let forearm = skeleton.find("forearm.L").unwrap();
        let upper = skeleton.parent(forearm).map(|arm| skeleton.name(arm));
        assert_eq!(upper, Some("arm.L"));
        let clips: Vec<&str> = scarecrow.clips().iter().map(ModelClip::name).collect();
        assert_eq!(clips, ["Droop", "Sway"]);
        let sway = scarecrow.clip("Sway").unwrap();
        assert!((sway.duration() - 2.0).abs() < 1e-5, "{}", sway.duration());
        assert!(scarecrow.clip("Dance").is_none());

        // Each of its four parts follows the skin, and between them every bone.
        assert_eq!(scarecrow.parts().len(), 4);
        for part in scarecrow.parts() {
            let binding = part.binding.as_ref().expect("it follows a pose");
            assert_eq!(binding.skin().map(|(_, joints)| joints), Some(7));
            assert!(part.mesh.joints_needed() > 0 && part.follows(binding));
        }
        let mut joints = scarecrow.joints();
        joints.sort_unstable();
        assert_eq!(joints, bones);

        // At rest a pose leaves it where it was modelled; drooping, its arms hang, so it's
        // narrower, and its hands lower.
        let near = |a: [f32; 3], b: [f32; 3]| (0..3).all(|i| (a[i] - b[i]).abs() < 1e-4);
        let rest = skeleton.rest();
        let (modelled, at_rest) = (scarecrow.bounds().unwrap(), scarecrow.posed_bounds(&rest));
        let at_rest = at_rest.unwrap();
        assert!(near(at_rest.min, modelled.min) && near(at_rest.max, modelled.max));
        let mut drooping = skeleton.rest();
        drooping.sample(scarecrow.clip("Droop").unwrap(), 0.0);
        let drooped = scarecrow.posed_bounds(&drooping).unwrap();
        assert!(drooped.max[0] < modelled.max[0] - 0.1, "{drooped:?}");
        let hand = |pose: &Pose| pose.node("forearm.L").unwrap().apply([0.0, 0.3, 0.0]);
        assert!(hand(&drooping)[1] < hand(&rest)[1] - 0.2);
        // A box for each joint a part's corners follow: the head; the chest and both arms'
        // two bones; the stake; and both forearms, for the hands.
        let boxes = |pose: &Pose| {
            let mut boxes = Vec::new();
            for part in scarecrow.parts() {
                part.posed_boxes(pose, &mut boxes);
            }
            boxes
        };
        assert_eq!(boxes(&rest).len(), 1 + 5 + 1 + 2);
        assert_ne!(boxes(&rest), boxes(&drooping));

        // The hat is a file of its own with the same bones: every joint of its skin is a node
        // of the scarecrow's skeleton, whose pose moves it, nodding with the head.
        let hat = load(ctx, "scarecrow_hat");
        assert!(hat.clips().is_empty());
        assert!(!hat.skeleton().unwrap().is(skeleton));
        let named = hat.joints();
        assert!(!named.is_empty() && named.iter().all(|joint| skeleton.find(joint).is_some()));
        let [worn, nodding] = [&rest, &drooping].map(|pose| hat.posed_bounds(pose).unwrap());
        assert!(near(worn.min, hat.bounds().unwrap().min));
        assert!((nodding.max[2] - worn.max[2]).abs() > 0.02, "{nodding:?}");

        // A file of parts with neither a skin nor an animation has a skeleton all the same, of
        // its nodes, each placing a part whole: a pose turns its top, and its legs with it.
        let near = |a: [f32; 3], b: [f32; 3]| (0..3).all(|i| (a[i] - b[i]).abs() < 1e-5);
        let table = load(ctx, "table");
        let nodes = table.skeleton().expect("a file with nodes has a skeleton");
        assert_eq!(nodes.node_count(), 5);
        assert!(table.clips().is_empty() && table.joints().is_empty());
        let whole = |part: &ModelPart| part.binding.is_some() && part.mesh.joints_needed() == 0;
        assert!(table.parts().iter().all(whole));
        let modelled = table.bounds().unwrap();
        let mut tipped = nodes.rest();
        let at_rest = table.posed_bounds(&tipped).unwrap();
        assert!(near(at_rest.min, modelled.min) && near(at_rest.max, modelled.max));
        let top = nodes.find("Table").unwrap();
        tipped.turn(top, [0.0, 0.0, 1.0], std::f32::consts::FRAC_PI_2);
        let on_its_side = table.posed_bounds(&tipped).unwrap();
        let [tall, wide] = [(on_its_side, 1), (modelled, 0)].map(|(b, i)| b.max[i] - b.min[i]);
        assert!((tall - wide).abs() < 1e-4, "{tall} tall, {wide} wide");
        // A pose of a skeleton with none of its names leaves it as modelled.
        let worn = table.posed_bounds(&drooping).unwrap();
        assert!(near(worn.min, modelled.min) && near(worn.max, modelled.max));
    }

    #[cfg(feature = "models")]
    #[test]
    fn models_keep_their_files_names_and_their_materials_colors() {
        use crate::graphics::{Color, Model, ModelPart};
        let mut headless = Headless::new().expect("a GPU adapter is available");
        let ctx = headless.context();
        let folder = TemporaryFolder::new();
        std::fs::create_dir(folder.path()).unwrap();
        let positions: [f32; 9] = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let bytes: &[u8] = bytemuck::cast_slice(&positions);
        std::fs::write(folder.path().join("tri.bin"), bytes).unwrap();
        // A roof of thatch, half of white's red in linear light, with a vent on it that holds
        // no mesh.
        let json = r#"{"asset":{"version":"2.0"},
            "buffers":[{"byteLength":36,"uri":"tri.bin"}],
            "bufferViews":[{"buffer":0,"byteLength":36}],
            "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[0,0,0],"max":[1,1,0]}],
            "materials":[{"name":"thatch","pbrMetallicRoughness":{"baseColorFactor":[0.5,1,0,1]}}],
            "meshes":[{"primitives":[{"attributes":{"POSITION":0},"material":0}]}],
            "nodes":[{"name":"Roof","mesh":0,"translation":[0,3,0],"children":[1]},
                {"name":"Vent","translation":[1,0.5,0]},
                {"name":"Vent","translation":[9,9,9]}],
            "scenes":[{"nodes":[0,2]}],"scene":0}"#;
        let path = folder.path().join("roof.gltf");
        std::fs::write(&path, json).unwrap();
        let model = ctx.load_model(&path).unwrap();
        let part = &model.parts()[0];
        assert_eq!(part.node.as_deref(), Some("Roof"));
        assert_eq!(part.material.as_deref(), Some("thatch"));
        // Linear 0.5 is sRGB 0.735.
        assert_eq!(part.color.to_rgba8(), [188, 255, 0, 255]);
        // The vent is where the roof above it puts it, and the roof where its part is. Of two
        // nodes of a name, it's the first the scene reaches.
        assert_eq!(model.node("Vent").unwrap().translation, [1.0, 3.5, 0.0]);
        assert_eq!(model.node("Roof"), Some(part.transform));
        assert!(model.node("Chimney").is_none());

        // A model a game makes of parts has no nodes, and a part made of a mesh no names.
        let made = Model::new(vec![ModelPart::new(part.mesh.clone())]);
        assert!(made.node("Roof").is_none());
        let part = &made.parts()[0];
        assert!(part.node.is_none() && part.material.is_none());
        assert_eq!(part.color, Color::WHITE);
    }

    #[cfg(feature = "models")]
    #[test]
    fn models_whose_files_store_the_same_image_share_its_texture_while_one_holds_it() {
        let mut headless = Headless::new().expect("a GPU adapter is available");
        let ctx = headless.context();
        let folder = TemporaryFolder::new();
        std::fs::create_dir(folder.path()).unwrap();
        // A triangle and its texture coordinates.
        let floats: [f32; 15] = [0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 1.];
        std::fs::write(folder.path().join("tri.bin"), bytemuck::cast_slice(&floats)).unwrap();
        let red = RgbaImage::from_pixel(2, 2, image::Rgba([255, 0, 0, 255]));
        red.save(folder.path().join("red.png")).unwrap();
        red.save(folder.path().join("red again.png")).unwrap();
        let blue = RgbaImage::from_pixel(2, 2, image::Rgba([0, 0, 255, 255]));
        blue.save(folder.path().join("blue.png")).unwrap();
        // A triangle showing `image`, opaque or with its alpha cutting it out.
        let file = |name: &str, image: &str, opaque: bool| {
            let alpha = if opaque { "" } else { r#","alphaMode":"MASK""# };
            let json = format!(
                r#"{{"asset":{{"version":"2.0"}},
                "buffers":[{{"byteLength":60,"uri":"tri.bin"}}],
                "bufferViews":[{{"buffer":0,"byteLength":36}},{{"buffer":0,"byteOffset":36,"byteLength":24}}],
                "accessors":[{{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[0,0,0],"max":[1,1,0]}},
                    {{"bufferView":1,"componentType":5126,"count":3,"type":"VEC2"}}],
                "images":[{{"uri":"{image}"}}],"textures":[{{"source":0}}],
                "materials":[{{"pbrMetallicRoughness":{{"baseColorTexture":{{"index":0}}}}{alpha}}}],
                "meshes":[{{"primitives":[{{"attributes":{{"POSITION":0,"TEXCOORD_0":1}},"material":0}}]}}],
                "nodes":[{{"mesh":0}}]}}"#
            );
            let path = folder.path().join(name);
            std::fs::write(&path, json).unwrap();
            path
        };
        let paths = [
            file("a.gltf", "red.png", true),
            file("b.gltf", "red again.png", true),
            file("masked.gltf", "red.png", false),
            file("blue.gltf", "blue.png", true),
        ];
        let models = paths.each_ref().map(|path| ctx.load_model(path).unwrap());
        let texture = |model: &crate::graphics::Model| {
            let sprite = model.parts()[0].sprite.as_ref().unwrap();
            sprite.texture().clone()
        };
        let [a, b, masked, blue] = models.each_ref().map(texture);
        assert!(a.same_as(&b), "the same image, in a file of another name");
        assert!(!a.same_as(&masked), "the same image with its alpha");
        assert!(!a.same_as(&blue), "another image");
        assert!(!masked.same_as(&blue));

        // Once no model holds them, nothing keeps the textures.
        assert_eq!(ctx.renderer.model_textures_held(), [3, 3]);
        drop([a, b, masked, blue]);
        drop(models);
        assert_eq!(ctx.renderer.model_textures_held(), [3, 0]);
        let again = ctx.load_model(&paths[0]).unwrap();
        assert_eq!(ctx.renderer.model_textures_held(), [3, 1], "made again");
        drop(again);
    }
}
