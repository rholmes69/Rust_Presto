//! Scene files (`.pup`, JSON) and OBJ export of the current pose.

use crate::prims::part_mesh;
use crate::rig::Scene;
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;
use std::path::Path;

const FORMAT: &str = "puppeteer-scene";

#[derive(Serialize, Deserialize)]
struct FileFmt {
    format: String,
    version: u32,
    scene: Scene,
    /// Named snapshots of the scene (oldest first).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    versions: Vec<Version>,
}

/// A named snapshot kept inside the scene file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Version {
    pub name: String,
    /// Seconds since the Unix epoch.
    pub time: u64,
    pub scene: Scene,
    /// Small PNG preview, base64.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub thumb: String,
}

#[allow(dead_code)] // used by tests and the live Copilot test
pub fn save(path: &Path, scene: &Scene) -> Result<(), String> {
    save_with_versions(path, scene, &[])
}

pub fn save_with_versions(path: &Path, scene: &Scene, versions: &[Version]) -> Result<(), String> {
    let f = FileFmt { format: FORMAT.into(), version: 1, scene: scene.clone(), versions: versions.to_vec() };
    let s = serde_json::to_string_pretty(&f).map_err(|e| e.to_string())?;
    // write next to the target and rename, so a crash mid-write can't destroy the old file
    let tmp = path.with_extension("pup.tmp");
    std::fs::write(&tmp, s).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

#[allow(dead_code)] // used by tests
pub fn load(path: &Path) -> Result<Scene, String> {
    load_with_versions(path).map(|r| r.0)
}

pub fn load_with_versions(path: &Path) -> Result<(Scene, Vec<Version>), String> {
    let s = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let f: FileFmt = serde_json::from_str(&s).map_err(|e| format!("not a valid scene file: {e}"))?;
    if f.format != FORMAT {
        return Err("not a Puppeteer RS scene".into());
    }
    let fix = |mut scene: Scene| {
        for c in &mut scene.characters {
            for b in &mut c.bones {
                b.curves.resize(9, Default::default());
            }
        }
        scene
    };
    let versions = f.versions.into_iter().map(|mut v| {
        v.scene = fix(v.scene);
        v
    }).collect();
    Ok((fix(f.scene), versions))
}

/// Wavefront OBJ of every visible part in its current pose (one group per part, cm units).
pub fn obj_text(scene: &Scene) -> String {
    let mut out = String::from("# Puppeteer RS pose export (units: cm, Z up)\n");
    let mut base = 1usize;
    for ch in scene.characters.iter().filter(|c| c.visible) {
        let worlds = ch.world_matrices();
        for (b, w) in ch.bones.iter().zip(&worlds) {
            let Some(p) = &b.part else { continue };
            let m = *w * p.local_matrix();
            let mesh = part_mesh(p.shape, p.size);
            let flip = m.determinant() < 0.0;
            let _ = writeln!(out, "g {}_{}", ch.name.replace(' ', "_"), b.name.replace(' ', "_"));
            for t in &mesh.tris {
                for v in &t.v {
                    let q = m.transform_point3(v.pos);
                    let _ = writeln!(out, "v {:.4} {:.4} {:.4}", q.x, q.y, q.z);
                }
            }
            for i in 0..mesh.tris.len() {
                let (a, b2, c) = (base + 3 * i, base + 3 * i + 1, base + 3 * i + 2);
                if flip {
                    let _ = writeln!(out, "f {a} {c} {b2}");
                } else {
                    let _ = writeln!(out, "f {a} {b2} {c}");
                }
            }
            base += mesh.tris.len() * 3;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::templates;

    #[test]
    fn roundtrip_and_export() {
        let s = templates::starter_scene();
        let p = std::env::temp_dir().join(format!("pup-test-{}.pup", std::process::id()));
        save(&p, &s).unwrap();
        let back = load(&p).unwrap();
        let _ = std::fs::remove_file(&p);
        assert_eq!(back, s);
        // versions travel inside the file
        let v = vec![Version { name: "Blocking".into(), time: 5, scene: s.clone(), thumb: "AAAA".into() }];
        save_with_versions(&p, &s, &v).unwrap();
        let (_, back_v) = load_with_versions(&p).unwrap();
        let _ = std::fs::remove_file(&p);
        assert_eq!(back_v, v);
        let obj = obj_text(&s);
        assert!(obj.contains("g Pip_Head"));
        let verts = obj.lines().filter(|l| l.starts_with("v ")).count();
        let faces = obj.lines().filter(|l| l.starts_with("f ")).count();
        assert_eq!(verts, faces * 3);
    }
}
