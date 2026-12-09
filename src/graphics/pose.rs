//! A model file's skeleton, the clips that move it, and a pose of it, which
//! [`Canvas3d::draw_model_posed`](super::Canvas3d::draw_model_posed) draws a model bent by.
//!
//! A skeleton is the nodes of a model file, each in its parent: its bones, and whatever else its
//! scene holds, since a file's clips move nodes, and a skin's joints are nodes. A [`Pose`] says
//! where each node is in its parent, and so where each stands in the model. A model's parts
//! follow a pose by their [`Binding`]s: a skinned mesh by its joints, each vertex by up to four
//! of them, and any other whole, by the node that places it.
//!
//! Everything that reaches from one file to another goes by the nodes' names: a pose of one
//! skeleton draws a model of another, a garment on its wearer, each of the garment's joints
//! where the wearer's node of that name is, and one the wearer lacks hanging from the nearest
//! above it that the wearer has; and a clip of one file moves a pose of another the same way,
//! turning each node as it turns its own, but moving and stretching it only by how far it moves
//! and stretches its own from rest, so the other keeps its proportions. Skeletons remember how
//! they match ([`Skeleton::onto`]), so names are compared once.

// Without model files nothing makes a skeleton, so only tests use what's here.
#![cfg_attr(not(feature = "models"), allow(dead_code))]

use std::{
    fmt,
    sync::{
        Arc, Mutex, PoisonError, Weak,
        atomic::{AtomicU64, Ordering},
    },
};

use super::mesh::SkinVertex;
use crate::math::{Affine3, Bounds3, add3, normalize3};

/// No node: the parent of a node with none, and what a node another skeleton lacks matches.
pub(crate) const NO_NODE: u32 = u32::MAX;

/// Where a node of a [`Skeleton`] is in its parent, or in the model for a node with no parent:
/// scaled, then turned, then moved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NodePose {
    pub translation: [f32; 3],
    /// The turn, as a quaternion of length 1: `x`, `y`, `z`, then `w`.
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
}

impl NodePose {
    /// Where a node is that its parent alone places.
    pub const IDENTITY: Self = Self {
        translation: [0.0; 3],
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale: [1.0; 3],
    };

    /// The transform that places what's in the node in its parent.
    pub fn transform(&self) -> Affine3 {
        let [x, y, z, w] = self.rotation;
        let [sx, sy, sz] = self.scale;
        Affine3 {
            x_axis: [
                (1.0 - 2.0 * (y * y + z * z)) * sx,
                (2.0 * (x * y + z * w)) * sx,
                (2.0 * (x * z - y * w)) * sx,
            ],
            y_axis: [
                (2.0 * (x * y - z * w)) * sy,
                (1.0 - 2.0 * (x * x + z * z)) * sy,
                (2.0 * (y * z + x * w)) * sy,
            ],
            z_axis: [
                (2.0 * (x * z + y * w)) * sz,
                (2.0 * (y * z - x * w)) * sz,
                (1.0 - 2.0 * (x * x + y * y)) * sz,
            ],
            translation: self.translation,
        }
    }

    /// Partway from this to `other`: `amount` 0 is this and 1 is `other`, its translation and
    /// scale in a straight line and its turn round the shorter arc.
    pub fn mix(&self, other: &Self, amount: f32) -> Self {
        Self {
            translation: lerp(self.translation, other.translation, amount),
            rotation: slerp(self.rotation, other.rotation, amount),
            scale: lerp(self.scale, other.scale, amount),
        }
    }
}

fn lerp<const N: usize>(a: [f32; N], b: [f32; N], amount: f32) -> [f32; N] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * amount)
}

/// Partway round the shorter arc from one quaternion of length 1 to another, of length 1. Its
/// sines are `libm`'s, so a pose is the same to the bit on every platform, as
/// [`Affine3`]'s turns are.
fn slerp(a: [f32; 4], mut b: [f32; 4], amount: f32) -> [f32; 4] {
    let mut cos: f32 = (0..4).map(|i| a[i] * b[i]).sum();
    if cos < 0.0 {
        b = b.map(|v| -v);
        cos = -cos;
    }
    // Nearly the same turn: a straight line between them is as good, and dividing by the
    // angle's sine is not.
    let (from, to) = if cos > 0.9995 {
        (1.0 - amount, amount)
    } else {
        let angle = libm::acosf(cos);
        let sin = libm::sinf(angle);
        (
            libm::sinf((1.0 - amount) * angle) / sin,
            libm::sinf(amount * angle) / sin,
        )
    };
    normalized(std::array::from_fn(|i| a[i] * from + b[i] * to))
}

/// The turn `b` then `a`, of quaternions `x`, `y`, `z`, `w`.
fn product(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    let [ax, ay, az, aw] = a;
    let [bx, by, bz, bw] = b;
    [
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    ]
}

/// A quaternion scaled to a length of 1, or no turn for one with no length to scale.
pub(crate) fn normalized(q: [f32; 4]) -> [f32; 4] {
    let length = q.iter().map(|v| v * v).sum::<f32>().sqrt();
    if length > 0.0 && length.is_finite() {
        q.map(|v| v / length)
    } else {
        NodePose::IDENTITY.rotation
    }
}

/// The nodes of a model file, each in its parent, as the file has them at rest: what a
/// [`Pose`] is a pose of. A model [loaded](crate::Context::load_model) from a file with a skin
/// or an animation has one ([`Model::skeleton`](super::Model::skeleton)).
///
/// Nodes are numbered in the order the file's scene reaches them, parents before their
/// children. Cloning is cheap; clones are the same skeleton.
#[derive(Clone)]
pub struct Skeleton {
    inner: Arc<SkeletonInner>,
}

struct SkeletonInner {
    nodes: Vec<SkeletonNode>,
    /// Where each node stands in the model at rest.
    rest_placed: Vec<Affine3>,
    /// How its nodes match other skeletons', each that it's been matched with and that's kept.
    matches: Mutex<Vec<Match>>,
}

/// How a skeleton's nodes match another's, by name: the other, and how they match.
type Match = (Weak<SkeletonInner>, Arc<Onto>);

/// How the nodes of one skeleton match those of another, by name ([`Skeleton::onto`]).
pub(crate) struct Onto {
    /// For each node, the other's node of its name, the first of the name, or [`NO_NODE`] if the
    /// other has none, or the node has no name: what a track of it moves, and where a garment's
    /// node stands on a wearer.
    named: Box<[u32]>,
    /// For each node the other has none of its name for, the other's node of the nearest node
    /// above it that it has, and where the node stands from that one at rest, so a garment's
    /// node its wearer lacks, such as a cape's own bone or a helmet's under the head, follows
    /// the wearer's node it hangs from. [`NO_NODE`] for one with none above it, and for one the
    /// other has.
    below: Box<[(u32, Affine3)]>,
}

impl Onto {
    /// The other's node of the name of node `node`, or [`NO_NODE`].
    fn named(&self, node: u32) -> u32 {
        self.named.get(node as usize).copied().unwrap_or(NO_NODE)
    }
}

/// A node of a model file, as its skeleton keeps it.
pub(crate) struct SkeletonNode {
    /// Empty for a node the file doesn't name.
    pub name: Arc<str>,
    /// Which node it's in, one before it, or [`NO_NODE`].
    pub parent: u32,
    pub rest: NodePose,
}

impl Skeleton {
    /// A skeleton of `nodes`, each after its parent.
    pub(crate) fn new(nodes: Vec<SkeletonNode>) -> Self {
        let mut rest_placed: Vec<Affine3> = Vec::with_capacity(nodes.len());
        for node in &nodes {
            let local = node.rest.transform();
            let placed = match rest_placed.get(node.parent as usize) {
                Some(parent) => *parent * local,
                None => local,
            };
            rest_placed.push(placed);
        }
        Self {
            inner: Arc::new(SkeletonInner {
                nodes,
                rest_placed,
                matches: Mutex::new(Vec::new()),
            }),
        }
    }

    /// How many nodes it has.
    pub fn node_count(&self) -> usize {
        self.inner.nodes.len()
    }

    /// Which node is named `name`: the first of the name that the file's scene reaches, as
    /// [`Model::node`](super::Model::node) finds it. `None` if no node is, and for no name.
    pub fn find(&self, name: &str) -> Option<usize> {
        let nodes = &self.inner.nodes;
        nodes
            .iter()
            .position(|node| !name.is_empty() && &*node.name == name)
    }

    /// The name of node `node`, empty if the file gives it none.
    ///
    /// # Panics
    ///
    /// Panics if the skeleton has no such node.
    pub fn name(&self, node: usize) -> &str {
        &self.inner.nodes[node].name
    }

    /// The node that node `node` is in, or `None` for one in no other.
    ///
    /// # Panics
    ///
    /// Panics if the skeleton has no such node.
    pub fn parent(&self, node: usize) -> Option<usize> {
        let parent = self.inner.nodes[node].parent;
        (parent != NO_NODE).then_some(parent as usize)
    }

    /// The pose the file has it in at rest, which a model drawn by it shows as
    /// [`Canvas3d::draw_model`](super::Canvas3d::draw_model) draws it, but for a skinned mesh
    /// the file places elsewhere than its joints do.
    pub fn rest(&self) -> Pose {
        Pose {
            skeleton: self.clone(),
            nodes: self.inner.nodes.iter().map(|node| node.rest).collect(),
            stamp: next_stamp(),
        }
    }

    /// Whether `other` is this skeleton, and not just one like it.
    pub fn is(&self, other: &Skeleton) -> bool {
        Arc::ptr_eq(&self.inner, &other.inner)
    }

    /// What tells it from other skeletons while handles to it are kept. Never 0.
    pub(crate) fn id(&self) -> usize {
        Arc::as_ptr(&self.inner).addr()
    }

    /// How its nodes match those of `other`, by name. Worked out once for each pair while both
    /// are kept.
    pub(crate) fn onto(&self, other: &Skeleton) -> Arc<Onto> {
        let mut matches = self
            .inner
            .matches
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let wanted = Arc::as_ptr(&other.inner);
        if let Some((_, found)) = matches.iter().find(|(to, _)| to.as_ptr() == wanted) {
            return found.clone();
        }
        let nodes = &self.inner.nodes;
        let named: Box<[u32]> = (nodes.iter())
            .map(|node| other.find(&node.name).map_or(NO_NODE, |at| at as u32))
            .collect();
        // Each node's nearest of itself and the nodes above it that `other` has, parents first.
        let mut nearest: Vec<u32> = Vec::with_capacity(nodes.len());
        for (node, data) in nodes.iter().enumerate() {
            let above = nearest.get(data.parent as usize).copied();
            let matched = named[node] != NO_NODE;
            nearest.push(if matched {
                node as u32
            } else {
                above.unwrap_or(NO_NODE)
            });
        }
        let rest = &self.inner.rest_placed;
        let below = (nearest.iter().enumerate())
            .map(|(node, &above)| {
                let above = above as usize;
                if above == node || above >= nodes.len() {
                    return (NO_NODE, Affine3::IDENTITY);
                }
                match rest[above].inverse() {
                    Some(inverse) => (named[above], inverse * rest[node]),
                    None => (NO_NODE, Affine3::IDENTITY),
                }
            })
            .collect();
        let found = Arc::new(Onto { named, below });
        // Those of skeletons gone are let go, so it holds only those of skeletons kept, however
        // many kinds of wearer a garment is drawn on. (A skeleton gone can't give its address to
        // another while a match holds it, so one found above is the skeleton asked for.)
        matches.retain(|(to, _)| to.strong_count() > 0);
        matches.push((Arc::downgrade(&other.inner), found.clone()));
        found
    }
}

impl fmt::Debug for Skeleton {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Skeleton")
            .field("nodes", &self.inner.nodes.len())
            .finish_non_exhaustive()
    }
}

/// What tells one state of one pose from every other: a number no other was given.
fn next_stamp() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Where each node of a [`Skeleton`] is in its parent: how a model stands at one moment. Made
/// at rest by [`Skeleton::rest`], set from a clip at a time by [`Pose::sample`], mixed with
/// another by [`Pose::mix`], bent a node at a time by [`Pose::turn`] and [`Pose::shift`], and
/// drawn by
/// [`Canvas3d::draw_model_posed`](super::Canvas3d::draw_model_posed). A game keeps the time,
/// and one pose for each thing it draws posed, which it sets again each frame.
#[derive(Clone, Debug)]
pub struct Pose {
    skeleton: Skeleton,
    nodes: Vec<NodePose>,
    /// Changed whenever the pose is, so a view tells whether it has worked this pose out.
    stamp: u64,
}

impl PartialEq for Pose {
    /// Whether they have the same skeleton in the same pose.
    fn eq(&self, other: &Self) -> bool {
        self.skeleton.is(&other.skeleton) && self.nodes == other.nodes
    }
}

impl Pose {
    /// The skeleton it's a pose of.
    pub fn skeleton(&self) -> &Skeleton {
        &self.skeleton
    }

    /// Puts it back as its skeleton is at rest.
    pub fn reset(&mut self) {
        let rest = self.skeleton.inner.nodes.iter().map(|node| node.rest);
        self.nodes.clear();
        self.nodes.extend(rest);
        self.stamp = next_stamp();
    }

    /// Sets it to `clip` at `time` seconds from the clip's start: its skeleton at rest, but for
    /// what the clip moves. Before the first key of what moves a node it holds the first, and
    /// after the last, the last, so a game that loops a clip wraps the time itself, by the
    /// clip's [`duration`](ModelClip::duration).
    ///
    /// A clip of another model's file moves the nodes named as its own are, and leaves the rest
    /// at rest. It turns each as it turns its own, but moves and stretches each only by how far
    /// it moves and stretches its own from where its own file has it at rest, so a body of other
    /// proportions keeps them: a walk made for a tall figure doesn't pull a short one's legs
    /// long.
    pub fn sample(&mut self, clip: &ModelClip, time: f32) {
        self.reset();
        let clip_nodes = &clip.inner.skeleton.inner.nodes;
        let own = clip.inner.skeleton.is(&self.skeleton);
        let onto = (!own).then(|| clip.inner.skeleton.onto(&self.skeleton));
        for track in &clip.inner.tracks {
            let at = match &onto {
                Some(onto) => onto.named(track.node),
                None => track.node,
            };
            let Some(rest) = self
                .skeleton
                .inner
                .nodes
                .get(at as usize)
                .map(|node| node.rest)
            else {
                continue;
            };
            // Where the node is at rest in the clip's own file, if that's another.
            let from = onto
                .as_ref()
                .and(clip_nodes.get(track.node as usize))
                .map_or(rest, |node| node.rest);
            let node = &mut self.nodes[at as usize];
            let [x, y, z, w] = track.at(time);
            match track.path {
                // Kept to the bit where the files have it at rest alike.
                Path::Translation if from.translation == rest.translation => {
                    node.translation = [x, y, z];
                }
                Path::Translation => {
                    let moved = [x, y, z];
                    node.translation = std::array::from_fn(|i| {
                        rest.translation[i] + (moved[i] - from.translation[i])
                    });
                }
                Path::Rotation => node.rotation = [x, y, z, w],
                Path::Scale if from.scale == rest.scale => node.scale = [x, y, z],
                Path::Scale => {
                    let stretched = [x, y, z];
                    node.scale = std::array::from_fn(|i| {
                        // Stretched from nothing, it's as stretched as the clip has it.
                        if from.scale[i] == 0.0 {
                            stretched[i]
                        } else {
                            rest.scale[i] * (stretched[i] / from.scale[i])
                        }
                    });
                }
            }
        }
    }

    /// Moves it `amount` of the way to `other`, each node toward where `other` has it: 0
    /// leaves it and 1 makes it `other`. For fading from one clip to the next. A pose of
    /// another skeleton moves the nodes named as its own are.
    pub fn mix(&mut self, other: &Pose, amount: f32) {
        self.mix_nodes(other, amount, |_| true);
    }

    /// Moves node `node` of its skeleton, and the nodes in it, `amount` of the way to `other`,
    /// as [`mix`](Self::mix) moves them all, and leaves the rest: an action of the upper body,
    /// such as a wave or holding something, over a walk, mixed from the waist up.
    ///
    /// # Panics
    ///
    /// Panics if the skeleton has no such node.
    pub fn mix_from(&mut self, other: &Pose, amount: f32, node: usize) {
        let nodes = &self.skeleton.inner.nodes;
        assert!(node < nodes.len(), "the skeleton has no node {node}");
        // Parents come before their children, so whether each is in the node is known by then.
        let mut inside = vec![false; nodes.len()];
        for (at, data) in nodes.iter().enumerate() {
            inside[at] = at == node || inside.get(data.parent as usize).copied().unwrap_or(false);
        }
        self.mix_nodes(other, amount, |at| inside[at]);
    }

    /// Mixes the nodes `mixed` says toward `other`.
    fn mix_nodes(&mut self, other: &Pose, amount: f32, mixed: impl Fn(usize) -> bool) {
        if other.skeleton.is(&self.skeleton) {
            let pairs = self.nodes.iter_mut().zip(&other.nodes).enumerate();
            for (_, (node, to)) in pairs.filter(|(at, _)| mixed(*at)) {
                *node = node.mix(to, amount);
            }
        } else {
            let onto = self.skeleton.onto(&other.skeleton);
            let pairs = self.nodes.iter_mut().zip(onto.named.iter()).enumerate();
            for (_, (node, &to)) in pairs.filter(|(at, _)| mixed(*at)) {
                if let Some(to) = other.nodes.get(to as usize) {
                    *node = node.mix(to, amount);
                }
            }
        }
        self.stamp = next_stamp();
    }

    /// Where node `node` of its skeleton is in its parent.
    ///
    /// # Panics
    ///
    /// Panics if the skeleton has no such node.
    pub fn local(&self, node: usize) -> NodePose {
        self.nodes[node]
    }

    /// Puts node `node` of its skeleton at `to` in its parent, as a game does that turns a
    /// head toward what it looks at, after the clip has set the rest.
    ///
    /// # Panics
    ///
    /// Panics if the skeleton has no such node.
    pub fn set_local(&mut self, node: usize, to: NodePose) {
        self.nodes[node] = to;
        self.stamp = next_stamp();
    }

    /// Turns node `node` of its skeleton by `angle` radians about `axis`, a direction in the
    /// model, counter-clockwise seen from where `axis` points, about where the node stands: the
    /// nodes in it turn with it. As a game does that bends a leg to reach the ground, after the
    /// clip has set the rest. Below a node stretched more one way than another, the turn is
    /// about `axis` as that node sees it. An axis with no direction turns nothing, nor does a
    /// node below one scaled to nothing.
    ///
    /// # Panics
    ///
    /// Panics if the skeleton has no such node.
    pub fn turn(&mut self, node: usize, axis: [f32; 3], angle: f32) {
        let parent = self.parent_placed(node);
        let Some(inverse) = parent.inverse() else {
            return;
        };
        let Some(axis) = normalize3(inverse.apply_vector(axis)) else {
            return;
        };
        // A parent that mirrors turns the other way what it holds.
        let angle = if parent.determinant() < 0.0 {
            -angle
        } else {
            angle
        };
        let (sin, cos) = libm::sincosf(angle / 2.0);
        let turn = [axis[0] * sin, axis[1] * sin, axis[2] * sin, cos];
        let mut local = self.nodes[node];
        local.rotation = normalized(product(turn, local.rotation));
        self.set_local(node, local);
    }

    /// Moves node `node` of its skeleton by `offset` in the model, and the nodes in it with it,
    /// as a game does that lowers the hips for a foot on a step. A node below one scaled to
    /// nothing doesn't move.
    ///
    /// # Panics
    ///
    /// Panics if the skeleton has no such node.
    pub fn shift(&mut self, node: usize, offset: [f32; 3]) {
        let Some(inverse) = self.parent_placed(node).inverse() else {
            return;
        };
        let mut local = self.nodes[node];
        local.translation = add3(local.translation, inverse.apply_vector(offset));
        self.set_local(node, local);
    }

    /// Where the node that node `node` is in stands in the model, or the model's origin for one
    /// in no other.
    fn parent_placed(&self, node: usize) -> Affine3 {
        match self.skeleton.parent(node) {
            Some(parent) => self.placed(parent),
            None => Affine3::IDENTITY,
        }
    }

    /// Where node `node` of its skeleton stands in the model, with every node above it
    /// applied: multiply where the model is drawn by it to place something there, as what a
    /// hand holds.
    ///
    /// # Panics
    ///
    /// Panics if the skeleton has no such node.
    pub fn placed(&self, node: usize) -> Affine3 {
        let nodes = &self.skeleton.inner.nodes;
        let mut placed = self.nodes[node].transform();
        let mut parent = nodes[node].parent;
        while let Some(above) = self.nodes.get(parent as usize) {
            placed = above.transform() * placed;
            parent = nodes[parent as usize].parent;
        }
        placed
    }

    /// Where the node named `name` stands in the model in this pose, as
    /// [`Model::node`](super::Model::node) says where it stands at rest: the first of the name.
    /// `None` if its skeleton has no node of the name.
    pub fn node(&self, name: &str) -> Option<Affine3> {
        Some(self.placed(self.skeleton.find(name)?))
    }

    /// Where every node stands in the model, into `placed`, which is cleared first.
    pub(crate) fn place_all(&self, placed: &mut Vec<Affine3>) {
        placed.clear();
        for (node, pose) in self.skeleton.inner.nodes.iter().zip(&self.nodes) {
            let local = pose.transform();
            let at = match placed.get(node.parent as usize) {
                Some(parent) => *parent * local,
                None => local,
            };
            placed.push(at);
        }
    }

    #[cfg(test)]
    fn stamp(&self) -> u64 {
        self.stamp
    }
}

/// What of a node a track moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Path {
    Translation,
    Rotation,
    Scale,
}

/// One node's translation, rotation or scale over a clip.
pub(crate) struct Track {
    /// Which node of the clip's own skeleton it moves.
    pub node: u32,
    pub path: Path,
    /// Whether a value holds until the next key, or runs to it in a straight line, a turn
    /// round the shorter arc.
    pub step: bool,
    /// When each key is, in seconds from the clip's start, each later than the one before. At
    /// least one.
    pub times: Vec<f32>,
    /// Each key's value: three numbers and nothing, or a quaternion of length 1.
    pub values: Vec<[f32; 4]>,
    /// For a cubic spline, each key's tangents, coming into it and going out of it, by which it
    /// runs to the next along glTF's Hermite curve, a turn made of length 1 as it goes; empty
    /// for a track stepped or linear.
    pub tangents: Vec<[[f32; 4]; 2]>,
}

impl Track {
    /// Its value at `time`: the first key's before it, and the last's after the last.
    fn at(&self, time: f32) -> [f32; 4] {
        // The first key after `time`, so the one before it is the key in force.
        let next = self.times.partition_point(|&at| at <= time);
        if next == 0 {
            return self.values[0];
        }
        if next == self.times.len() || self.step {
            return self.values[next - 1];
        }
        let (from, to) = (self.times[next - 1], self.times[next]);
        let amount = (time - from) / (to - from);
        let (a, b) = (self.values[next - 1], self.values[next]);
        let tangents = (self.tangents.get(next - 1), self.tangents.get(next));
        if let (Some([_, out]), Some([into, _])) = tangents {
            let span = to - from;
            let (s, s2) = (amount, amount * amount);
            let s3 = s2 * s;
            let weights = [
                2.0 * s3 - 3.0 * s2 + 1.0,
                (s3 - 2.0 * s2 + s) * span,
                3.0 * s2 - 2.0 * s3,
                (s3 - s2) * span,
            ];
            let point = std::array::from_fn(|i| {
                weights[0] * a[i] + weights[1] * out[i] + weights[2] * b[i] + weights[3] * into[i]
            });
            return match self.path {
                Path::Rotation => normalized(point),
                Path::Translation | Path::Scale => point,
            };
        }
        match self.path {
            Path::Rotation => slerp(a, b, amount),
            Path::Translation | Path::Scale => lerp(a, b, amount),
        }
    }
}

/// An animation of a model file: how its nodes move over some seconds. A model's are its
/// [`clips`](super::Model::clips), found by name with [`Model::clip`](super::Model::clip), and
/// [`Pose::sample`] sets a pose to one at a time. It keeps no time: a game does, as it does for
/// an [`Animation`](super::Animation) of sprites.
///
/// It's the file's tracks of translation, rotation and scale, each stepped, linear or a cubic
/// spline. Cloning is cheap.
#[derive(Clone)]
pub struct ModelClip {
    inner: Arc<ClipInner>,
}

struct ClipInner {
    name: Arc<str>,
    duration: f32,
    /// The skeleton its tracks' nodes are of.
    skeleton: Skeleton,
    tracks: Vec<Track>,
}

impl ModelClip {
    /// A clip named `name` of `tracks`, which move nodes of `skeleton`.
    pub(crate) fn new(name: Arc<str>, skeleton: Skeleton, tracks: Vec<Track>) -> Self {
        let last = |track: &Track| track.times.last().copied().unwrap_or(0.0);
        let duration = tracks.iter().map(last).fold(0.0, f32::max);
        Self {
            inner: Arc::new(ClipInner {
                name,
                duration,
                skeleton,
                tracks,
            }),
        }
    }

    /// The name its file gives it, empty if it gives none.
    pub fn name(&self) -> &str {
        &self.inner.name
    }

    /// How long it is, in seconds: when its last key is. A clip that loops starts again there.
    pub fn duration(&self) -> f32 {
        self.inner.duration
    }
}

impl fmt::Debug for ModelClip {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ModelClip")
            .field("name", &self.inner.name)
            .field("duration", &self.inner.duration)
            .finish_non_exhaustive()
    }
}

/// The joints of a model file's skin: nodes of its skeleton, and what takes a vertex as
/// modelled into each one's own space.
pub(crate) struct Skin {
    pub joints: Vec<u32>,
    pub inverse_binds: Vec<Affine3>,
}

/// How a [part](super::ModelPart) of a model follows a [`Pose`]: a skinned mesh by the joints
/// of its skin, each vertex by those it's weighted to, and any other mesh whole, by the node
/// that places it. A model loaded from a file with a skeleton gives each of its parts one, and
/// a part without one stays where it is whatever the pose.
///
/// It goes with the mesh it was read with: a part made of one part's binding and another's
/// mesh is drawn unposed. Cloning is cheap.
#[derive(Clone)]
pub struct Binding {
    /// The skeleton its nodes are of: its own file's.
    skeleton: Skeleton,
    follows: Follows,
}

#[derive(Clone)]
enum Follows {
    Node {
        /// The node that places it.
        node: u32,
        /// What places its mesh in the node, if anything does: the move back of a mesh moved
        /// for a skin that binds it in another part ([`model_file`](super::model_file)'s
        /// `rest_move`), so it's where the file has it.
        within: Option<Affine3>,
    },
    Joints {
        skin: Arc<Skin>,
        /// For each joint that any of the mesh's vertices follows, the box round those
        /// vertices as modelled.
        boxes: Arc<[(u32, Bounds3)]>,
    },
}

/// For each joint that any corner of a skinned mesh follows, the box round the corners that
/// follow it, as modelled: `positions` are the corners', and `skin` their joints and weights.
pub(crate) fn joint_boxes(
    positions: impl Iterator<Item = [f32; 3]>,
    skin: &[SkinVertex],
) -> Arc<[(u32, Bounds3)]> {
    let mut boxes: Vec<Option<Bounds3>> = Vec::new();
    for (position, corner) in positions.zip(skin) {
        let at = Bounds3 {
            min: position,
            max: position,
        };
        for i in (0..4).filter(|&i| corner[4 + i] > 0) {
            let joint = usize::from(corner[i]);
            if boxes.len() <= joint {
                boxes.resize(joint + 1, None);
            }
            boxes[joint] = Some(boxes[joint].map_or(at, |so_far| so_far.union(at)));
        }
    }
    let boxes = boxes.into_iter().enumerate();
    boxes
        .filter_map(|(joint, bounds)| Some((joint as u32, bounds?)))
        .collect()
}

/// The rows of a joint's transform, as the GPU reads it: what takes a vertex as modelled to
/// where the joint puts it in the model.
pub(crate) type JointRows = [[f32; 4]; 3];

fn rows(transform: &Affine3) -> JointRows {
    let Affine3 {
        x_axis: x,
        y_axis: y,
        z_axis: z,
        translation: t,
    } = transform;
    [0, 1, 2].map(|i| [x[i], y[i], z[i], t[i]])
}

fn transform_of(rows: &JointRows) -> Affine3 {
    let column = |c: usize| [rows[0][c], rows[1][c], rows[2][c]];
    Affine3 {
        x_axis: column(0),
        y_axis: column(1),
        z_axis: column(2),
        translation: column(3),
    }
}

impl Binding {
    /// A binding of a mesh with no skin to the node `node` of `skeleton` that places it, after
    /// `within` places the mesh in the node, if anything does.
    pub(crate) fn to_node(skeleton: Skeleton, node: u32, within: Option<Affine3>) -> Self {
        Self {
            skeleton,
            follows: Follows::Node { node, within },
        }
    }

    /// A binding of a skinned mesh to `skin`, of `skeleton`, with the box round the vertices
    /// each joint moves, as modelled.
    pub(crate) fn to_joints(
        skeleton: Skeleton,
        skin: Arc<Skin>,
        boxes: Arc<[(u32, Bounds3)]>,
    ) -> Self {
        Self {
            skeleton,
            follows: Follows::Joints { skin, boxes },
        }
    }

    /// The names of the nodes its joints are, for a skinned mesh's; none for another's.
    pub(crate) fn joint_names(&self) -> impl Iterator<Item = &str> {
        let joints = match &self.follows {
            Follows::Joints { skin, .. } => skin.joints.as_slice(),
            Follows::Node { .. } => &[],
        };
        let nodes = &self.skeleton.inner.nodes;
        joints.iter().map(|&joint| &*nodes[joint as usize].name)
    }

    /// What tells its skin from others while handles to it are kept, and how many joints it
    /// has, for a skinned mesh's.
    pub(crate) fn skin(&self) -> Option<(usize, usize)> {
        match &self.follows {
            Follows::Joints { skin, .. } => Some((Arc::as_ptr(skin).addr(), skin.joints.len())),
            Follows::Node { .. } => None,
        }
    }

    /// Where the node `node` of its own skeleton stands in the model in `pose`, whose nodes
    /// stand where `placed` says: the pose's node of its name; or if the pose's skeleton has
    /// none, as its own file has it from the nearest node above it that the pose's has; or as
    /// its own file has it at rest, with none above it.
    fn stands(
        &self,
        onto: Option<&Onto>,
        placed: &impl Fn(usize) -> Affine3,
        node: u32,
    ) -> Affine3 {
        let Some(onto) = onto else {
            return placed(node as usize);
        };
        let at = onto.named(node);
        if at != NO_NODE {
            return placed(at as usize);
        }
        match onto.below.get(node as usize) {
            Some(&(above, from)) if above != NO_NODE => placed(above as usize) * from,
            _ => self.skeleton.inner.rest_placed[node as usize],
        }
    }

    /// How its skeleton's nodes match those of `pose`'s, unless they're the same skeleton's.
    fn onto(&self, pose: &Pose) -> Option<Arc<Onto>> {
        (!self.skeleton.is(&pose.skeleton)).then(|| self.skeleton.onto(&pose.skeleton))
    }

    /// What places an unskinned mesh in the model in `pose`, whose nodes stand where `placed`
    /// says: the node that places it, as it stands; `None` for a skinned mesh's.
    pub(crate) fn node_placed(
        &self,
        pose: &Pose,
        placed: impl Fn(usize) -> Affine3,
    ) -> Option<Affine3> {
        let Follows::Node { node, within } = self.follows else {
            return None;
        };
        let stands = self.stands(self.onto(pose).as_deref(), &placed, node);
        Some(within.map_or(stands, |within| stands * within))
    }

    /// Adds to `joints` each of its skin's joints' transforms in `pose`, whose nodes stand
    /// where `placed` says: what takes a vertex as modelled to where the joint puts it in the
    /// model. Nothing for an unskinned mesh's.
    pub(crate) fn push_joints(
        &self,
        pose: &Pose,
        placed: impl Fn(usize) -> Affine3,
        joints: &mut Vec<JointRows>,
    ) {
        let Follows::Joints { skin, .. } = &self.follows else {
            return;
        };
        let onto = self.onto(pose);
        let each = skin.joints.iter().zip(&skin.inverse_binds);
        joints.extend(each.map(|(&node, inverse)| {
            rows(&(self.stands(onto.as_deref(), &placed, node) * *inverse))
        }));
    }

    /// Adds to `boxes` the box round what each joint moves of a skinned mesh, in the model,
    /// as `joints`, its skin's transforms, have them. Every vertex is in the boxes of the
    /// joints it follows, so it's posed within the box round them all.
    pub(crate) fn push_boxes(&self, joints: &[JointRows], boxes: &mut Vec<Bounds3>) {
        let Follows::Joints {
            boxes: modelled, ..
        } = &self.follows
        else {
            return;
        };
        boxes.extend(modelled.iter().filter_map(|(joint, modelled)| {
            let joint = joints.get(*joint as usize)?;
            Some(modelled.transformed(&transform_of(joint)))
        }));
    }

    /// The box round a skinned mesh in the model, as `joints`, its skin's transforms, pose
    /// it; `None` for one with no vertices, and for an unskinned mesh's.
    pub(crate) fn bounds(&self, joints: &[JointRows]) -> Option<Bounds3> {
        let Follows::Joints { boxes, .. } = &self.follows else {
            return None;
        };
        let posed = boxes.iter().filter_map(|(joint, modelled)| {
            let joint = joints.get(*joint as usize)?;
            Some(modelled.transformed(&transform_of(joint)))
        });
        posed.reduce(Bounds3::union)
    }
}

impl fmt::Debug for Binding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.follows {
            Follows::Node { node, .. } => f.debug_tuple("Binding::Node").field(node).finish(),
            Follows::Joints { skin, .. } => f
                .debug_struct("Binding::Joints")
                .field("joints", &skin.joints.len())
                .finish_non_exhaustive(),
        }
    }
}

/// The pose a view's posed draws were last worked out for, and where its joints' transforms
/// are among the canvas's: a model's parts are drawn one after another by one pose, which is
/// so worked out once for them all. Kept from frame to frame for what it allocates.
#[derive(Default)]
pub(crate) struct Posing {
    /// The pose's stamp and its skeleton, or 0 for none yet.
    of: (u64, usize),
    /// Where each of its nodes stands in the model.
    placed: Vec<Affine3>,
    /// Each skin drawn by it so far, and where its joints begin among the canvas's.
    skins: Vec<(usize, u32)>,
}

impl Posing {
    /// Forgets the pose, as the canvas forgets its joints.
    pub fn clear(&mut self) {
        self.of = (0, 0);
        self.skins.clear();
    }

    /// Works `pose` out, unless it's the one worked out last.
    pub fn set(&mut self, pose: &Pose) {
        let of = (pose.stamp, pose.skeleton.id());
        if self.of != of {
            self.of = of;
            self.skins.clear();
            pose.place_all(&mut self.placed);
        }
    }

    /// Where each node of the pose last [set](Self::set) stands in the model.
    pub fn placed(&self) -> &[Affine3] {
        &self.placed
    }

    /// Where the joints of `binding`'s skin, in `pose`, the one last [set](Self::set), begin
    /// among `joints`, and how many they are: added to them, unless a part with the same skin
    /// was drawn by this pose already. `None` for an unskinned mesh's binding.
    pub fn joints_of(
        &mut self,
        binding: &Binding,
        pose: &Pose,
        joints: &mut Vec<JointRows>,
    ) -> Option<(u32, usize)> {
        let (skin, count) = binding.skin()?;
        if let Some(&(_, first)) = self.skins.iter().find(|(drawn, _)| *drawn == skin) {
            return Some((first, count));
        }
        let first = joints.len() as u32;
        let placed = &self.placed;
        binding.push_joints(pose, |node| placed[node], joints);
        self.skins.push((skin, first));
        Some((first, count))
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::{FRAC_1_SQRT_2, FRAC_PI_2};

    use super::*;

    fn near(a: [f32; 3], b: [f32; 3]) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() < 1e-5)
    }

    fn node(name: &str, parent: u32, translation: [f32; 3]) -> SkeletonNode {
        SkeletonNode {
            name: name.into(),
            parent,
            rest: NodePose {
                translation,
                ..NodePose::IDENTITY
            },
        }
    }

    /// A quarter turn about `z`, counter-clockwise seen from `+z`: `x` turns toward `y`.
    const QUARTER_Z: [f32; 4] = [0.0, 0.0, FRAC_1_SQRT_2, FRAC_1_SQRT_2];

    /// An arm: a shoulder a unit up, an elbow a unit along it, a hand a unit along that.
    fn arm() -> Skeleton {
        Skeleton::new(vec![
            node("shoulder", NO_NODE, [0.0, 1.0, 0.0]),
            node("elbow", 0, [1.0, 0.0, 0.0]),
            node("hand", 1, [1.0, 0.0, 0.0]),
            node("", 2, [0.0; 3]),
        ])
    }

    fn track(node: u32, path: Path, step: bool, keys: &[(f32, [f32; 4])]) -> Track {
        Track {
            node,
            path,
            step,
            times: keys.iter().map(|key| key.0).collect(),
            values: keys.iter().map(|key| key.1).collect(),
            tangents: Vec::new(),
        }
    }

    #[test]
    fn a_pose_mixes_from_a_node_down_leaving_the_rest() {
        let arm = arm();
        let mut stretched = arm.rest();
        for node in 0..4 {
            stretched.set_local(
                node,
                NodePose {
                    scale: [3.0; 3],
                    ..stretched.local(node)
                },
            );
        }
        // From the elbow: the elbow, the hand and what's in it, but not the shoulder.
        let mut pose = arm.rest();
        let before = pose.stamp();
        pose.mix_from(&stretched, 0.5, 1);
        let scales: Vec<f32> = (0..4).map(|node| pose.local(node).scale[0]).collect();
        assert_eq!(scales, [1.0, 2.0, 2.0, 2.0]);
        assert_ne!(pose.stamp(), before);
        // From the hand, of another skeleton's pose, by name.
        let other = Skeleton::new(vec![node("hand", NO_NODE, [0.0; 3])]);
        let mut big = other.rest();
        big.set_local(
            0,
            NodePose {
                scale: [5.0; 3],
                ..big.local(0)
            },
        );
        let mut pose = arm.rest();
        pose.mix_from(&big, 1.0, 1);
        let scales: Vec<f32> = (0..4).map(|node| pose.local(node).scale[0]).collect();
        assert_eq!(scales, [1.0, 1.0, 5.0, 1.0]);
    }

    #[test]
    fn a_cubic_spline_runs_along_its_tangents() {
        // From 0 to 1 over two seconds, leaving at 3 a second and arriving still.
        let slide = Track {
            tangents: vec![[[0.0; 4], [3.0, 0.0, 0.0, 0.0]], [[0.0; 4]; 2]],
            ..track(
                0,
                Path::Translation,
                false,
                &[(0.0, [0.0; 4]), (2.0, [1.0, 0.0, 0.0, 0.0])],
            )
        };
        assert_eq!(slide.at(-1.0)[0], 0.0);
        // Halfway, it's past halfway, and it ends where it ends.
        assert_eq!(slide.at(1.0)[0], 1.25);
        assert_eq!(slide.at(2.0)[0], 1.0);
        assert_eq!(slide.at(5.0)[0], 1.0);
        // A turn is made of length 1.
        let turn = Track {
            tangents: vec![[[0.0, 0.0, 1.0, 0.0]; 2]; 2],
            ..track(
                0,
                Path::Rotation,
                false,
                &[(0.0, [0.0, 0.0, 0.0, 1.0]), (1.0, QUARTER_Z)],
            )
        };
        let length: f32 = turn.at(0.5).iter().map(|v| v * v).sum();
        assert!((length - 1.0).abs() < 1e-6, "{length}");
    }

    #[test]
    fn a_node_is_scaled_then_turned_then_moved() {
        let pose = NodePose {
            translation: [1.0, 2.0, 3.0],
            rotation: QUARTER_Z,
            scale: [2.0; 3],
        };
        let transform = pose.transform();
        assert!(near(transform.apply([1.0, 0.0, 0.0]), [1.0, 4.0, 3.0]));
        assert!(near(
            transform.apply_vector([0.0, 1.0, 0.0]),
            [-2.0, 0.0, 0.0]
        ));
        assert_eq!(NodePose::IDENTITY.transform(), Affine3::IDENTITY);
    }

    #[test]
    fn a_pose_places_each_node_with_those_above_it() {
        let arm = arm();
        assert_eq!(arm.node_count(), 4);
        assert_eq!(arm.find("hand"), Some(2));
        assert_eq!(arm.find("foot"), None);
        assert_eq!(arm.find(""), None, "a node with no name is found by none");
        assert_eq!(
            (arm.name(1), arm.parent(1), arm.parent(0)),
            ("elbow", Some(0), None)
        );
        let mut pose = arm.rest();
        assert!(near(
            pose.node("hand").unwrap().translation,
            [2.0, 1.0, 0.0]
        ));
        assert!(pose.node("foot").is_none());
        // Bent a quarter turn at the elbow, the hand is above it.
        pose.set_local(
            1,
            NodePose {
                rotation: QUARTER_Z,
                ..pose.local(1)
            },
        );
        assert!(near(pose.placed(2).translation, [1.0, 2.0, 0.0]));
        let mut all = Vec::new();
        pose.place_all(&mut all);
        for (node, placed) in all.iter().enumerate() {
            assert_eq!(*placed, pose.placed(node), "node {node}");
        }
        pose.reset();
        assert_eq!(pose, arm.rest());
    }

    #[test]
    fn a_node_turns_and_moves_in_the_model_whatever_is_above_it() {
        let arm = arm();
        let mut pose = arm.rest();
        // Turned in the model a quarter about `z`, the elbow raises the hand above it, as it
        // would turned so in its parent.
        let stamp = pose.stamp();
        pose.turn(1, [0.0, 0.0, 2.0], FRAC_PI_2);
        assert_ne!(pose.stamp(), stamp, "a pose turned says so");
        assert!(near(pose.placed(2).translation, [1.0, 2.0, 0.0]));
        assert!(near(pose.placed(2).x_axis, [0.0, 1.0, 0.0]));

        // Below a shoulder turned a quarter about `y` and grown twice as large, the elbow turns
        // about the model's `z` all the same, and moves as far as it's asked to.
        let mut pose = arm.rest();
        pose.set_local(
            0,
            NodePose {
                rotation: [0.0, FRAC_1_SQRT_2, 0.0, FRAC_1_SQRT_2],
                scale: [2.0; 3],
                ..pose.local(0)
            },
        );
        let elbow = pose.placed(1).translation;
        assert!(near(elbow, [0.0, 1.0, -2.0]));
        assert!(near(pose.placed(2).translation, [0.0, 1.0, -4.0]));
        pose.turn(1, [0.0, 0.0, 1.0], FRAC_PI_2);
        assert!(
            near(pose.placed(1).translation, elbow),
            "it turns where it stands"
        );
        // The forearm pointed along `-z`, about which it turned: it points so still, but what
        // was up of it now points along `-x`.
        assert!(near(pose.placed(2).translation, [0.0, 1.0, -4.0]));
        assert!(near(pose.placed(1).y_axis, [-2.0, 0.0, 0.0]));
        pose.shift(1, [3.0, 0.0, 0.0]);
        assert!(near(pose.placed(1).translation, [3.0, 1.0, -2.0]));
        assert!(near(pose.placed(2).translation, [3.0, 1.0, -4.0]));

        // Below a mirror, it turns as asked in the model.
        let mut pose = arm.rest();
        pose.set_local(
            0,
            NodePose {
                scale: [-1.0, 1.0, 1.0],
                ..pose.local(0)
            },
        );
        assert!(near(pose.placed(2).translation, [-2.0, 1.0, 0.0]));
        pose.turn(1, [0.0, 0.0, 1.0], FRAC_PI_2);
        assert!(near(pose.placed(2).translation, [-1.0, 0.0, 0.0]));

        // Nothing turns about no axis, or below a node scaled to nothing.
        let before = pose.clone();
        pose.turn(1, [0.0; 3], 1.0);
        assert_eq!(pose, before);
        pose.set_local(
            0,
            NodePose {
                scale: [0.0; 3],
                ..pose.local(0)
            },
        );
        let flat = pose.clone();
        pose.turn(1, [0.0, 0.0, 1.0], 1.0);
        pose.shift(1, [1.0, 0.0, 0.0]);
        assert_eq!(pose, flat);
    }

    #[test]
    fn a_clip_holds_its_first_key_before_it_steps_or_runs_between_and_holds_its_last() {
        let arm = arm();
        let slide = [
            (1.0, [0.0, 1.0, 0.0, 0.0]),
            (2.0, [4.0, 1.0, 0.0, 0.0]),
            (3.0, [4.0, 5.0, 0.0, 0.0]),
        ];
        let turn = [(0.0, NodePose::IDENTITY.rotation), (2.0, QUARTER_Z)];
        let grow = [(0.0, [1.0, 1.0, 1.0, 0.0]), (4.0, [3.0, 3.0, 3.0, 0.0])];
        let clip = ModelClip::new(
            "wave".into(),
            arm.clone(),
            vec![
                track(0, Path::Translation, false, &slide),
                track(1, Path::Rotation, false, &turn),
                track(2, Path::Scale, true, &grow),
            ],
        );
        assert_eq!((clip.name(), clip.duration()), ("wave", 4.0));
        let mut pose = arm.rest();
        let mut at = |time: f32| {
            pose.sample(&clip, time);
            (pose.local(0).translation, pose.local(2).scale, pose.clone())
        };
        assert_eq!(at(-1.0).0, [0.0, 1.0, 0.0]);
        assert_eq!(at(1.0).0, [0.0, 1.0, 0.0]);
        assert!(near(at(1.25).0, [1.0, 1.0, 0.0]));
        assert!(near(at(2.5).0, [4.0, 3.0, 0.0]));
        assert_eq!(at(99.0).0, [4.0, 5.0, 0.0]);
        // A stepped track holds each key until the next.
        assert_eq!(at(3.9).1, [1.0; 3]);
        assert_eq!(at(4.0).1, [3.0; 3]);
        // Halfway through a quarter turn is an eighth, and the hand goes with the elbow.
        let (.., halfway) = at(1.0);
        let eighth = halfway.local(1).transform().apply_vector([1.0, 0.0, 0.0]);
        assert!(near(eighth, [FRAC_1_SQRT_2, FRAC_1_SQRT_2, 0.0]));
        // What the clip doesn't move is at rest, whatever the pose was.
        pose.set_local(
            3,
            NodePose {
                scale: [9.0; 3],
                ..NodePose::IDENTITY
            },
        );
        pose.sample(&clip, 0.0);
        assert_eq!(pose.local(3), NodePose::IDENTITY);
    }

    #[test]
    fn poses_mix_from_one_to_the_other_and_turns_take_the_shorter_arc() {
        let arm = arm();
        let (mut from, mut to) = (arm.rest(), arm.rest());
        to.set_local(
            1,
            NodePose {
                translation: [3.0, 0.0, 0.0],
                rotation: QUARTER_Z,
                scale: [3.0; 3],
            },
        );
        let unmixed = from.clone();
        from.mix(&to, 0.0);
        assert_eq!(from, unmixed);
        let stamp = from.stamp();
        from.mix(&to, 0.5);
        assert_ne!(from.stamp(), stamp, "a pose changed says so");
        let half = from.local(1);
        assert!(near(half.translation, [2.0, 0.0, 0.0]) && near(half.scale, [2.0; 3]));
        assert!(near(
            half.transform().apply_vector([0.5, 0.0, 0.0]),
            [FRAC_1_SQRT_2, FRAC_1_SQRT_2, 0.0]
        ));
        from.mix(&to, 1.0);
        assert!(near(from.placed(2).translation, to.placed(2).translation));
        // A quaternion and its negative are one turn: mixing them turns nothing.
        let mut same = arm.rest();
        let mut negative = arm.rest();
        negative.set_local(
            0,
            NodePose {
                rotation: [0.0, 0.0, 0.0, -1.0],
                ..negative.local(0)
            },
        );
        same.mix(&negative, 0.5);
        assert!(near(
            same.local(0).transform().apply_vector([1.0, 0.0, 0.0]),
            [1.0, 0.0, 0.0]
        ));
    }

    #[test]
    fn a_skeleton_matches_another_by_its_nodes_names() {
        let arm = arm();
        let other = Skeleton::new(vec![
            node("hand", NO_NODE, [0.0; 3]),
            node("", 0, [0.0; 3]),
            node("shoulder", 0, [5.0, 0.0, 0.0]),
            node("hand", 0, [0.0; 3]),
        ]);
        // The first of a name, and none for a node with no name or one the other lacks.
        assert_eq!(&*arm.onto(&other).named, [2, NO_NODE, 0, NO_NODE]);
        assert!(Arc::ptr_eq(&arm.onto(&other), &arm.onto(&other)), "kept");
        // However many others it's matched with.
        let many: Vec<Skeleton> = (0..20).map(|_| self::arm()).collect();
        let found: Vec<_> = many.iter().map(|wearer| arm.onto(wearer)).collect();
        for (wearer, found) in many.iter().zip(&found) {
            assert!(Arc::ptr_eq(&arm.onto(wearer), found), "kept");
        }
        assert!(Arc::ptr_eq(&arm.onto(&other), &arm.onto(&other)), "kept");
        assert!(arm.is(&arm.clone()) && !arm.is(&other));
        // A clip of the arm moves the other's node of its track's node's name.
        let up = [(0.0, [0.0, 7.0, 0.0, 0.0])];
        let clip = ModelClip::new(
            "".into(),
            arm.clone(),
            vec![
                track(0, Path::Translation, true, &up),
                track(1, Path::Translation, true, &up),
            ],
        );
        // By how far it moves the arm's own from where it's at rest, a unit up, so six more: the
        // other's shoulder stays five along, as its file has it.
        let mut pose = other.rest();
        pose.sample(&clip, 0.0);
        assert_eq!(pose.local(2).translation, [5.0, 6.0, 0.0]);
        assert_eq!(pose.local(0), NodePose::IDENTITY);
        // Its turns are the clip's, and its scales by how far it stretches from rest.
        let grow = [(0.0, [2.0, 3.0, 1.0, 0.0])];
        let turn = [(0.0, QUARTER_Z)];
        let clip = ModelClip::new(
            "".into(),
            arm.clone(),
            vec![
                track(0, Path::Rotation, true, &turn),
                track(0, Path::Scale, true, &grow),
            ],
        );
        // A shoulder twice the arm's at rest is stretched twice as far.
        let mut shoulder = node("shoulder", NO_NODE, [5.0, 0.0, 0.0]);
        shoulder.rest.scale = [2.0; 3];
        let mut stretched = Skeleton::new(vec![shoulder]).rest();
        stretched.sample(&clip, 0.0);
        assert_eq!(stretched.local(0).rotation, QUARTER_Z);
        assert_eq!(stretched.local(0).scale, [4.0, 6.0, 2.0]);
        // A clip of its own sets what it has to the bit.
        let mut arm_pose = arm.rest();
        arm_pose.sample(&clip, 0.0);
        assert_eq!(arm_pose.local(0).scale, [2.0, 3.0, 1.0]);
        // And a pose of the arm moves the other's nodes it has names for.
        let mut bent = arm.rest();
        bent.set_local(
            2,
            NodePose {
                scale: [3.0; 3],
                ..NodePose::IDENTITY
            },
        );
        let mut pose = other.rest();
        pose.mix(&bent, 1.0);
        assert_eq!(pose.local(0).scale, [3.0; 3]);
        assert_eq!(pose.local(3).scale, [3.0; 3]);
        assert_eq!(pose.local(1), NodePose::IDENTITY);
    }

    #[test]
    fn a_skin_follows_a_pose_and_another_skeletons_by_name() {
        let arm = arm();
        // A skin of the elbow and the hand, bound where they are at rest.
        let skin = Arc::new(Skin {
            joints: vec![1, 2],
            inverse_binds: vec![
                Affine3::from_translation([-1.0, -1.0, 0.0]),
                Affine3::from_translation([-2.0, -1.0, 0.0]),
            ],
        });
        let forearm = Bounds3 {
            min: [1.0, 0.9, -0.1],
            max: [2.0, 1.1, 0.1],
        };
        let boxes: Arc<[(u32, Bounds3)]> = Arc::new([(0, forearm)]);
        let binding = Binding::to_joints(arm.clone(), skin, boxes);
        assert_eq!(binding.joint_names().collect::<Vec<_>>(), ["elbow", "hand"]);
        let mut pose = arm.rest();
        let mut posing = Posing::default();
        let mut joints = Vec::new();
        posing.set(&pose);
        assert_eq!(posing.joints_of(&binding, &pose, &mut joints), Some((0, 2)));
        // At rest, every joint leaves a vertex where it was modelled.
        for joint in &joints {
            assert!(near(
                transform_of(joint).apply([1.5, 1.0, 0.0]),
                [1.5, 1.0, 0.0]
            ));
        }
        assert_eq!(binding.bounds(&joints), Some(forearm));
        // Drawn again by the same pose, its joints are the ones it has; another skin's are
        // its own, though the pose is the same.
        assert_eq!(posing.joints_of(&binding, &pose, &mut joints), Some((0, 2)));
        assert_eq!(joints.len(), 2);
        let upper = Arc::new(Skin {
            joints: vec![0],
            inverse_binds: vec![Affine3::IDENTITY],
        });
        let sleeve = Binding::to_joints(arm.clone(), upper, Arc::new([]));
        assert_eq!(posing.joints_of(&sleeve, &pose, &mut joints), Some((2, 1)));
        assert_eq!(posing.joints_of(&binding, &pose, &mut joints), Some((0, 2)));
        joints.truncate(2);
        // Bent at the elbow, the forearm stands up from it, and its joints are new ones.
        pose.set_local(
            1,
            NodePose {
                rotation: QUARTER_Z,
                ..pose.local(1)
            },
        );
        posing.set(&pose);
        assert_eq!(posing.joints_of(&binding, &pose, &mut joints), Some((2, 2)));
        assert!(near(
            transform_of(&joints[2]).apply([2.0, 1.0, 0.0]),
            [1.0, 2.0, 0.0]
        ));
        let bent = binding.bounds(&joints[2..]).unwrap();
        assert!(near(bent.min, [0.9, 1.0, -0.1]) && near(bent.max, [1.1, 2.0, 0.1]));
        let mut boxes = Vec::new();
        binding.push_boxes(&joints[2..], &mut boxes);
        assert_eq!(boxes, [bent]);

        // On a wearer with an elbow and no hand, the elbow goes where the wearer's is, and
        // the hand, which the wearer lacks, hangs from it as it does in its own file, a unit
        // along.
        let wearer = Skeleton::new(vec![node("elbow", NO_NODE, [10.0, 0.0, 0.0])]);
        let mut worn = wearer.rest();
        posing.set(&worn);
        let (first, count) = posing.joints_of(&binding, &worn, &mut joints).unwrap();
        let worn_joints = &joints[first as usize..][..count];
        assert!(near(
            transform_of(&worn_joints[0]).apply([1.0, 1.0, 0.0]),
            [10.0, 0.0, 0.0]
        ));
        assert!(near(
            transform_of(&worn_joints[1]).apply([2.0, 1.0, 0.0]),
            [11.0, 0.0, 0.0]
        ));
        // And turns with it.
        worn.set_local(
            0,
            NodePose {
                rotation: QUARTER_Z,
                ..worn.local(0)
            },
        );
        posing.set(&worn);
        let (first, count) = posing.joints_of(&binding, &worn, &mut joints).unwrap();
        let worn_joints = &joints[first as usize..][..count];
        assert!(near(
            transform_of(&worn_joints[1]).apply([2.0, 1.0, 0.0]),
            [10.0, 1.0, 0.0]
        ));
        // The shoulder, which the wearer lacks, with nothing above it that it has, stays where
        // its own file has it.
        let (first, _) = posing.joints_of(&sleeve, &worn, &mut joints).unwrap();
        assert!(near(
            transform_of(&joints[first as usize]).apply([0.0; 3]),
            [0.0, 1.0, 0.0]
        ));

        // A mesh with no skin goes with the node that places it.
        let held = Binding::to_node(arm.clone(), 2, None);
        assert_eq!(held.skin(), None);
        posing.set(&pose);
        let placed = posing.placed();
        let at = held.node_placed(&pose, |node| placed[node]).unwrap();
        assert!(near(at.translation, [1.0, 2.0, 0.0]));
        assert!(binding.node_placed(&pose, |node| placed[node]).is_none());
        // What places its mesh in the node goes first.
        let within = Affine3::from_translation([0.0, 0.0, 3.0]);
        let held = Binding::to_node(arm.clone(), 2, Some(within));
        let at = held.node_placed(&pose, |node| placed[node]).unwrap();
        assert!(near(at.translation, [1.0, 2.0, 3.0]));
    }
}
