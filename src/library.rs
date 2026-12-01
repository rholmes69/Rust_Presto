//! Personal libraries kept in `%APPDATA%\puppeteer\library`: characters, poses (with
//! thumbnails) and animation clips. Poses and clips go onto any character by bone name.

use crate::anim::FCurve;
use crate::rig::Character;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Characters,
    Poses,
    Clips,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Characters, Kind::Poses, Kind::Clips];
    pub fn label(self) -> &'static str {
        match self {
            Kind::Characters => "Characters",
            Kind::Poses => "Poses",
            Kind::Clips => "Clips",
        }
    }
    fn dir_name(self) -> &'static str {
        match self {
            Kind::Characters => "characters",
            Kind::Poses => "poses",
            Kind::Clips => "clips",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pose {
    pub name: String,
    pub bones: Vec<(String, [f32; 9])>,
}

/// An animation: the curves of every animated bone, by bone name.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    pub name: String,
    pub bones: Vec<(String, Vec<FCurve>)>,
}

impl Clip {
    pub fn from_character(name: &str, ch: &Character) -> Clip {
        Clip {
            name: name.into(),
            bones: ch.bones.iter().filter(|b| b.has_keys()).map(|b| (b.name.clone(), b.curves.clone())).collect(),
        }
    }

    /// (first, last) key frame.
    pub fn span(&self) -> Option<(f32, f32)> {
        let frames = self.bones.iter().flat_map(|(_, cs)| cs.iter().flat_map(|c| c.keys.iter().map(|k| k.frame)));
        frames.fold(None, |r, f| Some(match r {
            None => (f, f),
            Some((a, b)) => (a.min(f), b.max(f)),
        }))
    }

    /// Put the clip onto `ch`, its first key landing on frame `at`. Replaces the curves of
    /// the bones it animates. Returns how many bones matched.
    pub fn apply(&self, ch: &mut Character, at: f32) -> usize {
        let shift = at - self.span().map(|s| s.0).unwrap_or(at);
        let mut n = 0;
        for (name, curves) in &self.bones {
            let Some(i) = ch.find(name) else { continue };
            let mut cs = curves.clone();
            for c in &mut cs {
                for k in &mut c.keys {
                    k.frame += shift;
                }
            }
            cs.resize(9, FCurve::default());
            ch.bones[i].curves = cs;
            n += 1;
        }
        n
    }
}

pub fn dir(kind: Kind) -> PathBuf {
    dirs::config_dir().unwrap_or_else(std::env::temp_dir).join("puppeteer").join("library").join(kind.dir_name())
}

pub fn safe_name(s: &str) -> String {
    let n: String = s.chars().map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { '_' }).collect();
    let n = n.trim().to_string();
    if n.is_empty() { "item".into() } else { n }
}

/// (name, path) of every item of a kind, sorted by name.
pub fn list(kind: Kind) -> Vec<(String, PathBuf)> {
    let mut items: Vec<(String, PathBuf)> = std::fs::read_dir(dir(kind))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .map(|p| (p.file_stem().unwrap_or_default().to_string_lossy().to_string(), p))
        .collect();
    items.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    items
}

pub fn save<T: Serialize>(kind: Kind, name: &str, value: &T) -> Result<PathBuf, String> {
    let d = dir(kind);
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let p = d.join(format!("{}.json", safe_name(name)));
    let s = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    std::fs::write(&p, s).map_err(|e| e.to_string())?;
    Ok(p)
}

pub fn load<T: for<'de> Deserialize<'de>>(path: &std::path::Path) -> Result<T, String> {
    let s = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    serde_json::from_str(&s).map_err(|e| format!("not a valid library item: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::templates;

    #[test]
    fn clips_move_between_characters_by_bone_name() {
        let src = templates::pip_waving();
        let clip = Clip::from_character("Wave", &src);
        assert_eq!(clip.span(), Some((1.0, 48.0)));
        // the robot shares Pip's bone names, so the wave fits it
        let mut robot = templates::robot();
        let n = clip.apply(&mut robot, 25.0);
        assert_eq!(n, clip.bones.len());
        let ua = robot.find("UpperArm.R").unwrap();
        let frames: Vec<f32> = robot.bones[ua].curves[4].keys.iter().map(|k| k.frame).collect();
        assert_eq!(frames, vec![25.0, 36.0, 64.0, 72.0], "shifted to start on frame 25");
        // a dog has no arms: only the head nod of the wave fits it
        assert_eq!(clip.apply(&mut templates::dog(), 1.0), 1);
        // and it round-trips through JSON
        let back: Clip = serde_json::from_str(&serde_json::to_string(&clip).unwrap()).unwrap();
        assert_eq!(back, clip);
        assert_eq!(safe_name("My: pose/1"), "My_ pose_1");
    }
}
