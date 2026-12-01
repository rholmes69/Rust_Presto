//! Library window: save and reuse characters, poses (with thumbnails) and animation clips.

use super::*;
use crate::library::{self as lib, Clip, Kind, Pose};
use std::collections::HashMap;

pub struct LibState {
    pub open: bool,
    kind: Kind,
    name: String,
    items: Option<Vec<(String, PathBuf)>>,
    thumbs: HashMap<String, Option<egui::TextureHandle>>,
}

impl Default for LibState {
    fn default() -> Self {
        LibState { open: false, kind: Kind::Poses, name: String::new(), items: None, thumbs: HashMap::new() }
    }
}

impl App {
    pub(super) fn lib_thumbs_changed(&mut self) {
        self.lib.thumbs.clear();
    }

    fn lib_character(&self) -> Option<usize> {
        self.sel.map(|s| s.ch).or((self.scene.characters.len() == 1).then_some(0))
    }

    fn lib_thumb(&mut self, ctx: &egui::Context, png: &std::path::Path) -> Option<egui::TextureHandle> {
        let key = png.to_string_lossy().to_string();
        if let Some(t) = self.lib.thumbs.get(&key) {
            return t.clone();
        }
        let t = std::fs::read(png).ok().and_then(|b| image::load_from_memory(&b).ok()).map(|img| {
            let img = img.to_rgba8();
            let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
            ctx.load_texture(&key, ci, egui::TextureOptions::LINEAR)
        });
        self.lib.thumbs.insert(key, t.clone());
        t
    }

    fn lib_save(&mut self, ctx: &egui::Context) {
        let Some(ci) = self.lib_character() else {
            self.status = "Select a character first".into();
            return;
        };
        let ch = &self.scene.characters[ci];
        let name = if self.lib.name.trim().is_empty() { ch.name.clone() } else { self.lib.name.trim().to_string() };
        let r = match self.lib.kind {
            Kind::Characters => lib::save(Kind::Characters, &name, ch),
            Kind::Poses => lib::save(Kind::Poses, &name, &Pose { name: name.clone(), bones: ch.pose_snapshot() }),
            Kind::Clips => {
                let clip = Clip::from_character(&name, ch);
                if clip.bones.is_empty() {
                    self.status = format!("{} has no animation to save", ch.name);
                    return;
                }
                lib::save(Kind::Clips, &name, &clip)
            }
        };
        match r {
            Ok(p) => {
                if self.lib.kind == Kind::Poses {
                    self.request_thumb_file(ctx, p.with_extension("png"));
                }
                self.status = format!("Saved \"{name}\" to your {} library", self.lib.kind.label().to_lowercase());
                self.lib.items = None;
                self.lib.name.clear();
            }
            Err(e) => self.status = format!("Couldn't save to the library: {e}"),
        }
    }

    fn lib_use(&mut self, path: &std::path::Path) {
        match self.lib.kind {
            Kind::Characters => match lib::load::<Character>(path) {
                Ok(mut c) => {
                    for b in &mut c.bones {
                        b.curves.resize(9, Default::default());
                    }
                    self.add_character(c);
                    self.needs_eval = true;
                }
                Err(e) => self.status = e,
            },
            Kind::Poses => {
                let Some(ci) = self.lib_character() else {
                    self.status = "Select the character to pose".into();
                    return;
                };
                match lib::load::<Pose>(path) {
                    Ok(p) => {
                        self.checkpoint();
                        let n = self.scene.characters[ci].paste_pose(&p.bones);
                        self.key_pose_if_auto(ci);
                        self.status = format!("Applied pose \"{}\" to {n} bones", p.name);
                    }
                    Err(e) => self.status = e,
                }
            }
            Kind::Clips => {
                let Some(ci) = self.lib_character() else {
                    self.status = "Select the character to animate".into();
                    return;
                };
                match lib::load::<Clip>(path) {
                    Ok(clip) => {
                        self.checkpoint();
                        let at = self.frame.round();
                        let n = clip.apply(&mut self.scene.characters[ci], at);
                        if let Some((a, b)) = clip.span() {
                            self.scene.end = self.scene.end.max((at + b - a).ceil() as i32);
                        }
                        self.needs_eval = true;
                        self.status = if n == 0 {
                            format!("\"{}\" doesn't fit {}: no bones with the same names", clip.name, self.scene.characters[ci].name)
                        } else {
                            format!("Applied clip \"{}\" to {n} bones, starting on frame {at}", clip.name)
                        };
                    }
                    Err(e) => self.status = e,
                }
            }
        }
    }

    pub(super) fn library_window(&mut self, ctx: &egui::Context) {
        if !self.lib.open {
            return;
        }
        let mut open = true;
        let mut use_item = None;
        let mut delete = None;
        let mut save = false;
        if self.lib.items.is_none() {
            self.lib.items = Some(lib::list(self.lib.kind));
        }
        let items = self.lib.items.clone().unwrap_or_default();
        let thumbs: Vec<Option<egui::TextureHandle>> = if self.lib.kind == Kind::Poses {
            items.iter().map(|(_, p)| self.lib_thumb(ctx, &p.with_extension("png"))).collect()
        } else {
            vec![None; items.len()]
        };
        let who = self.lib_character().map(|c| self.scene.characters[c].name.clone());
        egui::Window::new("Library").open(&mut open).default_width(320.0).show(ctx, |ui| {
            ui.horizontal(|ui| {
                for k in Kind::ALL {
                    if ui.selectable_label(self.lib.kind == k, k.label()).clicked() && self.lib.kind != k {
                        self.lib.kind = k;
                        self.lib.items = None;
                    }
                }
            });
            ui.separator();
            let what = match self.lib.kind {
                Kind::Characters => "the selected character (its rig and parts)",
                Kind::Poses => "the selected character's current pose",
                Kind::Clips => "the selected character's animation",
            };
            ui.label(egui::RichText::new(format!("Save {what}:")).size(12.0));
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.lib.name).hint_text(who.clone().unwrap_or_else(|| "Name".into())).desired_width(170.0));
                if ui.add_enabled(who.is_some(), egui::Button::new("Save")).clicked() {
                    save = true;
                }
            });
            ui.separator();
            if items.is_empty() {
                ui.label(egui::RichText::new("Nothing saved yet.").color(Color32::GRAY));
            }
            let verb = match self.lib.kind {
                Kind::Characters => "Add",
                Kind::Poses => "Apply",
                Kind::Clips => "Apply here",
            };
            egui::ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
                for (i, (name, path)) in items.iter().enumerate() {
                    ui.horizontal(|ui| {
                        if let Some(t) = &thumbs[i] {
                            ui.add(egui::Image::new(t).max_size(vec2(56.0, 42.0)));
                        }
                        ui.label(name);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("x").on_hover_text("Remove from the library").clicked() {
                                delete = Some(path.clone());
                            }
                            let hint = match self.lib.kind {
                                Kind::Clips => "Put the clip on the selected character, starting on the current frame",
                                Kind::Poses => "Pose the selected character (keys it when Auto key is on)",
                                Kind::Characters => "Add this character to the scene",
                            };
                            if ui.button(verb).on_hover_text(hint).clicked() {
                                use_item = Some(path.clone());
                            }
                        });
                    });
                }
            });
        });
        self.lib.open = open;
        if save {
            self.lib_save(ctx);
        }
        if let Some(p) = use_item {
            self.lib_use(&p);
        }
        if let Some(p) = delete {
            let _ = std::fs::remove_file(&p);
            let _ = std::fs::remove_file(p.with_extension("png"));
            self.lib.items = None;
            self.lib.thumbs.clear();
        }
    }
}
