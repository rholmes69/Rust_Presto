//! Scene, characters and their skeleton rigs. A character is a tree of bones; each bone
//! has 9 animatable channels (translate, rotate, scale) and an optional body part shape.
//! Units are centimetres, Z is up and characters face -Y (towards the front view).

use crate::anim::FCurve;
use crate::prims::PartShape;
use glam::{EulerRot, Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};

pub const CHANNELS: [&str; 9] = ["Move X", "Move Y", "Move Z", "Rotate X", "Rotate Y", "Rotate Z", "Scale X", "Scale Y", "Scale Z"];
/// Short channel keys used in files and by the Copilot.
pub const CHANNEL_KEYS: [&str; 9] = ["tx", "ty", "tz", "rx", "ry", "rz", "sx", "sy", "sz"];
pub const DEFAULT_POSE: [f32; 9] = [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0];

pub fn channel_index(key: &str) -> Option<usize> {
    let k = key.trim().to_lowercase();
    CHANNEL_KEYS.iter().position(|c| *c == k).or_else(|| CHANNELS.iter().position(|c| c.to_lowercase() == k))
}

/// The visible body part carried by a bone, placed in the bone's frame.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub shape: PartShape,
    pub size: Vec3,
    pub offset: Vec3,
    /// Euler degrees (X, Y, Z) of the part inside the bone frame.
    pub rot: Vec3,
    pub color: [f32; 3],
}

impl Part {
    pub fn new(shape: PartShape, size: [f32; 3], offset: [f32; 3], rot: [f32; 3], color: [f32; 3]) -> Part {
        Part { shape, size: Vec3::from(size), offset: Vec3::from(offset), rot: Vec3::from(rot), color }
    }

    pub fn local_matrix(&self) -> Mat4 {
        Mat4::from_translation(self.offset) * Mat4::from_quat(euler_quat(self.rot))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bone {
    pub name: String,
    /// Index of the parent bone (always lower than this bone's index); None = the root.
    pub parent: Option<usize>,
    /// Rest position of the joint in the parent's frame (for the root: in the world).
    pub offset: Vec3,
    #[serde(default)]
    pub part: Option<Part>,
    /// Current values of the 9 channels (what the viewport shows).
    #[serde(default = "default_pose")]
    pub pose: [f32; 9],
    /// One animation curve per channel.
    #[serde(default = "empty_curves")]
    pub curves: Vec<FCurve>,
    /// Allowed (min, max) degrees for rotate X, Y and Z; None = free.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limits: Option<[[f32; 2]; 3]>,
    /// World spot this limb end is pinned to (IK keeps it there when the body moves).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin: Option<Vec3>,
}

fn default_pose() -> [f32; 9] {
    DEFAULT_POSE
}

fn empty_curves() -> Vec<FCurve> {
    vec![FCurve::default(); 9]
}

impl Bone {
    pub fn new(name: &str, parent: Option<usize>, offset: [f32; 3], part: Option<Part>) -> Bone {
        Bone { name: name.into(), parent, offset: Vec3::from(offset), part, pose: DEFAULT_POSE, curves: empty_curves(), limits: None, pin: None }
    }

    /// Keep the rotate channels inside the joint limits.
    pub fn clamp_rotation(&mut self) {
        if let Some(l) = self.limits {
            for k in 0..3 {
                self.pose[3 + k] = self.pose[3 + k].clamp(l[k][0].min(l[k][1]), l[k][1].max(l[k][0]));
            }
        }
    }

    pub fn rotation(&self) -> Vec3 {
        Vec3::new(self.pose[3], self.pose[4], self.pose[5])
    }

    /// Joint frame relative to the parent: T(offset + move) * R(rotate) * S(scale).
    pub fn local_matrix(&self) -> Mat4 {
        let p = &self.pose;
        Mat4::from_scale_rotation_translation(
            Vec3::new(p[6], p[7], p[8]),
            euler_quat(self.rotation()),
            self.offset + Vec3::new(p[0], p[1], p[2]),
        )
    }

    /// Channels worth keying: rotations always, the root's move channels, and anything changed or animated.
    pub fn key_channels(&self, root: bool) -> Vec<usize> {
        (0..9)
            .filter(|&c| (3..6).contains(&c) || (root && c < 3) || (self.pose[c] - DEFAULT_POSE[c]).abs() > 1e-4 || !self.curves[c].is_empty())
            .collect()
    }

    pub fn has_keys(&self) -> bool {
        self.curves.iter().any(|c| !c.is_empty())
    }

    pub fn keyed_at(&self, frame: f32) -> bool {
        self.curves.iter().any(|c| c.key_at(frame).is_some())
    }
}

/// Euler degrees applied X then Y then Z (rotate order XYZ).
pub fn euler_quat(deg: Vec3) -> Quat {
    Quat::from_euler(EulerRot::ZYX, deg.z.to_radians(), deg.y.to_radians(), deg.x.to_radians())
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Character {
    pub name: String,
    pub bones: Vec<Bone>,
    #[serde(default = "yes")]
    pub visible: bool,
}

fn yes() -> bool {
    true
}

impl Character {
    /// World matrix of every bone's joint frame (parents come first).
    pub fn world_matrices(&self) -> Vec<Mat4> {
        let mut out: Vec<Mat4> = Vec::with_capacity(self.bones.len());
        for b in &self.bones {
            let parent = b.parent.and_then(|p| out.get(p).copied()).unwrap_or(Mat4::IDENTITY);
            out.push(parent * b.local_matrix());
        }
        out
    }

    pub fn find(&self, name: &str) -> Option<usize> {
        let n = name.trim().to_lowercase();
        self.bones.iter().position(|b| b.name.to_lowercase() == n)
    }

    pub fn children(&self, i: usize) -> impl Iterator<Item = usize> + '_ {
        self.bones.iter().enumerate().filter(move |(_, b)| b.parent == Some(i)).map(|(j, _)| j)
    }

    pub fn depth(&self, i: usize) -> usize {
        let mut d = 0;
        let mut p = self.bones[i].parent;
        while let Some(q) = p {
            d += 1;
            p = self.bones[q].parent;
        }
        d
    }

    /// Bones in tree order (each followed by its children), for outliners.
    pub fn tree_order(&self) -> Vec<usize> {
        fn visit(c: &Character, i: usize, out: &mut Vec<usize>) {
            out.push(i);
            for k in c.children(i).collect::<Vec<_>>() {
                visit(c, k, out);
            }
        }
        let mut out = Vec::with_capacity(self.bones.len());
        for (i, b) in self.bones.iter().enumerate() {
            if b.parent.is_none() {
                visit(self, i, &mut out);
            }
        }
        out
    }

    /// The bone and everything below it.
    pub fn subtree(&self, i: usize) -> Vec<usize> {
        let mut out = vec![i];
        let mut k = 0;
        while k < out.len() {
            let cur = out[k];
            out.extend(self.children(cur));
            k += 1;
        }
        out.sort_unstable();
        out
    }

    /// Add a bone under `parent`; returns its index (bones stay parent-before-child).
    pub fn add_bone(&mut self, mut bone: Bone, parent: Option<usize>) -> usize {
        bone.parent = parent;
        bone.name = self.unique_name(&bone.name);
        self.bones.push(bone);
        self.bones.len() - 1
    }

    /// Remove a bone and its children, fixing parent indices. The root can't be removed.
    pub fn remove_bone(&mut self, i: usize) -> bool {
        if i == 0 || i >= self.bones.len() {
            return false;
        }
        let gone = self.subtree(i);
        let mut map = vec![None; self.bones.len()];
        let mut n = 0;
        for (j, m) in map.iter_mut().enumerate() {
            if !gone.contains(&j) {
                *m = Some(n);
                n += 1;
            }
        }
        let old = std::mem::take(&mut self.bones);
        for (j, mut b) in old.into_iter().enumerate() {
            if map[j].is_some() {
                b.parent = b.parent.and_then(|p| map[p]);
                self.bones.push(b);
            }
        }
        true
    }

    pub fn unique_name(&self, base: &str) -> String {
        let base = if base.trim().is_empty() { "Bone" } else { base.trim() };
        let mut name = base.to_string();
        let mut k = 2;
        while self.find(&name).is_some() {
            name = format!("{base} {k}");
            k += 1;
        }
        name
    }

    /// Set every keyed channel to its curve value at `frame`.
    pub fn evaluate(&mut self, frame: f32) {
        for b in &mut self.bones {
            for c in 0..9 {
                if let Some(v) = b.curves.get(c).and_then(|cv| cv.eval(frame)) {
                    b.pose[c] = v;
                }
            }
        }
    }

    pub fn key_frames(&self) -> Vec<f32> {
        let mut f: Vec<f32> = self.bones.iter().flat_map(|b| b.curves.iter().flat_map(|c| c.keys.iter().map(|k| k.frame))).collect();
        f.sort_by(|a, b| a.total_cmp(b));
        f.dedup_by(|a, b| (*a - *b).abs() < 0.01);
        f
    }
}

/// The opposite side's bone name: Arm.L <-> Arm.R, Left <-> Right, _l <-> _r.
pub fn mirror_name(name: &str) -> Option<String> {
    for (a, b) in [(".L", ".R"), (".l", ".r"), ("_L", "_R"), ("_l", "_r"), ("Left", "Right"), ("left", "right")] {
        if let Some(stem) = name.strip_suffix(a) {
            return Some(format!("{stem}{b}"));
        }
        if let Some(stem) = name.strip_suffix(b) {
            return Some(format!("{stem}{a}"));
        }
        if name.contains(a) {
            return Some(name.replacen(a, b, 1));
        }
        if name.contains(b) {
            return Some(name.replacen(b, a, 1));
        }
    }
    None
}

/// A pose seen in a mirror across the character's middle (X = 0): left and right swap.
fn mirror_values(p: [f32; 9]) -> [f32; 9] {
    [-p[0], p[1], p[2], p[3], -p[4], -p[5], p[6], p[7], p[8]]
}

impl Character {
    /// Copy of every bone's current pose, by name (for copy/paste).
    pub fn pose_snapshot(&self) -> Vec<(String, [f32; 9])> {
        self.bones.iter().map(|b| (b.name.clone(), b.pose)).collect()
    }

    /// Paste a pose snapshot onto bones with the same names. Returns how many bones changed.
    pub fn paste_pose(&mut self, pose: &[(String, [f32; 9])]) -> usize {
        let mut n = 0;
        for (name, p) in pose {
            if let Some(i) = self.find(name) {
                self.bones[i].pose = *p;
                self.bones[i].clamp_rotation();
                n += 1;
            }
        }
        n
    }

    /// Swap the left and right sides of the current pose (a turn to the left becomes a turn to the right).
    pub fn mirror_pose(&mut self) {
        let old: Vec<[f32; 9]> = self.bones.iter().map(|b| b.pose).collect();
        for i in 0..self.bones.len() {
            let src = mirror_name(&self.bones[i].name).and_then(|n| self.find(&n)).unwrap_or(i);
            self.bones[i].pose = mirror_values(old[src]);
            self.bones[i].clamp_rotation();
        }
    }

    /// Copy bone `src`'s joint position and body part onto `dst`, mirrored across X = 0.
    pub fn mirror_build(&mut self, src: usize, dst: usize) {
        if src == dst || src >= self.bones.len() || dst >= self.bones.len() {
            return;
        }
        let (off, part) = (self.bones[src].offset, self.bones[src].part.clone());
        let d = &mut self.bones[dst];
        d.offset = Vec3::new(-off.x, off.y, off.z);
        d.part = part.map(|mut p| {
            p.offset.x = -p.offset.x;
            p.rot.y = -p.rot.y;
            p.rot.z = -p.rot.z;
            p
        });
    }

    /// Move every key of `bone` on frame `from` to frame `to` (refused where a key already exists).
    pub fn move_keys(&mut self, bone: usize, from: f32, to: f32) -> bool {
        let Some(b) = self.bones.get_mut(bone) else { return false };
        if (from - to).abs() < 0.01 {
            return true;
        }
        if b.curves.iter().any(|c| c.key_at(from).is_some() && c.key_at(to).is_some()) {
            return false;
        }
        for c in &mut b.curves {
            if let Some(i) = c.key_at(from) {
                let v = c.keys[i].value;
                c.move_key(i, to, v);
            }
        }
        true
    }

    pub fn delete_keys(&mut self, bone: usize, frame: f32) {
        if let Some(b) = self.bones.get_mut(bone) {
            for c in &mut b.curves {
                c.remove_key_at(frame);
            }
        }
    }

    /// Key every animated channel of `bone` on `frame` with the value of its previous key (a hold).
    pub fn hold(&mut self, bone: usize, frame: f32) -> usize {
        let Some(b) = self.bones.get_mut(bone) else { return 0 };
        let mut n = 0;
        for c in &mut b.curves {
            if let Some(prev) = c.keys.iter().rev().find(|k| k.frame < frame - 0.01).map(|k| k.value) {
                c.set_key(frame, prev);
                n += 1;
            }
        }
        n
    }

    /// Stretch (factor > 1) or squeeze the keys `keys` (bone, frame) around frame `pivot`.
    /// Keys are processed so they never pass over each other. Returns the new (bone, frame) list.
    pub fn scale_keys(&mut self, keys: &[(usize, f32)], pivot: f32, factor: f32) -> Vec<(usize, f32)> {
        let mut order: Vec<(usize, f32)> = keys.to_vec();
        // move the keys furthest out first when stretching, nearest first when squeezing
        order.sort_by(|a, b| {
            let (da, db) = ((a.1 - pivot).abs(), (b.1 - pivot).abs());
            if factor >= 1.0 { db.total_cmp(&da) } else { da.total_cmp(&db) }
        });
        let mut out = vec![];
        for (bone, f) in order {
            let to = (pivot + (f - pivot) * factor).round();
            if self.move_keys(bone, f, to) {
                out.push((bone, to));
            } else {
                out.push((bone, f));
            }
        }
        out
    }

    /// Turn looping on or off for every animated curve of the given bones.
    pub fn set_cycle(&mut self, bones: &[usize], on: bool) {
        for &i in bones {
            if let Some(b) = self.bones.get_mut(i) {
                for c in b.curves.iter_mut().filter(|c| !c.is_empty()) {
                    c.cycle = on;
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Scene {
    pub characters: Vec<Character>,
    pub fps: f32,
    pub start: i32,
    pub end: i32,
}

impl Default for Scene {
    fn default() -> Self {
        Scene { characters: vec![], fps: 24.0, start: 1, end: 72 }
    }
}

impl Scene {
    pub fn evaluate(&mut self, frame: f32) {
        for c in &mut self.characters {
            c.evaluate(frame);
        }
    }

    pub fn unique_character_name(&self, base: &str) -> String {
        let mut name = base.to_string();
        let mut k = 2;
        while self.characters.iter().any(|c| c.name.eq_ignore_ascii_case(&name)) {
            name = format!("{base} {k}");
            k += 1;
        }
        name
    }

    pub fn find_character(&self, name: &str) -> Option<usize> {
        let n = name.trim().to_lowercase();
        self.characters.iter().position(|c| c.name.to_lowercase() == n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arm() -> Character {
        let mut c = Character { name: "Arm".into(), bones: vec![], visible: true };
        c.add_bone(Bone::new("Shoulder", None, [0.0, 0.0, 100.0], None), None);
        c.add_bone(Bone::new("Elbow", None, [30.0, 0.0, 0.0], None), Some(0));
        c.add_bone(Bone::new("Hand", None, [25.0, 0.0, 0.0], None), Some(1));
        c.add_bone(Bone::new("Finger", None, [5.0, 0.0, 0.0], None), Some(2));
        c
    }

    fn joint(c: &Character, i: usize) -> Vec3 {
        c.world_matrices()[i].w_axis.truncate()
    }

    #[test]
    fn forward_kinematics() {
        let mut c = arm();
        assert!((joint(&c, 2) - Vec3::new(55.0, 0.0, 100.0)).length() < 1e-4);
        // raise the arm: -90 degrees about Y turns +X into +Z
        c.bones[0].pose[4] = -90.0;
        let h = joint(&c, 2);
        assert!((h - Vec3::new(0.0, 0.0, 155.0)).length() < 1e-3, "{h}");
        // bend the elbow back down; the hand follows
        c.bones[1].pose[4] = 90.0;
        let h = joint(&c, 2);
        assert!((h - Vec3::new(25.0, 0.0, 130.0)).length() < 1e-3, "{h}");
        // moving and scaling the root carries everything
        c.bones[0].pose = DEFAULT_POSE;
        c.bones[1].pose = DEFAULT_POSE;
        c.bones[0].pose[0] = 10.0;
        c.bones[0].pose[6] = 2.0;
        assert!((joint(&c, 1) - Vec3::new(70.0, 0.0, 100.0)).length() < 1e-4);
    }

    #[test]
    fn editing_bones_keeps_the_tree_valid() {
        let mut c = arm();
        let extra = c.add_bone(Bone::new("Hand", None, [0.0, 0.0, 5.0], None), Some(1));
        assert_eq!(c.bones[extra].name, "Hand 2");
        assert_eq!(c.subtree(1), vec![1, 2, 3, 4]);
        assert_eq!(c.tree_order(), vec![0, 1, 2, 3, 4]);
        assert!(c.remove_bone(2)); // Hand + Finger
        assert_eq!(c.bones.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(), vec!["Shoulder", "Elbow", "Hand 2"]);
        assert_eq!(c.bones[2].parent, Some(1));
        assert!(!c.remove_bone(0), "root stays");
        assert_eq!(c.depth(2), 2);
        assert_eq!(channel_index("rz"), Some(5));
        assert_eq!(channel_index("Scale Y"), Some(7));
    }

    #[test]
    fn mirroring_and_pose_clipboard() {
        assert_eq!(mirror_name("UpperArm.L").as_deref(), Some("UpperArm.R"));
        assert_eq!(mirror_name("hand_r").as_deref(), Some("hand_l"));
        assert_eq!(mirror_name("LeftEye").as_deref(), Some("RightEye"));
        assert_eq!(mirror_name("Head"), None);
        let mut c = crate::templates::pip_waving();
        c.evaluate(20.0);
        let (l, r) = (c.find("UpperArm.L").unwrap(), c.find("UpperArm.R").unwrap());
        let (head, r_ry) = (c.find("Head").unwrap(), c.bones[r].pose[4]);
        let head_rz = c.bones[head].pose[5];
        c.mirror_pose();
        assert!((c.bones[l].pose[4] + r_ry).abs() < 1e-4, "left arm takes the right arm's pose, mirrored");
        assert!((c.bones[head].pose[5] + head_rz).abs() < 1e-4, "a head turn flips");
        let snap = c.pose_snapshot();
        let mut other = crate::templates::pip();
        assert_eq!(other.paste_pose(&snap), other.bones.len());
        assert_eq!(other.bones[l].pose, c.bones[l].pose);
    }

    #[test]
    fn symmetric_building() {
        let mut c = crate::templates::pip();
        let (l, r) = (c.find("Hand.L").unwrap(), c.find("Hand.R").unwrap());
        c.bones[l].offset.x = 30.0;
        c.bones[l].part.as_mut().unwrap().size.x = 15.0;
        c.mirror_build(l, r);
        assert_eq!(c.bones[r].offset.x, -30.0);
        assert_eq!(c.bones[r].part.as_ref().unwrap().size.x, 15.0);
        assert_eq!(c.bones[r].part.as_ref().unwrap().offset.x, -c.bones[l].part.as_ref().unwrap().offset.x);
    }

    #[test]
    fn retiming_keys() {
        let mut c = arm();
        for f in [1.0, 10.0, 20.0] {
            c.bones[1].curves[5].set_key(f, f);
            c.bones[1].curves[3].set_key(f, -f);
        }
        assert!(c.move_keys(1, 10.0, 12.0));
        assert!(!c.move_keys(1, 12.0, 20.0), "can't land on another key");
        assert_eq!(c.bones[1].curves[5].keys.iter().map(|k| k.frame).collect::<Vec<_>>(), vec![1.0, 12.0, 20.0]);
        // twice as slow around frame 1
        let out = c.scale_keys(&[(1, 12.0), (1, 20.0)], 1.0, 2.0);
        assert_eq!(c.bones[1].curves[3].keys.iter().map(|k| k.frame).collect::<Vec<_>>(), vec![1.0, 23.0, 39.0]);
        assert_eq!(out.len(), 2);
        assert_eq!(c.hold(1, 30.0), 2);
        assert_eq!(c.bones[1].curves[5].eval(30.0), Some(10.0), "the hold repeats the previous key (frame 23, value 10)");
        c.delete_keys(1, 30.0);
        assert!(c.bones[1].curves[5].key_at(30.0).is_none());
        c.set_cycle(&[1], true);
        assert!(c.bones[1].curves[5].cycle && !c.bones[0].curves[5].cycle);
    }

    #[test]
    fn evaluation_follows_curves_only_where_keyed() {
        let mut c = arm();
        c.bones[1].curves[5].set_key(1.0, 0.0);
        c.bones[1].curves[5].set_key(11.0, 40.0);
        c.bones[1].pose[3] = 7.0; // unkeyed channel keeps the posed value
        c.evaluate(11.0);
        assert_eq!(c.bones[1].pose[5], 40.0);
        assert_eq!(c.bones[1].pose[3], 7.0);
        assert_eq!(c.key_frames(), vec![1.0, 11.0]);
        assert!(c.bones[1].keyed_at(11.0) && !c.bones[1].keyed_at(5.0));
    }
}
