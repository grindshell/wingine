use std::{fmt, path::PathBuf, sync::Arc};

use super::{Color, Mesh, Sprite};
use crate::math::{Affine3, Bounds3};

/// Meshes placed together, each showing a sprite or none, as a model file holds them: loaded with
/// [`Context::load_model`](crate::Context::load_model), or made of meshes with [`Model::new`], and
/// drawn with [`Canvas3d::draw_model`](super::Canvas3d::draw_model).
///
/// Cloning is cheap; clones share the same meshes and textures.
#[derive(Clone)]
pub struct Model {
    inner: Arc<ModelInner>,
}

struct ModelInner {
    parts: Vec<ModelPart>,
    /// The named nodes of the file it was read from, in the order the file's scene reaches
    /// them, and where each is in the model.
    nodes: Vec<(Arc<str>, Affine3)>,
    bounds: Option<Bounds3>,
    triangles: u32,
    files: Vec<PathBuf>,
}

/// A mesh of a [`Model`]: where it is in the model, the sprite it shows, if any, whether both its
/// sides show, what it glows with, its material's color, and what its file calls the node that
/// places it and its material.
#[derive(Clone, Debug)]
pub struct ModelPart {
    pub mesh: Mesh,
    pub sprite: Option<Sprite>,
    /// Places the mesh in the model, before the model is placed where it's drawn.
    pub transform: Affine3,
    /// Whether its triangles show from behind too, lit as though they faced the other way, as a
    /// model file's double-sided materials ask, rather than only from the side they face.
    pub double_sided: bool,
    /// The color it gives off, whatever lights it, added to what light shows of it: a model
    /// file's emission. Black, as most parts' is, gives off nothing.
    pub emission: Color,
    /// A sprite its emission is multiplied by, on the same texture coordinates as `sprite`, if
    /// it has one.
    pub emission_sprite: Option<Sprite>,
    /// The name of the model file's node that places it, if the node has one. A node whose mesh
    /// has several materials places a part for each, all of its name.
    pub node: Option<Arc<str>>,
    /// The name of its material in the model file, if it has one with a name.
    pub material: Option<Arc<str>>,
    /// Its material's base color, which its mesh's colors are multiplied by as it's drawn, as
    /// by a tint: [`Canvas3d::draw_model`](super::Canvas3d::draw_model) draws it in this, and
    /// [`Canvas3d::draw_part`](super::Canvas3d::draw_part) in whatever color it's handed. White
    /// for a material with none, which shows the mesh's own colors.
    pub color: Color,
}

impl ModelPart {
    /// A part showing `mesh` as it is: where the mesh's own origin is, with no sprite, from the
    /// side its triangles face, giving off nothing, unnamed, and in the mesh's own colors. For a
    /// game that makes a model's parts itself and sets only what it needs, with
    /// `..ModelPart::new(mesh)`.
    pub fn new(mesh: Mesh) -> Self {
        Self {
            mesh,
            sprite: None,
            transform: Affine3::IDENTITY,
            double_sided: false,
            emission: Color::BLACK,
            emission_sprite: None,
            node: None,
            material: None,
            color: Color::WHITE,
        }
    }
}

impl Model {
    /// A model of `parts`, drawn in order. It has no [nodes](Model::node) but those a model
    /// file names.
    pub fn new(parts: Vec<ModelPart>) -> Self {
        Self::read_from(parts, Vec::new(), Vec::new())
    }

    /// A model of `parts`, read from a model file with the named `nodes` its scene reaches, in
    /// that order, and the `files` beside it.
    pub(crate) fn read_from(
        parts: Vec<ModelPart>,
        nodes: Vec<(Arc<str>, Affine3)>,
        files: Vec<PathBuf>,
    ) -> Self {
        let bounds = parts
            .iter()
            .filter_map(|part| Some(part.mesh.bounds()?.transformed(&part.transform)))
            .reduce(Bounds3::union);
        let triangles = parts.iter().map(|part| part.mesh.triangle_count()).sum();
        Self {
            inner: Arc::new(ModelInner {
                parts,
                nodes,
                bounds,
                triangles,
                files,
            }),
        }
    }

    /// Where the model file's node named `name` is in the model, with every node above it
    /// applied, whether or not it places a mesh: a marker a modeller left, such as where a
    /// chimney's smoke rises from or a hand holds a tool. Multiply where the model is drawn by
    /// it to place something there. Names are the file's, which needn't be unique: this is the
    /// first of the name that the file's scene reaches, parents before their children. `None`
    /// if the scene has no node of the name, and for a model made with [`Model::new`].
    pub fn node(&self, name: &str) -> Option<Affine3> {
        let named = |(node, _): &&(Arc<str>, Affine3)| &**node == name;
        self.inner.nodes.iter().find(named).map(|(_, at)| *at)
    }

    /// The triangles of the model file at `path`, each its three corners where the file's nodes
    /// place them: where a model [loaded](crate::Context::load_model) from the file draws them,
    /// before it's placed. For picking what's under the cursor by a model's shape and not its
    /// box, which is under more of the screen than the model is: place the corners as the model
    /// is drawn and try each triangle with [`Ray::hit_triangle`](super::Ray::hit_triangle), for
    /// the models whose boxes the ray hits.
    ///
    /// They come part by part, in the order of the loaded model's [`parts`](Model::parts), each
    /// part's as many as its mesh's [`triangle_count`](Mesh::triangle_count): so a game tells
    /// which part a triangle is of, and by the part's [`node`](ModelPart::node), leaves out of
    /// its picking those of a part it doesn't draw.
    ///
    /// It reads the file again, without a GPU, and keeps nothing: a loaded model doesn't hold its
    /// triangles where a game can read them. Textures aren't read, so a file gives its triangles
    /// though its images are missing.
    #[cfg(feature = "models")]
    pub fn read_triangles(path: impl AsRef<std::path::Path>) -> crate::Result<Vec<[[f32; 3]; 3]>> {
        let path = path.as_ref();
        let bytes = crate::files::read(path).map_err(|source| crate::Error::ReadFile {
            path: path.to_owned(),
            source,
        })?;
        let folder = path.parent().unwrap_or(std::path::Path::new(""));
        super::model_file::read_triangles(&bytes, folder).map_err(|message| crate::Error::Model {
            path: path.to_owned(),
            message,
        })
    }

    /// The files besides the model file that it was read from, such as a `.gltf`'s buffers and
    /// images, so tools know to read it again when they change. A `.glb` holding everything, or a
    /// model made with [`Model::new`], has none.
    pub fn files(&self) -> &[PathBuf] {
        &self.inner.files
    }

    /// What tells the model from others while handles to it are kept: handles to the same model
    /// have the same. Never 0.
    #[cfg(feature = "physics")]
    pub(crate) fn id(&self) -> usize {
        Arc::as_ptr(&self.inner).addr()
    }

    /// Its parts, each drawn with a draw call of its own.
    pub fn parts(&self) -> &[ModelPart] {
        &self.inner.parts
    }

    /// How many triangles its parts have together.
    pub fn triangle_count(&self) -> u32 {
        self.inner.triangles
    }

    /// The box its parts take up, placed in it, or `None` if they have no vertices.
    pub fn bounds(&self) -> Option<Bounds3> {
        self.inner.bounds
    }
}

impl fmt::Debug for Model {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Model")
            .field("parts", &self.inner.parts.len())
            .field("triangles", &self.inner.triangles)
            .finish_non_exhaustive()
    }
}
