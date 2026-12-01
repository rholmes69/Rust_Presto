//! "Pictures to poses": load 1-9 reference pictures (views of a character, or frames of
//! a motion), show them as see-through planes, read them with a vision model, let a
//! planner model fill a pose table, edit it, and apply it as keys.

use super::*;
use crate::llm::{self, Request};
use crate::openrouter as orr;
use crate::refpose::{self, PoseRow, VIEW_TAGS};

const MAX_PICTURES: usize = 9;

pub struct RefPic {
    name: String,
    b64: String,
    tex: egui::TextureHandle,
    aspect: f32,
    tag: usize,
    frame: i32,
    plane: bool,
}

pub struct RefState {
    pub open: bool,
    pics: Vec<RefPic>,
    /// true = the pictures are frames of a motion; false = views of one pose.
    sequence: bool,
    note: String,
    vision: String,
    planner: String,
    busy: bool,
    status: String,
    error: Option<String>,
    description: Option<String>,
    rows: Vec<PoseRow>,
    opacity: f32,
}

impl Default for RefState {
    fn default() -> Self {
        RefState {
            open: false,
            pics: vec![],
            sequence: false,
            note: String::new(),
            vision: String::new(),
            planner: String::new(),
            busy: false,
            status: String::new(),
            error: None,
            description: None,
            rows: vec![],
            opacity: 0.35,
        }
    }
}

impl App {
    fn ref_character(&self) -> Option<usize> {
        self.sel.map(|s| s.ch).or((!self.scene.characters.is_empty()).then_some(0))
    }

    pub(super) fn ref_add_picture(&mut self, ctx: &egui::Context, name: String, bytes: &[u8]) {
        if self.refs.pics.len() >= MAX_PICTURES {
            self.status = format!("At most {MAX_PICTURES} pictures");
            return;
        }
        match llm::prepare_image(bytes) {
            Ok((b64, rgba)) => {
                let img = image::imageops::thumbnail(&rgba, 512, (512.0 * rgba.height() as f32 / rgba.width().max(1) as f32).max(1.0) as u32);
                let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
                let tex = ctx.load_texture(format!("ref-{}-{name}", self.refs.pics.len()), ci, egui::TextureOptions::LINEAR);
                let lower = name.to_lowercase();
                let tag = VIEW_TAGS.iter().position(|t| lower.contains(&t.to_lowercase())).unwrap_or(0);
                let n = self.refs.pics.len() as i32;
                let frame = self.scene.start + n * 12;
                let aspect = rgba.width() as f32 / rgba.height().max(1) as f32;
                self.refs.pics.push(RefPic { name, b64, tex, aspect, tag, frame, plane: true });
                self.refs.open = true;
            }
            Err(e) => self.status = e,
        }
    }

    fn ref_models(&self, vision: bool) -> Vec<String> {
        let mut out: Vec<String> = self.copilot_local_models(vision);
        out.extend(self.copilot_remote_models());
        out
    }

    fn ref_model_combo(&mut self, ui: &mut egui::Ui, label: &str, vision: bool) {
        let cur = if vision { self.refs.vision.clone() } else { self.refs.planner.clone() };
        let options = self.ref_models(vision);
        let shown = if cur.is_empty() { "Auto (as the Copilot)".to_string() } else { llm::display_model(&cur) };
        let mut pick = None;
        ui.label(label);
        egui::ComboBox::from_id_salt(format!("ref-{label}")).selected_text(shown).width(210.0).show_ui(ui, |ui| {
            if ui.selectable_label(cur.is_empty(), "Auto (as the Copilot)").clicked() {
                pick = Some(String::new());
            }
            for m in &options {
                if ui.selectable_label(&cur == m, llm::display_model(m)).clicked() {
                    pick = Some(m.clone());
                }
            }
        });
        if let Some(p) = pick {
            if vision {
                self.refs.vision = p;
            } else {
                self.refs.planner = p;
            }
        }
    }

    fn ref_start(&mut self) {
        let Some(ci) = self.ref_character() else {
            self.refs.error = Some("Add a character first".into());
            return;
        };
        let planner = if self.refs.planner.is_empty() { self.copilot_builder() } else { Some(self.refs.planner.clone()) };
        let Some(planner) = planner else {
            self.refs.error = Some(format!("No planner model: `ollama pull {}` or add an OpenRouter model.", llm::RECOMMENDED_MODEL));
            return;
        };
        let vision = if self.refs.vision.is_empty() { self.copilot_vision(&planner) } else { Some(self.refs.vision.clone()) };
        let Some(vision) = vision else {
            self.refs.error = Some(format!("Reading pictures needs a vision model: `ollama pull {}` or a cloud model.", llm::RECOMMENDED_VISION));
            return;
        };
        if (orr::is_remote(&planner) || orr::is_remote(&vision)) && !orr::has_key() {
            self.refs.error = Some("A cloud model is selected: add your OpenRouter key in the Copilot's settings first.".into());
            return;
        }
        let pictures = self
            .refs
            .pics
            .iter()
            .map(|p| {
                let what = if self.refs.sequence { format!("frame {} of the motion ({} view)", p.frame, VIEW_TAGS[p.tag]) } else { format!("the {} view (all pictures show one pose; use frame {})", VIEW_TAGS[p.tag], self.frame.round()) };
                (what, p.b64.clone())
            })
            .collect();
        let bones = self.scene.characters[ci].bones.iter().map(|b| b.name.clone()).collect();
        self.refs.busy = true;
        self.refs.error = None;
        self.refs.status = "Starting…".into();
        self.copilot_client_send(Request::PosePlan(llm::PoseReq { vision_model: vision, planner_model: planner, pictures, bones, note: self.refs.note.clone() }));
    }

    pub(super) fn ref_status(&mut self, s: String) {
        self.refs.status = s;
    }

    pub(super) fn ref_planned(&mut self, r: Result<(String, Vec<PoseRow>, f32), String>) {
        self.refs.busy = false;
        match r {
            Ok((desc, rows, secs)) => {
                self.refs.status = format!("{} pose rows planned in {secs:.0}s: check them, then Apply", rows.len());
                self.refs.description = Some(desc);
                self.refs.rows = rows;
            }
            Err(e) => {
                self.refs.status.clear();
                self.refs.error = Some(e);
            }
        }
    }

    fn ref_apply(&mut self) {
        let Some(ci) = self.ref_character() else { return };
        self.checkpoint();
        let rows = self.refs.rows.clone();
        let (n, unknown) = refpose::apply_rows(&mut self.scene.characters[ci], &rows);
        if let Some(max) = rows.iter().map(|r| r.frame).reduce(f32::max) {
            self.scene.end = self.scene.end.max(max.ceil() as i32);
        }
        self.needs_eval = true;
        self.status = format!("Applied {n} pose rows as keys to {}", self.scene.characters[ci].name);
        if !unknown.is_empty() {
            self.refs.error = Some(format!("Skipped bones this character doesn't have: {}", unknown.join(", ")));
        }
    }

    pub(super) fn refpose_window(&mut self, ctx: &egui::Context) {
        if !self.refs.open {
            return;
        }
        let mut open = true;
        let mut action = None::<&str>;
        let (mut remove, mut del_row) = (None, None);
        let bones: Vec<String> = self.ref_character().map(|c| self.scene.characters[c].bones.iter().map(|b| b.name.clone()).collect()).unwrap_or_default();
        egui::Window::new("Pictures to poses").open(&mut open).default_width(560.0).default_pos([640.0, 90.0]).show(ctx, |ui| {
            ui.label("Load 1-9 reference pictures of a character: several views of one pose, or frames of a motion. The planner turns them into a pose table you can edit, then Apply sets the keys.");
            ui.horizontal(|ui| {
                if ui.button("Add pictures…").clicked() {
                    action = Some("add");
                }
                ui.checkbox(&mut self.refs.sequence, "Frames of a motion").on_hover_text("Each picture is a moment in time: give it a frame number");
            });
            egui::ScrollArea::horizontal().id_salt("ref-pics").show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (i, p) in self.refs.pics.iter_mut().enumerate() {
                        ui.vertical(|ui| {
                            ui.add(egui::Image::new(&p.tex).max_size(vec2(100.0, 80.0)));
                            egui::ComboBox::from_id_salt(format!("ref-tag-{i}")).selected_text(VIEW_TAGS[p.tag]).width(70.0).show_ui(ui, |ui| {
                                for (t, name) in VIEW_TAGS.iter().enumerate() {
                                    ui.selectable_value(&mut p.tag, t, *name);
                                }
                            });
                            if self.refs.sequence {
                                ui.add(egui::DragValue::new(&mut p.frame).range(0..=100_000).prefix("frame "));
                            }
                            ui.horizontal(|ui| {
                                ui.checkbox(&mut p.plane, "show").on_hover_text("Show this picture as a see-through plane in the 3D view");
                                if ui.small_button("x").on_hover_text(&p.name).clicked() {
                                    remove = Some(i);
                                }
                            });
                        });
                    }
                });
            });
            ui.add(egui::Slider::new(&mut self.refs.opacity, 0.05..=0.9).text("picture opacity"));
            ui.horizontal(|ui| {
                ui.label("Notes");
                ui.add(egui::TextEdit::singleline(&mut self.refs.note).hint_text("e.g. he is reaching for a high shelf").desired_width(380.0));
            });
            ui.horizontal(|ui| self.ref_model_combo(ui, "Vision model", true));
            ui.horizontal(|ui| self.ref_model_combo(ui, "Planner model", false));
            ui.horizontal(|ui| {
                if ui.add_enabled(!self.refs.pics.is_empty() && !self.refs.busy, egui::Button::new("1. Read pictures and plan poses")).clicked() {
                    action = Some("plan");
                }
                if self.refs.busy {
                    ui.spinner();
                }
                ui.label(&self.refs.status);
            });
            if let Some(e) = &self.refs.error {
                ui.colored_label(Color32::from_rgb(200, 40, 30), e);
            }
            if let Some(d) = &self.refs.description {
                egui::CollapsingHeader::new("What the vision model saw").id_salt("ref-desc").show(ui, |ui| {
                    egui::ScrollArea::vertical().max_height(110.0).show(ui, |ui| ui.label(d));
                });
            }
            ui.separator();
            ui.horizontal(|ui| {
                ui.strong(format!("Pose table ({} rows)", self.refs.rows.len()));
                if ui.small_button("+ row").clicked() {
                    self.refs.rows.push(PoseRow { frame: self.frame.round(), bone: bones.first().cloned().unwrap_or_default(), rotation: [0.0; 3] });
                }
            });
            egui::ScrollArea::vertical().id_salt("ref-rows").max_height(220.0).show(ui, |ui| {
                egui::Grid::new("ref-grid").striped(true).spacing(vec2(4.0, 3.0)).show(ui, |ui| {
                    for h in ["Frame", "Bone", "Rotate X / Y / Z", ""] {
                        ui.strong(h);
                    }
                    ui.end_row();
                    for (i, r) in self.refs.rows.iter_mut().enumerate() {
                        ui.add(egui::DragValue::new(&mut r.frame).range(0.0..=100_000.0).max_decimals(0));
                        egui::ComboBox::from_id_salt(format!("ref-bone-{i}")).selected_text(r.bone.clone()).width(110.0).show_ui(ui, |ui| {
                            for b in &bones {
                                ui.selectable_value(&mut r.bone, b.clone(), b);
                            }
                        });
                        ui.horizontal(|ui| {
                            for k in 0..3 {
                                ui.add(egui::DragValue::new(&mut r.rotation[k]).speed(0.5).max_decimals(1).suffix("°"));
                            }
                        });
                        if ui.small_button("x").clicked() {
                            del_row = Some(i);
                        }
                        ui.end_row();
                    }
                });
            });
            if ui.add_enabled(!self.refs.rows.is_empty(), egui::Button::new("2. Apply as keys")).on_hover_text("Poses the character and keys every row (one undo step)").clicked() {
                action = Some("apply");
            }
        });
        self.refs.open = open;
        if let Some(i) = remove {
            self.refs.pics.remove(i);
        }
        if let Some(i) = del_row {
            self.refs.rows.remove(i);
        }
        match action {
            Some("add") => {
                if let Some(files) = rfd::FileDialog::new().add_filter("Pictures", &["png", "jpg", "jpeg"]).pick_files() {
                    for p in files {
                        if let Ok(b) = std::fs::read(&p) {
                            let n = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                            self.ref_add_picture(ctx, n, &b);
                        }
                    }
                }
            }
            Some("plan") => self.ref_start(),
            Some("apply") => self.ref_apply(),
            _ => {}
        }
    }

    /// See-through reference pictures standing around the character.
    pub(super) fn draw_reference_planes(&self, painter: &egui::Painter, view: &View) {
        if !self.refs.open {
            return;
        }
        let Some(ci) = self.ref_character() else { return };
        let ch = &self.scene.characters[ci];
        let w = ch.world_matrices();
        let root = w.first().map(|m| m.w_axis.truncate()).unwrap_or_default();
        let top = w.iter().map(|m| m.w_axis.z).fold(0.0f32, f32::max).max(20.0);
        let center = Vec3::new(root.x, root.y, 0.0);
        let alpha = (self.refs.opacity * 255.0) as u8;
        for p in self.refs.pics.iter().filter(|p| p.plane) {
            let Some(q) = refpose::picture_quad(VIEW_TAGS[p.tag], center, top + 10.0, p.aspect) else { continue };
            let pts: Vec<Pos2> = q.iter().filter_map(|v| view.project(*v)).collect();
            if pts.len() != 4 {
                continue;
            }
            let mut m = egui::Mesh::with_texture(p.tex.id());
            for (pp, uv) in pts.iter().zip([pos2(0.0, 0.0), pos2(1.0, 0.0), pos2(1.0, 1.0), pos2(0.0, 1.0)]) {
                m.vertices.push(egui::epaint::Vertex { pos: *pp, uv, color: Color32::from_white_alpha(alpha) });
            }
            m.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
            painter.add(egui::Shape::mesh(m));
        }
    }
}
