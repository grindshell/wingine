//! Tests for the course example, a 3D game written entirely in Luau, in `examples/course`. They
//! run it headlessly and check its state, which `main.luau` keeps in the global table `course`.

use std::{fs, path::Path};

use wingine::{
    headless::Simulation,
    input::Key,
    runtime::{self, LuauGame},
    scene::SceneFile,
};

const GAME: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/examples/course");

fn simulation() -> Simulation<LuauGame> {
    let config = runtime::config(GAME).expect("settings load");
    let mut simulation = Simulation::new(&config.window, |ctx| {
        LuauGame::load_with(ctx, GAME, &config)
    })
    .expect("game starts");
    simulation.step();
    simulation
}

fn check(simulation: &Simulation<LuauGame>) {
    if let Some(err) = simulation.game().error() {
        panic!("the game stopped: {err}");
    }
}

/// Where the player's feet are.
fn feet(simulation: &mut Simulation<LuauGame>) -> [f32; 3] {
    let (x, y, z) = simulation.eval("course.feet().x, course.feet().y, course.feet().z");
    [x, y, z]
}

/// Where the crate `name` is.
fn crate_at(simulation: &mut Simulation<LuauGame>, name: &str) -> [f32; 3] {
    let (x, y, z) = simulation.eval(&format!(
        "(function()
            local at = course.view:find('crates/{name}'):position_3d()
            return at.x, at.y, at.z
        end)()"
    ));
    [x, y, z]
}

/// Puts the player at `x`, `y`, `z`, standing still.
fn place(simulation: &mut Simulation<LuauGame>, [x, y, z]: [f32; 3]) {
    simulation.exec(&format!(
        "course.player:set_position_3d(vector.create({x}, {y}, {z}))
        course.rising = 0"
    ));
}

/// Holds `keys` together for `seconds`.
fn hold(simulation: &mut Simulation<LuauGame>, keys: &[Key], seconds: f32) {
    for &key in keys {
        simulation.key_down(key);
    }
    simulation.run_for(seconds);
    for &key in keys {
        simulation.key_up(key);
    }
    check(simulation);
}

fn near(actual: f32, expected: f32, tolerance: f32) -> bool {
    (actual - expected).abs() <= tolerance
}

#[test]
fn the_course_is_a_scene_in_the_canonical_layout() {
    let path = Path::new(GAME).join("course.scene.luau");
    // As checked out, which may have turned line endings into CRLF.
    let text = fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
    let scene = SceneFile::parse(&text, &path).unwrap();
    assert!(
        scene.to_luau().unwrap() == text,
        "course.scene.luau isn't in the layout scenes are written in: write it again with \
         `SceneFile::write`"
    );
}

#[test]
fn the_player_starts_on_the_ground_and_the_crates_settle() {
    let mut simulation = simulation();
    simulation.run_for(3.0);
    check(&simulation);
    let [x, y, z] = feet(&mut simulation);
    assert!(x == 0.0 && near(y, 0.0, 0.01) && z == 3.5, "{x}, {y}, {z}");
    assert!(simulation.eval::<bool>("course.grounded"));
    assert_eq!(simulation.eval::<u32>("#course.coins"), 5);
    assert_eq!(simulation.eval::<u32>("course.found"), 0);
    // Where the scene put them, the stack's each half a unit up from the one below.
    for (name, height) in [("ledge_1", 1.0), ("stack_1", 0.0), ("stack_3", 1.0)] {
        let [_, y, _] = crate_at(&mut simulation, name);
        assert!(near(y, height, 0.02), "{name}: {y}");
        let resting = format!("course.world:is_resting(course.view:find('crates/{name}'))");
        assert!(simulation.eval::<bool>(&resting), "{name}");
    }
}

#[test]
fn walls_stop_the_player_without_its_creeping_along_them() {
    let mut simulation = simulation();
    hold(&mut simulation, &[Key::Right], 4.0);
    // Its side, 0.2 from its middle, a hair from the wall's inside, at 5.8.
    let [x, y, z] = feet(&mut simulation);
    assert!(near(x, 5.6, 0.005) && x < 5.6, "{x}");
    assert!(near(y, 0.0, 0.01) && z == 3.5, "{y}, {z}");
}

#[test]
fn the_player_climbs_the_stairs_onto_the_platform() {
    let mut simulation = simulation();
    // In front of the stairs, which rise toward the platform on their left.
    place(&mut simulation, [-1.2, 0.002, -4.0]);
    hold(&mut simulation, &[Key::Left], 1.5);
    let [x, y, _] = feet(&mut simulation);
    assert!(x < -2.8 && near(y, 1.0, 0.01), "{x}, {y}");
    assert!(simulation.eval::<bool>("course.grounded"));
}

#[test]
fn the_player_walks_down_the_slope_picking_up_its_coin() {
    let mut simulation = simulation();
    place(&mut simulation, [-5.0, 1.002, -2.5]);
    simulation.key_down(Key::Down);
    // On the ground all the way down, with nothing to fall from.
    for _ in 0..90 {
        simulation.step();
        assert!(simulation.eval::<bool>("course.grounded"));
    }
    simulation.key_up(Key::Down);
    check(&simulation);
    let [_, y, z] = feet(&mut simulation);
    assert!(z > 0.2 && near(y, 0.0, 0.01), "{y}, {z}");
    assert_eq!(simulation.eval::<u32>("course.found"), 1);
    assert!(simulation.eval::<bool>("course.view:find('coins/slope'):is_visible() == false"));
}

#[test]
fn the_player_jumps_onto_the_block() {
    let mut simulation = simulation();
    // In front of the block, which is too high to step onto.
    place(&mut simulation, [3.5, 0.002, 3.0]);
    hold(&mut simulation, &[Key::Up], 1.0);
    let [_, y, z] = feet(&mut simulation);
    assert!(near(z, 2.2, 0.005) && near(y, 0.0, 0.01), "{y}, {z}");
    // Jumping forward, it picks up the coin over the block, and lands on top.
    simulation.key_down(Key::Up);
    simulation.tap(Key::Space);
    simulation.run_for(0.35);
    simulation.key_up(Key::Up);
    simulation.run_for(0.5);
    check(&simulation);
    let [_, y, z] = feet(&mut simulation);
    assert!(near(y, 0.6, 0.01) && z < 2.0 && z > 1.0, "{y}, {z}");
    assert!(simulation.eval::<bool>("course.grounded"));
    assert_eq!(simulation.eval::<u32>("course.found"), 1);
}

#[test]
fn crates_pushed_off_the_platform_fall_to_the_ground() {
    let mut simulation = simulation();
    // Behind the crate at the platform's front edge, pushing it off, and walking off after it.
    place(&mut simulation, [-3.1, 1.002, -3.0]);
    hold(&mut simulation, &[Key::Down], 1.0);
    simulation.run_for(2.0);
    check(&simulation);
    let [_, y, z] = crate_at(&mut simulation, "ledge_1");
    assert!(z > -1.8 && y < 0.6, "{y}, {z}");
    // The crate beside it is where it was.
    let [x, y, z] = crate_at(&mut simulation, "ledge_2");
    assert!(near(x, -3.7, 0.01) && near(y, 1.0, 0.01) && near(z, -2.1, 0.01));
}

#[test]
fn the_stack_topples_when_pushed() {
    let mut simulation = simulation();
    place(&mut simulation, [3.0, 0.002, -0.5]);
    hold(&mut simulation, &[Key::Up], 1.0);
    simulation.run_for(2.0);
    check(&simulation);
    let highest = ["stack_1", "stack_2", "stack_3"]
        .map(|name| crate_at(&mut simulation, name)[1])
        .into_iter()
        .fold(f32::MIN, f32::max);
    assert!(highest < 0.9, "still stacked: {highest}");
}

#[test]
fn falling_off_the_course_starts_again() {
    let mut simulation = simulation();
    place(&mut simulation, [0.0, 0.002, 4.7]);
    hold(&mut simulation, &[Key::Down], 0.5);
    assert!(!simulation.eval::<bool>("course.grounded"));
    simulation.run_for(1.5);
    check(&simulation);
    let [x, y, z] = feet(&mut simulation);
    assert!(x == 0.0 && near(y, 0.0, 0.01) && z == 3.5, "{x}, {y}, {z}");
}

#[test]
fn crates_that_fall_off_are_gone() {
    let mut simulation = simulation();
    simulation.exec("course.view:find('crates/stack_1'):set_position_3d(vector.create(0, 0, 6))");
    simulation.run_for(2.0);
    check(&simulation);
    assert_eq!(simulation.eval::<u32>("#course.crates"), 4);
    assert!(simulation.eval::<bool>("course.view:find('crates/stack_1') == nil"));
}

#[test]
fn finding_every_coin_finishes_the_course() {
    let mut simulation = simulation();
    // All but the middle one, which the player walks to.
    simulation.exec(
        "for _, coin in course.coins do
            if coin.node:name() ~= 'middle' then
                coin.found = true
                course.found += 1
            end
        end",
    );
    hold(&mut simulation, &[Key::Up], 1.5);
    assert_eq!(simulation.eval::<u32>("course.found"), 5);
    assert!(simulation.eval::<bool>("course.done"));
}

/// Where the figure's node `node`'s `axis` (1 for `x`, 2 for `y`, 3 for `z`) points in the
/// model, as it's posed.
fn axis(simulation: &mut Simulation<LuauGame>, node: &str, axis: usize) -> [f32; 3] {
    let (x, y, z) = simulation.eval(&format!(
        "(function()
            local axis = ({{ course.pose:placed('{node}') }})[{}]
            return axis.x, axis.y, axis.z
        end)()",
        axis + 1
    ));
    [x, y, z]
}

#[test]
fn the_figure_walks_as_it_moves_and_stands_as_it_stops() {
    let mut simulation = simulation();
    simulation.run_for(0.5);
    assert_eq!(simulation.eval::<f32>("course.stride"), 0.0);
    // Its legs swing as it walks, in time with its stride.
    simulation.key_down(Key::Right);
    simulation.run_for(0.5);
    let mut swing = [f32::MAX, f32::MIN];
    for _ in 0..40 {
        simulation.step();
        let [_, _, forward] = axis(&mut simulation, "leg-left", 2);
        swing = [swing[0].min(forward), swing[1].max(forward)];
    }
    simulation.key_up(Key::Right);
    check(&simulation);
    assert!(simulation.eval::<f32>("course.stride") > 0.99);
    assert!(swing[1] - swing[0] > 0.3, "{swing:?}");
    // And stops a moment after it does.
    simulation.run_for(1.0);
    assert!(simulation.eval::<f32>("course.stride") < 0.01);
    let [_, up, _] = axis(&mut simulation, "leg-left", 2);
    assert!(up > 0.999, "{up}");
}

#[test]
fn the_figure_holds_up_the_coins_it_finds() {
    let mut simulation = simulation();
    // Its right arm hangs down at first, as its left does.
    let [_, down, _] = axis(&mut simulation, "arm-right", 2);
    assert!(down > 0.95, "{down}");
    // Down the slope, picking up its coin.
    place(&mut simulation, [-5.0, 1.002, -2.5]);
    hold(&mut simulation, &[Key::Down], 1.5);
    assert_eq!(simulation.eval::<u32>("course.found"), 1);
    // Walking on, its left arm swings, and its right holds the coin out ahead (its `y` back up
    // the arm), as it does once it stops, its left hanging.
    simulation.key_down(Key::Right);
    let mut swing = [f32::MAX, f32::MIN];
    for _ in 0..40 {
        simulation.step();
        let [_, along, ahead] = axis(&mut simulation, "arm-right", 2);
        assert!(along.abs() < 0.2 && ahead < -0.9, "{along}, {ahead}");
        let [_, _, forward] = axis(&mut simulation, "arm-left", 2);
        swing = [swing[0].min(forward), swing[1].max(forward)];
    }
    simulation.key_up(Key::Right);
    assert!(swing[1] - swing[0] > 0.5, "{swing:?}");
    simulation.run_for(1.0);
    check(&simulation);
    let [_, along, ahead] = axis(&mut simulation, "arm-right", 2);
    assert!(along.abs() < 0.2 && ahead < -0.9, "{along}, {ahead}");
    let [_, hanging, _] = axis(&mut simulation, "arm-left", 2);
    assert!(hanging > 0.9, "{hanging}");
    // Drawn with the coin in its hand.
    simulation.screenshot().unwrap();
    check(&simulation);
}

#[test]
fn the_figures_head_turns_toward_the_nearest_coin() {
    let mut simulation = simulation();
    // Facing the camera, along `+z`, with the corner's coin a unit to its side, along `+x`.
    place(&mut simulation, [2.0, 0.002, -4.0]);
    simulation.run_for(1.5);
    check(&simulation);
    assert_eq!(simulation.eval::<f32>("course.facing"), 0.0);
    // As far round as it turns, from looking ahead, give or take its idling.
    let look: f32 = simulation.eval("course.look");
    assert!(near(look, 1.1, 0.01), "{look}");
    let [toward, _, ahead] = axis(&mut simulation, "head", 3);
    assert!(toward > 0.7 && ahead < 0.7, "{toward}, {ahead}");
    // Facing away from the camera, the coin's on its other side.
    hold(&mut simulation, &[Key::Up], 0.1);
    place(&mut simulation, [2.0, 0.002, -4.0]);
    simulation.run_for(1.5);
    let look: f32 = simulation.eval("course.look");
    assert!(near(look, -1.1, 0.01), "{look}");
}

/// How far the figure's head is tipped forward or back: its `z`'s height.
fn nod(simulation: &mut Simulation<LuauGame>) -> f32 {
    axis(simulation, "head", 3)[1].abs()
}

#[test]
fn the_figure_nods_when_every_coin_is_found() {
    let mut simulation = simulation();
    simulation.exec(
        "for _, coin in course.coins do
            if coin.node:name() ~= 'middle' then
                coin.found = true
                course.found += 1
            end
        end",
    );
    simulation.key_down(Key::Up);
    for _ in 0..120 {
        simulation.step();
        if simulation.eval::<bool>("course.done") {
            break;
        }
    }
    simulation.key_up(Key::Up);
    assert!(simulation.eval::<bool>("course.done"));
    // Nodding from the pose it found the last coin in, kept apart from the one drawn.
    let kept = "course.finished_in ~= nil and course.finished_in ~= course.pose";
    assert!(simulation.eval::<bool>(kept));
    let mut deepest: f32 = 0.0;
    for _ in 0..80 {
        simulation.step();
        deepest = deepest.max(nod(&mut simulation));
    }
    check(&simulation);
    assert!(deepest > 0.2, "{deepest}");
    // Then standing, looking ahead.
    let mut after: f32 = 0.0;
    for _ in 0..60 {
        simulation.step();
        after = after.max(nod(&mut simulation));
    }
    assert!(after < 0.12, "{after}");
    // The message is drawn over its head.
    simulation.screenshot().unwrap();
    check(&simulation);
}

/// Where the player's shadow is, how it's pitched and rolled, and whether it shows.
fn shadow(simulation: &mut Simulation<LuauGame>) -> ([f32; 3], [f32; 2], bool) {
    let (x, y, z, pitch, roll, shown) = simulation.eval(
        "(function()
            local at = course.shadow:position_3d()
            local _, pitch, roll = course.shadow:orientation()
            return at.x, at.y, at.z, pitch, roll, course.shadow:is_visible()
        end)()",
    );
    ([x, y, z], [pitch, roll], shown)
}

#[test]
fn the_shadow_is_on_the_ground_under_the_player() {
    let mut simulation = simulation();
    hold(&mut simulation, &[Key::Left, Key::Up], 0.5);
    let [x, _, z] = feet(&mut simulation);
    let ([shadow_x, y, shadow_z], [pitch, roll], shown) = shadow(&mut simulation);
    assert!(shown);
    // A hair over the ground's top, at 0.
    assert!(
        near(shadow_x, x, 1.0e-4) && near(shadow_z, z, 1.0e-4),
        "{shadow_x}, {shadow_z}"
    );
    assert!(near(y, 0.01, 0.002), "{y}");
    assert!(
        pitch.abs() < 1.0e-4 && roll.abs() < 1.0e-4,
        "{pitch}, {roll}"
    );
}

#[test]
fn the_shadow_shows_where_the_player_lands() {
    let mut simulation = simulation();
    // In the air over the block, whose top is at 0.6.
    place(&mut simulation, [3.5, 2.0, 1.5]);
    simulation.step();
    check(&simulation);
    assert!(!simulation.eval::<bool>("course.grounded"));
    let ([x, y, z], _, shown) = shadow(&mut simulation);
    assert!(shown);
    assert!(near(x, 3.5, 1.0e-4) && near(y, 0.61, 0.005) && near(z, 1.5, 1.0e-4));
}

#[test]
fn the_shadow_lies_along_the_slope() {
    let mut simulation = simulation();
    // Over the middle of the slope, which rises by 1 across 2 toward the platform.
    place(&mut simulation, [-5.0, 1.5, -0.8]);
    simulation.step();
    check(&simulation);
    let ([_, y, _], [pitch, roll], shown) = shadow(&mut simulation);
    assert!(shown);
    assert!(near(y, 0.51, 0.01), "{y}");
    assert!(
        near(pitch, 0.5_f32.atan(), 0.01) && roll.abs() < 1.0e-3,
        "{pitch}, {roll}"
    );
}

#[test]
fn the_shadow_is_hidden_off_the_course() {
    let mut simulation = simulation();
    place(&mut simulation, [0.0, 1.0, 8.0]);
    simulation.step();
    check(&simulation);
    let (_, _, shown) = shadow(&mut simulation);
    assert!(!shown);
}

#[test]
fn the_sun_casts_shadows_over_the_course() {
    let mut simulation = simulation();
    simulation.run_for(1.0);
    check(&simulation);
    // The scene's lighting says how far they reach, and a frame takes the sun's map for them.
    assert_eq!(
        simulation.eval::<(f32, f32)>(
            "course.view:lighting().shadows.reach, course.view:lighting().shadows.darkness"
        ),
        (16.0, 0.75)
    );
    assert_eq!(simulation.context().frame_stats().shadow_maps, 1);
    let shaded = simulation.screenshot().unwrap();
    // The next frame, under a sun that casts none, takes no map: the walls', the platform's,
    // the crates' and the player's shadows are gone from the ground, and nothing else has
    // changed but the coins, which have turned a little.
    simulation.exec(
        "local lighting = course.view:lighting()
        lighting.shadows = nil
        course.view:set_lighting(lighting)",
    );
    simulation.step();
    check(&simulation);
    assert_eq!(simulation.context().frame_stats().shadow_maps, 0);
    let open = simulation.screenshot().unwrap();
    let pairs = shaded.pixels().iter().zip(open.pixels());
    let lighter = pairs
        .clone()
        .filter(|(shaded, open)| shaded.saturating_sub(**open) > 20);
    let darker = pairs.filter(|(shaded, open)| open.saturating_sub(**shaded) > 20);
    let [lighter, darker] = [lighter.count(), darker.count()];
    assert!(
        darker > 10_000 && lighter < darker / 20,
        "{darker} channels of the frame were darker in shadow, and {lighter} lighter"
    );
}

/// How far the camera is from what it looks at.
fn camera_distance(simulation: &mut Simulation<LuauGame>) -> f32 {
    simulation.eval(
        "(function()
            local camera = course.camera()
            return vector.magnitude(camera.position - camera.target)
        end)()",
    )
}

#[test]
fn the_mouse_wheel_brings_the_camera_nearer_and_takes_it_farther() {
    let mut simulation = simulation();
    let start = camera_distance(&mut simulation);
    // 4.5 above and 5.5 behind.
    assert!(near(start, 50.5f32.sqrt(), 1e-3), "{start}");

    // Two notches away from the player bring it nearer, by 0.85 a notch, in the frame they turn.
    simulation.scroll(0.0, 2.0);
    simulation.step();
    check(&simulation);
    let nearer = camera_distance(&mut simulation);
    assert!(near(nearer, start * 0.85 * 0.85, 1e-3), "{nearer}");
    simulation.step();
    assert_eq!(camera_distance(&mut simulation), nearer);

    // Toward the player, as far as it goes.
    simulation.scroll(0.0, -20.0);
    simulation.step();
    let farthest = camera_distance(&mut simulation);
    assert!(near(farthest, start * 2.0, 1e-3), "{farthest}");
}

/// A hash of the bits of every crate's position and turn, and the player's feet.
fn hash_of_the_course(simulation: &mut Simulation<LuauGame>) -> u64 {
    let numbers: Vec<f32> = simulation.eval(
        "(function()
            local numbers = {}
            for _, crate in course.crates do
                local at = crate:position_3d()
                local yaw, pitch, roll = crate:orientation()
                for _, n in { at.x, at.y, at.z, yaw, pitch, roll } do
                    table.insert(numbers, n)
                end
            end
            local feet = course.feet()
            for _, n in { feet.x, feet.y, feet.z } do
                table.insert(numbers, n)
            end
            return numbers
        end)()",
    );
    // FNV-1a.
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in numbers.iter().flat_map(|n| n.to_bits().to_le_bytes()) {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

#[test]
fn the_same_run_ends_the_same_to_the_bit_on_every_platform() {
    let mut simulation = simulation();
    // Up the stairs, off the platform pushing its crates, and into the stack.
    place(&mut simulation, [-1.2, 0.002, -4.0]);
    hold(&mut simulation, &[Key::Left], 1.2);
    hold(&mut simulation, &[Key::Left, Key::Down], 0.4);
    hold(&mut simulation, &[Key::Down], 1.0);
    hold(&mut simulation, &[Key::Right], 2.0);
    simulation.tap(Key::Space);
    hold(&mut simulation, &[Key::Right, Key::Up], 2.0);
    simulation.run_for(2.0);
    check(&simulation);
    let hash = hash_of_the_course(&mut simulation);
    // Rapier's enhanced determinism, and `libm` for the rest, make this the same on Windows and
    // Linux, debug and release. A change to how the course plays, or to physics, changes it: as
    // fixed bodies were posed where their nodes are, every number in it moved by 3 tenths of a
    // millionth at most.
    assert_eq!(hash, 0x4087_f9f3_30e4_82f3, "{hash:#x}");
}
