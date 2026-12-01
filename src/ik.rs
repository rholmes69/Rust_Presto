//! Two-bone inverse kinematics (shoulder-elbow-hand, hip-knee-foot): place the end of a
//! limb on a target and the two joints above it turn to reach it, bending towards a pole.

use crate::rig::{euler_quat, Character};
use glam::{EulerRot, Mat4, Quat, Vec3};

/// The (upper, lower) bones of the limb ending at `end`: the end must be a tip (no
/// children) and both segments real limb lengths, so hands and feet qualify but upper
/// arms (which have children) and tiny parts like pupils don't.
pub fn chain(ch: &Character, end: usize) -> Option<(usize, usize)> {
    let e = ch.bones.get(end)?;
    let lower = e.parent?;
    let upper = ch.bones[lower].parent?;
    let is_tip = ch.children(end).next().is_none();
    let long = e.offset.length() >= 5.0 && ch.bones[lower].offset.length() >= 5.0;
    (is_tip && long).then_some((upper, lower))
}

/// Which way the middle joint should bend: knees forward (-Y), elbows back (+Y).
pub fn default_pole(ch: &Character, end: usize) -> Vec3 {
    let name = ch.bones[end].name.to_lowercase();
    if name.contains("hand") || name.contains("arm") || name.contains("wrist") {
        Vec3::Y
    } else {
        -Vec3::Y
    }
}

fn pos(m: &Mat4) -> Vec3 {
    m.w_axis.truncate()
}

fn rot(m: &Mat4) -> Quat {
    m.to_scale_rotation_translation().1.normalize()
}

fn angle(a: Vec3, b: Vec3) -> f32 {
    a.normalize_or_zero().dot(b.normalize_or_zero()).clamp(-1.0, 1.0).acos()
}

/// Turn the limb's upper and lower bones so its end reaches `target` (world). Joint
/// limits are respected. Returns the remaining distance to the target.
pub fn solve(ch: &mut Character, end: usize, target: Vec3, pole: Vec3) -> Option<f32> {
    let (a, b) = chain(ch, end)?;
    let w = ch.world_matrices();
    let (pa, pb, pc) = (pos(&w[a]), pos(&w[b]), pos(&w[end]));
    let (a_gr, b_gr) = (rot(&w[a]), rot(&w[b]));
    let lab = (pb - pa).length();
    let lcb = (pc - pb).length();
    if lab < 1e-4 || lcb < 1e-4 {
        return None;
    }
    let eps = 1e-3;
    let lat = (target - pa).length().clamp((lab - lcb).abs() + eps, lab + lcb - eps);

    // current and wanted angles at the upper joint (A) and the middle joint (B)
    let ac_ab_0 = angle(pc - pa, pb - pa);
    let ba_bc_0 = angle(pa - pb, pc - pb);
    let ac_at_0 = angle(pc - pa, target - pa);
    let ac_ab_1 = ((lcb * lcb - lab * lab - lat * lat) / (-2.0 * lab * lat)).clamp(-1.0, 1.0).acos();
    let ba_bc_1 = ((lat * lat - lab * lab - lcb * lcb) / (-2.0 * lab * lcb)).clamp(-1.0, 1.0).acos();

    // bend plane: keep the current bend, or use the pole when the limb is straight
    let ca = (pc - pa).normalize_or_zero();
    let mut d = (pb - pa) - ca * ca.dot(pb - pa);
    if d.length() < 0.02 * lab {
        d = pole - ca * ca.dot(pole);
    }
    let axis0 = ca.cross(d).normalize_or_zero();
    if axis0 == Vec3::ZERO {
        return None;
    }
    let axis1 = ca.cross(target - pa).normalize_or_zero();
    let r0 = Quat::from_axis_angle(axis0, ac_ab_1 - ac_ab_0);
    let r1 = Quat::from_axis_angle(axis0, ba_bc_1 - ba_bc_0);
    let r2 = if axis1 == Vec3::ZERO { Quat::IDENTITY } else { Quat::from_axis_angle(axis1, ac_at_0) };

    // new world rotations, expressed back in each bone's parent frame
    let a_lr = euler_quat(ch.bones[a].rotation());
    let b_lr = euler_quat(ch.bones[b].rotation());
    let new_a = (a_lr * a_gr.inverse() * (r2 * r0) * a_gr).normalize();
    let new_b = (b_lr * b_gr.inverse() * r1 * b_gr).normalize();
    for (i, q) in [(a, new_a), (b, new_b)] {
        let (z, y, x) = q.to_euler(EulerRot::ZYX);
        let bone = &mut ch.bones[i];
        bone.pose[3] = x.to_degrees();
        bone.pose[4] = y.to_degrees();
        bone.pose[5] = z.to_degrees();
        bone.clamp_rotation();
    }
    Some((pos(&ch.world_matrices()[end]) - target).length())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::templates;

    fn joint(ch: &Character, i: usize) -> Vec3 {
        ch.world_matrices()[i].w_axis.truncate()
    }

    #[test]
    fn legs_reach_and_knees_bend_forward() {
        let mut ch = templates::pip();
        let foot = ch.find("Foot.L").unwrap();
        let knee = ch.find("Shin.L").unwrap();
        let start = joint(&ch, foot);
        let target = start + Vec3::new(0.0, -12.0, 18.0); // lift the foot forward
        let pole = default_pole(&ch, foot);
        let miss = solve(&mut ch, foot, target, pole).unwrap();
        assert!(miss < 0.5, "foot misses by {miss}");
        assert!(joint(&ch, knee).y < -5.0, "knee bends forward (towards -Y): {}", joint(&ch, knee));
        assert!(ch.bones[knee].pose[3] > 0.0, "positive knee bend");
    }

    #[test]
    fn arms_reach_and_out_of_reach_points_straight() {
        let mut ch = templates::pip();
        let hand = ch.find("Hand.R").unwrap();
        let (up, _) = chain(&ch, hand).unwrap();
        let shoulder = joint(&ch, up);
        let target = shoulder + Vec3::new(-20.0, -15.0, 20.0);
        let pole = default_pole(&ch, hand);
        assert!(solve(&mut ch, hand, target, pole).unwrap() < 0.5);
        // far away: the arm straightens and points at it
        let far = shoulder + Vec3::new(0.0, -200.0, 0.0);
        let miss = solve(&mut ch, hand, far, pole).unwrap();
        let dir = (joint(&ch, hand) - shoulder).normalize();
        assert!(dir.dot(-Vec3::Y) > 0.99 && miss > 100.0, "{dir} {miss}");
        assert!(chain(&ch, 0).is_none());
        for not_a_limb_end in ["UpperArm.R", "LowerArm.L", "Pupil.L", "Head", "Thigh.L"] {
            assert!(chain(&ch, ch.find(not_a_limb_end).unwrap()).is_none(), "{not_a_limb_end}");
        }
        for end in ["Hand.L", "Hand.R", "Foot.L", "Foot.R"] {
            assert!(chain(&ch, ch.find(end).unwrap()).is_some(), "{end}");
        }
    }

    #[test]
    fn limits_hold() {
        let mut ch = templates::pip();
        let knee = ch.find("Shin.R").unwrap();
        assert!(ch.bones[knee].limits.is_some());
        ch.bones[knee].pose[3] = -40.0; // knees don't bend backwards
        ch.bones[knee].clamp_rotation();
        assert_eq!(ch.bones[knee].pose[3], 0.0);
    }
}
