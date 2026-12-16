//! Writing scene and tileset files, in one canonical layout.
//!
//! The layout is fixed, so writing the same scene always gives the same text, and changing one
//! thing changes few lines: every field of a node, sheet or tile on a line of its own, in a fixed
//! order, and fields at their defaults left out. Lists of plain values, such as a cell or tags,
//! stay on one line, but a tile layer's rows go one to a line, so they line up as the map does.
//! Indents are four spaces, and every field ends with a comma.

use std::{collections::BTreeMap, fmt::Write};

use super::{
    clip::{Clip, Interpolation, Keys, Track},
    file::{
        self, FORMAT, KindDef, LightDef, NodeDef, PanelLookDef, Placement3, SceneFile, Shape,
        SheetDef, Stack, StackDirection, TileDef, TilesetFile, Value, ViewParticlesDef,
    },
};
use crate::{
    graphics::{Align, Blend, Camera3d, Color, Fog, Highlights, Lighting, Projection, Sky},
    lua::{DEFAULT_FOV, is_identifier},
    particles::ParticleSettings,
};

/// `scene` as the text of a scene file, or why it can't be written: only finite numbers can.
pub(super) fn write(scene: &SceneFile) -> Result<String, String> {
    let mut writer = Writer::default();
    writer.out.push_str("return ");
    writer.open();
    writer.field("format", &FORMAT.to_string());
    writer.sheets(&scene.sheets);
    if !scene.props.is_empty() {
        writer.key("props");
        writer
            .map(&scene.props)
            .map_err(|err| format!("the scene's props: {err}"))?;
        writer.end_field();
    }
    writer.children(&scene.children, "", false)?;
    if !scene.clips.is_empty() {
        writer.key("clips");
        writer.open();
        for (name, clip) in &scene.clips {
            writer.key(name);
            writer
                .clip(clip)
                .map_err(|err| format!("clip `{name}`: {err}"))?;
            writer.end_field();
        }
        writer.close();
        writer.end_field();
    }
    writer.close();
    writer.out.push('\n');
    Ok(writer.out)
}

/// `tileset` as the text of a tileset file, or why it can't be written.
pub(super) fn write_tileset(tileset: &TilesetFile) -> Result<String, String> {
    let mut writer = Writer::default();
    writer.out.push_str("return ");
    writer.open();
    writer.field("format", &FORMAT.to_string());
    writer.field("tile_width", &tileset.tile_width.to_string());
    writer.field("tile_height", &tileset.tile_height.to_string());
    writer.sheets(&tileset.sheets);
    if !tileset.tiles.is_empty() {
        writer.key("tiles");
        writer.open();
        for (name, tile) in &tileset.tiles {
            writer.key(name);
            writer
                .tile(tile)
                .map_err(|err| format!("tile `{name}`: {err}"))?;
            writer.end_field();
        }
        writer.close();
        writer.end_field();
    }
    writer.close();
    writer.out.push('\n');
    Ok(writer.out)
}

/// How wide a line [`write_value`] writes may be, its indent and its comma counted, before a
/// table is spread over lines of its own or a string is written in parts.
const WIDTH: usize = 100;

/// `value` as the text of a file that returns it, as a save file or an editor plugin's document
/// holds data, or why it can't be written: only finite numbers can.
///
/// The layout is canonical, as scene files' is, but compact, since what it holds has no fields
/// of its own to line up: a table goes on one line where it fits in [`WIDTH`] columns, and on a
/// line for each entry where it doesn't, a table with strings for keys in their order; and a
/// string too long to fit is written in parts at its spaces, joined with `..`, a line each.
pub(crate) fn write_value(value: &Value) -> Result<String, String> {
    let mut writer = Writer {
        compact: true,
        ..Writer::default()
    };
    writer.out.push_str("return ");
    writer.value(value)?;
    writer.out.push('\n');
    Ok(writer.out)
}

#[derive(Default)]
pub(crate) struct Writer {
    pub(crate) out: String,
    depth: usize,
    /// Whether values are written in [`write_value`]'s compact layout, rather than scene files'.
    compact: bool,
}

impl Writer {
    /// Starts a table whose entries go on lines of their own.
    pub(crate) fn open(&mut self) {
        self.out.push_str("{\n");
        self.depth += 1;
    }

    pub(crate) fn close(&mut self) {
        self.depth -= 1;
        self.indent();
        self.out.push('}');
    }

    pub(crate) fn indent(&mut self) {
        for _ in 0..self.depth {
            self.out.push_str("    ");
        }
    }

    /// Starts a field: its key, then its value goes next.
    pub(crate) fn key(&mut self, key: &str) {
        self.indent();
        if is_identifier(key) {
            self.out.push_str(key);
        } else {
            self.out.push('[');
            self.out.push_str(&quoted(key));
            self.out.push(']');
        }
        self.out.push_str(" = ");
    }

    pub(crate) fn end_field(&mut self) {
        self.out.push_str(",\n");
    }

    /// A field whose value is `value`, written already.
    pub(crate) fn field(&mut self, key: &str, value: &str) {
        self.key(key);
        self.out.push_str(value);
        self.end_field();
    }

    pub(crate) fn number_field(&mut self, key: &str, value: f32) -> Result<(), String> {
        let value = single(value, key)?;
        self.field(key, &value);
        Ok(())
    }

    fn pair_field(&mut self, key: &str, [x, y]: [f32; 2]) -> Result<(), String> {
        let value = format!("{{ {}, {} }}", single(x, key)?, single(y, key)?);
        self.field(key, &value);
        Ok(())
    }

    fn triple_field(&mut self, key: &str, [x, y, z]: [f32; 3]) -> Result<(), String> {
        let value = format!(
            "{{ {}, {}, {} }}",
            single(x, key)?,
            single(y, key)?,
            single(z, key)?
        );
        self.field(key, &value);
        Ok(())
    }

    /// A view's `camera`, leaving out what's at its defaults.
    fn camera(&mut self, camera: &Camera3d) -> Result<(), String> {
        let at = |err: String| format!("camera: {err}");
        self.key("camera");
        self.open();
        self.triple_field("position", camera.position).map_err(at)?;
        self.triple_field("target", camera.target).map_err(at)?;
        if camera.up != [0.0, 1.0, 0.0] {
            self.triple_field("up", camera.up).map_err(at)?;
        }
        match camera.projection {
            Projection::Perspective { fov_y } if fov_y != DEFAULT_FOV => {
                self.number_field("fov", fov_y).map_err(at)?;
            }
            Projection::Perspective { .. } => {}
            Projection::Orthographic { height } => {
                self.number_field("height", height).map_err(at)?
            }
        }
        let default = Camera3d::perspective([0.0; 3], [0.0; 3], DEFAULT_FOV);
        if camera.near != default.near {
            self.number_field("near", camera.near).map_err(at)?;
        }
        if camera.far != default.far {
            self.number_field("far", camera.far).map_err(at)?;
        }
        self.close();
        self.end_field();
        Ok(())
    }

    /// A view's `lighting`, unless it's the default, leaving out what's at its defaults.
    fn lighting(&mut self, lighting: &Lighting) -> Result<(), String> {
        let default = Lighting::default();
        let same_color = |a: Color, b: Color| a.to_rgba8() == b.to_rgba8();
        let direction = lighting.direction != default.direction;
        let color = !same_color(lighting.color, default.color);
        let ambient = !same_color(lighting.ambient, default.ambient);
        let others = lighting.shadows.is_some() || lighting.highlights.is_some();
        if !(direction || color || ambient || others) {
            return Ok(());
        }
        self.key("lighting");
        self.open();
        if direction {
            self.triple_field("direction", lighting.direction)
                .map_err(|err| format!("lighting: {err}"))?;
        }
        if color {
            self.any_color("color", lighting.color);
        }
        if ambient {
            self.any_color("ambient", lighting.ambient);
        }
        if let Some(shadows) = lighting.shadows {
            let at = |err: String| format!("lighting.shadows: {err}");
            self.key("shadows");
            self.open();
            self.number_field("reach", shadows.reach).map_err(at)?;
            if shadows.darkness != 1.0 {
                self.number_field("darkness", shadows.darkness)
                    .map_err(at)?;
            }
            self.close();
            self.end_field();
        }
        if let Some(highlights) = lighting.highlights {
            let at = |err: String| format!("lighting.highlights: {err}");
            self.key("highlights");
            self.open();
            self.number_field("most", highlights.most).map_err(at)?;
            if highlights.knee != Highlights::KNEE {
                self.number_field("knee", highlights.knee).map_err(at)?;
            }
            self.close();
            self.end_field();
        }
        self.close();
        self.end_field();
        Ok(())
    }

    /// A view's `fog`, leaving out what's at its defaults.
    fn fog(&mut self, fog: &Fog) -> Result<(), String> {
        let at = |err: String| format!("fog: {err}");
        self.key("fog");
        self.open();
        if fog.color.to_rgba8() != Color::WHITE.to_rgba8() {
            self.any_color("color", fog.color);
        }
        if fog.near != 0.0 {
            self.number_field("near", fog.near).map_err(at)?;
        }
        self.number_field("far", fog.far).map_err(at)?;
        self.close();
        self.end_field();
        Ok(())
    }

    /// A view's `sky`: its horizon, and the rest unless they're at their defaults.
    fn sky(&mut self, sky: &Sky) -> Result<(), String> {
        self.key("sky");
        self.open();
        let horizon = sky.horizon.to_rgba8();
        if sky.zenith.to_rgba8() != horizon {
            self.any_color("zenith", sky.zenith);
        }
        self.any_color("horizon", sky.horizon);
        if sky.ground.to_rgba8() != horizon {
            self.any_color("ground", sky.ground);
        }
        if sky.band != Sky::WHOLE_BAND {
            self.number_field("band", sky.band)
                .map_err(|err| format!("sky: {err}"))?;
        }
        self.close();
        self.end_field();
        Ok(())
    }

    /// A placed node's 3D fields, leaving out those at their defaults.
    fn placement3(&mut self, placement: &Placement3) -> Result<(), String> {
        let default = Placement3::default();
        let numbers = [
            ("yaw", placement.yaw, default.yaw),
            ("pitch", placement.pitch, default.pitch),
            ("roll", placement.roll, default.roll),
        ];
        for (key, value, default) in numbers {
            if value != default {
                self.number_field(key, value)?;
            }
        }
        Ok(())
    }

    /// The `sheets` field, if there are any.
    fn sheets(&mut self, sheets: &BTreeMap<String, SheetDef>) {
        if sheets.is_empty() {
            return;
        }
        self.key("sheets");
        self.open();
        for (name, sheet) in sheets {
            self.key(name);
            self.open();
            self.field("path", &quoted(&sheet.path));
            self.field("tile_width", &sheet.tile_width.to_string());
            self.field("tile_height", &sheet.tile_height.to_string());
            self.close();
            self.end_field();
        }
        self.close();
        self.end_field();
    }

    fn tile(&mut self, tile: &TileDef) -> Result<(), String> {
        self.open();
        self.field("sheet", &quoted(&tile.sheet));
        let [column, row] = tile.cell;
        self.field("cell", &format!("{{ {column}, {row} }}"));
        self.color("tint", tile.tint);
        if tile.solid {
            self.field("solid", "true");
        }
        if !tile.props.is_empty() {
            self.key("props");
            self.map(&tile.props)
                .map_err(|err| format!("props: {err}"))?;
            self.end_field();
        }
        self.close();
        Ok(())
    }

    /// The `children` field of the node at `parent`, or of the scene for `""`, if it has any:
    /// placed in 3D if `in_3d`, as children of a view or of a node placed in 3D are.
    fn children(&mut self, children: &[NodeDef], parent: &str, in_3d: bool) -> Result<(), String> {
        if children.is_empty() {
            return Ok(());
        }
        self.key("children");
        self.open();
        for child in children {
            let path = if parent.is_empty() {
                child.name.clone()
            } else {
                format!("{parent}/{}", child.name)
            };
            self.indent();
            self.node(child, &path, in_3d)?;
            self.end_field();
        }
        self.close();
        self.end_field();
        Ok(())
    }

    /// A node, which is in 3D if `in_3d`, as [`Writer::children`] says.
    fn node(&mut self, node: &NodeDef, path: &str, in_3d: bool) -> Result<(), String> {
        let at = |err: String| format!("node `{path}`: {err}");
        self.open();
        self.field("name", &quoted(&node.name));
        let kind = node.kind.name();
        self.field("kind", &quoted(kind));
        // A node placed in 3D by nothing but its own fields, as a plain node at the top of a file
        // of props for views is, keeps one even at its default, to be read back in 3D.
        let placed_by_itself = !in_3d && file::can_be_3d(kind) && !file::is_3d_kind(kind);
        let keep_z = placed_by_itself && node.placement3 == Some(Placement3::default());
        let z = node.placement3.map(|placement| placement.z);
        for (key, value) in [("x", Some(node.x)), ("y", Some(node.y)), ("z", z)] {
            if let Some(value) = value
                && (value != 0.0 || (key == "z" && keep_z))
            {
                self.number_field(key, value).map_err(at)?;
            }
        }
        if let Some(anchor) = node.anchor {
            self.pair_field("anchor", anchor).map_err(at)?;
        }
        if node.rotation != 0.0 {
            self.number_field("rotation", node.rotation).map_err(at)?;
        }
        if let Some(placement) = &node.placement3 {
            self.placement3(placement).map_err(at)?;
        }
        let scale_z = node.placement3.map(|placement| placement.scale_z);
        let scales = [
            ("scale_x", Some(node.scale_x)),
            ("scale_y", Some(node.scale_y)),
            ("scale_z", scale_z),
        ];
        for (key, value) in scales {
            if let Some(value) = value
                && value != 1.0
            {
                self.number_field(key, value).map_err(at)?;
            }
        }
        if !node.visible {
            self.field("visible", "false");
        }
        self.kind(&node.kind).map_err(at)?;
        if !node.tags.is_empty() {
            let tags: Vec<String> = node.tags.iter().map(|tag| quoted(tag)).collect();
            self.field("tags", &format!("{{ {} }}", tags.join(", ")));
        }
        if !node.props.is_empty() {
            self.key("props");
            self.map(&node.props)
                .map_err(|err| at(format!("props: {err}")))?;
            self.end_field();
        }
        let holds_3d = matches!(node.kind, KindDef::View3d(_)) || node.placement3.is_some();
        self.children(&node.children, path, holds_3d)?;
        self.close();
        Ok(())
    }

    /// The fields of what a node holds, in a fixed order: what it shows, its size and how it's
    /// laid out, its pivot, then its color.
    fn kind(&mut self, kind: &KindDef) -> Result<(), String> {
        match kind {
            KindDef::Node => {}
            KindDef::Sprite(sprite) => {
                self.field("sheet", &quoted(&sprite.sheet));
                let [column, row] = sprite.cell;
                self.field("cell", &format!("{{ {column}, {row} }}"));
                if let Some([width, height]) = sprite.size {
                    self.number_field("width", width)?;
                    self.number_field("height", height)?;
                }
                self.stretch(sprite.stretch)?;
                self.pivot(sprite.pivot)?;
                self.color("tint", sprite.tint);
                self.blend(sprite.blend);
            }
            KindDef::Rect(rect) => {
                self.number_field("width", rect.size[0])?;
                self.number_field("height", rect.size[1])?;
                self.stretch(rect.stretch)?;
                self.pivot(rect.pivot)?;
                self.color("color", rect.color);
                self.blend(rect.blend);
            }
            KindDef::Text(text) => {
                self.field("text", &quoted(&text.text));
                if let Some(font) = &text.font {
                    self.field("font", &quoted(font));
                }
                if text.font_scale != 1.0 {
                    self.number_field("font_scale", text.font_scale)?;
                }
                if let Some(wrap) = text.wrap {
                    self.number_field("wrap", wrap)?;
                }
                if text.align != Align::Left {
                    self.field("align", &quoted(text.align.name()));
                }
                self.pivot(text.pivot)?;
                self.color("color", text.color);
                self.blend(text.blend);
            }
            KindDef::Area(area) => {
                self.number_field("width", area.size[0])?;
                self.number_field("height", area.size[1])?;
                self.stretch(area.stretch)?;
                self.pivot(area.pivot)?;
            }
            KindDef::Tilemap(map) => {
                self.field("tileset", &quoted(&map.tileset));
                self.field("columns", &map.columns.to_string());
                self.field("rows", &map.rows.to_string());
            }
            KindDef::TileLayer(layer) => {
                if !layer.legend.is_empty() {
                    self.key("legend");
                    self.open();
                    for (symbol, tile) in &layer.legend {
                        self.field(&symbol.to_string(), &quoted(tile));
                    }
                    self.close();
                    self.end_field();
                }
                self.key("tiles");
                if layer.tiles.is_empty() {
                    self.out.push_str("{}");
                } else {
                    self.open();
                    for row in &layer.tiles {
                        self.indent();
                        self.out.push_str(&quoted(row));
                        self.end_field();
                    }
                    self.close();
                }
                self.end_field();
                self.blend(layer.blend);
            }
            KindDef::Instance(instance) => {
                self.field("scene", &quoted(&instance.scene));
                if !instance.overrides.is_empty() {
                    self.key("overrides");
                    self.open();
                    for (path, change) in &instance.overrides {
                        self.key(path);
                        self.map(change)
                            .map_err(|err| format!("overrides of `{path}`: {err}"))?;
                        self.end_field();
                    }
                    self.close();
                    self.end_field();
                }
            }
            KindDef::View3d(view) => {
                self.number_field("width", view.size[0])?;
                self.number_field("height", view.size[1])?;
                self.stretch(view.stretch)?;
                self.pivot(view.pivot)?;
                self.camera(&view.camera)?;
                self.lighting(&view.lighting)?;
                if let Some(fog) = &view.fog {
                    self.fog(fog)?;
                }
                if let Some(sky) = &view.sky {
                    self.sky(sky)?;
                }
            }
            KindDef::Mesh(mesh) => {
                self.field("shape", &quoted(mesh.shape.name()));
                match mesh.shape {
                    Shape::Cuboid(size) if size != [1.0; 3] => self.triple_field("size", size)?,
                    Shape::Plane(size) if size != [1.0; 2] => self.pair_field("size", size)?,
                    Shape::Sphere(radius) if radius != 0.5 => {
                        self.number_field("radius", radius)?;
                    }
                    _ => {}
                }
                if let Some(sprite) = &mesh.sprite {
                    self.field("sheet", &quoted(&sprite.sheet));
                    let [column, row] = sprite.cell;
                    self.field("cell", &format!("{{ {column}, {row} }}"));
                }
                if let Some(tile) = mesh.tile {
                    self.number_field("tile", tile)?;
                }
                self.color("tint", mesh.tint);
                if !mesh.casts_shadow {
                    self.field("casts_shadow", "false");
                }
                self.glow(mesh.glow);
            }
            KindDef::Model(model) => {
                self.field("model", &quoted(&model.model));
                self.color("tint", model.tint);
                if !model.casts_shadow {
                    self.field("casts_shadow", "false");
                }
                self.glow(model.glow);
            }
            KindDef::Billboard(billboard) => {
                self.field("sheet", &quoted(&billboard.sheet));
                let [column, row] = billboard.cell;
                self.field("cell", &format!("{{ {column}, {row} }}"));
                let [width, height] = billboard.size;
                if width != 1.0 {
                    self.number_field("width", width)?;
                }
                if height != 1.0 {
                    self.number_field("height", height)?;
                }
                self.color("tint", billboard.tint);
                self.glow(billboard.glow);
            }
            KindDef::Light(light) => {
                let default = LightDef::default();
                self.color("color", light.color);
                if light.range != default.range {
                    self.number_field("range", light.range)?;
                }
                if light.energy != default.energy {
                    self.number_field("energy", light.energy)?;
                }
                if let Some(cone) = light.cone {
                    self.number_field("cone", cone)?;
                }
                if light.edge != default.edge {
                    self.number_field("edge", light.edge)?;
                }
                if light.shadows {
                    self.field("shadows", "true");
                }
                if let Some(bounds) = light.bounds {
                    let [x0, y0, z0] = bounds.min;
                    let [x1, y1, z1] = bounds.max;
                    let mut numbers = Vec::with_capacity(6);
                    for number in [x0, y0, z0, x1, y1, z1] {
                        numbers.push(single(number, "bounds")?);
                    }
                    self.field("bounds", &format!("{{ {} }}", numbers.join(", ")));
                }
            }
            KindDef::Stack(stack) => self.stack(stack)?,
            KindDef::Panel(panel) => match &panel.look {
                PanelLookDef::Fill(fill) => {
                    self.stack(&panel.stack)?;
                    self.color("color", fill.color);
                    if fill.border != 0.0 {
                        self.number_field("border", fill.border)?;
                    }
                    self.color("border_color", fill.border_color);
                }
                PanelLookDef::Sprite {
                    sprite,
                    slice,
                    tint,
                } => {
                    self.field("sheet", &quoted(&sprite.sheet));
                    let [column, row] = sprite.cell;
                    self.field("cell", &format!("{{ {column}, {row} }}"));
                    self.edges("slice", *slice)?;
                    self.stack(&panel.stack)?;
                    self.color("tint", *tint);
                }
            },
            KindDef::Particles(particles) => {
                if let Some(sprite) = &particles.sprite {
                    self.field("sheet", &quoted(&sprite.sheet));
                    let [column, row] = sprite.cell;
                    self.field("cell", &format!("{{ {column}, {row} }}"));
                }
                let view = &particles.view;
                let sizes = ["width", "height", "depth"]
                    .into_iter()
                    .zip(particles.size.into_iter().chain([view.depth]));
                for (key, length) in sizes {
                    if length != 0.0 {
                        self.number_field(key, length)?;
                    }
                }
                self.stretch(particles.stretch)?;
                self.pivot(particles.pivot)?;
                self.particle_settings(&particles.settings, view.gravity_z)?;
                self.view_particles(view)?;
            }
        }
        Ok(())
    }

    /// A drawing node's blend mode, unless it's normal, the default.
    fn blend(&mut self, blend: Blend) {
        if blend != Blend::Normal {
            self.field("blend", &quoted(blend.name()));
        }
    }

    /// What only particles in a 3D view have, leaving out what's at its defaults: how they look,
    /// then how they're lit, then whether they bounce.
    fn view_particles(&mut self, view: &ViewParticlesDef) -> Result<(), String> {
        let default = ViewParticlesDef::default();
        if view.look != default.look {
            self.field("look", &quoted(view.look.name()));
        }
        if view.streak != default.streak {
            self.number_field("streak", view.streak)?;
        }
        if view.shape != default.shape {
            self.field("shape", &quoted(view.shape.name()));
            match view.shape {
                Shape::Cuboid(size) if size != [1.0; 3] => self.triple_field("size", size)?,
                Shape::Plane(size) if size != [1.0; 2] => self.pair_field("size", size)?,
                Shape::Sphere(radius) if radius != 0.5 => {
                    self.number_field("radius", radius)?;
                }
                _ => {}
            }
        }
        if view.lit {
            self.field("lit", "true");
        }
        self.glow(view.glow);
        if let Some(bounce) = view.bounce {
            self.number_field("bounce", bounce)?;
        }
        Ok(())
    }

    /// Particles' settings, leaving out those at their defaults: how many it sends out, how
    /// they move, then how they look. `gravity_z` is a third number of their gravity, a 3D
    /// view's, written if it isn't 0.
    fn particle_settings(
        &mut self,
        settings: &ParticleSettings,
        gravity_z: f32,
    ) -> Result<(), String> {
        let default = ParticleSettings::default();
        if !settings.emitting {
            self.field("emitting", "false");
        }
        let numbers = [
            ("rate", settings.rate, default.rate),
            ("warmup", settings.warmup, default.warmup),
        ];
        for (key, value, default) in numbers {
            if value != default {
                self.number_field(key, value)?;
            }
        }
        if settings.limit != default.limit {
            self.field("limit", &settings.limit.to_string());
        }
        if let Some(seed) = settings.seed {
            self.field("seed", &seed.to_string());
        }
        self.range("lifetime", settings.lifetime, default.lifetime)?;
        self.range("speed", settings.speed, default.speed)?;
        let numbers = [
            ("direction", settings.direction, default.direction),
            ("spread", settings.spread, default.spread),
        ];
        for (key, value, default) in numbers {
            if value != default {
                self.number_field(key, value)?;
            }
        }
        if gravity_z != 0.0 {
            let [x, y] = settings.gravity;
            self.triple_field("gravity", [x, y, gravity_z])?;
        } else if settings.gravity != default.gravity {
            self.pair_field("gravity", settings.gravity)?;
        }
        if settings.drag != default.drag {
            self.number_field("drag", settings.drag)?;
        }
        self.range("angle", settings.angle, default.angle)?;
        self.range("spin", settings.spin, default.spin)?;
        if settings.scales != default.scales {
            let scales: Vec<String> = settings
                .scales
                .iter()
                .map(|&scale| single(scale, "scales"))
                .collect::<Result<_, _>>()?;
            self.field("scales", &format!("{{ {} }}", scales.join(", ")));
        }
        let white =
            |colors: &[Color]| colors.len() == 1 && colors[0].to_rgba8() == Color::WHITE.to_rgba8();
        if !white(&settings.colors) {
            let colors: Vec<String> = settings
                .colors
                .iter()
                .map(|&color| quoted(&hex(color)))
                .collect();
            self.field("colors", &format!("{{ {} }}", colors.join(", ")));
        }
        self.blend(settings.blend);
        if settings.attached {
            self.field("attached", "true");
        }
        Ok(())
    }

    /// A range, `{ least, most }`, or one number if they're the same, unless it's `default`.
    fn range(
        &mut self,
        key: &str,
        [least, most]: [f32; 2],
        default: [f32; 2],
    ) -> Result<(), String> {
        if [least, most] == default {
            return Ok(());
        }
        if least == most {
            return self.number_field(key, least);
        }
        self.pair_field(key, [least, most])
    }

    /// A stack's or panel's size and layout, leaving out what's at its defaults.
    fn stack(&mut self, stack: &Stack) -> Result<(), String> {
        for (i, key) in ["width", "height"].into_iter().enumerate() {
            if let Some(length) = stack.size[i] {
                self.number_field(key, length)?;
            }
        }
        self.stretch(stack.stretch)?;
        if stack.direction != StackDirection::Column {
            self.field("direction", &quoted(stack.direction.name()));
        }
        if stack.gap != 0.0 {
            self.number_field("gap", stack.gap)?;
        }
        self.edges("padding", stack.padding)?;
        self.pivot(stack.pivot)
    }

    /// Numbers for the left, top, right and bottom edges, unless they're all 0: one, if they're
    /// all the same.
    fn edges(&mut self, key: &str, edges: [f32; 4]) -> Result<(), String> {
        let [left, top, right, bottom] = edges;
        if edges == [0.0; 4] {
            return Ok(());
        }
        if edges.iter().all(|&edge| edge == left) {
            return self.number_field(key, left);
        }
        let value = format!(
            "{{ {}, {}, {}, {} }}",
            single(left, key)?,
            single(top, key)?,
            single(right, key)?,
            single(bottom, key)?
        );
        self.field(key, &value);
        Ok(())
    }

    fn clip(&mut self, clip: &Clip) -> Result<(), String> {
        self.open();
        self.number_field("duration", clip.duration)?;
        if clip.looping {
            self.field("loop", "true");
        }
        if !clip.tracks.is_empty() {
            self.key("tracks");
            self.open();
            for (i, track) in clip.tracks.iter().enumerate() {
                self.indent();
                self.track(track)
                    .map_err(|err| format!("track {}: {err}", i + 1))?;
                self.end_field();
            }
            self.close();
            self.end_field();
        }
        self.close();
        Ok(())
    }

    /// A track, with a key to a line.
    fn track(&mut self, track: &Track) -> Result<(), String> {
        self.open();
        if !track.node.is_empty() {
            self.field("node", &quoted(&track.node));
        }
        self.field("property", &quoted(track.keys.property_name()));
        if let Keys::Number {
            interpolation: Interpolation::Step,
            ..
        } = track.keys
        {
            self.field("interpolation", &quoted(Interpolation::Step.name()));
        }
        let keys: Vec<(f32, String)> = match &track.keys {
            Keys::Number { keys, .. } => keys
                .iter()
                .map(|&(time, value)| Ok((time, single(value, "keys")?)))
                .collect::<Result<_, String>>()?,
            Keys::Visible(keys) => keys
                .iter()
                .map(|&(time, visible)| (time, visible.to_string()))
                .collect(),
            Keys::Cell(keys) => keys
                .iter()
                .map(|&(time, [column, row])| (time, format!("{{ {column}, {row} }}")))
                .collect(),
        };
        self.key("keys");
        if keys.is_empty() {
            self.out.push_str("{}");
        } else {
            self.open();
            for (time, value) in keys {
                self.indent();
                write!(self.out, "{{ {}, {value} }}", single(time, "keys")?).unwrap();
                self.end_field();
            }
            self.close();
        }
        self.end_field();
        self.close();
        Ok(())
    }

    fn pivot(&mut self, pivot: [f32; 2]) -> Result<(), String> {
        if pivot != [0.0, 0.0] {
            self.pair_field("pivot", pivot)?;
        }
        Ok(())
    }

    fn stretch(&mut self, stretch: [f32; 2]) -> Result<(), String> {
        if stretch != [0.0, 0.0] {
            self.pair_field("stretch", stretch)?;
        }
        Ok(())
    }

    /// A color field, as a hex string, unless it's white, the default.
    fn color(&mut self, key: &str, color: Color) {
        if color.to_rgba8() != Color::WHITE.to_rgba8() {
            self.any_color(key, color);
        }
    }

    /// A mesh's, model's or billboard's `glow`, unless it's black, none.
    fn glow(&mut self, glow: Color) {
        if glow.to_rgba8() != Color::BLACK.to_rgba8() {
            self.any_color("glow", glow);
        }
    }

    /// A color field, as a hex string, whatever it is.
    fn any_color(&mut self, key: &str, color: Color) {
        self.field(key, &quoted(&hex(color)));
    }

    /// A table with strings for keys, in the order of its keys.
    fn map<'a>(
        &mut self,
        map: impl IntoIterator<Item = (&'a String, &'a Value)>,
    ) -> Result<(), String> {
        let mut entries = map.into_iter().peekable();
        if entries.peek().is_none() {
            self.out.push_str("{}");
            return Ok(());
        }
        self.open();
        for (key, value) in entries {
            self.key(key);
            self.value(value).map_err(|err| format!("`{key}`: {err}"))?;
            self.end_field();
        }
        self.close();
        Ok(())
    }

    fn value(&mut self, value: &Value) -> Result<(), String> {
        if self.compact {
            return self.compact_value(value);
        }
        match value {
            Value::Bool(value) => self.out.push_str(if *value { "true" } else { "false" }),
            Value::Number(number) => {
                if !number.is_finite() {
                    return Err(format!(
                        "{number} can't be written: files hold only finite numbers"
                    ));
                }
                write!(self.out, "{number}").unwrap();
            }
            Value::String(string) => self.out.push_str(&quoted(string)),
            Value::List(items) if items.is_empty() => self.out.push_str("{}"),
            Value::List(items) => {
                let plain = items
                    .iter()
                    .all(|item| !matches!(item, Value::List(_) | Value::Map(_)));
                if plain {
                    self.out.push_str("{ ");
                    for (i, item) in items.iter().enumerate() {
                        if i > 0 {
                            self.out.push_str(", ");
                        }
                        self.value(item)
                            .map_err(|err| format!("item {}: {err}", i + 1))?;
                    }
                    self.out.push_str(" }");
                } else {
                    self.open();
                    for (i, item) in items.iter().enumerate() {
                        self.indent();
                        self.value(item)
                            .map_err(|err| format!("item {}: {err}", i + 1))?;
                        self.end_field();
                    }
                    self.close();
                }
            }
            Value::Map(map) => self.map(map)?,
        }
        Ok(())
    }

    /// `value` in [`write_value`]'s layout: on the line it starts on, if it fits there.
    fn compact_value(&mut self, value: &Value) -> Result<(), String> {
        match value {
            Value::String(string) => self.string(string),
            Value::List(items) if !items.is_empty() && !self.fits(value) => {
                self.open();
                for (i, item) in items.iter().enumerate() {
                    self.indent();
                    self.value(item)
                        .map_err(|err| format!("item {}: {err}", i + 1))?;
                    self.end_field();
                }
                self.close();
            }
            Value::Map(map) if !map.is_empty() && !self.fits(value) => self.map(map)?,
            _ => self.out.push_str(&inline(value)?),
        }
        Ok(())
    }

    /// How many characters the line being written has so far.
    fn column(&self) -> usize {
        let start = self.out.rfind('\n').map_or(0, |end| end + 1);
        self.out[start..].chars().count()
    }

    /// Whether `value`, written on one line, fits on the line being written, with a comma after.
    /// One that can't be written doesn't, so that writing it in full says where it's wrong.
    fn fits(&self, value: &Value) -> bool {
        inline(value).is_ok_and(|line| self.column() + line.chars().count() < WIDTH)
    }

    /// `text`, quoted, and if it's too long for the line, in parts at its spaces, each on a line
    /// of its own after the first, joined with `..`. A word too long for a line has one to itself.
    fn string(&mut self, text: &str) {
        let whole = quoted(text);
        if self.column() + whole.chars().count() < WIDTH {
            self.out.push_str(&whole);
            return;
        }
        let continued = (self.depth + 1) * 4 + ".. ".len();
        let mut room = WIDTH.saturating_sub(self.column() + 1);
        let mut part = String::new();
        let mut first = true;
        for word in text.split_inclusive(' ') {
            let longer = format!("{part}{word}");
            if !part.is_empty() && quoted(&longer).chars().count() > room {
                self.part(&part, first);
                first = false;
                room = WIDTH.saturating_sub(continued + 1);
                part = word.to_owned();
            } else {
                part = longer;
            }
        }
        self.part(&part, first);
    }

    /// A part of a string [`Writer::string`] writes: the first where the string starts, the
    /// rest on lines of their own.
    fn part(&mut self, part: &str, first: bool) {
        if !first {
            self.out.push('\n');
            self.depth += 1;
            self.indent();
            self.depth -= 1;
            self.out.push_str(".. ");
        }
        self.out.push_str(&quoted(part));
    }
}

/// `value` on one line, as [`write_value`] writes a table that fits, or why it can't be written.
fn inline(value: &Value) -> Result<String, String> {
    Ok(match value {
        Value::Bool(value) => (if *value { "true" } else { "false" }).to_owned(),
        Value::Number(number) => {
            if !number.is_finite() {
                return Err(format!(
                    "{number} can't be written: files hold only finite numbers"
                ));
            }
            format!("{number}")
        }
        Value::String(string) => quoted(string),
        Value::List(items) if items.is_empty() => "{}".to_owned(),
        Value::List(items) => {
            let items = items.iter().map(inline).collect::<Result<Vec<_>, _>>()?;
            format!("{{ {} }}", items.join(", "))
        }
        Value::Map(map) if map.is_empty() => "{}".to_owned(),
        Value::Map(map) => {
            let mut fields = Vec::with_capacity(map.len());
            for (key, value) in map {
                let key = if is_identifier(key) {
                    key.clone()
                } else {
                    format!("[{}]", quoted(key))
                };
                fields.push(format!("{key} = {}", inline(value)?));
            }
            format!("{{ {} }}", fields.join(", "))
        }
    })
}

/// `value` written so Luau reads it back as the same `f32`, if it's finite.
pub(crate) fn single(value: f32, field: &str) -> Result<String, String> {
    if !value.is_finite() {
        return Err(format!(
            "`{field}` is {value}, which can't be written: scene files hold only finite numbers"
        ));
    }
    // The shortest decimal that reads back as `value`. Luau reads it as an `f64`, and rounding
    // that to an `f32` gives `value` again: an `f64` has more than twice the precision.
    Ok(format!("{value}"))
}

/// `color` as a hex string, with its alpha only if it isn't opaque.
fn hex(color: Color) -> String {
    let [r, g, b, a] = color.to_rgba8();
    let mut hex = format!("#{r:02x}{g:02x}{b:02x}");
    if a != 255 {
        write!(hex, "{a:02x}").unwrap();
    }
    hex
}

/// `text` as a Luau string literal, in double quotes.
pub(crate) fn quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_ascii_control() => write!(out, "\\x{:02x}", c as u32).unwrap(),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{ParticlesDef, Property, Props, RectDef, SpriteDef};

    /// A scene in its canonical layout.
    const CANONICAL: &str = r##"return {
    format = 4,
    sheets = {
        tiles = {
            path = "tiles.png",
            tile_width = 16,
            tile_height = 16,
        },
    },
    props = {
        music = "garden.ogg",
    },
    children = {
        {
            name = "mill",
            kind = "sprite",
            x = 120,
            y = 80.5,
            rotation = -0.1,
            sheet = "tiles",
            cell = { 3, 20 },
            pivot = { 8, 16 },
            tint = "#d8b070",
            blend = "screen",
            tags = { "building", "solid" },
            children = {
                {
                    name = "sails",
                    kind = "node",
                    y = -12,
                    visible = false,
                },
                {
                    name = "smoke",
                    kind = "particles",
                    y = -20,
                    sheet = "tiles",
                    cell = { 0, 1 },
                    width = 8,
                    pivot = { 4, 0 },
                    emitting = false,
                    rate = 4,
                    limit = 40,
                    lifetime = { 1, 2.5 },
                    speed = 6,
                    direction = -1.5,
                    spread = 0.5,
                    gravity = { 2, -1 },
                    spin = { -1, 1 },
                    scales = { 1, 3 },
                    colors = { "#808080c0", "#80808000" },
                    blend = "multiply",
                    attached = true,
                },
            },
        },
        {
            name = "sign",
            kind = "area",
            width = 16,
            height = 8,
            props = {
                route = { "left", 2, true },
                text = "“Mind the gap,” it says.\n\tSigned, \"the miller\"",
                where = {
                    ["end"] = 3,
                    ["the mill"] = {
                        { 1, 2 },
                        {},
                    },
                },
            },
        },
    },
}
"##;

    fn parse(source: &str) -> SceneFile {
        SceneFile::parse(source, "test.scene.luau").unwrap()
    }

    #[test]
    fn plain_values_are_written_compactly() {
        // What fits on a line stays on it.
        let small = Value::parse("return { b = { 'x', 'y' }, a = 1, ['a b'] = {} }", "a.luau");
        assert_eq!(
            write_value(&small.unwrap()).unwrap(),
            "return { a = 1, [\"a b\"] = {}, b = { \"x\", \"y\" } }\n"
        );

        // What doesn't is spread over lines, and a long string is written in parts.
        let source = r#"return {
            beat = "intro",
            scenes = {
                pier = {
                    title = "Lowbrine's Pier",
                    text = "The boat at Lowbrine's pier gave you pause, but the boatman assured you that it was seaworthy. That he had made the trip to the far shore plenty of times.",
                    choices = { { label = "Continue", go = "waking" } },
                },
            },
            rows = { "xxxxxxxxxxxxxxx", "xu.bx...xf.V.fx", "x...+.1.+..A..x", "xr..x...xO.5.Ox", "x.x.xxxxxxxxxxx" },
        }"#;
        let value = Value::parse(source, "intro.story.luau").unwrap();
        let written = write_value(&value).unwrap();
        for line in written.lines() {
            assert!(line.chars().count() <= WIDTH, "{line}");
        }
        assert!(written.contains("\n    beat = \"intro\",\n"), "{written}");
        assert!(
            written.contains(
                "\n            choices = { { go = \"waking\", label = \"Continue\" } },\n"
            ),
            "{written}"
        );
        assert!(
            written.contains("\n        \"xu.bx...xf.V.fx\",\n"),
            "{written}"
        );
        assert!(written.contains("\n                .. \""), "{written}");
        // It reads back the same, and writes the same again.
        let again = Value::parse(&written, "intro.story.luau").unwrap();
        assert_eq!(again, value);
        assert_eq!(write_value(&again).unwrap(), written);
    }

    #[test]
    fn writing_a_canonical_file_gives_it_back() {
        let scene = parse(CANONICAL);
        assert_eq!(scene.to_luau().unwrap(), CANONICAL);
    }

    #[test]
    fn reading_what_is_written_gives_the_same_scene() {
        let scene = parse(
            "return { format = 1, children = {
                { name = 'a', kind = 'rect', width = 0.1, height = 1e-7, x = 123456.789,
                  rotation = 3.14159, color = { r = 0.5, g = 0.25, b = 1, a = 0.3 } },
                { name = 'b', kind = 'text', text = '\\0\\1 bell\\a', wrap = 64, font_scale = 3,
                  font = 'fonts/d\\195\\169j\\195\\160.font.luau' },
            } }",
        );
        let written = scene.to_luau().unwrap();
        let again = parse(&written);
        assert_eq!(again, scene);
        assert_eq!(again.to_luau().unwrap(), written, "the same bytes");
    }

    #[test]
    fn scenes_built_in_rust_write_and_read_back() {
        let mut mill = NodeDef::new(
            "mill",
            KindDef::Sprite(SpriteDef {
                sheet: "tiles".into(),
                cell: [1, 2],
                size: Some([32.0, 32.0]),
                stretch: [0.0, 0.5],
                pivot: [0.5, 0.25],
                tint: Color::rgba8(1, 2, 3, 4),
                blend: Blend::Add,
            }),
        );
        mill.scale_x = 2.0;
        mill.tags = vec!["while".into()];
        mill.children.push(NodeDef::new(
            "floor",
            KindDef::Rect(RectDef {
                size: [8.0, 8.0],
                stretch: [0.0, 0.0],
                pivot: [0.0, 0.0],
                color: Color::BLACK,
                blend: Blend::Normal,
            }),
        ));
        mill.children.push(NodeDef::new(
            "dust",
            KindDef::Particles(ParticlesDef::new(ParticleSettings {
                seed: Some(3),
                warmup: 0.25,
                drag: 0.5,
                angle: [0.0, 6.0],
                ..ParticleSettings::default()
            })),
        ));
        mill.children[0].anchor = Some([0.0, 0.0]);
        let mut props = Props::new();
        props.insert("for".into(), Value::Number(-0.5));
        let turn = Clip {
            duration: 0.25,
            looping: false,
            tracks: vec![
                Track {
                    node: "mill".into(),
                    keys: Keys::Number {
                        property: Property::ScaleY,
                        interpolation: Interpolation::Step,
                        keys: vec![(0.0, 1.0), (0.1, 0.3333)],
                    },
                },
                Track {
                    node: "mill/floor".into(),
                    keys: Keys::Visible(vec![(0.25, false)]),
                },
            ],
        };
        let scene = SceneFile {
            sheets: [(
                "tiles".to_owned(),
                SheetDef {
                    path: "tiles.png".into(),
                    tile_width: 8,
                    tile_height: 8,
                },
            )]
            .into(),
            props,
            children: vec![mill],
            clips: [("turn".to_owned(), turn)].into(),
        };
        let written = scene.to_luau().unwrap();
        assert!(written.contains("[\"for\"] = -0.5,"), "{written}");
        assert!(written.contains("{ 0.1, 0.3333 },"), "{written}");
        assert_eq!(parse(&written), scene);
    }

    #[test]
    fn numbers_that_are_not_finite_cannot_be_written() {
        let mut node = NodeDef::new("spinning", KindDef::Node);
        node.rotation = f32::INFINITY;
        let scene = SceneFile {
            children: vec![node],
            ..SceneFile::default()
        };
        let err = scene.to_luau().unwrap_err().to_string();
        assert!(err.contains("node `spinning`: `rotation` is inf"), "{err}");
    }

    #[test]
    fn keys_are_bare_when_they_can_be() {
        assert!(is_identifier("tile_width"));
        assert!(is_identifier("_x1"));
        assert!(!is_identifier("1x"));
        assert!(!is_identifier("the mill"));
        assert!(!is_identifier("end"));
        assert!(!is_identifier(""));
    }

    /// A level: a tilemap with two layers and people between them, and an instance.
    const LEVEL: &str = r##"return {
    format = 4,
    children = {
        {
            name = "map",
            kind = "tilemap",
            x = 16,
            tileset = "world.tileset.luau",
            columns = 4,
            rows = 2,
            children = {
                {
                    name = "ground",
                    kind = "tile_layer",
                    legend = {
                        ["."] = "grass",
                        T = "tree",
                        ["~"] = "water",
                    },
                    tiles = {
                        "..T~",
                        "T. ~",
                    },
                },
                {
                    name = "people",
                    kind = "node",
                },
                {
                    name = "roofs",
                    kind = "tile_layer",
                    tiles = {
                        "    ",
                        "    ",
                    },
                },
            },
        },
        {
            name = "elder",
            kind = "instance",
            x = 32,
            scene = "villager.scene.luau",
            overrides = {
                ["body/hat"] = {
                    props = {
                        brim = 2,
                    },
                    tint = "#c8b8e8",
                },
            },
            tags = { "talks" },
        },
    },
}
"##;

    #[test]
    fn levels_write_and_read_back() {
        let scene = parse(LEVEL);
        assert_eq!(scene.to_luau().unwrap(), LEVEL);
    }

    /// A screen: a bar along the bottom of the canvas, with a label at its right end, and a
    /// panel in the middle.
    const SCREEN: &str = r##"return {
    format = 4,
    children = {
        {
            name = "bar",
            kind = "rect",
            anchor = { 0, 1 },
            width = -8,
            height = 12,
            stretch = { 1, 0 },
            pivot = { -4, 16 },
            color = "#14182c",
            children = {
                {
                    name = "score",
                    kind = "text",
                    x = -4,
                    y = 2,
                    anchor = { 1, 0 },
                    text = "0",
                    font = "fonts/digits.font.luau",
                    align = "right",
                },
            },
        },
        {
            name = "panel",
            kind = "area",
            anchor = { 0.5, 0.5 },
            width = 120,
            height = 80,
            pivot = { 60, 40 },
        },
    },
}
"##;

    #[test]
    fn screens_write_and_read_back() {
        let scene = parse(SCREEN);
        assert_eq!(scene.to_luau().unwrap(), SCREEN);
    }

    /// A rig: an arm with a hand, and clips that wave it and make it blink.
    const RIG: &str = r##"return {
    format = 4,
    sheets = {
        hands = {
            path = "hands.png",
            tile_width = 8,
            tile_height = 8,
        },
    },
    children = {
        {
            name = "arm",
            kind = "rect",
            width = 2,
            height = 10,
            pivot = { 1, 0 },
            children = {
                {
                    name = "hand",
                    kind = "sprite",
                    y = 10,
                    sheet = "hands",
                    cell = { 0, 0 },
                    pivot = { 4, 0 },
                },
            },
        },
    },
    clips = {
        blink = {
            duration = 3,
            loop = true,
            tracks = {
                {
                    node = "arm/hand",
                    property = "cell",
                    keys = {
                        { 0, { 0, 0 } },
                        { 2.9, { 1, 0 } },
                    },
                },
            },
        },
        wave = {
            duration = 1.2,
            loop = true,
            tracks = {
                {
                    node = "arm",
                    property = "rotation",
                    keys = {
                        { 0, -0.25 },
                        { 0.6, 0.5 },
                        { 1.2, -0.25 },
                    },
                },
                {
                    property = "y",
                    interpolation = "step",
                    keys = {
                        { 0, 0 },
                        { 0.6, -1 },
                    },
                },
                {
                    node = "arm/hand",
                    property = "visible",
                    keys = {
                        { 1, false },
                    },
                },
            },
        },
    },
}
"##;

    #[test]
    fn rigs_write_and_read_back() {
        let scene = parse(RIG);
        assert_eq!(scene.to_luau().unwrap(), RIG);
    }

    /// A menu: a panel fitting a column of items, a sliced frame, and a row stretched across.
    const MENU: &str = r##"return {
    format = 4,
    sheets = {
        ui = {
            path = "ui.png",
            tile_width = 5,
            tile_height = 5,
        },
    },
    children = {
        {
            name = "menu",
            kind = "panel",
            anchor = { 0.5, 0 },
            gap = 2,
            padding = { 6, 5, 6, 5 },
            color = "#14182c",
            border = 1,
            border_color = "#f2d3ab",
            children = {
                {
                    name = "play",
                    kind = "text",
                    text = "Play",
                },
            },
        },
        {
            name = "frame",
            kind = "panel",
            sheet = "ui",
            cell = { 0, 0 },
            slice = 2,
            width = 40,
            padding = 4,
            pivot = { 1, 2 },
            tint = "#c8b8e8",
        },
        {
            name = "bar",
            kind = "stack",
            y = -12,
            anchor = { 0, 1 },
            width = 0,
            height = 12,
            stretch = { 1, 0 },
            direction = "row",
            padding = { 1, 0, 1, 0 },
        },
    },
}
"##;

    #[test]
    fn menus_write_and_read_back() {
        let scene = parse(MENU);
        assert_eq!(scene.to_luau().unwrap(), MENU);
        let KindDef::Panel(menu) = &scene.children[0].kind else {
            panic!("a panel");
        };
        assert_eq!(menu.stack.size, [None, None], "fitting what it holds");
        let bar = scene.children[2].kind.stack().unwrap();
        assert_eq!(
            (bar.size, bar.direction),
            ([Some(0.0), Some(12.0)], StackDirection::Row)
        );
    }

    /// A tileset in its canonical layout.
    const TILESET: &str = r##"return {
    format = 4,
    tile_width = 16,
    tile_height = 16,
    sheets = {
        tiles = {
            path = "tiles.png",
            tile_width = 16,
            tile_height = 16,
        },
    },
    tiles = {
        grass = {
            sheet = "tiles",
            cell = { 5, 0 },
            tint = "#3e6b3f",
        },
        ["tree.1"] = {
            sheet = "tiles",
            cell = { 0, 1 },
            solid = true,
            props = {
                text = "An old oak.",
            },
        },
    },
}
"##;

    #[test]
    fn tilesets_write_and_read_back() {
        let tileset = TilesetFile::parse(TILESET, "world.tileset.luau").unwrap();
        assert_eq!(tileset.to_luau().unwrap(), TILESET);
    }

    /// A 3D level: a view with a camera and lighting holding meshes, a model, a billboard and a
    /// node placed in 3D, and a view from above through an orthographic camera.
    const WORLD: &str = r##"return {
    format = 4,
    sheets = {
        tiles = {
            path = "tiles.png",
            tile_width = 16,
            tile_height = 16,
        },
    },
    children = {
        {
            name = "view",
            kind = "view3d",
            anchor = { 0.5, 0.5 },
            width = 160,
            height = 90,
            pivot = { 80, 45 },
            camera = {
                position = { 0, 5, 4 },
                target = { 0, 0, 0 },
                fov = 0.6,
                far = 50,
            },
            lighting = {
                direction = { 0, -1, 0 },
                ambient = "#202020",
                highlights = {
                    most = 3,
                },
            },
            fog = {
                color = "#102030",
                near = 6,
                far = 40,
            },
            sky = {
                zenith = "#0a1428",
                horizon = "#102030",
                ground = "#000000",
                band = 0.5,
            },
            children = {
                {
                    name = "floor",
                    kind = "mesh",
                    shape = "plane",
                    size = { 8, 6 },
                    tint = "#404040",
                },
                {
                    name = "stack",
                    kind = "node",
                    x = 1,
                    z = -2,
                    yaw = 0.5,
                    scale_z = 2,
                    children = {
                        {
                            name = "crate",
                            kind = "mesh",
                            y = 0.5,
                            shape = "cuboid",
                            sheet = "tiles",
                            cell = { 2, 3 },
                            tile = 0.25,
                        },
                        {
                            name = "ball",
                            kind = "mesh",
                            y = 1.25,
                            pitch = -0.25,
                            roll = 1,
                            shape = "sphere",
                            radius = 0.25,
                        },
                    },
                },
                {
                    name = "barrel",
                    kind = "model",
                    x = -2,
                    model = "models/barrel.glb",
                    tint = "#c0a080",
                    glow = "#808080",
                },
                {
                    name = "hero",
                    kind = "billboard",
                    sheet = "tiles",
                    cell = { 27, 0 },
                    width = -1,
                    height = 1.5,
                    glow = "#ffcc88",
                    tags = { "hero" },
                },
            },
        },
        {
            name = "map",
            kind = "view3d",
            width = 64,
            height = 64,
            camera = {
                position = { 0, 10, 0 },
                target = { 0, 0, 0 },
                up = { 0, 0, -1 },
                height = 12,
                near = 1,
            },
            lighting = {
                shadows = {
                    reach = 12,
                    darkness = 0.75,
                },
                highlights = {
                    most = 2,
                    knee = 0.5,
                },
            },
            fog = {
                far = 20,
            },
            sky = {
                horizon = "#204060",
            },
        },
    },
    clips = {
        spin = {
            duration = 2,
            loop = true,
            tracks = {
                {
                    node = "view/stack",
                    property = "yaw",
                    keys = {
                        { 0, 0 },
                        { 2, 6.2831855 },
                    },
                },
            },
        },
    },
}
"##;

    #[test]
    fn worlds_write_and_read_back() {
        let scene = parse(WORLD);
        assert_eq!(scene.to_luau().unwrap(), WORLD);
        let KindDef::View3d(view) = &scene.children[0].kind else {
            panic!("{:?}", scene.children[0].kind);
        };
        assert_eq!(view.lighting.color, Lighting::default().color);
        let fog = view.fog.expect("the view has fog");
        assert_eq!([fog.near, fog.far], [6.0, 40.0]);
        let sky = view.sky.expect("the view has a sky");
        assert_eq!(sky.band, 0.5);
        assert_eq!(sky.ground, Color::BLACK);
        // A sky that says only its horizon is that color every way.
        let KindDef::View3d(map) = &scene.children[1].kind else {
            panic!("{:?}", scene.children[1].kind);
        };
        assert_eq!(map.sky, Some(Sky::flat(Color::rgb8(0x20, 0x40, 0x60))));
        // The crate's sprite repeats every quarter of a world unit, written after its cell; the
        // floor's shows once across it, and says nothing.
        let stack = &scene.children[0].children[1];
        let KindDef::Mesh(crate_) = &stack.children[0].kind else {
            panic!("{:?}", stack.children[0].kind);
        };
        assert_eq!(crate_.tile, Some(0.25));
        let KindDef::Mesh(floor) = &scene.children[0].children[0].kind else {
            panic!("{:?}", scene.children[0].children[0].kind);
        };
        assert_eq!(floor.tile, None);
        // Its sun casts shadows, and is otherwise the default's, which isn't written.
        let shadows = map.lighting.shadows.expect("the map's sun casts shadows");
        assert_eq!([shadows.reach, shadows.darkness], [12.0, 0.75]);
        assert_eq!(map.lighting.direction, Lighting::default().direction);
        assert_eq!(view.lighting.shadows, None);
        // Their light passes white, the first's easing past the usual knee, which isn't written.
        assert_eq!(view.lighting.highlights, Some(Highlights::new(3.0)));
        let highlights = map.lighting.highlights.expect("the map has highlights");
        assert_eq!([highlights.most, highlights.knee], [2.0, 0.5]);
        // Written and read back from Rust, every field the same.
        let written = scene.to_luau().unwrap();
        assert_eq!(parse(&written), scene);
    }

    #[test]
    fn nodes_placed_in_3d_only_by_their_own_fields_stay_so() {
        // A file of props for views: a plain node and an instance placed in 3D at their
        // defaults, a group that isn't, and a mesh and a node inside the node, which are.
        let props = parse(
            "return { format = 4, children = {
                { name = 'stand', kind = 'node', z = 0, children = {
                    { name = 'box', kind = 'mesh', shape = 'cuboid' },
                    { name = 'spot', kind = 'node' },
                } },
                { name = 'lamp', kind = 'instance', scene = 'lamp.scene.luau', yaw = 0 },
                { name = 'group', kind = 'node' },
            } }",
        );
        let [stand, lamp, group] = &props.children[..] else {
            panic!("{:?}", props.children);
        };
        assert!(stand.placement3.is_some() && lamp.placement3.is_some());
        assert!(group.placement3.is_none());
        let written = props.to_luau().unwrap();
        assert_eq!(parse(&written), props, "{written}");
        assert_eq!(written.matches("z = 0").count(), 2, "{written}");
    }
}
