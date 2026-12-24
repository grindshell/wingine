//! What drawing a sprite costs: from Rust, from Luau, and through a native library, and what
//! drawing a character of text costs. Run with `cargo bench`.
//!
//! Each case draws [`SPRITES`] sprites, or characters, a frame in a [`Simulation`], and reports
//! the median time `draw` took over [`FRAMES`] frames, per sprite, from the frame stats. The last
//! cases render the frames too, for what rendering that many quads, billboards and meshes costs,
//! billboards all in sight and most out of it, one at a time and as one run, tested and untested,
//! meshes one at a time and as one run, a run casting
//! shadows under a sun whose shadows reach a third of the way across, tested and untested, and what one
//! blended particle among meshes of
//! many kinds adds to it, and an emitter's particles in a 3D view, opaque, added, blended
//! normally, and added before a cube blended normally; one lights the cubes with lamps apart
//! that cast shadows, each of whose shadow maps draws only the cubes round its lamp; and one
//! draws a
//! city of models all round the camera, as a game set in one would, most of them out of sight,
//! each block loaded from a file of its own storing the same few images as the rest. The last
//! are what a test or a scripted run pays before its game draws anything: a screenshot, a
//! [`Headless`] made, and its first frame with a 3D view.

use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use wingine::{
    Context, FrameStats, Game, WindowConfig,
    graphics::{
        Blend, Camera3d, Canvas, Color, Font, FontSettings, Light, Mesh, MeshData, MeshVertex,
        Model, Sprite, SunShadows, View3d,
    },
    headless::{Headless, Simulation},
    math::{Affine, Affine3, Rect},
    particles::{ParticleSettings, ParticleSettings3d, Particles, Particles3d},
    runtime::{self, LuauGame},
};
use wingine_native as native;

const SPRITES: u32 = 10_000;
/// How many meshes [`Shape::Kinds`] draws its cubes of.
const KINDS: u32 = 1_000;
/// How many blocks [`Shape::City`] has each way from the camera, each a model: twice as many
/// across, and as many again from front to back.
const BLOCKS: u32 = 4;
/// How far apart its blocks are, in world units.
const STREET: f32 = 24.0;
/// How many parts each of its models has, each a mesh of its own.
const PARTS: u32 = 6;
/// How many images its blocks' files store between them, its parts showing each in turn.
const IMAGES: u32 = 3;
/// Where [`Shape::Lamps`]'s lamps are over its grid of cubes, a quarter of the way in from each
/// corner, and how far each reaches: point lights with shadows, six shadow maps each.
const LAMPS: [[f32; 3]; 4] = [
    [25.0, 3.0, 25.0],
    [75.0, 3.0, 25.0],
    [25.0, 3.0, 75.0],
    [75.0, 3.0, 75.0],
];
const LAMP_RANGE: f32 = 12.0;
/// Frames run before measuring, so caches and buffers have warmed up.
const WARMUP: u32 = 30;
const FRAMES: u32 = 120;
/// The sprite's size, in texels.
const SIZE: u32 = 8;
/// What rotated sprites turn by, in radians.
const ANGLE: f32 = 0.5;

/// A 320x180 canvas, with sprites spread over it.
fn config() -> WindowConfig {
    WindowConfig {
        width: 320,
        height: 180,
        ..Default::default()
    }
}

/// Where the `i`th sprite goes, as the Luau cases place it too.
fn position(i: u32) -> [f32; 2] {
    [(i * 7 % 320) as f32, (i * 13 % 180) as f32]
}

fn main() {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("drawing-bench");
    fs::create_dir_all(&folder).unwrap();
    let image = folder.join("sprite.png");
    let pixels = [0xff; (SIZE * SIZE * 4) as usize];
    image::save_buffer(&image, &pixels, SIZE, SIZE, image::ExtendedColorType::Rgba8).unwrap();
    runtime::link_library("bench", native::library::<Bench>());

    let mut simulation =
        Simulation::new(&config(), |ctx| RustGame::load(ctx, &image, Shape::Sprite))
            .expect("a GPU adapter is available");
    println!(
        "Drawing {SPRITES} sprites a frame on {}, median of {FRAMES} frames:",
        simulation.adapter_name()
    );
    report("Rust: Canvas::draw_sprite", draw_time(&mut simulation));
    for (case, shape) in [
        ("Rust: Canvas::draw_sprite_rotated", Shape::Rotated),
        ("Rust: Canvas::fill_rect", Shape::Rect),
        (
            "Rust: Canvas::draw_particles, colored and sized by age",
            Shape::Particles,
        ),
        (
            "Rust: Canvas::draw_text, the built-in font, a character",
            Shape::Text,
        ),
        (
            "Rust: Canvas::draw_text, a TrueType font, a character",
            Shape::VectorText,
        ),
        (
            "Rust: Font::layout wrapped, a TrueType font, a character",
            Shape::WrappedText,
        ),
    ] {
        let mut simulation =
            Simulation::new(&config(), |ctx| RustGame::load(ctx, &image, shape)).unwrap();
        report(case, draw_time(&mut simulation));
    }

    let luau = |name: &str, draw: String| {
        let game = folder.join(name);
        fs::create_dir_all(&game).unwrap();
        fs::copy(&image, game.join("sprite.png")).unwrap();
        fs::write(game.join("conf.luau"), "return { libraries = { 'bench' } }").unwrap();
        fs::write(game.join("main.luau"), luau_game(&draw)).unwrap();
        let mut simulation = Simulation::new(&config(), |ctx| LuauGame::load(ctx, &game)).unwrap();
        let time = draw_time(&mut simulation);
        if let Some(err) = simulation.game().error() {
            panic!("{name}: {err}");
        }
        time
    };
    report(
        "Native: one call drawing every sprite through the ABI",
        luau("native-many", "bench.draw_many(SPRITES)".into()),
    );
    report(
        "Native: one call drawing every sprite rotated, batched",
        luau("native-batch", "bench.draw_batch(SPRITES)".into()),
    );
    report(
        "Luau: graphics.draw_sprite(sprite, x, y)",
        luau("draw-sprite", each("wg.graphics.draw_sprite(sprite, x, y)")),
    );
    report(
        "Luau: graphics.draw_sprite_rotated(sprite, x, y, angle)",
        luau(
            "draw-sprite-rotated",
            each("wg.graphics.draw_sprite_rotated(sprite, x, y, ANGLE)"),
        ),
    );
    report(
        "Luau: graphics.draw_sprite(sprite, x, y, \"#ff8040\")",
        luau(
            "draw-sprite-hex",
            each("wg.graphics.draw_sprite(sprite, x, y, '#ff8040')"),
        ),
    );
    report(
        "Luau: graphics.draw_sprite(sprite, x, y, 0xff8040ff)",
        luau(
            "draw-sprite-number",
            each("wg.graphics.draw_sprite(sprite, x, y, 0xff8040ff)"),
        ),
    );
    report(
        "Luau: graphics.draw_sprite(sprite, x, y, { r, g, b })",
        luau(
            "draw-sprite-table",
            each("wg.graphics.draw_sprite(sprite, x, y, TINT)"),
        ),
    );
    report(
        "Luau: graphics.fill_rect(x, y, 8, 8, \"#ff8040\")",
        luau(
            "fill-rect",
            each("wg.graphics.fill_rect(x, y, 8, 8, '#ff8040')"),
        ),
    );
    report(
        "Luau: a native library function per sprite",
        luau("native-one", each("bench.draw_one(x, y)")),
    );
    report(
        "Luau: a native object's method per sprite",
        luau("native-method", each("pen:draw(x, y)")),
    );
    report(
        "Luau: an empty Luau function per sprite",
        luau("luau-call", each("nothing(sprite, x, y)")),
    );
    report(
        "Luau: moving a bullet by its speed, angle and their rates",
        luau("luau-bullets", MOVE_BULLETS.into()),
    );

    for (what, shape) in [
        ("sprites", Shape::Sprite),
        ("billboards in a 3D view", Shape::Billboard),
        (
            "billboards all round the camera, most out of sight",
            Shape::BillboardsAround,
        ),
        ("billboards in a 3D view as one run", Shape::BillboardRun),
        (
            "billboards all round the camera as one run, most out of sight",
            Shape::BillboardRunAround,
        ),
        (
            "billboards in a 3D view as one run, untested for sight",
            Shape::BillboardRunInSight,
        ),
        ("cubes in a 3D view", Shape::Cube),
        ("cubes in a 3D view as one run", Shape::CubeRun),
        (
            "cubes in a 3D view as one run, untested for sight",
            Shape::CubeRunInSight,
        ),
        ("cubes and posts in turn in a 3D view", Shape::CubesAndPosts),
        ("cubes of 1,000 meshes in turn in a 3D view", Shape::Kinds),
        (
            "cubes of 1,000 meshes in turn, and one blended particle",
            Shape::KindsAndParticle,
        ),
        (
            "particles of an emitter in a 3D view, opaque",
            Shape::ParticlesOpaque,
        ),
        (
            "particles of an emitter in a 3D view, added",
            Shape::ParticlesAdded,
        ),
        (
            "particles of an emitter in a 3D view, blended normally",
            Shape::ParticlesBlended,
        ),
        (
            "particles of an emitter in a 3D view, added, then a see-through cube",
            Shape::ParticlesParted,
        ),
    ] {
        let mut simulation =
            Simulation::new(&config(), |ctx| RustGame::load(ctx, &image, shape)).unwrap();
        simulation.set_render_every_frame(true);
        let draw = draw_time(&mut simulation);
        let render = median(&mut simulation, |stats| stats.render);
        let frame = median(&mut simulation, |stats| stats.frame);
        let stats = simulation.context().frame_stats();
        println!(
            "Rendering {SPRITES} {what}: {:.3} ms drawing, {:.3} ms rendering on the CPU, \
             {:.3} ms for the whole frame waiting for the GPU, {} draw calls, {} out of sight",
            draw * 1000.0,
            render * 1000.0,
            frame * 1000.0,
            stats.draw_calls,
            stats.out_of_sight,
        );
    }
    for (what, shape) in [
        ("tested", Shape::CubeRunSun),
        ("untested for sight", Shape::CubeRunInSightSun),
    ] {
        let mut simulation =
            Simulation::new(&config(), |ctx| RustGame::load(ctx, &image, shape)).unwrap();
        simulation.set_render_every_frame(true);
        let draw = draw_time(&mut simulation);
        let render = median(&mut simulation, |stats| stats.render);
        let frame = median(&mut simulation, |stats| stats.frame);
        let stats = simulation.context().frame_stats();
        println!(
            "Rendering {SPRITES} cubes as one run casting shadows from a sun, {what}: {:.3} ms \
             drawing, {:.3} ms rendering on the CPU, {:.3} ms for the whole frame waiting for the \
             GPU, {} meshes drawn into the sun's map",
            draw * 1000.0,
            render * 1000.0,
            frame * 1000.0,
            stats.shadow_meshes,
        );
    }
    {
        let mut simulation =
            Simulation::new(&config(), |ctx| RustGame::load(ctx, &image, Shape::Lamps)).unwrap();
        simulation.set_render_every_frame(true);
        let draw = draw_time(&mut simulation);
        let render = median(&mut simulation, |stats| stats.render);
        let frame = median(&mut simulation, |stats| stats.frame);
        let stats = simulation.context().frame_stats();
        println!(
            "Rendering {SPRITES} cubes under {} lamps apart that cast shadows: {:.3} ms drawing, \
             {:.3} ms rendering on the CPU, {:.3} ms for the whole frame waiting for the GPU, \
             {} shadow maps, {} meshes drawn into them",
            LAMPS.len(),
            draw * 1000.0,
            render * 1000.0,
            frame * 1000.0,
            stats.shadow_maps,
            stats.shadow_meshes,
        );
    }
    // Its blocks are model files, which the engine reads with its `models` feature.
    if cfg!(feature = "models") {
        write_city(&folder);
        let mut simulation =
            Simulation::new(&config(), |ctx| RustGame::load(ctx, &image, Shape::City)).unwrap();
        simulation.set_render_every_frame(true);
        let draw = draw_time(&mut simulation);
        let render = median(&mut simulation, |stats| stats.render);
        let frame = median(&mut simulation, |stats| stats.frame);
        let stats = simulation.context().frame_stats();
        println!(
            "Rendering a city of {} models of {PARTS} meshes each round the camera, showing \
             {IMAGES} images between them: {:.3} ms drawing, {:.3} ms rendering on the CPU, \
             {:.3} ms for the whole frame waiting for the GPU, {} draw calls, {} meshes out of \
             sight; {:.3} ms loading its files",
            (2 * BLOCKS).pow(2),
            draw * 1000.0,
            render * 1000.0,
            frame * 1000.0,
            stats.draw_calls,
            stats.out_of_sight,
            simulation.game().loading.as_secs_f64() * 1000.0,
        );
    }
    // Tests and scripted runs read frames back, which a screenshot renders first.
    let config = WindowConfig {
        width: 1280,
        height: 720,
        ..Default::default()
    };
    let mut simulation =
        Simulation::new(&config, |ctx| RustGame::load(ctx, &image, Shape::Sprite)).unwrap();
    simulation.run_frames(WARMUP);
    let mut times: Vec<Duration> = (0..SCREENSHOTS)
        .map(|_| {
            let start = Instant::now();
            simulation.screenshot().unwrap();
            start.elapsed()
        })
        .collect();
    times.sort();
    println!(
        "Simulation::screenshot of a 1280 by 720 frame of {SPRITES} sprites: {:.3} ms",
        times[times.len() / 2].as_secs_f64() * 1000.0
    );
    drop(simulation);
    // Every test and scripted run makes one, and its renderer, and most draw no 3D view.
    let mut made = Vec::new();
    let mut first_views = Vec::new();
    for _ in 0..SCREENSHOTS {
        let start = Instant::now();
        let mut headless = Headless::new().unwrap();
        made.push(start.elapsed());
        let cube = headless
            .context()
            .create_mesh(&MeshData::cube(0.5))
            .unwrap();
        let start = Instant::now();
        headless
            .render(64, 64, |canvas| {
                let camera = Camera3d::perspective([0.0, 2.0, 4.0], [0.0; 3], 0.8);
                let view = View3d::new(camera, Rect::new(0.0, 0.0, 64.0, 64.0));
                let mut world = canvas.begin_3d(view);
                world.draw_mesh(&cube, Affine3::IDENTITY, None, Color::WHITE);
            })
            .unwrap();
        first_views.push(start.elapsed());
    }
    made.sort();
    first_views.sort();
    println!(
        "Headless::new: {:.3} ms, and its first frame with a 3D view, 64 by 64, read back: {:.3} ms",
        made[made.len() / 2].as_secs_f64() * 1000.0,
        first_views[first_views.len() / 2].as_secs_f64() * 1000.0
    );
    if cfg!(debug_assertions) {
        println!("(a debug build: run `cargo bench` for one built for speed)");
    }
}

/// Screenshots taken to time one.
const SCREENSHOTS: usize = 15;

/// Writes the files of [`Shape::City`]'s blocks into `folder`, `block-0.glb` on: each a model of
/// [`PARTS`] storeys stacked into a tower, a mesh each, showing [`IMAGES`] images in turn. Every
/// file stores the same images, as the pieces of a city exported one by one do.
fn write_city(folder: &Path) {
    let storey = MeshData::cuboid([12.0, 4.0, 12.0]);
    // The binary chunk: the storey's corners and triangles, then the images, each 4-aligned,
    // and the views of it that say where each is.
    let mut bin = Vec::new();
    let mut views = Vec::new();
    let mut view = |bin: &mut Vec<u8>, bytes: &[u8], target: &str| {
        views.push(format!(
            r#"{{"buffer":0,"byteOffset":{},"byteLength":{}{target}}}"#,
            bin.len(),
            bytes.len()
        ));
        bin.extend_from_slice(bytes);
        bin.resize(bin.len().next_multiple_of(4), 0);
    };
    let floats = |of: &dyn Fn(&MeshVertex) -> Vec<f32>| {
        let values: Vec<f32> = storey.vertices.iter().flat_map(of).collect();
        values
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect::<Vec<u8>>()
    };
    const VERTICES: &str = r#","target":34962"#;
    view(&mut bin, &floats(&|v| v.position.to_vec()), VERTICES);
    view(&mut bin, &floats(&|v| v.normal.to_vec()), VERTICES);
    view(&mut bin, &floats(&|v| v.uv.to_vec()), VERTICES);
    let indices: Vec<u8> = storey
        .indices
        .iter()
        .flat_map(|i| i.to_le_bytes())
        .collect();
    view(&mut bin, &indices, r#","target":34963"#);
    for image in 0..IMAGES {
        let shade = (40 + 70 * image) as u8;
        let pixels = image::RgbaImage::from_fn(SIZE, SIZE, |x, y| {
            image::Rgba([shade, 255 - shade, ((x + y) * 16) as u8, 255])
        });
        let mut png = Vec::new();
        pixels
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        view(&mut bin, &png, "");
    }
    let picks: [fn(f32, f32) -> f32; 2] = [f32::min, f32::max];
    let [least, most] = picks.map(|pick| {
        let corner = storey
            .vertices
            .iter()
            .map(|v| v.position)
            .reduce(|a, b| [0, 1, 2].map(|axis| pick(a[axis], b[axis])));
        format!("{:?}", corner.unwrap())
    });
    let count = storey.vertices.len();
    let parts = 0..PARTS;
    let json = format!(
        r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[{nodes}]}}],
        "nodes":[{placed}],"meshes":[{meshes}],
        "materials":[{materials}],"textures":[{textures}],"images":[{images}],
        "accessors":[
            {{"bufferView":0,"componentType":5126,"count":{count},"type":"VEC3","min":{least},"max":{most}}},
            {{"bufferView":1,"componentType":5126,"count":{count},"type":"VEC3"}},
            {{"bufferView":2,"componentType":5126,"count":{count},"type":"VEC2"}},
            {{"bufferView":3,"componentType":5125,"count":{indices},"type":"SCALAR"}}],
        "bufferViews":[{views}],"buffers":[{{"byteLength":{length}}}]}}"#,
        nodes = parts.clone().map(|p| p.to_string()).collect::<Vec<_>>().join(","),
        placed = parts
            .clone()
            .map(|p| format!(r#"{{"mesh":{p},"translation":[0,{},0]}}"#, 2 + 4 * p))
            .collect::<Vec<_>>()
            .join(","),
        meshes = parts
            .map(|p| format!(
                r#"{{"primitives":[{{"attributes":{{"POSITION":0,"NORMAL":1,"TEXCOORD_0":2}},"indices":3,"material":{}}}]}}"#,
                p % IMAGES
            ))
            .collect::<Vec<_>>()
            .join(","),
        materials = (0..IMAGES)
            .map(|i| format!(r#"{{"pbrMetallicRoughness":{{"baseColorTexture":{{"index":{i}}}}}}}"#))
            .collect::<Vec<_>>()
            .join(","),
        textures = (0..IMAGES)
            .map(|i| format!(r#"{{"source":{i}}}"#))
            .collect::<Vec<_>>()
            .join(","),
        images = (0..IMAGES)
            .map(|i| format!(r#"{{"bufferView":{},"mimeType":"image/png"}}"#, 4 + i))
            .collect::<Vec<_>>()
            .join(","),
        indices = storey.indices.len(),
        views = views.join(","),
        length = bin.len(),
    );
    let mut json = json.into_bytes();
    json.resize(json.len().next_multiple_of(4), b' ');
    let mut glb = Vec::new();
    let length = 12 + 8 + json.len() + 8 + bin.len();
    for word in [
        0x4654_6c67,
        2,
        length as u32,
        json.len() as u32,
        0x4e4f_534a,
    ] {
        glb.extend_from_slice(&u32::to_le_bytes(word));
    }
    glb.extend_from_slice(&json);
    for word in [bin.len() as u32, 0x004e_4942] {
        glb.extend_from_slice(&u32::to_le_bytes(word));
    }
    glb.extend_from_slice(&bin);
    for block in 0..(2 * BLOCKS).pow(2) {
        fs::write(folder.join(format!("block-{block}.glb")), &glb).unwrap();
    }
}

fn report(case: &str, draw: f32) {
    let each = draw / SPRITES as f32 * 1e9;
    println!(
        "  {case:<58}{each:>7.1} ns each ({:.3} ms a frame)",
        draw * 1000.0
    );
}

/// The median time the game took to draw a frame.
fn draw_time<G: Game>(simulation: &mut Simulation<G>) -> f32 {
    median(simulation, |stats| stats.draw)
}

/// The median of `stat` over [`FRAMES`] frames, after warming up.
fn median<G: Game>(simulation: &mut Simulation<G>, stat: fn(&FrameStats) -> f32) -> f32 {
    simulation.run_frames(WARMUP);
    let mut values: Vec<f32> = (0..FRAMES)
        .map(|_| {
            simulation.step();
            stat(&simulation.context().frame_stats())
        })
        .collect();
    values.sort_by(f32::total_cmp);
    values[values.len() / 2]
}

/// A Luau loop running `line` for each sprite, with `x` and `y` its position.
fn each(line: &str) -> String {
    format!(
        "for i = 0, SPRITES - 1 do
            local x, y = (i * 7) % 320, (i * 13) % 180
            {line}
        end"
    )
}

/// Moves [`SPRITES`] bullets as a bullet hell in Luau would, without drawing them: their speed
/// and angle change at rates of their own, and they move by both.
const MOVE_BULLETS: &str = "
    bullets = bullets or make_bullets()
    local dt = 1 / 60
    for i = 1, SPRITES do
        local b = bullets[i]
        b.speed += b.acceleration * dt
        b.angle += b.turn * dt
        b.x += math.cos(b.angle) * b.speed * dt
        b.y += math.sin(b.angle) * b.speed * dt
    end";

/// A Luau game whose `draw` runs `draw`.
fn luau_game(draw: &str) -> String {
    format!(
        "local wg = require('@wingine')
        local SPRITES = {SPRITES}
        local sprite = wg.graphics.load_sprite_sheet('sprite.png', {SIZE}, {SIZE}):sprite(0, 0)
        local TINT = {{ r = 1, g = 0.5, b = 0.25 }}
        local ANGLE = {ANGLE}
        local calls = 0
        local function nothing(sprite, x, y)
            calls += 1
        end
        local bullets
        local function make_bullets()
            local made = table.create(SPRITES)
            for i = 1, SPRITES do
                made[i] = {{
                    x = (i * 7) % 320, y = (i * 13) % 180, speed = 60, angle = i,
                    acceleration = 1, turn = 0.5,
                }}
            end
            return made
        end
        bench.use_sprite(sprite)
        local pen = bench.new_pen()

        function draw()
            {draw}
        end"
    )
}

/// What [`RustGame`] draws.
#[derive(Clone, Copy)]
enum Shape {
    Sprite,
    /// The sprite, turned by [`ANGLE`].
    Rotated,
    /// A rectangle the sprite's size.
    Rect,
    /// The sprite standing in a 3D view, as particles do.
    Billboard,
    /// As [`Shape::Billboard`], seen from the middle of the grid they stand on, as a crowd round
    /// the camera is: most of them beside it or behind it, out of sight.
    BillboardsAround,
    /// As [`Shape::Billboard`], every billboard drawn in one call, as a run
    /// ([`Canvas3d::draw_billboards`](wingine::graphics::Canvas3d::draw_billboards)).
    BillboardRun,
    /// As [`Shape::BillboardsAround`], as a run.
    BillboardRunAround,
    /// As [`Shape::BillboardRun`], without the engine testing each against the view's sight, as
    /// for a crowd that leaves out what's out of sight itself.
    BillboardRunInSight,
    /// A cube showing the sprite in a 3D view.
    Cube,
    /// As [`Shape::Cube`], every cube drawn in one call, as a run
    /// ([`Canvas3d::draw_meshes`](wingine::graphics::Canvas3d::draw_meshes)).
    CubeRun,
    /// As [`Shape::CubeRun`], without the engine testing each against the view's sight, as for a
    /// crowd that leaves out what's out of sight itself
    /// ([`Canvas3d::draw_meshes_in_sight`](wingine::graphics::Canvas3d::draw_meshes_in_sight)).
    CubeRunInSight,
    /// As [`Shape::CubeRun`], casting shadows from a sun whose shadows reach 30 from the middle
    /// of the grid, so its map takes in some of the cubes, which are copied to draw into it.
    CubeRunSun,
    /// As [`Shape::CubeRunSun`], untested for sight, so the sun's map draws them all, untested
    /// too, for the GPU to leave out those outside it.
    CubeRunInSightSun,
    /// Cubes and posts, a mesh of their own, in turn, as tables of two parts would be.
    CubesAndPosts,
    /// Cubes of [`KINDS`] meshes in turn, as a village of models would be: a draw call for each
    /// mesh, none of whose draws come one after another.
    Kinds,
    /// As [`Shape::Kinds`], with one blended particle in the view, which its draws are then
    /// ordered around.
    KindsAndParticle,
    /// As [`Shape::Cube`], lit by [`LAMPS`], whose shadows the cubes cast: a view of many
    /// meshes that cast shadows under lights apart, each of which only a few stand near.
    Lamps,
    /// The sprite as particles of an emitter, each colored and sized by its age, unturned.
    Particles,
    /// The sprite as the particles of an emitter in a 3D view, over the grid, each colored and
    /// sized by its age: wholly opaque, so they draw among the view's meshes.
    ParticlesOpaque,
    /// As [`Shape::ParticlesOpaque`], added to what's behind them, as fire and sparks are.
    ParticlesAdded,
    /// As [`Shape::ParticlesOpaque`], half see-through and blended normally, as smoke is, so
    /// they draw the farthest first.
    ParticlesBlended,
    /// As [`Shape::ParticlesAdded`], with a see-through cube drawn after them, blended normally,
    /// so each particle is ordered by its own distance after all, as fire's are once smoke is
    /// drawn.
    ParticlesParted,
    /// [`TEXT`] in lines of [`SPRITES`] characters in all, in the built-in font.
    Text,
    /// As [`Shape::Text`], in [`VECTOR_FONT`].
    VectorText,
    /// [`TEXT`] laid out wrapped to [`WRAP`] pixels wide in [`VECTOR_FONT`], as often as makes
    /// [`SPRITES`] characters, and drawn.
    WrappedText,
    /// A city of blocks all round the camera, which stands in a street among them: each block a
    /// model of [`PARTS`] meshes of its own stacked into a tower, loaded from a file of its own
    /// (`write_city`), which stores the same [`IMAGES`] images as the rest.
    City,
}

/// A line of text, as a game's interface would show.
const TEXT: &str = "The quick brown fox jumps over the lazy dog, again.";
/// The TrueType font text is drawn in, at 16 pixels to the em.
const VECTOR_FONT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/examples/lettering/fonts/Hack-Regular.ttf"
);
/// How wide wrapped text's lines are, in pixels.
const WRAP: f32 = 120.0;

/// Draws [`SPRITES`] shapes.
struct RustGame {
    sprite: Sprite,
    cube: Mesh,
    post: Mesh,
    /// [`KINDS`] cubes, a mesh each, for [`Shape::Kinds`].
    kinds: Vec<Mesh>,
    /// The blocks of [`Shape::City`], row by row.
    city: Vec<Model>,
    /// How long loading them took.
    loading: Duration,
    /// One particle that never ages, half see-through, so it blends.
    particle: Particles3d,
    /// [`SPRITES`] still particles over the canvas, of every age, for [`Shape::Particles`].
    particles: Particles,
    /// [`SPRITES`] still particles over the grid, of every age, for the shapes that are an
    /// emitter's particles in a 3D view.
    crowd: Particles3d,
    /// What text is drawn in.
    font: Font,
    shape: Shape,
}

impl RustGame {
    fn load(ctx: &mut Context, image: &std::path::Path, shape: Shape) -> wingine::Result<Self> {
        let sprite = ctx.load_texture(image)?.sprite();
        let cube = ctx.create_mesh(&MeshData::cube(0.5))?;
        let post = ctx.create_mesh(&MeshData::cuboid([0.2, 1.0, 0.2]))?;
        let kinds = match shape {
            Shape::Kinds | Shape::KindsAndParticle => (0..KINDS)
                .map(|_| ctx.create_mesh(&MeshData::cube(0.5)))
                .collect::<wingine::Result<_>>()?,
            _ => Vec::new(),
        };
        let blocks = match shape {
            Shape::City => (2 * BLOCKS).pow(2),
            _ => 0,
        };
        let start = Instant::now();
        let folder = image.parent().expect("the sprite is in the bench's folder");
        #[cfg(feature = "models")]
        let city = (0..blocks)
            .map(|block| ctx.load_model(folder.join(format!("block-{block}.glb"))))
            .collect::<wingine::Result<_>>()?;
        #[cfg(not(feature = "models"))]
        let city = {
            let _ = (blocks, folder);
            Vec::new()
        };
        let loading = start.elapsed();
        let blended = ParticleSettings3d {
            common: ParticleSettings {
                rate: 0.0,
                colors: vec![Color::rgba(1.0, 1.0, 1.0, 0.5)],
                ..ParticleSettings::default()
            },
            ..ParticleSettings3d::default()
        };
        let mut particle = Particles3d::new(blended, None, 1);
        particle.emit(1);
        let settings = ParticleSettings {
            rate: SPRITES as f32,
            limit: SPRITES,
            lifetime: [2.0, 2.0],
            speed: [0.0, 0.0],
            scales: vec![1.0, 0.5],
            colors: vec![Color::WHITE, Color::rgb8(0xff, 0x80, 0x40)],
            ..ParticleSettings::default()
        };
        let mut particles = Particles::new(settings, Some(sprite.clone()), 1);
        particles.set_origin(Affine::IDENTITY, Rect::new(0.0, 0.0, 320.0, 180.0));
        particles.advance(1.5);
        let (blend, alpha) = match shape {
            Shape::ParticlesAdded | Shape::ParticlesParted => (Blend::Add, 1.0),
            Shape::ParticlesBlended => (Blend::Normal, 0.5),
            _ => (Blend::Normal, 1.0),
        };
        let settings = ParticleSettings3d {
            common: ParticleSettings {
                rate: SPRITES as f32,
                limit: SPRITES,
                lifetime: [2.0, 2.0],
                speed: [0.0, 0.0],
                scales: vec![0.8, 0.4],
                colors: vec![
                    Color::rgba(1.0, 1.0, 1.0, alpha),
                    Color::rgba(1.0, 0.5, 0.25, alpha),
                ],
                blend,
                ..ParticleSettings::default()
            },
            ..ParticleSettings3d::default()
        };
        let mut crowd = Particles3d::new(settings, Some(sprite.clone()), 1);
        crowd.set_origin(
            Affine3::from_translation([50.0, 0.5, 50.0]),
            [100.0, 0.0, 100.0],
        );
        if let Shape::ParticlesOpaque
        | Shape::ParticlesAdded
        | Shape::ParticlesBlended
        | Shape::ParticlesParted = shape
        {
            crowd.advance(1.5);
        }
        let font = match shape {
            Shape::VectorText | Shape::WrappedText => {
                ctx.load_vector_font(VECTOR_FONT, FontSettings::new(16.0))?
            }
            _ => ctx.default_font().clone(),
        };
        Ok(Self {
            sprite,
            cube,
            post,
            kinds,
            city,
            loading,
            particle,
            particles,
            crowd,
            font,
            shape,
        })
    }
}

impl Game for RustGame {
    fn draw(&mut self, canvas: &mut Canvas) {
        let tint = Color::rgb8(0xff, 0x80, 0x40);
        if let Shape::City = self.shape {
            // In a street among the blocks, a little way up, looking along it.
            let camera = Camera3d::perspective([0.0, 6.0, 0.0], [0.0, 4.0, -20.0], 0.8);
            let view = View3d::new(camera, Rect::new(0.0, 0.0, 320.0, 180.0));
            let mut world = canvas.begin_3d(view);
            let across = 2 * BLOCKS;
            for (i, block) in self.city.iter().enumerate() {
                let [column, row] = [i as u32 % across, i as u32 / across];
                let at = [column, row].map(|n| (n as f32 - BLOCKS as f32 + 0.5) * STREET);
                let placed = Affine3::from_translation([at[0], 0.0, at[1]]);
                world.draw_model(block, placed, Color::WHITE);
            }
            return;
        }
        if let Shape::Billboard
        | Shape::BillboardsAround
        | Shape::BillboardRun
        | Shape::BillboardRunAround
        | Shape::BillboardRunInSight
        | Shape::Cube
        | Shape::CubeRun
        | Shape::CubeRunInSight
        | Shape::CubeRunSun
        | Shape::CubeRunInSightSun
        | Shape::CubesAndPosts
        | Shape::Kinds
        | Shape::KindsAndParticle
        | Shape::Lamps
        | Shape::ParticlesOpaque
        | Shape::ParticlesAdded
        | Shape::ParticlesBlended
        | Shape::ParticlesParted = self.shape
        {
            // A grid on the ground, 100 by 100, seen from above at an angle, or from its middle
            // at a person's height, looking along it.
            let camera = match self.shape {
                Shape::BillboardsAround | Shape::BillboardRunAround => {
                    Camera3d::perspective([50.0, 1.7, 50.0], [50.0, 1.7, 0.0], 0.8)
                }
                _ => Camera3d::perspective([50.0, 60.0, 130.0], [50.0, 0.0, 50.0], 0.8),
            };
            let mut view = View3d::new(camera, Rect::new(0.0, 0.0, 320.0, 180.0));
            if let Shape::CubeRunSun | Shape::CubeRunInSightSun = self.shape {
                view.lighting.shadows = Some(SunShadows::new(30.0));
            }
            let mut world = canvas.begin_3d(view);
            if let Shape::Lamps = self.shape {
                for at in LAMPS {
                    world.add_light(Light {
                        shadows: true,
                        ..Light::point(at, Color::WHITE, LAMP_RANGE)
                    });
                }
            }
            if let Shape::ParticlesOpaque
            | Shape::ParticlesAdded
            | Shape::ParticlesBlended
            | Shape::ParticlesParted = self.shape
            {
                world.draw_particles(&self.crowd, Affine3::IDENTITY);
                if let Shape::ParticlesParted = self.shape {
                    world.set_blend(Some(Blend::Normal));
                    let middle = Affine3::from_translation([50.0, 0.5, 50.0]);
                    world.draw_mesh(&self.cube, middle, None, Color::rgba(1.0, 1.0, 1.0, 0.5));
                }
                return;
            }
            let at = |i: u32| [(i % 100) as f32, 0.0, (i / 100) as f32];
            if let Shape::BillboardRun | Shape::BillboardRunAround | Shape::BillboardRunInSight =
                self.shape
            {
                let billboards = (0..SPRITES).map(|i| (at(i), [0.8, 0.8], Color::WHITE));
                match self.shape {
                    Shape::BillboardRunInSight => {
                        world.draw_billboards_in_sight(&self.sprite, billboards);
                    }
                    _ => world.draw_billboards(&self.sprite, billboards),
                }
                return;
            }
            if let Shape::CubeRun
            | Shape::CubeRunInSight
            | Shape::CubeRunSun
            | Shape::CubeRunInSightSun = self.shape
            {
                let cubes = (0..SPRITES).map(|i| (Affine3::from_translation(at(i)), tint));
                let (cube, sprite) = (&self.cube, Some(&self.sprite));
                match self.shape {
                    Shape::CubeRun | Shape::CubeRunSun => world.draw_meshes(cube, sprite, cubes),
                    _ => world.draw_meshes_in_sight(cube, sprite, cubes),
                }
                return;
            }
            for i in 0..SPRITES {
                let at = at(i);
                match self.shape {
                    Shape::Billboard | Shape::BillboardsAround => {
                        world.draw_billboard(&self.sprite, at, [0.8, 0.8], Color::WHITE);
                    }
                    Shape::CubesAndPosts if i % 2 == 1 => {
                        let placed = Affine3::from_translation(at);
                        world.draw_mesh(&self.post, placed, Some(&self.sprite), tint);
                    }
                    Shape::Kinds | Shape::KindsAndParticle => {
                        let placed = Affine3::from_translation(at);
                        let mesh = &self.kinds[(i % KINDS) as usize];
                        world.draw_mesh(mesh, placed, Some(&self.sprite), tint);
                    }
                    _ => {
                        let placed = Affine3::from_translation(at);
                        world.draw_mesh(&self.cube, placed, Some(&self.sprite), tint);
                    }
                }
            }
            if let Shape::KindsAndParticle = self.shape {
                world.draw_particles(&self.particle, Affine3::IDENTITY);
            }
            return;
        }
        if let Shape::Particles = self.shape {
            canvas.draw_particles(&self.particles);
            return;
        }
        if let Shape::Text | Shape::VectorText | Shape::WrappedText = self.shape {
            let lines = SPRITES as usize / TEXT.len();
            for i in 0..lines {
                let at = [0.0, (i % 18) as f32 * 10.0];
                if let Shape::WrappedText = self.shape {
                    let layout = self.font.layout(TEXT, Some(WRAP));
                    canvas.draw_text_layout(&layout, .., at, Color::WHITE);
                } else {
                    canvas.draw_text(&self.font, TEXT, at, Color::WHITE);
                }
            }
            return;
        }
        for i in 0..SPRITES {
            let [x, y] = position(i);
            let dest = Rect::new(x, y, SIZE as f32, SIZE as f32);
            match self.shape {
                Shape::Sprite => canvas.draw_sprite(&self.sprite, dest, Color::WHITE),
                Shape::Rotated => {
                    canvas.draw_sprite_rotated(&self.sprite, dest, ANGLE, Color::WHITE)
                }
                Shape::Rect => canvas.fill_rect(dest, tint),
                Shape::Billboard
                | Shape::BillboardsAround
                | Shape::BillboardRun
                | Shape::BillboardRunAround
                | Shape::BillboardRunInSight
                | Shape::Cube
                | Shape::CubeRun
                | Shape::CubeRunInSight
                | Shape::CubeRunSun
                | Shape::CubeRunInSightSun
                | Shape::CubesAndPosts
                | Shape::Kinds
                | Shape::KindsAndParticle
                | Shape::Lamps
                | Shape::Particles
                | Shape::ParticlesOpaque
                | Shape::ParticlesAdded
                | Shape::ParticlesBlended
                | Shape::ParticlesParted
                | Shape::Text
                | Shape::VectorText
                | Shape::WrappedText
                | Shape::City => unreachable!("drawn above"),
            }
        }
    }
}

/// A native library that draws the sprite it's given, one at a time or many at once.
#[derive(Default)]
struct Bench {
    sprite: Option<native::Sprite>,
    /// Kept from frame to frame, as a game's bullets would be.
    draws: Vec<native::SpriteDraw>,
}

impl native::Library for Bench {
    const NAME: &str = "bench";

    fn new(_: &mut native::Context) -> native::Result<Self> {
        Ok(Self::default())
    }

    fn register(registry: &mut native::Registry<Self>) {
        registry
            .function("use_sprite", |bench, _, sprite: native::Sprite| {
                bench.sprite = Some(sprite);
                Ok(())
            })
            .function("draw_one", |bench, call, (x, y): (f32, f32)| {
                let sprite = bench.sprite()?;
                call.canvas()?
                    .draw_sprite(sprite, dest([x, y]), native::Color::WHITE);
                Ok(())
            })
            .function("new_pen", |_, _, ()| Ok(Pen))
            .function("draw_many", |bench, call, count: u32| {
                let sprite = bench.sprite()?;
                let canvas = call.canvas()?;
                for i in 0..count {
                    canvas.draw_sprite(sprite, dest(position(i)), native::Color::WHITE);
                }
                Ok(())
            })
            .function("draw_batch", |bench, call, count: u32| {
                let Bench { sprite, draws } = bench;
                let sprite = sprite
                    .as_ref()
                    .ok_or_else(|| native::Error::new("no sprite to draw"))?;
                draws.clear();
                draws.extend((0..count).map(|i| native::SpriteDraw {
                    angle: ANGLE,
                    ..native::SpriteDraw::new(dest(position(i)))
                }));
                call.canvas()?.draw_sprites(sprite, draws);
                Ok(())
            });
        registry
            .class::<Pen>()
            .method("draw", |bench, _, call, (x, y): (f32, f32)| {
                let sprite = bench.sprite()?;
                call.canvas()?
                    .draw_sprite(sprite, dest([x, y]), native::Color::WHITE);
                Ok(())
            });
    }
}

/// An object of the bench library, whose method draws the library's sprite, as `draw_one` does.
struct Pen;

impl native::Class for Pen {
    const NAME: &str = "Pen";
}

impl Bench {
    fn sprite(&self) -> native::Result<&native::Sprite> {
        self.sprite
            .as_ref()
            .ok_or_else(|| native::Error::new("no sprite to draw"))
    }
}

fn dest([x, y]: [f32; 2]) -> native::Rect {
    native::Rect::new(x, y, SIZE as f32, SIZE as f32)
}
