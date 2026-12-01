//! Puppeteer RS user interface: 3D viewport (pose with rotation rings), outliner,
//! inspector, timeline with playback, and a graph editor for the animation curves.

use crate::anim::Interp;
use crate::camera::{ray_plane, Camera, View};
use crate::ik;
use crate::io;
use crate::prims::{part_mesh, PartShape};
use crate::render::{DrawItem, FrameData, Renderer};
use crate::rig::{Bone, Character, Part, Scene, CHANNELS, DEFAULT_POSE};
use crate::templates;
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CursorIcon, FontId, Key, Modifiers, PointerButton, Pos2, Rect, Sense, Stroke,
};
use glam::{Mat4, Quat, Vec3};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

mod copilot_ui;
mod dopesheet;
mod history;
mod library_ui;
mod mcp_ui;
mod onion;
mod playblast;
mod refpose_ui;
mod voice_ui;

#[derive(Clone, Copy, PartialEq, Debug)]
struct Sel {
    ch: usize,
    bone: usize,
}

enum Drag {
    None,
    Orbit,
    Pan,
    /// Turning one rotate channel with a ring.
    Rotate { channel: usize, axis: Vec3, center: Pos2, last: f32 },
    /// Sliding the character root along the floor.
    MoveRoot { plane_z: f32, start_hit: Vec3, start: [f32; 2] },
    /// Dragging a hand or foot; the limb above follows (IK).
    Ik { plane_p: Vec3, plane_n: Vec3 },
}

const RING_COLORS: [Color32; 3] = [
    Color32::from_rgb(225, 60, 60),
    Color32::from_rgb(60, 175, 70),
    Color32::from_rgb(60, 110, 230),
];
const CURVE_COLORS: [Color32; 9] = [
    Color32::from_rgb(230, 90, 90),
    Color32::from_rgb(90, 190, 90),
    Color32::from_rgb(90, 130, 235),
    Color32::from_rgb(240, 120, 60),
    Color32::from_rgb(60, 200, 160),
    Color32::from_rgb(160, 110, 240),
    Color32::from_rgb(200, 170, 60),
    Color32::from_rgb(120, 200, 230),
    Color32::from_rgb(230, 120, 200),
];
const KEY_YELLOW: Color32 = Color32::from_rgb(240, 190, 40);

const HELP: &str = "Mouse (viewport)
  Left click a body part: select its bone
  Drag a coloured ring: rotate the bone (X red, Y green, Z blue)
  Drag the purple square on a hand or foot: the limb reaches (IK)
  Drag the selected root bone's body: slide the character
  Right drag: orbit   Shift+Right / Middle: pan   Wheel: zoom
Keys
  Space: play / pause    Left / Right: previous / next frame
  Home / End: first / last frame
  K: key the selected bone   Shift+K: key the whole character
  Delete: remove the selected bone's keys on this frame
  Ctrl+Z / Ctrl+Y: undo / redo   F: frame everything
  Ctrl+N / Ctrl+O / Ctrl+S: new / open / save
  Ctrl+L: AI Copilot (describe a pose or an animation)
Timeline
  Click or drag the ruler to scrub; yellow marks are keys.
  Auto key records every pose change as a key.
Graph editor (G)
  Drag keys to change their time and value; pick Smooth,
  Linear or Step for the selected key.
Dope sheet (D)
  Click or box-select keys, drag to retime, Scale timing,
  Loop. Ctrl+C / Ctrl+V copy and paste a pose, M mirrors it
  left <-> right, H holds the previous key on this frame.
Onion skin (O) and Trail (T)
  Ghosts of earlier (blue) and later (red) frames; the
  selected joint's path, click a key dot to jump to it.";

pub struct App {
    scene: Scene,
    sel: Option<Sel>,
    cam: Camera,
    renderer: Arc<Mutex<Renderer>>,
    undo: Vec<Scene>,
    redo: Vec<Scene>,
    frame: f32,
    playing: bool,
    needs_eval: bool,
    auto_key: bool,
    show_graph: bool,
    show_skeleton: bool,
    graph_sel: Option<(usize, usize)>,
    graph_drag: bool,
    path: Option<PathBuf>,
    dirty: bool,
    status: String,
    drag: Drag,
    hover_ring: Option<usize>,
    editing: bool,
    title: String,
    copilot: copilot_ui::Copilot,
    show_dope: bool,
    dope: dopesheet::DopeState,
    onion: onion::OnionState,
    history: history::HistoryState,
    lib: library_ui::LibState,
    refs: refpose_ui::RefState,
    blast: playblast::BlastState,
    mcp: mcp_ui::McpState,
    voice: voice_ui::VoiceState,
    /// Edits to a .L / .R bone's build also go to its partner.
    symmetry: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        cc.egui_ctx.set_visuals(egui::Visuals::light());
        let gl = cc.gl.as_ref().expect("Puppeteer RS needs the glow (OpenGL) renderer");
        let mut app = App {
            scene: templates::starter_scene(),
            sel: None,
            cam: Camera { target: Vec3::new(20.0, 0.0, 65.0), dist: 330.0, ..Camera::default() },
            renderer: Arc::new(Mutex::new(Renderer::new(gl))),
            undo: vec![],
            redo: vec![],
            frame: 1.0,
            playing: false,
            needs_eval: true,
            auto_key: false,
            show_graph: false,
            show_skeleton: true,
            graph_sel: None,
            graph_drag: false,
            path: None,
            dirty: false,
            status: "Space plays the starter animation. Click a body part, then drag the rings to pose it.".into(),
            drag: Drag::None,
            hover_ring: None,
            editing: false,
            title: String::new(),
            copilot: copilot_ui::Copilot::new(&cc.egui_ctx),
            show_dope: false,
            dope: Default::default(),
            onion: Default::default(),
            history: Default::default(),
            lib: Default::default(),
            refs: Default::default(),
            blast: Default::default(),
            mcp: Default::default(),
            voice: Default::default(),
            symmetry: true,
        };
        // startup flags (handy for demos and screenshots): --frame N, --select Character/Bone, --graph
        let args: Vec<String> = std::env::args().collect();
        let after = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned();
        if let Some(f) = after("--frame").and_then(|f| f.parse::<f32>().ok()) {
            app.frame = f;
        }
        if let Some((cn, bn)) = after("--select").as_deref().and_then(|s| s.split_once('/')) {
            if let Some(ci) = app.scene.find_character(cn) {
                if let Some(bi) = app.scene.characters[ci].find(bn) {
                    app.sel = Some(Sel { ch: ci, bone: bi });
                }
            }
        }
        app.show_graph = args.iter().any(|a| a == "--graph");
        app.show_dope = args.iter().any(|a| a == "--dope");
        app.onion.on = args.iter().any(|a| a == "--onion");
        app.onion.trail = args.iter().any(|a| a == "--trail");
        if args.iter().any(|a| a == "--mcp") {
            app.copilot_enable_mcp_for_session();
        }
        // --pictures a.png,b.png opens "Pictures to poses" with those pictures loaded
        for p in after("--pictures").iter().flat_map(|s| s.split(',').map(str::to_string).collect::<Vec<_>>()) {
            match std::fs::read(&p) {
                Ok(b) => {
                    let name = std::path::Path::new(&p).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or(p.clone());
                    app.ref_add_picture(&cc.egui_ctx, name, &b);
                }
                Err(e) => app.status = format!("Can't read {p}: {e}"),
            }
        }
        if let Some(p) = std::env::args().skip(1).find(|a| a.to_lowercase().ends_with(".pup")) {
            let p = PathBuf::from(p);
            match io::load_with_versions(&p) {
                Ok((s, v)) => {
                    app.scene = s;
                    app.history.versions = v;
                    app.fit_view();
                    app.frame = app.scene.start as f32;
                    app.status = format!("Opened {}", p.display());
                    app.path = Some(p);
                }
                Err(e) => app.status = format!("Open failed: {e}"),
            }
        }
        // --playblast out.gif|folder [--turntable] records as soon as the window is up
        if let Some(out) = after("--playblast") {
            app.blast.gif = out.to_lowercase().ends_with(".gif");
            app.blast.turntable = args.iter().any(|a| a == "--turntable");
            app.playblast_start(PathBuf::from(out));
        }
        app
    }

    // ------------------------------------------------------------ undo

    fn checkpoint(&mut self) {
        self.undo.push(self.scene.clone());
        if self.undo.len() > 200 {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.dirty = true;
    }

    fn undo(&mut self) {
        if let Some(s) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.scene, s));
            self.after_structure_change();
            self.status = "Undo".into();
        }
    }

    fn redo(&mut self) {
        if let Some(s) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.scene, s));
            self.after_structure_change();
            self.status = "Redo".into();
        }
    }

    fn after_structure_change(&mut self) {
        if let Some(s) = self.sel {
            if self.scene.characters.get(s.ch).is_none_or(|c| s.bone >= c.bones.len()) {
                self.sel = None;
            }
        }
        self.graph_sel = None;
        self.needs_eval = true;
    }

    // ------------------------------------------------------------ helpers

    fn bone(&self, s: Sel) -> Option<&Bone> {
        self.scene.characters.get(s.ch)?.bones.get(s.bone)
    }

    fn bone_mut(&mut self, s: Sel) -> Option<&mut Bone> {
        self.scene.characters.get_mut(s.ch)?.bones.get_mut(s.bone)
    }

    fn set_frame(&mut self, f: f32) {
        let f = f.clamp(self.scene.start as f32, self.scene.end as f32);
        if (f - self.frame).abs() > 1e-4 {
            self.frame = f;
            self.needs_eval = true;
        }
    }

    fn key_bone(&mut self, s: Sel) {
        let f = self.frame.round();
        if let Some(b) = self.bone_mut(s) {
            for c in b.key_channels(s.bone == 0) {
                let v = b.pose[c];
                b.curves[c].set_key(f, v);
            }
        }
    }

    fn key_selected(&mut self, whole_character: bool) {
        let Some(s) = self.sel else {
            self.status = "Select a bone to key".into();
            return;
        };
        self.checkpoint();
        if whole_character {
            let n = self.scene.characters[s.ch].bones.len();
            for bone in 0..n {
                self.key_bone(Sel { ch: s.ch, bone });
            }
            self.status = format!("Keyed every bone of {} on frame {}", self.scene.characters[s.ch].name, self.frame.round());
        } else {
            self.key_bone(s);
            self.status = format!("Keyed {} on frame {}", self.bone(s).map(|b| b.name.clone()).unwrap_or_default(), self.frame.round());
        }
    }

    fn delete_keys_here(&mut self) {
        let Some(s) = self.sel else { return };
        let f = self.frame.round();
        if !self.bone(s).is_some_and(|b| b.keyed_at(f)) {
            self.status = "No keys on this frame for the selected bone".into();
            return;
        }
        self.checkpoint();
        if let Some(b) = self.bone_mut(s) {
            for c in &mut b.curves {
                c.remove_key_at(f);
            }
        }
        self.needs_eval = true;
        self.status = format!("Removed keys on frame {f}");
    }

    /// Change one channel from the UI (records a key when Auto key is on).
    fn set_channel(&mut self, s: Sel, ch: usize, v: f32) {
        let (f, auto) = (self.frame.round(), self.auto_key);
        if let Some(b) = self.bone_mut(s) {
            b.pose[ch] = v;
            if (3..6).contains(&ch) {
                b.clamp_rotation();
            }
            let v = b.pose[ch];
            if auto || b.curves[ch].key_at(f).is_some() {
                b.curves[ch].set_key(f, v);
            }
        }
        self.dirty = true;
        if s.bone == 0 && ch < 6 {
            self.solve_pins(s.ch);
        }
    }

    /// Record the rotate channels of a bone like a manual edit (keys when Auto key is on or already keyed).
    fn commit_rotation(&mut self, s: Sel) {
        if let Some(r) = self.bone(s).map(|b| b.rotation()) {
            for k in 0..3 {
                self.set_channel(s, 3 + k, r[k]);
            }
        }
    }

    /// Move a hand or foot to `target`; the two bones above it turn to reach (IK).
    fn ik_to(&mut self, s: Sel, target: Vec3) {
        let Some(ch) = self.scene.characters.get_mut(s.ch) else { return };
        let Some((a, b)) = ik::chain(ch, s.bone) else { return };
        let pole = ik::default_pole(ch, s.bone);
        ik::solve(ch, s.bone, target, pole);
        self.commit_rotation(Sel { ch: s.ch, bone: a });
        self.commit_rotation(Sel { ch: s.ch, bone: b });
    }

    /// Keep pinned hands and feet where they were pinned after the body moved.
    fn solve_pins(&mut self, ci: usize) {
        let pins: Vec<(usize, Vec3)> = match self.scene.characters.get(ci) {
            Some(c) => c.bones.iter().enumerate().filter_map(|(i, b)| b.pin.map(|p| (i, p))).collect(),
            None => return,
        };
        let (f, auto) = (self.frame.round(), self.auto_key);
        for (bone, p) in pins {
            let ch = &mut self.scene.characters[ci];
            let Some((a, b)) = ik::chain(ch, bone) else { continue };
            let pole = ik::default_pole(ch, bone);
            ik::solve(ch, bone, p, pole);
            for j in [a, b] {
                let bn = &mut ch.bones[j];
                for k in 3..6 {
                    let v = bn.pose[k];
                    if auto || bn.curves[k].key_at(f).is_some() {
                        bn.curves[k].set_key(f, v);
                    }
                }
            }
        }
    }

    fn joint_screen(&self, s: Sel, view: &View) -> Option<Pos2> {
        let ch = self.scene.characters.get(s.ch)?;
        view.project(ch.world_matrices().get(s.bone)?.w_axis.truncate())
    }

    fn scene_bounds(&self) -> Option<(Vec3, Vec3)> {
        let mut r: Option<(Vec3, Vec3)> = None;
        for ch in self.scene.characters.iter().filter(|c| c.visible) {
            for (b, w) in ch.bones.iter().zip(ch.world_matrices()) {
                if let Some(p) = &b.part {
                    if let Some((mn, mx)) = part_mesh(p.shape, p.size).bbox_transformed(w * p.local_matrix()) {
                        r = Some(match r {
                            None => (mn, mx),
                            Some((a, c)) => (a.min(mn), c.max(mx)),
                        });
                    }
                }
            }
        }
        r
    }

    fn fit_view(&mut self) {
        if let Some((mn, mx)) = self.scene_bounds() {
            self.cam.fit(mn, mx);
        }
    }

    fn add_character(&mut self, mut c: Character) {
        self.checkpoint();
        let x = self.scene_bounds().map(|(_, mx)| mx.x + 45.0).unwrap_or(0.0);
        if !self.scene.characters.is_empty() {
            c.bones[0].offset.x += x;
        }
        c.name = self.scene.unique_character_name(&c.name);
        self.status = format!("Added {}", c.name);
        self.scene.characters.push(c);
        self.sel = Some(Sel { ch: self.scene.characters.len() - 1, bone: 0 });
        self.needs_eval = true;
    }

    // ------------------------------------------------------------ files

    fn new_scene(&mut self, starter: bool) {
        self.checkpoint();
        self.scene = if starter { templates::starter_scene() } else { Scene::default() };
        self.history.versions.clear();
        self.sel = None;
        self.path = None;
        self.frame = self.scene.start as f32;
        self.after_structure_change();
        self.dirty = false;
        self.status = "New scene".into();
    }

    fn open(&mut self) {
        let Some(p) = rfd::FileDialog::new().add_filter("Puppeteer scene", &["pup"]).pick_file() else { return };
        match io::load_with_versions(&p) {
            Ok((s, v)) => {
                self.checkpoint();
                self.scene = s;
                self.history.versions = v;
                self.sel = None;
                self.frame = self.scene.start as f32;
                self.after_structure_change();
                self.status = format!("Opened {}", p.display());
                self.path = Some(p);
                self.dirty = false;
                self.fit_view();
            }
            Err(e) => self.status = format!("Open failed: {e}"),
        }
    }

    fn save(&mut self, save_as: bool) {
        let path = match (&self.path, save_as) {
            (Some(p), false) => p.clone(),
            _ => {
                let Some(p) = rfd::FileDialog::new().add_filter("Puppeteer scene", &["pup"]).set_file_name("scene.pup").save_file() else {
                    return;
                };
                p
            }
        };
        match io::save_with_versions(&path, &self.scene, &self.history.versions) {
            Ok(()) => {
                self.clear_autosave();
                self.status = format!("Saved {}", path.display());
                self.path = Some(path);
                self.dirty = false;
            }
            Err(e) => self.status = format!("Save failed: {e}"),
        }
    }

    fn export_obj(&mut self) {
        let Some(p) = rfd::FileDialog::new().add_filter("Wavefront OBJ", &["obj"]).set_file_name("pose.obj").save_file() else { return };
        match std::fs::write(&p, io::obj_text(&self.scene)) {
            Ok(()) => self.status = format!("Exported the pose on frame {} to {}", self.frame.round(), p.display()),
            Err(e) => self.status = format!("Export failed: {e}"),
        }
    }

    fn export_glb(&mut self) {
        let name = self.path.as_ref().and_then(|p| p.file_stem()).map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "scene".into());
        let Some(p) = rfd::FileDialog::new().add_filter("glTF binary", &["glb"]).set_file_name(format!("{name}.glb")).save_file() else { return };
        match std::fs::write(&p, crate::gltf::glb(&self.scene)) {
            Ok(()) => self.status = format!("Exported characters, skeletons and animation to {}", p.display()),
            Err(e) => self.status = format!("Export failed: {e}"),
        }
    }

    // ------------------------------------------------------------ input

    fn shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.wants_keyboard_input() {
            return;
        }
        let keys: Vec<(Key, Modifiers)> = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Key { key, pressed: true, modifiers, .. } => Some((*key, *modifiers)),
                    _ => None,
                })
                .collect()
        });
        for (k, m) in keys {
            let cmd = m.command;
            match k {
                Key::Space => self.toggle_play(),
                Key::ArrowRight => self.step(1.0),
                Key::ArrowLeft => self.step(-1.0),
                Key::Home => self.set_frame(self.scene.start as f32),
                Key::End => self.set_frame(self.scene.end as f32),
                Key::K => self.key_selected(m.shift),
                Key::Delete => {
                    if !self.delete_selected_keys() {
                        self.delete_keys_here();
                    }
                }
                Key::C if cmd => self.copy_pose(),
                Key::V if cmd => self.paste_pose(),
                Key::M if !cmd => self.mirror_pose(),
                Key::H if !cmd => self.hold_here(),
                Key::D if !cmd => self.show_dope = !self.show_dope,
                Key::O if !cmd => self.onion.on = !self.onion.on,
                Key::B if !cmd => self.lib.open = !self.lib.open,
                Key::T if !cmd => self.onion.trail = !self.onion.trail,
                Key::Z if cmd => self.undo(),
                Key::Y if cmd => self.redo(),
                Key::S if cmd => self.save(m.shift),
                Key::O if cmd => self.open(),
                Key::N if cmd => self.new_scene(false),
                Key::F if !cmd => self.fit_view(),
                Key::G if !cmd => self.show_graph = !self.show_graph,
                Key::L if cmd => {
                    self.copilot.open = true;
                    self.copilot_focus();
                }
                Key::Escape => self.sel = None,
                _ => {}
            }
        }
    }

    fn toggle_play(&mut self) {
        self.playing = !self.playing;
        if !self.playing {
            let f = self.frame.round();
            self.set_frame(f);
        }
    }

    fn step(&mut self, d: f32) {
        self.playing = false;
        let mut f = self.frame.round() + d;
        if f > self.scene.end as f32 {
            f = self.scene.start as f32;
        }
        if f < self.scene.start as f32 {
            f = self.scene.end as f32;
        }
        self.set_frame(f);
    }

    // ------------------------------------------------------------ viewport

    /// Nearest body part under the mouse.
    fn pick(&self, view: &View, p: Pos2) -> Option<(Sel, f32)> {
        let (o, d) = view.ray(p);
        let mut best: Option<(Sel, f32)> = None;
        for (ci, ch) in self.scene.characters.iter().enumerate().filter(|(_, c)| c.visible) {
            for (bi, (b, w)) in ch.bones.iter().zip(ch.world_matrices()).enumerate() {
                let Some(part) = &b.part else { continue };
                let m = w * part.local_matrix();
                if m.determinant().abs() < 1e-9 {
                    continue;
                }
                let inv = m.inverse();
                let (lo, ld) = (inv.transform_point3(o), inv.transform_vector3(d));
                if let Some(t) = part_mesh(part.shape, part.size).raycast(lo, ld) {
                    if best.is_none_or(|b| t < b.1) {
                        best = Some((Sel { ch: ci, bone: bi }, t));
                    }
                }
            }
        }
        best
    }

    /// Rotation axes (world) for the selected bone's X, Y and Z channels, and the joint position.
    fn ring_axes(&self, s: Sel) -> Option<([Vec3; 3], Vec3)> {
        let ch = self.scene.characters.get(s.ch)?;
        let b = ch.bones.get(s.bone)?;
        let worlds = ch.world_matrices();
        let parent_rot = b
            .parent
            .and_then(|p| worlds.get(p))
            .map(|m| m.to_scale_rotation_translation().1)
            .unwrap_or(Quat::IDENTITY);
        let r = b.rotation();
        let rz = Quat::from_rotation_z(r.z.to_radians());
        let ry = Quat::from_rotation_y(r.y.to_radians());
        let axes = [parent_rot * rz * ry * Vec3::X, parent_rot * rz * Vec3::Y, parent_rot * Vec3::Z];
        Some((axes.map(|a| a.normalize_or(Vec3::Z)), worlds[s.bone].w_axis.truncate()))
    }

    fn ring_points(view: &View, axis: Vec3, center: Vec3, radius: f32) -> Vec<Pos2> {
        let u = axis.any_orthonormal_vector();
        let v = axis.cross(u);
        (0..=48)
            .filter_map(|i| {
                let a = i as f32 / 48.0 * std::f32::consts::TAU;
                view.project(center + (u * a.cos() + v * a.sin()) * radius)
            })
            .collect()
    }

    fn ring_radius(&self) -> f32 {
        self.cam.dist * 0.075
    }

    fn ring_hit(&self, view: &View, p: Pos2) -> Option<usize> {
        let s = self.sel?;
        let (axes, c) = self.ring_axes(s)?;
        let mut best: Option<(usize, f32)> = None;
        for (k, a) in axes.iter().enumerate() {
            let pts = Self::ring_points(view, *a, c, self.ring_radius());
            for w in pts.windows(2) {
                let d = seg_dist(p, w[0], w[1]);
                if d < 7.0 && best.is_none_or(|b| d < b.1) {
                    best = Some((k, d));
                }
            }
        }
        best.map(|b| b.0)
    }

    fn viewport(&mut self, ui: &mut egui::Ui) {
        let rect = ui.max_rect();
        let resp = ui.allocate_rect(rect, Sense::click_and_drag());
        let (hover, scroll, mods, press) = ui.input(|i| (i.pointer.hover_pos(), i.smooth_scroll_delta.y, i.modifiers, i.pointer.press_origin()));
        let hover = hover.filter(|p| rect.contains(*p));
        if resp.hovered() && scroll != 0.0 {
            self.cam.zoom(scroll);
        }
        if resp.drag_started_by(PointerButton::Secondary) {
            self.drag = if mods.shift { Drag::Pan } else { Drag::Orbit };
        }
        if resp.drag_started_by(PointerButton::Middle) {
            self.drag = Drag::Pan;
        }
        let view = self.cam.view(rect);

        // start a pose drag
        let ik_handle = self.sel.filter(|s| self.scene.characters.get(s.ch).is_some_and(|c| ik::chain(c, s.bone).is_some()));
        if resp.drag_started_by(PointerButton::Primary) {
            if let Some(o) = press {
                let on_handle = ik_handle.and_then(|s| self.joint_screen(s, &view)).is_some_and(|j| j.distance(o) < 10.0);
                if on_handle {
                    let s = ik_handle.unwrap();
                    let p = self.scene.characters[s.ch].world_matrices()[s.bone].w_axis.truncate();
                    self.checkpoint();
                    self.drag = Drag::Ik { plane_p: p, plane_n: (self.cam.target - self.cam.eye()).normalize_or(Vec3::Y) };
                } else if let Some(k) = self.ring_hit(&view, o) {
                    let (axes, c) = self.ring_axes(self.sel.unwrap()).unwrap();
                    if let Some(cp) = view.project(c) {
                        self.checkpoint();
                        self.drag = Drag::Rotate { channel: 3 + k, axis: axes[k], center: cp, last: (o - cp).angle() };
                    }
                } else if let Some((s, _)) = self.pick(&view, o) {
                    if self.sel == Some(s) && s.bone == 0 {
                        let z = self.scene.characters[s.ch].world_matrices()[0].w_axis.z;
                        let (ro, rd) = view.ray(o);
                        if let Some(hit) = ray_plane(ro, rd, Vec3::new(0.0, 0.0, z), Vec3::Z) {
                            let b = &self.scene.characters[s.ch].bones[0];
                            let start = [b.pose[0], b.pose[1]];
                            self.checkpoint();
                            self.drag = Drag::MoveRoot { plane_z: z, start_hit: hit, start };
                        }
                    } else {
                        self.sel = Some(s);
                    }
                }
            }
        }
        if resp.dragged() {
            let d = resp.drag_delta();
            let pos = resp.interact_pointer_pos();
            let mut new_last = None;
            match self.drag {
                Drag::Orbit => self.cam.orbit(d.x, d.y),
                Drag::Pan => self.cam.pan(d.x, d.y, rect.height()),
                Drag::Rotate { channel, axis, center, last } => {
                    if let (Some(p), Some(s)) = (pos, self.sel) {
                        let a = (p - center).angle();
                        let mut da = a - last;
                        while da > std::f32::consts::PI {
                            da -= std::f32::consts::TAU;
                        }
                        while da < -std::f32::consts::PI {
                            da += std::f32::consts::TAU;
                        }
                        new_last = Some(a);
                        // screen y points down: a clockwise screen turn is negative about an axis facing us
                        let facing = if axis.dot(view.eye - self.ring_axes(s).map(|r| r.1).unwrap_or_default()) > 0.0 { 1.0 } else { -1.0 };
                        let ch = channel;
                        let deg = -da.to_degrees() * facing;
                        let snap = mods.ctrl;
                        if let Some(v) = self.bone(s).map(|b| b.pose[ch]) {
                            let mut nv = v + deg;
                            if snap {
                                nv = (nv / 5.0).round() * 5.0;
                            }
                            self.set_channel(s, ch, nv);
                        }
                    }
                }
                Drag::MoveRoot { plane_z, start_hit, start } => {
                    if let (Some(p), Some(s)) = (pos, self.sel) {
                        let (ro, rd) = view.ray(p);
                        if let Some(hit) = ray_plane(ro, rd, Vec3::new(0.0, 0.0, plane_z), Vec3::Z) {
                            let (sx, sy) = (start[0] + hit.x - start_hit.x, start[1] + hit.y - start_hit.y);
                            self.set_channel(s, 0, sx);
                            self.set_channel(s, 1, sy);
                        }
                    }
                }
                Drag::Ik { plane_p, plane_n } => {
                    if let (Some(p), Some(s)) = (pos, self.sel) {
                        let (ro, rd) = view.ray(p);
                        if let Some(hit) = ray_plane(ro, rd, plane_p, plane_n).or_else(|| ray_plane(ro, rd, plane_p, -plane_n)) {
                            self.ik_to(s, hit);
                        }
                    }
                }
                Drag::None => {}
            }
            if let (Some(a), Drag::Rotate { last, .. }) = (new_last, &mut self.drag) {
                *last = a;
            }
        }
        if resp.drag_stopped() {
            self.drag = Drag::None;
        }
        let trail_hit = resp.clicked() && resp.interact_pointer_pos().is_some_and(|p| self.trail_click(&view, p));
        if resp.clicked() && !trail_hit {
            if let Some(p) = resp.interact_pointer_pos() {
                self.sel = self.pick(&view, p).map(|h| h.0);
                if let Some(s) = self.sel {
                    let b = self.bone(s).map(|b| b.name.clone()).unwrap_or_default();
                    self.status = format!("{} > {}: drag the rings to rotate{}", self.scene.characters[s.ch].name, b, if s.bone == 0 { ", drag the body to slide" } else { "" });
                }
            }
        }
        self.hover_ring = if matches!(self.drag, Drag::None) { hover.and_then(|p| self.ring_hit(&view, p)) } else { None };
        if self.hover_ring.is_some() || matches!(self.drag, Drag::Rotate { .. }) {
            ui.ctx().set_cursor_icon(CursorIcon::Alias);
        } else if matches!(self.drag, Drag::MoveRoot { .. }) {
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        }

        // 3D
        let mut items = Vec::new();
        for (ci, ch) in self.scene.characters.iter().enumerate().filter(|(_, c)| c.visible) {
            for (bi, (b, w)) in ch.bones.iter().zip(ch.world_matrices()).enumerate() {
                let Some(p) = &b.part else { continue };
                let selected = self.sel == Some(Sel { ch: ci, bone: bi });
                items.push(DrawItem {
                    mesh: part_mesh(p.shape, p.size),
                    model: w * p.local_matrix(),
                    color: [p.color[0], p.color[1], p.color[2], 1.0],
                    vcolor: false,
                    hole: false,
                    highlight: if selected { 0.28 } else { 0.0 },
                });
            }
        }
        items.extend(self.onion_items());
        let frame = FrameData { vp: view.vp, eye: view.eye, items, grid_half: 200.0, grid_model: Mat4::IDENTITY, grid_custom: false };
        let renderer = self.renderer.clone();
        let cb = eframe::egui_glow::CallbackFn::new(move |_info, painter| {
            if let Ok(mut r) = renderer.lock() {
                r.paint(painter.gl(), &frame);
            }
        });
        ui.painter().add(egui::PaintCallback { rect, callback: Arc::new(cb) });
        self.history.view_rect = rect;
        let painter = ui.painter_at(rect);
        if self.recording() {
            self.draw_burn_in(&painter, rect);
        } else {
            self.draw_reference_planes(&painter, &view);
            self.draw_overlay(&painter, &view);
        }
    }

    fn draw_overlay(&self, painter: &egui::Painter, view: &View) {
        // skeleton of the selected character (or all, when shown)
        for (ci, ch) in self.scene.characters.iter().enumerate().filter(|(_, c)| c.visible) {
            let selected_char = self.sel.is_some_and(|s| s.ch == ci);
            if !self.show_skeleton && !selected_char {
                continue;
            }
            let worlds = ch.world_matrices();
            let col = if selected_char { Color32::from_rgba_unmultiplied(255, 140, 20, 220) } else { Color32::from_rgba_unmultiplied(60, 70, 90, 120) };
            for (bi, b) in ch.bones.iter().enumerate() {
                let Some(j) = view.project(worlds[bi].w_axis.truncate()) else { continue };
                if let Some(pp) = b.parent.and_then(|p| view.project(worlds[p].w_axis.truncate())) {
                    painter.line_segment([pp, j], Stroke::new(1.5_f32, col));
                }
                let sel = self.sel == Some(Sel { ch: ci, bone: bi });
                painter.circle_filled(j, if sel { 5.0 } else { 2.5 }, if sel { Color32::from_rgb(255, 120, 0) } else { col });
            }
        }
        self.draw_trail(painter, view);
        // pins, and the IK handle on a selected hand or foot
        for ch in self.scene.characters.iter().filter(|c| c.visible) {
            for b in &ch.bones {
                if let Some(pp) = b.pin.and_then(|p| view.project(p)) {
                    painter.add(egui::Shape::convex_polygon(vec![pp, pp + vec2(-6.0, -12.0), pp + vec2(6.0, -12.0)], Color32::from_rgb(220, 40, 60), Stroke::new(1.0_f32, Color32::WHITE)));
                }
            }
        }
        if let Some(s) = self.sel {
            if self.scene.characters.get(s.ch).is_some_and(|c| ik::chain(c, s.bone).is_some()) {
                if let Some(j) = self.joint_screen(s, view) {
                    let r = Rect::from_center_size(j, vec2(11.0, 11.0));
                    painter.rect_filled(r, 2.0, Color32::from_rgb(200, 50, 200));
                    painter.rect_stroke(r, 2.0, Stroke::new(1.5_f32, Color32::WHITE), egui::StrokeKind::Outside);
                    if matches!(self.drag, Drag::None) {
                        painter.text(j + vec2(10.0, 8.0), Align2::LEFT_TOP, "drag: IK", FontId::proportional(11.0), Color32::from_rgb(150, 30, 150));
                    }
                }
            }
        }
        // rotation rings
        if let Some(s) = self.sel {
            if let Some((axes, c)) = self.ring_axes(s) {
                for (k, a) in axes.iter().enumerate() {
                    let active = matches!(self.drag, Drag::Rotate { channel, .. } if channel == 3 + k) || self.hover_ring == Some(k);
                    let pts = Self::ring_points(view, *a, c, self.ring_radius());
                    painter.add(egui::Shape::line(pts, Stroke::new(if active { 3.5_f32 } else { 2.0 }, RING_COLORS[k])));
                }
                if let (Some(b), Some(cp)) = (self.bone(s), view.project(c)) {
                    if let Drag::Rotate { channel, .. } = self.drag {
                        painter.text(cp + vec2(14.0, -14.0), Align2::LEFT_BOTTOM, format!("{} {:.1}°", CHANNELS[channel], b.pose[channel]), FontId::proportional(13.0), Color32::BLACK);
                    }
                }
            }
        }
        // frame counter
        let r = view.rect;
        painter.text(r.left_top() + vec2(10.0, 8.0), Align2::LEFT_TOP, format!("Frame {}{}", self.frame.round(), if self.playing { "  (playing)" } else { "" }), FontId::proportional(15.0), Color32::from_gray(60));
    }

    // ------------------------------------------------------------ panels

    fn menu_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("menu").show(ctx, |ui| {
            egui::menu::bar(ui, |ui| {
                ui.menu_button("File", |ui| {
                    let item = |ui: &mut egui::Ui, label: &str, sc: &str| {
                        let r = ui.add(egui::Button::new(label).shortcut_text(sc)).clicked();
                        if r {
                            ui.close_menu();
                        }
                        r
                    };
                    if item(ui, "New", "Ctrl+N") {
                        self.new_scene(false);
                    }
                    if item(ui, "New starter scene", "") {
                        self.new_scene(true);
                    }
                    if item(ui, "Open...", "Ctrl+O") {
                        self.open();
                    }
                    if item(ui, "Save", "Ctrl+S") {
                        self.save(false);
                    }
                    if item(ui, "Save As...", "Ctrl+Shift+S") {
                        self.save(true);
                    }
                    if item(ui, "Versions...", "") {
                        self.history.open = true;
                    }
                    if item(ui, "Library...", "B") {
                        self.lib.open = true;
                    }
                    if item(ui, "Pictures to poses...", "") {
                        self.refs.open = true;
                    }
                    ui.separator();
                    if item(ui, "Export pose as OBJ...", "") {
                        self.export_obj();
                    }
                    if item(ui, "Export glTF (.glb)...", "") {
                        self.export_glb();
                    }
                    if item(ui, "Playblast...", "") {
                        self.blast.open = true;
                    }
                    ui.separator();
                    if item(ui, "Quit", "") {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
                ui.menu_button("Edit", |ui| {
                    if ui.add_enabled(!self.undo.is_empty(), egui::Button::new("Undo").shortcut_text("Ctrl+Z")).clicked() {
                        self.undo();
                        ui.close_menu();
                    }
                    if ui.add_enabled(!self.redo.is_empty(), egui::Button::new("Redo").shortcut_text("Ctrl+Y")).clicked() {
                        self.redo();
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.add(egui::Button::new("Key bone").shortcut_text("K")).clicked() {
                        self.key_selected(false);
                        ui.close_menu();
                    }
                    if ui.add(egui::Button::new("Key character").shortcut_text("Shift+K")).clicked() {
                        self.key_selected(true);
                        ui.close_menu();
                    }
                    if ui.add(egui::Button::new("Delete keys on this frame").shortcut_text("Del")).clicked() {
                        self.delete_keys_here();
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("Check animation").on_hover_text("Joint limits, the floor, loops and the frame range").clicked() {
                        let p = crate::checks::check_scene(&self.scene);
                        self.status = if p.is_empty() { "Animation check: all good".into() } else { format!("Animation check: {}", p.join("; ")) };
                        ui.close_menu();
                    }
                });
                ui.menu_button("Add", |ui| {
                    for t in templates::CHARACTERS {
                        if ui.button(t.name).on_hover_text(t.about).clicked() {
                            self.add_character((t.build)());
                            ui.close_menu();
                        }
                    }
                    ui.separator();
                    if ui.button("Pip, waving (animated)").clicked() {
                        self.add_character(templates::pip_waving());
                        ui.close_menu();
                    }
                    if ui.button("Bouncing ball (animated)").clicked() {
                        self.add_character(templates::ball_bouncing());
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.add_enabled(self.sel.is_some(), egui::Button::new("Child bone of selection")).clicked() {
                        self.add_child_bone();
                        ui.close_menu();
                    }
                });
                ui.menu_button("View", |ui| {
                    for (label, yaw, pitch) in [("Front", -90.0, 0.0), ("Side", 0.0, 0.0), ("Top", -90.0, 89.0), ("Perspective", -62.0, 22.0)] {
                        if ui.button(label).clicked() {
                            self.cam.set_angles(yaw, pitch);
                            ui.close_menu();
                        }
                    }
                    if ui.add(egui::Button::new("Frame everything").shortcut_text("F")).clicked() {
                        self.fit_view();
                        ui.close_menu();
                    }
                    ui.separator();
                    ui.checkbox(&mut self.show_skeleton, "Show all skeletons");
                    ui.checkbox(&mut self.show_graph, "Graph editor (G)");
                    ui.checkbox(&mut self.show_dope, "Dope sheet (D)");
                    ui.checkbox(&mut self.cam.ortho, "Orthographic");
                });
                ui.menu_button("Help", |ui| {
                    ui.label(HELP);
                });
                ui.separator();
                if ui.selectable_label(self.copilot.open, "AI Copilot").on_hover_text("Pose and animate by asking (Ctrl+L)").clicked() {
                    self.copilot.open = !self.copilot.open;
                    if self.copilot.open {
                        self.copilot_focus();
                    }
                }
            });
        });
    }

    fn add_child_bone(&mut self) {
        let Some(s) = self.sel else { return };
        self.checkpoint();
        let ch = &mut self.scene.characters[s.ch];
        let part = Some(Part::new(PartShape::Capsule, [5.0, 5.0, 12.0], [0.0, 0.0, 6.0], [0.0; 3], [0.85, 0.6, 0.3]));
        let parent_name = ch.bones[s.bone].name.clone();
        let partner = crate::rig::mirror_name(&parent_name).and_then(|n| ch.find(&n));
        if self.symmetry && partner.is_some() {
            // a side bone: add the child on this side and its mirror on the other
            let side = if parent_name.ends_with(".R") || parent_name.ends_with("_R") || parent_name.contains("Right") { "R" } else { "L" };
            let other = if side == "L" { "R" } else { "L" };
            let i = ch.add_bone(Bone::new(&format!("Bone.{side}"), None, [0.0, 0.0, 12.0], part.clone()), Some(s.bone));
            let name = ch.bones[i].name.clone();
            let mirror = crate::rig::mirror_name(&name).unwrap_or_else(|| format!("Bone.{other}"));
            let j = ch.add_bone(Bone::new(&mirror, None, [0.0, 0.0, 12.0], part), partner);
            ch.mirror_build(i, j);
            self.sel = Some(Sel { ch: s.ch, bone: i });
            self.status = "Added a mirrored pair of child bones".into();
        } else if self.symmetry && s.bone == 0 {
            // the middle of the body: add a left / right pair
            let i = ch.add_bone(Bone::new("Bone.L", None, [6.0, 0.0, 12.0], part.clone()), Some(s.bone));
            let j = ch.add_bone(Bone::new("Bone.R", None, [-6.0, 0.0, 12.0], part), Some(s.bone));
            ch.mirror_build(i, j);
            self.sel = Some(Sel { ch: s.ch, bone: i });
            self.status = "Added a left / right pair of bones".into();
        } else {
            let i = ch.add_bone(Bone::new("Bone", None, [0.0, 0.0, 12.0], part), Some(s.bone));
            self.sel = Some(Sel { ch: s.ch, bone: i });
            self.status = "Added a child bone: set its position and shape in the Inspector".into();
        }
    }

    fn outliner(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("outliner").resizable(true).default_width(210.0).show(ctx, |ui| {
            ui.add_space(4.0);
            ui.heading("Outliner");
            ui.separator();
            let mut pick = None;
            let mut toggle = None;
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                for (ci, ch) in self.scene.characters.iter().enumerate() {
                    ui.horizontal(|ui| {
                        if ui.small_button(if ch.visible { "(o)" } else { "( )" }).on_hover_text("Show / hide").clicked() {
                            toggle = Some(ci);
                        }
                        ui.strong(&ch.name);
                    });
                    for bi in ch.tree_order() {
                        let b = &ch.bones[bi];
                        ui.horizontal(|ui| {
                            ui.add_space(12.0 + ch.depth(bi) as f32 * 10.0);
                            let sel = self.sel == Some(Sel { ch: ci, bone: bi });
                            let mut txt = egui::RichText::new(&b.name);
                            if b.has_keys() {
                                txt = txt.color(Color32::from_rgb(170, 120, 0));
                            }
                            if ui.selectable_label(sel, txt).clicked() {
                                pick = Some(Sel { ch: ci, bone: bi });
                            }
                        });
                    }
                    ui.add_space(6.0);
                }
                if self.scene.characters.is_empty() {
                    ui.label("Empty scene. Use Add to bring in a character.");
                }
            });
            if let Some(s) = pick {
                self.sel = Some(s);
            }
            if let Some(ci) = toggle {
                self.checkpoint();
                let v = &mut self.scene.characters[ci].visible;
                *v = !*v;
            }
        });
    }

    fn inspector(&mut self, ctx: &egui::Context) {
        egui::SidePanel::right("inspector").resizable(false).exact_width(290.0).show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| self.inspector_contents(ui));
        });
    }

    fn inspector_contents(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.heading("Inspector");
        ui.separator();
        let Some(s) = self.sel else {
            ui.label("Nothing selected. Click a body part in the viewport or a bone in the Outliner.");
            ui.add_space(8.0);
            ui.label(egui::RichText::new(HELP).size(12.0).color(Color32::from_gray(80)));
            return;
        };
        if self.bone(s).is_none() {
            self.sel = None;
            return;
        }
        let before = self.scene.clone();
        let mut changed = false;
        let frame = self.frame.round();
        let mut key_toggle: Option<usize> = None;
        let mut chan_set: Option<(usize, f32)> = None;
        let mut action: Option<&str> = None;
        {
            let ch = &mut self.scene.characters[s.ch];
            ui.horizontal(|ui| {
                ui.label("Character");
                changed |= ui.text_edit_singleline(&mut ch.name).changed();
            });
            let b = &mut ch.bones[s.bone];
            ui.horizontal(|ui| {
                ui.label("Bone");
                changed |= ui.text_edit_singleline(&mut b.name).changed();
            });
            ui.add_space(6.0);
            ui.strong(format!("Pose on frame {frame}"));
            egui::Grid::new("channels").num_columns(3).spacing(vec2(6.0, 3.0)).show(ui, |ui| {
                for c in 0..9 {
                    if c < 3 && s.bone != 0 && b.pose[c] == 0.0 && b.curves[c].is_empty() {
                        continue; // offsets of child bones rarely move; keep the list short
                    }
                    ui.label(CHANNELS[c]);
                    let mut v = b.pose[c];
                    let dv = egui::DragValue::new(&mut v).speed(if c >= 6 { 0.01 } else { 0.5 }).max_decimals(2).suffix(if (3..6).contains(&c) { "°" } else { "" });
                    if ui.add(dv).changed() {
                        chan_set = Some((c, v));
                    }
                    let keyed = b.curves[c].key_at(frame).is_some();
                    let animated = !b.curves[c].is_empty();
                    let txt = egui::RichText::new("key").color(if keyed { KEY_YELLOW } else if animated { Color32::from_rgb(150, 120, 40) } else { Color32::GRAY });
                    if ui.small_button(txt).on_hover_text(if keyed { "Remove the key on this frame" } else { "Set a key on this frame" }).clicked() {
                        key_toggle = Some(c);
                    }
                    ui.end_row();
                }
            });
            ui.horizontal(|ui| {
                if ui.button("Key bone (K)").clicked() {
                    action = Some("key");
                }
                if ui.button("Reset pose").clicked() {
                    action = Some("reset");
                }
            });
            ui.checkbox(&mut self.auto_key, "Auto key (record every change)");
            // joint limits
            let mut lim_on = b.limits.is_some();
            if ui.checkbox(&mut lim_on, "Joint limits").on_hover_text("Keep the rotations of this joint inside a range").changed() {
                b.limits = if lim_on { Some([[-90.0, 90.0]; 3]) } else { None };
                changed = true;
            }
            if let Some(l) = &mut b.limits {
                egui::Grid::new("limits").num_columns(3).spacing(vec2(6.0, 2.0)).show(ui, |ui| {
                    for (k, axis) in ["Rotate X", "Rotate Y", "Rotate Z"].iter().enumerate() {
                        ui.label(*axis);
                        changed |= ui.add(egui::DragValue::new(&mut l[k][0]).range(-360.0..=360.0).prefix("min ").suffix("°")).changed();
                        changed |= ui.add(egui::DragValue::new(&mut l[k][1]).range(-360.0..=360.0).prefix("max ").suffix("°")).changed();
                        ui.end_row();
                    }
                });
            }
            let is_limb_end = ik::chain(&before.characters[s.ch], s.bone).is_some();
            if is_limb_end {
                ui.horizontal(|ui| {
                    if b.pin.is_some() {
                        if ui.button("Unpin").on_hover_text("Let this hand or foot move with the body again").clicked() {
                            action = Some("unpin");
                        }
                    } else if ui.button("Pin here").on_hover_text("Keep this hand or foot on its spot while the body moves (IK)").clicked() {
                        action = Some("pin");
                    }
                });
            }
            ui.add_space(8.0);
            ui.separator();
            ui.strong("Body part");
            let mut has = b.part.is_some();
            if ui.checkbox(&mut has, "Visible shape").changed() {
                b.part = if has { Some(Part::new(PartShape::Ball, [8.0, 8.0, 8.0], [0.0; 3], [0.0; 3], [0.8, 0.6, 0.4])) } else { None };
                changed = true;
            }
            if let Some(p) = &mut b.part {
                egui::ComboBox::from_label("Shape").selected_text(p.shape.label()).show_ui(ui, |ui| {
                    for sh in PartShape::ALL {
                        changed |= ui.selectable_value(&mut p.shape, sh, sh.label()).changed();
                    }
                });
                egui::Grid::new("part").num_columns(4).spacing(vec2(4.0, 3.0)).show(ui, |ui| {
                    ui.label("");
                    for a in ["X", "Y", "Z"] {
                        ui.label(a);
                    }
                    ui.end_row();
                    for (label, v, speed) in [("Size", &mut p.size, 0.2), ("Offset", &mut p.offset, 0.2), ("Turn °", &mut p.rot, 1.0)] {
                        ui.label(label);
                        for k in 0..3 {
                            changed |= ui.add(egui::DragValue::new(&mut v[k]).speed(speed).max_decimals(1)).changed();
                        }
                        ui.end_row();
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Colour");
                    changed |= ui.color_edit_button_rgb(&mut p.color).changed();
                });
            }
            ui.add_space(8.0);
            ui.separator();
            ui.strong("Bone");
            ui.horizontal(|ui| {
                ui.label("Joint at");
                for k in 0..3 {
                    changed |= ui.add(egui::DragValue::new(&mut b.offset[k]).speed(0.2).max_decimals(1)).changed();
                }
            });
            ui.label(egui::RichText::new(if s.bone == 0 { "Root: position in the scene" } else { "Position relative to the parent joint" }).size(11.0).color(Color32::GRAY));
            ui.checkbox(&mut self.symmetry, "Symmetry (.L / .R edits go to both sides)");
            ui.horizontal(|ui| {
                if ui.button("Add child bone").clicked() {
                    action = Some("child");
                }
                if s.bone != 0 && ui.button("Delete bone").clicked() {
                    action = Some("delete");
                }
            });
            if s.bone == 0 && ui.button("Delete character").clicked() {
                action = Some("delete_char");
            }
        }
        if changed && !self.editing {
            self.undo.push(before.clone());
            self.redo.clear();
            self.editing = true;
            self.dirty = true;
        }
        if changed && self.symmetry {
            let ch = &mut self.scene.characters[s.ch];
            if let Some(partner) = crate::rig::mirror_name(&ch.bones[s.bone].name).and_then(|n| ch.find(&n)) {
                ch.mirror_build(s.bone, partner);
            }
        }
        if let Some((c, v)) = chan_set {
            if !self.editing {
                self.undo.push(before.clone());
                self.redo.clear();
                self.editing = true;
            }
            self.set_channel(s, c, v);
        }
        if let Some(c) = key_toggle {
            self.checkpoint();
            if let Some(b) = self.bone_mut(s) {
                if !b.curves[c].remove_key_at(frame) {
                    let v = b.pose[c];
                    b.curves[c].set_key(frame, v);
                }
            }
            self.needs_eval = true;
        }
        match action {
            Some("key") => self.key_selected(false),
            Some("reset") => {
                self.checkpoint();
                for c in 0..9 {
                    self.set_channel(s, c, DEFAULT_POSE[c]);
                }
            }
            Some("child") => self.add_child_bone(),
            Some("pin") => {
                self.checkpoint();
                let p = self.scene.characters[s.ch].world_matrices()[s.bone].w_axis.truncate();
                if let Some(b) = self.bone_mut(s) {
                    b.pin = Some(p);
                }
                self.status = "Pinned: drag the hips and this limb stays on its spot".into();
            }
            Some("unpin") => {
                self.checkpoint();
                if let Some(b) = self.bone_mut(s) {
                    b.pin = None;
                }
            }
            Some("delete") => {
                self.checkpoint();
                let parent = self.bone(s).and_then(|b| b.parent).unwrap_or(0);
                self.scene.characters[s.ch].remove_bone(s.bone);
                self.sel = Some(Sel { ch: s.ch, bone: parent });
                self.status = "Deleted the bone and its children".into();
            }
            Some("delete_char") => {
                self.checkpoint();
                let name = self.scene.characters.remove(s.ch).name;
                self.sel = None;
                self.status = format!("Deleted {name}");
            }
            _ => {}
        }
    }

    fn timeline(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("timeline").resizable(false).exact_height(92.0).show(ctx, |ui| {
            ui.add_space(3.0);
            ui.horizontal(|ui| {
                if ui.button("|<").on_hover_text("First frame (Home)").clicked() {
                    self.playing = false;
                    self.set_frame(self.scene.start as f32);
                }
                if ui.button("<").on_hover_text("Previous frame (Left)").clicked() {
                    self.step(-1.0);
                }
                if ui.button(if self.playing { "  Pause  " } else { "  Play  " }).on_hover_text("Space").clicked() {
                    self.toggle_play();
                }
                if ui.button(">").on_hover_text("Next frame (Right)").clicked() {
                    self.step(1.0);
                }
                if ui.button(">|").on_hover_text("Last frame (End)").clicked() {
                    self.playing = false;
                    self.set_frame(self.scene.end as f32);
                }
                ui.separator();
                let mut f = self.frame.round() as i32;
                ui.label("Frame");
                if ui.add(egui::DragValue::new(&mut f).range(self.scene.start..=self.scene.end)).changed() {
                    self.playing = false;
                    self.set_frame(f as f32);
                }
                ui.label("Range");
                let (mut a, mut b) = (self.scene.start, self.scene.end);
                let ra = ui.add(egui::DragValue::new(&mut a).range(0..=b - 1));
                let rb = ui.add(egui::DragValue::new(&mut b).range(a + 1..=100_000));
                if ra.changed() || rb.changed() {
                    self.scene.start = a;
                    self.scene.end = b;
                    self.dirty = true;
                    let f = self.frame;
                    self.set_frame(f);
                }
                egui::ComboBox::from_id_salt("fps").selected_text(format!("{} fps", self.scene.fps)).width(70.0).show_ui(ui, |ui| {
                    for v in [12.0, 24.0, 25.0, 30.0, 60.0] {
                        ui.selectable_value(&mut self.scene.fps, v, format!("{v} fps"));
                    }
                });
                ui.separator();
                ui.checkbox(&mut self.auto_key, "Auto key");
                if ui.button("Key (K)").clicked() {
                    self.key_selected(false);
                }
                ui.toggle_value(&mut self.show_graph, "Graph editor");
                ui.toggle_value(&mut self.show_dope, "Dope sheet");
                ui.separator();
                self.onion_controls(ui);
            });
            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::click_and_drag());
            self.draw_ruler(ui, rect, &resp);
        });
    }

    fn frame_x(&self, rect: Rect, f: f32) -> f32 {
        let (a, b) = (self.scene.start as f32, self.scene.end as f32);
        rect.left() + 8.0 + (f - a) / (b - a).max(1.0) * (rect.width() - 16.0)
    }

    fn x_frame(&self, rect: Rect, x: f32) -> f32 {
        let (a, b) = (self.scene.start as f32, self.scene.end as f32);
        a + (x - rect.left() - 8.0) / (rect.width() - 16.0).max(1.0) * (b - a)
    }

    fn draw_ruler(&mut self, ui: &egui::Ui, rect: Rect, resp: &egui::Response) {
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 3.0, Color32::from_gray(238));
        let (a, b) = (self.scene.start, self.scene.end);
        let span = (b - a).max(1);
        let step = [1, 2, 5, 10, 20, 50, 100, 200, 500].into_iter().find(|s| (rect.width() / (span as f32 / *s as f32)) > 34.0).unwrap_or(1000);
        let mut f = a - a.rem_euclid(step);
        while f <= b {
            if f >= a {
                let x = self.frame_x(rect, f as f32);
                p.line_segment([pos2(x, rect.top() + 16.0), pos2(x, rect.bottom())], Stroke::new(1.0_f32, Color32::from_gray(190)));
                p.text(pos2(x + 2.0, rect.top() + 2.0), Align2::LEFT_TOP, f.to_string(), FontId::proportional(11.0), Color32::from_gray(90));
            }
            f += step;
        }
        // keys of the selection (or of every character when nothing is selected)
        let frames: Vec<f32> = match self.sel {
            Some(s) => self.bone(s).map(|b| {
                let mut v: Vec<f32> = b.curves.iter().flat_map(|c| c.keys.iter().map(|k| k.frame)).collect();
                v.sort_by(|x, y| x.total_cmp(y));
                v.dedup();
                v
            }).unwrap_or_default(),
            None => self.scene.characters.iter().flat_map(|c| c.key_frames()).collect(),
        };
        for kf in frames {
            let x = self.frame_x(rect, kf);
            let c = pos2(x, rect.center().y + 8.0);
            let d = 5.0;
            p.add(egui::Shape::convex_polygon(vec![c + vec2(0.0, -d), c + vec2(d, 0.0), c + vec2(0.0, d), c + vec2(-d, 0.0)], KEY_YELLOW, Stroke::new(1.0_f32, Color32::from_rgb(120, 90, 0))));
        }
        let x = self.frame_x(rect, self.frame);
        p.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], Stroke::new(2.0_f32, Color32::from_rgb(220, 40, 40)));
        if resp.clicked() || resp.dragged() {
            if let Some(pp) = resp.interact_pointer_pos() {
                self.playing = false;
                let f = self.x_frame(rect, pp.x).round();
                self.set_frame(f);
            }
        }
    }

    fn graph_editor(&mut self, ctx: &egui::Context) {
        if !self.show_graph {
            return;
        }
        egui::TopBottomPanel::bottom("graph").resizable(true).default_height(240.0).min_height(140.0).show(ctx, |ui| {
            let Some(s) = self.sel else {
                ui.label("Graph editor: select a bone to see its animation curves.");
                return;
            };
            let Some(b) = self.bone(s).cloned() else { return };
            let shown: Vec<usize> = (0..9).filter(|&c| !b.curves[c].is_empty()).collect();
            ui.horizontal(|ui| {
                ui.strong(format!("Curves of {}", b.name));
                if shown.is_empty() {
                    ui.label(" - no keys yet: pose the bone and press K");
                }
                for &c in &shown {
                    ui.colored_label(CURVE_COLORS[c], CHANNELS[c]);
                }
                if let Some((c, k)) = self.graph_sel {
                    if let Some(key) = b.curves.get(c).and_then(|cv| cv.keys.get(k)).copied() {
                        ui.separator();
                        ui.label(format!("Key: {} on frame {}", CHANNELS[c], key.frame));
                        let mut v = key.value;
                        if ui.add(egui::DragValue::new(&mut v).speed(0.2).max_decimals(2)).changed() {
                            self.checkpoint();
                            if let Some(bm) = self.bone_mut(s) {
                                bm.curves[c].keys[k].value = v;
                            }
                            self.needs_eval = true;
                        }
                        for it in Interp::ALL {
                            if ui.selectable_label(key.interp == it, it.label()).clicked() && key.interp != it {
                                self.checkpoint();
                                if let Some(bm) = self.bone_mut(s) {
                                    bm.curves[c].keys[k].interp = it;
                                }
                                self.needs_eval = true;
                            }
                        }
                        if ui.button("Delete key").clicked() {
                            self.checkpoint();
                            if let Some(bm) = self.bone_mut(s) {
                                bm.curves[c].keys.remove(k);
                            }
                            self.graph_sel = None;
                            self.needs_eval = true;
                        }
                    }
                }
            });
            let (rect, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
            let p = ui.painter_at(rect);
            p.rect_filled(rect, 3.0, Color32::from_gray(250));
            // value range of the shown curves
            let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
            for &c in &shown {
                if let Some((a, z)) = b.curves[c].value_range() {
                    lo = lo.min(a);
                    hi = hi.max(z);
                }
            }
            if !lo.is_finite() {
                lo = -10.0;
                hi = 10.0;
            }
            if hi - lo < 2.0 {
                let m = (hi + lo) * 0.5;
                lo = m - 1.0;
                hi = m + 1.0;
            }
            let pad = (hi - lo) * 0.12;
            let (lo, hi) = (lo - pad, hi + pad);
            let y_of = |v: f32| rect.bottom() - 6.0 - (v - lo) / (hi - lo) * (rect.height() - 12.0);
            let v_of = |y: f32| lo + (rect.bottom() - 6.0 - y) / (rect.height() - 12.0).max(1.0) * (hi - lo);
            // grid
            for i in 0..=4 {
                let v = lo + (hi - lo) * i as f32 / 4.0;
                let y = y_of(v);
                p.line_segment([pos2(rect.left(), y), pos2(rect.right(), y)], Stroke::new(1.0_f32, Color32::from_gray(225)));
                p.text(pos2(rect.left() + 4.0, y - 2.0), Align2::LEFT_BOTTOM, format!("{v:.1}"), FontId::proportional(10.0), Color32::from_gray(120));
            }
            let x = self.frame_x(rect, self.frame);
            p.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], Stroke::new(1.5_f32, Color32::from_rgb(220, 40, 40)));
            for &c in &shown {
                let cv = &b.curves[c];
                let mut pts = Vec::new();
                let mut px = rect.left() + 8.0;
                while px <= rect.right() - 8.0 {
                    let f = self.x_frame(rect, px);
                    if let Some(v) = cv.eval(f) {
                        pts.push(pos2(px, y_of(v)));
                    }
                    px += 2.0;
                }
                p.add(egui::Shape::line(pts, Stroke::new(1.8_f32, CURVE_COLORS[c])));
                for (ki, k) in cv.keys.iter().enumerate() {
                    let kp = pos2(self.frame_x(rect, k.frame), y_of(k.value));
                    let selected = self.graph_sel == Some((c, ki));
                    p.circle_filled(kp, if selected { 5.5 } else { 4.0 }, CURVE_COLORS[c]);
                    if selected {
                        p.circle_stroke(kp, 7.0, Stroke::new(1.5_f32, Color32::BLACK));
                    }
                }
            }
            // pick / drag keys
            if resp.drag_started() || resp.clicked() {
                if let Some(pp) = resp.interact_pointer_pos() {
                    let mut best: Option<((usize, usize), f32)> = None;
                    for &c in &shown {
                        for (ki, k) in b.curves[c].keys.iter().enumerate() {
                            let d = pos2(self.frame_x(rect, k.frame), y_of(k.value)).distance(pp);
                            if d < 9.0 && best.is_none_or(|bb| d < bb.1) {
                                best = Some(((c, ki), d));
                            }
                        }
                    }
                    self.graph_sel = best.map(|b| b.0);
                    if resp.drag_started() && self.graph_sel.is_some() {
                        self.checkpoint();
                        self.graph_drag = true;
                    } else if self.graph_sel.is_none() && resp.clicked() {
                        // click on empty graph: scrub
                        let f = self.x_frame(rect, pp.x).round();
                        self.set_frame(f);
                    }
                }
            }
            if resp.dragged() && self.graph_drag {
                if let (Some(pp), Some((c, k))) = (resp.interact_pointer_pos(), self.graph_sel) {
                    let f = self.x_frame(rect, pp.x).round();
                    let v = v_of(pp.y);
                    if let Some(bm) = self.bone_mut(s) {
                        let nk = bm.curves[c].move_key(k, f, v);
                        self.graph_sel = Some((c, nk));
                    }
                    self.needs_eval = true;
                }
            }
            if resp.drag_stopped() {
                self.graph_drag = false;
            }
        });
    }

    fn status_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(&self.status);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let bones: usize = self.scene.characters.iter().map(|c| c.bones.len()).sum();
                    ui.label(format!("{} characters, {} bones", self.scene.characters.len(), bones));
                });
            });
        });
    }
}

fn seg_dist(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_sq().max(1e-6)).clamp(0.0, 1.0);
    (a + ab * t).distance(p)
}

impl eframe::App for App {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // unsaved work stays recoverable; a clean scene leaves nothing behind
        if self.dirty && !self.scene.characters.is_empty() && self.history.recover.is_none() {
            self.write_autosave();
        } else {
            self.clear_autosave();
        }
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !ctx.input(|i| i.pointer.any_down()) && ctx.memory(|m| m.focused().is_none()) {
            self.editing = false;
        }
        self.copilot_poll();
        self.mcp_sync(ctx);
        self.mcp_poll(ctx);
        self.voice_poll(ctx);
        self.handle_screenshots(ctx);
        self.playblast_tick(ctx);
        self.autosave_tick();
        self.handle_dropped_files(ctx);
        self.shortcuts(ctx);
        if self.playing {
            let dt = ctx.input(|i| i.unstable_dt).clamp(0.0, 0.1);
            let mut f = self.frame + dt * self.scene.fps;
            if f > self.scene.end as f32 + 0.999 {
                f = self.scene.start as f32;
            }
            self.frame = f.max(self.scene.start as f32);
            self.needs_eval = true;
            ctx.request_repaint();
        }
        if self.needs_eval {
            let f = if self.playing { self.frame } else { self.frame.round() };
            self.scene.evaluate(f);
            self.needs_eval = false;
        }
        let name = self.path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "Untitled".into());
        let title = format!("{}{} - Puppeteer RS", name, if self.dirty { " *" } else { "" });
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
        self.menu_bar(ctx);
        self.status_bar(ctx);
        self.timeline(ctx);
        self.graph_editor(ctx);
        self.dope_sheet(ctx);
        if !self.recording() {
            // floating windows would end up in the recorded frames
            self.recovery_window(ctx);
            self.versions_window(ctx);
            self.library_window(ctx);
            self.refpose_window(ctx);
            self.playblast_window(ctx);
        }
        self.outliner(ctx);
        self.copilot_panel(ctx);
        self.inspector(ctx);
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| self.viewport(ui));
    }
}
