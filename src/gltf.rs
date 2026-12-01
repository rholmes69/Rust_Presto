//! glTF 2.0 binary (.glb) export: every visible character as a node tree (one node per bone,
//! with its body part as a child mesh node) plus the animation, sampled once per frame.
//! Hand-written JSON and buffers; no extra dependencies.

use crate::prims::part_mesh;
use crate::rig::{euler_quat, Scene};
use glam::Vec3;
use serde_json::{json, Value};

struct Buf {
    bin: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}

impl Buf {
    /// Add f32 data as one accessor; returns its index.
    fn floats(&mut self, data: &[f32], kind: &str, comps: usize, minmax: bool) -> usize {
        let offset = self.bin.len();
        for v in data {
            self.bin.extend_from_slice(&v.to_le_bytes());
        }
        self.views.push(json!({"buffer": 0, "byteOffset": offset, "byteLength": data.len() * 4}));
        let count = data.len() / comps;
        let mut acc = json!({"bufferView": self.views.len() - 1, "componentType": 5126, "count": count, "type": kind});
        if minmax && count > 0 {
            let (mut lo, mut hi) = (vec![f32::MAX; comps], vec![f32::MIN; comps]);
            for c in data.chunks(comps) {
                for k in 0..comps {
                    lo[k] = lo[k].min(c[k]);
                    hi[k] = hi[k].max(c[k]);
                }
            }
            acc["min"] = json!(lo);
            acc["max"] = json!(hi);
        }
        self.accessors.push(acc);
        self.accessors.len() - 1
    }
}

fn srgb_to_linear(c: f32) -> f32 {
    c.clamp(0.0, 1.0).powf(2.2)
}

/// The scene as a .glb file. Units become metres and Z-up becomes glTF's Y-up.
pub fn glb(scene: &Scene) -> Vec<u8> {
    let mut buf = Buf { bin: vec![], views: vec![], accessors: vec![] };
    let mut nodes: Vec<Value> = vec![json!({
        "name": "Puppeteer scene",
        "rotation": [-std::f32::consts::FRAC_1_SQRT_2, 0.0, 0.0, std::f32::consts::FRAC_1_SQRT_2],
        "scale": [0.01, 0.01, 0.01],
        "children": []
    })];
    let (mut meshes, mut materials) = (vec![], vec![]);
    let (mut channels, mut samplers) = (vec![], vec![]);
    let (start, end) = (scene.start, scene.end.max(scene.start));
    let frames: Vec<f32> = (start..=end).map(|f| f as f32).collect();
    let fps = scene.fps.max(1.0);
    let mut time_acc = None;

    for ch in scene.characters.iter().filter(|c| c.visible) {
        let ch_node = nodes.len();
        nodes.push(json!({"name": ch.name, "children": []}));
        nodes[0]["children"].as_array_mut().unwrap().push(json!(ch_node));
        // bone nodes first so children can point at them
        let first = nodes.len();
        for b in &ch.bones {
            let q = euler_quat(b.rotation());
            let p = &b.pose;
            nodes.push(json!({
                "name": format!("{}/{}", ch.name, b.name),
                "translation": (b.offset + Vec3::new(p[0], p[1], p[2])).to_array(),
                "rotation": q.to_array(),
                "scale": [p[6], p[7], p[8]],
                "children": []
            }));
        }
        for (i, b) in ch.bones.iter().enumerate() {
            let parent = match b.parent {
                Some(pi) => first + pi,
                None => ch_node,
            };
            nodes[parent]["children"].as_array_mut().unwrap().push(json!(first + i));
        }
        // body parts
        for (i, b) in ch.bones.iter().enumerate() {
            let Some(part) = &b.part else { continue };
            let mesh = part_mesh(part.shape, part.size);
            let (mut pos, mut nrm) = (vec![], vec![]);
            for t in &mesh.tris {
                for v in &t.v {
                    pos.extend_from_slice(&v.pos.to_array());
                    nrm.extend_from_slice(&v.normal.normalize_or_zero().to_array());
                }
            }
            let pa = buf.floats(&pos, "VEC3", 3, true);
            let na = buf.floats(&nrm, "VEC3", 3, false);
            materials.push(json!({
                "name": format!("{}/{}", ch.name, b.name),
                "pbrMetallicRoughness": {"baseColorFactor": [srgb_to_linear(part.color[0]), srgb_to_linear(part.color[1]), srgb_to_linear(part.color[2]), 1.0], "metallicFactor": 0.0, "roughnessFactor": 0.6}
            }));
            meshes.push(json!({"name": b.name, "primitives": [{"attributes": {"POSITION": pa, "NORMAL": na}, "material": materials.len() - 1}]}));
            let pn = nodes.len();
            nodes.push(json!({
                "name": format!("{}/{} part", ch.name, b.name),
                "mesh": meshes.len() - 1,
                "translation": part.offset.to_array(),
                "rotation": euler_quat(part.rot).to_array()
            }));
            nodes[first + i]["children"].as_array_mut().unwrap().push(json!(pn));
        }
        // animation: sample every frame of the range for each animated bone
        let animated: Vec<usize> = (0..ch.bones.len()).filter(|&i| ch.bones[i].has_keys()).collect();
        if animated.is_empty() || frames.len() < 2 {
            continue;
        }
        let input = *time_acc.get_or_insert_with(|| {
            let times: Vec<f32> = frames.iter().map(|f| (f - start as f32) / fps).collect();
            buf.floats(&times, "SCALAR", 1, true)
        });
        let mut c = ch.clone();
        let mut samples: Vec<[Vec<f32>; 3]> = vec![[vec![], vec![], vec![]]; ch.bones.len()];
        for &f in &frames {
            c.evaluate(f);
            for &i in &animated {
                let b = &c.bones[i];
                let p = &b.pose;
                samples[i][0].extend_from_slice(&(b.offset + Vec3::new(p[0], p[1], p[2])).to_array());
                samples[i][1].extend_from_slice(&euler_quat(b.rotation()).to_array());
                samples[i][2].extend_from_slice(&[p[6], p[7], p[8]]);
            }
        }
        for &i in &animated {
            for (k, (path, kind)) in [("translation", "VEC3"), ("rotation", "VEC4"), ("scale", "VEC3")].into_iter().enumerate() {
                let comps = if kind == "VEC4" { 4 } else { 3 };
                let out = buf.floats(&samples[i][k], kind, comps, false);
                samplers.push(json!({"input": input, "output": out, "interpolation": "LINEAR"}));
                channels.push(json!({"sampler": samplers.len() - 1, "target": {"node": first + i, "path": path}}));
            }
        }
    }

    let mut doc = json!({
        "asset": {"version": "2.0", "generator": "Puppeteer RS"},
        "scene": 0,
        "scenes": [{"name": "Scene", "nodes": [0]}],
        "nodes": nodes,
        "buffers": [{"byteLength": buf.bin.len()}],
        "bufferViews": buf.views,
        "accessors": buf.accessors,
    });
    if !meshes.is_empty() {
        doc["meshes"] = json!(meshes);
        doc["materials"] = json!(materials);
    }
    if !channels.is_empty() {
        doc["animations"] = json!([{"name": "Animation", "channels": channels, "samplers": samplers}]);
    }
    pack(&doc, buf.bin)
}

fn pack(doc: &Value, mut bin: Vec<u8>) -> Vec<u8> {
    let mut js = serde_json::to_vec(doc).unwrap_or_default();
    while js.len() % 4 != 0 {
        js.push(b' ');
    }
    while bin.len() % 4 != 0 {
        bin.push(0);
    }
    let total = 12 + 8 + js.len() + if bin.is_empty() { 0 } else { 8 + bin.len() };
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(js.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&js);
    if !bin.is_empty() {
        out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
        out.extend_from_slice(b"BIN\0");
        out.extend_from_slice(&bin);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::templates;

    fn read(glb: &[u8]) -> (Value, &[u8]) {
        assert_eq!(&glb[0..4], b"glTF");
        assert_eq!(u32::from_le_bytes(glb[8..12].try_into().unwrap()) as usize, glb.len());
        let jl = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        assert_eq!(&glb[16..20], b"JSON");
        let doc: Value = serde_json::from_slice(&glb[20..20 + jl]).unwrap();
        let bl = u32::from_le_bytes(glb[20 + jl..24 + jl].try_into().unwrap()) as usize;
        assert_eq!(&glb[24 + jl..28 + jl], b"BIN\0");
        (doc, &glb[28 + jl..28 + jl + bl])
    }

    #[test]
    fn exports_the_starter_scene_with_animation() {
        let scene = templates::starter_scene();
        let bytes = glb(&scene);
        let (doc, bin) = read(&bytes);
        let bones: usize = scene.characters.iter().map(|c| c.bones.len()).sum();
        let parts: usize = scene.characters.iter().flat_map(|c| &c.bones).filter(|b| b.part.is_some()).count();
        assert_eq!(doc["nodes"].as_array().unwrap().len(), 1 + scene.characters.len() + bones + parts);
        assert_eq!(doc["meshes"].as_array().unwrap().len(), parts);
        assert!(doc["buffers"][0]["byteLength"].as_u64().unwrap() as usize <= bin.len());
        // every buffer view fits and every accessor's size matches its view
        for a in doc["accessors"].as_array().unwrap() {
            let v = &doc["bufferViews"][a["bufferView"].as_u64().unwrap() as usize];
            let comps = match a["type"].as_str().unwrap() { "SCALAR" => 1, "VEC3" => 3, _ => 4 };
            assert_eq!(a["count"].as_u64().unwrap() * comps * 4, v["byteLength"].as_u64().unwrap());
            assert!(v["byteOffset"].as_u64().unwrap() + v["byteLength"].as_u64().unwrap() <= bin.len() as u64);
        }
        // each node is the child of exactly one parent
        let mut seen = vec![0; doc["nodes"].as_array().unwrap().len()];
        for n in doc["nodes"].as_array().unwrap() {
            for c in n["children"].as_array().into_iter().flatten() {
                seen[c.as_u64().unwrap() as usize] += 1;
            }
        }
        assert_eq!(seen[0], 0);
        assert!(seen[1..].iter().all(|&s| s == 1));
        let anim = &doc["animations"][0];
        let frames = (scene.end - scene.start + 1) as u64;
        let input = &doc["accessors"][anim["samplers"][0]["input"].as_u64().unwrap() as usize];
        assert_eq!(input["count"].as_u64().unwrap(), frames);
        assert!(anim["channels"].as_array().unwrap().iter().any(|c| c["target"]["path"] == "rotation"));
    }

    #[test]
    fn a_still_scene_has_no_animation() {
        let mut scene = templates::starter_scene();
        for ch in &mut scene.characters {
            for b in &mut ch.bones {
                b.curves.iter_mut().for_each(|c| c.keys.clear());
            }
        }
        let (doc, _) = read(&glb(&scene));
        assert!(doc.get("animations").is_none());
    }
}
