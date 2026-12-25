//! The `graphics` table, for drawing.

use std::{path::Path, rc::Rc};

use mlua::{ErrorContext, IntoLua, Lua, Table, UserDataRef, Vector};

use super::{Lent, Textures, native::Timing};
use crate::{
    Context,
    graphics::{
        Align, Animation, Blend, Camera, Camera3d, Canvas, Canvas3d, Color, Font, FontSettings,
        Light, Lighting, Mesh, MeshData, MeshVertex, Model, ModelPart, Pose, Ray, Sprite,
        SpriteSheet, TextLayout, TextureSettings, View3d,
    },
    lua::{SceneNode, check_layer, mesh_tile, orientation, packed_color, vector3},
    math::{Affine3, Bounds3, Rect},
    particles::{ParticleSettings, ParticleSettings3d, Particles, Particles3d, seed_for},
    scene::{is_3d_settings, particle_settings, particle_settings_3d, plain},
    tilemap::Tilemap,
};

/// The arguments of `graphics.draw_sprite_rotated`: the sprite, where it goes and its angle, then
/// optionally its tint and size.
type RotatedSpriteArgs = (
    UserDataRef<Sprite>,
    f32,
    f32,
    f32,
    Option<Color>,
    Option<f32>,
    Option<f32>,
);

/// `graphics.draw_billboard`'s arguments: a sprite, where it stands, and optionally its tint, its
/// size and its glow.
type BillboardArgs = (
    UserDataRef<Sprite>,
    Vector,
    Option<Color>,
    Option<f32>,
    Option<f32>,
    Option<Color>,
);

/// The arguments of `graphics.outline_rect` and `graphics.draw_line`: four numbers, the color,
/// and optionally the thickness.
type ShapeArgs = (f32, f32, f32, f32, Color, Option<f32>);

/// `graphics.draw_sprite_sliced`'s `slice`: a number of texels for every edge, or a list of four,
/// `{ left, top, right, bottom }`.
fn slice_edges(slice: mlua::Value) -> mlua::Result<[f32; 4]> {
    let shape = || {
        mlua::Error::runtime(
            "a slice is a number of texels, or four of them, { left, top, right, bottom }",
        )
    };
    let edges = match slice {
        mlua::Value::Integer(n) => [n as f32; 4],
        mlua::Value::Number(n) => [n as f32; 4],
        mlua::Value::Table(table) => {
            if table.raw_len() != 4 {
                return Err(shape());
            }
            let mut edges = [0.0; 4];
            for (i, edge) in edges.iter_mut().enumerate() {
                *edge = table.raw_get::<f32>(i + 1).map_err(|_| shape())?;
            }
            edges
        }
        _ => return Err(shape()),
    };
    if edges.iter().any(|edge| !edge.is_finite()) {
        return Err(mlua::Error::runtime(
            "a slice's edges must be finite numbers",
        ));
    }
    Ok(edges)
}

/// `graphics.load_font`'s `settings`: `size`, and whether it's `smooth`, true by default.
fn font_settings(settings: &Table) -> mlua::Result<FontSettings> {
    for pair in settings.pairs::<mlua::Value, mlua::Value>() {
        let (key, _) = pair?;
        let known = key
            .as_string()
            .is_some_and(|key| matches!(&*key.as_bytes(), b"size" | b"smooth"));
        if !known {
            return Err(mlua::Error::runtime(format!(
                "a font's settings are `size` and `smooth`, not `{}`",
                key.to_string()?
            )));
        }
    }
    let size: Option<f32> = settings
        .get("size")
        .context("a font's `size` is a number, how many pixels its em is")?;
    let size = size.ok_or_else(|| {
        mlua::Error::runtime(
            "a TrueType or OpenType font's settings have a `size`, how many pixels its em is",
        )
    })?;
    if !(size.is_finite() && size > 0.0) {
        return Err(mlua::Error::runtime(format!(
            "a font's `size` must be a positive number, not {size}"
        )));
    }
    let smooth: Option<bool> = settings
        .get("smooth")
        .context("a font's `smooth` is true or false")?;
    Ok(FontSettings {
        size,
        smooth: smooth.unwrap_or(true),
    })
}

/// The arguments of `graphics.load_sprite_sheet`: the image's path and its tiles' size, then
/// optionally its settings.
type SheetArgs = (String, u32, u32, Option<Table>);

/// `graphics.load_sprite_sheet`'s `settings`: whether it's `smooth`, false by default.
fn sheet_settings(settings: &Table) -> mlua::Result<TextureSettings> {
    for pair in settings.pairs::<mlua::Value, mlua::Value>() {
        let (key, _) = pair?;
        let known = key
            .as_string()
            .is_some_and(|key| matches!(&*key.as_bytes(), b"smooth"));
        if !known {
            return Err(mlua::Error::runtime(format!(
                "a sprite sheet's settings are `smooth`, not `{}`",
                key.to_string()?
            )));
        }
    }
    let smooth: Option<bool> = settings
        .get("smooth")
        .context("a sprite sheet's `smooth` is true or false")?;
    Ok(TextureSettings {
        smooth: smooth.unwrap_or(false),
    })
}

/// The table, loading files relative to `folder`, and images through `textures`.
pub(super) fn module(
    lua: &Lua,
    lent: &Lent,
    folder: &Path,
    textures: Textures,
    default_font: Font,
) -> mlua::Result<Table> {
    let graphics = lua.create_table()?;
    graphics.set("clear", {
        let lent = lent.clone();
        lua.create_function(move |_, color: Color| lent.canvas(|canvas| canvas.clear(color)))?
    })?;
    graphics.set("fill_rect", {
        let lent = lent.clone();
        lua.create_function(
            move |_, (x, y, width, height, color): (f32, f32, f32, f32, Color)| {
                lent.canvas(|canvas| canvas.fill_rect(Rect::new(x, y, width, height), color))
            },
        )?
    })?;
    graphics.set("outline_rect", {
        let lent = lent.clone();
        lua.create_function(
            move |_, (x, y, width, height, color, thickness): ShapeArgs| {
                let rect = Rect::new(x, y, width, height);
                let thickness = thickness.unwrap_or(1.0);
                lent.canvas(|canvas| canvas.outline_rect(rect, thickness, color))
            },
        )?
    })?;
    graphics.set("draw_line", {
        let lent = lent.clone();
        lua.create_function(move |_, (x1, y1, x2, y2, color, thickness): ShapeArgs| {
            let thickness = thickness.unwrap_or(1.0);
            lent.canvas(|canvas| canvas.draw_line([x1, y1], [x2, y2], thickness, color))
        })?
    })?;
    graphics.set("fill_circle", {
        let lent = lent.clone();
        lua.create_function(move |_, (x, y, radius, color): (f32, f32, f32, Color)| {
            lent.canvas(|canvas| canvas.fill_circle([x, y], radius, color))
        })?
    })?;
    graphics.set("outline_circle", {
        let lent = lent.clone();
        lua.create_function(
            move |_, (x, y, radius, color, thickness): (f32, f32, f32, Color, Option<f32>)| {
                let thickness = thickness.unwrap_or(1.0);
                lent.canvas(|canvas| canvas.outline_circle([x, y], radius, thickness, color))
            },
        )?
    })?;
    graphics.set("draw_sprite", {
        let lent = lent.clone();
        lua.create_function(
            move |_,
                  (sprite, x, y, tint, width, height): (
                UserDataRef<Sprite>,
                f32,
                f32,
                Option<Color>,
                Option<f32>,
                Option<f32>,
            )| {
                let width = width.unwrap_or(sprite.width());
                let height = height.unwrap_or(sprite.height());
                let tint = tint.unwrap_or(Color::WHITE);
                lent.canvas(|canvas| {
                    canvas.draw_sprite(&sprite, Rect::new(x, y, width, height), tint)
                })
            },
        )?
    })?;
    graphics.set("draw_sprite_rotated", {
        let lent = lent.clone();
        lua.create_function(
            move |_, (sprite, x, y, angle, tint, width, height): RotatedSpriteArgs| {
                let width = width.unwrap_or(sprite.width());
                let height = height.unwrap_or(sprite.height());
                let tint = tint.unwrap_or(Color::WHITE);
                lent.canvas(|canvas| {
                    let dest = Rect::new(x, y, width, height);
                    canvas.draw_sprite_rotated(&sprite, dest, angle, tint)
                })
            },
        )?
    })?;
    graphics.set("draw_sprite_sliced", {
        let lent = lent.clone();
        lua.create_function(
            move |_,
                  (sprite, x, y, width, height, slice, tint): (
                UserDataRef<Sprite>,
                f32,
                f32,
                f32,
                f32,
                mlua::Value,
                Option<Color>,
            )| {
                let slice = slice_edges(slice)?;
                let tint = tint.unwrap_or(Color::WHITE);
                lent.canvas(|canvas| {
                    let dest = Rect::new(x, y, width, height);
                    canvas.draw_sprite_sliced(&sprite, slice, dest, tint)
                })
            },
        )?
    })?;
    graphics.set("draw_text", {
        let lent = lent.clone();
        lua.create_function(
            move |_,
                  (font, text, x, y, color): (
                UserDataRef<Font>,
                mlua::LuaString,
                f32,
                f32,
                Color,
            )| {
                let text = text.to_str()?;
                lent.canvas(|canvas| canvas.draw_text(&font, &text, [x, y], color))
            },
        )?
    })?;
    graphics.set("draw_text_layout", {
        let lent = lent.clone();
        lua.create_function(
            move |_,
                  (layout, x, y, color, glyphs): (
                UserDataRef<TextLayout>,
                f32,
                f32,
                Color,
                Option<f32>,
            )| {
                // Counts of revealed glyphs are often fractional; `as` rounds down, and NaN is 0.
                let shown = glyphs.map_or(usize::MAX, |glyphs| glyphs.max(0.0) as usize);
                lent.canvas(|canvas| canvas.draw_text_layout(&layout, ..shown, [x, y], color))
            },
        )?
    })?;
    graphics.set("draw_tilemap", {
        let lent = lent.clone();
        lua.create_function(
            move |_, (map, layer): (UserDataRef<Tilemap>, Option<usize>)| {
                if let Some(layer) = layer {
                    check_layer(&map, layer)?;
                }
                lent.canvas(|canvas| match layer {
                    Some(layer) => map.draw_layer(canvas, layer),
                    None => map.draw(canvas),
                })
            },
        )?
    })?;
    graphics.set("draw_scene", {
        let lent = lent.clone();
        lua.create_function(move |_, node: UserDataRef<SceneNode>| {
            node.write(|scene, id| lent.canvas(|canvas| scene.draw_node(canvas, id)))?
        })?
    })?;
    graphics.set("set_camera", {
        let lent = lent.clone();
        lua.create_function(
            move |_,
                  (x, y, bounds, zoom): (
                Option<f32>,
                Option<f32>,
                Option<Rect>,
                Option<f32>,
            )| {
                let zoom = zoom.unwrap_or(1.0);
                // Not `zoom <= 0.0`, which lets NaN through.
                if !(zoom > 0.0 && zoom.is_finite()) {
                    let message = format!("set_camera's zoom must be above 0, not {zoom}");
                    return Err(mlua::Error::runtime(message));
                }
                let camera = match (x, y) {
                    (Some(x), Some(y)) => Some(Camera {
                        zoom,
                        bounds,
                        ..Camera::new(x, y)
                    }),
                    (None, None) => None,
                    _ => {
                        let message = "set_camera takes a position, x and y, or nil for none";
                        return Err(mlua::Error::runtime(message));
                    }
                };
                lent.canvas(|canvas| canvas.set_camera(camera))
            },
        )?
    })?;
    graphics.set("new_particles", {
        // Each emitter a game makes is seeded by how many it made before, so a game plays the
        // same every time, unless the settings give a seed.
        let made = std::cell::Cell::new(0u32);
        // Settings that say how particles `look`, or give `gravity` three numbers, make an
        // emitter for a 3D view, whose second argument may be a sprite or a mesh.
        lua.create_function(
            move |lua, (settings, shown): (Option<Table>, mlua::Value)| {
                let seed = seed_for(&format!("emitter {}", made.get()));
                made.set(made.get().wrapping_add(1));
                let value = match settings {
                    Some(table) => Some(
                        plain(mlua::Value::Table(table), "the settings")
                            .map_err(mlua::Error::runtime)?,
                    ),
                    None => None,
                };
                let sprite = match &shown {
                    mlua::Value::UserData(data) if data.is::<Sprite>() => {
                        let sprite = data.borrow::<Sprite>()?;
                        Some(Sprite::clone(&sprite))
                    }
                    _ => None,
                };
                let mesh = match &shown {
                    mlua::Value::UserData(data) if data.is::<Mesh>() => {
                        let mesh = data.borrow::<Mesh>()?;
                        Some(Mesh::clone(&mesh))
                    }
                    _ => None,
                };
                let deep = value.as_ref().is_some_and(is_3d_settings);
                let wrong = !shown.is_nil() && sprite.is_none() && (mesh.is_none() || !deep);
                if wrong {
                    let message = if deep {
                        "new_particles takes a sprite or a mesh after its settings"
                    } else {
                        "new_particles takes a sprite after its settings"
                    };
                    return Err(mlua::Error::runtime(message));
                }
                if deep {
                    let settings = particle_settings_3d(
                        value.expect("3D settings are some"),
                        &ParticleSettings3d::default(),
                    )
                    .map_err(mlua::Error::runtime)?;
                    let mut particles = Particles3d::try_new(settings, sprite, seed)
                        .map_err(mlua::Error::runtime)?;
                    particles.set_mesh(mesh);
                    return particles.into_lua(lua);
                }
                let settings = match value {
                    Some(value) => particle_settings(value, &ParticleSettings::default())
                        .map_err(mlua::Error::runtime)?,
                    None => ParticleSettings::default(),
                };
                let particles =
                    Particles::try_new(settings, sprite, seed).map_err(mlua::Error::runtime)?;
                particles.into_lua(lua)
            },
        )?
    })?;
    graphics.set("draw_particles", {
        let lent = lent.clone();
        lua.create_function(move |_, particles: mlua::AnyUserData| {
            if let Ok(particles) = particles.borrow::<Particles>() {
                return lent.canvas(|canvas| {
                    if canvas.open_view().is_some() {
                        Err(mlua::Error::runtime(
                            "these particles are 2D, and can't be drawn in a 3D view: draw them \
                             after it",
                        ))
                    } else {
                        canvas.draw_particles(&particles);
                        Ok(())
                    }
                })?;
            }
            let particles = particles.borrow::<Particles3d>()?;
            lent.canvas(|canvas| match canvas.open_view() {
                Some(mut view) => {
                    view.draw_particles(&particles, particles.origin());
                    Ok(())
                }
                None => Err(mlua::Error::runtime(
                    "these particles are 3D, drawn in a 3D view: draw them after begin_3d",
                )),
            })?
        })?
    })?;
    graphics.set("set_blend", {
        let lent = lent.clone();
        lua.create_function(move |_, blend: Blend| lent.canvas(|canvas| canvas.set_blend(blend)))?
    })?;
    graphics.set("size", {
        let lent = lent.clone();
        lua.create_function(move |_, ()| {
            let size = |canvas: &mut Canvas| (canvas.width(), canvas.height());
            match lent.with(size)? {
                Some(size) => Ok(size),
                None => lent.context(|ctx| ctx.canvas_size().into()),
            }
        })?
    })?;
    graphics.set(
        "color",
        lua.create_function(|_, (mut color, opacity): (Color, Option<f32>)| {
            color.a *= opacity.unwrap_or(1.0);
            Ok(packed_color(color))
        })?,
    )?;
    graphics.set(
        "default_font",
        lua.create_function(move |_, ()| Ok(default_font.clone()))?,
    )?;
    graphics.set("load_font", {
        let lent = lent.clone();
        let root = folder.to_owned();
        let fonts = textures.clone();
        lua.create_function(move |_, (path, settings): (String, Option<Table>)| {
            let settings = settings
                .map(|settings| font_settings(&settings))
                .transpose()?;
            match (path.ends_with(".luau"), settings.is_some()) {
                (true, true) => {
                    return Err(mlua::Error::runtime(format!(
                        "{path} is a font file, which holds its own settings: load it without any"
                    )));
                }
                (false, false) => {
                    return Err(mlua::Error::runtime(format!(
                        "{path} isn't a font file (`*.font.luau`), so it's loaded as a TrueType \
                         or OpenType font, which needs settings: {{ size = ... }}"
                    )));
                }
                _ => {}
            }
            let path = crate::files::in_folder(&root, path).map_err(mlua::Error::external)?;
            // Through the context even when loaded already, so this works at the same times
            // either way.
            lent.context(|ctx| match settings {
                Some(settings) => fonts.vector_font(ctx, path, settings),
                None => fonts.font(ctx, path),
            })?
            .map_err(mlua::Error::external)
        })?
    })?;
    graphics.set("frame_stats", {
        let lent = lent.clone();
        lua.create_function(move |lua, ()| {
            // The canvas has them while the game draws, and the context the rest of the time.
            let stats = match lent.with(|canvas: &mut Canvas| canvas.frame_stats)? {
                Some(stats) => stats,
                None => lent
                    .with(|ctx: &mut Context| ctx.frame_stats())?
                    .unwrap_or_default(),
            };
            let table = lua.create_table()?;
            table.set("frame", stats.frame)?;
            table.set("update", stats.update)?;
            table.set("draw", stats.draw)?;
            table.set("render", stats.render)?;
            table.set("quads", stats.quads)?;
            table.set("triangles", stats.triangles)?;
            table.set("draw_calls", stats.draw_calls)?;
            table.set("out_of_sight", stats.out_of_sight)?;
            table.set("lights", stats.lights)?;
            table.set("lights_left_out", stats.lights_left_out)?;
            table.set("shadow_maps", stats.shadow_maps)?;
            table.set("shadow_meshes", stats.shadow_meshes)?;
            table.set("shadows_left_out", stats.shadows_left_out)?;
            // What each native library cost the frame, which the libraries' own timing knows.
            let libraries = lua.create_table()?;
            if let Some(timing) = lua.app_data_ref::<Rc<Timing>>() {
                let (all, timed) = timing.last();
                for (name, stats) in all {
                    let library = lua.create_table()?;
                    for (phase, stats) in [("update", stats.update), ("draw", stats.draw)] {
                        let table = lua.create_table()?;
                        table.set("hooks", stats.hooks)?;
                        table.set("calls", stats.calls)?;
                        if timed {
                            table.set("call_time", stats.call_time)?;
                        }
                        library.set(phase, table)?;
                    }
                    libraries.set(name, library)?;
                }
            }
            table.set("libraries", libraries)?;
            Ok(table)
        })?
    })?;
    graphics.set(
        "time_library_calls",
        lua.create_function(|lua, on: bool| {
            if let Some(timing) = lua.app_data_ref::<Rc<Timing>>() {
                timing.set_time_calls(on);
            }
            Ok(())
        })?,
    )?;
    add_3d(lua, &graphics, lent)?;
    graphics.set("load_model", {
        let lent = lent.clone();
        let root = folder.to_owned();
        let models = textures.clone();
        lua.create_function(move |_, path: String| {
            let path = crate::files::in_folder(&root, path).map_err(mlua::Error::external)?;
            // Through the context even when loaded already, so this works at the same times
            // either way.
            lent.context(|ctx| models.model(ctx, path))?
                .map_err(mlua::Error::external)
        })?
    })?;
    graphics.set(
        "new_animation",
        lua.create_function(|_, (frames, frame_time): (Vec<UserDataRef<Sprite>>, f32)| {
            let frames = frames.iter().map(|sprite| Sprite::clone(sprite)).collect();
            Animation::try_new(frames, frame_time).map_err(mlua::Error::runtime)
        })?,
    )?;
    graphics.set("unload", {
        let loaded = textures.clone();
        lua.create_function(move |_, ()| {
            loaded.unload();
            Ok(())
        })?
    })?;
    graphics.set("load_sprite_sheet", {
        let lent = lent.clone();
        let root = folder.to_owned();
        lua.create_function(
            move |_, (path, tile_width, tile_height, settings): SheetArgs| {
                let settings = match &settings {
                    Some(settings) => sheet_settings(settings)?,
                    None => TextureSettings::default(),
                };
                let path = crate::files::in_folder(&root, path).map_err(mlua::Error::external)?;
                // Through the context even when loaded already, so this works at the same times
                // either way.
                let texture = lent
                    .context(|ctx| textures.load(ctx, path, settings))?
                    .map_err(mlua::Error::external)?;
                SpriteSheet::try_new(texture, tile_width, tile_height).map_err(mlua::Error::runtime)
            },
        )?
    })?;
    graphics.set("new_texture", {
        let lent = lent.clone();
        lua.create_function(
            move |_, (width, height, pixels): (u32, u32, Option<mlua::Buffer>)| {
                lent.context(|ctx| {
                    let pixels = match pixels {
                        Some(pixels) => pixels.to_vec(),
                        None => {
                            // Before there's room made for a clear texture's pixels, which a
                            // size the GPU won't take could be more of than there is.
                            ctx.check_texture_size(width, height)?;
                            vec![0; width as usize * height as usize * 4]
                        }
                    };
                    ctx.create_texture(width, height, &pixels)
                })?
                .map_err(mlua::Error::external)
            },
        )?
    })?;
    graphics.set_readonly(true);
    Ok(graphics)
}

/// Adds the functions for 3D views and meshes to `graphics`.
fn add_3d(lua: &Lua, graphics: &Table, lent: &Lent) -> mlua::Result<()> {
    graphics.set("begin_3d", {
        let lent = lent.clone();
        lua.create_function(move |_, view: Table| {
            let (parts, rect) = view_parts(&view)?;
            let lights: Vec<Light> = match view.get::<Option<Table>>("lighting")? {
                Some(lighting) => lighting
                    .get::<Option<Vec<Light>>>("lights")
                    .context("the view's lights")?
                    .unwrap_or_default(),
                None => Vec::new(),
            };
            lent.canvas(|canvas| {
                let rect = rect.unwrap_or_else(|| canvas.visible_area());
                let mut view = canvas.begin_3d(View3d { rect, ..parts });
                for light in lights {
                    view.add_light(light);
                }
            })
        })?
    })?;
    graphics.set("draw_mesh", {
        let lent = lent.clone();
        lua.create_function(
            move |_, (mesh, position, options): (UserDataRef<Mesh>, Vector, Option<Table>)| {
                let emission = match options.as_ref() {
                    Some(table) => table
                        .get::<Option<Color>>("emission")?
                        .unwrap_or(Color::BLACK),
                    None => Color::BLACK,
                };
                let options = MeshOptions::read(options.as_ref())?;
                options.draw(&lent, "draw_mesh", position, |view, transform| {
                    view.draw_mesh_emitting(
                        &mesh,
                        transform,
                        options.sprite.as_deref(),
                        options.tint,
                        emission,
                    );
                })
            },
        )?
    })?;
    graphics.set("draw_model", {
        let lent = lent.clone();
        lua.create_function(
            move |_, (model, position, options): (UserDataRef<Model>, Vector, Option<Table>)| {
                let (options, pose) = MeshOptions::model(options.as_ref())?;
                options.draw(
                    &lent,
                    "draw_model",
                    position,
                    |view, transform| match pose.as_deref() {
                        Some(pose) => view.draw_model_posed(&model, pose, transform, options.tint),
                        None => view.draw_model(&model, transform, options.tint),
                    },
                )
            },
        )?
    })?;
    graphics.set("draw_model_part", {
        let lent = lent.clone();
        lua.create_function(
            move |_, (part, position, settings): (UserDataRef<ModelPart>, Vector, Option<Table>)| {
                let settings = settings.as_ref();
                let (options, pose) = MeshOptions::model(settings)?;
                let color = match settings {
                    Some(table) => table.get::<Option<Color>>("color")?.unwrap_or(part.color),
                    None => part.color,
                }.times(options.tint);
                options.draw(&lent, "draw_model_part", position, |view, transform| {
                    match pose.as_deref() {
                        Some(pose) => view.draw_part_posed(&part, pose, transform, color),
                        None => view.draw_part(&part, transform, color),
                    }
                })
            },
        )?
    })?;
    graphics.set("draw_billboard", {
        let lent = lent.clone();
        lua.create_function(
            move |_, (sprite, position, tint, width, height, glow): BillboardArgs| {
                let aspect = sprite.width() / sprite.height();
                let size = match (width, height) {
                    (Some(width), Some(height)) => [width, height],
                    (Some(width), None) => [width, width.abs() / aspect],
                    (None, Some(height)) => [height * aspect, height],
                    (None, None) => [aspect, 1.0],
                };
                let tint = tint.unwrap_or(Color::WHITE);
                lent.canvas(|canvas| {
                    let mut view = canvas.open_view()?;
                    view.set_glow(glow.unwrap_or(Color::BLACK));
                    view.draw_billboard(&sprite, vector3(position), size, tint);
                    Some(())
                })?
                .ok_or_else(|| no_view("draw_billboard"))
            },
        )?
    })?;
    graphics.set("draw_text_3d", {
        let lent = lent.clone();
        lua.create_function(
            move |_,
                  (font, text, position, options): (
                UserDataRef<Font>,
                mlua::LuaString,
                Vector,
                Option<Table>,
            )| {
                let text = text.to_str()?;
                let options = Text3dOptions::read(options)?;
                lent.canvas(|canvas| {
                    let mut view = canvas.open_view()?;
                    view.set_glow(options.glow);
                    let position = vector3(position);
                    view.draw_text(
                        &font,
                        &text,
                        position,
                        options.height,
                        options.align,
                        options.color,
                    );
                    Some(())
                })?
                .ok_or_else(|| no_view("draw_text_3d"))
            },
        )?
    })?;
    graphics.set("project", {
        let lent = lent.clone();
        lua.create_function(move |_, (view, point): (Table, Vector)| {
            Ok(match read_view(&lent, &view)?.project(vector3(point)) {
                Some([x, y]) => (Some(x), Some(y)),
                None => (None, None),
            })
        })?
    })?;
    graphics.set("ray", {
        let lent = lent.clone();
        lua.create_function(move |_, (view, x, y): (Table, f32, f32)| {
            let ray = read_view(&lent, &view)?.ray([x, y]);
            let [origin, direction] =
                [ray.origin, ray.direction].map(|[x, y, z]| Vector::new(x, y, z));
            Ok((origin, direction))
        })?
    })?;
    graphics.set(
        "hit_box",
        lua.create_function(
            |_, (origin, direction, min, max): (Vector, Vector, Vector, Vector)| {
                let ray = Ray {
                    origin: vector3(origin),
                    direction: vector3(direction),
                };
                // The box between the corners, whichever way round they're given.
                let bounds = Bounds3::from_points([vector3(min), vector3(max)]);
                Ok(bounds.and_then(|bounds| ray.hit_box(&bounds)))
            },
        )?,
    )?;

    graphics.set("new_mesh", {
        let lent = lent.clone();
        lua.create_function(move |_, data: Table| {
            let data = mesh_data(&data)?;
            create_mesh(&lent, &data)
        })?
    })?;
    graphics.set("new_cube", {
        let lent = lent.clone();
        lua.create_function(move |_, size: f32| {
            check_sizes(&[size])?;
            create_mesh(&lent, &MeshData::cube(size))
        })?
    })?;
    graphics.set("new_cuboid", {
        let lent = lent.clone();
        lua.create_function(move |_, (width, height, depth): (f32, f32, f32)| {
            check_sizes(&[width, height, depth])?;
            create_mesh(&lent, &MeshData::cuboid([width, height, depth]))
        })?
    })?;
    graphics.set("new_plane", {
        let lent = lent.clone();
        lua.create_function(move |_, (width, depth): (f32, f32)| {
            check_sizes(&[width, depth])?;
            create_mesh(&lent, &MeshData::plane([width, depth]))
        })?
    })?;
    graphics.set("new_sphere", {
        let lent = lent.clone();
        lua.create_function(
            move |_, (radius, segments, rings): (f32, Option<u32>, Option<u32>)| {
                check_sizes(&[radius])?;
                let data = MeshData::sphere(radius, segments.unwrap_or(16), rings.unwrap_or(8));
                create_mesh(&lent, &data)
            },
        )?
    })?;
    Ok(())
}

/// The 3D view a table describes, its camera, lighting, fog (if it has any) and sky (if it has
/// one), on an empty rect; and its rect, if it has one.
fn view_parts(view: &Table) -> mlua::Result<(View3d, Option<Rect>)> {
    let camera: Camera3d = view.get("camera").context("the view's camera")?;
    let rect = view.get("rect").context("the view's rect")?;
    let lighting: Option<Lighting> = view.get("lighting").context("the view's lighting")?;
    let parts = View3d {
        lighting: lighting.unwrap_or_default(),
        fog: view.get("fog").context("the view's fog")?,
        sky: view.get("sky").context("the view's sky")?,
        ..View3d::new(camera, Rect::new(0.0, 0.0, 0.0, 0.0))
    };
    Ok((parts, rect))
}

/// The 3D view a table describes, without a rect showing on the whole canvas.
fn read_view(lent: &Lent, view: &Table) -> mlua::Result<View3d> {
    let (parts, rect) = view_parts(view)?;
    Ok(View3d {
        rect: view_rect(lent, rect)?,
        ..parts
    })
}

/// `rect`, or without one, the whole canvas, in the coordinates drawing uses.
fn view_rect(lent: &Lent, rect: Option<Rect>) -> mlua::Result<Rect> {
    if let Some(rect) = rect {
        return Ok(rect);
    }
    match lent.with(|canvas: &mut Canvas| canvas.visible_area())? {
        Some(area) => Ok(area),
        None => {
            let [width, height] = lent.context(|ctx| ctx.canvas_size())?;
            Ok(Rect::new(0.0, 0.0, width, height))
        }
    }
}

/// The error for drawing in a 3D view when none is open.
/// How `graphics.draw_text_3d` sizes, lines up and colors its text.
struct Text3dOptions {
    height: f32,
    align: Align,
    color: Color,
    glow: Color,
}

impl Text3dOptions {
    fn read(options: Option<Table>) -> mlua::Result<Self> {
        let mut read = Self {
            height: 1.0,
            align: Align::Center,
            color: Color::WHITE,
            glow: Color::BLACK,
        };
        let Some(options) = options else {
            return Ok(read);
        };
        if let Some(height) = options.get::<Option<f32>>("height")? {
            if !(height.is_finite() && height > 0.0) {
                return Err(mlua::Error::runtime(format!(
                    "text's height is a number of world units above 0, not {height}"
                )));
            }
            read.height = height;
        }
        if let Some(name) = options.get::<Option<String>>("align")? {
            read.align = Align::from_name(&name).ok_or_else(|| {
                mlua::Error::runtime(format!(
                    r#"text is aligned "left", "center" or "right", not "{name}""#
                ))
            })?;
        }
        if let Some(color) = options.get::<Option<Color>>("color")? {
            read.color = color;
        }
        if let Some(glow) = options.get::<Option<Color>>("glow")? {
            read.glow = glow;
        }
        Ok(read)
    }
}

fn no_view(function: &str) -> mlua::Error {
    mlua::Error::runtime(format!(
        "{function} draws in a 3D view: call graphics.begin_3d first, then draw what's in the view \
         before anything else, which ends it"
    ))
}

/// How `graphics.draw_mesh` places and colors a mesh.
struct MeshOptions {
    /// How it's turned and stretched about its origin.
    orientation: Affine3,
    sprite: Option<UserDataRef<Sprite>>,
    tint: Color,
    casts_shadow: bool,
    glow: Color,
    /// How it blends with what's behind it, `None` for opaque.
    blend: Option<Blend>,
    /// How many world units apart its sprite repeats, or 0 for once across each face.
    tile: f32,
}

impl MeshOptions {
    fn read(options: Option<&Table>) -> mlua::Result<Self> {
        let Some(options) = options else {
            return Ok(Self {
                orientation: Affine3::IDENTITY,
                sprite: None,
                tint: Color::WHITE,
                casts_shadow: true,
                glow: Color::BLACK,
                blend: None,
                tile: 0.0,
            });
        };
        Ok(Self {
            orientation: orientation(Some(options))?,
            sprite: options.get("sprite")?,
            tint: options
                .get::<Option<Color>>("tint")?
                .unwrap_or(Color::WHITE),
            casts_shadow: options.get::<Option<bool>>("casts_shadow")?.unwrap_or(true),
            glow: options
                .get::<Option<Color>>("glow")?
                .unwrap_or(Color::BLACK),
            blend: options.get("blend")?,
            tile: mesh_tile(options.get("tile")?)?,
        })
    }

    fn model(table: Option<&Table>) -> mlua::Result<(Self, Option<UserDataRef<Pose>>)> {
        let options = Self::read(table)?;
        if options.sprite.is_some() {
            return Err(mlua::Error::runtime(
                "model drawing takes no sprite: a model's parts show their own",
            ));
        }
        let Some(table) = table else {
            return Ok((options, None));
        };
        if !table.get::<mlua::Value>("tile")?.is_nil() {
            return Err(mlua::Error::runtime(
                "model drawing takes no tile: a model's parts show their textures as modelled",
            ));
        }
        if !table.get::<mlua::Value>("emission")?.is_nil() {
            return Err(mlua::Error::runtime(
                "model drawing takes no emission: a model's parts give off their materials'",
            ));
        }
        Ok((options, table.get("pose")?))
    }

    fn draw(
        &self,
        lent: &Lent,
        name: &str,
        position: Vector,
        draw: impl FnOnce(&mut Canvas3d<'_>, Affine3),
    ) -> mlua::Result<()> {
        let transform = self.transform(vector3(position));
        lent.canvas(|canvas| {
            let mut view = canvas.open_view()?;
            view.set_casts_shadow(self.casts_shadow);
            view.set_glow(self.glow);
            view.set_blend(self.blend);
            view.set_tile(self.tile);
            draw(&mut view, transform);
            Some(())
        })?
        .ok_or_else(|| no_view(name))
    }

    /// Turns and stretches as its options say, then moves to `position`.
    fn transform(&self, position: [f32; 3]) -> Affine3 {
        Affine3::from_translation(position) * self.orientation
    }
}

/// The mesh a table `{ vertices, indices }` describes, its indices counting from 1.
fn mesh_data(data: &Table) -> mlua::Result<MeshData> {
    let vertices: Vec<Table> = data.get("vertices").context("the mesh's vertices")?;
    let vertices = vertices
        .iter()
        .enumerate()
        .map(|(i, vertex)| {
            let read = || -> mlua::Result<MeshVertex> {
                let position: Vector = vertex.get("position")?;
                let normal: Option<Vector> = vertex.get("normal")?;
                Ok(MeshVertex {
                    position: vector3(position),
                    normal: normal.map_or([0.0, 1.0, 0.0], vector3),
                    uv: [
                        vertex.get::<Option<f32>>("u")?.unwrap_or(0.0),
                        vertex.get::<Option<f32>>("v")?.unwrap_or(0.0),
                    ],
                    color: vertex
                        .get::<Option<Color>>("color")?
                        .unwrap_or(Color::WHITE),
                })
            };
            read().with_context(|_| format!("vertex {}", i + 1))
        })
        .collect::<mlua::Result<Vec<_>>>()?;
    let indices: Vec<f64> = data.get("indices").context("the mesh's indices")?;
    let indices = indices
        .into_iter()
        .map(|index| {
            // Counting from 1, as Luau's tables do.
            if index.fract() == 0.0 && index >= 1.0 && index <= vertices.len() as f64 {
                Ok(index as u32 - 1)
            } else {
                Err(mlua::Error::runtime(format!(
                    "index {index} isn't a vertex: they count from 1 to {}",
                    vertices.len()
                )))
            }
        })
        .collect::<mlua::Result<Vec<_>>>()?;
    Ok(MeshData { vertices, indices })
}

fn create_mesh(lent: &Lent, data: &MeshData) -> mlua::Result<Mesh> {
    lent.context(|ctx| ctx.create_mesh(data))?
        .map_err(|err| mlua::Error::runtime(err.to_string()))
}

/// Fails unless every size is above 0 and finite, as scene files' shapes must be: a shape of a
/// negative size would be inside out.
fn check_sizes(sizes: &[f32]) -> mlua::Result<()> {
    match sizes
        .iter()
        .find(|size| !(**size > 0.0 && size.is_finite()))
    {
        Some(size) => Err(mlua::Error::runtime(format!(
            "a mesh's sizes must be above 0 and finite, not {size}"
        ))),
        None => Ok(()),
    }
}
