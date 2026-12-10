//! The binary interface between Wingine and the native libraries its Luau runtime loads.
//!
//! Libraries don't use this crate directly: they're written with `wingine-native`, which wraps
//! it. Everything here crosses between separately compiled binaries, so it's `#[repr(C)]` and
//! changes only with the ABI version. Additions bump [`ABI_MINOR`]; anything else bumps
//! [`ABI_MAJOR`]. The engine loads a library built for the same major version and the same or an
//! older minor version.
//!
//! A library exports one function, [`ENTRY_SYMBOL`], which returns a static [`Library`]. The
//! engine checks its version, then calls its `register` once per process with the [`Host`]: a
//! table of everything the engine offers, as function pointers, so libraries link nothing from
//! the engine. `register` describes the library through the registration functions: its global
//! functions, its classes of objects and their methods, and the callbacks the engine makes for
//! each game, from creating the library's state for the game to hooks around `update` and
//! `draw`.
//!
//! The rules every callback follows:
//!
//! - Pointers the engine passes in, and strings and objects reached through them, are valid only
//!   until the callback returns. Pointers a library passes to the engine are valid only for that
//!   call; the engine copies what it keeps.
//! - Memory is freed by whoever allocated it, since each binary has its own allocator.
//! - A callback that fails sets its error with [`Host::set_error`] and returns [`Status::ERROR`].
//!   Functions the engine provides fail the same way, and [`Host::error`] reads their error.
//! - Panics must not unwind into the engine.
//! - A game's callbacks run on the thread running that game. Several games may run in one
//!   process, on different threads, so whatever a library keeps outside its per-game state must
//!   be thread-safe, including the `data` passed with each registered callback.

#![no_std]

use core::{
    ffi::c_void,
    marker::{PhantomData, PhantomPinned},
};

pub const ABI_MAJOR: u16 = 0;
/// 1: the first version. 2: [`Host::draw_sprites`]. 3: 3D: meshes, vectors, and views drawn
/// in, from [`Host::create_mesh`] on. 4: [`Host::set_blend`]. 5: lists: buffers and arrays, from
/// [`Host::arg_buffer`] on. 6: what a library's definitions say, from
/// [`Host::describe_function`] on. 7: glow, [`Host::draw_meshes_glowing`] and
/// [`Host::draw_billboards_glowing`]. 8: [`Host::write_mesh`]. 9: what a view sees,
/// [`Host::view_sight`] and [`Sight`]. 10: [`Host::draw_meshes_with`] and [`MeshOptions`].
/// 11: [`Host::write_sprite`]. 12: [`Host::draw_billboards_with`] and [`BillboardOptions`].
pub const ABI_MINOR: u16 = 12;

/// The name of the function a library exports, an [`Entry`].
pub const ENTRY_SYMBOL: &[u8] = b"wingine_library\0";

/// The function a library exports as [`ENTRY_SYMBOL`].
pub type Entry = unsafe extern "C" fn() -> *const Library;

/// How a library describes itself.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Library {
    /// The ABI version the library was built for.
    pub abi_major: u16,
    pub abi_minor: u16,
    /// The name of the library's global table in Luau: a Luau identifier.
    pub name: Str,
    /// Registers the library's functions, classes and callbacks, once per process.
    pub register: unsafe extern "C" fn(host: *const Host, registry: *mut Registry) -> Status,
}

// The name is a static string.
unsafe impl Send for Library {}
unsafe impl Sync for Library {}

/// Whether a call succeeded.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Status(pub u32);

impl Status {
    pub const OK: Self = Self(0);
    pub const ERROR: Self = Self(1);
}

/// When a hook runs: before or after the game's own `update` or `draw`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Phase(pub u32);

impl Phase {
    pub const BEFORE: Self = Self(0);
    pub const AFTER: Self = Self(1);
}

/// How important a logged message is, as the `log` crate's levels.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Level(pub u32);

impl Level {
    pub const ERROR: Self = Self(1);
    pub const WARN: Self = Self(2);
    pub const INFO: Self = Self(3);
    pub const DEBUG: Self = Self(4);
    pub const TRACE: Self = Self(5);
}

/// A borrowed UTF-8 string, not NUL-terminated.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Str {
    pub ptr: *const u8,
    pub len: usize,
}

impl Str {
    pub const fn new(text: &str) -> Self {
        Self {
            ptr: text.as_ptr(),
            len: text.len(),
        }
    }

    /// The string's bytes, which should be UTF-8.
    ///
    /// # Safety
    ///
    /// `ptr` must point to `len` bytes that stay valid and unchanged for `'a`.
    pub unsafe fn as_bytes<'a>(self) -> &'a [u8] {
        if self.len == 0 {
            return &[];
        }
        // SAFETY: the caller's promise.
        unsafe { core::slice::from_raw_parts(self.ptr, self.len) }
    }
}

impl Default for Str {
    fn default() -> Self {
        Self::new("")
    }
}

/// An RGBA color with sRGB components from 0 to 1, as Wingine's `Color`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const TRANSPARENT: Self = Self::rgba(0.0, 0.0, 0.0, 0.0);
    pub const BLACK: Self = Self::rgb(0.0, 0.0, 0.0);
    pub const WHITE: Self = Self::rgb(1.0, 1.0, 1.0);

    pub const fn rgb(r: f32, g: f32, b: f32) -> Self {
        Self::rgba(r, g, b, 1.0)
    }

    pub const fn rgba(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    pub const fn rgb8(r: u8, g: u8, b: u8) -> Self {
        Self::rgba8(r, g, b, 255)
    }

    pub const fn rgba8(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self::rgba(
            r as f32 / 255.0,
            g as f32 / 255.0,
            b as f32 / 255.0,
            a as f32 / 255.0,
        )
    }
}

/// A rectangle whose top-left corner is `x`, `y`, as Wingine's `Rect`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
}

/// A sprite as [`Host::draw_sprites`] draws it: stretched over `dest`, then rotated by `angle`
/// radians about the center of `dest`, its colors multiplied by `tint`. Positive angles turn
/// clockwise, since `y` grows downward.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpriteDraw {
    pub dest: Rect,
    pub angle: f32,
    pub tint: Color,
}

impl SpriteDraw {
    /// A sprite stretched over `dest`, unturned and untinted.
    pub const fn new(dest: Rect) -> Self {
        Self {
            dest,
            angle: 0.0,
            tint: Color::WHITE,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    pub width: f32,
    pub height: f32,
}

impl Size {
    pub const fn new(width: f32, height: f32) -> Self {
        Self { width, height }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

/// A point or a direction in 3D, as Luau's vectors and Wingine's `[f32; 3]`. World coordinates
/// are right-handed with `y` up.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Self = Self::new(0.0, 0.0, 0.0);
    pub const ONE: Self = Self::new(1.0, 1.0, 1.0);
    pub const Y: Self = Self::new(0.0, 1.0, 0.0);

    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }
}

/// A 3D transform, as Wingine's `Affine3`: where it takes each unit axis, then the origin. A
/// point `p` goes to `x_axis * p.x + y_axis * p.y + z_axis * p.z + translation`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine3 {
    pub x_axis: Vec3,
    pub y_axis: Vec3,
    pub z_axis: Vec3,
    pub translation: Vec3,
}

impl Affine3 {
    pub const IDENTITY: Self = Self::from_scale(Vec3::ONE);

    /// Moves things by `translation`.
    pub const fn from_translation(translation: Vec3) -> Self {
        Self {
            translation,
            ..Self::IDENTITY
        }
    }

    /// Scales things along each axis about the origin.
    pub const fn from_scale(scale: Vec3) -> Self {
        Self {
            x_axis: Vec3::new(scale.x, 0.0, 0.0),
            y_axis: Vec3::new(0.0, scale.y, 0.0),
            z_axis: Vec3::new(0.0, 0.0, scale.z),
            translation: Vec3::ZERO,
        }
    }

    /// Scales things by `scale` along every axis, then moves them by `translation`.
    pub const fn from_scale_translation(scale: f32, translation: Vec3) -> Self {
        Self {
            translation,
            ..Self::from_scale(Vec3::new(scale, scale, scale))
        }
    }
}

impl Default for Affine3 {
    fn default() -> Self {
        Self::IDENTITY
    }
}

/// A corner of a mesh's triangles, as Wingine's `MeshVertex`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeshVertex {
    pub position: Vec3,
    /// Which way the surface faces here, for lighting. Its length doesn't matter.
    pub normal: Vec3,
    /// Where on the sprite the mesh shows this corner, from 0 at the sprite's left and top to 1
    /// at its right and bottom.
    pub u: f32,
    pub v: f32,
    /// Multiplies the sprite's colors here, as a tint does.
    pub color: Color,
}

impl MeshVertex {
    /// A white corner at `position` facing `normal`, showing the sprite's top-left.
    pub const fn new(position: Vec3, normal: Vec3) -> Self {
        Self {
            position,
            normal,
            u: 0.0,
            v: 0.0,
            color: Color::WHITE,
        }
    }
}

/// How a [`Camera3d`] projects what it sees.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Projection(pub u32);

impl Projection {
    /// Things farther away look smaller, as to an eye.
    pub const PERSPECTIVE: Self = Self(0);
    /// Things look the same size however far away they are.
    pub const ORTHOGRAPHIC: Self = Self(1);
}

/// How what's drawn mixes with what's under it, as Wingine's `Blend`. Since 0.4.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Blend(pub u32);

impl Blend {
    /// Covers what's under it as much as it's opaque, as drawing does by default.
    pub const NORMAL: Self = Self(0);
    /// Adds its color, scaled by its alpha, to what's under it.
    pub const ADD: Self = Self(1);
    /// Multiplies what's under it by its color, where it's opaque.
    pub const MULTIPLY: Self = Self(2);
    /// Brightens what's under it as much as its color is bright, never past white.
    pub const SCREEN: Self = Self(3);
}

/// A camera looking into a 3D world, as Wingine's `Camera3d`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera3d {
    pub position: Vec3,
    /// The point it looks at, which shows at the middle of the view.
    pub target: Vec3,
    /// Which way is up, which points up the view as near as it can.
    pub up: Vec3,
    pub projection: Projection,
    /// With [`Projection::PERSPECTIVE`], the angle the view takes in from its bottom edge to its
    /// top, in radians, between 0 and pi.
    pub fov_y: f32,
    /// With [`Projection::ORTHOGRAPHIC`], how many world units the view shows from its bottom
    /// edge to its top.
    pub height: f32,
    /// How near and how far from the camera things can be and still show: `near` above 0, and
    /// `far` above it.
    pub near: f32,
    pub far: f32,
}

impl Camera3d {
    /// A camera at `position` looking at `target` in perspective, `fov_y` radians of the world
    /// showing from the view's bottom edge to its top. Up is `+y`, and it sees from 0.1 to 1000
    /// world units away.
    pub const fn perspective(position: Vec3, target: Vec3, fov_y: f32) -> Self {
        Self {
            position,
            target,
            up: Vec3::Y,
            projection: Projection::PERSPECTIVE,
            fov_y,
            height: 0.0,
            near: 0.1,
            far: 1000.0,
        }
    }

    /// A camera at `position` looking at `target` without perspective, `height` world units
    /// showing from the view's bottom edge to its top. Up is `+y`, and it sees from 0.1 to 1000
    /// world units away.
    pub const fn orthographic(position: Vec3, target: Vec3, height: f32) -> Self {
        Self {
            projection: Projection::ORTHOGRAPHIC,
            fov_y: 0.0,
            height,
            ..Self::perspective(position, target, 0.0)
        }
    }
}

/// How a 3D view is lit, as Wingine's `Lighting`: by a sun whose light goes one way, and by light
/// from all around.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lighting {
    /// The way the sun's light goes. Its length doesn't matter.
    pub direction: Vec3,
    /// The sun's light on surfaces facing it.
    pub color: Color,
    /// Light on every surface.
    pub ambient: Color,
}

impl Lighting {
    /// A sun high above and a little in front, to the right, as Wingine's default.
    pub const DEFAULT: Self = Self {
        direction: Vec3::new(-0.3, -1.0, -0.5),
        color: Color::rgb(0.8, 0.8, 0.8),
        ambient: Color::rgb(0.5, 0.5, 0.5),
    };
    /// No shading: every surface shows as it is.
    pub const UNLIT: Self = Self {
        direction: Vec3::new(0.0, -1.0, 0.0),
        color: Color::BLACK,
        ambient: Color::WHITE,
    };
}

impl Default for Lighting {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// A 3D view: what it shows, where on the canvas, and how it's lit, as Wingine's `View3d`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View3d {
    pub camera: Camera3d,
    /// Where on the canvas it shows, in the coordinates drawing uses when it begins.
    pub rect: Rect,
    pub lighting: Lighting,
}

impl View3d {
    /// A view through `camera` filling `rect`, lit by [`Lighting::DEFAULT`].
    pub const fn new(camera: Camera3d, rect: Rect) -> Self {
        Self {
            camera,
            rect,
            lighting: Lighting::DEFAULT,
        }
    }
}

/// A mesh as [`Host::draw_meshes`] and [`Host::draw_meshes_glowing`] draw it: placed by
/// `transform`, its colors multiplied by `tint`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeshDraw {
    pub transform: Affine3,
    pub tint: Color,
}

impl MeshDraw {
    /// A mesh placed by `transform`, untinted.
    pub const fn new(transform: Affine3) -> Self {
        Self {
            transform,
            tint: Color::WHITE,
        }
    }
}

/// How [`Host::draw_meshes_with`] draws its meshes.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeshOptions {
    /// How much of their own colors they show whatever lights them, as
    /// [`Host::draw_meshes_glowing`]'s `glow` has it: black for none.
    pub glow: Color,
    /// Whether they shade what's behind them from the view's lights and sun that cast shadows.
    pub casts_shadow: bool,
    /// Whether the library has left out those wholly out of the view's sight already, with the
    /// [`Sight`] [`Host::view_sight`] gives, so the engine doesn't test each again. It shows the
    /// same either way; but any out of sight drawn costs the GPU, and casts its shadow from
    /// there. Casting shadows, they all go into the sun's shadow map untested too, for the GPU to
    /// leave out those outside it, which costs less than testing each.
    pub in_sight: bool,
}

impl MeshOptions {
    /// As [`Host::draw_meshes`] draws them: glowing not at all, casting shadows, and each tested
    /// against the view's sight.
    pub const DEFAULT: Self = Self {
        glow: Color::BLACK,
        casts_shadow: true,
        in_sight: false,
    };
}

impl Default for MeshOptions {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// A sprite as [`Host::draw_billboards`] draws it: standing upright with the middle of its bottom
/// edge at `position`, `size` world units wide and tall, turned to face the camera across the
/// ground, its colors multiplied by `tint`. A negative width mirrors it.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BillboardDraw {
    pub position: Vec3,
    pub size: Size,
    pub tint: Color,
}

impl BillboardDraw {
    /// A sprite standing at `position`, `size` world units in size, untinted.
    pub const fn new(position: Vec3, size: Size) -> Self {
        Self {
            position,
            size,
            tint: Color::WHITE,
        }
    }
}

/// How [`Host::draw_billboards_with`] draws its billboards.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BillboardOptions {
    /// How much of their own colors they show whatever lights them, as
    /// [`Host::draw_billboards_glowing`]'s `glow` has it: black for none.
    pub glow: Color,
    /// Whether the library has left out those wholly out of the view's sight already, with the
    /// [`Sight`] [`Host::view_sight`] gives ([`Sight::hides_billboard`]), so the engine doesn't
    /// test each again. It shows the same either way; but any out of sight drawn costs the GPU.
    pub in_sight: bool,
}

impl BillboardOptions {
    /// As [`Host::draw_billboards`] draws them: glowing not at all, and each tested against the
    /// view's sight.
    pub const DEFAULT: Self = Self {
        glow: Color::BLACK,
        in_sight: false,
    };
}

impl Default for BillboardOptions {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// How many sides [`Sight`] tests a billboard against at once: a view's six, and two more that
/// are nothing, which leave nothing outside them, so the test is a few instructions for all of
/// them.
pub const SIGHT_LANES: usize = 8;

/// How much more a billboard takes up than it does, as a part of how far it is from the world's
/// origin and how far it reaches, and how far past where a view's fog is whole it must be, as a
/// part of that, to be out of sight: room for the roundoff between its corners worked out on the
/// CPU and placed by the GPU, as Wingine allows a mesh's box.
const ROUNDOFF: f32 = 1e-5;

/// What a 3D view can show, as [`Host::view_sight`] gives it: the sides of what its camera sees,
/// and in a view with a sky, how far its fog lets anything show. It's the engine's own, and
/// [`hides_billboard`](Self::hides_billboard) the engine's own test of a billboard, so a library
/// that leaves out what it says is out of sight leaves out what the engine would have, no more,
/// before working out anything else for it.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sight {
    /// The sides, each facing inward: left and right, bottom and top, near and far, and two that
    /// are nothing; by their terms, every side's `a`, then every side's `b`, `c` and `d`, a point
    /// `[x, y, z]` being inside a side where `a * x + b * y + c * z + d` is 0 or more.
    pub sides: [[f32; SIGHT_LANES]; 4],
    /// How far a billboard reaching 1 either way along `right` reaches across each side.
    pub across: [f32; SIGHT_LANES],
    /// How far one reaching 1 up and down reaches across each side.
    pub up: [f32; SIGHT_LANES],
    /// How far a box reaching 1 along every axis reaches across each side, which roundoff is
    /// allowed for by.
    pub every: [f32; SIGHT_LANES],
    /// Where the camera is.
    pub eye: Vec3,
    /// For a camera without perspective, the way it looks, of length 1, which its fog measures
    /// how far ahead along; with perspective, nothing.
    pub ahead: Vec3,
    /// Whether the camera sees in perspective, its fog measuring how far from it things are.
    pub perspective: bool,
    /// How far off the fog hides everything, in a view with a sky: past it, a billboard would
    /// show as the very sky that shows without it. Infinite in a view without fog or a sky.
    pub hidden: f32,
    /// The way the view's billboards' right points, across the ground, of length 1, or the
    /// other way, as a billboard a camera sees from behind turns about.
    pub right: Vec3,
}

impl Sight {
    /// What a view sees that leaves nothing out.
    pub const EVERYTHING: Self = Self {
        sides: [[0.0; SIGHT_LANES]; 4],
        across: [0.0; SIGHT_LANES],
        up: [0.0; SIGHT_LANES],
        every: [0.0; SIGHT_LANES],
        eye: Vec3::ZERO,
        ahead: Vec3::ZERO,
        perspective: true,
        hidden: f32::INFINITY,
        right: Vec3::ZERO,
    };

    /// What a view sees whose sides are `sides`, each `[a, b, c, d]`, from a camera at `eye`,
    /// looking `ahead` without perspective or in perspective with `None`, whose fog hides
    /// everything past `hidden` if it does, and whose billboards' right points `right`.
    pub fn new(
        sides: [[f32; 4]; 6],
        eye: Vec3,
        ahead: Option<Vec3>,
        hidden: Option<f32>,
        right: Vec3,
    ) -> Self {
        let mut sight = Self {
            eye,
            ahead: ahead.unwrap_or(Vec3::ZERO),
            perspective: ahead.is_none(),
            hidden: hidden.unwrap_or(f32::INFINITY),
            right,
            ..Self::EVERYTHING
        };
        for (side, [a, b, c, d]) in sides.into_iter().enumerate() {
            sight.sides[0][side] = a;
            sight.sides[1][side] = b;
            sight.sides[2][side] = c;
            sight.sides[3][side] = d;
            sight.across[side] = (a * right.x + b * right.y + c * right.z).abs();
            sight.up[side] = b.abs();
            sight.every[side] = a.abs() + b.abs() + c.abs();
        }
        sight
    }

    /// Whether a billboard `size` wide and tall standing at `position`, as a
    /// [`BillboardDraw`] places it, is wholly out of sight, so it would show nothing: wholly
    /// outside one of the sides, or past where the fog hides everything.
    ///
    /// It's tested as it stands, a flat quad across the way the view's billboards face: by how
    /// far its middle is inside each side and how far it reaches across it, the sides tested all
    /// at once. It's grown by a little of how far it is from the world's origin, for roundoff,
    /// so one that might show a sliver is kept.
    #[inline]
    pub fn hides_billboard(&self, position: Vec3, size: Size) -> bool {
        let Vec3 { x, y, z } = position;
        // Its middle, and how far it reaches from there along its right and up.
        let y = y + size.height / 2.0;
        let (wide, tall) = (size.width.abs() / 2.0, size.height.abs() / 2.0);
        let off = (x.abs() + y.abs() + z.abs() + wide + tall) * ROUNDOFF;
        let (wide, tall) = (wide + off, tall + off);
        let [a, b, c, d] = &self.sides;
        // Every side at once, with nothing to stop for.
        let mut outside = false;
        for side in 0..SIGHT_LANES {
            let inside = a[side] * x + b[side] * y + c[side] * z + d[side];
            let across = self.across[side] * wide + self.up[side] * tall + self.every[side] * off;
            outside |= inside + across < 0.0;
        }
        if outside {
            return true;
        }
        if !self.hidden.is_finite() {
            return false;
        }
        // How far it reaches along each axis, as the box round it does.
        let reach = [
            self.right.x.abs() * wide + off,
            tall + off,
            self.right.z.abs() * wide + off,
        ];
        let past = self.hidden * (1.0 + ROUNDOFF);
        let away = [x - self.eye.x, y - self.eye.y, z - self.eye.z];
        if self.perspective {
            // How far from the camera the nearest point of the box round it is.
            let mut nearest = 0.0f32;
            for i in 0..3 {
                let near = (away[i].abs() - reach[i]).max(0.0);
                nearest += near * near;
            }
            nearest > past * past
        } else {
            // How far ahead of the camera its nearest corner is.
            let ahead = [self.ahead.x, self.ahead.y, self.ahead.z];
            let along = away[0] * ahead[0] + away[1] * ahead[1] + away[2] * ahead[2];
            let across =
                ahead[0].abs() * reach[0] + ahead[1].abs() * reach[1] + ahead[2].abs() * reach[2];
            along - across > past
        }
    }
}

macro_rules! opaque {
    ($($(#[$doc:meta])* $name:ident;)*) => {
        $(
            $(#[$doc])*
            #[repr(C)]
            pub struct $name {
                _private: [u8; 0],
                _marker: PhantomData<(*mut u8, PhantomPinned)>,
            }
        )*
    };
}

opaque! {
    /// The engine's services, lent while a game loads and updates.
    Context;
    /// What a game draws on, lent while it draws.
    Canvas;
    /// A call from a script: its arguments, results and the services lent for it.
    Call;
    /// What a library registers, while it registers.
    Registry;
    /// A class of objects scripts hold, registered by a library.
    Class;
    /// An image or part of one to draw, as Wingine's `Sprite`.
    Sprite;
    /// Triangles on the GPU, to draw in 3D views, as Wingine's `Mesh`.
    Mesh;
}

/// Creates a library's state for a game, before its `main.luau` runs, storing it in `instance`.
pub type Create = unsafe extern "C" fn(
    data: *mut c_void,
    ctx: *mut Context,
    instance: *mut *mut c_void,
) -> Status;
/// Frees a library's state for a game, when the game ends.
pub type Destroy = unsafe extern "C" fn(data: *mut c_void, instance: *mut c_void);
/// Runs around each of the game's updates, with the `dt` it updates by in seconds.
pub type UpdateHook = unsafe extern "C" fn(
    data: *mut c_void,
    instance: *mut c_void,
    ctx: *mut Context,
    dt: f32,
) -> Status;
/// Runs around the game's `draw`.
pub type DrawHook =
    unsafe extern "C" fn(data: *mut c_void, instance: *mut c_void, canvas: *mut Canvas) -> Status;
/// A function in the library's table, called by scripts.
pub type Function =
    unsafe extern "C" fn(data: *mut c_void, instance: *mut c_void, call: *mut Call) -> Status;
/// A method of a class, called by scripts on `object`. Its arguments don't include the object.
pub type Method = unsafe extern "C" fn(
    data: *mut c_void,
    instance: *mut c_void,
    object: *mut c_void,
    call: *mut Call,
) -> Status;
/// Frees an object of a class, once scripts no longer hold it. It may run after the library's
/// state for the game is destroyed.
pub type DropObject = unsafe extern "C" fn(object: *mut c_void);

/// Everything the engine offers libraries.
///
/// Registration functions work only inside `register`. Argument indices count from 0, and an
/// index past the last argument reads as `nil`. Arguments convert as they do for the engine's own
/// functions, so a color may be a hex string or a table, and a failed conversion's error names
/// the argument as Luau counts it.
#[repr(C)]
pub struct Host {
    pub abi_major: u16,
    pub abi_minor: u16,

    /// Sets the error a failing callback returns [`Status::ERROR`] with.
    pub set_error: unsafe extern "C" fn(message: Str),
    /// The error the last failing engine function set, valid until the next engine call.
    pub error: unsafe extern "C" fn() -> Str,
    pub log: unsafe extern "C" fn(level: Level, message: Str),

    /// Sets how the library's state is created and destroyed for each game.
    pub set_instance: unsafe extern "C" fn(
        registry: *mut Registry,
        create: Create,
        destroy: Destroy,
        data: *mut c_void,
    ),
    pub add_update_hook: unsafe extern "C" fn(
        registry: *mut Registry,
        phase: Phase,
        hook: UpdateHook,
        data: *mut c_void,
    ),
    pub add_draw_hook: unsafe extern "C" fn(
        registry: *mut Registry,
        phase: Phase,
        hook: DrawHook,
        data: *mut c_void,
    ),
    pub add_function: unsafe extern "C" fn(
        registry: *mut Registry,
        name: Str,
        function: Function,
        data: *mut c_void,
    ),
    /// Adds a class, whose objects scripts hold as userdata named `name`.
    pub add_class:
        unsafe extern "C" fn(registry: *mut Registry, name: Str, drop: DropObject) -> *mut Class,
    pub add_method:
        unsafe extern "C" fn(class: *mut Class, name: Str, method: Method, data: *mut c_void),
    /// Adds Luau that runs as the library loads, once its functions are in its table, which the
    /// chunk receives as `...`. It may add functions written in Luau, such as ones that wait.
    pub add_luau: unsafe extern "C" fn(registry: *mut Registry, name: Str, source: Str),

    pub arg_count: unsafe extern "C" fn(call: *mut Call) -> usize,
    pub arg_is_nil: unsafe extern "C" fn(call: *mut Call, index: usize) -> bool,
    pub arg_boolean: unsafe extern "C" fn(call: *mut Call, index: usize, out: *mut bool) -> Status,
    pub arg_number: unsafe extern "C" fn(call: *mut Call, index: usize, out: *mut f64) -> Status,
    /// Reads a whole number from `min` to `max`, failing for one with a fractional part.
    pub arg_integer: unsafe extern "C" fn(
        call: *mut Call,
        index: usize,
        min: i64,
        max: i64,
        out: *mut i64,
    ) -> Status,
    pub arg_string: unsafe extern "C" fn(call: *mut Call, index: usize, out: *mut Str) -> Status,
    pub arg_color: unsafe extern "C" fn(call: *mut Call, index: usize, out: *mut Color) -> Status,
    pub arg_rect: unsafe extern "C" fn(call: *mut Call, index: usize, out: *mut Rect) -> Status,
    pub arg_sprite:
        unsafe extern "C" fn(call: *mut Call, index: usize, out: *mut *const Sprite) -> Status,
    /// Reads an object of `class`, borrowing it until the call returns: exclusively if
    /// `exclusive`, which fails if anything else borrows it, such as a method running on it.
    pub arg_object: unsafe extern "C" fn(
        call: *mut Call,
        index: usize,
        class: *const Class,
        exclusive: bool,
        out: *mut *mut c_void,
    ) -> Status,
    pub push_nil: unsafe extern "C" fn(call: *mut Call),
    pub push_boolean: unsafe extern "C" fn(call: *mut Call, value: bool),
    pub push_number: unsafe extern "C" fn(call: *mut Call, value: f64),
    pub push_integer: unsafe extern "C" fn(call: *mut Call, value: i64),
    pub push_string: unsafe extern "C" fn(call: *mut Call, value: Str),
    pub push_sprite: unsafe extern "C" fn(call: *mut Call, sprite: *const Sprite),
    /// Returns a new object of `class` to scripts, which own it from then on.
    pub push_object:
        unsafe extern "C" fn(call: *mut Call, class: *const Class, object: *mut c_void),
    /// The context, if the engine lent it for the call: while the game loads and in `update`.
    pub call_context: unsafe extern "C" fn(call: *mut Call) -> *mut Context,
    /// The canvas, if the engine lent it for the call: in `draw`.
    pub call_canvas: unsafe extern "C" fn(call: *mut Call) -> *mut Canvas,

    /// The size of the canvas the frame will be drawn on.
    pub context_canvas_size: unsafe extern "C" fn(ctx: *mut Context) -> Size,
    pub action_held: unsafe extern "C" fn(ctx: *mut Context, action: Str) -> bool,
    pub action_pressed: unsafe extern "C" fn(ctx: *mut Context, action: Str) -> bool,
    pub action_released: unsafe extern "C" fn(ctx: *mut Context, action: Str) -> bool,
    /// Writes the cursor's position in canvas pixels to `out`, and returns whether it's over the
    /// window.
    pub mouse_position: unsafe extern "C" fn(ctx: *mut Context, out: *mut Point) -> bool,
    /// Creates a sprite from `width` by `height` RGBA pixels (sRGB), row by row from the top.
    /// Returns null if the size is empty or too large.
    pub create_sprite: unsafe extern "C" fn(
        ctx: *mut Context,
        width: u32,
        height: u32,
        rgba: *const u8,
    ) -> *mut Sprite,

    pub canvas_size: unsafe extern "C" fn(canvas: *mut Canvas) -> Size,
    pub fill_rect: unsafe extern "C" fn(canvas: *mut Canvas, rect: Rect, color: Color),
    pub draw_sprite:
        unsafe extern "C" fn(canvas: *mut Canvas, sprite: *const Sprite, dest: Rect, tint: Color),

    /// A copy of `sprite` the library owns, until it frees it with `free_sprite`.
    pub clone_sprite: unsafe extern "C" fn(sprite: *const Sprite) -> *mut Sprite,
    pub free_sprite: unsafe extern "C" fn(sprite: *mut Sprite),
    /// The sprite's size in texels.
    pub sprite_size: unsafe extern "C" fn(sprite: *const Sprite) -> Size,

    /// Draws `sprite` as each of the `count` draws at `draws` says, in order: many sprites for
    /// the cost of one call. Since 0.2.
    pub draw_sprites: unsafe extern "C" fn(
        canvas: *mut Canvas,
        sprite: *const Sprite,
        draws: *const SpriteDraw,
        count: usize,
    ),

    /// Creates a mesh of `vertex_count` vertices and `index_count` indices into them, three for
    /// each triangle, counter-clockwise seen from the side it faces, which is the only side that
    /// shows. Returns null if the indices aren't three for each triangle or reach past the
    /// vertices. Since 0.3.
    pub create_mesh: unsafe extern "C" fn(
        ctx: *mut Context,
        vertices: *const MeshVertex,
        vertex_count: usize,
        indices: *const u32,
        index_count: usize,
    ) -> *mut Mesh,
    /// A handle to `mesh` the library owns, until it frees it with `free_mesh`. Since 0.3.
    pub clone_mesh: unsafe extern "C" fn(mesh: *const Mesh) -> *mut Mesh,
    /// Since 0.3.
    pub free_mesh: unsafe extern "C" fn(mesh: *mut Mesh),
    /// Reads a mesh, borrowed until the call returns. Since 0.3.
    pub arg_mesh:
        unsafe extern "C" fn(call: *mut Call, index: usize, out: *mut *const Mesh) -> Status,
    /// Returns a mesh to scripts, which hold a handle of their own. Since 0.3.
    pub push_mesh: unsafe extern "C" fn(call: *mut Call, mesh: *const Mesh),
    /// Reads a Luau vector. Since 0.3.
    pub arg_vector: unsafe extern "C" fn(call: *mut Call, index: usize, out: *mut Vec3) -> Status,
    /// Since 0.3.
    pub push_vector: unsafe extern "C" fn(call: *mut Call, value: Vec3),
    /// Begins a 3D view over what's been drawn, as `graphics.begin_3d` does: the meshes and
    /// billboards drawn after it go in it, until anything else is drawn, which goes over it.
    /// Fails if its camera's projection, `near` or `far` aren't ones [`Camera3d`] allows. Since
    /// 0.3.
    pub begin_3d: unsafe extern "C" fn(canvas: *mut Canvas, view: *const View3d) -> Status,
    /// Draws `mesh` as each of the `count` draws at `draws` says, showing `sprite`, or white if
    /// it's null, in the view begun last, whoever began it. Fails if no view is open: if none
    /// was begun this frame, or anything else was drawn since. Since 0.3.
    pub draw_meshes: unsafe extern "C" fn(
        canvas: *mut Canvas,
        mesh: *const Mesh,
        sprite: *const Sprite,
        draws: *const MeshDraw,
        count: usize,
    ) -> Status,
    /// Draws `sprite` as a billboard for each of the `count` draws at `draws`, in the view begun
    /// last, as `draw_meshes` does. Pixels of the sprite less than half opaque aren't drawn; the
    /// rest are drawn opaque. One wholly out of what the view shows is left out, as a mesh is.
    /// Since 0.3.
    pub draw_billboards: unsafe extern "C" fn(
        canvas: *mut Canvas,
        sprite: *const Sprite,
        draws: *const BillboardDraw,
        count: usize,
    ) -> Status,

    /// Blends everything drawn after it as `blend` says, as `graphics.set_blend` does, until the
    /// frame ends, it's set again, or the game's `draw` returns. Fails if `blend` isn't one of
    /// [`Blend`]'s. Since 0.4.
    pub set_blend: unsafe extern "C" fn(canvas: *mut Canvas, blend: Blend) -> Status,

    /// Reads a Luau `buffer`: a copy of its `len` bytes as they are now, at `out` until the call
    /// returns, which [`Host::write_buffer`] doesn't change. Since 0.5.
    pub arg_buffer: unsafe extern "C" fn(
        call: *mut Call,
        index: usize,
        out: *mut *const u8,
        len: *mut usize,
    ) -> Status,
    /// Writes the `len` bytes at `bytes` into the `buffer` that's the argument at `index`, from
    /// its byte `offset` on, for the script to read once the call returns. Fails if they'd reach
    /// past the buffer's end, since a buffer never grows. Since 0.5.
    pub write_buffer: unsafe extern "C" fn(
        call: *mut Call,
        index: usize,
        offset: usize,
        bytes: *const u8,
        len: usize,
    ) -> Status,
    /// Returns a new `buffer` to scripts, holding a copy of the `len` bytes at `bytes`. Since 0.5.
    pub push_buffer: unsafe extern "C" fn(call: *mut Call, bytes: *const u8, len: usize),
    /// Reads an array: a table's values from 1 to its length. They become `count` arguments of
    /// the call, at indices from `first` on, past every index the script's own arguments have,
    /// to read with the functions that read arguments, this one among them for an array of
    /// arrays. An error reading one names the argument the array is, and the value's place in
    /// it. Since 0.5.
    pub arg_array: unsafe extern "C" fn(
        call: *mut Call,
        index: usize,
        first: *mut usize,
        count: *mut usize,
    ) -> Status,
    /// Makes the last `count` results one result: an array of them, in the order they were
    /// returned. Fails if there aren't `count` results. Since 0.5.
    pub push_array: unsafe extern "C" fn(call: *mut Call, count: usize) -> Status,

    /// Says what the function `name` of the library's table takes and returns, and what it does,
    /// for the definitions file the engine writes of the library, which a language server checks
    /// scripts against: `params` as Luau writes a function's parameters, such as
    /// `x: number, count: number?`, `results` as it writes what one returns, such as `number`,
    /// `(number, string)` or `()`, and `doc` in words. A function described twice is as it was
    /// described last, and one the library never registers is one its Luau adds. Works only
    /// inside `register`, as [`Host::describe_method`] and [`Host::declare_type`] do. Since 0.6.
    pub describe_function: unsafe extern "C" fn(
        registry: *mut Registry,
        name: Str,
        params: Str,
        results: Str,
        doc: Str,
    ),
    /// Says the same of the method `name` of `class`, whose `params` leave out the object it's
    /// called on. Since 0.6.
    pub describe_method:
        unsafe extern "C" fn(class: *mut Class, name: Str, params: Str, results: Str, doc: Str),
    /// Has the library's definitions export the type `name`, defined as `definition`, a Luau
    /// type, with `doc` saying what it is: a type the descriptions of its functions name. Since
    /// 0.6.
    pub declare_type:
        unsafe extern "C" fn(registry: *mut Registry, name: Str, definition: Str, doc: Str),

    /// Draws meshes as [`Host::draw_meshes`] does, glowing: each shows `glow` of its own colors
    /// whatever lights it, white as full light would show them and black none, as
    /// `graphics.draw_mesh`'s `glow` has it. Since 0.7.
    pub draw_meshes_glowing: unsafe extern "C" fn(
        canvas: *mut Canvas,
        mesh: *const Mesh,
        sprite: *const Sprite,
        draws: *const MeshDraw,
        count: usize,
        glow: Color,
    ) -> Status,
    /// Draws billboards as [`Host::draw_billboards`] does, glowing as
    /// [`Host::draw_meshes_glowing`]'s meshes do. Since 0.7.
    pub draw_billboards_glowing: unsafe extern "C" fn(
        canvas: *mut Canvas,
        sprite: *const Sprite,
        draws: *const BillboardDraw,
        count: usize,
        glow: Color,
    ) -> Status,

    /// Writes the `vertex_count` vertices at `vertices` over those `mesh` was made with, whose
    /// triangles stay between the same corners, for every handle to it, from the next frame
    /// rendered. Fails unless there are as many as the mesh was made with. Since 0.8.
    pub write_mesh: unsafe extern "C" fn(
        ctx: *mut Context,
        mesh: *const Mesh,
        vertices: *const MeshVertex,
        vertex_count: usize,
    ) -> Status,

    /// Copies what the 3D view begun last can show into `out`, whoever began it, so a library
    /// can leave out what's out of sight before working anything out for it
    /// ([`Sight::hides_billboard`]). Fails if no view is open, as `draw_meshes` does. Since 0.9.
    pub view_sight: unsafe extern "C" fn(canvas: *mut Canvas, out: *mut Sight) -> Status,

    /// Draws meshes as [`Host::draw_meshes`] does, as `options` says: glowing, casting shadows or
    /// not, and with the engine testing each against the view's sight or not. Since 0.10.
    pub draw_meshes_with: unsafe extern "C" fn(
        canvas: *mut Canvas,
        mesh: *const Mesh,
        sprite: *const Sprite,
        draws: *const MeshDraw,
        count: usize,
        options: *const MeshOptions,
    ) -> Status,

    /// Writes the `len` bytes at `rgba`, RGBA pixels (sRGB) row by row from the top, over the
    /// whole texture `sprite` was cut from, for every handle to it, scripts' among them, from
    /// the next frame rendered. Fails unless they're four bytes for each of the texture's
    /// pixels. Since 0.11.
    pub write_sprite: unsafe extern "C" fn(
        ctx: *mut Context,
        sprite: *const Sprite,
        rgba: *const u8,
        len: usize,
    ) -> Status,

    /// Draws billboards as [`Host::draw_billboards`] does, as `options` says: glowing, and with
    /// the engine testing each against the view's sight or not. Since 0.12.
    pub draw_billboards_with: unsafe extern "C" fn(
        canvas: *mut Canvas,
        sprite: *const Sprite,
        draws: *const BillboardDraw,
        count: usize,
        options: *const BillboardOptions,
    ) -> Status,
}
