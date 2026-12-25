#[cfg(feature = "models")]
use std::collections::HashMap;
use std::{
    mem::size_of,
    num::NonZeroU64,
    ops::Range,
    sync::atomic::{AtomicBool, Ordering},
};

use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

use super::{
    Blend, Color, Light, Mesh, MeshData, Projection, SunShadows, Texture,
    camera3d::{self, Basis, Mat4},
    canvas::{Batch, Canvas, Vertex},
    mesh::{GpuVertex, SkinVertex},
    mesh_buffers::{ArenaBuffers, MeshBuffers},
    pose::JointRows,
    texture::{Written, level_count, smooth_levels},
    view3d::{
        Instance, MapSight, MeshDraw, MeshOrder, Segment3d, lights_of, placed_box, shadows_of,
    },
};
#[cfg(feature = "models")]
use super::{WeakTexture, model_file::TextureKey};
use crate::math::{Rect, normalize3, scale3};

/// Initial GPU buffer room, in quads. Buffers grow as needed.
const INITIAL_QUADS: u32 = 1024;
/// Initial GPU buffer room, in meshes drawn and in 3D views. Buffers grow as needed.
const INITIAL_MESHES: u64 = 64;
const INITIAL_VIEWS: u64 = 4;
/// Initial GPU buffer room, in joints of meshes drawn bent by a pose. It grows as needed.
const INITIAL_JOINTS: u64 = 256;
/// How many textures of model files are kept track of at least before those no model holds are
/// let go of.
#[cfg(feature = "models")]
const MODEL_TEXTURES_ROOM: usize = 64;
/// How many depth textures to keep, one for each size of target 3D views were drawn on lately.
const DEPTH_TEXTURES: usize = 4;
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    view_proj: [[f32; 4]; 4],
}

/// What a 3D view's meshes are drawn with, as `mesh.wgsl` reads it.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ViewUniform {
    view_proj: Mat4,
    /// The way the sun's light goes, of length 1, or 0 for no sun.
    light_direction: [f32; 4],
    /// Linear.
    light_color: [f32; 4],
    /// Linear.
    ambient: [f32; 4],
    /// How many of `lights` light it, then nothing.
    light_count: [u32; 4],
    /// Its fog's color, linear, then 1, or 0 for a view without fog.
    fog_color: [f32; 4],
    /// How far from the camera its fog begins, then 1 over how much farther it's whole, then
    /// nothing.
    fog: [f32; 4],
    /// Where the camera is, then nothing.
    eye: [f32; 4],
    /// The way the camera looks, of length 1, then 1 for an orthographic camera, whose fog is by
    /// how far ahead of it things are, or 0.
    eye_forward: [f32; 4],
    /// Its sky's color straight up, linear, then 1, or 0 for a view without a sky.
    sky_zenith: [f32; 4],
    /// Its sky's color level with the camera, linear, then how many times a way's height it is
    /// along from there to the zenith or the ground.
    sky_horizon: [f32; 4],
    /// Its sky's color straight down, linear, then nothing.
    sky_ground: [f32; 4],
    /// How far the way the view's right edge looks is from the way its middle does, along the
    /// camera's right, for a way of length 1 along `eye_forward`; then nothing. Nothing for an
    /// orthographic camera, which looks the same way from everywhere.
    sky_right: [f32; 4],
    /// The same, of its top edge, along the camera's up.
    sky_up: [f32; 4],
    /// What places the view's clip space on the target's, where the view is cut to it: across
    /// and down scaled, then moved.
    sky_crop: [f32; 4],
    /// What maps the world onto its sun's shadow map, if its sun casts shadows.
    sun_map: Mat4,
    /// How large a texel of that map is, in world units; how much of the sun's light a shadow
    /// takes; how far from `sun_center` shadows reach; then 1 if the sun casts shadows, or 0.
    sun_shadow: [f32; 4],
    /// The point the sun's shadows reach out from, then how far short of their reach they begin
    /// to fade.
    sun_center: [f32; 4],
    /// How many times white its light can be on a surface, and the brightness past which what it
    /// shows eases toward white, then nothing, then 1 if it has highlights, or 0, for light that
    /// stops at white.
    highlights: [f32; 4],
    lights: [LightUniform; Light::MAX],
    /// What maps the world onto each of its lights' shadow maps.
    shadow_maps: [Mat4; Light::SHADOW_MAPS],
}

/// A light of a 3D view, as `mesh.wgsl` reads it.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct LightUniform {
    /// Where it is, then how far it reaches.
    position: [f32; 4],
    /// Linear, times its energy, then the cosine of the angle its cone begins to fade at.
    color: [f32; 4],
    /// The way it shines, of length 1, then the cosine of its cone's angle: under -1 for a
    /// point light.
    direction: [f32; 4],
    /// The first of the view's shadow maps that are its own, or -1 for none, how many are, and
    /// how large their texels are a world unit from the light, then 1 if it keeps to a box, or
    /// 0.
    shadow: [f32; 4],
    /// The rows of what takes the world onto its box's cube, from -1 to 1 each way, if it keeps
    /// to one: a place's `x`, `y` and `z` in the cube are each row's dot product with the place,
    /// and 1.
    bounds: [[f32; 4]; 3],
}

impl LightUniform {
    /// `light`, shaded by the view's shadow maps from `first_map` on, if any are its own.
    fn new(light: &Light, first_map: Option<u32>) -> Self {
        let [x, y, z] = light.position;
        let [r, g, b, _] = light.color.to_linear();
        let [outer, inner] = light.cone_cosines();
        let [dx, dy, dz] = normalize3(light.direction).unwrap_or([0.0, 0.0, 1.0]);
        let mut shadow = match first_map {
            Some(first) => [
                first as f32,
                light.shadow_maps() as f32,
                light.shadow_texel(),
                0.0,
            ],
            None => [-1.0, 0.0, 0.0, 0.0],
        };
        let mut bounds = [[0.0; 4]; 3];
        if let Some(onto_cube) = light.bounds {
            shadow[3] = 1.0;
            bounds = std::array::from_fn(|row| {
                [
                    onto_cube.x_axis[row],
                    onto_cube.y_axis[row],
                    onto_cube.z_axis[row],
                    onto_cube.translation[row],
                ]
            });
        }
        Self {
            position: [x, y, z, light.range],
            color: [r * light.energy, g * light.energy, b * light.energy, inner],
            direction: [dx, dy, dz, outer],
            shadow,
            bounds,
        }
    }
}

/// Whether a view has had more lights than light it at once, which is said once.
static TOO_MANY_LIGHTS: AtomicBool = AtomicBool::new(false);
/// Whether a view's lights have wanted more shadow maps than it has, which is said once.
static TOO_MANY_SHADOWS: AtomicBool = AtomicBool::new(false);

/// Turns a recorded [`Canvas`] into GPU draw calls, and creates the textures it draws with.
pub(crate) struct Renderer {
    /// A pipeline for each [`Blend`], in the order of [`Blend::ALL`].
    pipelines: [wgpu::RenderPipeline; 4],
    /// The format of the targets `pipeline` renders to.
    target_format: wgpu::TextureFormat,
    globals_buffer: wgpu::Buffer,
    globals_bind_group: wgpu::BindGroup,
    texture_layout: wgpu::BindGroupLayout,
    /// Nearest-neighbor, so pixel art stays crisp when scaled.
    sampler: wgpu::Sampler,
    /// Filtered, between texels and between mipmap levels, for smooth textures.
    smooth_sampler: wgpu::Sampler,
    /// Nearest-neighbor samplers for model files' textures that repeat, by how they wrap across
    /// and down, made as they're first wanted.
    #[cfg(feature = "models")]
    wrapped_samplers: Vec<([wgpu::AddressMode; 2], wgpu::Sampler)>,
    /// The textures model files have made, kept while any model holds them, so that a file
    /// storing the same image gets the same texture.
    #[cfg(feature = "models")]
    model_textures: HashMap<TextureKey, WeakTexture>,
    /// How many of those there may be before those gone are let go of.
    #[cfg(feature = "models")]
    model_textures_room: usize,
    /// 1x1 white texture used for solid fills.
    white: Texture,
    vertex_buffer: wgpu::Buffer,
    /// Indices for the two triangles of each of `index_quads` quads. Every quad's are the same,
    /// so they're written only when there are more quads than ever before.
    index_buffer: wgpu::Buffer,
    index_quads: u32,
    meshes: MeshRenderer,
    /// Where each of the canvas's 3D views is on the target, if anywhere, worked out each frame.
    viewports: Vec<Option<Viewport>>,
    /// The textures of pixels written since a canvas was last rendered, uploaded before the next.
    written: Written,
}

/// The pipelines that draw a view's meshes and its shadow maps: meshes as they are, or skinned
/// ones bent by a pose.
struct MeshPipelines {
    /// For meshes showing only the side their triangles face, then for double-sided ones, each
    /// as they are, then mirrored, whose triangles wind the other way.
    opaque: [[wgpu::RenderPipeline; 2]; 2],
    /// For blended draws, as they are and then mirrored, in each of [`Blend::ALL`]: showing
    /// both sides, tested against the view's depth and not writing it.
    blended: [[wgpu::RenderPipeline; 4]; 2],
    /// Draws meshes into a shadow map: every side of them, and no colors.
    shadow: wgpu::RenderPipeline,
    /// The same into a sun's shadow map, where what's nearer the sun than the map begins is
    /// drawn where it begins.
    sun: wgpu::RenderPipeline,
}

/// What draws meshes as they are, and a view's sky, made when a frame first has a 3D view: so a
/// game with none, as most are, compiles neither shader and makes none of their pipelines, which
/// was most of what making a renderer took.
struct Plain {
    pipelines: MeshPipelines,
    /// What those, and the ones for meshes bent by a pose, are made of: the mesh shader, and the
    /// shadow maps'.
    shaders: [wgpu::ShaderModule; 2],
    /// For a view's sky: one triangle over the view, at the far end of its depth, where nothing
    /// is nearer, writing no depth.
    sky: wgpu::RenderPipeline,
}

/// What draws skinned meshes bent by a pose, made when a frame first draws one, so a game
/// that draws none holds none of it, and needs nothing of its GPU for it.
struct Posed {
    pipelines: MeshPipelines,
    layout: wgpu::BindGroupLayout,
    /// The frame's joints, the canvas's `joints`, three rows each.
    buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

/// What draws the meshes of 3D views.
struct MeshRenderer {
    /// For meshes as they are, and a view's sky, once a frame has had a 3D view.
    plain: Option<Plain>,
    /// For skinned meshes bent by a pose, once one has been drawn.
    posed: Option<Posed>,
    texture_layout: wgpu::BindGroupLayout,
    target_format: wgpu::TextureFormat,
    views_layout: wgpu::BindGroupLayout,
    /// Each view's [`ViewUniform`], `view_stride` bytes apart.
    views_buffer: wgpu::Buffer,
    views_bind_group: wgpu::BindGroup,
    view_stride: u64,
    /// Each mesh drawn's [`Instance`], in the order they draw.
    instance_buffer: wgpu::Buffer,
    /// The most recently used last.
    depth_textures: Vec<DepthTexture>,
    /// What every mesh's corners and triangles are in.
    buffers: MeshBuffers,
    /// Each of their arenas' buffers, as a frame draws them.
    arenas: Vec<ArenaBuffers>,
    /// The quad billboards are drawn as.
    billboard: Mesh,
    /// Each view's [`ViewUniform`], as they're uploaded.
    views: Vec<u8>,
    /// What works out the order each view's meshes draw in, as they're uploaded.
    order: MeshOrder,
    /// The instances, in the order they draw, as they're uploaded.
    instances: Vec<Instance>,
    /// Each draw call of meshes, the views' in turn.
    runs: Vec<MeshRun>,
    /// Each view's draw calls, in `runs`.
    view_runs: Vec<Range<usize>>,
    /// The instances of the meshes out of sight that cast shadows, in the order they draw, for
    /// the views that have shadow maps, which come after the rest in the instance buffer.
    shadow_instances: Vec<Instance>,
    /// Each draw call of those into shadow maps, the views' in turn, of the canvas's
    /// `shadow_draws`.
    shadow_runs: Vec<MeshRun>,
    /// Each view's draw calls of those, in `shadow_runs`: none for a view without shadow maps.
    view_shadow_runs: Vec<Range<usize>>,
    /// Which of a view's lights light it, as each view's uniform is made.
    lights: Vec<u32>,
    /// Which of those have shadows, and the first shadow map of each.
    shadowed: Vec<(u32, u32)>,
    shadow_layout: wgpu::BindGroupLayout,
    /// What maps the world onto each shadow map drawn this frame, the views' in turn, a view's
    /// lights' and then its sun's, `shadow_stride` bytes apart.
    shadow_buffer: wgpu::Buffer,
    shadow_bind_group: wgpu::BindGroup,
    shadow_stride: u64,
    /// The same, as they're uploaded.
    shadow_views: Vec<u8>,
    /// Each view's lights' shadow maps, among all those drawn this frame.
    view_shadows: Vec<Range<u32>>,
    /// Each view's sun's shadow map among them, if its sun casts shadows.
    view_suns: Vec<Option<u32>>,
    /// What each shadow map drawn this frame takes in, in the order of `shadow_views`.
    map_sights: Vec<MapSight>,
    /// Each of those maps' draw calls, the maps' in turn: of its view's meshes in sight that cast
    /// shadows and reach into what it takes in, and then of those out of sight.
    map_runs: Vec<MeshRun>,
    /// Each map's draw calls in `map_runs`: of meshes in sight, of the canvas's `mesh_draws`,
    /// then of those out of sight, of its `shadow_draws`.
    map_view_runs: Vec<[Range<usize>; 2]>,
    /// The instances of the draw calls a map takes in only some meshes of, those it does, which
    /// come after every other in the instance buffer.
    map_instances: Vec<Instance>,
    /// A view's meshes that cast shadows, as what its maps draw is worked out.
    casters: Casters,
    /// Whether a light reaches each of those meshes' boxes, as its maps are worked out.
    near: Vec<bool>,
    /// How many meshes shadow maps have drawn since [`Renderer::begin_frame`], each once for
    /// each map that drew it.
    shadow_meshes: u32,
    /// The shadow maps every view's lights draw into in turn, and then reads.
    shadow_maps: ShadowMaps,
    /// The shadow map every view's sun draws into in turn, and then reads. Until a sun casts
    /// shadows, it's a single texel, which nothing reads.
    sun_map: wgpu::TextureView,
    sun_map_made: bool,
    /// Compares a depth with a shadow map's nearest texel.
    shadow_sampler: wgpu::Sampler,
}

/// A depth texture `size` texels across and down, for a sun's shadow map.
fn sun_map_texture(device: &wgpu::Device, size: u32) -> wgpu::TextureView {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("sun's shadow map"),
        size: wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: DEPTH_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    texture.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2),
        ..Default::default()
    })
}

/// A view's shadow maps: the layers of one depth texture. Until a light has shadows, it's a
/// single texel, which nothing reads.
struct ShadowMaps {
    /// Every layer, as views read them.
    all: wgpu::TextureView,
    /// Each layer, to draw into.
    layers: Vec<wgpu::TextureView>,
}

impl ShadowMaps {
    /// `layers` maps, each `size` texels across and down.
    fn new(device: &wgpu::Device, size: u32, layers: u32) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("shadow maps"),
            size: wgpu::Extent3d {
                width: size,
                height: size,
                depth_or_array_layers: layers,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let all = texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        let layer = |layer| {
            texture.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2),
                base_array_layer: layer,
                array_layer_count: Some(1),
                ..Default::default()
            })
        };
        Self {
            all,
            layers: (0..layers).map(layer).collect(),
        }
    }

    /// Whether they're maps to draw into yet.
    fn are_made(&self) -> bool {
        self.layers.len() == Light::SHADOW_MAPS
    }
}

/// Meshes drawn in one draw call, as instances of one mesh.
struct MeshRun {
    /// Where their instances are in the instance buffer.
    instances: Range<u32>,
    /// One of them, in the canvas's `mesh_draws`, or its `shadow_draws`, whose mesh, texture and
    /// way round they share.
    draw: u32,
}

/// A box round a mesh in the world, by its middle and how far it reaches from there along each
/// axis, as [`placed_box`] gives, or `None` for one that isn't numbers.
type Placed = Option<([f32; 3], [f32; 3])>;

/// A view's draw calls of meshes that cast shadows, and the box round each of their meshes in
/// the world, worked out once for all the view's shadow maps. Kept from frame to frame for what
/// it allocates.
#[derive(Default)]
struct Casters {
    calls: Vec<CasterCall>,
    /// The boxes of the calls whose mesh has one, each call's one after another.
    boxes: Vec<Placed>,
}

/// A draw call of meshes that cast shadows.
struct CasterCall {
    /// Where its instances are in the instance buffer.
    instances: Range<u32>,
    /// One of them, in the canvas's `mesh_draws` or `shadow_draws`.
    draw: u32,
    /// Where its meshes' boxes begin in [`Casters::boxes`], or `None` for a mesh with no box,
    /// which every map draws.
    boxes: Option<u32>,
    /// Whether its meshes were drawn in sight untested ([`MeshDraw::untested`]), which a sun's
    /// map draws whole, untested too: the GPU leaves out what's outside the map for less than
    /// working out and testing each one's box costs, and copying those taken in.
    whole_into_sun: bool,
}

impl Casters {
    fn clear(&mut self) {
        self.calls.clear();
        self.boxes.clear();
    }

    /// Adds those of `runs` that cast shadows, each the draws' at its `draw` in `draws`, whose
    /// instances are in `instances`, which begin `offset` into the instance buffer. Those drawn
    /// in sight untested have boxes only if the view has `light_maps`, which test them: a sun's
    /// map doesn't.
    fn add(
        &mut self,
        runs: &[MeshRun],
        draws: &[MeshDraw],
        (instances, offset): (&[Instance], u32),
        light_maps: bool,
    ) {
        for run in runs {
            let draw = &draws[run.draw as usize];
            let Some(mesh) = draw.mesh.as_ref().filter(|_| draw.casts_shadow) else {
                continue;
            };
            let Range { start, end } = run.instances.clone();
            let these = &instances[(start - offset) as usize..(end - offset) as usize];
            let first = self.boxes.len() as u32;
            let boxes = if draw.untested && !light_maps {
                None
            } else if draw.posed {
                // Bent by a pose, each is in the box its instance holds, not its mesh's. One
                // with no box is taken in, as one whose box isn't numbers.
                self.boxes.extend(these.iter().map(|instance| {
                    let bounds = instance.posed_bounds()?;
                    placed_box(&bounds, &instance.transform())
                }));
                Some(first)
            } else {
                // A mesh written since it was made was measured as it was drawn, by its
                // view's sight.
                mesh.bounds().map(|bounds| {
                    let placed = |instance: &Instance| placed_box(&bounds, &instance.transform());
                    self.boxes.extend(these.iter().map(placed));
                    first
                })
            };
            self.calls.push(CasterCall {
                instances: run.instances.clone(),
                draw: run.draw,
                boxes,
                whole_into_sun: draw.untested,
            });
        }
    }
}

/// Works out the draw calls of `calls` into the shadow map that takes in `sight`, onto `runs`,
/// and returns how many meshes they draw. A call whose meshes the map all takes in draws from
/// where its instances are, and one it takes in none of isn't drawn. For one it takes in some
/// of, those are copied onto `chosen`, which begins `after` into the instance buffer, from
/// `instances`, which begin `offset` into it, and drawn from there. `near` says of each of
/// `boxes` whether the map's light reaches it, which is worked out once for all the light's
/// maps; a sun's map has none, and draws a call drawn in sight untested whole.
fn map_calls(
    sight: &MapSight,
    calls: &[CasterCall],
    (boxes, near): (&[Placed], Option<&[bool]>),
    (instances, offset): (&[Instance], u32),
    (chosen, after): (&mut Vec<Instance>, u32),
    runs: &mut Vec<MeshRun>,
) -> u32 {
    let mut meshes = 0;
    for call in calls {
        let Range { start, end } = call.instances.clone();
        let whole = |runs: &mut Vec<MeshRun>| {
            runs.push(MeshRun {
                instances: start..end,
                draw: call.draw,
            });
            end - start
        };
        let into_sun = sight.light().is_none();
        let Some(first_box) = call.boxes.filter(|_| !(into_sun && call.whole_into_sun)) else {
            meshes += whole(runs);
            continue;
        };
        let these = first_box as usize..(first_box + end - start) as usize;
        let near = near.map(|near| &near[these.clone()]);
        let boxes = &boxes[these];
        // A box that isn't numbers is taken in, as nothing can be said of it.
        let takes_in = |i: usize| {
            near.is_none_or(|near| near[i])
                && boxes[i].is_none_or(|(middle, reach)| sight.sees(middle, reach))
        };
        // Until one is left out, nothing is copied.
        let Some(first_out) = (0..boxes.len()).position(|i| !takes_in(i)) else {
            meshes += whole(runs);
            continue;
        };
        let instances = &instances[(start - offset) as usize..(end - offset) as usize];
        let first_chosen = chosen.len();
        chosen.extend_from_slice(&instances[..first_out]);
        let rest = (first_out + 1..boxes.len()).filter(|&i| takes_in(i));
        chosen.extend(rest.map(|i| instances[i]));
        let count = (chosen.len() - first_chosen) as u32;
        if count > 0 {
            let first = after + first_chosen as u32;
            runs.push(MeshRun {
                instances: first..first + count,
                draw: call.draw,
            });
            meshes += count;
        }
    }
    meshes
}

struct DepthTexture {
    size: [u32; 2],
    view: wgpu::TextureView,
}

impl Renderer {
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target_format: wgpu::TextureFormat,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("quad.wgsl"));

        let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("globals"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let globals_buffer = create_buffer(
            device,
            "globals",
            wgpu::BufferUsages::UNIFORM,
            size_of::<Globals>() as u64,
        );
        let globals_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("globals"),
            layout: &globals_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: globals_buffer.as_entire_binding(),
            }],
        });

        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("texture"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("nearest"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        let smooth_sampler = device.create_sampler(&smooth_sampling());

        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("quad"),
            bind_group_layouts: &[Some(&globals_layout), Some(&texture_layout)],
            immediate_size: 0,
        });
        // The shader gives premultiplied colors, which every mode blends.
        let pipelines = Blend::ALL.map(|blend| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("quad"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: size_of::<Vertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![
                            0 => Float32x2,
                            1 => Float32x2,
                            2 => Unorm8x4,
                        ],
                    })],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: target_format,
                        blend: Some(blend.state()),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        });

        let white = create_texture(device, queue, [1, 1], &[&[255; 4]]);
        let white = bind_texture(device, &texture_layout, &sampler, &white);

        let vertex_buffer = create_buffer(
            device,
            "canvas vertices",
            wgpu::BufferUsages::VERTEX,
            u64::from(INITIAL_QUADS) * 4 * size_of::<Vertex>() as u64,
        );

        let meshes = MeshRenderer::new(device, queue, target_format, &texture_layout);
        Self {
            pipelines,
            target_format,
            globals_buffer,
            globals_bind_group,
            texture_layout,
            sampler,
            smooth_sampler,
            #[cfg(feature = "models")]
            wrapped_samplers: Vec::new(),
            #[cfg(feature = "models")]
            model_textures: HashMap::new(),
            #[cfg(feature = "models")]
            model_textures_room: MODEL_TEXTURES_ROOM,
            white,
            vertex_buffer,
            index_buffer: create_index_buffer(device, INITIAL_QUADS),
            index_quads: INITIAL_QUADS,
            meshes,
            viewports: Vec::new(),
            written: Written::default(),
        }
    }

    /// The format of the targets this renderer renders to.
    #[cfg_attr(not(feature = "egui"), expect(dead_code))]
    pub fn target_format(&self) -> wgpu::TextureFormat {
        self.target_format
    }

    /// What meshes keep their corners and triangles in.
    pub fn mesh_buffers(&self) -> &MeshBuffers {
        &self.meshes.buffers
    }

    /// Begins counting what a frame's rendering draws: [`shadow_meshes`](Self::shadow_meshes)
    /// counts from here, whichever canvases are rendered.
    pub fn begin_frame(&mut self) {
        self.meshes.shadow_meshes = 0;
    }

    /// How many meshes the canvases rendered since [`begin_frame`](Self::begin_frame) drew into
    /// shadow maps, each once for each map that drew it: those that cast shadows, less those
    /// wholly outside what a map takes in.
    pub fn shadow_meshes(&self) -> u32 {
        self.meshes.shadow_meshes
    }

    /// Uploads tightly packed RGBA8 pixels (sRGB) as a texture, which can be written again
    /// ([`Texture::write`]).
    pub fn create_texture(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Texture {
        let texture = create_texture(device, queue, [width, height], &[rgba]);
        self.of_pixels(device, &self.sampler, texture, false)
    }

    /// Uploads `rgba` as [`create_texture`](Self::create_texture) does, as a smooth texture:
    /// with its mipmap levels ([`smooth_levels`]), and filtered between its texels and between
    /// those.
    pub fn create_smooth_texture(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Texture {
        let levels = smooth_levels(rgba, [width, height]);
        let levels: Vec<&[u8]> = levels.iter().map(Vec::as_slice).collect();
        let texture = create_texture(device, queue, [width, height], &levels);
        self.of_pixels(device, &self.smooth_sampler, texture, true)
    }

    /// Wraps `texture`, of pixels, as a texture sampled by `sampler` that can be written again,
    /// what's written uploaded before the next canvas is rendered: `smooth` if it has a smooth
    /// texture's levels, which writing it then makes again.
    fn of_pixels(
        &self,
        device: &wgpu::Device,
        sampler: &wgpu::Sampler,
        texture: wgpu::Texture,
        smooth: bool,
    ) -> Texture {
        let (bind_group, gui_view) = bind_view(device, &self.texture_layout, sampler, &texture);
        Texture::of_pixels(bind_group, gui_view, texture, self.written.clone(), smooth)
    }

    /// Uploads `rgba` as [`create_texture`](Self::create_texture) does, sampled by `address`
    /// across and down where texture coordinates leave it, as model files' textures may be.
    #[cfg(feature = "models")]
    pub fn create_wrapped_texture(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        [width, height]: [u32; 2],
        rgba: &[u8],
        address: [wgpu::AddressMode; 2],
    ) -> Texture {
        let clamped = [wgpu::AddressMode::ClampToEdge; 2];
        let sampler = if address == clamped {
            &self.sampler
        } else {
            let index = match self
                .wrapped_samplers
                .iter()
                .position(|(a, _)| *a == address)
            {
                Some(index) => index,
                None => {
                    let [address_mode_u, address_mode_v] = address;
                    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
                        label: Some("nearest, wrapped"),
                        address_mode_u,
                        address_mode_v,
                        mag_filter: wgpu::FilterMode::Nearest,
                        min_filter: wgpu::FilterMode::Nearest,
                        ..Default::default()
                    });
                    self.wrapped_samplers.push((address, sampler));
                    self.wrapped_samplers.len() - 1
                }
            };
            &self.wrapped_samplers[index].1
        };
        let texture = create_texture(device, queue, [width, height], &[rgba]);
        self.of_pixels(device, sampler, texture, false)
    }

    /// The texture a model file made of the image `key` tells, while a model holds it.
    #[cfg(feature = "models")]
    pub fn model_texture(&self, key: &TextureKey) -> Option<Texture> {
        self.model_textures.get(key)?.upgrade()
    }

    /// Keeps `texture`, which a model file made of the image `key` tells, for the next file
    /// storing it, while a model holds it.
    #[cfg(feature = "models")]
    pub fn keep_model_texture(&mut self, key: TextureKey, texture: &Texture) {
        if self.model_textures.len() >= self.model_textures_room {
            self.model_textures.retain(|_, texture| texture.is_alive());
            self.model_textures_room = MODEL_TEXTURES_ROOM.max(2 * self.model_textures.len());
        }
        self.model_textures.insert(key, texture.downgrade());
    }

    /// How many textures of model files are kept track of, and how many of those a model holds.
    #[cfg(all(test, feature = "models"))]
    pub fn model_textures_held(&self) -> [usize; 2] {
        let kept = self.model_textures.values();
        [
            kept.len(),
            kept.filter(|texture| texture.is_alive()).count(),
        ]
    }

    /// What a vector font makes the pages of its glyphs with, and writes glyphs to them by, as
    /// text first needs them.
    pub fn glyph_pages(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> GlyphPages {
        GlyphPages {
            device: device.clone(),
            queue: queue.clone(),
            layout: self.texture_layout.clone(),
            sampler: self.sampler.clone(),
        }
    }

    /// Creates a texture this renderer can both render into and draw with.
    pub fn create_render_target(
        &self,
        device: &wgpu::Device,
        width: u32,
        height: u32,
    ) -> RenderTarget {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("render target"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            // The pipeline only renders to this format.
            format: self.target_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[self.target_format.remove_srgb_suffix()],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let texture = bind_texture(device, &self.texture_layout, &self.sampler, &texture);
        RenderTarget {
            view,
            texture,
            levels: Vec::new(),
        }
    }

    /// Creates a render target as [`create_render_target`](Self::create_render_target) does,
    /// with the mipmap levels of a smooth texture its size, each rendered into through its own
    /// view ([`RenderTarget::levels`]), and filtered where this renderer draws with it.
    #[cfg_attr(not(feature = "egui"), expect(dead_code))]
    pub fn create_smooth_render_target(
        &self,
        device: &wgpu::Device,
        width: u32,
        height: u32,
    ) -> RenderTarget {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("smooth render target"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: level_count([width, height]),
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.target_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[self.target_format.remove_srgb_suffix()],
        });
        let mut levels = (0..texture.mip_level_count()).map(|level| {
            texture.create_view(&wgpu::TextureViewDescriptor {
                base_mip_level: level,
                mip_level_count: Some(1),
                ..Default::default()
            })
        });
        let view = levels.next().expect("a texture has a level");
        let levels = levels.collect();
        let texture = bind_texture(device, &self.texture_layout, &self.smooth_sampler, &texture);
        RenderTarget {
            view,
            texture,
            levels,
        }
    }

    /// Renders `canvas` onto `target`, which is `target_size` pixels: quads in passes of their
    /// own, and between them, each 3D view in a pass of its own with a depth buffer.
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        canvas: &Canvas,
        target: &wgpu::TextureView,
        target_size: [u32; 2],
    ) {
        let clear = canvas.clear_color;
        self.render_cleared(device, queue, canvas, target, target_size, clear);
    }

    /// Renders `canvas` as [`render`](Self::render) does, onto a target that's then drawn as
    /// though opaque: its clear color is opaque, so the target's stays so, and drawing it again
    /// shows its colors as a window would, which ignores alpha.
    pub fn render_opaque(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        canvas: &Canvas,
        target: &wgpu::TextureView,
        target_size: [u32; 2],
    ) {
        let clear = Color {
            a: 1.0,
            ..canvas.clear_color
        };
        self.render_cleared(device, queue, canvas, target, target_size, clear);
    }

    fn render_cleared(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        canvas: &Canvas,
        target: &wgpu::TextureView,
        target_size: [u32; 2],
        clear: Color,
    ) {
        self.written.upload(queue);
        let globals = Globals {
            view_proj: ortho(canvas.width(), canvas.height()),
        };
        queue.write_buffer(&self.globals_buffer, 0, bytemuck::bytes_of(&globals));

        let vertices: &[u8] = bytemuck::cast_slice(&canvas.vertices);
        let quads = canvas.quad_count();
        if quads > 0 {
            ensure_capacity(
                device,
                &mut self.vertex_buffer,
                "canvas vertices",
                vertices.len(),
            );
            queue.write_buffer(&self.vertex_buffer, 0, vertices);
            if quads > self.index_quads {
                self.index_quads = quads.next_power_of_two();
                self.index_buffer = create_index_buffer(device, self.index_quads);
            }
        }
        let canvas_size = [canvas.width(), canvas.height()];
        self.viewports.clear();
        // A view with nothing drawn in it draws nothing, unless it has a sky to show.
        self.viewports.extend(canvas.segments.iter().map(|segment| {
            (!segment.draws.is_empty() || segment.view.sky().is_some())
                .then(|| Viewport::new(segment.view.rect, canvas_size, target_size))
                .flatten()
        }));
        let viewports = &self.viewports;
        let has_3d = viewports.iter().any(Option::is_some);
        if has_3d {
            self.meshes.upload(device, queue, canvas, viewports);
        }
        let depth = has_3d.then(|| self.meshes.depth_view(device, target_size));

        let [r, g, b, a] = clear.to_linear().map(f64::from);
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("frame"),
        });
        let mut load = wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a });
        let mut first_batch = 0;
        for (index, (segment, viewport)) in canvas.segments.iter().zip(viewports).enumerate() {
            let (Some(viewport), Some(depth)) = (viewport, &depth) else {
                continue;
            };
            let before = segment.before_batch as usize;
            self.draw_quads(
                &mut encoder,
                target,
                load,
                &canvas.batches[first_batch..before],
            );
            load = wgpu::LoadOp::Load;
            first_batch = before;
            self.meshes
                .draw_shadows(&mut encoder, index, canvas, &self.white);
            self.meshes.draw(
                &mut encoder,
                target,
                depth,
                index,
                viewport,
                canvas,
                &self.white,
            );
        }
        self.draw_quads(&mut encoder, target, load, &canvas.batches[first_batch..]);
        queue.submit([encoder.finish()]);
    }

    /// Draws `batches` onto `target` in a pass of their own, which begins by `load`ing it.
    fn draw_quads(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        load: wgpu::LoadOp<wgpu::Color>,
        batches: &[Batch],
    ) {
        let mut batches = batches.iter().filter(|batch| !batch.quads.is_empty());
        let first = batches.next();
        if first.is_none() && matches!(load, wgpu::LoadOp::Load) {
            return;
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("canvas"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        let Some(first) = first else {
            return;
        };
        pass.set_bind_group(0, &self.globals_bind_group, &[]);
        pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
        pass.set_index_buffer(self.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
        let mut blend = None;
        for batch in std::iter::once(first).chain(batches) {
            if blend != Some(batch.blend) {
                pass.set_pipeline(&self.pipelines[batch.blend as usize]);
                blend = Some(batch.blend);
            }
            let texture = batch.texture.as_ref().unwrap_or(&self.white);
            pass.set_bind_group(1, texture.bind_group(), &[]);
            pass.draw_indexed(batch.quads.start * 6..batch.quads.end * 6, 0, 0..1);
        }
    }
}

impl MeshRenderer {
    fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target_format: wgpu::TextureFormat,
        texture_layout: &wgpu::BindGroupLayout,
    ) -> Self {
        let views_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("3d views"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: NonZeroU64::new(size_of::<ViewUniform>() as u64),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let shadow_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow map"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: NonZeroU64::new(size_of::<Mat4>() as u64),
                },
                count: None,
            }],
        });
        let shadow_maps = ShadowMaps::new(device, 1, 1);
        let sun_map = sun_map_texture(device, 1);
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shadow maps"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });

        let alignment = u64::from(device.limits().min_uniform_buffer_offset_alignment);
        let shadow_stride = (size_of::<Mat4>() as u64).next_multiple_of(alignment);
        let shadow_buffer = create_buffer(
            device,
            "shadow maps",
            wgpu::BufferUsages::UNIFORM,
            shadow_stride * Light::SHADOW_MAPS as u64,
        );
        let shadow_bind_group = shadow_bind_group(device, &shadow_layout, &shadow_buffer);
        let view_stride = (size_of::<ViewUniform>() as u64).next_multiple_of(alignment);
        let views_buffer = create_buffer(
            device,
            "3d views",
            wgpu::BufferUsages::UNIFORM,
            view_stride * INITIAL_VIEWS,
        );
        let views_bind_group = views_bind_group(
            device,
            &views_layout,
            &views_buffer,
            &shadow_maps,
            &sun_map,
            &shadow_sampler,
        );
        let instance_buffer = create_buffer(
            device,
            "mesh instances",
            wgpu::BufferUsages::VERTEX,
            size_of::<Instance>() as u64 * INITIAL_MESHES,
        );
        let buffers = MeshBuffers::new(device, queue);
        // The first mesh, so it's in the first arena, where billboards are drawn from.
        let billboard = Mesh::new(&buffers, &MeshData::billboard()).expect("a quad can be drawn");
        debug_assert_eq!(billboard.arena(), 0);
        Self {
            plain: None,
            posed: None,
            texture_layout: texture_layout.clone(),
            target_format,
            views_layout,
            views_buffer,
            views_bind_group,
            view_stride,
            instance_buffer,
            depth_textures: Vec::new(),
            buffers,
            arenas: Vec::new(),
            billboard,
            views: Vec::new(),
            order: MeshOrder::default(),
            instances: Vec::new(),
            runs: Vec::new(),
            view_runs: Vec::new(),
            shadow_instances: Vec::new(),
            shadow_runs: Vec::new(),
            view_shadow_runs: Vec::new(),
            lights: Vec::new(),
            shadowed: Vec::new(),
            shadow_layout,
            shadow_buffer,
            shadow_bind_group,
            shadow_stride,
            shadow_views: Vec::new(),
            view_shadows: Vec::new(),
            view_suns: Vec::new(),
            map_sights: Vec::new(),
            map_runs: Vec::new(),
            map_view_runs: Vec::new(),
            map_instances: Vec::new(),
            casters: Casters::default(),
            near: Vec::new(),
            shadow_meshes: 0,
            shadow_maps,
            sun_map,
            sun_map_made: false,
            shadow_sampler,
        }
    }

    /// Writes each view's uniform, and every mesh's instance, for `canvas`'s 3D views placed on
    /// the target at `viewports`, and makes what draws them, the first time: only a frame with a
    /// view on its target comes here.
    fn upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        canvas: &Canvas,
        viewports: &[Option<Viewport>],
    ) {
        if self.plain.is_none() {
            let layouts = [
                &self.views_layout,
                &self.shadow_layout,
                &self.texture_layout,
            ];
            self.plain = Some(Plain::new(device, layouts, self.target_format));
        }
        let stride = self.view_stride as usize;
        let views = &mut self.views;
        views.clear();
        views.resize(stride * viewports.len(), 0);
        let shadow_stride = self.shadow_stride as usize;
        self.shadow_views.clear();
        self.view_shadows.clear();
        self.view_suns.clear();
        self.map_sights.clear();
        for (index, (segment, viewport)) in canvas.segments.iter().zip(viewports).enumerate() {
            let first_map = (self.shadow_views.len() / shadow_stride) as u32;
            let Some(viewport) = viewport else {
                self.view_shadows.push(first_map..first_map);
                self.view_suns.push(None);
                continue;
            };
            let Range { start, end } = segment.lights.clone();
            let lights = &canvas.lights[start as usize..end as usize];
            let (chosen, shadowed) = (&mut self.lights, &mut self.shadowed);
            let (uniform, maps, sun) = view_uniform(segment, viewport, lights, chosen, shadowed);
            let start = index * stride;
            views[start..start + size_of::<ViewUniform>()]
                .copy_from_slice(bytemuck::bytes_of(&uniform));
            let onto_maps = uniform.shadow_maps[..maps as usize].iter();
            for onto_map in onto_maps.chain(sun.then_some(&uniform.sun_map)) {
                let start = self.shadow_views.len();
                self.shadow_views.resize(start + shadow_stride, 0);
                self.shadow_views[start..start + size_of::<Mat4>()]
                    .copy_from_slice(bytemuck::bytes_of(onto_map));
            }
            self.view_shadows.push(first_map..first_map + maps);
            self.view_suns.push(sun.then_some(first_map + maps));
            // What each of those maps takes in, which the meshes outside are left out of.
            let first_sight = self.map_sights.len();
            self.map_sights
                .resize(first_sight + maps as usize, MapSight::EVERYTHING);
            for &(place, first) in self.shadowed.iter() {
                let light = &lights[self.lights[place as usize] as usize];
                for map in (first as usize..).take(light.shadow_maps()) {
                    self.map_sights[first_sight + map] =
                        MapSight::of_light(light, &uniform.shadow_maps[map]);
                }
            }
            if sun {
                self.map_sights.push(MapSight::of_sun(&uniform.sun_map));
            }
        }
        #[cfg(test)]
        if !canvas.maps_leave_out {
            self.map_sights.fill(MapSight::EVERYTHING);
        }
        // The maps are made when a light first has shadows, and the sun's when a sun first
        // does, so a game without any doesn't hold them.
        let mut rebind = false;
        let lights_maps = self.view_shadows.iter().any(|maps| !maps.is_empty());
        if lights_maps && !self.shadow_maps.are_made() {
            let [size, maps] = [Light::SHADOW_RESOLUTION, Light::SHADOW_MAPS as u32];
            self.shadow_maps = ShadowMaps::new(device, size, maps);
            rebind = true;
        }
        if self.view_suns.iter().any(Option::is_some) && !self.sun_map_made {
            self.sun_map = sun_map_texture(device, SunShadows::RESOLUTION);
            self.sun_map_made = true;
            rebind = true;
        }
        let size = self.views_buffer.size();
        ensure_capacity(device, &mut self.views_buffer, "3d views", self.views.len());
        if rebind || self.views_buffer.size() != size {
            self.views_bind_group = views_bind_group(
                device,
                &self.views_layout,
                &self.views_buffer,
                &self.shadow_maps,
                &self.sun_map,
                &self.shadow_sampler,
            );
        }
        queue.write_buffer(&self.views_buffer, 0, &self.views);
        let size = self.shadow_buffer.size();
        let wanted = self.shadow_views.len();
        ensure_capacity(device, &mut self.shadow_buffer, "shadow maps", wanted);
        if self.shadow_buffer.size() != size {
            self.shadow_bind_group =
                shadow_bind_group(device, &self.shadow_layout, &self.shadow_buffer);
        }
        queue.write_buffer(&self.shadow_buffer, 0, &self.shadow_views);

        // Each view's draws of a kind together, so they're one draw call. Until a view's draws
        // aren't in order already, the canvas's instances are uploaded as they are.
        self.instances.clear();
        self.runs.clear();
        self.view_runs.clear();
        // A draw may be a run of meshes, whose instances are one after another.
        let mut in_order = true;
        for segment in &canvas.segments {
            let Range { start, end } = segment.draws.clone();
            let draws = &canvas.mesh_draws[start as usize..end as usize];
            self.order.arrange(draws);
            if !self.order.in_order && in_order {
                in_order = false;
                // Out of order, a view has draws, and those before its first are the views'
                // before it.
                let before = draws.first().map_or(0, |draw| draw.first);
                self.instances
                    .extend_from_slice(&canvas.instances[..before as usize]);
            }
            let first_run = self.runs.len();
            let mut run_start = 0;
            for &run_end in &self.order.ends {
                let instances = if self.order.in_order {
                    // As they are: from the run's first draw's first instance to its last's.
                    let (first, last) = (&draws[run_start as usize], &draws[run_end as usize - 1]);
                    let these = first.first..last.first + last.count;
                    if !in_order {
                        let range = these.start as usize..these.end as usize;
                        self.instances.extend_from_slice(&canvas.instances[range]);
                    }
                    these
                } else {
                    let at = self.instances.len() as u32;
                    for position in run_start..run_end {
                        let draw = &draws[self.order.draw_at(position) as usize];
                        self.instances
                            .extend_from_slice(&canvas.instances[draw.instances()]);
                    }
                    at..self.instances.len() as u32
                };
                self.runs.push(MeshRun {
                    instances,
                    draw: start + self.order.draw_at(run_start),
                });
                run_start = run_end;
            }
            self.view_runs.push(first_run..self.runs.len());
        }
        let instances = if in_order {
            &canvas.instances
        } else {
            &self.instances
        };
        // The meshes out of sight that cast shadows, of the views that have shadow maps, after
        // the rest: a view without them leaves those out altogether.
        self.shadow_instances.clear();
        self.shadow_runs.clear();
        self.view_shadow_runs.clear();
        let after = instances.len() as u32;
        for (index, segment) in canvas.segments.iter().enumerate() {
            let first_run = self.shadow_runs.len();
            let shadowed = !self.view_shadows[index].is_empty() || self.view_suns[index].is_some();
            let Range { start, end } = segment.shadow_draws.clone();
            if shadowed && start < end {
                let draws = &canvas.shadow_draws[start as usize..end as usize];
                self.order.arrange(draws);
                let mut run_start = 0;
                for &run_end in &self.order.ends {
                    let at = after + self.shadow_instances.len() as u32;
                    for position in run_start..run_end {
                        let draw = &draws[self.order.draw_at(position) as usize];
                        self.shadow_instances
                            .extend_from_slice(&canvas.shadow_instances[draw.instances()]);
                    }
                    self.shadow_runs.push(MeshRun {
                        instances: at..after + self.shadow_instances.len() as u32,
                        draw: start + self.order.draw_at(run_start),
                    });
                    run_start = run_end;
                }
            }
            self.view_shadow_runs
                .push(first_run..self.shadow_runs.len());
        }
        // What each shadow map draws: of its view's meshes that cast shadows, those whose boxes
        // reach into what the map takes in, the boxes worked out once for all the view's maps.
        // Most draw calls a map takes in whole or not at all, and those draw from where their
        // instances are already.
        self.map_runs.clear();
        self.map_view_runs.clear();
        self.map_instances.clear();
        let after_shadows = after + self.shadow_instances.len() as u32;
        for index in 0..canvas.segments.len() {
            let lights = self.view_shadows[index].clone();
            let maps = lights.start..lights.end + u32::from(self.view_suns[index].is_some());
            if maps.is_empty() {
                continue;
            }
            self.casters.clear();
            let in_sight = &self.runs[self.view_runs[index].clone()];
            // Only a light's maps test what was drawn in sight untested.
            let light_maps = !lights.is_empty();
            let shown = (instances.as_slice(), 0);
            self.casters
                .add(in_sight, &canvas.mesh_draws, shown, light_maps);
            let seen = self.casters.calls.len();
            let out_of_sight = &self.shadow_runs[self.view_shadow_runs[index].clone()];
            let unseen = (&self.shadow_instances[..], after);
            self.casters
                .add(out_of_sight, &canvas.shadow_draws, unseen, light_maps);
            let (seen, unseen_calls) = self.casters.calls.split_at(seen);
            let boxes = &self.casters.boxes;
            // The light whose range `near` says each box is within. A light's maps come one
            // after another, so it's worked out once for each light, not for each map.
            let mut reached = None;
            for map in maps {
                let sight = &self.map_sights[map as usize];
                if sight.light().is_some() && reached != sight.light() {
                    let reaches = |placed: &Placed| {
                        placed.is_none_or(|(middle, reach)| sight.reaches(middle, reach))
                    };
                    self.near.clear();
                    self.near.extend(boxes.iter().map(reaches));
                    reached = sight.light();
                }
                let boxes = (&boxes[..], sight.light().map(|_| &self.near[..]));
                let (runs, chosen) = (&mut self.map_runs, &mut self.map_instances);
                let first = runs.len();
                let into = (&mut *chosen, after_shadows);
                self.shadow_meshes += map_calls(sight, seen, boxes, (instances, 0), into, runs);
                let middle = runs.len();
                let into = (&mut *chosen, after_shadows);
                self.shadow_meshes += map_calls(sight, unseen_calls, boxes, unseen, into, runs);
                self.map_view_runs.push([first..middle, middle..runs.len()]);
            }
        }
        debug_assert_eq!(self.map_view_runs.len(), self.map_sights.len());
        let instances: &[u8] = bytemuck::cast_slice(instances);
        let shadow_instances: &[u8] = bytemuck::cast_slice(&self.shadow_instances);
        let map_instances: &[u8] = bytemuck::cast_slice(&self.map_instances);
        ensure_capacity(
            device,
            &mut self.instance_buffer,
            "mesh instances",
            instances.len() + shadow_instances.len() + map_instances.len(),
        );
        queue.write_buffer(&self.instance_buffer, 0, instances);
        let mut offset = instances.len() as u64;
        for more in [shadow_instances, map_instances] {
            if !more.is_empty() {
                queue.write_buffer(&self.instance_buffer, offset, more);
            }
            offset += more.len() as u64;
        }
        // The joints of what's drawn bent by a pose, and what draws it, made the first time.
        if let Some(plain) = self.plain.as_ref().filter(|_| !canvas.joints.is_empty()) {
            let (shaders, format) = (&plain.shaders, self.target_format);
            let layouts = [
                &self.views_layout,
                &self.shadow_layout,
                &self.texture_layout,
            ];
            let posed = self
                .posed
                .get_or_insert_with(|| Posed::new(device, shaders, layouts, format));
            let joints: &[u8] = bytemuck::cast_slice(&canvas.joints);
            let size = posed.buffer.size();
            ensure_capacity(device, &mut posed.buffer, "joints", joints.len());
            if posed.buffer.size() != size {
                posed.bind_group = joints_bind_group(device, &posed.layout, &posed.buffer);
            }
            queue.write_buffer(&posed.buffer, 0, joints);
        }
        // Meshes written since a frame last drew them get their vertices, each once.
        let drawn = self
            .runs
            .iter()
            .map(|run| &canvas.mesh_draws[run.draw as usize]);
        let shaded = (self.shadow_runs.iter()).map(|run| &canvas.shadow_draws[run.draw as usize]);
        for draw in drawn.chain(shaded) {
            if let Some(mesh) = &draw.mesh {
                mesh.upload();
            }
        }
        self.buffers.buffers(&mut self.arenas);
    }

    /// Draws `runs`, each the draws' at `runs[i].draw` in `draws`, onto `pass`, a draw call each.
    /// The runs that look alike, one after another, bind nothing between them: `bind` binds the
    /// pipeline and textures for the first draw of each, unless it says to leave them out, and
    /// their arena's buffers are bound if they aren't.
    fn draw_runs(
        &self,
        pass: &mut wgpu::RenderPass,
        runs: &[MeshRun],
        draws: &[MeshDraw],
        bound_arena: &mut Option<u32>,
        mut bind: impl FnMut(&mut wgpu::RenderPass, &MeshDraw) -> bool,
    ) {
        let mut at = 0;
        while at < runs.len() {
            let draw = &draws[runs[at].draw as usize];
            let look = draw.look();
            let alike = runs[at + 1..]
                .iter()
                .take_while(|run| draws[run.draw as usize].look() == look)
                .count();
            let these = &runs[at..at + 1 + alike];
            at += these.len();
            if !bind(pass, draw) {
                continue;
            }
            let mesh = draw.mesh.as_ref().unwrap_or(&self.billboard);
            if *bound_arena != Some(mesh.arena()) {
                let arena = &self.arenas[mesh.arena() as usize];
                pass.set_vertex_buffer(0, arena.vertices.slice(..));
                pass.set_index_buffer(arena.indices.slice(..), wgpu::IndexFormat::Uint32);
                // Its corners' joints and weights, which only a mesh bent by a pose reads.
                if let Some(skin) = &arena.skin {
                    pass.set_vertex_buffer(2, skin.slice(..));
                }
                *bound_arena = Some(mesh.arena());
            }
            for run in these {
                let draw = &draws[run.draw as usize];
                let mesh = draw.mesh.as_ref().unwrap_or(&self.billboard);
                pass.draw_indexed(mesh.indices(), mesh.base_vertex(), run.instances.clone());
            }
        }
    }

    /// A depth buffer for a target of `size`, made the first time a target of that size draws a
    /// 3D view, and kept while it's among the last few sizes used.
    fn depth_view(&mut self, device: &wgpu::Device, size: [u32; 2]) -> wgpu::TextureView {
        let texture = match self.depth_textures.iter().position(|t| t.size == size) {
            Some(index) => self.depth_textures.remove(index),
            None => {
                let texture = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("depth"),
                    size: wgpu::Extent3d {
                        width: size[0],
                        height: size[1],
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: DEPTH_FORMAT,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                });
                let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
                DepthTexture { size, view }
            }
        };
        if self.depth_textures.len() == DEPTH_TEXTURES {
            self.depth_textures.remove(0);
        }
        let view = texture.view.clone();
        self.depth_textures.push(texture);
        view
    }

    /// Draws the shadow maps of the `index`th of `canvas`'s 3D views, as uploaded: for each, in
    /// a pass of its own, the view's meshes that cast shadows, those out of its sight too, as its
    /// light sees them, and as its sun does, if its sun casts shadows, but for those wholly
    /// outside what the map takes in ([`MapSight`]). The maps are the same ones for every view,
    /// so a view's are drawn just before it is.
    fn draw_shadows(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        index: usize,
        canvas: &Canvas,
        white: &Texture,
    ) {
        // Made by `upload`, which a frame with a view runs first.
        let Some(plain) = &self.plain else {
            return;
        };
        let maps = self.view_shadows[index].clone();
        let layers = self.shadow_maps.layers.iter();
        let lights = maps.zip(layers).map(|(map, layer)| (map, layer, false));
        let sun = self.view_suns[index].map(|map| (map, &self.sun_map, true));
        for (map, into, of_sun) in lights.chain(sun) {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(if of_sun {
                    "sun's shadow map"
                } else {
                    "shadow map"
                }),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: into,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            let offset = (u64::from(map) * self.shadow_stride) as u32;
            pass.set_bind_group(0, &self.shadow_bind_group, &[offset]);
            pass.set_vertex_buffer(1, self.instance_buffer.slice(..));
            let (mut bound, mut arena, mut pipeline) = (None, None, None);
            // Meshes that cast shadows, which a call's draws all do or don't, as they look
            // alike.
            let mut bind = |pass: &mut wgpu::RenderPass, draw: &MeshDraw| {
                if draw.mesh.is_none() || !draw.casts_shadow {
                    return false;
                }
                if pipeline != Some(draw.posed) {
                    let pipelines = match self.posed.as_ref().filter(|_| draw.posed) {
                        Some(posed) => {
                            pass.set_bind_group(2, &posed.bind_group, &[]);
                            &posed.pipelines
                        }
                        None => &plain.pipelines,
                    };
                    pass.set_pipeline(if of_sun {
                        &pipelines.sun
                    } else {
                        &pipelines.shadow
                    });
                    pipeline = Some(draw.posed);
                }
                let texture = draw.texture.as_ref().unwrap_or(white);
                if bound != Some(texture.id()) {
                    pass.set_bind_group(1, texture.bind_group(), &[]);
                    bound = Some(texture.id());
                }
                true
            };
            let [in_sight, out_of_sight] = self.map_view_runs[map as usize].clone();
            let runs = &self.map_runs[in_sight];
            self.draw_runs(&mut pass, runs, &canvas.mesh_draws, &mut arena, &mut bind);
            let runs = &self.map_runs[out_of_sight];
            self.draw_runs(&mut pass, runs, &canvas.shadow_draws, &mut arena, &mut bind);
        }
    }

    /// Draws the meshes of the `index`th of `canvas`'s 3D views, as uploaded, onto `target` at
    /// `viewport`, in a pass of its own that keeps what's on the target and clears `depth`; and
    /// its sky, if it has one, after its opaque meshes and before those that blend.
    #[expect(clippy::too_many_arguments)]
    fn draw(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        depth: &wgpu::TextureView,
        index: usize,
        viewport: &Viewport,
        canvas: &Canvas,
        white: &Texture,
    ) {
        // Made by `upload`, which a frame with a view runs first.
        let Some(plain) = &self.plain else {
            return;
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("3d view"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        let [x, y, width, height] = viewport.pixels;
        pass.set_viewport(x as f32, y as f32, width as f32, height as f32, 0.0, 1.0);
        pass.set_scissor_rect(x, y, width, height);
        let offset = (index as u64 * self.view_stride) as u32;
        pass.set_bind_group(0, &self.views_bind_group, &[offset]);
        pass.set_vertex_buffer(1, self.instance_buffer.slice(..));
        let mut pipeline = None;
        // The textures bound, by their IDs, which draws that look alike share.
        let (mut bound, mut arena) = (None, None);
        let mut sky = canvas.segments[index].view.sky().is_some();
        let draw_sky = |pass: &mut wgpu::RenderPass| {
            pass.set_pipeline(&plain.sky);
            pass.draw(0..3, 0..1);
        };
        let bind = |pass: &mut wgpu::RenderPass, draw: &MeshDraw| {
            if sky && draw.blend.is_some() {
                draw_sky(pass);
                (sky, pipeline, bound) = (false, None, None);
            }
            let wanted = (draw.double_sided, draw.mirrored, draw.blend, draw.posed);
            if pipeline != Some(wanted) {
                let pipelines = match self.posed.as_ref().filter(|_| draw.posed) {
                    Some(posed) => {
                        pass.set_bind_group(3, &posed.bind_group, &[]);
                        &posed.pipelines
                    }
                    None => &plain.pipelines,
                };
                match draw.blend {
                    Some(blend) => {
                        let index = Blend::ALL.iter().position(|&b| b == blend).unwrap_or(0);
                        pass.set_pipeline(&pipelines.blended[usize::from(draw.mirrored)][index]);
                    }
                    None => {
                        let [sides, winding] = [draw.double_sided, draw.mirrored].map(usize::from);
                        pass.set_pipeline(&pipelines.opaque[sides][winding]);
                    }
                }
                pipeline = Some(wanted);
            }
            let texture = draw.texture.as_ref().unwrap_or(white);
            let emission = draw.emission_texture.as_ref().unwrap_or(white);
            if bound != Some([texture.id(), emission.id()]) {
                pass.set_bind_group(1, texture.bind_group(), &[]);
                pass.set_bind_group(2, emission.bind_group(), &[]);
                bound = Some([texture.id(), emission.id()]);
            }
            true
        };
        let runs = &self.runs[self.view_runs[index].clone()];
        self.draw_runs(&mut pass, runs, &canvas.mesh_draws, &mut arena, bind);
        if sky {
            draw_sky(&mut pass);
        }
    }
}

impl MeshPipelines {
    /// The pipelines for meshes as they are, of the mesh shader and the shadow maps' and the
    /// layouts of a view, a shadow map and a texture; or with `joints`, the layout of a
    /// frame's joints, those for skinned meshes bent by a pose, which each shader's `vs_posed`
    /// places.
    fn new(
        device: &wgpu::Device,
        [shader, shadow_shader]: &[wgpu::ShaderModule; 2],
        [views_layout, shadow_layout, texture_layout]: [&wgpu::BindGroupLayout; 3],
        joints: Option<&wgpu::BindGroupLayout>,
        target_format: wgpu::TextureFormat,
    ) -> Self {
        use wgpu::VertexFormat::{Float32x3, Float32x4, Uint8x4, Uint32, Unorm8x4};
        let groups = usize::from(joints.is_some());
        // A mesh's texture, then the texture its emission is multiplied by, then the joints.
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mesh"),
            bind_group_layouts: &[
                Some(views_layout),
                Some(texture_layout),
                Some(texture_layout),
                joints,
            ][..3 + groups],
            immediate_size: 0,
        });
        let vertex_attributes = wgpu::vertex_attr_array![
            0 => Float32x3,
            1 => Float32x3,
            2 => Float32x2,
            3 => Unorm8x4,
        ];
        let instance_attributes = wgpu::vertex_attr_array![
            4 => Float32x3,
            5 => Float32x3,
            6 => Float32x3,
            7 => Float32x3,
            8 => Float32x3,
            9 => Float32x3,
            10 => Float32x3,
            11 => Float32x4,
            12 => Unorm8x4,
            13 => Unorm8x4,
            14 => Unorm8x4,
            15 => Float32,
        ];
        // Sixteen attributes, the most a device is sure to take: a mesh's instance can hold
        // nothing more. The instance of a mesh bent by a pose has where its joints begin in place
        // of what moves its normals ([`Instance::posed`]), and its corners have their joints and
        // weights beside them, and it never tiles, so it leaves its `tile` out: fifteen.
        let attribute = |offset, shader_location, format| wgpu::VertexAttribute {
            format,
            offset,
            shader_location,
        };
        let posed_attributes = [
            attribute(0, 4, Float32x3),
            attribute(12, 5, Float32x3),
            attribute(24, 6, Float32x3),
            attribute(36, 7, Float32x3),
            attribute(48, 8, Uint32),
            attribute(84, 11, Float32x4),
            attribute(100, 12, Unorm8x4),
            attribute(104, 13, Unorm8x4),
            attribute(108, 14, Unorm8x4),
        ];
        let skin_attributes = [attribute(0, 9, Uint8x4), attribute(4, 10, Unorm8x4)];
        let vertices = wgpu::VertexBufferLayout {
            array_stride: size_of::<GpuVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &vertex_attributes,
        };
        let instances = wgpu::VertexBufferLayout {
            array_stride: size_of::<Instance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &instance_attributes,
        };
        let posed_instances = wgpu::VertexBufferLayout {
            attributes: &posed_attributes,
            ..instances.clone()
        };
        let skin = wgpu::VertexBufferLayout {
            array_stride: size_of::<SkinVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &skin_attributes,
        };
        let plain = [Some(vertices.clone()), Some(instances)];
        let posed = [Some(vertices), Some(posed_instances), Some(skin)];
        let buffers: &[Option<wgpu::VertexBufferLayout>] =
            if joints.is_some() { &posed } else { &plain };
        let [vs, vs_sun] = if joints.is_some() {
            ["vs_posed", "vs_posed_sun"]
        } else {
            ["vs_main", "vs_sun"]
        };
        // Opaque meshes write the depth they're at; blended ones are only hidden by it, so what's
        // behind a blended one still shows through it, and blend premultiplied colors from
        // `fs_blended`.
        let pipeline = |front_face, cull_mode, blend: Option<Blend>| {
            // What a blended pixel fades to in fog: see `fades_to` in `mesh.wgsl`.
            let fades_to = match blend {
                Some(Blend::Add | Blend::Screen) => 1.0,
                Some(Blend::Multiply) => 2.0,
                _ => 0.0,
            };
            let constants = [("fades_to", fades_to)];
            let fragment_options = wgpu::PipelineCompilationOptions {
                constants: if blend.is_some() { &constants } else { &[] },
                ..Default::default()
            };
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(if blend.is_some() {
                    "blended mesh"
                } else {
                    "mesh"
                }),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: shader,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers,
                },
                primitive: wgpu::PrimitiveState {
                    front_face,
                    cull_mode,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(blend.is_none()),
                    depth_compare: Some(wgpu::CompareFunction::Less),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: shader,
                    entry_point: Some(if blend.is_some() {
                        "fs_blended"
                    } else {
                        "fs_main"
                    }),
                    compilation_options: fragment_options,
                    targets: &[Some(wgpu::ColorTargetState {
                        format: target_format,
                        blend: blend.map(Blend::state),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        // Mirrored meshes' triangles face the other way round their corners, which also tells
        // the shader which side of a double-sided mesh shows.
        let opaque = [Some(wgpu::Face::Back), None].map(|cull_mode| {
            [wgpu::FrontFace::Ccw, wgpu::FrontFace::Cw]
                .map(|front| pipeline(front, cull_mode, None))
        });
        // A blended mesh shows both its sides, and which is its front still tells the shader
        // which way it faces the light, so a mirrored one winds the other way here too.
        let blended = [wgpu::FrontFace::Ccw, wgpu::FrontFace::Cw]
            .map(|front| Blend::ALL.map(|blend| pipeline(front, None, Some(blend))));

        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("shadow map"),
            bind_group_layouts: &[Some(shadow_layout), Some(texture_layout), joints][..2 + groups],
            immediate_size: 0,
        });
        // Whichever side of a mesh faces the light shades what's behind it, so nothing is culled.
        // What keeps a surface from shading itself is in `mesh.wgsl`, where the map is read.
        let shadow_pipeline = |entry_point, fragment_entry| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("shadow map"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: shadow_shader,
                    entry_point: Some(entry_point),
                    compilation_options: Default::default(),
                    buffers,
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::Less),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: shadow_shader,
                    entry_point: Some(fragment_entry),
                    compilation_options: Default::default(),
                    targets: &[],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        Self {
            opaque,
            blended,
            shadow: shadow_pipeline(vs, "fs_main"),
            // Writing each pixel's depth, as `shadow.wgsl` explains.
            sun: shadow_pipeline(vs_sun, "fs_sun"),
        }
    }
}

impl Plain {
    /// What draws meshes as they are and a view's sky, of the layouts of a view, a shadow map
    /// and a texture, onto targets of `target_format`.
    fn new(
        device: &wgpu::Device,
        layouts: [&wgpu::BindGroupLayout; 3],
        target_format: wgpu::TextureFormat,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("mesh.wgsl"));
        // The sky is drawn after the view's opaque meshes, where the depth is still as cleared,
        // the far end, which its triangle is at: so only pixels nothing hides work it out. It
        // reads only the view's uniform, so a view with nothing in it needs no texture bound.
        let sky_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sky"),
            bind_group_layouts: &[Some(layouts[0])],
            immediate_size: 0,
        });
        let sky = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sky"),
            layout: Some(&sky_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_sky"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_sky"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let shadow_shader = device.create_shader_module(wgpu::include_wgsl!("shadow.wgsl"));
        let shaders = [shader, shadow_shader];
        let pipelines = MeshPipelines::new(device, &shaders, layouts, None, target_format);
        Self {
            pipelines,
            shaders,
            sky,
        }
    }
}

impl Posed {
    /// What draws skinned meshes bent by a pose, of the mesh shader and the shadow maps' and
    /// the layouts of a view, a shadow map and a texture, onto targets of `target_format`.
    fn new(
        device: &wgpu::Device,
        shaders: &[wgpu::ShaderModule; 2],
        layouts: [&wgpu::BindGroupLayout; 3],
        target_format: wgpu::TextureFormat,
    ) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("joints"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: NonZeroU64::new(size_of::<[f32; 4]>() as u64),
                },
                count: None,
            }],
        });
        let pipelines = MeshPipelines::new(device, shaders, layouts, Some(&layout), target_format);
        let size = size_of::<JointRows>() as u64 * INITIAL_JOINTS;
        let buffer = create_buffer(device, "joints", wgpu::BufferUsages::STORAGE, size);
        let bind_group = joints_bind_group(device, &layout, &buffer);
        Self {
            pipelines,
            layout,
            buffer,
            bind_group,
        }
    }
}

fn joints_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    buffer: &wgpu::Buffer,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("joints"),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: buffer.as_entire_binding(),
        }],
    })
}

fn views_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    buffer: &wgpu::Buffer,
    shadow_maps: &ShadowMaps,
    sun_map: &wgpu::TextureView,
    shadow_sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("3d views"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer,
                    offset: 0,
                    size: NonZeroU64::new(size_of::<ViewUniform>() as u64),
                }),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&shadow_maps.all),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(shadow_sampler),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::TextureView(sun_map),
            },
        ],
    })
}

fn shadow_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    buffer: &wgpu::Buffer,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("shadow maps"),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                buffer,
                offset: 0,
                size: NonZeroU64::new(size_of::<Mat4>() as u64),
            }),
        }],
    })
}

/// What `segment`'s meshes are drawn with, placed at `viewport` and lit by those of `lights`,
/// the view's, that light it, which `chosen` is room to choose, and `shadowed` room to choose
/// those with shadows; how many shadow maps they take, the first so many of the view's; and
/// whether its sun's shadow map is to be drawn, as it is for a view with anything in it whose
/// sun casts shadows.
fn view_uniform(
    segment: &Segment3d,
    viewport: &Viewport,
    lights: &[Light],
    chosen: &mut Vec<u32>,
    shadowed: &mut Vec<(u32, u32)>,
) -> (ViewUniform, u32, bool) {
    let view = &segment.view;
    let aspect = view.rect.w / view.rect.h;
    let view_proj = camera3d::mul(&viewport.crop, &view.camera.view_projection(aspect));
    let lighting = &view.lighting;
    let [x, y, z] = normalize3(lighting.direction).unwrap_or([0.0; 3]);
    // A view showing only its sky has nothing to light or shade, so it takes no lights or
    // shadow maps, as `Canvas::light_counts` counts it.
    let empty = segment.draws.is_empty();
    let left_out = if empty {
        chosen.clear();
        0
    } else {
        lights_of(view, lights, chosen)
    };
    if left_out > 0 && !TOO_MANY_LIGHTS.swap(true, Ordering::Relaxed) {
        log::warn!(
            "a 3D view is lit by {} lights at once, the nearest to its camera: {left_out} more \
             that reach what it sees are left out",
            Light::MAX
        );
    }
    let (fog_color, fog) = match view.fog() {
        Some(fog) => {
            let [r, g, b, _] = fog.color.to_linear();
            let span = 1.0 / (fog.far - fog.near);
            ([r, g, b, 1.0], [fog.near, span, 0.0, 0.0])
        }
        None => ([0.0; 4], [0.0; 4]),
    };
    let [ex, ey, ez] = view.camera.position;
    let [fx, fy, fz] = view.camera.forward();
    let orthographic = matches!(view.camera.projection, Projection::Orthographic { .. });
    // The sky's colors, and the ways the view's edges look, from which its triangle finds the
    // way each pixel does.
    let (sky_zenith, sky_horizon, sky_ground) = match view.sky() {
        Some(sky) => {
            let [[zr, zg, zb, _], [hr, hg, hb, _], [gr, gg, gb, _]] =
                [sky.zenith, sky.horizon, sky.ground].map(Color::to_linear);
            (
                [zr, zg, zb, 1.0],
                [hr, hg, hb, sky.steepness()],
                [gr, gg, gb, 0.0],
            )
        }
        None => ([0.0; 4], [0.0; 4], [0.0; 4]),
    };
    let (sky_right, sky_up) = match view.camera.projection {
        Projection::Perspective { fov_y } => {
            let Basis { right, up, .. } = view.camera.basis();
            let half_height = (fov_y / 2.0).tan();
            let [rx, ry, rz] = scale3(right, half_height * aspect);
            let [ux, uy, uz] = scale3(up, half_height);
            ([rx, ry, rz, 0.0], [ux, uy, uz, 0.0])
        }
        Projection::Orthographic { .. } => ([0.0; 4], [0.0; 4]),
    };
    let crop = &viewport.crop;
    let sky_crop = [crop[0][0], crop[1][1], crop[3][0], crop[3][1]];
    let sun = view.sun_map().filter(|_| !empty);
    let (sun_map, sun_shadow, sun_center) = match sun {
        Some(sun) => {
            let [cx, cy, cz] = sun.center;
            let shadow = [sun.texel, sun.darkness, sun.reach, 1.0];
            (
                sun.onto_map,
                shadow,
                [cx, cy, cz, sun.reach * SunShadows::FADE],
            )
        }
        None => (Zeroable::zeroed(), [0.0; 4], [0.0; 4]),
    };
    let highlights = match lighting.highlights() {
        Some(highlights) => [highlights.most, highlights.knee, 0.0, 1.0],
        None => [0.0; 4],
    };
    let mut uniform = ViewUniform {
        view_proj,
        light_direction: [x, y, z, 0.0],
        light_color: lighting.color.to_linear(),
        ambient: lighting.ambient.to_linear(),
        light_count: [chosen.len() as u32, 0, 0, 0],
        fog_color,
        fog,
        eye: [ex, ey, ez, 0.0],
        eye_forward: [fx, fy, fz, if orthographic { 1.0 } else { 0.0 }],
        sky_zenith,
        sky_horizon,
        sky_ground,
        sky_right,
        sky_up,
        sky_crop,
        sun_map,
        sun_shadow,
        sun_center,
        highlights,
        lights: Zeroable::zeroed(),
        shadow_maps: Zeroable::zeroed(),
    };
    for (uniform, &light) in uniform.lights.iter_mut().zip(chosen.iter()) {
        *uniform = LightUniform::new(&lights[light as usize], None);
    }
    let [maps, without] = shadows_of(view, lights, chosen, shadowed);
    if without > 0 && !TOO_MANY_SHADOWS.swap(true, Ordering::Relaxed) {
        log::warn!(
            "a 3D view has {} shadow maps, which the lights nearest its camera take first: \
             {without} more lights with shadows light it without them",
            Light::SHADOW_MAPS
        );
    }
    for &(place, first) in shadowed.iter() {
        let light = &lights[chosen[place as usize] as usize];
        uniform.lights[place as usize] = LightUniform::new(light, Some(first));
        for (onto_map, map) in light.shadow_views().zip(first as usize..) {
            uniform.shadow_maps[map] = onto_map;
        }
    }
    (uniform, maps, sun.is_some())
}

/// Where on a target a 3D view's rect falls.
#[derive(Debug, PartialEq)]
struct Viewport {
    /// The target's pixels it covers: left, top, width and height.
    pixels: [u32; 4],
    /// Maps the view's clip space, which spans its whole rect, onto `pixels`' clip space, where
    /// the rect is cut to the target.
    crop: Mat4,
}

impl Viewport {
    /// Where `rect`, in canvas pixels, falls on a target `target` pixels in size, showing a
    /// canvas `canvas` in size. `None` if it covers none of the target's pixels.
    fn new(rect: Rect, canvas: [f32; 2], target: [u32; 2]) -> Option<Self> {
        let scale = [0, 1].map(|i| target[i] as f32 / canvas[i]);
        let start = [rect.x * scale[0], rect.y * scale[1]];
        let size = [rect.w * scale[0], rect.h * scale[1]];
        // The pixels whose middles are inside it, as a quad over it would cover: by rasterizers'
        // top-left rule, a middle on its left or top edge is inside, and one on its right or bottom
        // edge isn't, so each edge is at the first pixel whose middle is on it or past it.
        let [left, top, right, bottom] = [
            (start[0], target[0]),
            (start[1], target[1]),
            (start[0] + size[0], target[0]),
            (start[1] + size[1], target[1]),
        ]
        .map(|(edge, limit)| (edge - 0.5).ceil().clamp(0.0, limit as f32));
        let [width, height] = [right - left, bottom - top];
        if !(width > 0.0 && height > 0.0 && size[0] > 0.0 && size[1] > 0.0) {
            return None;
        }
        // Where the clip space's edges, at -1 and 1 across the whole rect, fall across the
        // pixels it covers.
        let scale_x = size[0] / width;
        let offset_x = (size[0] + 2.0 * (start[0] - left)) / width - 1.0;
        let scale_y = size[1] / height;
        let offset_y = 1.0 - (size[1] + 2.0 * (start[1] - top)) / height;
        Some(Self {
            pixels: [left, top, width, height].map(|v| v as u32),
            crop: [
                [scale_x, 0.0, 0.0, 0.0],
                [0.0, scale_y, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
                [offset_x, offset_y, 0.0, 1.0],
            ],
        })
    }
}

/// Uploads `levels`, sRGB pixels, as a GPU texture that can be written to: the first
/// `[width, height]` of them, and each after it the mipmap level below the last, half its size
/// ([`level_size`](super::texture::level_size)).
fn create_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    [width, height]: [u32; 2],
    levels: &[&[u8]],
) -> wgpu::Texture {
    let descriptor = wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: levels.len() as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[wgpu::TextureFormat::Rgba8Unorm],
    };
    // A level after another, as the order asks for them.
    let order = wgpu::util::TextureDataOrder::LayerMajor;
    match levels {
        [rgba] => device.create_texture_with_data(queue, &descriptor, order, rgba),
        _ => device.create_texture_with_data(queue, &descriptor, order, &levels.concat()),
    }
}

/// How a smooth texture is sampled: filtered between its texels, and between its mipmap levels.
pub(crate) fn smooth_sampling() -> wgpu::SamplerDescriptor<'static> {
    wgpu::SamplerDescriptor {
        label: Some("smooth"),
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Linear,
        ..Default::default()
    }
}

/// Makes the pages a vector font's glyphs are drawn from, clear until glyphs are written to them,
/// and writes the glyphs. Writes reach the GPU before the commands of the frame they're made in,
/// so a glyph first laid out as a frame draws shows in it.
#[derive(Clone)]
pub(crate) struct GlyphPages {
    device: wgpu::Device,
    queue: wgpu::Queue,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
}

impl GlyphPages {
    /// A clear page `size` texels across and down, and the texture to write glyphs to.
    pub fn create(&self, size: u32) -> (wgpu::Texture, Texture) {
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("glyphs"),
            size: wgpu::Extent3d {
                width: size,
                height: size,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[wgpu::TextureFormat::Rgba8Unorm],
        });
        let bound = bind_texture(&self.device, &self.layout, &self.sampler, &texture);
        (texture, bound)
    }

    /// Writes `rgba`, tightly packed rows of `[width, height]` texels, to `page` at `[x, y]`.
    pub fn write(
        &self,
        page: &wgpu::Texture,
        [x, y]: [u32; 2],
        [width, height]: [u32; 2],
        rgba: &[u8],
    ) {
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: page,
                mip_level: 0,
                origin: wgpu::Origin3d { x, y, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
    }
}

/// Wraps `texture` as a [`Texture`] the quad pipeline can draw with, which can't be written, as
/// [`bind_view`] says.
fn bind_texture(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    texture: &wgpu::Texture,
) -> Texture {
    let (bind_group, gui_view) = bind_view(device, layout, sampler, texture);
    Texture::new(bind_group, gui_view, texture.width(), texture.height())
}

/// Binds `texture` for the quad pipeline, and makes the view egui shows it through. Its format
/// must be sRGB, and have its format without sRGB among its view formats, which egui shows it
/// through: egui reads the bytes as they're stored.
fn bind_view(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    texture: &wgpu::Texture,
) -> (wgpu::BindGroup, wgpu::TextureView) {
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let gui_view = texture.create_view(&wgpu::TextureViewDescriptor {
        format: Some(texture.format().remove_srgb_suffix()),
        ..Default::default()
    });
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    });
    (bind_group, gui_view)
}

/// An offscreen texture to render a canvas into, then draw like any other texture.
pub(crate) struct RenderTarget {
    pub view: wgpu::TextureView,
    pub texture: Texture,
    /// For a smooth one ([`Renderer::create_smooth_render_target`]), a view of each mipmap level
    /// below the first, to render it through, in order: nothing fills them otherwise.
    #[cfg_attr(not(feature = "egui"), expect(dead_code))]
    pub levels: Vec<wgpu::TextureView>,
}

fn create_buffer(
    device: &wgpu::Device,
    label: &str,
    usage: wgpu::BufferUsages,
    size: u64,
) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size,
        usage: usage | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// An index buffer drawing `quads` quads, each four vertices in a row, as two triangles.
fn create_index_buffer(device: &wgpu::Device, quads: u32) -> wgpu::Buffer {
    let indices: Vec<u32> = (0..quads)
        .flat_map(|quad| [0, 1, 2, 0, 2, 3].map(|i| quad * 4 + i))
        .collect();
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("quad indices"),
        contents: bytemuck::cast_slice(&indices),
        usage: wgpu::BufferUsages::INDEX,
    })
}

/// Replaces `buffer` with a larger one if it can't hold `size` bytes. Contents are not kept.
fn ensure_capacity(device: &wgpu::Device, buffer: &mut wgpu::Buffer, label: &str, size: usize) {
    let size = size as u64;
    if buffer.size() < size {
        *buffer = create_buffer(device, label, buffer.usage(), size.next_power_of_two());
    }
}

/// Column-major orthographic projection mapping `(0, 0)..(width, height)`, `y` down, to clip space.
fn ortho(width: f32, height: f32) -> [[f32; 4]; 4] {
    [
        [2.0 / width, 0.0, 0.0, 0.0],
        [0.0, -2.0 / height, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [-1.0, 1.0, 0.0, 1.0],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(m: [[f32; 4]; 4], x: f32, y: f32) -> [f32; 2] {
        [m[0][0] * x + m[3][0], m[1][1] * y + m[3][1]]
    }

    #[test]
    fn ortho_maps_corners_to_clip_space() {
        let m = ortho(800.0, 600.0);
        assert_eq!(project(m, 0.0, 0.0), [-1.0, 1.0]);
        assert_eq!(project(m, 800.0, 600.0), [1.0, -1.0]);
        assert_eq!(project(m, 400.0, 300.0), [0.0, 0.0]);
    }

    /// Where a point at `clip` in a view's clip space lands in its viewport's pixels.
    fn to_pixels(viewport: &Viewport, [x, y]: [f32; 2]) -> [f32; 2] {
        let [left, top, width, height] = viewport.pixels.map(|v| v as f32);
        let [cx, cy] = project(viewport.crop, x, y);
        [
            left + (cx + 1.0) / 2.0 * width,
            top + (1.0 - cy) / 2.0 * height,
        ]
    }

    #[test]
    fn viewports_scale_from_the_canvas_to_the_target() {
        // A fixed 320x180 canvas on a target three times its size.
        let rect = Rect::new(10.0, 20.0, 100.0, 50.0);
        let viewport = Viewport::new(rect, [320.0, 180.0], [960, 540]).unwrap();
        assert_eq!(viewport.pixels, [30, 60, 300, 150]);
        assert_eq!(to_pixels(&viewport, [-1.0, 1.0]), [30.0, 60.0]);
        assert_eq!(to_pixels(&viewport, [1.0, -1.0]), [330.0, 210.0]);
    }

    #[test]
    fn viewports_are_cut_to_the_target_and_keep_their_projection() {
        // Hanging off the top-left, and on fractions of pixels.
        let rect = Rect::new(-20.5, -10.25, 60.0, 30.0);
        let viewport = Viewport::new(rect, [100.0, 50.0], [100, 50]).unwrap();
        // Its right edge is on the middle of the 40th pixel, which it doesn't cover.
        assert_eq!(viewport.pixels, [0, 0, 39, 20]);
        let near = |[x, y]: [f32; 2], [ex, ey]: [f32; 2]| {
            assert!((x - ex).abs() < 1e-4 && (y - ey).abs() < 1e-4, "{x}, {y}");
        };
        // The rect's corners, still where they were, off the target.
        near(to_pixels(&viewport, [-1.0, 1.0]), [-20.5, -10.25]);
        near(to_pixels(&viewport, [1.0, -1.0]), [39.5, 19.75]);
        near(to_pixels(&viewport, [0.0, 0.0]), [9.5, 4.75]);
    }

    #[test]
    fn viewports_off_the_target_cover_nothing() {
        let size = [100.0, 50.0];
        assert_eq!(
            Viewport::new(Rect::new(100.0, 0.0, 10.0, 10.0), size, [100, 50]),
            None
        );
        assert_eq!(
            Viewport::new(Rect::new(0.0, 0.0, 0.0, 10.0), size, [100, 50]),
            None
        );
        assert_eq!(
            Viewport::new(Rect::new(0.0, 0.0, 10.0, 10.0), [0.0, 0.0], [100, 50]),
            None
        );
    }

    /// The first pixel, and the one past the last, that a quad from `start` to `end` covers of a
    /// row `limit` pixels long: those whose middles are inside it, counting a middle on its left
    /// or top edge but not one on its right or bottom edge, as rasterizers do.
    fn covered(start: f32, end: f32, limit: u32) -> Option<[u32; 2]> {
        let inside = |i: &u32| (start..end).contains(&(*i as f32 + 0.5));
        let first = (0..limit).find(inside)?;
        let last = (0..limit).rev().find(inside)?;
        Some([first, last + 1])
    }

    #[test]
    fn viewports_cover_the_pixels_a_quad_over_their_rect_would() {
        let canvas = [64.0, 48.0];
        // Eighths of a pixel, some of which put edges on pixels' middles at each scale, and either
        // side of a middle.
        let eighths = (-48..=528).map(|i| i as f32 / 8.0);
        let positions: Vec<f32> = eighths.chain([0.49, 0.51, 10.49, 10.51]).collect();
        for scale in [1.0, 1.25, 1.5, 2.0, 2.5] {
            let target = canvas.map(|v| (v * scale) as u32);
            let s = [0, 1].map(|i| target[i] as f32 / canvas[i]);
            for &position in &positions {
                let rect = Rect::new(position, position - 4.0, 10.0, 7.5);
                let viewport = Viewport::new(rect, canvas, target).map(|v| v.pixels);
                // From the rect's edges on the target, worked out as the viewport does.
                let [x, y] = [rect.x * s[0], rect.y * s[1]];
                let across = covered(x, x + rect.w * s[0], target[0]);
                let down = covered(y, y + rect.h * s[1], target[1]);
                let expected = across
                    .zip(down)
                    .map(|([left, right], [top, bottom])| [left, top, right - left, bottom - top]);
                assert_eq!(viewport, expected, "{rect:?} at {scale}x");
            }
        }
    }
}
