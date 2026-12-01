//! Autosave with crash recovery, and named versions (with viewport thumbnails) kept
//! inside the scene file.

use super::*;
use crate::io::Version;
use base64::Engine;
use std::collections::HashMap;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const AUTOSAVE_EVERY: Duration = Duration::from_secs(45);

pub struct HistoryState {
    last_autosave: Instant,
    /// An autosave left by a session that didn't close cleanly.
    pub recover: Option<PathBuf>,
    pub versions: Vec<Version>,
    pub open: bool,
    name: String,
    /// Version index waiting for its thumbnail screenshot.
    pending_shot: Option<usize>,
    /// A thumbnail file waiting for a screenshot (library poses).
    pending_file: Option<PathBuf>,
    pub view_rect: Rect,
    thumbs: HashMap<String, egui::TextureHandle>,
}

impl Default for HistoryState {
    fn default() -> Self {
        let p = autosave_path();
        HistoryState {
            last_autosave: Instant::now(),
            recover: p.exists().then_some(p),
            versions: vec![],
            open: false,
            name: String::new(),
            pending_shot: None,
            pending_file: None,
            view_rect: Rect::NOTHING,
            thumbs: HashMap::new(),
        }
    }
}

pub fn autosave_path() -> PathBuf {
    dirs::config_dir().unwrap_or_else(std::env::temp_dir).join("puppeteer").join("autosave.pup")
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// "just now", "5 min ago", "3 h ago", or a UTC date.
pub fn when(t: u64) -> String {
    let age = now_secs().saturating_sub(t);
    match age {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", age / 60),
        3600..=86_399 => format!("{} h ago", age / 3600),
        _ => {
            // civil date from days since 1970-01-01 (Howard Hinnant's algorithm)
            let z = (t / 86_400) as i64 + 719_468;
            let era = z.div_euclid(146_097);
            let doe = z - era * 146_097;
            let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
            let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
            let mp = (5 * doy + 2) / 153;
            let d = doy - (153 * mp + 2) / 5 + 1;
            let m = if mp < 10 { mp + 3 } else { mp - 9 };
            let y = yoe + era * 400 + i64::from(m <= 2);
            format!("{y}-{m:02}-{d:02}")
        }
    }
}

/// Crop a screenshot to `rect` (points) and shrink it to at most `max` pixels wide, as PNG.
fn crop_png(img: &egui::ColorImage, rect: Rect, ppp: f32, max: u32) -> Option<Vec<u8>> {
    let [w, h] = img.size;
    let (x0, y0) = (((rect.min.x * ppp) as usize).min(w), ((rect.min.y * ppp) as usize).min(h));
    let (x1, y1) = (((rect.max.x * ppp) as usize).min(w), ((rect.max.y * ppp) as usize).min(h));
    if x1 <= x0 + 4 || y1 <= y0 + 4 {
        return None;
    }
    let mut buf = image::RgbaImage::new((x1 - x0) as u32, (y1 - y0) as u32);
    for y in y0..y1 {
        for x in x0..x1 {
            let c = img.pixels[y * w + x];
            buf.put_pixel((x - x0) as u32, (y - y0) as u32, image::Rgba([c.r(), c.g(), c.b(), 255]));
        }
    }
    if buf.width() > max {
        let nh = (buf.height() as f32 * max as f32 / buf.width() as f32).round().max(1.0) as u32;
        buf = image::imageops::resize(&buf, max, nh, image::imageops::FilterType::Triangle);
    }
    let mut out = std::io::Cursor::new(Vec::new());
    buf.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

impl App {
    pub(super) fn autosave_tick(&mut self) {
        if self.history.recover.is_some() {
            return; // don't overwrite the file we may recover from
        }
        if self.dirty && self.history.last_autosave.elapsed() >= AUTOSAVE_EVERY {
            self.history.last_autosave = Instant::now();
            self.write_autosave();
        }
    }

    pub(super) fn write_autosave(&self) {
        let p = autosave_path();
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = io::save_with_versions(&p, &self.scene, &self.history.versions);
    }

    /// Nothing left to recover after a clean save or exit.
    pub(super) fn clear_autosave(&mut self) {
        if self.history.recover.is_none() {
            let _ = std::fs::remove_file(autosave_path());
        }
    }

    pub(super) fn recovery_window(&mut self, ctx: &egui::Context) {
        let Some(p) = self.history.recover.clone() else { return };
        let mut choice = None;
        egui::Window::new("Recover unsaved work?").collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0)).show(ctx, |ui| {
            let age = std::fs::metadata(&p)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| when(d.as_secs()))
                .unwrap_or_default();
            ui.label(format!("Puppeteer RS didn't close normally last time. An autosaved scene from {age} is available."));
            ui.horizontal(|ui| {
                if ui.button("Recover it").clicked() {
                    choice = Some(true);
                }
                if ui.button("Discard").clicked() {
                    choice = Some(false);
                }
            });
        });
        match choice {
            Some(true) => {
                match io::load_with_versions(&p) {
                    Ok((s, v)) => {
                        self.checkpoint();
                        self.scene = s;
                        self.history.versions = v;
                        self.path = None;
                        self.sel = None;
                        self.after_structure_change();
                        self.dirty = true;
                        self.status = "Recovered the autosaved scene: save it with Ctrl+S".into();
                    }
                    Err(e) => self.status = format!("Recovery failed: {e}"),
                }
                self.history.recover = None;
            }
            Some(false) => {
                let _ = std::fs::remove_file(&p);
                self.history.recover = None;
            }
            None => {}
        }
    }

    pub(super) fn save_version(&mut self, ctx: &egui::Context, name: &str) {
        let name = if name.trim().is_empty() { format!("Version {}", self.history.versions.len() + 1) } else { name.trim().to_string() };
        self.history.versions.push(Version { name: name.clone(), time: now_secs(), scene: self.scene.clone(), thumb: String::new() });
        self.history.pending_shot = Some(self.history.versions.len() - 1);
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
        self.dirty = true;
        self.status = format!("Saved version \"{name}\" (kept in the scene file when you save)");
    }

    /// Screenshots arrive as events: crop the 3D view into the pending version's thumbnail.
    pub(super) fn handle_screenshots(&mut self, ctx: &egui::Context) {
        let shots: Vec<std::sync::Arc<egui::ColorImage>> = ctx.input(|i| {
            i.raw.events.iter().filter_map(|e| if let egui::Event::Screenshot { image, .. } = e { Some(image.clone()) } else { None }).collect()
        });
        let Some(img) = shots.last() else { return };
        let ppp = ctx.pixels_per_point();
        if let Some(p) = self.history.pending_file.take() {
            if let Some(png) = crop_png(img, self.history.view_rect, ppp, 160) {
                let _ = std::fs::write(p, png);
                self.lib_thumbs_changed();
            }
        }
        let Some(i) = self.history.pending_shot.take() else { return };
        if let (Some(v), Some(png)) = (self.history.versions.get_mut(i), crop_png(img, self.history.view_rect, ppp, 200)) {
            v.thumb = base64::engine::general_purpose::STANDARD.encode(png);
        }
    }

    /// Ask for a screenshot of the 3D view saved as a thumbnail file.
    pub(super) fn request_thumb_file(&mut self, ctx: &egui::Context, path: PathBuf) {
        self.history.pending_file = Some(path);
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
    }

    fn thumb(&mut self, ctx: &egui::Context, key: &str, b64: &str) -> Option<egui::TextureHandle> {
        if let Some(t) = self.history.thumbs.get(key) {
            return Some(t.clone());
        }
        let png = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
        let img = image::load_from_memory(&png).ok()?.to_rgba8();
        let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
        let t = ctx.load_texture(key, ci, egui::TextureOptions::LINEAR);
        self.history.thumbs.insert(key.into(), t.clone());
        Some(t)
    }

    pub(super) fn versions_window(&mut self, ctx: &egui::Context) {
        if !self.history.open {
            return;
        }
        let mut open = true;
        let (mut restore, mut delete, mut save) = (None, None, false);
        let thumbs: Vec<Option<egui::TextureHandle>> = (0..self.history.versions.len())
            .map(|i| {
                let v = &self.history.versions[i];
                let (key, b64) = (format!("v{}-{}", v.time, v.name), v.thumb.clone());
                if b64.is_empty() { None } else { self.thumb(ctx, &key, &b64) }
            })
            .collect();
        egui::Window::new("Versions").open(&mut open).default_width(300.0).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.history.name).hint_text("Name, e.g. Blocking").desired_width(170.0));
                if ui.button("Save version").clicked() {
                    save = true;
                }
            });
            ui.label(egui::RichText::new("Versions are stored inside the .pup file.").size(11.0).color(Color32::GRAY));
            ui.separator();
            if self.history.versions.is_empty() {
                ui.label("No versions yet.");
            }
            egui::ScrollArea::vertical().max_height(460.0).show(ui, |ui| {
                for (i, v) in self.history.versions.iter().enumerate().rev() {
                    ui.horizontal(|ui| {
                        match &thumbs[i] {
                            Some(t) => {
                                ui.add(egui::Image::new(t).max_size(vec2(96.0, 64.0)));
                            }
                            None => {
                                ui.allocate_exact_size(vec2(96.0, 64.0), Sense::hover());
                            }
                        }
                        ui.vertical(|ui| {
                            ui.strong(&v.name);
                            let keys: usize = v.scene.characters.iter().flat_map(|c| c.bones.iter().flat_map(|b| b.curves.iter())).map(|c| c.keys.len()).sum();
                            ui.label(format!("{} - {} characters, {keys} keys", when(v.time), v.scene.characters.len()));
                            ui.horizontal(|ui| {
                                if ui.small_button("Restore").on_hover_text("Replace the scene (Ctrl+Z brings it back)").clicked() {
                                    restore = Some(i);
                                }
                                if ui.small_button("Delete").clicked() {
                                    delete = Some(i);
                                }
                            });
                        });
                    });
                    ui.separator();
                }
            });
        });
        self.history.open = open;
        if save {
            let n = std::mem::take(&mut self.history.name);
            self.save_version(ctx, &n);
        }
        if let Some(i) = restore {
            self.checkpoint();
            self.scene = self.history.versions[i].scene.clone();
            self.after_structure_change();
            self.status = format!("Restored \"{}\" (Ctrl+Z to go back)", self.history.versions[i].name);
        }
        if let Some(i) = delete {
            self.history.versions.remove(i);
            self.dirty = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_thumbnails() {
        assert_eq!(when(0), "1970-01-01");
        assert_eq!(when(now_secs() - 180), "3 min ago");
        let img = egui::ColorImage::new([400, 300], Color32::RED);
        let png = crop_png(&img, Rect::from_min_max(pos2(100.0, 50.0), pos2(300.0, 250.0)), 1.0, 100).unwrap();
        let back = image::load_from_memory(&png).unwrap();
        assert_eq!((back.width(), back.height()), (100, 100));
        assert!(crop_png(&img, Rect::NOTHING, 1.0, 100).is_none());
    }
}
