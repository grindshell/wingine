// Draws a 3D view's meshes into a shadow map: how far the nearest of them is from a light, or
// along the sun's light, along the way the map looks. It takes the vertices and instances
// `mesh.wgsl` does, and for skinned meshes bent by a pose, the joints it does.

struct Map {
    // Maps the world onto the shadow map, as a camera at the light would see it.
    light_proj: mat4x4<f32>,
}

@group(0) @binding(0)
var<uniform> map: Map;

@group(1) @binding(0)
var mesh_texture: texture_2d<f32>;
@group(1) @binding(1)
var mesh_sampler: sampler;

struct VertexIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
}

struct InstanceIn {
    @location(4) model_x: vec3<f32>,
    @location(5) model_y: vec3<f32>,
    @location(6) model_z: vec3<f32>,
    @location(7) model_translation: vec3<f32>,
    @location(11) uv_bounds: vec4<f32>,
    @location(12) tint: vec4<f32>,
    @location(15) tile: f32,
}

// The joints of the skinned meshes a frame draws bent by a pose, three rows each, as `mesh.wgsl`
// has them.
@group(2) @binding(0)
var<storage, read> joints: array<vec4<f32>>;

struct PosedVertexIn {
    @location(0) position: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
    @location(9) followed: vec4<u32>,
    @location(10) weights: vec4<f32>,
}

struct PosedInstanceIn {
    @location(4) model_x: vec3<f32>,
    @location(5) model_y: vec3<f32>,
    @location(6) model_z: vec3<f32>,
    @location(7) model_translation: vec3<f32>,
    @location(8) first_joint: u32,
    @location(11) uv_bounds: vec4<f32>,
    @location(12) tint: vec4<f32>,
}

struct VertexOut {
    @builtin(position) clip_position: vec4<f32>,
    // As `mesh.wgsl` has them: where on its texture it is, or on a tiled mesh, where on its
    // sprite, in tiles; the sprite's texture coordinates; and 1 if it's tiled, or 0.
    @location(0) uv: vec2<f32>,
    @location(3) @interpolate(flat) bounds: vec4<f32>,
    @location(4) @interpolate(flat) tiled: u32,
    @location(1) alpha: f32,
    // Into a sun's map, how far along its light the corner is, which `fs_sun` writes.
    @location(2) depth: f32,
}

// `v` made of length 1, or nothing for nothing.
fn unit(v: vec3<f32>) -> vec3<f32> {
    let length_squared = dot(v, v);
    return select(vec3<f32>(0.0), v * inverseSqrt(length_squared), length_squared > 0.0);
}

// Where a corner of a tiled mesh is on its sprite, in tiles, as `mesh.wgsl`'s `tiled_uv` has
// it: change them together.
fn tiled_uv(
    world: vec3<f32>,
    normal: vec3<f32>,
    x: vec3<f32>,
    y: vec3<f32>,
    z: vec3<f32>,
    tile: f32,
) -> vec2<f32> {
    let along = vec3<f32>(dot(world, unit(x)), dot(world, unit(y)), dot(world, unit(z)));
    let size = abs(normal);
    var uv: vec2<f32>;
    if size.x >= size.y && size.x >= size.z {
        uv = vec2<f32>(select(along.z, -along.z, normal.x > 0.0), -along.y);
    } else if size.y >= size.z {
        uv = vec2<f32>(along.x, select(-along.z, along.z, normal.y > 0.0));
    } else {
        uv = vec2<f32>(select(-along.x, along.x, normal.z > 0.0), -along.y);
    }
    return uv / tile;
}

// Where on its texture a pixel is, as `mesh.wgsl`'s `texture_uv` has it.
fn texture_uv(in: VertexOut) -> vec2<f32> {
    let wrapped = mix(in.bounds.xy, in.bounds.zw, fract(in.uv));
    return select(in.uv, wrapped, in.tiled != 0u);
}

fn placed(vertex: VertexIn, instance: InstanceIn) -> VertexOut {
    let p = vertex.position;
    let world = instance.model_x * p.x + instance.model_y * p.y + instance.model_z * p.z
        + instance.model_translation;
    var out: VertexOut;
    out.clip_position = map.light_proj * vec4<f32>(world, 1.0);
    out.uv = mix(instance.uv_bounds.xy, instance.uv_bounds.zw, vertex.uv);
    out.bounds = instance.uv_bounds;
    out.tiled = 0u;
    if instance.tile > 0.0 {
        out.uv = tiled_uv(
            world,
            vertex.normal,
            instance.model_x,
            instance.model_y,
            instance.model_z,
            instance.tile,
        );
        out.tiled = 1u;
    }
    out.alpha = vertex.color.a * instance.tint.a;
    out.depth = 0.0;
    return out;
}

@vertex
fn vs_main(vertex: VertexIn, instance: InstanceIn) -> VertexOut {
    return placed(vertex, instance);
}

// Into a sun's map, which looks along the sunlight without perspective, at a box: what's nearer
// the sun than the box begins is drawn where it begins, so it shades what's in the box however
// far up the sunlight it is. That's a pixel at a time (`fs_sun`), not a corner at a time, which
// would tilt a triangle crossing the box's near side, so the GPU clips nothing by its depth: its
// corners are all halfway along, their depth passed on as it is, which needs no perspective to
// pass on as the GPU would have.
fn along_sunlight(out: VertexOut) -> VertexOut {
    var sunlit = out;
    sunlit.depth = out.clip_position.z;
    sunlit.clip_position.z = 0.5;
    return sunlit;
}

@vertex
fn vs_sun(vertex: VertexIn, instance: InstanceIn) -> VertexOut {
    return along_sunlight(placed(vertex, instance));
}

fn joint_row(first: u32, followed: vec4<u32>, weights: vec4<f32>, row: u32) -> vec4<f32> {
    let at = (vec4<u32>(first) + followed) * 3u + vec4<u32>(row);
    return joints[at.x] * weights.x + joints[at.y] * weights.y + joints[at.z] * weights.z
        + joints[at.w] * weights.w;
}

// A corner of a skinned mesh bent by a pose, where `mesh.wgsl`'s `vs_posed` puts it.
fn posed(vertex: PosedVertexIn, instance: PosedInstanceIn) -> VertexOut {
    let modelled = vec4<f32>(vertex.position, 1.0);
    let p = vec3<f32>(
        dot(joint_row(instance.first_joint, vertex.followed, vertex.weights, 0u), modelled),
        dot(joint_row(instance.first_joint, vertex.followed, vertex.weights, 1u), modelled),
        dot(joint_row(instance.first_joint, vertex.followed, vertex.weights, 2u), modelled),
    );
    let world = instance.model_x * p.x + instance.model_y * p.y + instance.model_z * p.z
        + instance.model_translation;
    var out: VertexOut;
    out.clip_position = map.light_proj * vec4<f32>(world, 1.0);
    out.uv = mix(instance.uv_bounds.xy, instance.uv_bounds.zw, vertex.uv);
    out.bounds = instance.uv_bounds;
    out.tiled = 0u;
    out.alpha = vertex.color.a * instance.tint.a;
    out.depth = 0.0;
    return out;
}

@vertex
fn vs_posed(vertex: PosedVertexIn, instance: PosedInstanceIn) -> VertexOut {
    return posed(vertex, instance);
}

@vertex
fn vs_posed_sun(vertex: PosedVertexIn, instance: PosedInstanceIn) -> VertexOut {
    return along_sunlight(posed(vertex, instance));
}

// What the view doesn't draw of a mesh, the pixels of its texture less than half opaque, casts
// no shadow either.
@fragment
fn fs_main(in: VertexOut) {
    if textureSample(mesh_texture, mesh_sampler, texture_uv(in)).a * in.alpha < 0.5 {
        discard;
    }
}

// Into a sun's map, a pixel nearer the sun than the box begins is where it begins. One past
// its far side is where it ends, which is as far as the map is cleared to, so it's drawn over.
@fragment
fn fs_sun(in: VertexOut) -> @builtin(frag_depth) f32 {
    if textureSample(mesh_texture, mesh_sampler, texture_uv(in)).a * in.alpha < 0.5 {
        discard;
    }
    return clamp(in.depth, 0.0, 1.0);
}
