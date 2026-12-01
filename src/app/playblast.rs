//! Playblast: record the 3D view frame by frame to a PNG sequence or an animated GIF, with
//! the scene name and frame number burned in. Turntable spins the camera around the pose.

use super::*;
use image::RgbaImage;

pub struct BlastState {
    pub open: bool,
    pub gif: bool,
    pub turntable: bool,
    spin_frames: i32,
    max_width: u32,
    run: Option<Run>,
    /// A GIF being encoded on a background thread; the message arrives when it's written.
    writing: Option<std::sync::mpsc::Receiver<String>>,
}

impl Default for BlastState {
    fn default() -> Self {
        BlastState { open: false, gif: true, turntable: false, spin_frames: 48, max_width: 640, run: None, writing: None }
    }
}

struct Run {
    gif: bool,
    turntable: bool,
    frames: Vec<f32>,
    idx: usize,
    waiting: bool,
    settle: u8,
    out: PathBuf,
    images: Vec<RgbaImage>,
    yaw0: f32,
    frame0: f32,
    max_width: u32,
    fps: f32,
    label: String,
}

/// Crop the 3D view out of a window screenshot, scaled down to at most `max_w` pixels wide.
pub(super) fn crop_rgba(img: &egui::ColorImage, rect: Rect, ppp: f32, max_w: u32) -> Option<RgbaImage> {
    let [w, h] = img.size;
    let (x0, y0) = (((rect.min.x * ppp) as usize).min(w), ((rect.min.y * ppp) as usize).min(h));
    let (x1, y1) = (((rect.max.x * ppp) as usize).min(w), ((rect.max.y * ppp) as usize).min(h));
    if x1 <= x0 + 4 || y1 <= y0 + 4 {
        return None;
    }
    let mut buf = RgbaImage::new((x1 - x0) as u32, (y1 - y0) as u32);
    for y in y0..y1 {
        for x in x0..x1 {
            let c = img.pixels[y * w + x];
            buf.put_pixel((x - x0) as u32, (y - y0) as u32, image::Rgba([c.r(), c.g(), c.b(), 255]));
        }
    }
    if buf.width() > max_w {
        let nh = (buf.height() as f32 * max_w as f32 / buf.width() as f32).round().max(1.0) as u32;
        buf = image::imageops::resize(&buf, max_w, nh, image::imageops::FilterType::Triangle);
    }
    Some(buf)
}

pub fn write_gif(path: &std::path::Path, frames: Vec<RgbaImage>, fps: f32) -> Result<(), String> {
    use image::codecs::gif::{GifEncoder, Repeat};
    // write next to the target and rename, so a half-written GIF never sits at the real path
    let tmp = path.with_extension("gif.tmp");
    {
        let file = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
        let mut enc = GifEncoder::new_with_speed(std::io::BufWriter::new(file), 10);
        enc.set_repeat(Repeat::Infinite).map_err(|e| e.to_string())?;
        let delay = image::Delay::from_numer_denom_ms(1000, fps.round().max(1.0) as u32);
        enc.encode_frames(frames.into_iter().map(|im| image::Frame::from_parts(im, 0, 0, delay))).map_err(|e| e.to_string())?;
    }
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

impl App {
    /// Recording, or still writing the GIF.
    pub(super) fn playblast_busy(&self) -> bool {
        self.blast.run.is_some() || self.blast.writing.is_some()
    }

    pub(super) fn recording(&self) -> bool {
        self.blast.run.is_some()
    }

    fn scene_label(&self) -> String {
        self.path.as_ref().and_then(|p| p.file_stem()).map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "untitled".into())
    }

    pub(super) fn playblast_window(&mut self, ctx: &egui::Context) {
        if !self.blast.open || self.recording() {
            return;
        }
        let mut open = true;
        let mut go = false;
        egui::Window::new("Playblast").open(&mut open).default_width(300.0).resizable(false).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.radio_value(&mut self.blast.turntable, false, "Frame range");
                ui.radio_value(&mut self.blast.turntable, true, "Turntable");
            });
            if self.blast.turntable {
                ui.add(egui::Slider::new(&mut self.blast.spin_frames, 12..=240).text("frames per turn"));
                ui.label(egui::RichText::new("Spins the camera once around the pose on this frame.").size(11.0).color(Color32::GRAY));
            } else {
                ui.label(format!("Frames {} to {} at {} fps", self.scene.start, self.scene.end, self.scene.fps));
            }
            ui.horizontal(|ui| {
                ui.radio_value(&mut self.blast.gif, true, "Animated GIF");
                ui.radio_value(&mut self.blast.gif, false, "PNG sequence");
            });
            ui.add(egui::Slider::new(&mut self.blast.max_width, 240..=1920).text("max width (px)"));
            ui.label(egui::RichText::new("Records the 3D view as it looks now: frame the shot first. Esc stops.").size(11.0).color(Color32::GRAY));
            if ui.button("Record...").clicked() {
                go = true;
            }
        });
        self.blast.open = open;
        if go {
            let label = self.scene_label();
            let out = if self.blast.gif {
                rfd::FileDialog::new().add_filter("Animated GIF", &["gif"]).set_file_name(format!("{label}.gif")).save_file()
            } else {
                rfd::FileDialog::new().set_title("Folder for the PNG frames").pick_folder()
            };
            if let Some(out) = out {
                self.playblast_start(out);
            }
        }
    }

    pub(super) fn playblast_start(&mut self, out: PathBuf) {
        let (gif, turntable, max_width) = (self.blast.gif, self.blast.turntable, self.blast.max_width);
        let frames: Vec<f32> = if turntable {
            vec![self.frame.round(); self.blast.spin_frames.max(2) as usize]
        } else {
            (self.scene.start..=self.scene.end.max(self.scene.start)).map(|f| f as f32).collect()
        };
        self.playing = false;
        self.blast.run = Some(Run {
            gif,
            turntable,
            frames,
            idx: 0,
            waiting: false,
            settle: 2,
            out,
            images: vec![],
            yaw0: self.cam.yaw,
            frame0: self.frame,
            max_width,
            fps: if turntable { 24.0 } else { self.scene.fps },
            label: self.scene_label(),
        });
    }

    /// Called every update before drawing: move to the next frame, then ask for a screenshot.
    pub(super) fn playblast_tick(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.blast.writing {
            match rx.try_recv() {
                Ok(msg) => {
                    self.status = msg;
                    self.blast.writing = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(250)),
                Err(_) => self.blast.writing = None,
            }
        }
        let Some(r) = &mut self.blast.run else { return };
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.playblast_finish(true);
            return;
        }
        ctx.request_repaint();
        if r.waiting {
            return;
        }
        let n = r.frames.len();
        if r.settle > 0 {
            r.settle -= 1;
            self.frame = r.frames[r.idx];
            if r.turntable {
                self.cam.yaw = r.yaw0 + std::f32::consts::TAU * r.idx as f32 / n as f32;
            }
            self.needs_eval = true;
            self.status = format!("Recording {} of {n} (Esc stops)", r.idx + 1);
            return;
        }
        r.waiting = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
    }

    /// A screenshot arrived while recording: keep the frame. Returns false when not recording.
    pub(super) fn playblast_shot(&mut self, img: &egui::ColorImage, ppp: f32) -> bool {
        let rect = self.history.view_rect;
        let Some(r) = &mut self.blast.run else { return false };
        if !r.waiting {
            return true;
        }
        r.waiting = false;
        let Some(im) = crop_rgba(img, rect, ppp, r.max_width) else {
            self.status = "Playblast failed: the 3D view is too small".into();
            self.playblast_finish(true);
            return true;
        };
        if r.gif {
            r.images.push(im);
        } else {
            let p = r.out.join(format!("{}_{:04}.png", r.label, r.idx + 1));
            if let Err(e) = im.save(&p) {
                self.status = format!("Playblast failed: {e}");
                self.playblast_finish(true);
                return true;
            }
        }
        r.idx += 1;
        r.settle = 1;
        if r.idx >= r.frames.len() {
            self.playblast_finish(false);
        }
        true
    }

    fn playblast_finish(&mut self, stopped: bool) {
        let Some(r) = self.blast.run.take() else { return };
        self.frame = r.frame0;
        self.cam.yaw = r.yaw0;
        self.needs_eval = true;
        let n = if r.gif { r.images.len() } else { r.idx };
        if stopped && n == 0 {
            if !self.status.starts_with("Playblast failed") {
                self.status = "Playblast stopped".into();
            }
            return;
        }
        let early = if stopped { " (stopped early)" } else { "" };
        if r.gif {
            let (tx, rx) = std::sync::mpsc::channel();
            self.blast.writing = Some(rx);
            self.status = format!("Writing a {n}-frame GIF...");
            let (out, images, fps) = (r.out, r.images, r.fps);
            std::thread::spawn(move || {
                let _ = tx.send(match write_gif(&out, images, fps) {
                    Ok(()) => format!("Playblast: {n} frames written to {}{early}", out.display()),
                    Err(e) => format!("Playblast failed: {e}"),
                });
            });
        } else {
            self.status = format!("Playblast: {n} PNG frames written to {}{early}", r.out.display());
        }
    }

    /// Scene name and frame number in the corner of every recorded frame.
    pub(super) fn draw_burn_in(&self, painter: &egui::Painter, rect: Rect) {
        let Some(r) = &self.blast.run else { return };
        let text = if r.turntable {
            format!("{}   frame {}   turntable {}/{}", r.label, self.frame.round(), r.idx + 1, r.frames.len())
        } else {
            format!("{}   frame {}", r.label, self.frame.round())
        };
        let pos = rect.left_bottom() + vec2(10.0, -10.0);
        let galley = painter.layout_no_wrap(text, FontId::monospace(14.0), Color32::WHITE);
        let bg = Rect::from_min_size(pos - vec2(0.0, galley.size().y), galley.size()).expand(4.0);
        painter.rect_filled(bg, 3.0, Color32::from_black_alpha(150));
        painter.galley(bg.min + vec2(4.0, 4.0), galley, Color32::WHITE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::AnimationDecoder;

    #[test]
    fn writes_a_looping_gif() {
        let frames: Vec<RgbaImage> = (0..3u8).map(|i| RgbaImage::from_pixel(8, 6, image::Rgba([i * 80, 40, 200, 255]))).collect();
        let p = std::env::temp_dir().join(format!("puppeteer-test-{}.gif", std::process::id()));
        write_gif(&p, frames, 12.0).unwrap();
        let dec = image::codecs::gif::GifDecoder::new(std::io::BufReader::new(std::fs::File::open(&p).unwrap())).unwrap();
        let got = dec.into_frames().collect_frames().unwrap();
        assert_eq!(got.len(), 3);
        assert_eq!(got[0].buffer().dimensions(), (8, 6));
        assert!(!p.with_extension("gif.tmp").exists());
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn crops_the_view_and_scales_it_down() {
        let img = egui::ColorImage::new([200, 100], Color32::from_rgb(10, 20, 30));
        let r = Rect::from_min_max(pos2(10.0, 10.0), pos2(90.0, 50.0));
        let c = crop_rgba(&img, r, 2.0, 1000).unwrap();
        assert_eq!(c.dimensions(), (160, 80));
        assert_eq!(crop_rgba(&img, r, 2.0, 80).unwrap().dimensions(), (80, 40));
        assert!(crop_rgba(&img, Rect::from_min_size(pos2(0.0, 0.0), vec2(1.0, 1.0)), 1.0, 100).is_none());
    }
}
