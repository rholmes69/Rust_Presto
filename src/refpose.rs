//! Reference pictures -> poses: the planner's pose table (frame, bone, rotation), its
//! lenient parsing, applying it as keys, and where reference pictures stand in the scene.

use crate::copilot::{find_bone, POSE_GUIDE};
use crate::rig::Character;
use glam::Vec3;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const VIEW_TAGS: &[&str] = &["Front", "Side", "Back", "Top", "Iso"];

/// One cell of the pose table: a bone's rotation (degrees) on a frame.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PoseRow {
    pub frame: f32,
    pub bone: String,
    pub rotation: [f32; 3],
}

pub fn plan_prompt(bones: &[String]) -> String {
    format!(
        r##"You turn descriptions of a character's body in reference pictures into a pose table for a 3D animation app.
Output ONE JSON object: {{"poses":[{{"frame":1,"bone":"UpperArm.R","rotation":[rx,ry,rz]}}, ...]}}
Rotations are degrees, relative to each bone's parent, starting from the rest pose (a T-pose). Use only these bones:
{}
Give a row for every bone that differs from the rest pose in each picture (arms, elbows, legs, knees, spine, head).
Use the frame given for each picture.

{POSE_GUIDE}"##,
        bones.join(", ")
    )
}

pub fn plan_schema() -> Value {
    json!({
        "type": "object",
        "properties": {"poses": {"type": "array", "items": {
            "type": "object",
            "properties": {
                "frame": {"type": "number"},
                "bone": {"type": "string"},
                "rotation": {"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3}
            },
            "required": ["frame", "bone", "rotation"]
        }}},
        "required": ["poses"]
    })
}

fn num(v: &Value) -> Option<f32> {
    v.as_f64().map(|x| x as f32).or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
}

/// Lenient parse of the planner's answer (think blocks, prose around the JSON, strings for numbers).
pub fn parse_rows(text: &str) -> Result<Vec<PoseRow>, String> {
    let t = match text.find("</think>") {
        Some(i) => &text[i + 8..],
        None => text,
    };
    let (a, b) = (t.find('{').ok_or("the planner didn't return JSON")?, t.rfind('}').ok_or("the planner didn't return JSON")?);
    let v: Value = serde_json::from_str(&t[a..=b]).map_err(|e| format!("the planner returned broken JSON: {e}"))?;
    let list = v["poses"].as_array().or_else(|| v["rows"].as_array()).ok_or("the planner returned no poses")?;
    let rows: Vec<PoseRow> = list
        .iter()
        .filter_map(|r| {
            let rot = r["rotation"].as_array()?;
            let g = |i: usize| rot.get(i).and_then(num).unwrap_or(0.0);
            Some(PoseRow {
                frame: num(&r["frame"]).unwrap_or(1.0).round(),
                bone: r["bone"].as_str()?.trim().to_string(),
                rotation: [g(0), g(1), g(2)],
            })
        })
        .filter(|r| !r.bone.is_empty())
        .collect();
    if rows.is_empty() {
        return Err("the planner's pose table was empty".into());
    }
    Ok(rows)
}

/// Pose the character and key every row (joint limits apply). Returns (rows applied, unknown bones).
pub fn apply_rows(ch: &mut Character, rows: &[PoseRow]) -> (usize, Vec<String>) {
    let mut ok = 0;
    let mut unknown = vec![];
    for r in rows {
        let Some(i) = find_bone(ch, &r.bone) else {
            if !unknown.contains(&r.bone) {
                unknown.push(r.bone.clone());
            }
            continue;
        };
        let b = &mut ch.bones[i];
        b.pose[3] = r.rotation[0];
        b.pose[4] = r.rotation[1];
        b.pose[5] = r.rotation[2];
        b.clamp_rotation();
        for k in 3..6 {
            let v = b.pose[k];
            b.curves[k].set_key(r.frame, v);
        }
        ok += 1;
    }
    (ok, unknown)
}

/// Corners (top-left, top-right, bottom-right, bottom-left) of a reference picture plane
/// standing behind a character of height `h` centred at `c` (floor point) for a view tag.
pub fn picture_quad(tag: &str, c: Vec3, h: f32, aspect: f32) -> Option<[Vec3; 4]> {
    let ph = h * 1.15; // a little taller than the character
    let pw = ph / aspect.max(0.05);
    let (a, d) = (pw / 2.0, h * 0.6);
    Some(match tag {
        // seen from the front (-Y): the picture stands behind the character
        "Front" => [c + Vec3::new(-a, d, ph), c + Vec3::new(a, d, ph), c + Vec3::new(a, d, 0.0), c + Vec3::new(-a, d, 0.0)],
        "Back" => [c + Vec3::new(a, -d, ph), c + Vec3::new(-a, -d, ph), c + Vec3::new(-a, -d, 0.0), c + Vec3::new(a, -d, 0.0)],
        // seen from the side (+X): the picture stands at -X
        "Side" => [c + Vec3::new(-d, -a, ph), c + Vec3::new(-d, a, ph), c + Vec3::new(-d, a, 0.0), c + Vec3::new(-d, -a, 0.0)],
        "Top" => [c + Vec3::new(-a, a, 0.0), c + Vec3::new(a, a, 0.0), c + Vec3::new(a, -a, 0.0), c + Vec3::new(-a, -a, 0.0)],
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::templates;

    #[test]
    fn parses_and_applies_a_pose_table() {
        let text = r#"<think>arms</think>Here: {"poses":[
            {"frame":1,"bone":"UpperArm.R","rotation":[0,"80",0]},
            {"frame":12,"bone":"right elbow","rotation":[0,0,90]},
            {"frame":12,"bone":"Shin.L","rotation":[-40,0,0]},
            {"frame":12,"bone":"Tail","rotation":[1,2,3]},
            {"bone":"","rotation":[1,1,1]}
        ]}"#;
        let rows = parse_rows(text).unwrap();
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0].rotation, [0.0, 80.0, 0.0]);
        let mut pip = templates::pip();
        let (n, unknown) = apply_rows(&mut pip, &rows);
        assert_eq!((n, unknown), (3, vec!["Tail".to_string()]));
        let elbow = pip.find("LowerArm.R").unwrap();
        assert_eq!(pip.bones[elbow].curves[5].eval(12.0), Some(90.0));
        let knee = pip.find("Shin.L").unwrap();
        assert_eq!(pip.bones[knee].curves[3].eval(12.0), Some(0.0), "the knee limit stops a backwards bend");
        assert!(parse_rows("nothing").is_err());
        assert!(plan_prompt(&["Head".into()]).contains("POSE GUIDE") && plan_schema()["properties"]["poses"].is_object());
    }

    #[test]
    fn pictures_stand_behind_the_character() {
        let q = picture_quad("Front", Vec3::ZERO, 100.0, 1.0).unwrap();
        assert!(q.iter().all(|p| p.y > 0.0), "behind = +Y, away from the front camera");
        assert!((q[0].z - 115.0).abs() < 1e-3 && q[3].z == 0.0);
        let s = picture_quad("Side", Vec3::ZERO, 100.0, 1.0).unwrap();
        assert!(s.iter().all(|p| p.x < 0.0));
        assert!(picture_quad("Iso", Vec3::ZERO, 100.0, 1.0).is_none());
    }
}
