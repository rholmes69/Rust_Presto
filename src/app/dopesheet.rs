//! Dope sheet: one row of key diamonds per animated bone of the selected character.
//! Click or box-select keys, drag them to retime, scale a selection, hold, loop, and
//! copy / paste / mirror poses.

use super::*;

const ROW_H: f32 = 18.0;
const NAME_W: f32 = 130.0;

#[derive(Default)]
pub struct DopeState {
    /// Selected keys of the selected character: (bone, frame).
    pub sel: Vec<(usize, f32)>,
    drag_from: Option<f32>,
    drag_delta: f32,
    box_from: Option<Pos2>,
    pub clip: Option<Vec<(String, [f32; 9])>>,
    factor: f32,
}

impl App {
    fn dope_character(&self) -> Option<usize> {
        self.sel.map(|s| s.ch).or((!self.scene.characters.is_empty()).then_some(0))
    }

    /// Rows: (bone or None for the summary row, label, key frames).
    fn dope_rows(&self, ci: usize) -> Vec<(Option<usize>, String, Vec<f32>)> {
        let ch = &self.scene.characters[ci];
        let mut rows = vec![(None, format!("{} (all)", ch.name), ch.key_frames())];
        let sel_bone = self.sel.filter(|s| s.ch == ci).map(|s| s.bone);
        for bi in ch.tree_order() {
            let b = &ch.bones[bi];
            if !b.has_keys() && sel_bone != Some(bi) {
                continue;
            }
            let mut f: Vec<f32> = b.curves.iter().flat_map(|c| c.keys.iter().map(|k| k.frame)).collect();
            f.sort_by(|a, b| a.total_cmp(b));
            f.dedup_by(|a, b| (*a - *b).abs() < 0.01);
            let looped = b.curves.iter().any(|c| c.cycle);
            rows.push((Some(bi), format!("{}{}", b.name, if looped { " (loop)" } else { "" }), f));
        }
        rows
    }

    pub(super) fn copy_pose(&mut self) {
        let Some(ci) = self.dope_character() else { return };
        self.dope.clip = Some(self.scene.characters[ci].pose_snapshot());
        self.status = format!("Copied the pose of {}", self.scene.characters[ci].name);
    }

    pub(super) fn paste_pose(&mut self) {
        let (Some(ci), Some(clip)) = (self.dope_character(), self.dope.clip.clone()) else {
            self.status = "Copy a pose first (Ctrl+C)".into();
            return;
        };
        self.checkpoint();
        let n = self.scene.characters[ci].paste_pose(&clip);
        self.key_pose_if_auto(ci);
        self.status = format!("Pasted the pose onto {n} bones");
    }

    pub(super) fn mirror_pose(&mut self) {
        let Some(ci) = self.dope_character() else { return };
        self.checkpoint();
        self.scene.characters[ci].mirror_pose();
        self.key_pose_if_auto(ci);
        self.status = "Mirrored the pose left <-> right".into();
    }

    /// After pasting or mirroring: key the pose where Auto key is on or a key already exists.
    pub(super) fn key_pose_if_auto(&mut self, ci: usize) {
        let (f, auto) = (self.frame.round(), self.auto_key);
        for b in &mut self.scene.characters[ci].bones {
            for k in 0..9 {
                if auto || b.curves[k].key_at(f).is_some() {
                    let v = b.pose[k];
                    b.curves[k].set_key(f, v);
                }
            }
        }
    }

    pub(super) fn hold_here(&mut self) {
        let Some(s) = self.sel else {
            self.status = "Select a bone to hold".into();
            return;
        };
        self.checkpoint();
        let n = self.scene.characters[s.ch].hold(s.bone, self.frame.round());
        self.needs_eval = true;
        self.status = if n == 0 { "Nothing to hold: the bone has no earlier keys".into() } else { format!("Held {n} channels on frame {}", self.frame.round()) };
    }

    pub(super) fn delete_selected_keys(&mut self) -> bool {
        let Some(ci) = self.dope_character() else { return false };
        if !self.show_dope || self.dope.sel.is_empty() {
            return false;
        }
        self.checkpoint();
        for (b, f) in std::mem::take(&mut self.dope.sel) {
            self.scene.characters[ci].delete_keys(b, f);
        }
        self.needs_eval = true;
        self.status = "Deleted the selected keys".into();
        true
    }

    fn move_selected(&mut self, ci: usize, delta: f32) {
        if delta.abs() < 0.5 {
            return;
        }
        self.checkpoint();
        let mut keys = self.dope.sel.clone();
        // move the keys in the direction of travel first so they don't collide with each other
        keys.sort_by(|a, b| if delta > 0.0 { b.1.total_cmp(&a.1) } else { a.1.total_cmp(&b.1) });
        let mut moved = vec![];
        let mut refused = 0;
        for (b, f) in keys {
            if self.scene.characters[ci].move_keys(b, f, f + delta) {
                moved.push((b, f + delta));
            } else {
                moved.push((b, f));
                refused += 1;
            }
        }
        self.dope.sel = moved;
        self.needs_eval = true;
        self.status = if refused > 0 { format!("Moved keys by {delta} frames ({refused} blocked by other keys)") } else { format!("Moved keys by {delta} frames") };
    }

    pub(super) fn dope_sheet(&mut self, ctx: &egui::Context) {
        if !self.show_dope {
            return;
        }
        if self.dope.factor == 0.0 {
            self.dope.factor = 2.0;
        }
        egui::TopBottomPanel::bottom("dopesheet").resizable(true).default_height(190.0).min_height(110.0).show(ctx, |ui| {
            let Some(ci) = self.dope_character() else {
                ui.label("Dope sheet: add a character to see its keys.");
                return;
            };
            ui.horizontal_wrapped(|ui| {
                ui.strong(format!("Dope sheet: {}", self.scene.characters[ci].name));
                ui.separator();
                if ui.button("Copy pose").on_hover_text("Ctrl+C").clicked() {
                    self.copy_pose();
                }
                if ui.add_enabled(self.dope.clip.is_some(), egui::Button::new("Paste pose")).on_hover_text("Ctrl+V").clicked() {
                    self.paste_pose();
                }
                if ui.button("Mirror pose").on_hover_text("Swap left and right (M)").clicked() {
                    self.mirror_pose();
                }
                if ui.button("Hold").on_hover_text("Repeat the selected bone's previous key on this frame (H)").clicked() {
                    self.hold_here();
                }
                ui.separator();
                let loop_bones: Vec<usize> = match self.sel.filter(|s| s.ch == ci) {
                    Some(s) => vec![s.bone],
                    None => (0..self.scene.characters[ci].bones.len()).collect(),
                };
                let looping = loop_bones.iter().any(|&b| self.scene.characters[ci].bones[b].curves.iter().any(|c| c.cycle));
                if ui.selectable_label(looping, "Loop").on_hover_text("Repeat the keyed section before and after it (selected bone, or the whole character)").clicked() {
                    self.checkpoint();
                    self.scene.characters[ci].set_cycle(&loop_bones, !looping);
                    self.needs_eval = true;
                }
                ui.separator();
                ui.add(egui::DragValue::new(&mut self.dope.factor).range(0.1..=10.0).speed(0.05).prefix("x").max_decimals(2));
                if ui.add_enabled(self.dope.sel.len() >= 2, egui::Button::new("Scale timing")).on_hover_text("Stretch (>1) or squeeze (<1) the selected keys around the first one").clicked() {
                    self.checkpoint();
                    let pivot = self.dope.sel.iter().map(|k| k.1).fold(f32::INFINITY, f32::min);
                    let sel = self.dope.sel.clone();
                    self.dope.sel = self.scene.characters[ci].scale_keys(&sel, pivot, self.dope.factor);
                    self.needs_eval = true;
                }
                if ui.add_enabled(!self.dope.sel.is_empty(), egui::Button::new("Delete keys")).clicked() {
                    self.delete_selected_keys();
                }
                ui.label(egui::RichText::new(format!("{} selected", self.dope.sel.len())).color(Color32::GRAY));
            });
            let rows = self.dope_rows(ci);
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                let h = rows.len() as f32 * ROW_H + 4.0;
                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click_and_drag());
                let p = ui.painter_at(rect);
                let plot = Rect::from_min_max(pos2(rect.left() + NAME_W, rect.top()), rect.max);
                p.rect_filled(plot, 2.0, Color32::from_gray(250));
                let x = self.frame_x(plot, self.frame);
                p.line_segment([pos2(x, plot.top()), pos2(x, plot.bottom())], Stroke::new(1.5_f32, Color32::from_rgb(220, 40, 40)));
                let shift = if self.dope.drag_from.is_some() { self.dope.drag_delta } else { 0.0 };
                let mut hits: Vec<(Option<usize>, f32, Pos2)> = vec![];
                for (ri, (bone, label, frames)) in rows.iter().enumerate() {
                    let y = rect.top() + 2.0 + ri as f32 * ROW_H + ROW_H / 2.0;
                    if ri % 2 == 0 {
                        p.rect_filled(Rect::from_min_max(pos2(rect.left(), y - ROW_H / 2.0), pos2(rect.right(), y + ROW_H / 2.0)), 0.0, Color32::from_gray(242));
                    }
                    let sel_row = bone.is_some() && self.sel.is_some_and(|s| s.ch == ci && Some(s.bone) == *bone);
                    p.text(pos2(rect.left() + 4.0, y), Align2::LEFT_CENTER, label, FontId::proportional(12.0), if bone.is_none() { Color32::from_gray(40) } else if sel_row { Color32::from_rgb(30, 90, 200) } else { Color32::from_gray(70) });
                    for &f in frames {
                        let selected = match bone {
                            Some(b) => self.dope.sel.iter().any(|k| k.0 == *b && (k.1 - f).abs() < 0.01),
                            None => false,
                        };
                        let c = pos2(self.frame_x(plot, f + if selected { shift } else { 0.0 }), y);
                        let d = if bone.is_none() { 5.5 } else { 4.5 };
                        let fill = if selected { Color32::from_rgb(255, 140, 0) } else { KEY_YELLOW };
                        p.add(egui::Shape::convex_polygon(vec![c + vec2(0.0, -d), c + vec2(d, 0.0), c + vec2(0.0, d), c + vec2(-d, 0.0)], fill, Stroke::new(1.0_f32, Color32::from_rgb(110, 80, 0))));
                        hits.push((*bone, f, pos2(self.frame_x(plot, f), y)));
                    }
                }
                if let (Some(a), Some(b)) = (self.dope.box_from, resp.interact_pointer_pos()) {
                    p.rect_stroke(Rect::from_two_pos(a, b), 0.0, Stroke::new(1.0_f32, Color32::from_rgb(30, 90, 200)), egui::StrokeKind::Inside);
                }
                let px_per_frame = (plot.width() - 16.0) / (self.scene.end - self.scene.start).max(1) as f32;
                let shift_held = ui.input(|i| i.modifiers.shift);
                // keys under the pointer (a summary key stands for every bone keyed on that frame)
                let expand = |bone: Option<usize>, f: f32, s: &App| -> Vec<(usize, f32)> {
                    match bone {
                        Some(b) => vec![(b, f)],
                        None => s.scene.characters[ci].bones.iter().enumerate().filter(|(_, b)| b.keyed_at(f)).map(|(i, _)| (i, f)).collect(),
                    }
                };
                let pick = |pp: Pos2| hits.iter().filter(|h| h.2.distance(pp) < 7.0).min_by(|a, b| a.2.distance(pp).total_cmp(&b.2.distance(pp))).copied();
                if resp.drag_started() {
                    if let Some(pp) = resp.interact_pointer_pos() {
                        match pick(pp) {
                            Some((bone, f, _)) => {
                                let keys = expand(bone, f, self);
                                let already = keys.iter().all(|k| self.dope.sel.iter().any(|s| s.0 == k.0 && (s.1 - k.1).abs() < 0.01));
                                if !already {
                                    if !shift_held {
                                        self.dope.sel.clear();
                                    }
                                    self.dope.sel.extend(keys);
                                }
                                self.dope.drag_from = Some(pp.x);
                                self.dope.drag_delta = 0.0;
                            }
                            None => self.dope.box_from = Some(pp),
                        }
                    }
                }
                if resp.dragged() {
                    if let (Some(x0), Some(pp)) = (self.dope.drag_from, resp.interact_pointer_pos()) {
                        self.dope.drag_delta = ((pp.x - x0) / px_per_frame.max(0.1)).round();
                    }
                }
                if resp.drag_stopped() {
                    if self.dope.drag_from.take().is_some() {
                        let d = self.dope.drag_delta;
                        self.dope.drag_delta = 0.0;
                        self.move_selected(ci, d);
                    }
                    if let (Some(a), Some(b)) = (self.dope.box_from.take(), resp.interact_pointer_pos()) {
                        let r = Rect::from_two_pos(a, b);
                        if !shift_held {
                            self.dope.sel.clear();
                        }
                        for (bone, f, hp) in hits.iter().copied() {
                            if bone.is_some() && r.contains(hp) {
                                self.dope.sel.push((bone.unwrap(), f));
                            }
                        }
                    }
                }
                if resp.clicked() {
                    if let Some(pp) = resp.interact_pointer_pos() {
                        match pick(pp) {
                            Some((bone, f, _)) => {
                                if !shift_held {
                                    self.dope.sel.clear();
                                }
                                let keys = expand(bone, f, self);
                                self.dope.sel.extend(keys);
                                if let Some(b) = bone {
                                    self.sel = Some(Sel { ch: ci, bone: b });
                                }
                            }
                            None if pp.x > plot.left() => {
                                self.dope.sel.clear();
                                self.playing = false;
                                let f = self.x_frame(plot, pp.x).round();
                                self.set_frame(f);
                            }
                            None => {
                                // clicked a row name: select that bone
                                let row = ((pp.y - rect.top() - 2.0) / ROW_H).floor() as usize;
                                if let Some((Some(b), _, _)) = rows.get(row) {
                                    self.sel = Some(Sel { ch: ci, bone: *b });
                                }
                            }
                        }
                    }
                }
            });
        });
    }
}
