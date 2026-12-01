//! Onion skins (see-through ghosts of nearby frames) and the motion trail of the
//! selected joint, for judging spacing and arcs.

use super::*;

pub struct OnionState {
    pub on: bool,
    pub before: u32,
    pub after: u32,
    pub step: u32,
    pub trail: bool,
}

impl Default for OnionState {
    fn default() -> Self {
        OnionState { on: false, before: 2, after: 2, step: 3, trail: false }
    }
}

/// Frames to ghost around `cur`: (frame, is_after, fade 0..1 where 1 = nearest).
pub fn ghost_frames(cur: f32, start: i32, end: i32, before: u32, after: u32, step: u32) -> Vec<(f32, bool, f32)> {
    let step = step.max(1) as f32;
    let mut out = vec![];
    for (count, sign, is_after) in [(before, -1.0f32, false), (after, 1.0, true)] {
        for k in 1..=count {
            let f = cur.round() + sign * step * k as f32;
            if f >= start as f32 && f <= end as f32 {
                out.push((f, is_after, 1.0 - (k - 1) as f32 / count.max(1) as f32 * 0.6));
            }
        }
    }
    out
}

/// World position of `bone`'s joint on every frame from `start` to `end`.
pub fn joint_path(ch: &Character, bone: usize, start: i32, end: i32) -> Vec<(f32, Vec3)> {
    let mut c = ch.clone();
    let end = end.min(start + 600); // keep it quick on long scenes
    (start..=end)
        .filter_map(|f| {
            c.evaluate(f as f32);
            c.world_matrices().get(bone).map(|m| (f as f32, m.w_axis.truncate()))
        })
        .collect()
}

impl App {
    /// Ghost draw items for the selected character (or the only one).
    pub(super) fn onion_items(&self) -> Vec<DrawItem> {
        if !self.onion.on {
            return vec![];
        }
        let Some(ci) = self.sel.map(|s| s.ch).or((self.scene.characters.len() == 1).then_some(0)) else { return vec![] };
        let Some(ch) = self.scene.characters.get(ci).filter(|c| c.visible) else { return vec![] };
        let mut items = vec![];
        let o = &self.onion;
        let now = ch.world_matrices();
        for (f, after, fade) in ghost_frames(self.frame, self.scene.start, self.scene.end, o.before, o.after, o.step) {
            let mut g = ch.clone();
            g.evaluate(f);
            let tint = if after { [0.95, 0.35, 0.30] } else { [0.30, 0.50, 0.95] };
            for ((b, w), cur) in g.bones.iter().zip(g.world_matrices()).zip(&now) {
                let Some(p) = &b.part else { continue };
                // only ghost parts that are somewhere else on that frame
                if w.abs_diff_eq(*cur, 0.05) {
                    continue;
                }
                items.push(DrawItem {
                    mesh: part_mesh(p.shape, p.size),
                    model: w * p.local_matrix(),
                    color: [tint[0], tint[1], tint[2], 0.16 + 0.16 * fade],
                    vcolor: false,
                    hole: false,
                    highlight: 0.0,
                });
            }
        }
        items
    }

    pub(super) fn draw_trail(&self, painter: &egui::Painter, view: &View) {
        if !self.onion.trail {
            return;
        }
        let Some(s) = self.sel else { return };
        let Some(ch) = self.scene.characters.get(s.ch) else { return };
        let path = joint_path(ch, s.bone, self.scene.start, self.scene.end);
        let pts: Vec<Pos2> = path.iter().filter_map(|(_, p)| view.project(*p)).collect();
        painter.add(egui::Shape::line(pts, Stroke::new(1.5_f32, Color32::from_rgb(120, 60, 200))));
        let bone = &ch.bones[s.bone];
        for (f, p) in &path {
            let Some(q) = view.project(*p) else { continue };
            if bone.keyed_at(*f) {
                painter.circle_filled(q, 4.0, KEY_YELLOW);
                painter.circle_stroke(q, 4.0, Stroke::new(1.0_f32, Color32::from_rgb(110, 80, 0)));
            } else {
                painter.circle_filled(q, 1.5, Color32::from_rgb(120, 60, 200));
            }
            if (*f - self.frame.round()).abs() < 0.01 {
                painter.circle_stroke(q, 7.0, Stroke::new(2.0_f32, Color32::from_rgb(220, 40, 40)));
            }
        }
    }

    /// A click on a key dot of the trail jumps to that frame. Returns true if it did.
    pub(super) fn trail_click(&mut self, view: &View, p: Pos2) -> bool {
        if !self.onion.trail {
            return false;
        }
        let Some(s) = self.sel else { return false };
        let Some(ch) = self.scene.characters.get(s.ch) else { return false };
        let bone = &ch.bones[s.bone];
        let hit = joint_path(ch, s.bone, self.scene.start, self.scene.end)
            .into_iter()
            .filter(|(f, _)| bone.keyed_at(*f))
            .filter_map(|(f, w)| view.project(w).map(|q| (f, q.distance(p))))
            .filter(|(_, d)| *d < 7.0)
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((f, _)) = hit {
            let name = bone.name.clone();
            self.playing = false;
            self.set_frame(f);
            self.status = format!("Frame {f} (a key of {name})");
            return true;
        }
        false
    }

    pub(super) fn onion_controls(&mut self, ui: &mut egui::Ui) {
        ui.toggle_value(&mut self.onion.on, "Onion").on_hover_text("Ghosts of earlier (blue) and later (red) frames (O)");
        if self.onion.on {
            ui.add(egui::DragValue::new(&mut self.onion.before).range(0..=10).prefix("-")).on_hover_text("Ghosts before");
            ui.add(egui::DragValue::new(&mut self.onion.after).range(0..=10).prefix("+")).on_hover_text("Ghosts after");
            ui.add(egui::DragValue::new(&mut self.onion.step).range(1..=24).prefix("every ")).on_hover_text("Frames between ghosts");
        }
        ui.toggle_value(&mut self.onion.trail, "Trail").on_hover_text("Path of the selected joint; click a key dot to jump there (T)");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ghosts_stay_in_range_and_fade() {
        let g = ghost_frames(10.0, 1, 48, 3, 2, 4);
        let frames: Vec<f32> = g.iter().map(|x| x.0).collect();
        assert_eq!(frames, vec![6.0, 2.0, 14.0, 18.0], "frame -2 is outside the range");
        assert!(g[0].2 > g[1].2, "nearer ghosts are stronger");
        assert!(!g[0].1 && g[2].1);
        assert!(ghost_frames(5.0, 1, 10, 0, 0, 1).is_empty());
    }

    #[test]
    fn trail_follows_the_animation() {
        let c = crate::templates::pip_waving();
        let hand = c.find("Hand.R").unwrap();
        let path = joint_path(&c, hand, 1, 48);
        assert_eq!(path.len(), 48);
        let low = path[0].1.z;
        let high = path.iter().map(|p| p.1.z).fold(f32::MIN, f32::max);
        assert!(high > low + 40.0, "the waving hand rises: {low} -> {high}");
    }
}
