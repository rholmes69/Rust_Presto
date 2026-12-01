//! Ready-made characters (Add > Character) and starter scenes with a little animation.

use crate::anim::Interp;
use crate::prims::PartShape::{self, *};
use crate::rig::{Bone, Character, Part, Scene};

const SKIN: [f32; 3] = [0.96, 0.78, 0.64];
const SHIRT: [f32; 3] = [0.20, 0.45, 0.85];
const PANTS: [f32; 3] = [0.22, 0.24, 0.32];
const SHOE: [f32; 3] = [0.55, 0.25, 0.12];
const WHITE: [f32; 3] = [0.97, 0.97, 0.97];
const DARK: [f32; 3] = [0.08, 0.08, 0.10];

pub struct Template {
    pub name: &'static str,
    pub about: &'static str,
    pub build: fn() -> Character,
}

pub const CHARACTERS: &[Template] = &[
    Template { name: "Pip (biped)", about: "A cartoon person: 21 bones with arms, legs, head and eyes", build: pip },
    Template { name: "Desk lamp", about: "Base, two arms, a shade and a bulb", build: lamp },
    Template { name: "Ball", about: "One bone with squash and stretch", build: ball },
    Template { name: "Dog (quadruped)", about: "Four legs with paws, ears and a two-part tail", build: dog },
    Template { name: "Bird", about: "Round body, wings, beak, tail and two legs", build: bird },
    Template { name: "Robot (biped)", about: "Pip's skeleton with boxy metal parts: Pip's poses and clips fit it", build: robot },
    Template { name: "Snake", about: "A head and an eight-part body chain lying on the floor", build: snake },
];

fn part(shape: PartShape, size: [f32; 3], offset: [f32; 3], rot: [f32; 3], color: [f32; 3]) -> Option<Part> {
    Some(Part::new(shape, size, offset, rot, color))
}

fn add(c: &mut Character, name: &str, parent: Option<&str>, offset: [f32; 3], p: Option<Part>) {
    let parent = parent.and_then(|n| c.find(n));
    c.add_bone(Bone::new(name, None, offset, p), parent);
}

pub fn pip() -> Character {
    let mut c = Character { name: "Pip".into(), bones: vec![], visible: true };
    add(&mut c, "Hips", None, [0.0, 0.0, 60.0], part(Ball, [26.0, 17.0, 15.0], [0.0, 0.0, 0.0], [0.0; 3], PANTS));
    add(&mut c, "Spine", Some("Hips"), [0.0, 0.0, 6.0], part(Capsule, [22.0, 15.0, 22.0], [0.0, 0.0, 10.0], [0.0; 3], SHIRT));
    add(&mut c, "Chest", Some("Spine"), [0.0, 0.0, 19.0], part(Ball, [32.0, 19.0, 22.0], [0.0, 0.0, 8.0], [0.0; 3], SHIRT));
    add(&mut c, "Neck", Some("Chest"), [0.0, 0.0, 18.0], part(Cylinder, [7.0, 7.0, 8.0], [0.0, 0.0, 3.0], [0.0; 3], SKIN));
    add(&mut c, "Head", Some("Neck"), [0.0, 0.0, 7.0], part(Ball, [25.0, 23.0, 27.0], [0.0, 0.0, 12.0], [0.0; 3], SKIN));
    for (side, x) in [("L", 1.0f32), ("R", -1.0)] {
        let s = |n: &str| format!("{n}.{side}");
        add(&mut c, &s("Eye"), Some("Head"), [5.0 * x, -9.5, 15.0], part(Ball, [6.0, 4.0, 7.0], [0.0; 3], [0.0; 3], WHITE));
        add(&mut c, &s("Pupil"), Some(&s("Eye")), [0.0, -1.8, 0.0], part(Ball, [3.0, 1.6, 3.4], [0.0; 3], [0.0; 3], DARK));
        add(&mut c, &s("UpperArm"), Some("Chest"), [17.0 * x, 0.0, 14.0], part(Capsule, [7.0, 7.0, 24.0], [11.0 * x, 0.0, 0.0], [0.0, 90.0, 0.0], SHIRT));
        add(&mut c, &s("LowerArm"), Some(&s("UpperArm")), [23.0 * x, 0.0, 0.0], part(Capsule, [6.0, 6.0, 22.0], [10.5 * x, 0.0, 0.0], [0.0, 90.0, 0.0], SKIN));
        add(&mut c, &s("Hand"), Some(&s("LowerArm")), [21.0 * x, 0.0, 0.0], part(Ball, [9.0, 5.0, 8.0], [4.0 * x, 0.0, 0.0], [0.0; 3], SKIN));
        add(&mut c, &s("Thigh"), Some("Hips"), [8.0 * x, 0.0, -3.0], part(Capsule, [10.0, 10.0, 27.0], [0.0, 0.0, -13.0], [0.0; 3], PANTS));
        add(&mut c, &s("Shin"), Some(&s("Thigh")), [0.0, 0.0, -26.0], part(Capsule, [8.0, 8.0, 25.0], [0.0, 0.0, -12.0], [0.0; 3], PANTS));
        add(&mut c, &s("Foot"), Some(&s("Shin")), [0.0, 0.0, -25.0], part(Box, [9.0, 17.0, 6.0], [0.0, -4.0, -3.0], [0.0; 3], SHOE));
    }
    // joint limits that keep poses believable (degrees, rotate X / Y / Z)
    let lim = |c: &mut Character, bone: &str, l: [[f32; 2]; 3]| {
        if let Some(i) = c.find(bone) {
            c.bones[i].limits = Some(l);
        }
    };
    lim(&mut c, "Head", [[-60.0, 60.0], [-40.0, 40.0], [-80.0, 80.0]]);
    lim(&mut c, "Neck", [[-30.0, 40.0], [-30.0, 30.0], [-60.0, 60.0]]);
    lim(&mut c, "Spine", [[-30.0, 60.0], [-35.0, 35.0], [-45.0, 45.0]]);
    lim(&mut c, "Chest", [[-20.0, 40.0], [-25.0, 25.0], [-35.0, 35.0]]);
    for side in ["L", "R"] {
        lim(&mut c, &format!("Thigh.{side}"), [[-110.0, 45.0], [-45.0, 45.0], [-45.0, 45.0]]);
        lim(&mut c, &format!("Shin.{side}"), [[0.0, 150.0], [-5.0, 5.0], [-5.0, 5.0]]);
        lim(&mut c, &format!("Foot.{side}"), [[-40.0, 50.0], [-20.0, 20.0], [-30.0, 30.0]]);
    }
    lim(&mut c, "LowerArm.L", [[-60.0, 60.0], [-90.0, 30.0], [-150.0, 0.0]]);
    lim(&mut c, "LowerArm.R", [[-60.0, 60.0], [-30.0, 90.0], [0.0, 150.0]]);
    c
}

/// Pip with a friendly wave of the right arm (frames 1-48).
pub fn pip_waving() -> Character {
    let mut c = pip();
    let key = |c: &mut Character, bone: &str, ch: usize, keys: &[(f32, f32)]| {
        let i = c.find(bone).unwrap();
        for (f, v) in keys {
            c.bones[i].curves[ch].set_key(*f, *v);
        }
    };
    // arms down by the sides, the right one rises and waves
    key(&mut c, "UpperArm.L", 4, &[(1.0, 70.0)]);
    key(&mut c, "UpperArm.R", 4, &[(1.0, -70.0), (12.0, 60.0), (40.0, 60.0), (48.0, -70.0)]);
    key(&mut c, "LowerArm.R", 4, &[(1.0, 0.0), (12.0, 40.0), (18.0, 70.0), (24.0, 30.0), (30.0, 70.0), (36.0, 30.0), (40.0, 40.0), (48.0, 0.0)]);
    key(&mut c, "Head", 3, &[(1.0, 0.0), (14.0, -8.0), (36.0, -8.0), (48.0, 0.0)]);
    key(&mut c, "Head", 5, &[(1.0, 0.0), (14.0, -12.0), (36.0, -12.0), (48.0, 0.0)]);
    key(&mut c, "Chest", 4, &[(1.0, 0.0), (18.0, -4.0), (30.0, 3.0), (48.0, 0.0)]);
    c.evaluate(1.0);
    c
}

pub fn dog() -> Character {
    let mut c = Character { name: "Dog".into(), bones: vec![], visible: true };
    let (fur, dark, light) = ([0.62, 0.42, 0.24], [0.12, 0.10, 0.10], [0.85, 0.72, 0.55]);
    add(&mut c, "Body", None, [0.0, 0.0, 34.0], part(Ball, [22.0, 50.0, 22.0], [0.0; 3], [0.0; 3], fur));
    add(&mut c, "Neck", Some("Body"), [0.0, -20.0, 6.0], part(Cylinder, [9.0, 9.0, 14.0], [0.0, -3.0, 5.0], [30.0, 0.0, 0.0], fur));
    add(&mut c, "Head", Some("Neck"), [0.0, -6.0, 11.0], part(Ball, [16.0, 24.0, 15.0], [0.0, -6.0, 2.0], [0.0; 3], light));
    add(&mut c, "Nose", Some("Head"), [0.0, -18.0, 2.0], part(Ball, [5.0, 4.0, 4.0], [0.0; 3], [0.0; 3], dark));
    for (side, x) in [("L", 1.0f32), ("R", -1.0)] {
        let s = |n: &str| format!("{n}.{side}");
        add(&mut c, &s("Ear"), Some("Head"), [6.0 * x, -2.0, 7.0], part(Capsule, [3.0, 6.0, 10.0], [0.0, 0.0, 4.0], [0.0, 15.0 * x, 0.0], fur));
        add(&mut c, &s("Eye"), Some("Head"), [4.0 * x, -14.5, 5.0], part(Ball, [3.5, 2.0, 3.5], [0.0; 3], [0.0; 3], dark));
        for (leg, y) in [("Front", -17.0f32), ("Back", 17.0)] {
            add(&mut c, &s(&format!("{leg}Upper")), Some("Body"), [8.0 * x, y, -6.0], part(Capsule, [7.0, 7.0, 16.0], [0.0, 0.0, -8.0], [0.0; 3], fur));
            add(&mut c, &s(&format!("{leg}Lower")), Some(&s(&format!("{leg}Upper"))), [0.0, 0.0, -14.0], part(Capsule, [6.0, 6.0, 13.0], [0.0, 0.0, -6.5], [0.0; 3], fur));
            add(&mut c, &s(&format!("{leg}Paw")), Some(&s(&format!("{leg}Lower"))), [0.0, 0.0, -12.0], part(Ball, [7.0, 10.0, 4.0], [0.0, -2.0, 0.0], [0.0; 3], light));
        }
    }
    add(&mut c, "Tail1", Some("Body"), [0.0, 23.0, 7.0], part(Capsule, [4.0, 4.0, 12.0], [0.0, 3.9, 4.6], [-40.0, 0.0, 0.0], fur));
    add(&mut c, "Tail2", Some("Tail1"), [0.0, 7.7, 9.2], part(Capsule, [3.0, 3.0, 10.0], [0.0, 3.2, 3.8], [-40.0, 0.0, 0.0], light));
    c
}

pub fn bird() -> Character {
    let mut c = Character { name: "Bird".into(), bones: vec![], visible: true };
    let (body, orange, dark) = ([0.98, 0.82, 0.20], [0.95, 0.50, 0.10], [0.10, 0.10, 0.12]);
    add(&mut c, "Body", None, [0.0, 0.0, 20.0], part(Ball, [20.0, 26.0, 22.0], [0.0; 3], [0.0; 3], body));
    add(&mut c, "Head", Some("Body"), [0.0, -8.0, 10.0], part(Ball, [14.0, 14.0, 14.0], [0.0, 0.0, 5.0], [0.0; 3], body));
    add(&mut c, "Beak", Some("Head"), [0.0, -7.0, 5.0], part(Cone, [5.0, 5.0, 8.0], [0.0, -3.0, 0.0], [90.0, 0.0, 0.0], orange));
    add(&mut c, "Tail", Some("Body"), [0.0, 12.0, 2.0], part(Box, [10.0, 10.0, 2.0], [0.0, 5.0, 0.0], [-20.0, 0.0, 0.0], orange));
    for (side, x) in [("L", 1.0f32), ("R", -1.0)] {
        let s = |n: &str| format!("{n}.{side}");
        add(&mut c, &s("Eye"), Some("Head"), [3.5 * x, -6.0, 7.0], part(Ball, [3.0, 2.0, 3.0], [0.0; 3], [0.0; 3], dark));
        add(&mut c, &s("Wing"), Some("Body"), [10.0 * x, 0.0, 4.0], part(Ball, [3.0, 18.0, 14.0], [2.0 * x, 2.0, -2.0], [0.0; 3], orange));
        add(&mut c, &s("Leg"), Some("Body"), [5.0 * x, 0.0, -8.0], part(Capsule, [3.0, 3.0, 10.0], [0.0, 0.0, -5.0], [0.0; 3], orange));
        add(&mut c, &s("Foot"), Some(&s("Leg")), [0.0, 0.0, -10.0], part(Box, [6.0, 8.0, 2.0], [0.0, -2.0, -1.0], [0.0; 3], orange));
    }
    c
}

/// Pip's skeleton (same bone names) with boxy metal parts.
pub fn robot() -> Character {
    let mut c = pip();
    c.name = "Robot".into();
    let (steel, blue, glow) = ([0.70, 0.72, 0.78], [0.25, 0.45, 0.80], [0.40, 0.95, 1.00]);
    for b in &mut c.bones {
        let Some(p) = &mut b.part else { continue };
        let n = b.name.as_str();
        if n.starts_with("Eye") {
            p.color = glow;
            p.shape = PartShape::Box;
        } else if n.starts_with("Pupil") {
            p.color = blue;
        } else {
            p.shape = match p.shape {
                PartShape::Capsule => PartShape::Cylinder,
                PartShape::Ball => PartShape::Box,
                s => s,
            };
            p.color = if n.contains("Arm") || n.contains("Thigh") || n.contains("Shin") { steel } else { blue };
        }
    }
    c
}

pub fn snake() -> Character {
    let mut c = Character { name: "Snake".into(), bones: vec![], visible: true };
    let (green, dark) = ([0.30, 0.70, 0.30], [0.10, 0.12, 0.10]);
    add(&mut c, "Head", None, [0.0, 0.0, 4.0], part(Ball, [10.0, 13.0, 8.0], [0.0, -2.0, 0.0], [0.0; 3], green));
    for (side, x) in [("L", 1.0f32), ("R", -1.0)] {
        add(&mut c, &format!("Eye.{side}"), Some("Head"), [3.0 * x, -6.0, 3.0], part(Ball, [2.5, 2.0, 2.5], [0.0; 3], [0.0; 3], dark));
    }
    let mut parent = "Head".to_string();
    for i in 1..=8 {
        let name = format!("Body{i}");
        let w = 8.0 - i as f32 * 0.6;
        add(&mut c, &name, Some(&parent), [0.0, 9.0, 0.0], part(Ball, [w, 11.0, w], [0.0, 1.0, (w - 8.0) / 2.0], [0.0; 3], if i % 2 == 0 { green } else { [0.40, 0.78, 0.35] }));
        parent = name;
    }
    c
}

pub fn lamp() -> Character {
    let mut c = Character { name: "Desk lamp".into(), bones: vec![], visible: true };
    let metal = [0.82, 0.84, 0.88];
    add(&mut c, "Base", None, [0.0, 0.0, 2.0], part(Cylinder, [28.0, 28.0, 4.0], [0.0; 3], [0.0; 3], metal));
    add(&mut c, "LowerArm", Some("Base"), [0.0, 0.0, 2.0], part(Capsule, [3.0, 3.0, 40.0], [0.0, 0.0, 20.0], [0.0; 3], metal));
    add(&mut c, "UpperArm", Some("LowerArm"), [0.0, 0.0, 38.0], part(Capsule, [3.0, 3.0, 36.0], [0.0, 0.0, 18.0], [0.0; 3], metal));
    add(&mut c, "Shade", Some("UpperArm"), [0.0, 0.0, 35.0], part(Cone, [20.0, 20.0, 16.0], [0.0, -6.0, 0.0], [-90.0, 0.0, 0.0], [0.90, 0.30, 0.22]));
    add(&mut c, "Bulb", Some("Shade"), [0.0, -12.0, 0.0], part(Ball, [8.0, 8.0, 8.0], [0.0; 3], [0.0; 3], [1.0, 0.95, 0.6]));
    let lo = c.find("LowerArm").unwrap();
    c.bones[lo].pose[3] = -25.0;
    let up = c.find("UpperArm").unwrap();
    c.bones[up].pose[3] = 70.0;
    let sh = c.find("Shade").unwrap();
    c.bones[sh].pose[3] = -20.0;
    c
}

pub fn ball() -> Character {
    let mut c = Character { name: "Ball".into(), bones: vec![], visible: true };
    add(&mut c, "Ball", None, [0.0, 0.0, 12.0], part(Ball, [24.0, 24.0, 24.0], [0.0; 3], [0.0; 3], [0.92, 0.25, 0.25]));
    c
}

/// A ball bouncing in place with squash and stretch (frames 1-24, loops).
pub fn ball_bouncing() -> Character {
    let mut c = ball();
    let b = &mut c.bones[0];
    for (f, v) in [(1.0, 0.0), (13.0, 70.0), (25.0, 0.0)] {
        b.curves[2].set_key(f, v);
    }
    // eased at the top of the arc
    b.curves[2].keys[1].interp = Interp::Auto;
    for (f, sz, sxy) in [(1.0, 0.75, 1.2), (4.0, 1.15, 0.92), (13.0, 1.0, 1.0), (22.0, 1.15, 0.92), (25.0, 0.75, 1.2)] {
        b.curves[8].set_key(f, sz);
        b.curves[6].set_key(f, sxy);
        b.curves[7].set_key(f, sxy);
    }
    c.evaluate(1.0);
    c
}

/// Starter scene shown on first launch.
pub fn starter_scene() -> Scene {
    let mut s = Scene { end: 48, ..Default::default() };
    s.characters.push(pip_waving());
    let mut b = ball_bouncing();
    b.bones[0].offset.x = 55.0;
    b.name = "Ball".into();
    s.characters.push(b);
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn characters_stand_on_the_ground_with_valid_rigs() {
        for t in CHARACTERS {
            let c = (t.build)();
            for (i, b) in c.bones.iter().enumerate() {
                assert!(b.parent.map_or(i == 0, |p| p < i), "{}: {} parent order", t.name, b.name);
                assert_eq!(b.curves.len(), 9);
            }
            // lowest point of all parts is close to the floor
            let w = c.world_matrices();
            let mut lo = f32::INFINITY;
            for (b, m) in c.bones.iter().zip(&w) {
                if let Some(p) = &b.part {
                    let mesh = crate::prims::part_mesh(p.shape, p.size);
                    let (mn, _) = mesh.bbox_transformed(*m * p.local_matrix()).unwrap();
                    lo = lo.min(mn.z);
                }
            }
            assert!(lo.abs() < 3.0, "{} lowest point {lo}", t.name);
        }
        assert_eq!(pip().bones.len(), 21);
    }

    /// `PR_DUMP=scene.pup cargo test dump_characters -- --ignored` writes every template side by side.
    #[test]
    #[ignore]
    fn dump_characters() {
        let mut s = Scene { end: 48, ..Default::default() };
        let mut x = -150.0;
        for t in CHARACTERS {
            let mut c = (t.build)();
            c.bones[0].offset.x += x;
            x += 60.0;
            s.characters.push(c);
        }
        crate::io::save(std::path::Path::new(&std::env::var("PR_DUMP").unwrap()), &s).unwrap();
    }

    #[test]
    fn starter_animations_move() {
        let mut s = starter_scene();
        let hand = s.characters[0].find("Hand.R").unwrap();
        let at = |s: &mut Scene, f: f32| {
            s.evaluate(f);
            (s.characters[0].world_matrices()[hand].w_axis.z, s.characters[1].world_matrices()[0].w_axis.z)
        };
        let (h1, b1) = at(&mut s, 1.0);
        let (h20, b13) = at(&mut s, 13.0);
        assert!(h20 > h1 + 30.0, "the hand rises to wave: {h1} -> {h20}");
        assert!(b13 > b1 + 60.0, "the ball bounces: {b1} -> {b13}");
    }
}
