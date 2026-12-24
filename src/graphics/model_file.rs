//! Reading model files, glTF 2.0, into what a [`Model`](super::Model) is made of, without a GPU.
//!
//! It reads the default scene's nodes and their meshes' triangles, with their positions,
//! normals, texture coordinates and vertex colors, and each material's base color, PNG texture
//! (how it wraps, and its `KHR_texture_transform`), emission (its factor, its PNG texture on the
//! base color's coordinates, and `KHR_materials_emissive_strength`) and whether it's
//! double-sided. Morph targets, cameras, lights and the rest of materials are left out, and
//! files that require an extension the engine doesn't read are refused, but for
//! `KHR_lights_punctual`, whose lights are left out whether a file requires them or not.
//!
//! How a model moves is read too: every node the scene reaches, in its parent, which a
//! skeleton is made of; each skin a node gives its mesh, its joints and what binds them; each
//! vertex's first four joints and weights; and each animation's tracks of translation, rotation
//! and scale, stepped, linear or cubic splines. Morph targets' weights are left out with the
//! targets. A skin of more joints than a vertex can name, as Blender exports with bones that move
//! nothing, keeps only the joints its vertices follow.
//!
//! A skinned mesh is where its joints put it, not where its node does, so it's read where they
//! have it at rest: a file may store one somewhere else, as Blender does for an armature that
//! isn't at the file's origin, and bind it from there.
//!
//! It keeps the names a file gives its nodes and materials: each part has those of the node that
//! places it and of its material, and every named node the scene reaches is kept with where it
//! is, whether or not it places a mesh. A material's base color is its part's, apart from its
//! mesh's vertex colors, so a draw can put another in its place.

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
};

use ::gltf::{
    Semantic,
    accessor::{DataType, Dimensions},
    animation::{Interpolation, Property, util::ReadOutputs},
    buffer, image as gltf_image,
    material::AlphaMode,
    mesh::Mode,
    texture::{self, WrappingMode},
};
use image::RgbaImage;

use super::{
    Color, MeshData, MeshVertex, NodePose,
    mesh::SkinVertex,
    pose::{Path as TrackPath, Track, normalized},
};
use crate::math::{Affine3, cross3, normalize3, sub3};

/// How many joints a skin's vertices may follow: as many as a vertex's joints, a byte each, can
/// name. A skin with more keeps only those its vertices follow ([`keep_followed`]).
const MAX_JOINTS: usize = 256;

/// How deeply a file's nodes may nest, so a deep chain of them is an error, not a stack overflow.
const MAX_DEPTH: u32 = 256;

/// The extensions the engine reads, which a file may require.
const READ_EXTENSIONS: [&str; 2] = ["KHR_materials_emissive_strength", "KHR_texture_transform"];

/// The extensions a file may require though the engine reads nothing of them, since what they
/// add is left out anyway and the rest of the file is as it would be without: a file's lights.
/// Blender says a file with a lamp in it requires them.
const LEFT_OUT_EXTENSIONS: [&str; 1] = ["KHR_lights_punctual"];

/// What a model file holds that the engine draws.
#[derive(Debug, Default)]
pub(crate) struct ModelData {
    /// The parts' meshes, one for each primitive of the file's meshes that its nodes place.
    pub meshes: Vec<MeshData>,
    /// The parts' textures, decoded.
    pub textures: Vec<TextureData>,
    pub parts: Vec<PartData>,
    /// The file's named nodes that its scene reaches, parents before their children, and where
    /// each is in the model, whether or not it places a mesh.
    pub nodes: Vec<(String, Affine3)>,
    /// The files beside the model file that it read, such as a `.gltf`'s buffers and images.
    pub files: Vec<PathBuf>,
    /// For each of `meshes`, each of its vertices' joints and weights, if the file gives it any.
    pub mesh_skins: Vec<Option<Vec<SkinVertex>>>,
    /// Every node the scene reaches, named or not, parents before their children: what a
    /// skeleton is made of.
    pub skeleton: Vec<NodeData>,
    /// The skins its parts are bound by.
    pub skins: Vec<SkinData>,
    /// The file's animations, in its order.
    pub clips: Vec<ClipData>,
}

/// A node of a model file, as its scene reaches it.
#[derive(Debug)]
pub(crate) struct NodeData {
    pub name: Option<String>,
    /// Which of the nodes it's in, one before it.
    pub parent: Option<u32>,
    /// Where it is in its parent, as the file has it.
    pub rest: NodePose,
}

/// A skin of a model file.
#[derive(Debug)]
pub(crate) struct SkinData {
    /// Its joints, as places among the file's nodes ([`ModelData::skeleton`]).
    pub joints: Vec<u32>,
    /// What takes a vertex as modelled into each joint's own space.
    pub inverse_binds: Vec<Affine3>,
}

/// An animation of a model file.
pub(crate) struct ClipData {
    /// Empty if the file gives it no name.
    pub name: String,
    /// What it moves, each a node among the file's ([`ModelData::skeleton`]).
    pub tracks: Vec<Track>,
}

impl std::fmt::Debug for ClipData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClipData")
            .field("name", &self.name)
            .field("tracks", &self.tracks.len())
            .finish()
    }
}

/// A texture of a model: its image, and how texture coordinates outside it pick its texels.
#[derive(Debug)]
pub(crate) struct TextureData {
    /// `None` if the engine has the texture already, as [`read_sharing`] was told, which so
    /// isn't decoded.
    pub image: Option<RgbaImage>,
    /// Across, then down.
    pub wrap: [Wrap; 2],
    pub key: TextureKey,
}

/// What tells a texture of a model file from others, in that file or any other: its image as
/// the file stores it, whether its alpha is ignored, and how it wraps. Files storing the same
/// image the same way, byte for byte, show the same texture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct TextureKey {
    /// A hash of the stored image, of 128 bits, so that two images never share one by chance.
    image: [u64; 2],
    opaque: bool,
    wrap: [Wrap; 2],
}

impl TextureKey {
    fn new(stored: &[u8], opaque: bool, wrap: [Wrap; 2]) -> Self {
        // Two hashes of it, each begun differently.
        let image = [0_u8, 1].map(|seed| {
            let mut hasher = DefaultHasher::new();
            seed.hash(&mut hasher);
            stored.hash(&mut hasher);
            hasher.finish()
        });
        Self {
            image,
            opaque,
            wrap,
        }
    }
}

/// How texture coordinates outside 0 to 1, along one of a texture's axes, pick its texels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Wrap {
    /// The texels at its edge.
    Clamp,
    /// The texture again, as tiles.
    Repeat,
    /// The texture again, every other time mirrored.
    Mirror,
}

/// A mesh placed in a model.
#[derive(Debug)]
pub(crate) struct PartData {
    /// Which of the model's meshes it is: parts placing the same one share it.
    pub mesh: usize,
    /// Which of its textures it shows, if any.
    pub texture: Option<usize>,
    pub transform: Affine3,
    /// Whether its material is double-sided, showing its triangles from behind too.
    pub double_sided: bool,
    /// What its material emits, linear: its emissive factor times its strength.
    pub emission: [f32; 3],
    /// Which of its textures its emission is multiplied by, if any, on the same texture
    /// coordinates as the one it shows.
    pub emission_texture: Option<usize>,
    /// The name of the node that places it, if the node has one.
    pub node: Option<String>,
    /// The name of its material, if it has one with a name.
    pub material: Option<String>,
    /// Its material's base color, linear, which its mesh's vertex colors are multiplied by as
    /// it's drawn. Its alpha is 1 for an opaque material, whose alpha is ignored.
    pub color: [f32; 4],
    /// Which of the nodes places it ([`ModelData::skeleton`]).
    pub placed_by: u32,
    /// Which of the model's skins its mesh is bound by, if its node gives it one and its mesh
    /// has joints. One without is placed whole, by its node.
    pub skin: Option<usize>,
    /// For a part with no skin whose mesh was moved for a skin that binds it in another part,
    /// what moves the mesh back to where the file has it in the node: `transform` ends in it.
    pub moved_back: Option<Affine3>,
}

/// Reads a model file's `bytes`, `.gltf` or `.glb`, finding the files it names in `folder`.
#[cfg(test)]
pub(crate) fn read(bytes: &[u8], folder: &Path) -> Result<ModelData, String> {
    read_sharing(bytes, folder, &mut |_| false)
}

/// Reads a model file's `bytes` as [`read`] does, but doesn't decode a texture `held` says the
/// engine has already.
pub(crate) fn read_sharing(
    bytes: &[u8],
    folder: &Path,
    held: &mut dyn FnMut(&TextureKey) -> bool,
) -> Result<ModelData, String> {
    read_parts(bytes, folder, true, held)
}

/// The triangles of a model file's `bytes`, each its three corners where the file's nodes place
/// them, in the order its parts are drawn. Its textures aren't read, so nor are their files.
pub(crate) fn read_triangles(bytes: &[u8], folder: &Path) -> Result<Vec<[[f32; 3]; 3]>, String> {
    let data = read_parts(bytes, folder, false, &mut |_| false)?;
    let mut triangles = Vec::new();
    for part in &data.parts {
        let mesh = &data.meshes[part.mesh];
        let corner = |index: u32| part.transform.apply(mesh.vertices[index as usize].position);
        let (corners, _) = mesh.indices.as_chunks::<3>();
        triangles.extend(corners.iter().map(|triangle| triangle.map(corner)));
    }
    Ok(triangles)
}

/// Reads a model file's parts, with their textures, skins and animations if `textured`, decoding
/// the textures `held` doesn't say the engine has, or as though it had none.
fn read_parts(
    bytes: &[u8],
    folder: &Path,
    textured: bool,
    held: &mut dyn FnMut(&TextureKey) -> bool,
) -> Result<ModelData, String> {
    // Parsed once, and checked for what it needs before it's validated, which would fail on what
    // the engine doesn't know with a less helpful error.
    let ::gltf::Gltf {
        document: unchecked,
        mut blob,
    } = ::gltf::Gltf::from_slice_without_validation(bytes).map_err(|err| err.to_string())?;
    let required: Vec<&str> = unchecked
        .extensions_required()
        .filter(|name| !READ_EXTENSIONS.contains(name) && !LEFT_OUT_EXTENSIONS.contains(name))
        .collect();
    if !required.is_empty() {
        return Err(format!(
            "it needs {}, which the engine doesn't read: export it without",
            required.join(", ")
        ));
    }
    let mut json = unchecked.into_json();
    // Validating refuses a file that requires what it wasn't built to read.
    json.extensions_required
        .retain(|name| !LEFT_OUT_EXTENSIONS.contains(&name.as_str()));
    // Validating looks up a primitive's positions without checking they're there, panicking.
    for (m, mesh) in json.meshes.iter().enumerate() {
        for (p, primitive) in mesh.primitives.iter().enumerate() {
            let mut named = primitive.attributes.values().chain(&primitive.indices);
            if let Some(index) = named.find(|index| index.value() >= json.accessors.len()) {
                return Err(format!(
                    "mesh {m}, part {p}: it names accessor {}, which isn't there",
                    index.value()
                ));
            }
        }
    }
    // Nor does it check what a skin's joints and an animation's channels name, which reading
    // them looks up the same way.
    let [nodes, accessors] = [json.nodes.len(), json.accessors.len()];
    for (s, skin) in json.skins.iter().enumerate() {
        let joints = skin.joints.iter().all(|joint| joint.value() < nodes);
        let binds = skin.inverse_bind_matrices;
        if !joints || binds.is_some_and(|binds| binds.value() >= accessors) {
            return Err(format!(
                "skin {s}: it names a node or an accessor that isn't there"
            ));
        }
    }
    for (a, animation) in json.animations.iter().enumerate() {
        let samplers = animation.samplers.len();
        let channels = animation.channels.iter().all(|channel| {
            channel.target.node.value() < nodes && channel.sampler.value() < samplers
        });
        let sampled = animation
            .samplers
            .iter()
            .all(|sampler| sampler.input.value() < accessors && sampler.output.value() < accessors);
        if !channels || !sampled {
            return Err(format!(
                "animation {a}: it names a node, a sampler or an accessor that isn't there"
            ));
        }
    }
    // Nor that an image is stored anywhere, which looking up where takes for granted: in a file,
    // or in a buffer view, which then says what kind of image it is.
    for (i, image) in json.images.iter().enumerate() {
        let stored = match image.buffer_view.as_ref() {
            Some(_) => image.mime_type.is_some(),
            None => image.uri.is_some(),
        };
        if !stored {
            return Err(format!(
                "image {i}: it's stored neither in a file nor in a buffer view with a MIME type"
            ));
        }
    }
    let document = ::gltf::Document::from_json(json).map_err(|err| err.to_string())?;
    let mut files = Vec::new();
    let buffers = document
        .buffers()
        .map(|buffer| {
            let data = match buffer.source() {
                buffer::Source::Bin => blob.take().ok_or("its binary chunk is missing")?,
                buffer::Source::Uri(uri) => load_uri(uri, folder, &mut files)?,
            };
            if data.len() < buffer.length() {
                return Err(format!(
                    "buffer {} has {} bytes, fewer than the {} it says",
                    buffer.index(),
                    data.len(),
                    buffer.length()
                ));
            }
            Ok(data)
        })
        .collect::<Result<Vec<_>, String>>()?;

    let mut reader = Reader {
        buffers,
        folder,
        textured,
        held,
        placed: HashMap::new(),
        meshes: HashMap::new(),
        textures: HashMap::new(),
        wide_skins: Vec::new(),
        data: ModelData {
            files,
            ..ModelData::default()
        },
    };
    match document
        .default_scene()
        .or_else(|| document.scenes().next())
    {
        Some(scene) => {
            for node in scene.nodes() {
                reader.node(&node, Affine3::IDENTITY, None, 0)?;
            }
        }
        // Without a scene, every node that isn't another's child.
        None => {
            let children: HashSet<usize> = document
                .nodes()
                .flat_map(|node| node.children().map(|child| child.index()))
                .collect();
            for node in document.nodes() {
                if !children.contains(&node.index()) {
                    reader.node(&node, Affine3::IDENTITY, None, 0)?;
                }
            }
        }
    }
    reader.skins(&document)?;
    if textured {
        reader.clips(&document)?;
    }
    Ok(reader.data)
}

/// Reads a file's nodes into a model.
struct Reader<'a> {
    buffers: Vec<Vec<u8>>,
    folder: &'a Path,
    /// Whether materials' textures are read, or every part is read as showing none.
    textured: bool,
    /// Whether the engine has a texture already, which so isn't decoded.
    held: &'a mut dyn FnMut(&TextureKey) -> bool,
    /// The file's nodes placed so far, and which of `data.skeleton` each is. Each is in one
    /// place: a node under two parents, or in a loop, is an error, since nodes under several
    /// could be placed exponentially many times.
    placed: HashMap<usize, u32>,
    /// The meshes read so far, in `data.meshes`, by the file's mesh and the primitive of it.
    meshes: HashMap<(usize, usize), usize>,
    /// The textures made so far, in `data.textures`, by the file's image, whether its alpha is
    /// ignored, as an opaque material's is, and how it wraps.
    textures: HashMap<(usize, bool, [Wrap; 2]), usize>,
    /// Each of `data.meshes`' vertices' joints and weights, if it has any, its joints numbered
    /// as the file numbers them, until its skins are read and they're made `data.mesh_skins`.
    wide_skins: Vec<Option<Vec<WideSkinVertex>>>,
    data: ModelData,
}

impl Reader<'_> {
    /// Adds the parts of `node` and the nodes inside it, placed in `parent`, which is the node
    /// `above` of `data.skeleton`, if it's in one.
    fn node(
        &mut self,
        node: &::gltf::Node,
        parent: Affine3,
        above: Option<u32>,
        depth: u32,
    ) -> Result<(), String> {
        if depth > MAX_DEPTH {
            return Err("its nodes nest too deeply".to_owned());
        }
        let placed_by = self.data.skeleton.len() as u32;
        if self.placed.insert(node.index(), placed_by).is_some() {
            return Err(format!(
                "{} is in two places, under two parents or in a loop",
                named("node", node.index(), node.name())
            ));
        }
        let (translation, rotation, scale) = node.transform().decomposed();
        self.data.skeleton.push(NodeData {
            name: node.name().map(str::to_owned),
            parent: above,
            rest: NodePose {
                translation,
                rotation: normalized(rotation),
                scale,
            },
        });
        let transform = parent * affine(node.transform().matrix());
        if let Some(name) = node.name() {
            self.data.nodes.push((name.to_owned(), transform));
        }
        if let Some(mesh) = node.mesh() {
            for primitive in mesh.primitives() {
                let mesh_index = self.mesh(&mesh, &primitive).map_err(|err| {
                    format!(
                        "{}, part {}: {err}",
                        named("mesh", mesh.index(), mesh.name()),
                        primitive.index()
                    )
                })?;
                let material = primitive.material();
                let opaque = material.alpha_mode() == AlphaMode::Opaque;
                let base = material.pbr_metallic_roughness().base_color_texture();
                let texture = self.texture(base.as_ref(), opaque, mesh_index)?;
                // An emission's alpha is nothing, so it's read as an opaque material's texture is.
                let emitted = material.emissive_texture();
                let emission_texture = self.texture(emitted.as_ref(), true, mesh_index)?;
                let strength = material.emissive_strength().unwrap_or(1.0);
                let mut color = material.pbr_metallic_roughness().base_color_factor();
                if opaque {
                    color[3] = 1.0;
                }
                self.data.parts.push(PartData {
                    mesh: mesh_index,
                    texture,
                    transform,
                    double_sided: material.double_sided(),
                    emission: material.emissive_factor().map(|c| c * strength),
                    emission_texture,
                    node: node.name().map(str::to_owned),
                    material: material.name().map(str::to_owned),
                    color,
                    placed_by,
                    // The file's skin, until its skins are read.
                    skin: node.skin().map(|skin| skin.index()),
                    moved_back: None,
                });
            }
        }
        for child in node.children() {
            self.node(&child, transform, Some(placed_by), depth + 1)?;
        }
        Ok(())
    }

    /// Reads the skins the parts' nodes give them, and says which of `data.skins` each part is
    /// bound by, where each said which of the file's. A mesh its skin's joints all have
    /// somewhere else at rest than the file stores it is moved there, and its skin bound from
    /// there, so it's drawn in the same place posed at rest and as modelled.
    fn skins(&mut self, document: &::gltf::Document) -> Result<(), String> {
        // The meshes with joints each of the file's skins binds.
        let mut binds: HashMap<usize, Vec<usize>> = HashMap::new();
        for part in &self.data.parts {
            if let Some(skin) = part.skin.filter(|_| self.wide_skins[part.mesh].is_some()) {
                let meshes = binds.entry(skin).or_default();
                if !meshes.contains(&part.mesh) {
                    meshes.push(part.mesh);
                }
            }
        }
        let mut read: HashMap<usize, usize> = HashMap::new();
        let placed = rest_placed(&self.data.skeleton);
        // What each skin's joints make of its meshes at rest, if they all make the same, and
        // the skin each bound mesh is bound by.
        let mut moves: Vec<Option<Affine3>> = Vec::new();
        let mut bound: HashMap<usize, usize> = HashMap::new();
        for part in 0..self.data.parts.len() {
            let mesh = self.data.parts[part].mesh;
            let Some(index) = self.data.parts[part].skin.take() else {
                continue;
            };
            // A mesh with no joints of its own is placed by its node, whatever skin that has.
            if self.wide_skins[mesh].is_none() {
                continue;
            }
            let at = match read.get(&index) {
                Some(&at) => at,
                None => {
                    let skin = document.skins().nth(index).ok_or("a skin is missing")?;
                    let mut data = self
                        .skin(&skin)
                        .map_err(|err| format!("{}: {err}", named("skin", index, skin.name())))?;
                    keep_followed(&mut data, index, &binds, &mut self.wide_skins)?;
                    moves.push(rest_move(&mut data, &placed));
                    self.data.skins.push(data);
                    read.insert(index, self.data.skins.len() - 1);
                    self.data.skins.len() - 1
                }
            };
            let moved = moves[at];
            match bound.insert(mesh, at) {
                None => {
                    if let Some(by) = moved.filter(|by| *by != Affine3::IDENTITY) {
                        move_mesh(&mut self.data.meshes[mesh], &by);
                    }
                }
                Some(before) if moves[before] == moved => {}
                Some(_) => {
                    return Err(format!(
                        "a mesh is bound by skin {index} and by another that has it somewhere \
                         else at rest, which the engine doesn't read"
                    ));
                }
            }
            let part = &mut self.data.parts[part];
            part.skin = Some(at);
            // Its joints place it, as glTF has it, and not its node, where they all agree.
            if moved.is_some() {
                part.transform = Affine3::IDENTITY;
            }
        }
        // A node with no skin that places a mesh moved for another's keeps it where it was.
        for part in &mut self.data.parts {
            let moved = bound.get(&part.mesh).and_then(|&skin| moves[skin]);
            let moved = moved.filter(|by| *by != Affine3::IDENTITY);
            if let (None, Some(back)) = (part.skin, moved.and_then(|by| by.inverse())) {
                part.transform = part.transform * back;
                part.moved_back = Some(back);
            }
        }
        // A byte a joint, now that a skin of more than a byte can name has been renumbered.
        let wide = self.wide_skins.iter();
        self.data.mesh_skins = wide
            .map(|skin| skin.as_deref().and_then(narrowed))
            .collect();
        Ok(())
    }

    /// Reads a skin: its joints, as places among `data.skeleton`, and what binds each.
    fn skin(&self, skin: &::gltf::Skin) -> Result<SkinData, String> {
        let joints = skin
            .joints()
            .map(|joint| {
                self.placed.get(&joint.index()).copied().ok_or_else(|| {
                    format!(
                        "its joint {} isn't in the scene",
                        named("node", joint.index(), joint.name())
                    )
                })
            })
            .collect::<Result<Vec<u32>, String>>()?;
        let inverse_binds = match skin.inverse_bind_matrices() {
            None => vec![Affine3::IDENTITY; joints.len()],
            Some(accessor) => {
                let kinds = [(DataType::F32, Dimensions::Mat4)];
                check_accessor(&accessor, "inverse bind matrices", &kinds, &self.buffers)?;
                if accessor.count() < joints.len() {
                    return Err(format!(
                        "it binds {} of its {} joints",
                        accessor.count(),
                        joints.len()
                    ));
                }
                let buffers = &self.buffers;
                let reader = skin.reader(|buffer| buffers.get(buffer.index()).map(Vec::as_slice));
                let matrices = reader
                    .read_inverse_bind_matrices()
                    .ok_or("its inverse bind matrices aren't in its buffers")?;
                matrices.take(joints.len()).map(affine).collect()
            }
        };
        Ok(SkinData {
            joints,
            inverse_binds,
        })
    }

    /// Reads the file's animations: their tracks that move a node the scene reaches.
    fn clips(&mut self, document: &::gltf::Document) -> Result<(), String> {
        for animation in document.animations() {
            let tracks = self.tracks(&animation).map_err(|err| {
                let what = named("animation", animation.index(), animation.name());
                format!("{what}: {err}")
            })?;
            self.data.clips.push(ClipData {
                name: animation.name().unwrap_or_default().to_owned(),
                tracks,
            });
        }
        Ok(())
    }

    fn tracks(&self, animation: &::gltf::Animation) -> Result<Vec<Track>, String> {
        use DataType::{F32, I8, I16, U8, U16};
        use Dimensions::{Scalar, Vec3, Vec4};
        let mut tracks = Vec::new();
        for channel in animation.channels() {
            let target = channel.target();
            let path = match target.property() {
                Property::Translation => TrackPath::Translation,
                Property::Rotation => TrackPath::Rotation,
                Property::Scale => TrackPath::Scale,
                // Morph targets are left out, and so is what weighs them.
                Property::MorphTargetWeights => continue,
            };
            let Some(&node) = self.placed.get(&target.node().index()) else {
                continue;
            };
            let sampler = channel.sampler();
            let (step, cubic) = match sampler.interpolation() {
                Interpolation::Step => (true, false),
                Interpolation::Linear => (false, false),
                Interpolation::CubicSpline => (false, true),
            };
            let (input, output) = (sampler.input(), sampler.output());
            check_accessor(&input, "times", &[(F32, Scalar)], &self.buffers)?;
            let kinds: &[_] = match path {
                TrackPath::Rotation => &[
                    (F32, Vec4),
                    (I8, Vec4),
                    (U8, Vec4),
                    (I16, Vec4),
                    (U16, Vec4),
                ],
                TrackPath::Translation | TrackPath::Scale => &[(F32, Vec3)],
            };
            check_accessor(&output, "values", kinds, &self.buffers)?;
            // A cubic spline's key is three values: its tangent coming in, its value, and its
            // tangent going out.
            let each = if cubic { 3 } else { 1 };
            if output.count() != input.count() * each {
                let spline = if cubic { "cubic spline" } else { "track" };
                return Err(format!(
                    "a {spline} has {} values for its {} times",
                    output.count(),
                    input.count()
                ));
            }
            let buffers = &self.buffers;
            let reader = channel.reader(|buffer| buffers.get(buffer.index()).map(Vec::as_slice));
            let times: Vec<f32> = reader
                .read_inputs()
                .ok_or("a track's times aren't in its buffers")?
                .collect();
            let forward = times.windows(2).all(|pair| pair[0] < pair[1]);
            if !forward || !times.iter().all(|time| time.is_finite()) {
                return Err("a track's times don't each come after the one before".to_owned());
            }
            let outputs = reader
                .read_outputs()
                .ok_or("a track's values aren't in its buffers")?;
            let read: Vec<[f32; 4]> = match outputs {
                ReadOutputs::Translations(values) | ReadOutputs::Scales(values) => {
                    values.map(|[x, y, z]| [x, y, z, 0.0]).collect()
                }
                ReadOutputs::Rotations(values) => values.into_f32().collect(),
                ReadOutputs::MorphTargetWeights(_) => continue,
            };
            // Turns are made of length 1, but not a cubic spline's tangents.
            let value = |value: [f32; 4]| match path {
                TrackPath::Rotation => normalized(value),
                TrackPath::Translation | TrackPath::Scale => value,
            };
            let (values, tangents) = if cubic {
                let (keys, _) = read.as_chunks::<3>();
                let values = keys.iter().map(|&[_, at, _]| value(at)).collect();
                (
                    values,
                    keys.iter().map(|&[into, _, out]| [into, out]).collect(),
                )
            } else {
                (read.into_iter().map(value).collect(), Vec::new())
            };
            tracks.push(Track {
                node,
                path,
                step,
                times,
                values,
                tangents,
            });
        }
        Ok(tracks)
    }

    /// The index in `data.meshes` of `primitive` of `mesh`, reading it if it hasn't been.
    fn mesh(
        &mut self,
        mesh: &::gltf::Mesh,
        primitive: &::gltf::Primitive,
    ) -> Result<usize, String> {
        let key = (mesh.index(), primitive.index());
        if let Some(&index) = self.meshes.get(&key) {
            return Ok(index);
        }
        let (data, skin) = mesh_data(primitive, &self.buffers)?;
        self.data.meshes.push(data);
        self.wide_skins.push(skin);
        let index = self.data.meshes.len() - 1;
        self.meshes.insert(key, index);
        Ok(index)
    }

    /// The index in `data.textures` of the texture `info` names, if it names one, as the mesh
    /// `mesh` of `data.meshes` shows it, its alpha ignored if `opaque`, decoding it if it hasn't
    /// been.
    fn texture(
        &mut self,
        info: Option<&texture::Info>,
        opaque: bool,
        mesh: usize,
    ) -> Result<Option<usize>, String> {
        let Some(info) = info.filter(|_| self.textured) else {
            return Ok(None);
        };
        let image = info.texture().source();
        // How it wraps matters only along the axes where the mesh's coordinates leave the texture,
        // and clamping keeps the edges of those that don't from picking up the far side's texels.
        let sampler = info.texture().sampler();
        let modes = [sampler.wrap_s(), sampler.wrap_t()];
        let vertices = &self.data.meshes[mesh].vertices;
        let wrap = [0, 1].map(|axis| {
            let leaves = vertices
                .iter()
                .any(|vertex| !(0.0..=1.0).contains(&vertex.uv[axis]));
            match modes[axis] {
                WrappingMode::Repeat if leaves => Wrap::Repeat,
                WrappingMode::MirroredRepeat if leaves => Wrap::Mirror,
                _ => Wrap::Clamp,
            }
        });
        let key = (image.index(), opaque, wrap);
        if let Some(&index) = self.textures.get(&key) {
            return Ok(Some(index));
        }
        let name = || named("image", image.index(), image.name());
        let stored = stored(&image, &self.buffers, self.folder, &mut self.data.files)
            .map_err(|err| format!("{}: {err}", name()))?;
        let shared = TextureKey::new(&stored, opaque, wrap);
        let decoded = if (self.held)(&shared) {
            None
        } else {
            let mut decoded = decode(&stored).map_err(|err| format!("{}: {err}", name()))?;
            if opaque {
                for pixel in decoded.pixels_mut() {
                    pixel.0[3] = u8::MAX;
                }
            }
            Some(decoded)
        };
        self.data.textures.push(TextureData {
            image: decoded,
            wrap,
            key: shared,
        });
        let index = self.data.textures.len() - 1;
        self.textures.insert(key, index);
        Ok(Some(index))
    }
}

/// `image` as its file stores it: in `buffers`, or in a file in `folder`, which is added to
/// `files`.
fn stored<'a>(
    image: &::gltf::Image,
    buffers: &'a [Vec<u8>],
    folder: &Path,
    files: &mut Vec<PathBuf>,
) -> Result<Cow<'a, [u8]>, String> {
    Ok(match image.source() {
        gltf_image::Source::View { view, .. } => {
            let buffer = buffers.get(view.buffer().index());
            let end = view.offset().checked_add(view.length());
            let stored = buffer
                .zip(end)
                .and_then(|(buffer, end)| buffer.get(view.offset()..end));
            Cow::Borrowed(stored.ok_or("it runs past the end of its buffer")?)
        }
        gltf_image::Source::Uri { uri, .. } => Cow::Owned(load_uri(uri, folder, files)?),
    })
}

/// The image a file `stored`.
fn decode(stored: &[u8]) -> Result<RgbaImage, String> {
    if stored.starts_with(&[0xff, 0xd8, 0xff]) {
        return Err(
            "it's a JPEG, which the engine doesn't read: export textures as PNG".to_owned(),
        );
    }
    if !stored.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err("it isn't a PNG, the only images the engine reads".to_owned());
    }
    image::load_from_memory_with_format(stored, image::ImageFormat::Png)
        .map(|image| image.into_rgba8())
        .map_err(|err| err.to_string())
}

/// The triangles of `primitive`, in its vertices' own colors: its material's base color is its
/// part's, which a draw multiplies them by.
/// The triangles of `primitive`, and each of its vertices' joints and weights, if it has both,
/// its joints numbered as the file numbers them.
fn mesh_data(
    primitive: &::gltf::Primitive,
    buffers: &[Vec<u8>],
) -> Result<(MeshData, Option<Vec<WideSkinVertex>>), String> {
    let material = primitive.material();
    let pbr = material.pbr_metallic_roughness();
    let opaque = material.alpha_mode() == AlphaMode::Opaque;
    let info = pbr.base_color_texture();
    let transform = info.as_ref().and_then(texture::Info::texture_transform);
    // A transform may pick other texture coordinates.
    let set = info.as_ref().map_or(0, |info| {
        let picked = transform
            .as_ref()
            .and_then(|transform| transform.tex_coord());
        picked.unwrap_or(info.tex_coord())
    });
    // Its emission's texture is shown on the same coordinates, the only ones read.
    if let Some(emitted) = material.emissive_texture() {
        let own = emitted.texture_transform();
        let own_set = own
            .as_ref()
            .and_then(|transform| transform.tex_coord())
            .unwrap_or(emitted.tex_coord());
        let same_transform = match (&transform, &own) {
            (None, None) => true,
            (Some(a), Some(b)) => {
                a.offset() == b.offset() && a.rotation() == b.rotation() && a.scale() == b.scale()
            }
            _ => false,
        };
        if own_set != set || !same_transform {
            return Err(
                "its emission's texture is on other texture coordinates than its base \
                 color's, which the engine doesn't read: export both on the same"
                    .to_owned(),
            );
        }
    }
    check_accessors(primitive, set, buffers)?;

    let reader = primitive.reader(|buffer| buffers.get(buffer.index()).map(Vec::as_slice));
    let positions: Vec<[f32; 3]> = reader
        .read_positions()
        .ok_or("it has no positions")?
        .collect();
    let count = positions.len();
    let indices: Vec<u32> = match primitive.indices() {
        Some(_) => reader
            .read_indices()
            .ok_or("its indices aren't in its buffers")?
            .into_u32()
            .collect(),
        None => (0..count as u32).collect(),
    };
    let triangles = triangles(primitive.mode(), &indices)?;
    if let Some(index) = triangles.iter().find(|&&index| index as usize >= count) {
        return Err(format!("index {index} is past its {count} vertices"));
    }

    let uvs: Vec<[f32; 2]> = reader
        .read_tex_coords(set)
        .map(|uvs| match &transform {
            Some(transform) => {
                let [offset, scale] = [transform.offset(), transform.scale()];
                let rotation = transform.rotation();
                uvs.into_f32()
                    .map(|uv| transform_uv(uv, offset, rotation, scale))
                    .collect()
            }
            None => uvs.into_f32().collect(),
        })
        .unwrap_or_default();
    let colors: Vec<[f32; 4]> = reader
        .read_colors(0)
        .map(|colors| colors.into_rgba_f32().collect())
        .unwrap_or_default();
    let skin = match (reader.read_joints(0), reader.read_weights(0)) {
        (Some(joints), Some(weights)) => {
            let skin = joints
                .into_u16()
                .zip(weights.into_f32())
                .map(|(joints, weights)| skin_vertex(joints, weights))
                .collect::<Result<Vec<WideSkinVertex>, String>>()?;
            if skin.len() < count {
                return Err(format!(
                    "it has joints for {} of its {count} vertices",
                    skin.len()
                ));
            }
            Some(skin)
        }
        _ => None,
    };
    let vertex = |i: usize, normal: [f32; 3]| {
        let mut linear = colors.get(i).copied().unwrap_or([1.0; 4]);
        if opaque {
            linear[3] = 1.0;
        }
        MeshVertex {
            position: positions[i],
            normal,
            uv: uvs.get(i).copied().unwrap_or([0.0; 2]),
            color: Color::from_linear(linear),
        }
    };

    Ok(match reader.read_normals() {
        Some(normals) => {
            let normals: Vec<[f32; 3]> = normals.collect();
            let data = MeshData {
                vertices: (0..count)
                    .map(|i| vertex(i, normals.get(i).copied().unwrap_or([0.0; 3])))
                    .collect(),
                indices: triangles,
            };
            (data, skin.map(|skin| skin[..count].to_vec()))
        }
        // Flat, as glTF asks of a file without normals: each triangle's corners are copies of
        // their own, facing as it does, and following the joints the corner they copy does.
        None => {
            let mut data = MeshData::default();
            let mut copied = skin.as_ref().map(|_| Vec::new());
            for triangle in triangles.as_chunks::<3>().0 {
                let [a, b, c] = triangle.map(|index| positions[index as usize]);
                let normal = normalize3(cross3(sub3(b, a), sub3(c, a))).unwrap_or([0.0; 3]);
                for &index in triangle {
                    data.indices.push(data.vertices.len() as u32);
                    data.vertices.push(vertex(index as usize, normal));
                    if let (Some(copied), Some(skin)) = (&mut copied, &skin) {
                        copied.push(skin[index as usize]);
                    }
                }
            }
            (data, copied)
        }
    })
}

/// Where each of `nodes` stands in the model at rest, each after its parent.
fn rest_placed(nodes: &[NodeData]) -> Vec<Affine3> {
    let mut placed: Vec<Affine3> = Vec::with_capacity(nodes.len());
    for node in nodes {
        let local = node.rest.transform();
        let parent = node.parent.and_then(|parent| placed.get(parent as usize));
        placed.push(parent.map_or(local, |parent| *parent * local));
    }
    placed
}

/// What the joints of `skin` make of a mesh at rest, its nodes standing where `placed` says,
/// if they all make the same of it and it can be undone: the skin is then bound from there, so
/// its joints at rest leave a mesh moved by it where it is. `None` for a skin whose joints
/// differ at rest, as one exported in a pose, which is left as the file has it.
fn rest_move(skin: &mut SkinData, placed: &[Affine3]) -> Option<Affine3> {
    let numbers = |a: &Affine3| [a.x_axis, a.y_axis, a.z_axis, a.translation].concat();
    // Alike to a part in ten thousand of the larger, or of 1 for numbers smaller, so a rig far
    // from the origin, as one in centimetres may be, is alike as one near it is.
    let near = |a: &Affine3, b: &Affine3| {
        let mut pairs = numbers(a).into_iter().zip(numbers(b));
        pairs.all(|(a, b)| (a - b).abs() < 1e-4 * a.abs().max(b.abs()).max(1.0))
    };
    let each = skin.joints.iter().zip(&skin.inverse_binds);
    let mut made = each.map(|(&joint, bind)| placed[joint as usize] * *bind);
    let first = made.next()?;
    if !made.all(|other| near(&other, &first)) {
        return None;
    }
    // Stored where its joints have it, as most are: nothing moves, to the bit.
    if near(&first, &Affine3::IDENTITY) {
        return Some(Affine3::IDENTITY);
    }
    let back = first.inverse()?;
    for bind in &mut skin.inverse_binds {
        *bind = *bind * back;
    }
    Some(first)
}

/// Moves `mesh` by `by`: its corners, their normals, and its triangles' winding, if that
/// mirrors it.
fn move_mesh(mesh: &mut MeshData, by: &Affine3) {
    let normals = by.normal_matrix();
    for vertex in &mut mesh.vertices {
        vertex.position = by.apply(vertex.position);
        let [x, y, z] = vertex.normal;
        let moved = [0, 1, 2].map(|i| normals[0][i] * x + normals[1][i] * y + normals[2][i] * z);
        vertex.normal = normalize3(moved).unwrap_or([0.0; 3]);
    }
    if by.determinant() < 0.0 {
        for triangle in mesh.indices.as_chunks_mut::<3>().0 {
            triangle.swap(1, 2);
        }
    }
}

/// The joints a vertex follows, numbered as its file numbers its skin's, and how far it follows
/// each, as parts of 255 that add up to it. A joint it doesn't follow is the first.
type WideSkinVertex = ([u16; 4], [u8; 4]);

/// Checks the vertices of the meshes the file's skin `index` binds, as `binds` says, follow
/// only joints `skin` has. If it has more than [`MAX_JOINTS`], as a rig of bones that move no
/// vertex may, it keeps only those they follow, in its order, and the vertices' joints in `wide`
/// are numbered as it now numbers them: none but its own meshes may follow it then.
fn keep_followed(
    skin: &mut SkinData,
    index: usize,
    binds: &HashMap<usize, Vec<usize>>,
    wide: &mut [Option<Vec<WideSkinVertex>>],
) -> Result<(), String> {
    let count = skin.joints.len();
    let meshes = binds.get(&index).map_or(&[][..], Vec::as_slice);
    let mut followed = vec![false; count];
    for &mesh in meshes {
        for (joints, weights) in wide[mesh].iter().flatten() {
            for (&joint, &weight) in joints.iter().zip(weights) {
                let joint = joint as usize;
                if weight == 0 {
                    continue;
                }
                if joint >= count {
                    return Err(format!(
                        "a vertex follows joint {joint} of skin {index}, which has {count}"
                    ));
                }
                followed[joint] = true;
            }
        }
    }
    if count <= MAX_JOINTS {
        return Ok(());
    }
    let kept: Vec<usize> = (0..count).filter(|&joint| followed[joint]).collect();
    if kept.len() > MAX_JOINTS {
        return Err(format!(
            "skin {index}: its vertices follow {} of its joints, more than the {MAX_JOINTS} \
             the engine reads",
            kept.len()
        ));
    }
    let shared = |mesh: &usize| {
        let others = binds.iter().filter(|&(&other, _)| other != index);
        others
            .flat_map(|(_, meshes)| meshes)
            .any(|other| other == mesh)
    };
    if meshes.iter().any(shared) {
        return Err(format!(
            "a mesh is bound by skin {index}, of more than {MAX_JOINTS} joints, and by another, \
             which the engine doesn't read"
        ));
    }
    let mut renumbered = vec![0; count];
    for (new, &old) in kept.iter().enumerate() {
        renumbered[old] = new as u16;
    }
    skin.joints = kept.iter().map(|&joint| skin.joints[joint]).collect();
    skin.inverse_binds = kept
        .iter()
        .map(|&joint| skin.inverse_binds[joint])
        .collect();
    for &mesh in meshes {
        for (joints, weights) in wide[mesh].iter_mut().flatten() {
            for (joint, &weight) in joints.iter_mut().zip(weights.iter()) {
                if weight > 0 {
                    *joint = renumbered[*joint as usize];
                }
            }
        }
    }
    Ok(())
}

/// A mesh's vertices' joints and weights as the GPU stores them, a byte a joint, or `None` if
/// one follows a joint a byte can't name, as a mesh no skin binds may.
fn narrowed(skin: &[WideSkinVertex]) -> Option<Vec<SkinVertex>> {
    let vertex = |(joints, weights): &WideSkinVertex| {
        let mut vertex = [0; 8];
        for i in 0..4 {
            vertex[i] = u8::try_from(joints[i]).ok()?;
            vertex[4 + i] = weights[i];
        }
        Some(vertex)
    };
    skin.iter().map(vertex).collect()
}

/// The `joints` a vertex follows and how far it follows each, its `weights`: the weights as
/// parts of 255 that add up to it, as the GPU stores them, so a vertex is moved by all of its
/// joints together and no more. A joint that weighs nothing is the first, which any skin has.
fn skin_vertex(joints: [u16; 4], weights: [f32; 4]) -> Result<WideSkinVertex, String> {
    let weights = weights.map(|weight| if weight > 0.0 { weight } else { 0.0 });
    let total: f32 = weights.iter().sum();
    if !(total > 0.0 && total.is_finite()) {
        return Err("it has a vertex that follows no joint".to_owned());
    }
    let parts = weights.map(|weight| weight / total * 255.0);
    let mut bytes = parts.map(|part| part as u8);
    // What rounding down left over goes to those that lost most by it.
    let mut lost: [f32; 4] = std::array::from_fn(|i| parts[i] - f32::from(bytes[i]));
    let given: u32 = bytes.iter().map(|&byte| u32::from(byte)).sum();
    for _ in given..255 {
        let most = (0..4)
            .max_by(|&a, &b| lost[a].total_cmp(&lost[b]))
            .expect("four");
        bytes[most] = bytes[most].saturating_add(1);
        lost[most] -= 1.0;
    }
    let joints = std::array::from_fn(|i| if bytes[i] > 0 { joints[i] } else { 0 });
    Ok((joints, bytes))
}

/// Checks the accessors of `primitive` that [`mesh_data`] reads, with texture coordinates `set`,
/// can be read from `buffers`: the `gltf` crate panics, rather than failing, on an accessor of a
/// type it doesn't expect, that's empty, or whose items overlap.
fn check_accessors(
    primitive: &::gltf::Primitive,
    set: u32,
    buffers: &[Vec<u8>],
) -> Result<(), String> {
    use DataType::{F32, U8, U16, U32};
    use Dimensions::{Scalar, Vec2, Vec3, Vec4};
    let accessors: [(_, _, &[_]); 7] = [
        (
            primitive.get(&Semantic::Positions),
            "positions",
            &[(F32, Vec3)],
        ),
        (primitive.get(&Semantic::Normals), "normals", &[(F32, Vec3)]),
        (
            primitive.get(&Semantic::TexCoords(set)),
            "texture coordinates",
            &[(F32, Vec2), (U8, Vec2), (U16, Vec2)],
        ),
        (
            primitive.get(&Semantic::Colors(0)),
            "colors",
            &[
                (F32, Vec3),
                (U8, Vec3),
                (U16, Vec3),
                (F32, Vec4),
                (U8, Vec4),
                (U16, Vec4),
            ],
        ),
        (
            primitive.indices(),
            "indices",
            &[(U8, Scalar), (U16, Scalar), (U32, Scalar)],
        ),
        (
            primitive.get(&Semantic::Joints(0)),
            "joints",
            &[(U8, Vec4), (U16, Vec4)],
        ),
        (
            primitive.get(&Semantic::Weights(0)),
            "weights",
            &[(F32, Vec4), (U8, Vec4), (U16, Vec4)],
        ),
    ];
    for (accessor, what, kinds) in accessors {
        if let Some(accessor) = accessor {
            check_accessor(&accessor, what, kinds, buffers)?;
        }
    }
    Ok(())
}

/// How many items an accessor may have that no buffer view stores, which are zeros but for those
/// it changes sparsely.
const MAX_UNSTORED: usize = 1 << 20;

/// Checks `accessor`, the `what` of something, is of one of `kinds` and can be read from
/// `buffers`: the `gltf` crate panics, rather than failing, on one of a type it doesn't expect,
/// that's empty, or whose items overlap, and makes room for as many items as one without a
/// buffer view says it has.
fn check_accessor(
    accessor: &::gltf::Accessor,
    what: &str,
    kinds: &[(DataType, Dimensions)],
    buffers: &[Vec<u8>],
) -> Result<(), String> {
    let kind = (accessor.data_type(), accessor.dimensions());
    if !kinds.contains(&kind) {
        return Err(format!(
            "its {what} are {:?} of {:?}, which they can't be",
            kind.1, kind.0
        ));
    }
    let count = accessor.count();
    let size = accessor.size();
    if count == 0 {
        return Err(format!("its {what} are empty"));
    }
    if let Some(view) = accessor.view() {
        check_items(&view, accessor.offset(), count, size, buffers)
            .map_err(|err| format!("its {what}: {err}"))?;
    } else if count > MAX_UNSTORED {
        // What a buffer stores is no more than the file holds, but these are zeros a file makes
        // by naming a number, which reading them would make room for.
        return Err(format!(
            "its {what} are {count} that no buffer stores, more than the {MAX_UNSTORED} the \
             engine reads"
        ));
    }
    if let Some(sparse) = accessor.sparse() {
        let changed = sparse.count();
        if !(1..=count).contains(&changed) {
            return Err(format!(
                "its {what} change {changed} of their {count} sparsely"
            ));
        }
        let indices = sparse.indices();
        let index_size = indices.index_type().size();
        check_items(
            &indices.view(),
            indices.offset(),
            changed,
            index_size,
            buffers,
        )
        .map_err(|err| format!("its {what}' sparse indices: {err}"))?;
        let values = sparse.values();
        check_items(&values.view(), values.offset(), changed, size, buffers)
            .map_err(|err| format!("its {what}' sparse values: {err}"))?;
    }
    Ok(())
}

/// Checks `count` items, at least 1, each `size` bytes, from `offset` in `view` are inside it
/// without overlapping, and `view` is inside its buffer, of `buffers`.
fn check_items(
    view: &buffer::View,
    offset: usize,
    count: usize,
    size: usize,
    buffers: &[Vec<u8>],
) -> Result<(), String> {
    let stride = view.stride().unwrap_or(size);
    if stride < size {
        return Err(format!("its items are {size} bytes, but {stride} apart"));
    }
    let end = (count - 1)
        .checked_mul(stride)
        .and_then(|end| end.checked_add(size))
        .and_then(|end| end.checked_add(offset));
    if end.is_none_or(|end| end > view.length()) {
        return Err(format!(
            "they run past the end of buffer view {}",
            view.index()
        ));
    }
    let view_end = view.offset().checked_add(view.length());
    let buffer = buffers.get(view.buffer().index()).map_or(0, Vec::len);
    if view_end.is_none_or(|end| end > buffer) {
        return Err(format!(
            "buffer view {} runs past the end of its buffer",
            view.index()
        ));
    }
    Ok(())
}

/// `uv` moved as `KHR_texture_transform` moves it: scaled, turned `rotation` radians, then
/// moved by `offset`, as its specification's matrix `translation * rotation * scale` does.
fn transform_uv(uv: [f32; 2], offset: [f32; 2], rotation: f32, scale: [f32; 2]) -> [f32; 2] {
    let [x, y] = [uv[0] * scale[0], uv[1] * scale[1]];
    let (sin, cos) = rotation.sin_cos();
    [cos * x - sin * y + offset[0], sin * x + cos * y + offset[1]]
}

/// Three of `indices` for each triangle `mode` makes of them, each turning as the first does.
fn triangles(mode: Mode, indices: &[u32]) -> Result<Vec<u32>, String> {
    let corners = |i: usize| indices[i];
    Ok(match mode {
        Mode::Triangles => indices[..indices.len() / 3 * 3].to_vec(),
        // Every other triangle of a strip turns the other way round its corners.
        Mode::TriangleStrip => (0..indices.len().saturating_sub(2))
            .flat_map(|i| {
                if i % 2 == 0 {
                    [corners(i), corners(i + 1), corners(i + 2)]
                } else {
                    [corners(i), corners(i + 2), corners(i + 1)]
                }
            })
            .collect(),
        Mode::TriangleFan => (1..indices.len().saturating_sub(1))
            .flat_map(|i| [corners(0), corners(i), corners(i + 1)])
            .collect(),
        Mode::Points => return Err("it's points, not triangles".to_owned()),
        Mode::Lines | Mode::LineLoop | Mode::LineStrip => {
            return Err("it's lines, not triangles".to_owned());
        }
    })
}

/// The transform of a node's matrix, whose columns are its axes and its translation.
fn affine(m: [[f32; 4]; 4]) -> Affine3 {
    let column = |i: usize| [m[i][0], m[i][1], m[i][2]];
    Affine3 {
        x_axis: column(0),
        y_axis: column(1),
        z_axis: column(2),
        translation: column(3),
    }
}

/// How an error names something of a file: by its name, if it has one, and its index.
fn named(what: &str, index: usize, name: Option<&str>) -> String {
    match name {
        Some(name) => format!("{what} {index}, `{name}`"),
        None => format!("{what} {index}"),
    }
}

/// The data a URI in a file names: in itself, base64 after `data:`, or in a file in `folder`,
/// whose path it adds to `files`.
fn load_uri(uri: &str, folder: &Path, files: &mut Vec<PathBuf>) -> Result<Vec<u8>, String> {
    if let Some(data) = uri.strip_prefix("data:") {
        let (kind, payload) = data.split_once(',').ok_or("a data URI holds no data")?;
        if !kind.ends_with(";base64") {
            return Err("a data URI's data isn't base64".to_owned());
        }
        return base64(payload).ok_or_else(|| "a data URI's base64 is broken".to_owned());
    }
    if uri.contains("://") {
        return Err(format!("`{uri}` isn't a file beside the model"));
    }
    // Decoded first, so an escaped `..` or drive is seen for what it is.
    let path = crate::files::inside(folder, percent_decoded(uri)?)
        .map_err(|err| format!("`{uri}`: {err}"))?;
    let data = crate::files::read(&path).map_err(|err| format!("{}: {err}", path.display()));
    if !files.contains(&path) {
        files.push(path);
    }
    data
}

/// The bytes `text` encodes in base64, or `None` if it isn't base64.
fn base64(text: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::with_capacity(text.len() / 4 * 3);
    let [mut bits, mut held] = [0u32, 0u32];
    for c in text.bytes() {
        let value = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            _ => return None,
        };
        bits = bits << 6 | u32::from(value);
        held += 6;
        if held >= 8 {
            held -= 8;
            bytes.push((bits >> held) as u8);
            bits &= (1 << held) - 1;
        }
    }
    Some(bytes)
}

/// `uri` with its `%` escapes decoded, as a path.
fn percent_decoded(uri: &str) -> Result<String, String> {
    let mut bytes = Vec::with_capacity(uri.len());
    let mut rest = uri.as_bytes();
    while let Some((&c, after)) = rest.split_first() {
        if c == b'%' {
            let byte = after
                .get(..2)
                .and_then(|hex| std::str::from_utf8(hex).ok())
                .and_then(|hex| u8::from_str_radix(hex, 16).ok())
                .ok_or_else(|| format!("`{uri}` has a broken escape"))?;
            bytes.push(byte);
            rest = &after[2..];
        } else {
            bytes.push(c);
            rest = after;
        }
    }
    String::from_utf8(bytes).map_err(|_| format!("`{uri}` isn't UTF-8"))
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;
    use crate::save::TemporaryFolder;

    fn encode_base64(bytes: &[u8]) -> String {
        const DIGITS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut text = String::new();
        for chunk in bytes.chunks(3) {
            let bits = chunk
                .iter()
                .enumerate()
                .fold(0u32, |bits, (i, &b)| bits | u32::from(b) << (16 - 8 * i));
            for i in 0..4 {
                if i <= chunk.len() {
                    text.push(DIGITS[(bits >> (18 - 6 * i) & 63) as usize] as char);
                } else {
                    text.push('=');
                }
            }
        }
        text
    }

    /// A buffer of little-endian floats and then `u16` indices, and its accessors' JSON.
    struct Buffer {
        bytes: Vec<u8>,
        views: Vec<String>,
        accessors: Vec<String>,
    }

    impl Buffer {
        fn new() -> Self {
            Self {
                bytes: Vec::new(),
                views: Vec::new(),
                accessors: Vec::new(),
            }
        }

        /// Adds an accessor of floats, `width` to each element, such as 3 for `VEC3`.
        fn floats(&mut self, values: &[f32], kind: &str, width: usize) -> usize {
            let offset = self.bytes.len();
            for value in values {
                self.bytes.extend(value.to_le_bytes());
            }
            let count = values.len() / width;
            let bounds = if kind == "VEC3" {
                let axis = |i: usize, pick: fn(f32, f32) -> f32| {
                    values.chunks(3).map(|v| v[i]).reduce(pick).unwrap()
                };
                format!(
                    r#","min":[{},{},{}],"max":[{},{},{}]"#,
                    axis(0, f32::min),
                    axis(1, f32::min),
                    axis(2, f32::min),
                    axis(0, f32::max),
                    axis(1, f32::max),
                    axis(2, f32::max)
                )
            } else {
                String::new()
            };
            self.add(
                offset,
                format!(r#""componentType":5126,"count":{count},"type":"{kind}"{bounds}"#),
            )
        }

        fn indices(&mut self, indices: &[u16]) -> usize {
            let offset = self.bytes.len();
            for index in indices {
                self.bytes.extend(index.to_le_bytes());
            }
            while !self.bytes.len().is_multiple_of(4) {
                self.bytes.push(0);
            }
            let count = indices.len();
            self.add(
                offset,
                format!(r#""componentType":5123,"count":{count},"type":"SCALAR""#),
            )
        }

        /// Adds an accessor of bytes, four to each element, as a vertex's joints are.
        fn bytes(&mut self, values: &[u8]) -> usize {
            let offset = self.bytes.len();
            self.bytes.extend(values);
            while !self.bytes.len().is_multiple_of(4) {
                self.bytes.push(0);
            }
            let count = values.len() / 4;
            self.add(
                offset,
                format!(r#""componentType":5121,"count":{count},"type":"VEC4""#),
            )
        }

        /// Adds an accessor of 16-bit numbers, four to each element, as a vertex's joints may be.
        fn shorts(&mut self, values: &[u16]) -> usize {
            let offset = self.bytes.len();
            for value in values {
                self.bytes.extend(value.to_le_bytes());
            }
            let count = values.len() / 4;
            self.add(
                offset,
                format!(r#""componentType":5123,"count":{count},"type":"VEC4""#),
            )
        }

        fn add(&mut self, offset: usize, accessor: String) -> usize {
            let length = self.bytes.len() - offset;
            self.views.push(format!(
                r#"{{"buffer":0,"byteOffset":{offset},"byteLength":{length}}}"#
            ));
            let view = self.views.len() - 1;
            self.accessors
                .push(format!(r#"{{"bufferView":{view},{accessor}}}"#));
            self.accessors.len() - 1
        }

        /// The file's JSON, its buffer in a data URI, with `rest` among the top-level fields.
        fn gltf(&self, rest: &str) -> String {
            format!(
                r#"{{"asset":{{"version":"2.0"}},"buffers":[{{"byteLength":{},"uri":"data:application/octet-stream;base64,{}"}}],"bufferViews":[{}],"accessors":[{}],{rest}}}"#,
                self.bytes.len(),
                encode_base64(&self.bytes),
                self.views.join(","),
                self.accessors.join(","),
            )
        }
    }

    /// A triangle facing `+z`: its positions' accessor and its indices'.
    fn triangle(buffer: &mut Buffer) -> (usize, usize) {
        let positions = buffer.floats(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0], "VEC3", 3);
        (positions, buffer.indices(&[0, 1, 2]))
    }

    fn read_str(json: &str) -> Result<ModelData, String> {
        read(json.as_bytes(), Path::new("."))
    }

    fn png(image: &RgbaImage) -> Vec<u8> {
        let mut bytes = Cursor::new(Vec::new());
        image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        bytes.into_inner()
    }

    #[test]
    fn nodes_place_their_meshes_and_share_them() {
        let mut buffer = Buffer::new();
        let (positions, indices) = triangle(&mut buffer);
        let json = buffer.gltf(&format!(
            r#""meshes":[{{"name":"tri","primitives":[{{"attributes":{{"POSITION":{positions}}},"indices":{indices}}}]}}],
            "nodes":[
                {{"translation":[10,0,0],"children":[1]}},
                {{"mesh":0,"scale":[2,2,2]}},
                {{"mesh":0,"translation":[0,5,0]}},
                {{"mesh":0,"translation":[0,0,99]}}
            ],
            "scenes":[{{"nodes":[0,2]}}],"scene":0"#
        ));
        let model = read_str(&json).unwrap();
        // The node no scene places isn't part of it.
        assert_eq!(model.parts.len(), 2);
        assert_eq!(model.meshes.len(), 1, "both place the same mesh");
        let child = &model.parts[0];
        assert_eq!(child.transform.apply([1.0, 0.0, 0.0]), [12.0, 0.0, 0.0]);
        assert_eq!(model.parts[1].transform.translation, [0.0, 5.0, 0.0]);
        assert!(
            model
                .parts
                .iter()
                .all(|part| part.mesh == 0 && part.texture.is_none() && !part.double_sided)
        );
        assert!(model.files.is_empty(), "its buffer is in the file itself");
        let mesh = &model.meshes[0];
        assert_eq!(mesh.indices, [0, 1, 2]);
        // Without normals, its corners face as the triangle does.
        assert!(mesh.vertices.iter().all(|v| v.normal == [0.0, 0.0, 1.0]));
        assert!(mesh.vertices.iter().all(|v| v.color.to_rgba8() == [255; 4]));
    }

    #[test]
    fn triangles_are_read_where_nodes_place_them_without_their_textures() {
        let mut buffer = Buffer::new();
        let (positions, indices) = triangle(&mut buffer);
        // One mesh placed twice, the second time twice the size and moved, and showing an image
        // that isn't there to read.
        let json = buffer.gltf(&format!(
            r#""images":[{{"uri":"gone.png"}}],"textures":[{{"source":0}}],
            "materials":[{{"pbrMetallicRoughness":{{"baseColorTexture":{{"index":0}}}}}}],
            "meshes":[{{"primitives":[{{"attributes":{{"POSITION":{positions}}},"indices":{indices},"material":0}}]}}],
            "nodes":[{{"mesh":0}},{{"mesh":0,"scale":[2,2,2],"translation":[10,0,0]}}]"#
        ));
        assert!(read_str(&json).is_err(), "drawing it needs the image");
        let triangles = read_triangles(json.as_bytes(), Path::new(".")).unwrap();
        assert_eq!(
            triangles,
            [
                [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
                [[10.0, 0.0, 0.0], [12.0, 0.0, 0.0], [10.0, 2.0, 0.0]],
            ]
        );
        assert!(read_triangles(b"not a model", Path::new(".")).is_err());
    }

    #[test]
    fn without_a_scene_every_top_node_is_placed() {
        let mut buffer = Buffer::new();
        let (positions, indices) = triangle(&mut buffer);
        let json = buffer.gltf(&format!(
            r#""meshes":[{{"primitives":[{{"attributes":{{"POSITION":{positions}}},"indices":{indices}}}]}}],
            "nodes":[{{"mesh":0,"children":[1]}},{{"mesh":0}},{{"mesh":0}}]"#
        ));
        assert_eq!(read_str(&json).unwrap().parts.len(), 3);
    }

    #[test]
    fn colors_are_made_srgb_and_a_materials_is_kept_apart_from_them() {
        let mut buffer = Buffer::new();
        let (positions, indices) = triangle(&mut buffer);
        let normals = buffer.floats(&[0.0, 0.0, 1.0].repeat(3), "VEC3", 3);
        let colors = buffer.floats(
            &[
                1.0, 1.0, 1.0, 1.0, 0.214, 0.0, 0.0, 0.5, 0.0, 0.0, 1.0, 0.25,
            ],
            "VEC4",
            4,
        );
        let primitive = |material: usize| {
            format!(
                r#"{{"attributes":{{"POSITION":{positions},"NORMAL":{normals},"COLOR_0":{colors}}},"indices":{indices},"material":{material}}}"#
            )
        };
        let json = buffer.gltf(&format!(
            r#""materials":[
                {{"pbrMetallicRoughness":{{"baseColorFactor":[1,0.214,1,0.5]}}}},
                {{"alphaMode":"MASK","pbrMetallicRoughness":{{"baseColorFactor":[0.5,1,1,0.75]}}}},
                {{"alphaMode":"MASK"}}
            ],
            "meshes":[{{"primitives":[{},{},{}]}}],
            "nodes":[{{"mesh":0}}]"#,
            primitive(0),
            primitive(1),
            primitive(2)
        ));
        let model = read_str(&json).unwrap();
        let near = |a: f32, b: f32| (a - b).abs() < 0.01;
        // Opaque: the vertices' colors as the file has them, halfway in linear light about 0.5
        // in sRGB, and their alpha ignored. The material's color isn't in them.
        let [white, red, blue] = [0, 1, 2].map(|i| model.meshes[0].vertices[i].color);
        assert_eq!(white.to_rgba8(), [255; 4]);
        assert!(near(red.r, 0.5) && red.g == 0.0 && red.a == 1.0, "{red:?}");
        assert!(near(blue.b, 1.0) && blue.a == 1.0, "{blue:?}");
        // It's the part's, linear as the file has it, with its alpha ignored as theirs is.
        assert_eq!(model.parts[0].color, [1.0, 0.214, 1.0, 1.0]);
        // Masked, both alphas stay, each where it was.
        let masked = &model.meshes[1].vertices;
        assert!(near(masked[1].color.a, 0.5) && near(masked[2].color.a, 0.25));
        assert!(masked.iter().all(|v| v.normal == [0.0, 0.0, 1.0]));
        assert_eq!(model.parts[1].color, [0.5, 1.0, 1.0, 0.75]);
        // A material that says no color is white, and its part shows its vertices' own.
        assert_eq!(model.parts[2].color, [1.0; 4]);
        assert_eq!(model.meshes[2], model.meshes[1]);
    }

    #[test]
    fn nodes_and_materials_keep_their_names() {
        let mut buffer = Buffer::new();
        let (positions, indices) = triangle(&mut buffer);
        let primitive = |material: &str| {
            format!(r#"{{"attributes":{{"POSITION":{positions}}},"indices":{indices}{material}}}"#)
        };
        // A house: its walls, with a roof of two materials and a vent on it, which holds no
        // mesh, a nameless node between them, and two nodes of one name.
        let json = buffer.gltf(&format!(
            r#""materials":[{{"name":"thatch"}},{{}},{{"name":"plaster"}}],
            "meshes":[
                {{"name":"roof mesh","primitives":[{},{}]}},
                {{"primitives":[{},{}]}}
            ],
            "nodes":[
                {{"name":"Walls","mesh":1,"translation":[1,0,0],"children":[1,4]}},
                {{"translation":[0,3,0],"children":[2]}},
                {{"name":"Roof","mesh":0,"children":[3]}},
                {{"name":"Vent","translation":[0,1,0.5]}},
                {{"name":"Post","translation":[0,0,2]}},
                {{"name":"Post","translation":[0,0,9]}},
                {{"name":"Elsewhere"}}
            ],
            "scenes":[{{"nodes":[0,5]}}],"scene":0"#,
            primitive(r#","material":0"#),
            primitive(r#","material":1"#),
            primitive(r#","material":2"#),
            primitive(""),
        ));
        let model = read_str(&json).unwrap();
        // Each part has its node's name and its material's, where they have one.
        let named: Vec<_> = model
            .parts
            .iter()
            .map(|part| (part.node.as_deref(), part.material.as_deref()))
            .collect();
        assert_eq!(
            named,
            [
                (Some("Walls"), Some("plaster")),
                (Some("Walls"), None),
                (Some("Roof"), Some("thatch")),
                (Some("Roof"), None),
            ]
        );
        // Every named node the scene reaches, parents first, each where the nodes above put it:
        // the vent among them, which places nothing.
        let nodes: Vec<_> = model
            .nodes
            .iter()
            .map(|(name, at)| (name.as_str(), at.translation))
            .collect();
        assert_eq!(
            nodes,
            [
                ("Walls", [1.0, 0.0, 0.0]),
                ("Roof", [1.0, 3.0, 0.0]),
                ("Vent", [1.0, 4.0, 0.5]),
                ("Post", [1.0, 0.0, 2.0]),
                ("Post", [0.0, 0.0, 9.0]),
            ]
        );
    }

    /// A matrix that moves by `by`, as a file stores it: its columns one after another.
    fn moved(by: [f32; 3]) -> [f32; 16] {
        let [x, y, z] = by;
        [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, x, y, z, 1.0,
        ]
    }

    /// A sleeve on an arm of two joints, one above the other: a triangle whose corners follow
    /// the upper joint, the lower, and both, and the file's nodes, with `rest` among its
    /// top-level fields. The sleeve is placed twice, the second time by a node with no skin.
    fn sleeve(followed: &[u8], weights: &[f32], rest: &str) -> String {
        // The lower joint is half a turn round at rest, and bound as though it weren't: its
        // joints differ at rest, so the sleeve is read as the file has it.
        let turned = r#","rotation":[0,0,2,0]"#;
        sleeve_bound(followed, weights, [0.0, 0.0, 0.0], turned, rest)
    }

    /// The same, its skin binding it from `from` away from where the file stores it, and
    /// `lower` among the lower joint's fields.
    fn sleeve_bound(
        followed: &[u8],
        weights: &[f32],
        from: [f32; 3],
        lower: &str,
        rest: &str,
    ) -> String {
        let mut buffer = Buffer::new();
        let (positions, indices) = triangle(&mut buffer);
        let joints = buffer.bytes(followed);
        let weights = buffer.floats(weights, "VEC4", 4);
        let [x, y, z] = from;
        let binds = [moved([x, y - 1.0, z]), moved([x, y - 2.0, z])].concat();
        let binds = buffer.floats(&binds, "MAT4", 16);
        buffer.gltf(&format!(
            r#""meshes":[{{"primitives":[{{"attributes":{{"POSITION":{positions},"JOINTS_0":{joints},"WEIGHTS_0":{weights}}},"indices":{indices}}}]}}],
            "skins":[{{"joints":[1,2],"inverseBindMatrices":{binds}}}],
            "nodes":[
                {{"name":"Rig","children":[1,3]}},
                {{"name":"upper","translation":[0,1,0],"children":[2]}},
                {{"name":"lower","translation":[0,1,0]{lower}}},
                {{"name":"Sleeve","mesh":0,"skin":0}},
                {{"mesh":0,"translation":[5,0,0]}},
                {{"name":"Elsewhere"}}
            ],
            "scenes":[{{"nodes":[0,4]}}],"scene":0{rest}"#
        ))
    }

    const FOLLOWED: [u8; 12] = [0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0];
    const WEIGHTS: [f32; 12] = [1.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 0.25, 0.75, 0.0, 0.0];

    /// A triangle facing `+z` whose normals lean halfway up, skinned to a joint a clip stretches
    /// three times along `z`, is lit as the triangle drawn stretched so is: its normals lean
    /// further up, as the surface they're square to does, not further out.
    #[test]
    fn a_joint_stretched_unevenly_turns_normals_as_a_stretched_mesh_does() {
        use crate::{
            graphics::{Camera3d, Color, Lighting, MeshData, MeshVertex, View3d},
            headless::Headless,
            math::Rect,
        };
        let corners = [[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [0.0, 1.0, 0.0]];
        let half = std::f32::consts::FRAC_1_SQRT_2;
        let normal = [0.0, half, half];
        let mut buffer = Buffer::new();
        let positions = buffer.floats(corners.as_flattened(), "VEC3", 3);
        let normals = buffer.floats(&[normal; 3].concat(), "VEC3", 3);
        let indices = buffer.indices(&[0, 1, 2]);
        let joints = buffer.bytes(&[0; 12]);
        let weights = buffer.floats(&[1.0, 0.0, 0.0, 0.0].repeat(3), "VEC4", 4);
        let binds = buffer.floats(&moved([0.0; 3]), "MAT4", 16);
        let times = buffer.floats(&[0.0], "SCALAR", 1);
        let stretch = buffer.floats(&[1.0, 1.0, 3.0], "VEC3", 3);
        let json = buffer.gltf(&format!(
            r#""meshes":[{{"primitives":[{{"attributes":{{"POSITION":{positions},"NORMAL":{normals},"JOINTS_0":{joints},"WEIGHTS_0":{weights}}},"indices":{indices}}}]}}],
            "skins":[{{"joints":[1],"inverseBindMatrices":{binds}}}],
            "nodes":[{{"name":"Pane","mesh":0,"skin":0}},{{"name":"joint"}}],
            "scenes":[{{"nodes":[0,1]}}],"scene":0,
            "animations":[{{"name":"Stretch","samplers":[{{"input":{times},"output":{stretch}}}],
                "channels":[{{"sampler":0,"target":{{"node":1,"path":"scale"}}}}]}}]"#
        ));
        let folder = TemporaryFolder::new();
        std::fs::create_dir_all(folder.path()).unwrap();
        let path = folder.path().join("pane.gltf");
        std::fs::write(&path, json).unwrap();
        let mut headless = Headless::new().expect("a GPU adapter is available");
        let ctx = headless.context();
        let model = ctx.load_model(&path).unwrap();
        let vertices = corners.map(|corner| MeshVertex::new(corner, normal, [0.0; 2]));
        let mesh = MeshData {
            vertices: vertices.to_vec(),
            indices: vec![0, 1, 2],
        };
        let plain = ctx.create_mesh(&mesh).unwrap();
        let mut pose = model.skeleton().unwrap().rest();
        pose.sample(model.clip("Stretch").unwrap(), 0.0);
        let stretched = Affine3::from_scale([1.0, 1.0, 3.0]);

        // Lit from straight above, seen from the front.
        let mut render = |posed: bool| {
            headless
                .render(32, 32, |canvas| {
                    let camera = Camera3d::orthographic([0.0, 0.0, 5.0], [0.0; 3], 2.0);
                    let view = View3d {
                        lighting: Lighting {
                            direction: [0.0, -1.0, 0.0],
                            color: Color::WHITE,
                            ambient: Color::BLACK,
                            shadows: None,
                            highlights: None,
                        },
                        ..View3d::new(camera, Rect::new(0.0, 0.0, 32.0, 32.0))
                    };
                    let mut world = canvas.begin_3d(view);
                    if posed {
                        world.draw_model_posed(&model, &pose, Affine3::IDENTITY, Color::WHITE);
                    } else {
                        world.draw_mesh(&plain, stretched, None, Color::WHITE);
                    }
                })
                .unwrap()
        };
        let [bent, drawn] = [true, false].map(&mut render);
        // Its middle is lit by the up of its normals, 0.95 of the way: not 0.32.
        let [r, ..] = drawn.pixel(16, 16);
        assert!(r > 240, "{r}");
        let compared = bent.compare(&drawn, 2);
        assert!(compared.differs_by_at_most(0), "{compared:?}");
    }

    #[test]
    fn a_models_joints_are_those_named() {
        // The upper joint unnamed, which no other skeleton could name, so a garment's check that
        // its wearer has the joints it needs passes over it, rather than asking for "".
        let json = sleeve(&FOLLOWED, &WEIGHTS, "").replace(r#""name":"upper","#, "");
        let folder = TemporaryFolder::new();
        std::fs::create_dir_all(folder.path()).unwrap();
        let path = folder.path().join("sleeve.gltf");
        std::fs::write(&path, json).unwrap();
        let mut headless = crate::headless::Headless::new().expect("a GPU adapter is available");
        let model = headless.context().load_model(&path).unwrap();
        assert_eq!(model.joints(), ["lower"]);
    }

    #[test]
    fn skins_are_read_with_the_nodes_they_follow_and_each_vertexs_joints() {
        let model = read_str(&sleeve(&FOLLOWED, &WEIGHTS, "")).unwrap();
        // Every node the scene reaches, named or not, parents first.
        let names: Vec<_> = (model.skeleton.iter())
            .map(|node| node.name.as_deref())
            .collect();
        assert_eq!(
            names,
            [
                Some("Rig"),
                Some("upper"),
                Some("lower"),
                Some("Sleeve"),
                None
            ]
        );
        let parents: Vec<_> = model.skeleton.iter().map(|node| node.parent).collect();
        assert_eq!(parents, [None, Some(0), Some(1), Some(0), None]);
        assert_eq!(model.skeleton[1].rest.translation, [0.0, 1.0, 0.0]);
        assert_eq!(
            model.skeleton[1].rest,
            NodePose {
                translation: [0.0, 1.0, 0.0],
                ..NodePose::IDENTITY
            }
        );
        // A turn that isn't of length 1 is made so.
        assert_eq!(model.skeleton[2].rest.rotation, [0.0, 0.0, 1.0, 0.0]);

        // Its joints are places among those nodes, each with what binds it.
        assert_eq!(model.skins.len(), 1);
        assert_eq!(model.skins[0].joints, [1, 2]);
        let binds = &model.skins[0].inverse_binds;
        assert_eq!(binds[0].apply([0.0, 1.0, 0.0]), [0.0; 3]);
        assert_eq!(binds[1].apply([0.0, 2.0, 0.0]), [0.0; 3]);

        // The sleeve its node gives a skin is bound by it; the copy a node with none places
        // is placed whole, though its mesh has joints.
        let [sleeve, copy] = &model.parts[..] else {
            panic!("{} parts", model.parts.len());
        };
        assert_eq!((sleeve.skin, sleeve.placed_by), (Some(0), 3));
        assert_eq!((copy.skin, copy.placed_by), (None, 4));
        assert_eq!(sleeve.mesh, copy.mesh);
        // Weights are parts of 255 that add up to it, whatever they added up to, and what
        // rounding left over goes to the one that lost most.
        assert_eq!(
            model.mesh_skins[0].as_deref().unwrap(),
            [
                [0, 0, 0, 0, 255, 0, 0, 0],
                [1, 0, 0, 0, 255, 0, 0, 0],
                [0, 1, 0, 0, 64, 191, 0, 0],
            ]
        );
        // A mesh with no joints has none, and a file with no skin has no skins.
        let mut buffer = Buffer::new();
        let (positions, indices) = triangle(&mut buffer);
        let plain = read_str(&buffer.gltf(&format!(
            r#""meshes":[{{"primitives":[{{"attributes":{{"POSITION":{positions}}},"indices":{indices}}}]}}],
            "nodes":[{{"mesh":0}}]"#
        )))
        .unwrap();
        assert_eq!(plain.mesh_skins, [None]);
        assert!(plain.skins.is_empty() && plain.clips.is_empty());
        assert_eq!(plain.parts[0].skin, None);
        assert_eq!(plain.skeleton.len(), 1, "a file's nodes are kept whatever");
    }

    #[test]
    fn a_skinned_mesh_is_read_where_its_joints_have_it_at_rest() {
        // Bound from three to the left of where the file stores it: at rest, every joint
        // puts it there.
        let json = sleeve_bound(&FOLLOWED, &WEIGHTS, [-3.0, 0.0, 0.0], "", "");
        let model = read_str(&json).unwrap();
        let corners: Vec<_> = model.meshes[0]
            .vertices
            .iter()
            .map(|v| v.position)
            .collect();
        assert_eq!(
            corners,
            [[-3.0, 0.0, 0.0], [-2.0, 0.0, 0.0], [-3.0, 1.0, 0.0]]
        );
        assert!(
            model.meshes[0]
                .vertices
                .iter()
                .all(|v| v.normal == [0.0, 0.0, 1.0])
        );
        // Its skin is bound from there, so its joints at rest leave it where it is.
        let skin = &model.skins[0];
        let placed = rest_placed(&model.skeleton);
        for (joint, bind) in skin.joints.iter().zip(&skin.inverse_binds) {
            let at_rest = placed[*joint as usize] * *bind;
            assert_eq!(at_rest.apply([-3.0, 1.0, 0.0]), [-3.0, 1.0, 0.0]);
        }
        // Its joints place it, not its node; and the node with no skin that places the same
        // mesh shows it where it did.
        let [bound, copy] = &model.parts[..] else {
            panic!("{} parts", model.parts.len());
        };
        assert_eq!(bound.transform, Affine3::IDENTITY);
        assert_eq!(copy.transform.apply(corners[1]), [6.0, 0.0, 0.0]);
        // The copy says what moved it back, so a pose, placing it by its node, does too.
        assert_eq!(bound.moved_back, None);
        let back = copy.moved_back.expect("it was moved back");
        assert_eq!(back.apply(corners[1]), [1.0, 0.0, 0.0]);
        // Its triangles are read in the same places.
        let triangles = read_triangles(json.as_bytes(), Path::new(".")).unwrap();
        assert_eq!(triangles[0], [corners[0], corners[1], corners[2]]);
        assert_eq!(triangles[1][1], [6.0, 0.0, 0.0]);

        // Bound from where the file stores it, it's left there, by its joints all the same.
        let model = read_str(&sleeve_bound(&FOLLOWED, &WEIGHTS, [0.0; 3], "", "")).unwrap();
        assert_eq!(model.meshes[0].vertices[1].position, [1.0, 0.0, 0.0]);
        assert_eq!(model.parts[0].transform, Affine3::IDENTITY);
        assert_eq!(model.parts[1].moved_back, None);
        // Joints that differ at rest leave it as the file has it, placed by its node.
        let model = read_str(&sleeve(&FOLLOWED, &WEIGHTS, "")).unwrap();
        assert_eq!(model.meshes[0].vertices[1].position, [1.0, 0.0, 0.0]);
        assert_eq!(
            model.skins[0].inverse_binds[1].apply([0.0, 2.0, 0.0]),
            [0.0; 3]
        );
    }

    #[test]
    fn joints_alike_at_rest_far_from_the_origin_are_alike() {
        // A rig thousands of units out, as one in centimetres may be, whose joints make the
        // same of its mesh but for a step of `f32` there.
        let placed = [[5000.0, 0.0, 0.0], [5000.0, 1.0, 0.0]].map(Affine3::from_translation);
        let far = -10_000.0_f32;
        let farther = f32::from_bits(far.to_bits() + 1);
        let mut skin = SkinData {
            joints: vec![0, 1],
            inverse_binds: vec![
                Affine3::from_translation([far, 0.0, 0.0]),
                Affine3::from_translation([farther, -1.0, 0.0]),
            ],
        };
        let moved = rest_move(&mut skin, &placed).expect("they're alike");
        assert_eq!(moved.translation, [-5000.0, 0.0, 0.0]);
    }

    #[test]
    fn a_skin_that_cant_bend_its_mesh_is_an_error_saying_so() {
        let error = |followed: &[u8], weights: &[f32], rest: &str| {
            read_str(&sleeve(followed, weights, rest)).unwrap_err()
        };
        // A corner that follows a joint the skin lacks, and one that follows none.
        let mut followed = FOLLOWED;
        followed[4] = 2;
        let err = error(&followed, &WEIGHTS, "");
        assert!(
            err.contains("follows joint 2 of skin 0, which has 2"),
            "{err}"
        );
        // One it weighs nothing by may name any joint.
        followed[5] = 200;
        followed[4] = 1;
        assert!(read_str(&sleeve(&followed, &WEIGHTS, "")).is_ok());
        let mut weights = WEIGHTS;
        weights[4] = 0.0;
        let err = error(&FOLLOWED, &weights, "");
        assert!(err.contains("a vertex that follows no joint"), "{err}");
        weights[4] = f32::NAN;
        let err = error(&FOLLOWED, &weights, "");
        assert!(err.contains("a vertex that follows no joint"), "{err}");

        // A joint the scene doesn't reach, a skin that names a node that isn't there, and
        // matrices for fewer joints than it has.
        let json = sleeve(&FOLLOWED, &WEIGHTS, "");
        let err = read_str(&json.replace(r#""joints":[1,2]"#, r#""joints":[1,5]"#)).unwrap_err();
        assert!(
            err.contains("skin 0: its joint node 5, `Elsewhere` isn't in the scene"),
            "{err}"
        );
        let err = read_str(&json.replace(r#""joints":[1,2]"#, r#""joints":[1,9]"#)).unwrap_err();
        assert!(err.contains("skin 0: it names a node"), "{err}");
        let err = read_str(&json.replace(r#""joints":[1,2]"#, r#""joints":[1,2,0]"#)).unwrap_err();
        assert!(err.contains("skin 0: it binds 2 of its 3 joints"), "{err}");
        // Its triangles are where its skin has them, so they're not read without it either.
        let broken = json.replace(r#""joints":[1,2]"#, r#""joints":[1,5]"#);
        assert!(read_triangles(broken.as_bytes(), Path::new(".")).is_err());
    }

    /// A body of `corners` corners, its vertices following the joints `followed`, four to a
    /// vertex, weighed by `weights`, of a skin of 300 joints, each a node, as a rig of many
    /// bones that move nothing may be.
    fn many_joints(corners: u16, followed: &[u16], weights: &[f32]) -> String {
        let mut buffer = Buffer::new();
        let spread: Vec<f32> = (0..corners)
            .flat_map(|i| [f32::from(i), f32::from(i % 2), 0.0])
            .collect();
        let positions = buffer.floats(&spread, "VEC3", 3);
        // Each corner in a triangle, which a file without normals reads only the corners of.
        let indices = buffer.indices(&(0..corners).collect::<Vec<_>>());
        let joints = buffer.shorts(followed);
        let weights = buffer.floats(weights, "VEC4", 4);
        let numbers = |range: std::ops::RangeInclusive<usize>| {
            range.map(|i| i.to_string()).collect::<Vec<_>>().join(",")
        };
        let bones = vec![r#"{"name":"bone"}"#; 300].join(",");
        buffer.gltf(&format!(
            r#""meshes":[{{"primitives":[{{"attributes":{{"POSITION":{positions},"JOINTS_0":{joints},"WEIGHTS_0":{weights}}},"indices":{indices}}}]}}],
            "skins":[{{"joints":[{}]}}],
            "nodes":[{{"name":"Rig","children":[{}]}},{bones},{{"name":"Body","mesh":0,"skin":0}}],
            "scenes":[{{"nodes":[0,301]}}],"scene":0"#,
            numbers(1..=300),
            numbers(1..=300),
        ))
    }

    #[test]
    fn a_skin_of_more_joints_than_a_vertex_can_name_keeps_those_its_vertices_follow() {
        // Joints 5, 150 and 299 of 300; one weighing nothing may name any.
        let followed = [5, 0, 0, 0, 299, 0, 0, 0, 5, 150, 280, 0];
        let weights = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.25, 0.75, 0.0, 0.0];
        let model = read_str(&many_joints(3, &followed, &weights)).unwrap();
        // The skin keeps those three, in its order, each a node one past its place in it.
        let skin = &model.skins[0];
        assert_eq!(skin.joints, [6, 151, 300]);
        assert_eq!(skin.inverse_binds.len(), 3);
        assert_eq!(model.parts[0].skin, Some(0));
        // And the vertices follow them as it now numbers them.
        assert_eq!(
            model.mesh_skins[0].as_deref().unwrap(),
            [
                [0, 0, 0, 0, 255, 0, 0, 0],
                [2, 0, 0, 0, 255, 0, 0, 0],
                [0, 1, 0, 0, 64, 191, 0, 0],
            ]
        );

        // Vertices that follow more than a vertex can name are an error saying so.
        let followed: Vec<u16> = (0..258).flat_map(|i| [i, 0, 0, 0]).collect();
        let weights: Vec<f32> = (0..258).flat_map(|_| [1.0, 0.0, 0.0, 0.0]).collect();
        let err = read_str(&many_joints(258, &followed, &weights)).unwrap_err();
        assert!(
            err.contains("skin 0: its vertices follow 258 of its joints, more than the 256"),
            "{err}"
        );
    }

    #[test]
    fn animations_are_read_as_tracks_of_the_nodes_they_move() {
        let mut buffer = Buffer::new();
        let times = buffer.floats(&[0.0, 0.5, 2.0], "SCALAR", 1);
        let slides = buffer.floats(&[0.0, 1.0, 0.0, 0.0, 3.0, 0.0, 4.0, 3.0, 0.0], "VEC3", 3);
        let turns = buffer.floats(
            &[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 3.0, 0.0, 0.0, 0.0, 0.0, 1.0],
            "VEC4",
            4,
        );
        let one = buffer.floats(&[0.0], "SCALAR", 1);
        let file = |interpolation: &str, times: [usize; 2]| {
            buffer.gltf(&format!(
                r#""nodes":[{{"name":"Rig","children":[1]}},{{"name":"upper"}},{{"name":"Elsewhere"}}],
                "scenes":[{{"nodes":[0]}}],"scene":0,
                "animations":[
                    {{"name":"Wave","samplers":[
                        {{"input":{},"output":{slides}}},
                        {{"input":{},"output":{turns},"interpolation":"{interpolation}"}},
                        {{"input":{},"output":{slides}}}
                    ],"channels":[
                        {{"sampler":0,"target":{{"node":1,"path":"translation"}}}},
                        {{"sampler":1,"target":{{"node":0,"path":"rotation"}}}},
                        {{"sampler":2,"target":{{"node":2,"path":"scale"}}}},
                        {{"sampler":0,"target":{{"node":0,"path":"scale"}}}}
                    ]}},
                    {{"samplers":[],"channels":[]}}
                ]"#,
                times[0], times[1], times[0],
            ))
        };
        let model = read_str(&file("STEP", [times, times])).unwrap();
        assert_eq!(model.skeleton.len(), 2);
        let [wave, unnamed] = &model.clips[..] else {
            panic!("{} clips", model.clips.len());
        };
        assert_eq!((wave.name.as_str(), unnamed.name.as_str()), ("Wave", ""));
        assert!(unnamed.tracks.is_empty());
        // The track of a node the scene doesn't reach is left out.
        let [slide, turn, grow] = &wave.tracks[..] else {
            panic!("{} tracks", wave.tracks.len());
        };
        assert_eq!(
            (slide.node, slide.path, slide.step),
            (1, TrackPath::Translation, false)
        );
        assert_eq!(slide.times, [0.0, 0.5, 2.0]);
        assert_eq!(slide.values[2], [4.0, 3.0, 0.0, 0.0]);
        assert_eq!(
            (turn.node, turn.path, turn.step),
            (0, TrackPath::Rotation, true)
        );
        assert_eq!(turn.values[1], [0.0, 0.0, 1.0, 0.0], "made of length 1");
        assert_eq!((grow.node, grow.path), (0, TrackPath::Scale));

        // A cubic spline's key is three values, its tangent in, its value and its tangent out:
        // the turns' three are one key's.
        let model = read_str(&file("CUBICSPLINE", [times, one])).unwrap();
        let turn = &model.clips[0].tracks[1];
        assert_eq!(turn.values, [[0.0, 0.0, 1.0, 0.0]], "made of length 1");
        assert_eq!(
            turn.tangents,
            [[[0.0, 0.0, 0.0, 1.0], [0.0, 0.0, 0.0, 1.0]]]
        );
        assert!(model.clips[0].tracks[0].tangents.is_empty());
        // A value a time isn't three.
        let err = read_str(&file("CUBICSPLINE", [times, times])).unwrap_err();
        assert!(
            err.contains("animation 0, `Wave`: a cubic spline has 3 values for its 3 times"),
            "{err}"
        );
        // Times in place of turns: three values for three times, but not four numbers each.
        let err = read_str(&file("LINEAR", [times, slides])).unwrap_err();
        assert!(err.contains("its times are Vec3 of F32"), "{err}");
        let mut backward = Buffer::new();
        let times = backward.floats(&[0.0, 2.0, 0.5], "SCALAR", 1);
        let slides = backward.floats(&[0.0; 9], "VEC3", 3);
        let err = read_str(&backward.gltf(&format!(
            r#""nodes":[{{}}],"animations":[{{"samplers":[{{"input":{times},"output":{slides}}}],
            "channels":[{{"sampler":0,"target":{{"node":0,"path":"translation"}}}}]}}]"#
        )))
        .unwrap_err();
        assert!(err.contains("times don't each come after"), "{err}");
        let err = read_str(&backward.gltf(&format!(
            r#""nodes":[{{}}],"animations":[{{"samplers":[{{"input":{times},"output":{slides}}}],
            "channels":[{{"sampler":0,"target":{{"node":7,"path":"translation"}}}}]}}]"#
        )))
        .unwrap_err();
        assert!(err.contains("animation 0: it names a node"), "{err}");
    }

    #[test]
    fn strips_and_fans_become_triangles_facing_the_same_way() {
        assert_eq!(
            triangles(Mode::TriangleStrip, &[0, 1, 2, 3, 4]).unwrap(),
            [0, 1, 2, 1, 3, 2, 2, 3, 4]
        );
        assert_eq!(
            triangles(Mode::TriangleFan, &[0, 1, 2, 3]).unwrap(),
            [0, 1, 2, 0, 2, 3]
        );
        assert_eq!(
            triangles(Mode::Triangles, &[0, 1, 2, 3]).unwrap(),
            [0, 1, 2]
        );
        assert!(
            triangles(Mode::Lines, &[0, 1])
                .unwrap_err()
                .contains("lines")
        );
        assert!(
            triangles(Mode::Points, &[0])
                .unwrap_err()
                .contains("points")
        );
    }

    #[test]
    fn textures_are_pngs_shared_between_materials() {
        let mut buffer = Buffer::new();
        let (positions, indices) = triangle(&mut buffer);
        let uvs = buffer.floats(&[0.0, 1.0, 1.0, 1.0, 0.0, 0.0], "VEC2", 2);
        let image = RgbaImage::from_fn(2, 1, |x, _| image::Rgba([x as u8 * 255, 0, 0, 100]));
        let uri = format!("data:image/png;base64,{}", encode_base64(&png(&image)));
        let primitive = |material: usize| {
            format!(
                r#"{{"attributes":{{"POSITION":{positions},"TEXCOORD_0":{uvs}}},"indices":{indices},"material":{material}}}"#
            )
        };
        let json = buffer.gltf(&format!(
            r#""images":[{{"uri":"{uri}"}}],"textures":[{{"source":0}}],
            "materials":[
                {{"pbrMetallicRoughness":{{"baseColorTexture":{{"index":0}}}}}},
                {{"pbrMetallicRoughness":{{"baseColorTexture":{{"index":0}}}}}},
                {{"pbrMetallicRoughness":{{"baseColorTexture":{{"index":0}}}},"alphaMode":"MASK"}}
            ],
            "meshes":[{{"primitives":[{},{},{}]}}],
            "nodes":[{{"mesh":0}}]"#,
            primitive(0),
            primitive(1),
            primitive(2)
        ));
        let model = read_str(&json).unwrap();
        let textures: Vec<_> = model.parts.iter().map(|part| part.texture).collect();
        assert_eq!(textures, [Some(0), Some(0), Some(1)]);
        // Opaque materials ignore its alpha; masked ones keep it.
        let image = |i: usize| model.textures[i].image.as_ref().unwrap();
        assert_eq!(image(0).get_pixel(1, 0).0, [255, 0, 0, 255]);
        assert_eq!(image(1).get_pixel(1, 0).0, [255, 0, 0, 100]);
        assert_eq!(model.meshes[0].vertices[0].uv, [0.0, 1.0]);
        // Its coordinates stay on the texture, so however its sampler wraps, it clamps.
        assert!(
            model
                .textures
                .iter()
                .all(|texture| texture.wrap == [Wrap::Clamp; 2])
        );
    }

    #[test]
    fn emission_is_read_from_materials_with_its_strength() {
        let mut buffer = Buffer::new();
        let (positions, indices) = triangle(&mut buffer);
        let primitive = |material: usize| {
            format!(
                r#"{{"attributes":{{"POSITION":{positions}}},"indices":{indices},"material":{material}}}"#
            )
        };
        let json = buffer.gltf(&format!(
            r#""materials":[
                {{"emissiveFactor":[1,0.5,0]}},
                {{"emissiveFactor":[0.25,0.5,0],"extensions":{{"KHR_materials_emissive_strength":{{"emissiveStrength":4}}}}}},
                {{}}
            ],
            "meshes":[{{"primitives":[{},{},{}]}}],
            "nodes":[{{"mesh":0}}]"#,
            primitive(0),
            primitive(1),
            primitive(2)
        ));
        // The extension is one the engine reads, so a file may require it.
        let json = json.replace(
            r#""asset""#,
            r#""extensionsUsed":["KHR_materials_emissive_strength"],"extensionsRequired":["KHR_materials_emissive_strength"],"asset""#,
        );
        let model = read_str(&json).unwrap();
        let emission: Vec<_> = model.parts.iter().map(|part| part.emission).collect();
        assert_eq!(emission, [[1.0, 0.5, 0.0], [1.0, 2.0, 0.0], [0.0; 3]]);
        assert!(
            model
                .parts
                .iter()
                .all(|part| part.emission_texture.is_none())
        );
    }

    #[test]
    fn a_file_that_requires_its_lights_is_read_without_them() {
        let mut buffer = Buffer::new();
        let (positions, indices) = triangle(&mut buffer);
        let plain = buffer.gltf(&format!(
            r#""meshes":[{{"primitives":[{{"attributes":{{"POSITION":{positions}}},"indices":{indices}}}]}}],
            "nodes":[{{"mesh":0}}]"#
        ));
        // As Blender writes a model with a lamp in it: a node holding a light, which the file
        // says it requires.
        let lit = buffer.gltf(&format!(
            r#""extensionsUsed":["KHR_lights_punctual"],"extensionsRequired":["KHR_lights_punctual"],
            "extensions":{{"KHR_lights_punctual":{{"lights":[{{"type":"point","color":[1,0.8,0.6],"intensity":54}}]}}}},
            "meshes":[{{"primitives":[{{"attributes":{{"POSITION":{positions}}},"indices":{indices}}}]}}],
            "nodes":[{{"mesh":0}},{{"name":"lamp","translation":[0,2,0],"extensions":{{"KHR_lights_punctual":{{"light":0}}}}}}]"#
        ));
        let [plain, lit] = [plain, lit].map(|json| read_str(&json).unwrap());
        assert_eq!(lit.parts.len(), 1, "the lamp is no part");
        // It's a node all the same, found where it hangs.
        let nodes = lit.nodes.iter();
        let nodes: Vec<_> = nodes
            .map(|(name, at)| (name.as_str(), at.translation))
            .collect();
        assert_eq!(nodes, [("lamp", [0.0, 2.0, 0.0])]);
        assert!(plain.nodes.is_empty(), "its nodes have no names");
        assert_eq!(lit.meshes, plain.meshes);
        assert_eq!(lit.parts[0].transform, plain.parts[0].transform);
        assert_eq!(lit.parts[0].emission, [0.0; 3], "nor does it glow");
    }

    #[test]
    fn emission_textures_are_read_on_the_base_colors_coordinates() {
        // The same image as the base color's, opaque both ways, is the same texture.
        let emitted = r#","emissiveTexture":{"index":0},"emissiveFactor":[1,1,1]"#;
        let json = textured(&[0.0, 0.0, 1.0, 0.0, 0.0, 1.0], None, emitted);
        let model = read_str(&json).unwrap();
        assert_eq!(model.parts[0].texture, Some(0));
        assert_eq!(model.parts[0].emission_texture, Some(0));
        assert_eq!(model.textures.len(), 1);

        // Other coordinates aren't read.
        let elsewhere = r#","emissiveTexture":{"index":0,"texCoord":1}"#;
        let json = textured(&[0.0, 0.0, 1.0, 0.0, 0.0, 1.0], None, elsewhere);
        let err = read_str(&json).unwrap_err();
        assert!(err.contains("other texture coordinates"), "{err}");
    }

    /// A triangle showing a texture with its coordinates `uvs`, sampled by `sampler`'s JSON if
    /// it has one, with `material`'s JSON in its material.
    fn textured(uvs: &[f32], sampler: Option<&str>, material: &str) -> String {
        let mut buffer = Buffer::new();
        let (positions, indices) = triangle(&mut buffer);
        let uvs = buffer.floats(uvs, "VEC2", 2);
        let image = RgbaImage::from_pixel(1, 1, image::Rgba([9, 9, 9, 255]));
        let uri = format!("data:image/png;base64,{}", encode_base64(&png(&image)));
        let (samplers, texture) = match sampler {
            Some(sampler) => (format!(r#""samplers":[{sampler}],"#), r#","sampler":0"#),
            None => (String::new(), ""),
        };
        buffer.gltf(&format!(
            r#"{samplers}"images":[{{"uri":"{uri}"}}],"textures":[{{"source":0{texture}}}],
            "materials":[{{"pbrMetallicRoughness":{{"baseColorTexture":{{"index":0}}}}{material}}}],
            "meshes":[{{"primitives":[{{"attributes":{{"POSITION":{positions},"TEXCOORD_0":{uvs}}},"indices":{indices},"material":0}}]}}],
            "nodes":[{{"mesh":0}}]"#
        ))
    }

    #[test]
    fn textures_wrap_as_their_samplers_say_where_coordinates_leave_them() {
        // Repeating across, as glTF's samplers do by default, but not down, where it stays on.
        let tiled = read_str(&textured(&[0.0, 0.0, 3.0, 0.0, 0.0, 1.0], None, "")).unwrap();
        assert_eq!(tiled.textures[0].wrap, [Wrap::Repeat, Wrap::Clamp]);

        // Mirrored across, and clamped down, though it leaves the texture that way too.
        let sampler = r#"{"wrapS":33648,"wrapT":33071}"#;
        let json = textured(&[-1.0, 0.0, 2.0, 0.0, 0.0, 2.0], Some(sampler), "");
        let mirrored = read_str(&json).unwrap();
        assert_eq!(mirrored.textures[0].wrap, [Wrap::Mirror, Wrap::Clamp]);
    }

    #[test]
    fn texture_transforms_move_coordinates() {
        let transform = r#","extensions":{"KHR_texture_transform":{"offset":[0.5,0],"rotation":1.5707964,"scale":[2,3]}}"#;
        let json = textured(&[0.0, 0.0, 1.0, 0.0, 0.0, 1.0], None, "")
            .replace(r#"{"index":0}"#, &format!(r#"{{"index":0{transform}}}"#))
            .replace(
                r#""asset""#,
                r#""extensionsUsed":["KHR_texture_transform"],"asset""#,
            );
        let model = read_str(&json).unwrap();
        let uvs: Vec<_> = model.meshes[0].vertices.iter().map(|v| v.uv).collect();
        // Scaled to (2, 0) and (0, 3), turned a quarter turn to (0, 2) and (-3, 0), then moved.
        let expected = [[0.5, 0.0], [0.5, 2.0], [-2.5, 0.0]];
        for (uv, expected) in uvs.iter().zip(expected) {
            assert!(
                (uv[0] - expected[0]).abs() < 1e-5 && (uv[1] - expected[1]).abs() < 1e-5,
                "{uvs:?}"
            );
        }
        // Off the texture both ways now, and repeating as the sampler's default.
        assert_eq!(model.textures[0].wrap, [Wrap::Repeat; 2]);
    }

    #[test]
    fn double_sided_materials_say_so() {
        let json = textured(&[0.0; 6], None, r#","doubleSided":true"#);
        assert!(read_str(&json).unwrap().parts[0].double_sided);
        let json = textured(&[0.0; 6], None, "");
        assert!(!read_str(&json).unwrap().parts[0].double_sided);
    }

    #[test]
    fn binary_files_hold_their_buffer() {
        let mut buffer = Buffer::new();
        let (positions, indices) = triangle(&mut buffer);
        let json = format!(
            r#"{{"asset":{{"version":"2.0"}},"buffers":[{{"byteLength":{}}}],"bufferViews":[{}],"accessors":[{}],
            "meshes":[{{"primitives":[{{"attributes":{{"POSITION":{positions}}},"indices":{indices}}}]}}],
            "nodes":[{{"mesh":0}}]}}"#,
            buffer.bytes.len(),
            buffer.views.join(","),
            buffer.accessors.join(",")
        );
        let pad = |mut bytes: Vec<u8>, with: u8| {
            while !bytes.len().is_multiple_of(4) {
                bytes.push(with);
            }
            bytes
        };
        let [json, bin] = [pad(json.into_bytes(), b' '), pad(buffer.bytes.clone(), 0)];
        let mut glb = b"glTF".to_vec();
        glb.extend(2u32.to_le_bytes());
        glb.extend(((12 + 8 + json.len() + 8 + bin.len()) as u32).to_le_bytes());
        for (chunk, kind) in [(&json, b"JSON"), (&bin, b"BIN\0")] {
            glb.extend((chunk.len() as u32).to_le_bytes());
            glb.extend(kind);
            glb.extend(chunk);
        }
        let model = read(&glb, Path::new(".")).unwrap();
        assert_eq!(model.meshes[0].vertices[1].position, [1.0, 0.0, 0.0]);
    }

    #[test]
    fn files_beside_the_model_are_read_by_their_escaped_names() {
        let folder = TemporaryFolder::new();
        std::fs::create_dir_all(folder.path()).unwrap();
        let mut buffer = Buffer::new();
        let (positions, indices) = triangle(&mut buffer);
        std::fs::write(folder.path().join("tri data.bin"), &buffer.bytes).unwrap();
        let image = RgbaImage::from_pixel(1, 1, image::Rgba([1, 2, 3, 255]));
        std::fs::write(folder.path().join("skin.png"), png(&image)).unwrap();
        let json = format!(
            r#"{{"asset":{{"version":"2.0"}},"buffers":[{{"byteLength":{},"uri":"tri%20data.bin"}}],"bufferViews":[{}],"accessors":[{}],
            "images":[{{"uri":"skin.png"}}],"textures":[{{"source":0}}],
            "materials":[{{"pbrMetallicRoughness":{{"baseColorTexture":{{"index":0}}}}}}],
            "meshes":[{{"primitives":[{{"attributes":{{"POSITION":{positions}}},"indices":{indices},"material":0}}]}}],
            "nodes":[{{"mesh":0}}]}}"#,
            buffer.bytes.len(),
            buffer.views.join(","),
            buffer.accessors.join(",")
        );
        let model = read(json.as_bytes(), folder.path()).unwrap();
        assert_eq!(model.meshes[0].vertices.len(), 3);
        let image = model.textures[0].image.as_ref().unwrap();
        assert_eq!(image.get_pixel(0, 0).0, [1, 2, 3, 255]);
        // Each read once, and listed, so tools know to read the model again when they change.
        let files = ["tri data.bin", "skin.png"].map(|name| folder.path().join(name));
        assert_eq!(model.files, files);

        let missing = json.replace("skin.png", "gone.png");
        let err = read(missing.as_bytes(), folder.path()).unwrap_err();
        assert!(err.contains("image 0") && err.contains("gone.png"), "{err}");

        // A file's own folder holds what it names: a URI that leads out of it isn't followed,
        // escaped or not, though the file is there to read.
        let inner = folder.path().join("inner");
        std::fs::create_dir_all(&inner).unwrap();
        let rooted = folder.path().join("skin.png").display().to_string();
        let rooted = rooted.replace('\\', "/");
        for uri in [
            "../skin.png",
            "%2E%2E/skin.png",
            "a/../../skin.png",
            &rooted,
        ] {
            let outside = json.replace(r#""uri":"skin.png""#, &format!(r#""uri":"{uri}""#));
            let err = read(
                outside
                    .replace("tri%20data.bin", "../tri%20data.bin")
                    .as_bytes(),
                &inner,
            );
            let err = err.unwrap_err();
            assert!(err.contains("the folder it's loaded from"), "{uri}: {err}");
            let err = read(outside.as_bytes(), folder.path()).unwrap_err();
            assert!(err.contains("image 0"), "{uri}: {err}");
            assert!(err.contains("the folder it's loaded from"), "{uri}: {err}");
        }
    }

    #[test]
    fn what_the_engine_doesnt_read_is_an_error_saying_so() {
        let mut buffer = Buffer::new();
        let (positions, indices) = triangle(&mut buffer);
        let mesh = |rest: &str| {
            buffer.gltf(&format!(
                r#""meshes":[{{"name":"rope","primitives":[{{"attributes":{{"POSITION":{positions}}},"indices":{indices}{rest}}}]}}],"nodes":[{{"mesh":0}}]"#
            ))
        };
        let err = read_str(&mesh(r#","mode":1"#)).unwrap_err();
        assert_eq!(err, "mesh 0, `rope`, part 0: it's lines, not triangles");

        let required = mesh("").replace(
            r#""asset""#,
            r#""extensionsUsed":["KHR_draco_mesh_compression"],"extensionsRequired":["KHR_draco_mesh_compression"],"asset""#,
        );
        let err = read_str(&required).unwrap_err();
        assert!(err.contains("KHR_draco_mesh_compression"), "{err}");

        let jpeg = format!(
            "data:image/jpeg;base64,{}",
            encode_base64(&[0xff, 0xd8, 0xff, 0xe0, 0, 0])
        );
        let textured = mesh(r#","material":0"#).replace(
            r#""meshes""#,
            &format!(
                r#""images":[{{"uri":"{jpeg}"}}],"textures":[{{"source":0}}],"materials":[{{"pbrMetallicRoughness":{{"baseColorTexture":{{"index":0}}}}}}],"meshes""#
            ),
        );
        let err = read_str(&textured).unwrap_err();
        assert!(err.contains("JPEG") && err.contains("PNG"), "{err}");

        let past = buffer.gltf(&format!(
            r#""meshes":[{{"primitives":[{{"attributes":{{"POSITION":{positions}}}}}]}}],"nodes":[{{"mesh":0}}]"#
        ));
        assert!(
            read_str(&past).is_ok(),
            "without indices, each three vertices are a triangle"
        );
        assert!(read_str("not a model").is_err());
    }

    #[test]
    fn broken_accessors_are_errors_not_panics() {
        // A triangle, its positions' accessor and view first, then its indices'.
        let [positions, indices] = [0, 1];
        let fresh = || {
            let mut buffer = Buffer::new();
            assert_eq!(triangle(&mut buffer), (positions, indices));
            buffer
        };
        let at = format!(r#""POSITION":{positions}"#);
        let read_mesh = |buffer: &Buffer, attributes: &str| {
            read_str(&buffer.gltf(&format!(
                r#""meshes":[{{"primitives":[{{"attributes":{{{attributes}}},"indices":{indices}}}]}}],"nodes":[{{"mesh":0}}]"#
            )))
        };

        let err = read_mesh(&fresh(), r#""POSITION":99"#).unwrap_err();
        assert_eq!(
            err,
            "mesh 0, part 0: it names accessor 99, which isn't there"
        );

        let mut buffer = fresh();
        buffer.accessors[indices] = buffer.accessors[indices].replace("5123", "5126");
        let err = read_mesh(&buffer, &at).unwrap_err();
        assert_eq!(
            err,
            "mesh 0, part 0: its indices are Scalar of F32, which they can't be"
        );

        let mut buffer = fresh();
        buffer.accessors[indices] =
            buffer.accessors[indices].replace(r#""count":3"#, r#""count":0"#);
        let err = read_mesh(&buffer, &at).unwrap_err();
        assert_eq!(err, "mesh 0, part 0: its indices are empty");

        let mut buffer = fresh();
        buffer.accessors[indices] =
            buffer.accessors[indices].replace(r#""count":3"#, r#""count":5"#);
        let err = read_mesh(&buffer, &at).unwrap_err();
        assert_eq!(
            err,
            "mesh 0, part 0: its indices: they run past the end of buffer view 1"
        );

        let mut buffer = fresh();
        buffer.views[positions] = buffer.views[positions].replace('}', r#","byteStride":4}"#);
        let err = read_mesh(&buffer, &at).unwrap_err();
        assert_eq!(
            err,
            "mesh 0, part 0: its positions: its items are 12 bytes, but 4 apart"
        );

        let mut buffer = fresh();
        let colors = buffer.floats(&[1.0; 6], "VEC2", 2);
        let err = read_mesh(&buffer, &format!(r#"{at},"COLOR_0":{colors}"#)).unwrap_err();
        assert_eq!(
            err,
            "mesh 0, part 0: its colors are Vec2 of F32, which they can't be"
        );

        // Positions no buffer stores, zeros but for those changed sparsely: as many as the file
        // says, which reading them would make room for.
        let unstored = |count: u64| {
            format!(
                r#"{{"componentType":5126,"count":{count},"type":"VEC3","min":[0,0,0],"max":[1,1,0],"sparse":{{"count":3,"indices":{{"bufferView":{indices},"componentType":5123}},"values":{{"bufferView":{positions}}}}}}}"#
            )
        };
        let mut buffer = fresh();
        buffer.accessors[positions] = unstored(4_000_000_000);
        let err = read_mesh(&buffer, &at).unwrap_err();
        assert_eq!(
            err,
            "mesh 0, part 0: its positions are 4000000000 that no buffer stores, more than the \
             1048576 the engine reads"
        );
        // A few are read, here every one changed to the triangle's.
        let mut buffer = fresh();
        buffer.accessors[positions] = unstored(3);
        let model = read_mesh(&buffer, &at).unwrap();
        assert_eq!(model.meshes[0].vertices[1].position, [1.0, 0.0, 0.0]);
    }

    #[test]
    fn an_image_stored_nowhere_is_an_error_not_a_panic() {
        let mut buffer = Buffer::new();
        let (positions, indices) = triangle(&mut buffer);
        let read_image = |image: &str| {
            read_str(&buffer.gltf(&format!(
                r#""images":[{image}],"textures":[{{"source":0}}],
                "materials":[{{"pbrMetallicRoughness":{{"baseColorTexture":{{"index":0}}}}}}],
                "meshes":[{{"primitives":[{{"attributes":{{"POSITION":{positions}}},"indices":{indices},"material":0}}]}}],
                "nodes":[{{"mesh":0}}]"#
            )))
        };
        let nowhere =
            "image 0: it's stored neither in a file nor in a buffer view with a MIME type";
        assert_eq!(read_image("{}").unwrap_err(), nowhere);
        assert_eq!(read_image(r#"{"name":"bark"}"#).unwrap_err(), nowhere);
        // In a buffer view that doesn't say what kind of image it is.
        assert_eq!(read_image(r#"{"bufferView":0}"#).unwrap_err(), nowhere);
        // One that says is read, and found not to be an image.
        let err = read_image(r#"{"bufferView":0,"mimeType":"image/png"}"#).unwrap_err();
        assert!(err.contains("it isn't a PNG"), "{err}");
        // A buffer view that isn't there is the file's own mistake, an error as any other.
        assert!(read_image(r#"{"bufferView":99,"mimeType":"image/png"}"#).is_err());
    }

    #[test]
    fn nodes_are_each_in_one_place() {
        let mut buffer = Buffer::new();
        let (positions, indices) = triangle(&mut buffer);
        let tree = |nodes: &str| {
            read_str(&buffer.gltf(&format!(
                r#""meshes":[{{"primitives":[{{"attributes":{{"POSITION":{positions}}},"indices":{indices}}}]}}],"nodes":[{nodes}],"scenes":[{{"nodes":[0]}}],"scene":0"#
            )))
        };
        let err = tree(r#"{"children":[1,1]},{"mesh":0,"name":"leaf"}"#).unwrap_err();
        assert_eq!(
            err,
            "node 1, `leaf` is in two places, under two parents or in a loop"
        );
        let err = tree(r#"{"children":[1]},{"children":[0]}"#).unwrap_err();
        assert_eq!(
            err,
            "node 0 is in two places, under two parents or in a loop"
        );
        // Each node twice under the one before: placed every time, it'd be 2^40 times.
        let chain: Vec<String> = (1..=40)
            .map(|next| format!(r#"{{"mesh":0,"children":[{next},{next}]}}"#))
            .chain([r#"{"mesh":0}"#.to_owned()])
            .collect();
        assert!(tree(&chain.join(",")).is_err());
        let deep: Vec<String> = (1..=300)
            .map(|next| format!(r#"{{"children":[{next}]}}"#))
            .chain(["{}".to_owned()])
            .collect();
        assert_eq!(
            tree(&deep.join(",")).unwrap_err(),
            "its nodes nest too deeply"
        );
    }

    #[test]
    fn base64_and_escapes_decode() {
        assert_eq!(base64("aGVsbG8=").unwrap(), b"hello");
        assert_eq!(base64("aGk").unwrap(), b"hi");
        assert_eq!(base64("a b"), None);
        assert_eq!(percent_decoded("a%20b%2Fc").unwrap(), "a b/c");
        assert!(percent_decoded("a%2").is_err());
        let bytes: Vec<u8> = (0..=255).collect();
        assert_eq!(base64(&encode_base64(&bytes)).unwrap(), bytes);
    }

    #[test]
    fn the_example_props_read_as_blender_made_them() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/models");
        let prop = |name: &str| {
            let bytes = std::fs::read(folder.join(name)).unwrap();
            read(&bytes, &folder).unwrap_or_else(|err| panic!("{name}: {err}"))
        };

        // Colored by its vertices: staves of two browns and iron hoops.
        let barrel = prop("barrel.glb");
        assert_eq!((barrel.parts.len(), barrel.textures.len()), (1, 0));
        let colors: HashSet<[u8; 4]> = barrel.meshes[0]
            .vertices
            .iter()
            .map(|vertex| vertex.color.to_rgba8())
            .collect();
        assert!(colors.contains(&[0x4c, 0x4a, 0x54, 255]), "{colors:?}");
        assert!(colors.len() >= 5, "{colors:?}");

        // Textured, the texture held in the file. Its sampler repeats, but its coordinates stay on
        // the texture, so it clamps; and like the other props, it shows only from outside.
        let crate_ = prop("crate.glb");
        assert_eq!(crate_.parts[0].texture, Some(0));
        let image = crate_.textures[0].image.as_ref().unwrap();
        assert_eq!(image.dimensions(), (12, 12));
        assert_eq!(crate_.textures[0].wrap, [Wrap::Clamp; 2]);
        assert!(crate_.files.is_empty());
        let props = [&barrel, &crate_];
        assert!(
            props
                .iter()
                .all(|prop| prop.parts.iter().all(|p| !p.double_sided))
        );

        // A top, and four legs that share a mesh.
        let table = prop("table.glb");
        assert_eq!((table.parts.len(), table.meshes.len()), (5, 2));
        let legs = table
            .parts
            .iter()
            .filter(|part| part.mesh == table.parts[1].mesh);
        assert_eq!(legs.count(), 4);
        // Each as Blender named its object and its material, in the material's color, which
        // isn't in its vertices: the top's node is the table's, and each leg's its own.
        let top = &table.parts[0];
        assert_eq!(
            (top.node.as_deref(), top.material.as_deref()),
            (Some("Table"), Some("Table top"))
        );
        let leg = &table.parts[1];
        assert_eq!(leg.material.as_deref(), Some("Table leg"));
        assert!(
            leg.node
                .as_deref()
                .is_some_and(|node| node.starts_with("Leg "))
        );
        assert!(
            top.color[0] > 2.0 * leg.color[0],
            "the top is the paler wood"
        );
        let white = |mesh: &MeshData| mesh.vertices.iter().all(|v| v.color.to_rgba8() == [255; 4]);
        assert!(table.meshes.iter().all(white));
        assert_eq!(table.nodes.len(), 5);
        // The barrel's material has no color of its own.
        assert_eq!(barrel.parts[0].color, [1.0; 4]);
        assert_eq!(barrel.parts[0].node.as_deref(), Some("Barrel"));
    }
}
