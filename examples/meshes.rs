//! Meshes in a 3D view: crates, a post and a bouncing ball on a field of grass, with a table and
//! barrels loaded from model files, lit by the sun and seen through a camera circling them. The
//! view renders at the canvas's 320x180 pixels, so it keeps the pixel art's look, and a 2D HUD
//! goes over it, with a label that follows the ball.
//!
//! The post flies a flag, a mesh made once and written again every update with its corners where
//! the wind has them (`Context::write_mesh`), which costs less than making a mesh of them anew.
//! Its colors are a texture the example works out, pixel by pixel (`Context::create_texture`),
//! where the grass's is read from a file.
//!
//! Under the ball is a puddle, the one mesh here that blends with what's behind it
//! (`Canvas3d::set_blend`): the grass shows through it, where every other mesh is opaque.
//!
//! The field is a mesh built by hand, a quad for each tile, shaded a little lighter or darker by
//! its corners' colors. It's drawn twice: plain, as the ground, then a little above it showing the
//! grass sprite, whose transparent background shows the ground through. The table and the barrels
//! are models made in Blender (`examples/models`), drawn a draw call for each of their parts.
//!
//! The cursor names the model under it, by the model's triangles (`Model::read_triangles`,
//! `Ray::hit_triangle`) and not its box: between a table's legs, it's over the grass.
//!
//! The table is drawn part by part (`Canvas3d::draw_part`), so the part under the cursor, its top
//! or a leg, shows paler than its material's color, and is named by the node that places it in
//! the file, where that node is in the world (`ModelPart::node`, `Model::node`).
//!
//! Two scarecrows stand in the grass, a skinned model bent by a pose (`Canvas3d::draw_model_posed`):
//! each sways by the file's clip from a time of its own (`Pose::sample`), and droops as the wind
//! drops, the pose mixed toward another clip's (`Pose::mix`). One wears a hat, a model of its own
//! made on the same bones and drawn by the wearer's pose, and each holds a tin, a cube placed
//! where the pose has its hand (`Pose::node`).
//!
//! Left and Right (or A and D) turn the camera round faster either way. Run with
//! `cargo run --example meshes`.

use std::f32::consts::TAU;

use wingine::{
    Context, FrameStats, Game, WindowConfig,
    graphics::{
        Blend, Camera3d, Canvas, Canvas3d, Color, Font, Mesh, MeshData, MeshVertex, Model,
        ModelClip, ModelPart, Pose, Ray, Resolution, Sprite, SpriteSheet, View3d,
    },
    input::Key,
    math::{Affine3, Rect},
};

const RESOLUTION: Resolution = Resolution::Fixed {
    width: 320,
    height: 180,
};
const TILESET: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/examples/kenney_1-bit-pack_transparent-packed.png"
);
const TABLE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/examples/models/table.glb");
const BARREL: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/examples/models/barrel.glb");
const SCARECROW: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/examples/models/scarecrow.glb");
const HAT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/examples/models/scarecrow_hat.glb"
);
/// Where the scarecrows stand, how far each is turned, and how far into its sway each begins,
/// in seconds. The first wears the hat.
const SCARECROWS: [([f32; 3], f32, f32); 2] =
    [([-0.4, 0.0, 2.7], 0.3, 0.0), ([3.0, 0.0, -3.2], -0.7, 0.9)];
/// How long the wind blows, then how long it's still, in seconds, and how long the scarecrows
/// take to droop as it drops, and to rise as it picks up.
const GUST: f32 = 6.0;
const LULL: f32 = 3.0;
const SETTLE: f32 = 0.6;
/// How far along a scarecrow's forearm, from its elbow, the tin it holds is, and how large.
const TIN_ALONG: f32 = 0.44;
const TIN_SIZE: f32 = 0.14;
/// Where the table stands, and how far it's turned.
const TABLE_PLACE: ([f32; 3], f32) = ([2.0, 0.0, -1.6], -0.4);
/// Where the barrels stand, and how far each is turned.
const BARRELS: [([f32; 3], f32); 2] = [([-2.6, 0.0, 0.2], 0.0), ([-3.0, 0.0, -0.6], 0.7)];
/// How many tiles the field is across, each 1 world unit.
const FIELD: u32 = 8;
/// How fast the camera circles, in radians a second, and how much faster it goes turning.
const ORBIT_SPEED: f32 = 0.3;
const TURN_SPEED: f32 = 1.5;
/// How far the camera is from the middle, and how high.
const CAMERA_DISTANCE: f32 = 6.0;
const CAMERA_HEIGHT: f32 = 3.5;
/// How many times a second the ball bounces, and how high.
const BOUNCES: f32 = 0.8;
const BOUNCE_HEIGHT: f32 = 1.2;
const BALL_RADIUS: f32 = 0.4;
/// How wide and deep the puddle under the ball is.
const PUDDLE_SIZE: [f32; 2] = [1.5, 1.1];
/// Where the post stands, by its middle, and how thick and tall it is.
const POST: [f32; 3] = [-2.0, 1.0, 1.5];
const POST_SIZE: [f32; 3] = [0.25, 2.0, 0.25];
/// The flag: how many quads it is across and down, how long and tall it is, how far its fly
/// ripples either way, how many waves it holds, and how many pass along it a second.
const FLAG_QUADS: [u32; 2] = [8, 3];
const FLAG_SIZE: [f32; 2] = [1.2, 0.7];
const FLAG_RIPPLE: f32 = 0.14;
const FLAG_WAVES: f32 = 1.25;
const FLAG_SPEED: f32 = 0.9;

struct Meshes {
    field: Mesh,
    cube: Mesh,
    post: Mesh,
    /// Written every update, as it flies.
    flag: Mesh,
    ball: Mesh,
    /// Flat on the grass under the ball, and drawn blended.
    puddle: Mesh,
    table: Model,
    barrel: Model,
    /// A skinned model, and a hat made on its bones.
    scarecrow: Model,
    hat: Model,
    /// The scarecrow's clips: swaying in the wind, and drooping without it.
    sway: ModelClip,
    droop: ModelClip,
    /// How each scarecrow stands now, set every update.
    poses: [Pose; 2],
    /// The models' triangles, as their files place them, which the cursor is tried against.
    table_triangles: Vec<[[f32; 3]; 3]>,
    barrel_triangles: Vec<[[f32; 3]; 3]>,
    /// Where the cursor is, and the model under it with which of its parts, if it's over the
    /// view and over one.
    cursor: Option<[f32; 2]>,
    under: Option<(&'static str, usize)>,
    grass: Sprite,
    /// What the flag shows, made of pixels worked out here.
    banner: Sprite,
    font: Font,
    /// The camera's angle round the middle, in radians.
    angle: f32,
    /// Seconds since the game began, which bounce the ball.
    time: f32,
    /// The frame before's, to show in the HUD.
    stats: FrameStats,
}

impl Meshes {
    fn new(ctx: &mut Context) -> wingine::Result<Self> {
        let input = ctx.input_mut();
        input.bind("left", [Key::Left, Key::A]);
        input.bind("right", [Key::Right, Key::D]);
        let sheet = SpriteSheet::new(ctx.load_texture(TILESET)?, 16, 16);
        let ([width, height], pixels) = banner();
        let banner = ctx.create_texture(width, height, &pixels)?.sprite();
        // A file with a skin has a skeleton, which poses are made of, and its animations.
        let scarecrow = ctx.load_model(SCARECROW)?;
        let skeleton = scarecrow.skeleton().expect("the scarecrow has a skin");
        let clip = |name: &str| scarecrow.clip(name).expect("the scarecrow's clips").clone();
        Ok(Self {
            sway: clip("Sway"),
            droop: clip("Droop"),
            poses: [skeleton.rest(), skeleton.rest()],
            hat: ctx.load_model(HAT)?,
            scarecrow,
            field: ctx.create_mesh(&field())?,
            cube: ctx.create_mesh(&MeshData::cube(1.0))?,
            post: ctx.create_mesh(&MeshData::cuboid(POST_SIZE))?,
            flag: ctx.create_mesh(&flag(0.0))?,
            ball: ctx.create_mesh(&MeshData::sphere(BALL_RADIUS, 16, 8))?,
            puddle: ctx.create_mesh(&MeshData::plane(PUDDLE_SIZE))?,
            table: ctx.load_model(TABLE)?,
            barrel: ctx.load_model(BARREL)?,
            table_triangles: Model::read_triangles(TABLE)?,
            barrel_triangles: Model::read_triangles(BARREL)?,
            cursor: None,
            under: None,
            grass: sheet.sprite(5, 0),
            banner,
            font: ctx.default_font().clone(),
            angle: 0.6,
            time: 0.0,
            stats: FrameStats::default(),
        })
    }

    fn camera(&self) -> Camera3d {
        let (sin, cos) = self.angle.sin_cos();
        let position = [sin * CAMERA_DISTANCE, CAMERA_HEIGHT, cos * CAMERA_DISTANCE];
        Camera3d::perspective(position, [0.0, 0.5, 0.0], 0.8)
    }

    fn draw_world(&self, view: &mut Canvas3d) {
        let ground = Color::rgb8(0x4f, 0x8a, 0x3c);
        view.draw_mesh(&self.field, Affine3::IDENTITY, None, ground);
        let above = Affine3::from_translation([0.0, 0.01, 0.0]);
        let grass = Color::rgb8(0x8c, 0xd0, 0x5c);
        view.draw_mesh(&self.field, above, Some(&self.grass), grass);

        // Two crates side by side, one on top turned a little, and a post beside them.
        let wood = Color::rgb8(0xb0, 0x7a, 0x48);
        for transform in [
            Affine3::from_translation([-1.0, 0.5, -0.5]),
            Affine3::from_translation([0.1, 0.5, -0.7]) * Affine3::from_rotation_y(0.3),
            Affine3::from_translation([-0.5, 1.5, -0.6]) * Affine3::from_rotation_y(0.8),
        ] {
            view.draw_mesh(&self.cube, transform, None, wood);
        }
        let post = Affine3::from_translation(POST);
        view.draw_mesh(&self.post, post, None, Color::rgb8(0xe0, 0xe0, 0xd8));
        let hoist = Affine3::from_translation(flag_hoist());
        view.draw_mesh(&self.flag, hoist, Some(&self.banner), Color::WHITE);

        // The models, as they were made: a table across from the crates, and barrels by the post.
        // The table part by part, each in its material's color but the one under the cursor.
        for (index, part) in self.table.parts().iter().enumerate() {
            let lit = self.under == Some(("table", index));
            let color = if lit { paler(part.color) } else { part.color };
            view.draw_part(part, placed(TABLE_PLACE), color);
        }
        for barrel in BARRELS {
            view.draw_model(&self.barrel, placed(barrel), Color::WHITE);
        }

        // The scarecrows, each bent by its pose: copies of each part, whatever their poses, are
        // one draw call. The hat is another file's model, drawn by its wearer's pose.
        let tin = Color::rgb8(0x9a, 0xa4, 0xb0);
        for (index, (pose, (position, turn, _))) in self.poses.iter().zip(SCARECROWS).enumerate() {
            let place = placed((position, turn));
            view.draw_model_posed(&self.scarecrow, pose, place, Color::WHITE);
            if index == 0 {
                view.draw_model_posed(&self.hat, pose, place, Color::WHITE);
            }
            view.draw_mesh(&self.cube, place * tin_place(pose), None, tin);
        }

        let ball = Affine3::from_translation(self.ball_position());
        view.draw_mesh(&self.ball, ball, None, Color::rgb8(0xe0, 0x50, 0x40));

        // The puddle under it, as see-through as its tint: blended, it's drawn after everything
        // opaque, wherever it comes here, and hides nothing.
        view.set_blend(Some(Blend::Normal));
        let [x, _, z] = self.ball_position();
        let puddle = Affine3::from_translation([x, 0.02, z]);
        view.draw_mesh(
            &self.puddle,
            puddle,
            None,
            Color::rgba(0.2, 0.42, 0.85, 0.55),
        );
        view.set_blend(None);
    }

    /// The model that shows at `point` of the canvas, and which of its parts, if one does: the
    /// nearest whose triangles the ray through the point meets. A model's box is tried first,
    /// since most rays miss it and a box is one test where a model is a triangle each.
    fn model_at(&self, point: [f32; 2]) -> Option<(&'static str, usize)> {
        let ray = self.camera().ray(point, canvas_size());
        let table = ("table", &self.table, &self.table_triangles, TABLE_PLACE);
        let barrels = BARRELS.map(|place| ("barrel", &self.barrel, &self.barrel_triangles, place));
        let mut nearest: Option<(f32, &'static str, usize)> = None;
        for (name, model, triangles, place) in [table].into_iter().chain(barrels) {
            let Some((distance, triangle)) = hit(&ray, model, triangles, placed(place)) else {
                continue;
            };
            if nearest.is_none_or(|(least, ..)| distance < least) {
                nearest = Some((distance, name, part_of(model, triangle)));
            }
        }
        nearest.map(|(_, name, part)| (name, part))
    }

    /// The name of the table's part under the cursor, if it's over one, and where on the
    /// canvas the node of that name is: a file's node is found by its name, wherever the model
    /// stands.
    fn part_label(&self) -> Option<(&str, [f32; 2])> {
        let (_, index) = self.under.filter(|(name, _)| *name == "table")?;
        let name = self.table.parts()[index].node.as_deref()?;
        let node = placed(TABLE_PLACE) * self.table.node(name)?;
        let at = self.camera().project(node.translation, canvas_size())?;
        Some((name, at))
    }

    /// Where the ball's middle is: bouncing on the spot, slowing toward the top of each bounce.
    fn ball_position(&self) -> [f32; 3] {
        let phase = (self.time * BOUNCES).fract();
        let height = 4.0 * phase * (1.0 - phase) * BOUNCE_HEIGHT;
        [1.5, BALL_RADIUS + height, 1.0]
    }
}

/// How far the scarecrows droop `time` seconds in, from 0, swaying in the wind, to 1, drooping
/// without it: the wind blows for a while, drops, and picks up again.
fn droop_at(time: f32) -> f32 {
    let into = time % (GUST + LULL) - GUST;
    let until = LULL - into;
    (into.min(until) / SETTLE).clamp(0.0, 1.0)
}

/// Where the tin a scarecrow holds is in its model, in `pose`: along its right forearm, which
/// a bone's `y` runs along, as Blender exports bones.
fn tin_place(pose: &Pose) -> Affine3 {
    let hand = pose
        .node("forearm.R")
        .expect("the scarecrow has a right forearm");
    hand * Affine3::from_translation([0.0, TIN_ALONG, 0.0]) * Affine3::from_scale([TIN_SIZE; 3])
}

/// A model's place in the world: standing at a position, turned about its upright.
fn placed((position, turn): ([f32; 3], f32)) -> Affine3 {
    Affine3::from_translation(position) * Affine3::from_rotation_y(turn)
}

/// The canvas's size, which the view fills.
fn canvas_size() -> [f32; 2] {
    match RESOLUTION {
        Resolution::Fixed { width, height } => [width as f32, height as f32],
        Resolution::Window => unreachable!("the example draws at a fixed resolution"),
    }
}

/// How far along `ray` it meets `model`, standing at `place`, by its `triangles`, and which of
/// them it meets first, if it meets any.
fn hit(
    ray: &Ray,
    model: &Model,
    triangles: &[[[f32; 3]; 3]],
    place: Affine3,
) -> Option<(f32, usize)> {
    ray.hit_box(&model.bounds()?.transformed(&place))?;
    let met = triangles
        .iter()
        .enumerate()
        .filter_map(|(index, triangle)| {
            let [a, b, c] = triangle.map(|corner| place.apply(corner));
            Some((ray.hit_triangle(a, b, c)?, index))
        });
    met.min_by(|a, b| a.0.total_cmp(&b.0))
}

/// Which of `model`'s parts the triangle `triangle` of its file is in: a file's triangles are
/// read part by part, in the order the parts are drawn.
fn part_of(model: &Model, triangle: usize) -> usize {
    let mut before = 0;
    let holds = |part: &ModelPart| {
        before += part.mesh.triangle_count() as usize;
        triangle < before
    };
    model.parts().iter().position(holds).unwrap_or(0)
}

/// `color` halfway to white.
fn paler(color: Color) -> Color {
    let half = |c: f32| (c + 1.0) / 2.0;
    Color::rgba(half(color.r), half(color.g), half(color.b), color.a)
}

/// The field: a quad for each tile, facing up, each showing the whole sprite, alternately a
/// little lighter and darker.
fn field() -> MeshData {
    let mut mesh = MeshData::default();
    let half = FIELD as f32 / 2.0;
    for row in 0..FIELD {
        for column in 0..FIELD {
            let [x, z] = [column as f32 - half, row as f32 - half];
            let color = if (row + column) % 2 == 0 {
                Color::WHITE
            } else {
                Color::rgb(0.85, 0.85, 0.85)
            };
            let first = mesh.vertices.len() as u32;
            // From the corner showing the sprite's bottom-left, counter-clockwise seen from above.
            for (corner, uv) in [
                ([x, 0.0, z + 1.0], [0.0, 1.0]),
                ([x + 1.0, 0.0, z + 1.0], [1.0, 1.0]),
                ([x + 1.0, 0.0, z], [1.0, 0.0]),
                ([x, 0.0, z], [0.0, 0.0]),
            ] {
                mesh.vertices.push(MeshVertex {
                    color,
                    ..MeshVertex::new(corner, [0.0, 1.0, 0.0], uv)
                });
            }
            mesh.indices
                .extend([0, 1, 2, 0, 2, 3].map(|corner| first + corner));
        }
    }
    mesh
}

/// Where the top of the flag's hoist is: up the side of the post, just under its top.
fn flag_hoist() -> [f32; 3] {
    let [x, y, z] = POST;
    [x + POST_SIZE[0] / 2.0, y + POST_SIZE[1] / 2.0 - 0.05, z]
}

/// What the flag shows: its size in texels, a texel for each tenth of a unit of the flag, and
/// their sRGB RGBA bytes, row by row from the top. A field of gold with a cross of blue, its
/// upright nearer the hoist.
fn banner() -> ([u32; 2], Vec<u8>) {
    const SIZE: [u32; 2] = [12, 7];
    let [gold, blue] = [[0xe8, 0xc0, 0x40, 0xff], [0x2c, 0x5a, 0xa0, 0xff]];
    let mut pixels = Vec::new();
    for y in 0..SIZE[1] {
        for x in 0..SIZE[0] {
            let crossed = y == SIZE[1] / 2 || x == 3 || x == 4;
            pixels.extend(if crossed { blue } else { gold });
        }
    }
    (SIZE, pixels)
}

/// The flag as it flies at `time`, from the top of its hoist: quads facing `+z` and the same
/// again facing `-z`, since a mesh shows from one side, each corner pushed along `z` by a wave
/// running from the hoist, which stays on the post, and growing toward the fly. Its triangles
/// are between the same corners whenever it is, so one mesh is written with each in turn.
fn flag(time: f32) -> MeshData {
    let [columns, rows] = FLAG_QUADS;
    let [length, height] = FLAG_SIZE;
    let mut mesh = MeshData::default();
    for facing in [1.0, -1.0] {
        let first = mesh.vertices.len() as u32;
        for row in 0..=rows {
            for column in 0..=columns {
                let [along, down] = [column as f32 / columns as f32, row as f32 / rows as f32];
                let wave = TAU * (FLAG_WAVES * along - FLAG_SPEED * time);
                let (sin, cos) = wave.sin_cos();
                // How steeply the flag crosses `z` here, which its surface leans away from.
                let slope = FLAG_RIPPLE / length * (sin + TAU * FLAG_WAVES * along * cos);
                mesh.vertices.push(MeshVertex::new(
                    [along * length, -down * height, FLAG_RIPPLE * along * sin],
                    [-slope * facing, 0.0, facing],
                    [along, down],
                ));
            }
        }
        let across = columns + 1;
        for row in 0..rows {
            for column in 0..columns {
                let corner = first + row * across + column;
                // From the quad's bottom-left, counter-clockwise seen from `+z`.
                let quad = [corner + across, corner + across + 1, corner + 1, corner];
                let order = if facing > 0.0 {
                    [0, 1, 2, 0, 2, 3]
                } else {
                    [0, 2, 1, 0, 3, 2]
                };
                mesh.indices.extend(order.map(|i| quad[i]));
            }
        }
    }
    mesh
}

impl Game for Meshes {
    fn update(&mut self, ctx: &mut Context, dt: f32) {
        let turn = ctx.input().axis("left", "right");
        self.angle += (ORBIT_SPEED + turn * TURN_SPEED) * dt;
        self.time += dt;
        ctx.write_mesh(&self.flag, &flag(self.time).vertices)
            .expect("the flag has as many corners however it flies");
        // Each scarecrow where its sway has it now, and as far toward its droop as the wind has
        // dropped: a pose is set from a clip at a time, and mixed with another.
        let drooping = droop_at(self.time);
        for (pose, (.., begins)) in self.poses.iter_mut().zip(SCARECROWS) {
            pose.sample(&self.sway, (self.time + begins) % self.sway.duration());
            if drooping > 0.0 {
                let mut drooped = pose.clone();
                drooped.sample(&self.droop, 0.0);
                pose.mix(&drooped, drooping);
            }
        }
        self.cursor = ctx.input().mouse_position();
        self.under = self.cursor.and_then(|cursor| self.model_at(cursor));
        self.stats = ctx.frame_stats();
    }

    fn draw(&mut self, canvas: &mut Canvas) {
        canvas.clear(Color::rgb8(0x8c, 0xc4, 0xe8));
        let rect = Rect::new(0.0, 0.0, canvas.width(), canvas.height());
        let camera = self.camera();
        self.draw_world(&mut canvas.begin_3d(View3d::new(camera, rect)));

        // The HUD, over the view: its shade first, so the text after it is drawn in one call.
        let shade = Color::rgba(0.0, 0.0, 0.0, 0.5);
        canvas.fill_rect(Rect::new(0.0, 0.0, canvas.width(), 14.0), shade);

        // A label over the ball, wherever it shows.
        let [x, y, z] = self.ball_position();
        let above = [x, y + BALL_RADIUS + 0.2, z];
        if let Some([x, y]) = camera.project(above, [rect.w, rect.h]) {
            let label = "ball";
            let width = self.font.measure(label)[0];
            canvas.draw_text(&self.font, label, [x - width / 2.0, y - 10.0], Color::WHITE);
        }

        // The model under the cursor, named beside it, and the part of the table under it, named
        // over where its node is.
        if let (Some([x, y]), Some((name, _))) = (self.cursor, self.under) {
            canvas.draw_text(&self.font, name, [x + 8.0, y - 4.0], Color::WHITE);
        }
        if let Some((part, [x, y])) = self.part_label() {
            let width = self.font.measure(part)[0];
            let gold = Color::rgb8(0xf0, 0xd0, 0x70);
            canvas.draw_text(&self.font, part, [x - width / 2.0, y - 10.0], gold);
        }

        let stats = format!(
            "{} triangles, {} draw calls",
            self.stats.triangles, self.stats.draw_calls
        );
        canvas.draw_text(&self.font, &stats, [4.0, 3.0], Color::WHITE);
        let hint = "Left/Right: turn";
        let width = self.font.measure(hint)[0];
        let corner = [canvas.width() - width - 4.0, canvas.height() - 12.0];
        canvas.draw_text(&self.font, hint, corner, Color::WHITE);
    }
}

fn config() -> WindowConfig {
    WindowConfig {
        title: "Wingine - meshes".into(),
        width: 960,
        height: 540,
        resolution: RESOLUTION,
        ..Default::default()
    }
}

fn main() -> wingine::Result<()> {
    env_logger::init();
    wingine::run(config(), Meshes::new)
}

/// Drives the example without a window.
#[cfg(test)]
mod tests {
    use wingine::headless::Simulation;

    use super::*;

    fn simulation() -> Simulation<Meshes> {
        Simulation::new(&config(), Meshes::new).expect("a GPU adapter is available")
    }

    #[test]
    fn draws_each_run_of_a_mesh_in_one_call() {
        let mut simulation = simulation();
        simulation.run_frames(2);
        let stats = simulation.game().stats;
        let game = simulation.game();
        let triangles = 2 * field().triangle_count()
            + 3 * MeshData::cube(1.0).triangle_count()
            + MeshData::cuboid(POST_SIZE).triangle_count()
            + flag(0.0).triangle_count()
            + MeshData::sphere(BALL_RADIUS, 16, 8).triangle_count()
            + MeshData::plane(PUDDLE_SIZE).triangle_count()
            + game.table.triangle_count() as usize
            + BARRELS.len() * game.barrel.triangle_count() as usize
            + SCARECROWS.len() * game.scarecrow.triangle_count() as usize
            + game.hat.triangle_count() as usize
            + SCARECROWS.len() * MeshData::cube(1.0).triangle_count();
        assert_eq!(stats.triangles as usize, triangles);
        // The field, then the field again showing grass, the three crates, one mesh, together
        // with the scarecrows' tins, which are that mesh too, the post, the flag, the table's
        // top, then its four legs together, the two barrels together, the scarecrows, each of
        // their four parts together though each is in a pose of its own, the hat, the ball, and
        // the puddle, blended, after them all, then the HUD: its shade, then its text.
        assert_eq!(
            stats.draw_calls,
            1 + 1 + 1 + 1 + 1 + 2 + 1 + 4 + 1 + 1 + 1 + 2
        );
    }

    /// Where `point` of a scarecrow's model shows on a screenshot, the scarecrow standing at
    /// `place` of `SCARECROWS`.
    fn shown(game: &Meshes, place: usize, point: [f32; 3]) -> [u32; 2] {
        let (position, turn, _) = SCARECROWS[place];
        let world = placed((position, turn)).apply(point);
        let [x, y] = game.camera().project(world, canvas_size()).unwrap();
        // The window is three times the canvas.
        [(x * 3.0) as u32, (y * 3.0) as u32]
    }

    #[test]
    fn the_scarecrows_sway_each_from_a_time_of_its_own_and_droop_when_the_wind_drops() {
        let mut simulation = simulation();
        simulation.run_for(1.0);
        let game = simulation.game();
        assert_eq!(droop_at(game.time), 0.0);
        assert_ne!(game.poses[0], game.poses[1], "each in a pose of its own");
        let mut swaying = game.poses[0].clone();
        swaying.sample(&game.sway, game.time % game.sway.duration());
        assert_eq!(game.poses[0], swaying, "as its clip has it now");
        let hand = |pose: &Pose| pose.node("forearm.L").unwrap().apply([0.0, 0.3, 0.0]);
        let blown = hand(&game.poses[0])[1];

        // The wind drops: both go to the one pose, their arms hanging.
        simulation.run_for(GUST + SETTLE);
        let game = simulation.game();
        assert_eq!(droop_at(game.time), 1.0);
        let mut drooped = game.poses[0].clone();
        drooped.sample(&game.droop, 0.0);
        for pose in &game.poses {
            let apart = sub(hand(pose), hand(&drooped)).map(f32::abs);
            assert!(apart.iter().all(|&away| away < 1e-4), "{apart:?}");
        }
        assert!(hand(&drooped)[1] < blown - 0.1, "its hand hangs lower");
        // On the way, it's between the two.
        assert!((droop_at(GUST + SETTLE / 2.0) - 0.5).abs() < 1e-5);
        assert!((droop_at(GUST + LULL - SETTLE / 4.0) - 0.25).abs() < 1e-5);
        assert_eq!(
            droop_at(GUST + LULL + 1.0),
            0.0,
            "and the wind picks up again"
        );
    }

    fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
        [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
    }

    #[test]
    fn a_scarecrows_hat_and_tin_go_where_its_pose_puts_its_head_and_hand() {
        let mut simulation = simulation();
        // Stopped where the first scarecrow is seen from the front, a little into its sway.
        simulation.game_mut().angle = 0.2;
        simulation.run_frames(30);
        let frame = simulation.screenshot().unwrap();
        let game = simulation.game();
        let pose = &game.poses[0];
        let rest = pose.skeleton().rest();
        // Where a joint puts a point of the model: by where the joint is, and where it was as
        // the model was made, which is what binds a mesh Blender skinned.
        let posed = |pose: &Pose, joint: &str, point: [f32; 3]| {
            let bound = rest.node(joint).unwrap().inverse().unwrap();
            (pose.node(joint).unwrap() * bound).apply(point)
        };
        let felt = |[r, g, b, _]: [u8; 4]| b >= g && b + 8 >= r;
        // The hat's crown, as modelled, is over the head: it shows where the head is now.
        let crown = [0.0, 1.7, 0.0];
        let [x, y] = shown(game, 0, posed(pose, "head", crown));
        assert!(felt(frame.pixel(x, y)), "{:?}", frame.pixel(x, y));
        // The other scarecrow wears none: its sack shows there, warmer than felt.
        let [x, y] = shown(game, 1, posed(&game.poses[1], "head", [0.0, 1.5, 0.0]));
        assert!(!felt(frame.pixel(x, y)), "{:?}", frame.pixel(x, y));
        // Its tin is at the end of its right forearm, a bluish grey no other part of it is.
        let tin = tin_place(pose).translation;
        let [x, y] = shown(game, 0, tin);
        let [r, g, b, _] = frame.pixel(x, y);
        assert!(b > r && b > g, "{:?}", [r, g, b]);
        let hand = posed(pose, "forearm.R", [-0.78, 1.26, 0.0]);
        assert!(
            sub(tin, hand).iter().all(|away| away.abs() < 0.4),
            "by its hand"
        );
    }

    #[test]
    fn the_flag_is_written_as_it_flies() {
        let mut simulation = simulation();
        simulation.run_frames(1);
        let early = simulation.game().flag.bounds().unwrap();
        simulation.run_frames(20);
        let game = simulation.game();
        let later = game.flag.bounds().unwrap();
        assert_eq!(Some(later), flag(game.time).bounds(), "as it flies now");
        assert_ne!(early, later, "it flew on");
        // Its hoist stays on the post, and its fly within its ripple.
        for bounds in [early, later] {
            assert_eq!([bounds.min[0], bounds.max[0]], [0.0, FLAG_SIZE[0]]);
            assert!(bounds.min[2] >= -FLAG_RIPPLE && bounds.max[2] <= FLAG_RIPPLE);
        }
        // Both faces lean as the surface does, each away from the other.
        let data = flag(game.time);
        let half = data.vertices.len() / 2;
        for (front, back) in data.vertices[..half].iter().zip(&data.vertices[half..]) {
            assert_eq!(front.position, back.position);
            assert_eq!(front.normal.map(|v| -v), back.normal);
        }
    }

    #[test]
    fn the_flag_shows_colors_worked_out_here() {
        let ([width, height], pixels) = banner();
        assert_eq!(pixels.len() as u32, width * height * 4);
        let simulation = simulation();
        let shown = &simulation.game().banner;
        assert_eq!(
            [shown.width(), shown.height()],
            [width as f32, height as f32]
        );
    }

    #[test]
    fn the_models_are_the_props_made_for_them() {
        let simulation = simulation();
        let game = simulation.game();
        // A top and four legs that share a mesh, each a box.
        assert_eq!(game.table.parts().len(), 5);
        assert_eq!(game.table.triangle_count(), 5 * 12);
        let bounds = game.barrel.bounds().unwrap();
        assert_eq!(bounds.min[1], 0.0, "standing on its origin");
        assert!((bounds.max[1] - 0.7).abs() < 1e-6);
    }

    #[test]
    fn the_cursor_names_a_model_by_its_triangles_not_its_box() {
        let mut simulation = simulation();
        simulation.run_frames(1);
        let game = simulation.game();
        assert_eq!(game.under, None, "the cursor isn't over the window");
        assert_eq!(
            game.table_triangles.len() as u32,
            game.table.triangle_count()
        );
        assert_eq!(
            game.barrel_triangles.len() as u32,
            game.barrel.triangle_count()
        );

        // Every pixel of the view: under more of them is the table's box than the table.
        let camera = game.camera();
        let size = [320.0, 180.0];
        let table = placed(TABLE_PLACE);
        let bounds = game.table.bounds().unwrap().transformed(&table);
        let [mut boxed, mut shown] = [0, 0];
        let mut between = None;
        for y in 0..180 {
            for x in 0..320 {
                let point = [x as f32 + 0.5, y as f32 + 0.5];
                let named = game.model_at(point).map(|(name, _)| name);
                if camera.ray(point, size).hit_box(&bounds).is_none() {
                    assert_ne!(named, Some("table"), "{point:?}");
                    continue;
                }
                boxed += 1;
                match named {
                    Some("table") => shown += 1,
                    None => between = Some(point),
                    Some(_) => {}
                }
            }
        }
        assert!(shown > 200 && boxed > shown + 200, "{shown} of {boxed}");
        assert!(between.is_some(), "the grass shows past its legs");

        // The cursor over the middle of the table's top, and of a barrel, names each.
        let top = game.table.bounds().unwrap().max[1];
        let (position, _) = BARRELS[0];
        let places = [
            ("table", table.apply([0.0, top, 0.0])),
            ("barrel", [position[0], 0.35, position[2]]),
        ];
        for (name, place) in places {
            let [x, y] = simulation.game().camera().project(place, size).unwrap();
            simulation.move_mouse(x, y);
            simulation.step();
            assert_eq!(simulation.game().under.map(|(name, _)| name), Some(name));
        }
        // Off the models, it names nothing.
        simulation.move_mouse(4.0, 170.0);
        simulation.step();
        assert_eq!(simulation.game().under, None);
    }

    #[test]
    fn the_cursor_names_the_part_of_the_table_under_it_by_its_node() {
        let mut simulation = simulation();
        simulation.run_frames(1);
        let game = simulation.game();
        // The file names the node that places each part, and the material it's colored by.
        let parts = game.table.parts();
        let names: Vec<_> = parts.iter().map(|part| part.node.as_deref()).collect();
        let top = names
            .iter()
            .position(|name| *name == Some("Table"))
            .unwrap();
        assert_eq!(parts[top].material.as_deref(), Some("Table top"));
        let legs = names
            .iter()
            .flatten()
            .filter(|name| name.starts_with("Leg "));
        assert_eq!(legs.count(), 4);
        // Each node is where its part is, and a model's triangles are its parts', in turn.
        for (index, part) in parts.iter().enumerate() {
            let name = part.node.as_deref().unwrap();
            assert_eq!(game.table.node(name), Some(part.transform), "{name}");
            assert_eq!(part_of(&game.table, index * 12), index);
            assert_eq!(part_of(&game.table, index * 12 + 11), index);
            // Every corner of its twelve triangles is in the box about it.
            let bounds = part.mesh.bounds().unwrap().transformed(&part.transform);
            let within = |corner: &[f32; 3]| {
                (0..3).all(|axis| {
                    corner[axis] > bounds.min[axis] - 1e-4 && corner[axis] < bounds.max[axis] + 1e-4
                })
            };
            let own = &game.table_triangles[index * 12..index * 12 + 12];
            assert!(own.iter().flatten().all(within), "{name}");
        }
        assert!(game.table.node("Drawer").is_none());
        assert_eq!(game.part_label(), None, "the cursor isn't over the window");

        // Over every pixel of the view, the table's top shows, and a leg of it at least.
        let mut shown = vec![0; parts.len()];
        for y in 0..180 {
            for x in 0..320 {
                if let Some(("table", part)) = game.model_at([x as f32 + 0.5, y as f32 + 0.5]) {
                    shown[part] += 1;
                }
            }
        }
        assert!(shown[top] > 100, "{shown:?}");
        assert!(shown.iter().filter(|&&pixels| pixels > 0).count() >= 2);

        // The cursor over the middle of its top names the top, over where its node is.
        let table = placed(TABLE_PLACE);
        let height = game.table.bounds().unwrap().max[1];
        let size = canvas_size();
        let [x, y] = game
            .camera()
            .project(table.apply([0.0, height, 0.0]), size)
            .unwrap();
        simulation.move_mouse(x, y);
        simulation.step();
        let game = simulation.game();
        assert_eq!(game.under, Some(("table", top)));
        let (name, at) = game.part_label().unwrap();
        assert_eq!(name, "Table");
        let node = table.apply(game.table.node("Table").unwrap().translation);
        let [x, y] = game.camera().project(node, size).unwrap();
        assert!(
            (at[0] - x).abs() < 0.01 && (at[1] - y).abs() < 0.01,
            "{at:?}"
        );
        // A barrel is one part, and no part of the table.
        let (position, _) = BARRELS[0];
        let place = [position[0], 0.35, position[2]];
        let [x, y] = game.camera().project(place, size).unwrap();
        simulation.move_mouse(x, y);
        simulation.step();
        assert_eq!(simulation.game().under, Some(("barrel", 0)));
        assert_eq!(simulation.game().part_label(), None);
    }

    #[test]
    fn the_part_under_the_cursor_is_drawn_paler_in_as_many_draw_calls() {
        let mut simulation = simulation();
        simulation.run_frames(2);
        let before = simulation.game().stats;
        let game = simulation.game();
        let top = game.table.bounds().unwrap().max[1];
        let over = placed(TABLE_PLACE).apply([0.0, top, 0.0]);
        let [x, y] = game.camera().project(over, canvas_size()).unwrap();
        simulation.move_mouse(x, y);
        simulation.run_frames(2);
        let game = simulation.game();
        assert!(matches!(game.under, Some(("table", _))));
        // A part's color is each draw's own, so the table's parts batch as they did, with the
        // labels' text in the HUD's one call.
        assert_eq!(game.stats.draw_calls, before.draw_calls);
        assert_eq!(game.stats.triangles, before.triangles);
        let wood = game.table.parts()[0].color;
        let lit = paler(wood);
        assert!(lit.r > wood.r && lit.g > wood.g && lit.b > wood.b && lit.a == wood.a);
    }

    #[test]
    fn turning_moves_the_camera_round_faster() {
        let mut simulation = simulation();
        let start = simulation.game().angle;
        simulation.hold(Key::Right, 1.0);
        let right = simulation.game().angle - start;
        assert!(
            (right - (ORBIT_SPEED + TURN_SPEED)).abs() < 0.05,
            "turned {right}"
        );

        let start = simulation.game().angle;
        simulation.hold(Key::A, 1.0);
        let left = simulation.game().angle - start;
        assert!(
            (left - (ORBIT_SPEED - TURN_SPEED)).abs() < 0.05,
            "turned {left}"
        );
    }

    #[test]
    fn the_ball_bounces_on_the_ground() {
        let mut simulation = simulation();
        let mut lowest = f32::INFINITY;
        let mut highest = f32::NEG_INFINITY;
        for _ in 0..90 {
            simulation.run_frames(1);
            let [_, y, _] = simulation.game().ball_position();
            lowest = lowest.min(y);
            highest = highest.max(y);
        }
        assert!((lowest - BALL_RADIUS).abs() < 0.1, "lowest {lowest}");
        assert!(
            (highest - BALL_RADIUS - BOUNCE_HEIGHT).abs() < 0.05,
            "highest {highest}"
        );
    }

    #[test]
    fn the_label_follows_the_ball() {
        let simulation = simulation();
        let game = simulation.game();
        let [x, y, z] = game.ball_position();
        let size = [320.0, 180.0];
        let middle = game.camera().project([x, y, z], size).unwrap();
        let above = game.camera().project([x, y + 1.0, z], size).unwrap();
        assert!(middle[0] > 0.0 && middle[0] < size[0] && middle[1] < size[1]);
        assert!(
            above[1] < middle[1],
            "higher in the world is higher on screen"
        );
    }
}
