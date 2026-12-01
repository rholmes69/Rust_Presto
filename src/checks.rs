//! Animation checks run after an AI answer (and on demand): joints past their limits,
//! body parts sinking through the floor, loops that jump, and keys outside the range.
//! Also the routing rules that send quick pose edits to a small fast model, and the
//! OpenRouter cost estimate.

use crate::prims::part_mesh;
use crate::rig::{Character, Scene, CHANNELS};

/// Problems in the scene's animation, one sentence each (empty = all good).
pub fn check_scene(scene: &Scene) -> Vec<String> {
    let mut out = vec![];
    for ch in &scene.characters {
        out.extend(check_character(ch, scene.start, scene.end));
    }
    out
}

pub fn check_character(ch: &Character, start: i32, end: i32) -> Vec<String> {
    let mut out = vec![];
    let who = &ch.name;
    for b in &ch.bones {
        for (k, c) in b.curves.iter().enumerate() {
            // keys outside the frame range never play
            if let Some(key) = c.keys.iter().find(|key| key.frame < start as f32 - 0.01 || key.frame > end as f32 + 0.01) {
                out.push(format!("{who} {} {} has a key on frame {} outside the range {start}-{end}", b.name, CHANNELS[k], key.frame));
            }
            // loops that jump from the last pose back to the first
            if c.cycle && c.keys.len() >= 2 {
                let (a, z) = (c.keys[0].value, c.keys[c.keys.len() - 1].value);
                if (a - z).abs() > 1.0 {
                    out.push(format!("{who} {} {} loops but starts at {a:.0} and ends at {z:.0}, so it jumps; make the first and last keys equal", b.name, CHANNELS[k]));
                }
            }
        }
        // keys past the joint limits
        if let Some(lim) = b.limits {
            for axis in 0..3 {
                let c = &b.curves[3 + axis];
                let (lo, hi) = (lim[axis][0].min(lim[axis][1]), lim[axis][1].max(lim[axis][0]));
                if let Some(key) = c.keys.iter().find(|key| key.value < lo - 0.5 || key.value > hi + 0.5) {
                    out.push(format!(
                        "{who} {} {} is {:.0} on frame {}, past its limit {lo:.0}..{hi:.0}",
                        b.name,
                        CHANNELS[3 + axis],
                        key.value,
                        key.frame
                    ));
                }
            }
        }
    }
    // body parts through the floor, sampled every 2 frames
    let mut c = ch.clone();
    let mut worst: Option<(String, f32, f32)> = None;
    let mut f = start;
    while f <= end {
        c.evaluate(f as f32);
        for (b, w) in c.bones.iter().zip(c.world_matrices()) {
            let Some(p) = &b.part else { continue };
            if let Some((mn, _)) = part_mesh(p.shape, p.size).bbox_transformed(w * p.local_matrix()) {
                if mn.z < -1.5 && worst.as_ref().is_none_or(|x| mn.z < x.1) {
                    worst = Some((b.name.clone(), mn.z, f as f32));
                }
            }
        }
        f += 2;
    }
    if let Some((bone, z, f)) = worst {
        out.push(format!("{who} {bone} sinks {:.0} cm below the floor around frame {f}; raise the hips (Hips tz) or bend less", -z));
    }
    out
}

/// What to send the model for one correction round.
pub fn review_prompt(request: &str, problems: &[String]) -> String {
    let list: String = problems.iter().map(|p| format!("- {p}\n")).collect();
    format!(
        "The request was: {request}\nThe animation you made has these problems:\n{list}\
Send ONLY the commands that fix them (for example animate with corrected keys for the channels named, or pose / \
set_range). Keep everything else as it is."
    )
}

// ------------------------------------------------------------------ routing

const ANIMATE_WORDS: &[&str] = &[
    "animate", "animation", "dance", "walk", "run", "jump", "wave", "waving", "bounce", "cycle", "loop", "seconds",
    "frames", "times", "dancing", "walking", "running", "jumping", "nod", "nods", "shake", "spin", "fly", "flying",
    "add a", "add an", "create", "make a", "build",
];
const POSE_WORDS: &[&str] = &[
    "bend", "rotate", "turn", "raise", "lower", "lift", "tilt", "straighten", "move", "colour", "color", "rename",
    "reset", "key", "more", "less", "higher", "further", "point",
];

/// Quick pose edit (`Some(true)`), new animation (`Some(false)`), or unclear (`None`).
pub fn classify(text: &str) -> Option<bool> {
    let t = format!(" {} ", text.trim().to_lowercase());
    let words = t.split_whitespace().count();
    if words == 0 {
        return None;
    }
    let animate = ANIMATE_WORDS.iter().any(|w| t.contains(&format!(" {w}")));
    let pose = POSE_WORDS.iter().any(|w| t.contains(&format!(" {w}")));
    if animate || words > 25 {
        Some(false)
    } else if pose && words <= 14 {
        Some(true)
    } else {
        None
    }
}

/// Rough USD estimate for one request: ~4 characters per token, ~800 output tokens.
pub fn estimate_cost(prompt_chars: usize, price_in_per_m: f64, price_out_per_m: f64) -> f64 {
    (prompt_chars as f64 / 4.0 * price_in_per_m + 800.0 * price_out_per_m) / 1e6
}

/// "2026-11" for the current month (UTC).
pub fn this_month() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let z = (secs / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y}-{m:02}")
}

pub fn dollars(x: f64) -> String {
    if x == 0.0 {
        "$0".into()
    } else if x < 0.01 {
        format!("${x:.4}")
    } else {
        format!("${x:.2}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::templates;

    #[test]
    fn clean_animation_passes() {
        let s = templates::starter_scene();
        assert!(check_scene(&s).is_empty(), "{:?}", check_scene(&s));
    }

    #[test]
    fn finds_real_mistakes() {
        let mut s = Scene { end: 24, ..Default::default() };
        let mut pip = templates::pip();
        let knee = pip.find("Shin.L").unwrap();
        pip.bones[knee].curves[3].set_key(10.0, -30.0); // knees don't bend backwards
        pip.bones[0].curves[2].set_key(1.0, 0.0);
        pip.bones[0].curves[2].set_key(12.0, -20.0); // hips dropped: feet through the floor
        pip.bones[0].curves[2].set_key(30.0, 0.0); // past the end of the range
        let head = pip.find("Head").unwrap();
        pip.bones[head].curves[5].set_key(1.0, 0.0);
        pip.bones[head].curves[5].set_key(20.0, 40.0);
        pip.bones[head].curves[5].cycle = true; // a loop that jumps
        s.characters.push(pip);
        let p = check_scene(&s);
        let has = |w: &str| p.iter().any(|x| x.contains(w));
        assert!(has("Shin.L Rotate X is -30"), "{p:?}");
        assert!(has("below the floor"), "{p:?}");
        assert!(has("outside the range 1-24"), "{p:?}");
        assert!(has("Head Rotate Z loops"), "{p:?}");
        assert!(review_prompt("wave", &p).contains("ONLY the commands"));
    }

    #[test]
    fn routing_and_cost() {
        assert_eq!(classify("bend the left knee a bit more"), Some(true));
        assert_eq!(classify("turn the head to the left"), Some(true));
        assert_eq!(classify("make Pip dance for 3 seconds"), Some(false));
        assert_eq!(classify("Pip nods twice"), Some(false));
        assert_eq!(classify("a happy pose"), None);
        assert!((estimate_cost(4000, 3.0, 15.0) - 0.015).abs() < 1e-9);
        assert_eq!(dollars(0.0042), "$0.0042");
        assert_eq!(this_month().len(), 7);
    }
}
