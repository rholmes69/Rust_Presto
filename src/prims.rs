//! Body-part shapes, built at their real size (cm) around their centre with smooth
//! normals, and cached by shape + size. Characters are made of these parts.

use crate::mesh::{Mesh, Tri, Vertex};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_2, TAU};
use std::sync::{Arc, Mutex, OnceLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PartShape {
    Box,
    Ball,
    Cylinder,
    Capsule,
    Cone,
}

impl PartShape {
    pub const ALL: [PartShape; 5] = [PartShape::Box, PartShape::Ball, PartShape::Cylinder, PartShape::Capsule, PartShape::Cone];
    pub fn label(self) -> &'static str {
        match self {
            PartShape::Box => "Box",
            PartShape::Ball => "Ball",
            PartShape::Cylinder => "Cylinder",
            PartShape::Capsule => "Capsule",
            PartShape::Cone => "Cone",
        }
    }
}

const SEG: usize = 24;

type Ring = Vec<(Vec3, Vec3)>;

fn push(tris: &mut Vec<Tri>, a: (Vec3, Vec3), b: (Vec3, Vec3), c: (Vec3, Vec3)) {
    if (b.0 - a.0).cross(c.0 - a.0).length_squared() < 1e-12 {
        return;
    }
    tris.push(Tri {
        v: [Vertex { pos: a.0, normal: a.1 }, Vertex { pos: b.0, normal: b.1 }, Vertex { pos: c.0, normal: c.1 }],
        color: [1.0; 3],
    });
}

/// Surface through rings stacked bottom to top (each counter-clockwise seen from above).
fn loft(tris: &mut Vec<Tri>, rows: &[Ring]) {
    for w in rows.windows(2) {
        let n = w[0].len();
        for j in 0..n {
            let k = (j + 1) % n;
            push(tris, w[0][j], w[0][k], w[1][k]);
            push(tris, w[0][j], w[1][k], w[1][j]);
        }
    }
}

/// Flat cap at height z (up = facing +Z).
fn cap(tris: &mut Vec<Tri>, ring: &[(Vec3, Vec3)], z: f32, up: bool) {
    let n = if up { Vec3::Z } else { -Vec3::Z };
    let c = (Vec3::new(0.0, 0.0, z), n);
    for j in 0..ring.len() {
        let k = (j + 1) % ring.len();
        let (a, b) = ((ring[j].0, n), (ring[k].0, n));
        if up {
            push(tris, c, a, b);
        } else {
            push(tris, c, b, a);
        }
    }
}

fn ellipse_ring(rx: f32, ry: f32, z: f32, nz: f32) -> Ring {
    (0..SEG)
        .map(|j| {
            let a = j as f32 * TAU / SEG as f32;
            let p = Vec3::new(rx * a.cos(), ry * a.sin(), z);
            let n = Vec3::new(a.cos() / rx.max(1e-3), a.sin() / ry.max(1e-3), nz).normalize_or_zero();
            (p, n)
        })
        .collect()
}

fn build(shape: PartShape, s: Vec3) -> Vec<Tri> {
    let s = s.max(Vec3::splat(0.05));
    let (rx, ry, hz) = (s.x / 2.0, s.y / 2.0, s.z / 2.0);
    let mut t = Vec::new();
    match shape {
        PartShape::Box => {
            let p = |i: usize| Vec3::new(if i & 1 == 0 { -rx } else { rx }, if i & 2 == 0 { -ry } else { ry }, if i & 4 == 0 { -hz } else { hz });
            for (a, b, c, d, n) in [
                (0, 2, 3, 1, -Vec3::Z),
                (4, 5, 7, 6, Vec3::Z),
                (0, 1, 5, 4, -Vec3::Y),
                (2, 6, 7, 3, Vec3::Y),
                (0, 4, 6, 2, -Vec3::X),
                (1, 3, 7, 5, Vec3::X),
            ] {
                push(&mut t, (p(a), n), (p(b), n), (p(c), n));
                push(&mut t, (p(a), n), (p(c), n), (p(d), n));
            }
        }
        PartShape::Ball => {
            let rows: Vec<Ring> = (0..=SEG / 2)
                .map(|i| {
                    let phi = -FRAC_PI_2 + i as f32 * std::f32::consts::PI / (SEG / 2) as f32;
                    let (c, sn) = (phi.cos(), phi.sin());
                    (0..SEG)
                        .map(|j| {
                            let a = j as f32 * TAU / SEG as f32;
                            let p = Vec3::new(rx * c * a.cos(), ry * c * a.sin(), hz * sn);
                            (p, Vec3::new(p.x / (rx * rx), p.y / (ry * ry), p.z / (hz * hz)).normalize_or_zero())
                        })
                        .collect()
                })
                .collect();
            loft(&mut t, &rows);
        }
        PartShape::Cylinder => {
            let (b, top) = (ellipse_ring(rx, ry, -hz, 0.0), ellipse_ring(rx, ry, hz, 0.0));
            loft(&mut t, &[b.clone(), top.clone()]);
            cap(&mut t, &b, -hz, false);
            cap(&mut t, &top, hz, true);
        }
        PartShape::Cone => {
            let b = ellipse_ring(rx, ry, -hz, rx.min(ry) / s.z);
            let tip: Ring = b.iter().map(|(_, n)| (Vec3::new(0.0, 0.0, hz), *n)).collect();
            loft(&mut t, &[b.clone(), tip]);
            cap(&mut t, &b, -hz, false);
        }
        PartShape::Capsule => {
            // round ends with the radius of the narrower side; a straight middle section
            let rc = rx.min(ry).min(hz);
            let mid = hz - rc;
            let mut rows: Vec<Ring> = Vec::new();
            for (zc, from, to) in [(-mid, -FRAC_PI_2, 0.0f32), (mid, 0.0, FRAC_PI_2)] {
                for i in 0..=SEG / 4 {
                    let phi = from + (to - from) * i as f32 / (SEG / 4) as f32;
                    let (c, sn) = (phi.cos(), phi.sin());
                    rows.push(
                        (0..SEG)
                            .map(|j| {
                                let a = j as f32 * TAU / SEG as f32;
                                let p = Vec3::new(rx * c * a.cos(), ry * c * a.sin(), zc + rc * sn);
                                let n = Vec3::new(c * a.cos() / rx, c * a.sin() / ry, sn / rc).normalize_or_zero();
                                (p, n)
                            })
                            .collect(),
                    );
                }
            }
            loft(&mut t, &rows);
        }
    }
    t
}

/// Cached mesh of a part shape at a size (cm).
pub fn part_mesh(shape: PartShape, size: Vec3) -> Arc<Mesh> {
    type Cache = Mutex<HashMap<(PartShape, [u32; 3]), Arc<Mesh>>>;
    static CACHE: OnceLock<Cache> = OnceLock::new();
    let key = (shape, size.to_array().map(|v| (v * 100.0).round() as u32));
    let mut c = CACHE.get_or_init(Default::default).lock().unwrap();
    if c.len() > 512 {
        c.clear(); // dragging a size slider makes many variants
    }
    c.entry(key).or_insert_with(|| Arc::new(Mesh::new(build(shape, size)))).clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_fill_their_size_and_are_closed() {
        let s = Vec3::new(10.0, 6.0, 20.0);
        for shape in PartShape::ALL {
            let m = part_mesh(shape, s);
            let (mn, mx) = m.bbox().unwrap();
            assert!((mx - mn - s).abs().max_element() < 0.05, "{shape:?} {mn} {mx}");
            assert!(m.volume() > 0.0, "{shape:?} faces outward");
            // closed: every edge appears twice (positions quantised)
            let mut edges = std::collections::HashMap::new();
            let q = |v: Vec3| (v * 1000.0).round().as_ivec3().to_array();
            for t in &m.tris {
                for i in 0..3 {
                    let (a, b) = (q(t.v[i].pos), q(t.v[(i + 1) % 3].pos));
                    *edges.entry(if a < b { (a, b) } else { (b, a) }).or_insert(0) += 1;
                }
            }
            assert!(edges.values().all(|c| c % 2 == 0), "{shape:?} has open edges");
        }
        let v = part_mesh(PartShape::Box, Vec3::new(2.0, 3.0, 4.0)).volume();
        assert!((v - 24.0).abs() < 1e-3);
    }
}
