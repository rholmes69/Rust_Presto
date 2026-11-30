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
}

pub fn save(path: &Path, scene: &Scene) -> Result<(), String> {
    let f = FileFmt { format: FORMAT.into(), version: 1, scene: scene.clone() };
    let s = serde_json::to_string_pretty(&f).map_err(|e| e.to_string())?;
    // write next to the target and rename, so a crash mid-write can't destroy the old file
    let tmp = path.with_extension("pup.tmp");
    std::fs::write(&tmp, s).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

pub fn load(path: &Path) -> Result<Scene, String> {
    let s = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let f: FileFmt = serde_json::from_str(&s).map_err(|e| format!("not a valid scene file: {e}"))?;
    if f.format != FORMAT {
        return Err("not a Puppeteer RS scene".into());
    }
    let mut scene = f.scene;
    for c in &mut scene.characters {
        for b in &mut c.bones {
            b.curves.resize(9, Default::default());
        }
    }
    Ok(scene)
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
        let obj = obj_text(&s);
        assert!(obj.contains("g Pip_Head"));
        let verts = obj.lines().filter(|l| l.starts_with("v ")).count();
        let faces = obj.lines().filter(|l| l.starts_with("f ")).count();
        assert_eq!(verts, faces * 3);
    }
}
