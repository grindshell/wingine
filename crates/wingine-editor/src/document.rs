//! A scene file open in the editor: the file as it's being edited, its history for undo, what's
//! selected, and the scene it makes, to show.

use std::{mem, path::Path};

use wingine::{
    Context,
    scene::{Clip, Kind, NodeDef, NodeId, Scene, SceneFile},
};

use crate::{
    clips,
    disk::{Looked, OnDisk, Reloaded, Saved},
    edit::{self, NodePath},
    history::History,
    project::AssetCache,
};

/// The most seconds particles in a preview run for as it's built, so they show.
const PREVIEW_WARMUP: f32 = 5.0;

/// A scene file open in a tab.
pub struct Document {
    /// Its path in the project, as files name each other.
    pub path: String,
    file: SceneFile,
    /// The file as it is on disk, as far as the editor has seen.
    disk: OnDisk<SceneFile>,
    /// The file before each change, to undo, and after each undone, to redo: a drag, or typing
    /// in a field, is one change.
    history: History<Snapshot>,
    /// How many times the file has been put back as it was, by undo or redo, or read again, which
    /// leaves behind what panels had selected in it by index.
    restores: u64,
    /// The selected node, or the scene itself for the empty path.
    pub selected: Option<NodePath>,
    /// A node an instance places, selected inside it: the instance's path, and the node's path of
    /// names from the top of the scene it places. It counts only while that instance is
    /// `selected`.
    inner: Option<(NodePath, String)>,
    /// The scene the file makes, as it was last built without an error.
    pub preview: Option<Scene>,
    /// Why the file doesn't make a scene, if it doesn't.
    pub error: Option<String>,
    /// Whether the file has changed since the preview was built.
    stale: bool,
    /// Where the viewport looks, in the scene's coordinates, and its zoom: `None` until it's
    /// first shown, when it frames the canvas.
    pub view: Option<View>,
    /// The clip open in the Animation panel, and where its playhead is.
    pub timeline: Timeline,
    /// Whether the timeline's clip poses the preview, as it does while the Animation panel shows.
    posing: bool,
    /// The clip the preview has been posed by since it was built, if any.
    posed: Option<String>,
    /// Why the clip can't pose the preview, if it can't.
    pub pose_error: Option<String>,
}

/// The file as it was at a point in its history, and what was selected in it then, which undo
/// and redo select again: nodes are selected by where they are, which a change moves.
struct Snapshot {
    file: SceneFile,
    selected: Option<NodePath>,
    inner: Option<(NodePath, String)>,
}

/// A clip open in the Animation panel, and when in it its playhead is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Timeline {
    pub clip: Option<String>,
    /// Seconds from the clip's start, up to its duration.
    pub time: f32,
}

/// Where a viewport looks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// The point of the scene at the viewport's middle.
    pub center: [f32; 2],
    /// Points of the editor's interface per unit of the scene.
    pub zoom: f32,
}

impl Document {
    /// Opens the scene file at `path` in the game's `folder`.
    pub fn open(folder: &Path, path: &str) -> wingine::Result<Self> {
        let (file, disk) = OnDisk::open(&folder.join(path))?;
        Ok(Self {
            disk,
            ..Self::new(path, file)
        })
    }

    pub fn new(path: &str, file: SceneFile) -> Self {
        Self {
            path: path.to_owned(),
            disk: OnDisk::new(&file),
            file,
            history: History::default(),
            restores: 0,
            selected: None,
            inner: None,
            preview: None,
            error: None,
            stale: true,
            view: None,
            timeline: Timeline::default(),
            posing: false,
            posed: None,
            pose_error: None,
        }
    }

    /// The file's name, without its folders.
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }

    pub fn file(&self) -> &SceneFile {
        &self.file
    }

    /// The file, to change. Every change until [`Document::end_change`] is undone as one.
    pub fn edit(&mut self) -> &mut SceneFile {
        self.begin_change();
        self.stale = true;
        &mut self.file
    }

    /// The file and the preview, to change alike, as painting tiles does, so the scene needn't be
    /// built again. Every change until [`Document::end_change`] is undone as one.
    pub fn edit_with_preview(&mut self) -> (&mut SceneFile, Option<&mut Scene>) {
        self.begin_change();
        (&mut self.file, self.preview.as_mut())
    }

    /// Keeps the file as it is, and what's selected, to undo the change about to be made, unless
    /// one's being made.
    fn begin_change(&mut self) {
        self.history.begin(|| Snapshot {
            file: self.file.clone(),
            selected: self.selected.clone(),
            inner: self.inner.clone(),
        });
    }

    /// Puts the file back as `snapshot` has it, selecting what it had selected, and returns the
    /// file and selection as they were.
    fn restore(&mut self, snapshot: Snapshot) -> Snapshot {
        let now = Snapshot {
            file: mem::replace(&mut self.file, snapshot.file),
            selected: mem::replace(&mut self.selected, snapshot.selected),
            inner: mem::replace(&mut self.inner, snapshot.inner),
        };
        self.changed();
        now
    }

    /// How many times the file has been undone, redone or read again: what a panel selected in
    /// it by index is gone once this changes.
    pub fn restores(&self) -> u64 {
        self.restores
    }

    /// Selects the node at `path`, or the scene itself for the empty path, or nothing.
    pub fn select(&mut self, path: Option<NodePath>) {
        self.selected = path;
        self.inner = None;
    }

    /// Selects the node at `names`, a path of names from the top of the scene the instance at
    /// `instance` places, inside that instance.
    pub fn select_inner(&mut self, instance: NodePath, names: String) {
        self.selected = Some(instance.clone());
        self.inner = Some((instance, names));
    }

    /// The path of names, from the top of the scene it places, of the node selected inside the
    /// selected instance, if one is.
    pub fn inner(&self) -> Option<&str> {
        let (instance, names) = self.inner.as_ref()?;
        (self.selected.as_ref() == Some(instance)).then_some(names.as_str())
    }

    /// The node of the preview that's selected: one made from a node of the file, or one an
    /// instance placed.
    pub fn selected_live(&self) -> Option<NodeId> {
        let id = self.live_node(self.selected.as_ref()?)?;
        match self.inner() {
            Some(names) => self.preview.as_ref()?.find(id, names),
            None => Some(id),
        }
    }

    /// Moves on by `dt` seconds the particles of the selected node, and of every particles node
    /// inside it, the scene itself included. Whether there were any to move, so they're shown
    /// moving.
    pub fn animate_particles(&mut self, dt: f32) -> bool {
        let Some(id) = self.selected_live() else {
            return false;
        };
        let Some(scene) = &mut self.preview else {
            return false;
        };
        let emits = scene
            .descendants(id)
            .into_iter()
            .any(|node| matches!(scene.node(node).kind(), Kind::Particles(_)));
        if emits {
            scene.advance_particles(id, dt);
        }
        emits
    }

    /// Ends the change being made, if any, keeping it to undo if it changed anything.
    pub fn end_change(&mut self) {
        self.history.end(|before| before.file != self.file);
    }

    /// Whether the file differs from what's on disk.
    pub fn is_dirty(&self) -> bool {
        self.disk.is_dirty(&self.file)
    }

    /// Whether its file changed on disk while it had unsaved changes, and the person hasn't
    /// chosen between them yet ([`Document::replace`], [`Document::read_again`]).
    pub fn has_conflict(&self) -> bool {
        self.disk.has_conflict()
    }

    pub fn can_undo(&self) -> bool {
        self.history.can_undo(|before| before.file != self.file)
    }

    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    /// Undoes the last change, selecting again what was selected before it.
    pub fn undo(&mut self) {
        self.end_change();
        let mut history = mem::take(&mut self.history);
        history.undo(|before| self.restore(before));
        self.history = history;
    }

    /// Makes the last change undone again, selecting what was selected when it was undone.
    pub fn redo(&mut self) {
        self.end_change();
        let mut history = mem::take(&mut self.history);
        history.redo(|after| self.restore(after));
        self.history = history;
    }

    /// After the file changed out from under the selection: keeps it only if it's still there.
    fn changed(&mut self) {
        self.stale = true;
        self.restores += 1;
        if let Some(path) = &self.selected
            && !path.is_empty()
            && edit::node(&self.file, path).is_none()
        {
            self.selected = None;
        }
    }

    /// Writes the file to `folder`, in the canonical layout, unless its file there has changed
    /// since the scene read or wrote it, which it looks for first ([`OnDisk::save`]). With no
    /// changes of its own, the scene is then read again instead. With some, it's in conflict,
    /// which fails, as saving does until the person has chosen.
    pub fn save(&mut self, folder: &Path) -> Result<Saved, String> {
        self.end_change();
        let path = folder.join(&self.path);
        match self.disk.save(&path, &self.path, &self.file)? {
            Some(file) => {
                self.take(file);
                Ok(Saved::Read)
            }
            None => Ok(Saved::Written),
        }
    }

    /// Settles its conflict by writing it over its file in the game in `folder`.
    pub fn replace(&mut self, folder: &Path) -> Result<(), String> {
        self.end_change();
        self.disk.replace(&folder.join(&self.path), &self.file)
    }

    /// Settles its conflict by reading its file in the game in `folder` again, dropping its
    /// changes here, which undo brings back.
    pub fn read_again(&mut self, folder: &Path) -> Result<(), String> {
        let file = self
            .disk
            .read_again(&folder.join(&self.path))
            .map_err(|err| err.to_string())?;
        self.end_change();
        self.begin_change();
        self.file = file;
        self.changed();
        self.end_change();
        Ok(())
    }

    /// Reads its file in the game in `folder` again if it has changed on disk since it was last
    /// looked at, unless the scene has changes of its own, which puts it in conflict: `None` if
    /// there's nothing to say, as when it hasn't changed.
    pub fn reload_if_changed(&mut self, folder: &Path) -> Option<Reloaded> {
        let path = folder.join(&self.path);
        match self.disk.reload_if_changed(&path, &self.file) {
            Ok(None) => None,
            Ok(Some(Looked::Kept)) => Some(Reloaded::Kept),
            Ok(Some(Looked::Read(file))) => {
                self.take(file);
                Some(Reloaded::Read)
            }
            Err(err) => Some(Reloaded::Failed(err.to_string())),
        }
    }

    /// Makes `file`, read from its file, its own, with nothing unsaved.
    fn take(&mut self, file: SceneFile) {
        self.end_change();
        self.file = file;
        self.changed();
    }

    /// Poses the preview by the timeline's clip from now on, or stops posing it.
    pub fn set_posing(&mut self, posing: bool) {
        self.posing = posing;
    }

    /// The clip posing the preview, by name, and when in it, while one is.
    pub fn posing(&self) -> Option<(&str, &Clip, f32)> {
        if !self.posing {
            return None;
        }
        let (name, clip) = self
            .file
            .clips
            .get_key_value(self.timeline.clip.as_deref()?)?;
        Some((name, clip, self.timeline.time.clamp(0.0, clip.duration)))
    }

    /// The node at `path` as the preview shows it, without its children, which panels showing it
    /// each frame needn't copy: as the file has it, with the properties the clip posing the
    /// preview has tracks of as they are then.
    pub fn shown_node(&self, path: &[usize]) -> Option<NodeDef> {
        let mut node = without_children(edit::node(&self.file, path)?);
        if let Some((_, clip, time)) = self.posing() {
            let names = edit::name_path(&self.file, path)?;
            for track in clip.tracks.iter().filter(|track| track.node == names) {
                if let Some(value) = track.keys.value_at(time) {
                    clips::set_value(&mut node, track.keys.property_name(), value);
                }
            }
        }
        Some(node)
    }

    /// The properties of the node at `path` the clip posing the preview has tracks of.
    pub fn keyed(&self, path: &[usize]) -> Vec<&'static str> {
        let (Some((_, clip, _)), Some(names)) = (self.posing(), edit::name_path(&self.file, path))
        else {
            return Vec::new();
        };
        clip.tracks
            .iter()
            .filter(|track| track.node == names)
            .map(|track| track.keys.property_name())
            .collect()
    }

    /// Changes the node at `path` to `node`, the node [`Document::shown_node`] gave, changed, but
    /// for its children, which stay as they are: properties the clip posing the preview has tracks
    /// of are keyed at the playhead, and the rest change in the node. A change that only moves,
    /// turns or stretches the node is made to the preview too, rather than building it again, so
    /// dragging it costs little.
    pub fn set_node(&mut self, path: &[usize], mut node: NodeDef) {
        let Some(shown) = self.shown_node(path) else {
            return;
        };
        if node == shown {
            return;
        }
        let original = without_children(edit::node(&self.file, path).expect("the node is there"));
        let mut keys = Vec::new();
        let mut keying = None;
        if let Some((name, clip, time)) = self.posing() {
            let names = edit::name_path(&self.file, path).expect("the node is there");
            for track in clip.tracks.iter().filter(|track| track.node == names) {
                let property = track.keys.property_name();
                let value = clips::value(&node, property);
                if value != clips::value(&shown, property)
                    && let Some(value) = value
                {
                    keys.push((property, value));
                }
                // The node keeps its own value, which the clip covers.
                if let Some(own) = clips::value(&original, property) {
                    clips::set_value(&mut node, property, own);
                }
            }
            keying = Some((name.to_owned(), names, time));
        }
        self.begin_change();
        // Only tracks the clip has are keyed, which posing the preview sets each frame, so it
        // needn't be built again for them.
        if let Some((name, names, time)) = keying
            && let Some(clip) = self.file.clips.get_mut(&name)
        {
            for (property, value) in keys {
                clips::set_key(clip, &names, property, time, value)
                    .expect("the value is the property's own");
            }
        }
        if node == original {
            return;
        }
        if !(only_moves(&original, &node) && self.move_live(path, &original, &node)) {
            self.stale = true;
        }
        let target = edit::node_mut(&mut self.file, path).expect("the node is there");
        node.children = mem::take(&mut target.children);
        *target = node;
    }

    /// Moves, turns and stretches the preview's node made from the node at `path` as `after` is
    /// but `before` isn't, where they differ, leaving what the clip posing it sets as it is.
    /// Whether it could, for a preview built from the file as it is.
    fn move_live(&mut self, path: &[usize], before: &NodeDef, after: &NodeDef) -> bool {
        if self.stale || self.error.is_some() {
            return false;
        }
        let Some(id) = self.live_node(path) else {
            return false;
        };
        let Some(live) = self.preview.as_mut().and_then(|scene| scene.get_mut(id)) else {
            return false;
        };
        let changed = |was: f32, now: f32, live: f32| if was == now { live } else { now };
        let [x, y] = live.position();
        live.set_position([changed(before.x, after.x, x), changed(before.y, after.y, y)]);
        live.set_rotation(changed(before.rotation, after.rotation, live.rotation()));
        let [scale_x, scale_y] = live.scale();
        live.set_scale([
            changed(before.scale_x, after.scale_x, scale_x),
            changed(before.scale_y, after.scale_y, scale_y),
        ]);
        let (Some(was), Some(now)) = (before.placement3, after.placement3) else {
            return true;
        };
        let Some(mut placement) = live.placement3() else {
            return false;
        };
        placement.z = changed(was.z, now.z, placement.z);
        placement.yaw = changed(was.yaw, now.yaw, placement.yaw);
        placement.pitch = changed(was.pitch, now.pitch, placement.pitch);
        placement.roll = changed(was.roll, now.roll, placement.roll);
        placement.scale_z = changed(was.scale_z, now.scale_z, placement.scale_z);
        live.set_placement3(placement).is_ok()
    }

    /// Keys `properties` of the node at `path` as the preview shows them, at the playhead of the
    /// clip posing it, adding tracks for those it has none of.
    pub fn key(&mut self, path: &[usize], properties: &[&str]) {
        let (Some(node), Some(names)) = (self.shown_node(path), edit::name_path(&self.file, path))
        else {
            return;
        };
        let Some((name, _, time)) = self.posing() else {
            return;
        };
        let name = name.to_owned();
        let clip = self.edit().clips.get_mut(&name).expect("the clip is there");
        for property in properties {
            if let Some(value) = clips::value(&node, property) {
                clips::set_key(clip, &names, property, time, value)
                    .expect("the value is the property's own");
            }
        }
    }

    /// Builds the scene again if the file changed, laid out on a canvas `canvas_size` in size, and
    /// poses it by the clip posing it. Returns the error building it, if it's a new one.
    pub fn refresh(
        &mut self,
        ctx: &mut Context,
        cache: &mut AssetCache,
        folder: &Path,
        canvas_size: [f32; 2],
    ) -> Option<String> {
        if let Some(scene) = &mut self.preview {
            scene.set_size(canvas_size);
        }
        // Another clip, or none, needs the scene as the file has it.
        let posing = self.posing().map(|(name, ..)| name.to_owned());
        if self.posed.is_some() && self.posed != posing {
            self.stale = true;
        }
        let error = if self.stale {
            self.build(ctx, cache, folder, canvas_size)
        } else {
            None
        };
        self.pose();
        error
    }

    /// Poses the preview by the clip posing it, as it is at the playhead: a clip that loops
    /// shows its end there, rather than its start.
    fn pose(&mut self) {
        let posing = self
            .timeline
            .clip
            .as_ref()
            .filter(|_| self.posing)
            .and_then(|name| self.file.clips.get_key_value(name));
        let (Some(scene), Some((name, clip))) = (&mut self.preview, posing) else {
            self.pose_error = None;
            return;
        };
        let held = Clip {
            looping: false,
            ..clip.clone()
        };
        let time = self.timeline.time.clamp(0.0, clip.duration);
        self.pose_error = scene.pose(scene.root(), &held, time, 1.0).err();
        self.posed = Some(name.clone());
    }

    /// Builds the scene from the file, returning the error if it's a new one.
    fn build(
        &mut self,
        ctx: &mut Context,
        cache: &mut AssetCache,
        folder: &Path,
        canvas_size: [f32; 2],
    ) -> Option<String> {
        self.stale = false;
        // A scene that fails to build keeps the one before, posed as it is.
        self.posed = None;
        let font = ctx.default_font().clone();
        let built = Scene::new(
            &self.file,
            &self.path,
            &font,
            &mut cache.loader(ctx, folder),
        );
        match built {
            Ok(mut scene) => {
                scene.set_size(canvas_size);
                carry_particles(&mut scene, self.preview.take());
                self.preview = Some(scene);
                self.error = None;
                None
            }
            Err(err) => {
                let message = err.to_string();
                let new = self.error.as_ref() != Some(&message);
                self.error = Some(message.clone());
                new.then_some(message)
            }
        }
    }

    /// Builds the scene again next time it's shown, as when a file it uses has changed.
    pub fn rebuild(&mut self) {
        self.stale = true;
    }

    /// Whether the node at `names` inside the instance at `instance` is placed in 3D in the
    /// preview: in a 3D view, as its own file may not say.
    pub fn is_in_3d(&self, instance: &[usize], names: &str) -> bool {
        let Some((scene, id)) = self.preview.as_ref().zip(self.live_node(instance)) else {
            return false;
        };
        scene
            .find(id, names)
            .is_some_and(|inner| scene.node(inner).placement3().is_some())
    }

    /// The node of the preview made from the node at `path`.
    pub fn live_node(&self, path: &[usize]) -> Option<NodeId> {
        let scene = self.preview.as_ref()?;
        if path.is_empty() {
            return Some(scene.root());
        }
        scene.find(scene.root(), &edit::name_path(&self.file, path)?)
    }

    /// The node of the file that made `id`, a node of the preview: itself, or for a node an
    /// instance placed, the instance.
    pub fn file_node(&self, id: NodeId) -> Option<NodePath> {
        let scene = self.preview.as_ref()?;
        scene
            .contains_node(id)
            .then(|| edit::path_of(&self.file, &scene.path(id)))
    }
}

/// `node` without its children.
fn without_children(node: &NodeDef) -> NodeDef {
    let NodeDef {
        name,
        kind,
        x,
        y,
        anchor,
        rotation,
        scale_x,
        scale_y,
        placement3,
        visible,
        tags,
        props,
        children: _,
    } = node;
    NodeDef {
        name: name.clone(),
        kind: kind.clone(),
        x: *x,
        y: *y,
        anchor: *anchor,
        rotation: *rotation,
        scale_x: *scale_x,
        scale_y: *scale_y,
        placement3: *placement3,
        visible: *visible,
        tags: tags.clone(),
        props: props.clone(),
        children: Vec::new(),
    }
}

/// Whether `after` differs from `before` only in where it is, how it's turned and how much it's
/// stretched, children aside.
fn only_moves(before: &NodeDef, after: &NodeDef) -> bool {
    let NodeDef {
        name,
        kind,
        x: _,
        y: _,
        anchor,
        rotation: _,
        scale_x: _,
        scale_y: _,
        placement3,
        visible,
        tags,
        props,
        children: _,
    } = after;
    *name == before.name
        && *kind == before.kind
        && *anchor == before.anchor
        && placement3.is_some() == before.placement3.is_some()
        && *visible == before.visible
        && *tags == before.tags
        && *props == before.props
}

/// Gives the particles nodes of `scene`, just built, the particles of the nodes at the same paths
/// in `old`, the scene it was built again from, that send out the same particles, so they go on
/// as they were. The rest are moved on until they show as they are once they've been going a
/// while, so effects show even while nothing animates them.
fn carry_particles(scene: &mut Scene, mut old: Option<Scene>) {
    let mut fresh = Vec::new();
    for id in scene.descendants(scene.root()) {
        let Kind::Particles(node) = scene.node(id).kind() else {
            continue;
        };
        let path = scene.path(id);
        let carried = old.as_mut().and_then(|old| {
            let at = old.find(old.root(), &path)?;
            match old.get(at)?.kind() {
                Kind::Particles(was) if was.particles.sends_out_as(&node.particles) => {
                    Some(was.particles.clone())
                }
                _ => None,
            }
        });
        let Some(mut particles) = carried else {
            fresh.push((id, node.particles.longest_life()));
            continue;
        };
        let Kind::Particles(node) = scene.node_mut(id).kind_mut() else {
            unreachable!("the node sends out particles");
        };
        particles.set_sprite(node.particles.sprite().cloned());
        node.particles = particles;
    }
    let longest = fresh.iter().map(|&(_, life)| life).fold(0.0, f32::max);
    if longest <= 0.0 {
        return;
    }
    let ids: Vec<NodeId> = fresh.iter().map(|&(id, _)| id).collect();
    for &id in &ids {
        // Those inside another move on with it.
        let mut above = scene.node(id).parent();
        let mut inside = false;
        while let Some(parent) = above {
            inside |= ids.contains(&parent);
            above = scene.node(parent).parent();
        }
        if !inside {
            scene.advance_particles(id, longest.min(PREVIEW_WARMUP));
        }
    }
}

#[cfg(test)]
mod tests {
    use wingine::scene::{Interpolation, Keys, KindDef, NodeDef, Property};

    use super::*;

    fn document() -> Document {
        let mut file = SceneFile::default();
        file.children.push(NodeDef::new("a", KindDef::Node));
        Document::new("test.scene.luau", file)
    }

    #[test]
    fn a_change_is_undone_whole() {
        let mut document = document();
        // A drag: several frames of changes, then the button comes up.
        for x in 1..=3 {
            edit::node_mut(document.edit(), &[0]).unwrap().x = x as f32;
        }
        document.end_change();
        edit::node_mut(document.edit(), &[0]).unwrap().y = 5.0;
        document.end_change();
        assert!(document.is_dirty());

        document.undo();
        assert_eq!(edit::node(document.file(), &[0]).unwrap().y, 0.0);
        assert_eq!(edit::node(document.file(), &[0]).unwrap().x, 3.0);
        document.undo();
        assert_eq!(edit::node(document.file(), &[0]).unwrap().x, 0.0);
        assert!(!document.is_dirty());
        assert!(!document.can_undo());

        document.redo();
        document.redo();
        assert_eq!(edit::node(document.file(), &[0]).unwrap().y, 5.0);
        assert!(!document.can_redo());
    }

    #[test]
    fn changing_nothing_leaves_nothing_to_undo() {
        let mut document = document();
        let _ = document.edit();
        document.end_change();
        assert!(!document.can_undo());
    }

    #[test]
    fn a_new_change_forgets_what_was_undone() {
        let mut document = document();
        edit::node_mut(document.edit(), &[0]).unwrap().x = 1.0;
        document.end_change();
        document.undo();
        edit::node_mut(document.edit(), &[0]).unwrap().y = 1.0;
        document.end_change();
        assert!(!document.can_redo());
    }

    #[test]
    fn a_clip_posing_the_preview_keys_what_it_tracks() {
        let file = SceneFile::parse(
            r#"return { format = 1,
                children = { { name = "arm", kind = "node", rotation = 1 } },
                clips = { wave = { duration = 2, tracks = {
                    { node = "arm", property = "rotation", keys = { { 0, 0 }, { 2, 2 } } },
                } } } }"#,
            "test.scene.luau",
        )
        .unwrap();
        let mut document = Document::new("test.scene.luau", file);
        document.timeline = Timeline {
            clip: Some("wave".into()),
            time: 0.5,
        };
        // Without posing, nodes are as the file has them.
        assert_eq!(document.shown_node(&[0]).unwrap().rotation, 1.0);
        document.set_posing(true);
        let mut arm = document.shown_node(&[0]).unwrap();
        assert_eq!(arm.rotation, 0.5);
        assert_eq!(document.keyed(&[0]), ["rotation"]);

        // Turning it keys it; moving it, which the clip doesn't track, moves it.
        arm.rotation = -1.0;
        arm.x = 4.0;
        document.set_node(&[0], arm);
        document.end_change();
        let node = edit::node(document.file(), &[0]).unwrap();
        assert_eq!([node.rotation, node.x], [1.0, 4.0]);
        assert_eq!(
            document.file().clips["wave"].tracks[0].keys,
            Keys::Number {
                property: Property::Rotation,
                interpolation: Interpolation::Linear,
                keys: vec![(0.0, 0.0), (0.5, -1.0), (2.0, 2.0)],
            }
        );

        // Keying what it doesn't track yet adds a track.
        document.key(&[0], &["x", "visible"]);
        let tracks = &document.file().clips["wave"].tracks;
        assert_eq!(tracks.len(), 3);
        assert_eq!(
            tracks[1].keys,
            Keys::Number {
                property: Property::X,
                interpolation: Interpolation::Linear,
                keys: vec![(0.5, 4.0)],
            }
        );
        assert_eq!(tracks[2].keys, Keys::Visible(vec![(0.5, true)]));
    }

    #[test]
    fn undo_and_redo_select_what_was_selected() {
        let mut document = document();
        document.select(Some(vec![0]));
        let copy = edit::duplicate(document.edit(), &[0]).unwrap();
        document.select(Some(copy.clone()));
        document.end_change();
        let restores = document.restores();
        // Not the node after the copy, where the copy was, which would be the next to delete.
        document.undo();
        assert_eq!(document.selected, Some(vec![0]));
        document.redo();
        assert_eq!(document.selected, Some(copy));
        assert_eq!(document.restores(), restores + 2);
    }

    #[test]
    fn undo_drops_a_selection_that_is_gone() {
        let mut document = document();
        let path = edit::add(document.edit(), &[], NodeDef::new("b", KindDef::Node)).unwrap();
        document.end_change();
        document.selected = Some(path);
        document.undo();
        assert_eq!(document.selected, None);
    }
}
