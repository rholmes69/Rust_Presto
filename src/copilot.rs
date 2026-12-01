//! AI Copilot command language for Puppeteer RS: the JSON the models answer with, the
//! prompt that teaches it (units, axes, a pose guide), a description of the scene, and
//! `apply`, which carries out one command on the scene.

use crate::rig::{channel_index, Bone, Character, Part, Scene, CHANNELS, CHANNEL_KEYS, DEFAULT_POSE};
use crate::anim::Interp;
use crate::prims::PartShape;
use crate::templates;
use glam::Vec3;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Command {
    pub action: String,
    /// Character name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bone: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// add_character: pip, lamp, ball (or "pip waving", "bouncing ball").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotation: Option<Value>,
    #[serde(default, alias = "move", skip_serializing_if = "Option::is_none")]
    pub translate: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<Value>,
    /// animate: [[frame, value], ...]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keys: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fps: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interp: Option<String>,
    /// pose: "add" = relative to the current pose (default: absolute).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<String>,
}

impl Command {
    pub fn new(action: &str) -> Self {
        Self { action: action.into(), ..Default::default() }
    }
}

pub const ACTIONS: &[&str] = &[
    "add_character", "delete_character", "rename", "pose", "key", "animate", "clear_keys", "reset_pose", "set_frame",
    "set_range", "set_color", "add_bone", "play", "stop", "view", "undo", "redo", "chat",
];

pub fn command_schema() -> Value {
    let v3 = json!({"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 3});
    json!({
        "type": "object",
        "properties": {
            "reply": {"type": "string"},
            "commands": {"type": "array", "items": {
                "type": "object",
                "properties": {
                    "action": {"type": "string", "enum": ACTIONS},
                    "target": {"type": "string"},
                    "bone": {"type": "string"},
                    "name": {"type": "string"},
                    "template": {"type": "string"},
                    "position": v3,
                    "rotation": v3,
                    "translate": v3,
                    "scale": v3,
                    "frame": {"type": "number"},
                    "keys": {"type": "array", "items": {"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2}},
                    "channel": {"type": "string", "enum": CHANNEL_KEYS},
                    "start": {"type": "number"},
                    "end": {"type": "number"},
                    "fps": {"type": "number"},
                    "color": {"type": "string"},
                    "parent": {"type": "string"},
                    "shape": {"type": "string", "enum": ["box", "ball", "cylinder", "capsule", "cone"]},
                    "size": v3,
                    "interp": {"type": "string", "enum": ["smooth", "linear", "step"]},
                    "mode": {"type": "string", "enum": ["set", "add"]},
                    "view": {"type": "string", "enum": ["front", "side", "top", "perspective", "fit"]}
                },
                "required": ["action"]
            }}
        },
        "required": ["reply", "commands"]
    })
}

pub fn system_prompt(scene: &str) -> String {
    format!(
        r##"You are the AI copilot inside "Puppeteer RS", a 3D character animation app. Turn the user's request into
editor commands. Answer with ONE JSON object: {{"reply": "<one friendly sentence>", "commands": [ ... ]}}.

WORLD: centimetres, Z is up, the floor is z = 0. Characters face -Y (towards the viewer in the front view); a
character's LEFT is +X. Time is in frames (24 fps unless the scene says otherwise; 2 seconds = 48 frames).

RIG: each character is a tree of bones. Every bone has 9 channels: tx ty tz (move, cm), rx ry rz (rotate, degrees),
sx sy sz (scale, 1 = normal). Rotations are relative to the parent bone. Only the root (Hips) usually moves.

{guide}

COMMANDS (one JSON object each, "action" plus only the fields it needs):
- add_character: template (pip | robot | dog | bird | snake | lamp | ball | "pip waving" | "bouncing ball"), name,
  position [x, y]. The robot has Pip's bones, so Pip's pose guide fits it.
- pose: target (character), bone, rotation [rx, ry, rz] and/or translate [tx, ty, tz] and/or scale [sx, sy, sz];
  mode "add" changes relative to the current pose. Add "frame" to also set keys there.
- key: target, optional bone (no bone = every bone), frame (default: current frame). Records the current pose.
- animate: target, bone, channel (tx..sz), keys [[frame, value], ...]; interp smooth (default) | linear | step.
  This is the best way to animate: give each moving channel its own keys, and make loops start and end equal.
  Ready-made animations: {{"action":"animate","target":"Pip","template":"pip waving"}} (a wave) or "bouncing ball".
- clear_keys: target, optional bone.   reset_pose: target, optional bone.
- set_frame: frame.   set_range: start, end, optional fps.   play.   stop.
- set_color: target, bone, color (name or #rrggbb).   rename: target, optional bone, name.
- add_bone: target, parent (bone), name, position [x, y, z] (joint relative to the parent), shape
  (box | ball | cylinder | capsule | cone), size [x, y, z], color.
- delete_character: target.   view: front | side | top | perspective | fit.   undo.   redo.
- chat: the user only asked a question; answer in reply and send no other commands.
Animate with clear poses ("key poses") a few frames apart and hold important poses for a few frames. Use the exact
bone and character names from CURRENT SCENE. After animating, set_range to cover the keys and add {{"action":"play"}}.

CURRENT SCENE:
{scene}"##,
        guide = POSE_GUIDE
    )
}

/// How Pip's joints turn: shared by the Copilot and the pictures-to-poses planner.
pub const POSE_GUIDE: &str = r##"POSE GUIDE for Pip (rest pose = T-pose, arms straight out to the sides):
- UpperArm.L / UpperArm.R  ry = raise/lower: arms down by the sides = L 70, R -70; straight up = L -80, R 80.
  rz = aim horizontally: 0 = out to the side, forward = L -90 / R 90, backward = L 60 / R -60.
- LowerArm.L / LowerArm.R  rz bends the elbow forward: L -90 / R 90 (0 = straight). ry bends it up: L -60 / R 60.
- Thigh.L / Thigh.R  rx swings the leg: forward = negative (-40 = step), back = positive. rz turns the leg out.
- Shin.L / Shin.R  rx = knee bend, positive (0 straight, 90 = sitting). Foot rx tips the toes (negative = toes up).
- Spine / Chest  rx = bend forward (positive) or back (negative); rz = twist; ry = lean sideways.
- Neck / Head  rx = nod down (positive) / look up (negative); rz = turn (positive = to the character's left);
  ry = tilt the head sideways.
- Hips (root)  tx/ty/tz = move the whole character (tz -10 = crouch, tz 20 = jump); rz = turn the whole body
  (positive = to its left). Characters other than Pip: read their bones from CURRENT SCENE."##;

pub const EXAMPLE2_REQUEST: &str = "Pip nods his head twice";
pub const EXAMPLE2_ANSWER: &str = r#"{"reply":"Pip nods twice.","commands":[{"action":"animate","target":"Pip","bone":"Head","channel":"rx","keys":[[1,0],[6,20],[12,0],[18,20],[24,0]]},{"action":"play"}]}"#;
pub const EXAMPLE_REQUEST: &str = "make Pip raise both arms and put them down again over one second";
pub const EXAMPLE_ANSWER: &str = r#"{"reply":"Pip throws both arms up and lowers them again.","commands":[{"action":"animate","target":"Pip","bone":"UpperArm.L","channel":"ry","keys":[[1,70],[12,-80],[24,70]]},{"action":"animate","target":"Pip","bone":"UpperArm.R","channel":"ry","keys":[[1,-70],[12,80],[24,-70]]},{"action":"set_range","start":1,"end":24},{"action":"play"}]}"#;

fn num(v: &Option<Value>) -> Option<f32> {
    match v.as_ref()? {
        Value::Number(n) => n.as_f64().map(|x| x as f32),
        Value::String(s) => s.trim().parse().ok(),
        Value::Array(a) => a.first().and_then(|x| x.as_f64()).map(|x| x as f32),
        _ => None,
    }
}

// ------------------------------------------------------------------ scene description

pub fn describe_scene(scene: &Scene, frame: f32, selected: Option<(usize, usize)>) -> String {
    let mut s = format!(
        "Frame {} of {}..{} at {} fps.\n",
        frame.round(),
        scene.start,
        scene.end,
        scene.fps
    );
    if scene.characters.is_empty() {
        s.push_str("(no characters yet)\n");
    }
    for (ci, ch) in scene.characters.iter().enumerate() {
        let worlds = ch.world_matrices();
        let root = worlds.first().map(|m| m.w_axis.truncate()).unwrap_or_default();
        s += &format!(
            "Character \"{}\"{} at ({:.0}, {:.0}), {} bones{}:\n",
            ch.name,
            if ch.visible { "" } else { " (hidden)" },
            root.x,
            root.y,
            ch.bones.len(),
            if selected.is_some_and(|x| x.0 == ci) { " [selected character]" } else { "" }
        );
        for bi in ch.tree_order() {
            let b = &ch.bones[bi];
            let p = worlds[bi].w_axis.truncate();
            let mut line = format!("  - {}", b.name);
            if let Some(par) = b.parent {
                line += &format!(" (child of {})", ch.bones[par].name);
            }
            line += &format!(" joint at ({:.0}, {:.0}, {:.0})", p.x, p.y, p.z);
            let changed: Vec<String> = (0..9)
                .filter(|&c| (b.pose[c] - DEFAULT_POSE[c]).abs() > 0.05)
                .map(|c| format!("{}={:.1}", CHANNEL_KEYS[c], b.pose[c]))
                .collect();
            if !changed.is_empty() {
                line += &format!(", pose {}", changed.join(" "));
            }
            let keyed: Vec<String> = (0..9)
                .filter(|&c| !b.curves[c].is_empty())
                .map(|c| {
                    let fr: Vec<String> = b.curves[c].keys.iter().map(|k| format!("{}", k.frame)).collect();
                    format!("{}@{}", CHANNEL_KEYS[c], fr.join(","))
                })
                .collect();
            if !keyed.is_empty() {
                line += &format!(", keys {}", keyed.join(" "));
            }
            if selected == Some((ci, bi)) {
                line += " [selected]";
            }
            s += &line;
            s.push('\n');
        }
    }
    s
}

// ------------------------------------------------------------------ applying commands

#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    None,
    Frame(f32),
    Play(bool),
    View(String),
    Undo,
    Redo,
}

/// What a command refers to when it doesn't say.
#[derive(Default, Debug, Clone)]
pub struct Ctx {
    pub frame: f32,
    /// Character and bone the user has selected (or the last command used).
    pub character: Option<usize>,
    pub bone: Option<usize>,
}

pub fn is_mutating(action: &str) -> bool {
    !matches!(action, "set_frame" | "play" | "stop" | "view" | "undo" | "redo" | "chat")
}

fn norm(s: &str) -> String {
    s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}

/// Character by name (exact, then partial), else the context's, else the only one.
fn find_character(scene: &Scene, ctx: &Ctx, name: Option<&str>) -> Result<usize, String> {
    if let Some(n) = name.map(str::trim).filter(|n| !n.is_empty()) {
        let k = norm(n);
        if let Some(i) = scene.characters.iter().position(|c| norm(&c.name) == k) {
            return Ok(i);
        }
        if let Some(i) = scene.characters.iter().position(|c| norm(&c.name).contains(&k) || k.contains(&norm(&c.name))) {
            return Ok(i);
        }
        return Err(format!("no character called \"{n}\""));
    }
    if let Some(i) = ctx.character.filter(|i| *i < scene.characters.len()) {
        return Ok(i);
    }
    match scene.characters.len() {
        1 => Ok(0),
        0 => Err("there are no characters yet (add one first)".into()),
        _ => Err("which character? (give \"target\")".into()),
    }
}

/// Bone by name: exact, words like "left elbow", or partial.
pub fn find_bone(ch: &Character, name: &str) -> Option<usize> {
    if let Some(i) = ch.find(name) {
        return Some(i);
    }
    let lower = name.to_lowercase();
    let mut words: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let mut side = "";
    words.retain(|w| match *w {
        "left" | "l" => {
            side = "l";
            false
        }
        "right" | "r" => {
            side = "r";
            false
        }
        "the" | "bone" | "his" | "her" | "its" => false,
        _ => true,
    });
    let base = words.join("");
    let base = match base.as_str() {
        "elbow" | "forearm" | "lowerarm" => "lowerarm",
        "shoulder" | "arm" | "upperarm" => "upperarm",
        "knee" | "shin" | "calf" | "lowerleg" => "shin",
        "leg" | "thigh" | "upperleg" | "hip" if !side.is_empty() => "thigh",
        "wrist" | "hand" => "hand",
        "ankle" | "foot" => "foot",
        "torso" | "back" | "spine" => "spine",
        "body" | "root" | "pelvis" | "hips" | "hip" => "hips",
        other => other,
    }
    .to_string();
    let want = format!("{base}{side}");
    ch.bones
        .iter()
        .position(|b| norm(&b.name) == want)
        .or_else(|| ch.bones.iter().position(|b| norm(&b.name) == base))
        .or_else(|| ch.bones.iter().position(|b| norm(&b.name).starts_with(&want) && !want.is_empty()))
        .or_else(|| (!base.is_empty()).then(|| ch.bones.iter().position(|b| norm(&b.name).contains(&base))).flatten())
}

/// Character and bone for pose-like commands. Small models often put the bone name in
/// "target" or "name" instead of "bone"; accept that when it names a real bone.
fn resolve_bone(scene: &Scene, ctx: &Ctx, c: &Command) -> Result<(usize, usize), String> {
    let target_is_character = c.target.as_deref().is_some_and(|t| find_character(scene, ctx, Some(t)).is_ok());
    let ci = if target_is_character || c.target.is_none() {
        find_character(scene, ctx, c.target.as_deref())?
    } else {
        find_character(scene, ctx, None)?
    };
    let ch = &scene.characters[ci];
    if let Some(b) = c.bone.as_deref().filter(|b| !b.trim().is_empty()) {
        return find_bone(ch, b).map(|bi| (ci, bi)).ok_or_else(|| format!("{} has no bone called \"{b}\"", ch.name));
    }
    for alt in [c.name.as_deref(), if target_is_character { None } else { c.target.as_deref() }].into_iter().flatten() {
        if let Some(bi) = find_bone(ch, alt) {
            return Ok((ci, bi));
        }
    }
    if !target_is_character {
        if let Some(t) = c.target.as_deref() {
            return Err(format!("no character or bone called \"{t}\""));
        }
    }
    bone_index(ch, ctx, ci, None).map(|bi| (ci, bi))
}

fn bone_index(ch: &Character, ctx: &Ctx, ci: usize, name: Option<&str>) -> Result<usize, String> {
    match name.map(str::trim).filter(|n| !n.is_empty()) {
        Some(n) => find_bone(ch, n).ok_or_else(|| format!("{} has no bone called \"{n}\"", ch.name)),
        None => ctx.bone.filter(|_| ctx.character == Some(ci)).filter(|b| *b < ch.bones.len()).ok_or_else(|| "which bone? (give \"bone\")".to_string()),
    }
}

fn parse_keys(v: &Option<Value>) -> Vec<(f32, f32)> {
    let Some(Value::Array(a)) = v else { return vec![] };
    a.iter()
        .filter_map(|k| match k {
            Value::Array(p) => Some((p.first()?.as_f64()? as f32, p.get(1)?.as_f64()? as f32)),
            Value::Object(o) => Some((o.get("frame")?.as_f64()? as f32, o.get("value")?.as_f64()? as f32)),
            _ => None,
        })
        .collect()
}

fn parse_interp(s: Option<&str>) -> Interp {
    match s.map(|s| s.trim().to_lowercase()).as_deref() {
        Some("linear") => Interp::Linear,
        Some("step") | Some("stepped") | Some("hold") => Interp::Step,
        _ => Interp::Auto,
    }
}

fn parse_shape(s: Option<&str>) -> PartShape {
    match s.map(|s| s.trim().to_lowercase()).as_deref() {
        Some("box") | Some("cube") => PartShape::Box,
        Some("cylinder") => PartShape::Cylinder,
        Some("capsule") => PartShape::Capsule,
        Some("cone") => PartShape::Cone,
        _ => PartShape::Ball,
    }
}

/// Carry out one command. Returns a log line and an effect for the app (frame, playback, view).
pub fn apply(scene: &mut Scene, ctx: &mut Ctx, c: &Command) -> Result<(String, Effect), String> {
    let action = c.action.trim().to_lowercase().replace([' ', '-'], "_");
    let frame = num(&c.frame).unwrap_or(ctx.frame).round();
    Ok(match action.as_str() {
        "add_character" | "add" => {
            let t = c.template.as_deref().or(c.shape.as_deref()).unwrap_or("pip").to_lowercase();
            let mut ch = if t.contains("wav") {
                templates::pip_waving()
            } else if t.contains("bounc") {
                templates::ball_bouncing()
            } else if t.contains("lamp") {
                templates::lamp()
            } else if t.contains("ball") {
                templates::ball()
            } else if t.contains("dog") || t.contains("pupp") || t.contains("quadruped") {
                templates::dog()
            } else if t.contains("bird") {
                templates::bird()
            } else if t.contains("robot") {
                templates::robot()
            } else if t.contains("snake") {
                templates::snake()
            } else {
                templates::pip()
            };
            if let Some(p) = vec3(&c.position, 0.0) {
                ch.bones[0].offset.x += p.x;
                ch.bones[0].offset.y += p.y;
            } else if !scene.characters.is_empty() {
                ch.bones[0].offset.x += 60.0 * scene.characters.len() as f32;
            }
            if let Some(n) = c.name.as_deref().filter(|n| !n.trim().is_empty()) {
                ch.name = n.trim().to_string();
            }
            ch.name = scene.unique_character_name(&ch.name);
            let msg = format!("added {} ({} bones)", ch.name, ch.bones.len());
            scene.characters.push(ch);
            ctx.character = Some(scene.characters.len() - 1);
            ctx.bone = None;
            (msg, Effect::None)
        }
        "delete_character" | "remove_character" => {
            let ci = find_character(scene, ctx, c.target.as_deref())?;
            let name = scene.characters.remove(ci).name;
            ctx.character = None;
            ctx.bone = None;
            (format!("deleted {name}"), Effect::None)
        }
        "rename" => {
            let ci = find_character(scene, ctx, c.target.as_deref())?;
            let new = c.name.clone().filter(|n| !n.trim().is_empty()).ok_or("rename needs \"name\"")?;
            let ch = &mut scene.characters[ci];
            if let Some(bn) = c.bone.as_deref() {
                let bi = find_bone(ch, bn).ok_or_else(|| format!("no bone \"{bn}\""))?;
                let old = std::mem::replace(&mut ch.bones[bi].name, new.clone());
                (format!("renamed bone {old} to {new}"), Effect::None)
            } else {
                let old = std::mem::replace(&mut ch.name, new.clone());
                (format!("renamed {old} to {new}"), Effect::None)
            }
        }
        "pose" | "pose_bone" | "rotate" | "set_pose" => {
            let (ci, bi) = resolve_bone(scene, ctx, c)?;
            let add = c.mode.as_deref().is_some_and(|m| m.eq_ignore_ascii_case("add"));
            let keyed = c.frame.is_some();
            let b = &mut scene.characters[ci].bones[bi];
            let mut set = vec![];
            for (field, base) in [(&c.translate, 0usize), (&c.rotation, 3), (&c.scale, 6)] {
                if let Some(v) = vec3(field, f32::NAN) {
                    for k in 0..3 {
                        if v[k].is_finite() {
                            let nv = if add { b.pose[base + k] + v[k] } else { v[k] };
                            b.pose[base + k] = nv;
                            set.push(base + k);
                        }
                    }
                }
            }
            if set.is_empty() {
                return Err("pose needs rotation, translate or scale".into());
            }
            b.clamp_rotation();
            if keyed {
                for &k in &set {
                    let v = b.pose[k];
                    b.curves[k].set_key(frame, v);
                }
            }
            let desc: Vec<String> = set.iter().map(|&k| format!("{}={:.0}", CHANNEL_KEYS[k], b.pose[k])).collect();
            let msg = format!("posed {} {}{}", b.name, desc.join(" "), if keyed { format!(" (keyed on frame {frame})") } else { String::new() });
            ctx.character = Some(ci);
            ctx.bone = Some(bi);
            (msg, if keyed { Effect::Frame(frame) } else { Effect::None })
        }
        "key" | "keyframe" | "set_key" | "insert_keyframe" => {
            let ci = find_character(scene, ctx, c.target.as_deref())?;
            let ch = &mut scene.characters[ci];
            let bones: Vec<usize> = match c.bone.as_deref().filter(|b| !b.trim().is_empty()) {
                Some(n) => vec![find_bone(ch, n).ok_or_else(|| format!("no bone \"{n}\""))?],
                None => (0..ch.bones.len()).collect(),
            };
            for &bi in &bones {
                let b = &mut ch.bones[bi];
                for k in b.key_channels(bi == 0) {
                    let v = b.pose[k];
                    b.curves[k].set_key(frame, v);
                }
            }
            let what = if bones.len() == 1 { ch.bones[bones[0]].name.clone() } else { format!("every bone of {}", ch.name) };
            (format!("keyed {what} on frame {frame}"), Effect::None)
        }
        "animate" | "set_keys" | "apply_preset" if c.keys.is_none() && c.template.is_some() => {
            // a ready-made animation copied onto matching bones (by name)
            let ci = find_character(scene, ctx, c.target.as_deref())?;
            let t = c.template.as_deref().unwrap_or_default().to_lowercase();
            let preset = if t.contains("bounc") || t.contains("ball") { templates::ball_bouncing() } else { templates::pip_waving() };
            let ch = &mut scene.characters[ci];
            let mut n = 0;
            for pb in &preset.bones {
                if !pb.has_keys() {
                    continue;
                }
                if let Some(bi) = ch.find(&pb.name) {
                    for (k, cv) in pb.curves.iter().enumerate() {
                        if !cv.is_empty() {
                            ch.bones[bi].curves[k] = cv.clone();
                            n += 1;
                        }
                    }
                }
            }
            if n == 0 {
                return Err(format!("the {t} animation doesn't fit {} (no matching bones)", ch.name));
            }
            let end = preset.key_frames().last().copied().unwrap_or(24.0).ceil() as i32;
            scene.start = 1;
            scene.end = end.max(24);
            ctx.character = Some(ci);
            (format!("applied the ready-made {t} animation to {} ({n} curves)", scene.characters[ci].name), Effect::None)
        }
        "animate" | "set_keys" => {
            let (ci, bi) = resolve_bone(scene, ctx, c)?;
            let ch_name = c.channel.as_deref().ok_or("animate needs \"channel\" (tx..sz)")?;
            let k = channel_index(ch_name).ok_or_else(|| format!("unknown channel \"{ch_name}\" (use tx ty tz rx ry rz sx sy sz)"))?;
            let keys = parse_keys(&c.keys);
            if keys.is_empty() {
                return Err("animate needs \"keys\": [[frame, value], ...]".into());
            }
            let interp = parse_interp(c.interp.as_deref());
            let b = &mut scene.characters[ci].bones[bi];
            for (f, v) in &keys {
                let i = b.curves[k].set_key(f.round(), *v);
                b.curves[k].keys[i].interp = interp;
            }
            let (lo, hi) = (keys.iter().map(|k| k.0).fold(f32::INFINITY, f32::min), keys.iter().map(|k| k.0).fold(f32::NEG_INFINITY, f32::max));
            if hi > scene.end as f32 {
                scene.end = hi.ceil() as i32;
            }
            if lo < scene.start as f32 {
                scene.start = lo.floor().max(0.0) as i32;
            }
            ctx.character = Some(ci);
            ctx.bone = Some(bi);
            (format!("animated {} {} with {} keys (frames {}-{})", b.name, CHANNELS[k], keys.len(), lo, hi), Effect::None)
        }
        "clear_keys" | "delete_keys" => {
            let ci = find_character(scene, ctx, c.target.as_deref())?;
            let ch = &mut scene.characters[ci];
            let bones: Vec<usize> = match c.bone.as_deref().filter(|b| !b.trim().is_empty()) {
                Some(n) => vec![find_bone(ch, n).ok_or_else(|| format!("no bone \"{n}\""))?],
                None => (0..ch.bones.len()).collect(),
            };
            for &bi in &bones {
                for cv in &mut ch.bones[bi].curves {
                    cv.keys.clear();
                }
            }
            (format!("cleared the keys of {}", if bones.len() == 1 { ch.bones[bones[0]].name.clone() } else { ch.name.clone() }), Effect::None)
        }
        "reset_pose" => {
            let ci = find_character(scene, ctx, c.target.as_deref())?;
            let ch = &mut scene.characters[ci];
            let bones: Vec<usize> = match c.bone.as_deref().filter(|b| !b.trim().is_empty()) {
                Some(n) => vec![find_bone(ch, n).ok_or_else(|| format!("no bone \"{n}\""))?],
                None => (0..ch.bones.len()).collect(),
            };
            for &bi in &bones {
                ch.bones[bi].pose = DEFAULT_POSE;
            }
            (format!("reset the pose of {}", if bones.len() == 1 { ch.bones[bones[0]].name.clone() } else { ch.name.clone() }), Effect::None)
        }
        "set_frame" | "go_to_frame" | "frame" => {
            let f = num(&c.frame).ok_or("set_frame needs \"frame\"")?.round();
            ctx.frame = f;
            (format!("frame {f}"), Effect::Frame(f))
        }
        "set_range" | "range" => {
            if let Some(s) = num(&c.start) {
                scene.start = s.round().max(0.0) as i32;
            }
            if let Some(e) = num(&c.end) {
                scene.end = (e.round() as i32).max(scene.start + 1);
            }
            if let Some(f) = num(&c.fps).filter(|f| *f >= 1.0 && *f <= 120.0) {
                scene.fps = f;
            }
            (format!("range {}-{} at {} fps", scene.start, scene.end, scene.fps), Effect::None)
        }
        "set_color" | "color" => {
            let ci = find_character(scene, ctx, c.target.as_deref())?;
            let col = c.color.as_deref().and_then(parse_color).ok_or("set_color needs a colour name or #rrggbb")?;
            let bi = bone_index(&scene.characters[ci], ctx, ci, c.bone.as_deref())?;
            let b = &mut scene.characters[ci].bones[bi];
            let name = b.name.clone();
            let p = b.part.as_mut().ok_or_else(|| format!("{name} has no body part to colour"))?;
            p.color = col;
            (format!("coloured {name}"), Effect::None)
        }
        "add_bone" => {
            let ci = find_character(scene, ctx, c.target.as_deref())?;
            let ch = &mut scene.characters[ci];
            let parent = match c.parent.as_deref().or(c.bone.as_deref()) {
                Some(n) => find_bone(ch, n).ok_or_else(|| format!("no bone \"{n}\""))?,
                None => 0,
            };
            let pos = vec3(&c.position, 0.0).unwrap_or(Vec3::new(0.0, 0.0, 10.0));
            let size = vec3(&c.size, f32::NAN).map(|s| Vec3::new(s.x, if s.y.is_finite() { s.y } else { s.x }, if s.z.is_finite() { s.z } else { s.x })).unwrap_or(Vec3::splat(8.0));
            let col = c.color.as_deref().and_then(parse_color).unwrap_or([0.85, 0.6, 0.3]);
            let part = Part { shape: parse_shape(c.shape.as_deref()), size, offset: Vec3::ZERO, rot: Vec3::ZERO, color: col };
            let name = c.name.clone().unwrap_or_else(|| "Bone".into());
            let i = ch.add_bone(Bone::new(&name, None, pos.to_array(), Some(part)), Some(parent));
            ctx.character = Some(ci);
            ctx.bone = Some(i);
            (format!("added bone {} under {}", ch.bones[i].name, ch.bones[parent].name), Effect::None)
        }
        "play" => ("playing".into(), Effect::Play(true)),
        "stop" | "pause" => ("stopped".into(), Effect::Play(false)),
        "view" => {
            let v = c.view.clone().unwrap_or_else(|| "fit".into()).to_lowercase();
            (format!("view: {v}"), Effect::View(v))
        }
        "undo" => ("undo".into(), Effect::Undo),
        "redo" => ("redo".into(), Effect::Redo),
        "chat" => (String::new(), Effect::None),
        other => return Err(format!("unknown action \"{other}\"")),
    })
}

// ------------------------------------------------------------------ instant commands

/// Requests simple enough to do without a model.
pub fn parse_simple(text: &str) -> Option<Vec<Command>> {
    let t = text.trim().trim_end_matches(['.', '!']).to_lowercase();
    let one = |a: &str| Some(vec![Command::new(a)]);
    match t.as_str() {
        "play" | "play it" | "play the animation" | "start" => return one("play"),
        "stop" | "pause" | "stop playing" => return one("stop"),
        "undo" | "undo that" => return one("undo"),
        "redo" => return one("redo"),
        "key" | "key it" | "set a key" | "set key" | "keyframe" | "add a keyframe" => return one("key"),
        "reset pose" | "reset the pose" | "rest pose" => return one("reset_pose"),
        "front view" | "side view" | "top view" => {
            let mut c = Command::new("view");
            c.view = Some(t.split(' ').next().unwrap_or("front").into());
            return Some(vec![c]);
        }
        _ => {}
    }
    let words: Vec<&str> = t.split_whitespace().collect();
    if let ["go", "to", "frame", n] | ["frame", n] | ["jump", "to", "frame", n] = words.as_slice() {
        let f: f32 = n.parse().ok()?;
        let mut c = Command::new("set_frame");
        c.frame = Some(json!(f));
        return Some(vec![c]);
    }
    None
}

// ------------------------------------------------------------------ colours and vectors

const COLORS: &[(&str, [u8; 3])] = &[
    ("red", [229, 57, 51]),
    ("dark red", [150, 25, 25]),
    ("orange", [245, 140, 30]),
    ("yellow", [250, 205, 40]),
    ("gold", [212, 175, 55]),
    ("green", [50, 170, 75]),
    ("dark green", [25, 100, 45]),
    ("lime", [140, 200, 50]),
    ("teal", [25, 160, 160]),
    ("cyan", [40, 200, 220]),
    ("light blue", [120, 180, 240]),
    ("sky blue", [110, 180, 235]),
    ("blue", [40, 120, 230]),
    ("navy", [30, 50, 120]),
    ("dark blue", [30, 55, 150]),
    ("purple", [140, 75, 190]),
    ("violet", [150, 90, 210]),
    ("magenta", [220, 50, 180]),
    ("pink", [235, 90, 155]),
    ("brown", [130, 85, 45]),
    ("tan", [210, 180, 140]),
    ("beige", [225, 210, 175]),
    ("white", [242, 242, 242]),
    ("silver", [190, 192, 198]),
    ("light gray", [200, 200, 200]),
    ("light grey", [200, 200, 200]),
    ("gray", [128, 128, 128]),
    ("grey", [128, 128, 128]),
    ("dark gray", [70, 70, 70]),
    ("dark grey", [70, 70, 70]),
    ("black", [30, 30, 30]),
];

pub fn parse_color(s: &str) -> Option<[f32; 3]> {
    let s = s.trim().to_lowercase();
    if let Some(h) = s.strip_prefix('#') {
        let v = |i: usize, n: usize| u8::from_str_radix(&h[i..i + n], 16).ok();
        let rgb = match h.len() {
            6 => [v(0, 2)?, v(2, 2)?, v(4, 2)?],
            3 => [v(0, 1)? * 17, v(1, 1)? * 17, v(2, 1)? * 17],
            _ => return None,
        };
        return Some(rgb.map(|c| c as f32 / 255.0));
    }
    let s = s.replace('_', " ");
    COLORS
        .iter()
        .find(|(n, _)| *n == s)
        .or_else(|| COLORS.iter().filter(|(n, _)| s.contains(n)).max_by_key(|(n, _)| n.len()))
        .map(|(_, c)| c.map(|x| x as f32 / 255.0))
}

/// Lenient vec3: `[x,y,z]`, `[x,y]` (z = fill), or a single number (uniform).
pub fn vec3(v: &Option<Value>, fill: f32) -> Option<Vec3> {
    match v.as_ref()? {
        Value::Number(n) => Some(Vec3::splat(n.as_f64()? as f32)),
        Value::Array(a) => {
            let g = |i: usize| a.get(i).and_then(|x| x.as_f64()).map(|x| x as f32);
            let x = g(0)?;
            Some(Vec3::new(x, g(1).unwrap_or(fill), g(2).unwrap_or(fill)))
        }
        _ => None,
    }
}

// ------------------------------------------------------------------ streaming

// ------------------------------------------------------------------ streaming

#[derive(Deserialize)]
struct AiOut {
    #[serde(default)]
    reply: String,
    #[serde(default)]
    commands: Vec<Value>,
}

/// Incremental parser for a streamed `{"reply": "...", "commands": [ {...}, ... ]}`.
/// Yields the reply text as it grows and each command the moment its closing brace arrives.
#[derive(Default)]
pub struct StreamParser {
    pub buf: String,
    scanned: usize,
    in_string: bool,
    escape: bool,
    depth: i32,
    cmds_start: Option<usize>,
    obj_start: Option<usize>,
    pub emitted: usize,
}

impl StreamParser {
    pub fn push(&mut self, chunk: &str) -> Vec<Command> {
        self.buf.push_str(chunk);
        let mut out = vec![];
        if self.cmds_start.is_none() {
            if let Some(k) = find_key(&self.buf, "commands") {
                if let Some(b) = self.buf[k..].find('[') {
                    self.cmds_start = Some(k + b + 1);
                    self.scanned = k + b + 1;
                }
            }
        }
        if self.cmds_start.is_none() {
            return out;
        }
        let bytes = self.buf.as_bytes();
        let mut i = self.scanned;
        while i < bytes.len() {
            let c = bytes[i];
            if self.in_string {
                if self.escape {
                    self.escape = false;
                } else if c == b'\\' {
                    self.escape = true;
                } else if c == b'"' {
                    self.in_string = false;
                }
            } else {
                match c {
                    b'"' => self.in_string = true,
                    b'{' => {
                        if self.depth == 0 {
                            self.obj_start = Some(i);
                        }
                        self.depth += 1;
                    }
                    b'}' => {
                        self.depth -= 1;
                        if self.depth == 0 {
                            if let Some(s) = self.obj_start.take() {
                                if let Ok(cmd) = serde_json::from_str::<Command>(&self.buf[s..=i]) {
                                    if !cmd.action.is_empty() {
                                        out.push(cmd);
                                    }
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            i += 1;
        }
        self.scanned = i;
        self.emitted += out.len();
        out
    }

    /// Best-effort decode of the (possibly unfinished) "reply" string.
    pub fn reply_so_far(&self) -> String {
        let Some(k) = find_key(&self.buf, "reply") else { return String::new() };
        let rest = &self.buf[k..];
        let Some(q) = rest.find('"') else { return String::new() };
        let mut out = String::new();
        let mut chars = rest[q + 1..].chars();
        while let Some(ch) = chars.next() {
            match ch {
                '"' => break,
                '\\' => match chars.next() {
                    Some('n') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some('u') => {
                        let hex: String = chars.by_ref().take(4).collect();
                        if let Some(c) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                            out.push(c);
                        }
                    }
                    Some(c) => out.push(c),
                    None => break,
                },
                c => out.push(c),
            }
        }
        out
    }
}

fn find_key(s: &str, key: &str) -> Option<usize> {
    let pat = format!("\"{key}\"");
    let k = s.find(&pat)? + pat.len();
    let colon = s[k..].find(':')?;
    Some(k + colon + 1)
}

/// Parse a full model answer; tolerant of code fences, `<think>` blocks and bare arrays.
pub fn parse_ai_content(content: &str) -> Result<(String, Vec<Command>), String> {
    let mut s = content.trim();
    if let Some(end) = s.find("</think>") {
        s = s[end + 8..].trim();
    }
    let s = s.trim_start_matches("```json").trim_start_matches("```").trim_end_matches("```").trim();
    let start = s.find(['{', '[']).ok_or_else(|| "the model did not return JSON".to_string())?;
    let s = &s[start..];
    let out: AiOut = if s.starts_with('[') {
        AiOut { reply: String::new(), commands: serde_json::from_str(s).map_err(|e| e.to_string())? }
    } else {
        let mut de = serde_json::Deserializer::from_str(s).into_iter::<Value>();
        let v = de.next().ok_or("empty JSON")?.map_err(|e| format!("invalid JSON from the model: {e}"))?;
        if v.get("action").is_some() {
            AiOut { reply: String::new(), commands: vec![v] }
        } else {
            serde_json::from_value(v).map_err(|e| e.to_string())?
        }
    };
    let cmds = out
        .commands
        .into_iter()
        .filter_map(|c| serde_json::from_value::<Command>(c).ok())
        .filter(|c| !c.action.is_empty())
        .collect();
    Ok((out.reply, cmds))
}


#[cfg(test)]
mod tests {
    use super::*;

    fn scene() -> Scene {
        let mut s = Scene::default();
        s.characters.push(templates::pip());
        s
    }

    fn run(s: &mut Scene, ctx: &mut Ctx, json: &str) -> Vec<Result<(String, Effect), String>> {
        let (_, cmds) = parse_ai_content(json).unwrap();
        cmds.iter().map(|c| apply(s, ctx, c)).collect()
    }

    #[test]
    fn example_answer_animates_pip() {
        let mut s = scene();
        let mut ctx = Ctx { frame: 1.0, ..Default::default() };
        let r = run(&mut s, &mut ctx, EXAMPLE_ANSWER);
        assert!(r.iter().all(|x| x.is_ok()), "{r:?}");
        assert_eq!(r.last().unwrap().as_ref().unwrap().1, Effect::Play(true));
        let hand = s.characters[0].find("Hand.R").unwrap();
        s.evaluate(1.0);
        let z1 = s.characters[0].world_matrices()[hand].w_axis.z;
        s.evaluate(12.0);
        let z12 = s.characters[0].world_matrices()[hand].w_axis.z;
        assert!(z12 > z1 + 60.0, "arms go up: {z1} -> {z12}");
        assert_eq!((s.start, s.end), (1, 24));
        let r = run(&mut s, &mut ctx, EXAMPLE2_ANSWER);
        assert!(r.iter().all(|x| x.is_ok()), "{r:?}");
    }

    #[test]
    fn bone_names_from_plain_words() {
        let c = templates::pip();
        let name = |w: &str| find_bone(&c, w).map(|i| c.bones[i].name.clone());
        assert_eq!(name("left elbow").as_deref(), Some("LowerArm.L"));
        assert_eq!(name("Right knee").as_deref(), Some("Shin.R"));
        assert_eq!(name("upperarm.r").as_deref(), Some("UpperArm.R"));
        assert_eq!(name("head").as_deref(), Some("Head"));
        assert_eq!(name("body").as_deref(), Some("Hips"));
        assert_eq!(name("tail"), None);
    }

    #[test]
    fn pose_key_and_lenient_fields() {
        let mut s = scene();
        let mut ctx = Ctx { frame: 5.0, ..Default::default() };
        // small-model habits: strings for numbers, "move" for translate, partial names
        let r = run(&mut s, &mut ctx, r##"{"reply":"ok","commands":[
            {"action":"pose","target":"pip","bone":"head","rotation":[10,0,"x"]},
            {"action":"pose","bone":"Hips","move":[0,0,-8],"frame":"12"},
            {"action":"pose","bone":"Head","rotation":[5,0,0],"mode":"add"},
            {"action":"key","bone":"Head"},
            {"action":"animate","bone":"Chest","channel":"Rotate Z","keys":[[1,0],[30,20]],"interp":"linear"},
            {"action":"set_color","bone":"Chest","color":"red"},
            {"action":"add_bone","parent":"Head","name":"Hat","position":[0,0,26],"shape":"cone","size":[20,20,14],"color":"#222222"},
            {"action":"go_to_frame","frame":20},
            {"action":"fly"}
        ]}"##);
        assert!(r[..8].iter().all(|x| x.is_ok()), "{r:?}");
        assert!(r[8].is_err());
        let ch = &s.characters[0];
        let head = &ch.bones[ch.find("Head").unwrap()];
        assert_eq!(head.pose[3], 15.0);
        assert!(head.curves[3].key_at(5.0).is_some(), "keyed on the current frame");
        let hips = &ch.bones[0];
        assert_eq!(hips.curves[2].eval(12.0), Some(-8.0));
        let chest = &ch.bones[ch.find("Chest").unwrap()];
        assert_eq!(chest.curves[5].keys[0].interp, Interp::Linear);
        assert_eq!(chest.part.as_ref().unwrap().color[0] > 0.8, true);
        assert!(ch.find("Hat").is_some());
        assert_eq!(s.end, 72.max(30));
        assert_eq!(r[7].as_ref().unwrap().1, Effect::Frame(20.0));
        // the bone given as "target" or "name" (a small-model habit)
        let r2 = run(&mut s, &mut ctx, r#"{"reply":"","commands":[{"action":"animate","target":"LowerArm.R","channel":"rz","keys":[[1,0],[10,90]]},{"action":"pose","name":"left knee","rotation":[30,0,0]},{"action":"pose","target":"Robot","rotation":[1,1,1]}]}"#);
        assert!(r2[0].is_ok() && r2[1].is_ok(), "{r2:?}");
        assert!(r2[2].as_ref().unwrap_err().contains("Robot"));
        // a ready-made animation asked for by template (what qwen3:4b sends for "wave hello")
        let r3 = run(&mut s, &mut ctx, r#"{"reply":"","commands":[{"action":"animate","target":"Pip","template":"pip waving","translate":[0,0,0]}]}"#);
        assert!(r3[0].as_ref().unwrap().0.contains("waving"), "{r3:?}");
        let ua = s.characters[0].find("UpperArm.R").unwrap();
        assert_eq!(s.characters[0].bones[ua].curves[4].keys.len(), 4);
        assert_eq!(s.end, 48);
    }

    #[test]
    fn characters_and_questions() {
        let mut s = Scene::default();
        let mut ctx = Ctx::default();
        let r = run(&mut s, &mut ctx, r#"{"reply":"hi","commands":[{"action":"pose","bone":"Head","rotation":[1,2,3]}]}"#);
        assert!(r[0].as_ref().unwrap_err().contains("no characters"));
        run(&mut s, &mut ctx, r#"{"reply":"","commands":[{"action":"add_character","template":"lamp","name":"Lumo"},{"action":"add_character","template":"pip waving"}]}"#);
        assert_eq!(s.characters.len(), 2);
        assert_eq!(s.characters[0].name, "Lumo");
        let r = run(&mut s, &mut ctx, r#"{"reply":"","commands":[{"action":"pose","target":"lumo","bone":"shade","rotation":[0,0,30]}]}"#);
        assert!(r[0].is_ok(), "{r:?}");
        let d = describe_scene(&s, 1.0, Some((1, 0)));
        assert!(d.contains("Character \"Lumo\"") && d.contains("UpperArm.R") && d.contains("ry@1,12,40,48") && d.contains("[selected]"));
        assert_eq!(parse_simple("Go to frame 12").unwrap()[0].frame, Some(json!(12.0)));
        assert_eq!(parse_simple("play").unwrap()[0].action, "play");
        assert!(parse_simple("make him dance").is_none());
        // every Add-menu character can be added by the Copilot too
        for (t, name) in [("dog", "Dog"), ("a puppy", "Dog"), ("bird", "Bird"), ("robot", "Robot"), ("snake", "Snake")] {
            let mut s = Scene::default();
            let mut ctx = Ctx::default();
            let r = run(&mut s, &mut ctx, &format!(r#"{{"reply":"","commands":[{{"action":"add_character","template":"{t}"}}]}}"#));
            assert!(r[0].is_ok(), "{t}: {r:?}");
            assert!(s.characters[0].name.starts_with(name), "{t} gave {}", s.characters[0].name);
        }
        assert!(command_schema()["properties"]["commands"]["items"]["properties"]["channel"]["enum"].as_array().unwrap().len() == 9);
    }

    #[test]
    fn stream_parser_yields_commands_as_they_complete() {
        let full = r#"{"reply":"Waving \"hi\"","commands":[{"action":"animate","bone":"A {b}","keys":[[1,2]]},{"action":"play"}]}"#;
        let mut p = StreamParser::default();
        let mut got = vec![];
        for ch in full.as_bytes().chunks(7) {
            got.extend(p.push(std::str::from_utf8(ch).unwrap()));
        }
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].bone.as_deref(), Some("A {b}"));
        assert_eq!(p.reply_so_far(), "Waving \"hi\"");
    }
}
