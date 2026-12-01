//! AI Copilot panel: chat with a local (Ollama) or cloud (OpenRouter) model that poses and
//! animates characters by streaming editor commands. One answer = one undo step.

use super::*;
use crate::copilot::{self as cp, Command, Ctx, Effect};
use crate::llm::{self, ChatMsg, Event, LocalModel, Request};
use crate::openrouter as orr;
use crate::checks;
use crate::settings::Settings;

const MAX_PICTURES: usize = 9;
const EXAMPLES: &[&str] = &[
    "Make Pip wave hello with his right hand for 2 seconds",
    "Pip jumps up and lands, with a crouch before and after",
    "Make Pip walk in place for 2 steps",
    "Add a desk lamp next to Pip and make it nod three times",
    "Make the ball bounce twice, getting lower each time",
];

#[derive(Clone, Copy, PartialEq)]
enum Role {
    User,
    Ai,
    Note,
}

#[derive(Clone, Copy, PartialEq)]
enum LogKind {
    Ok,
    Err,
}

struct Msg {
    role: Role,
    text: String,
    log: Vec<(LogKind, String)>,
    status: String,
    meta: String,
    described: Option<String>,
    error: bool,
    streaming: bool,
}

impl Msg {
    fn new(role: Role, text: impl Into<String>) -> Self {
        Msg { role, text: text.into(), log: vec![], status: String::new(), meta: String::new(), described: None, error: false, streaming: false }
    }
}

struct Picture {
    name: String,
    b64: String,
    tex: egui::TextureHandle,
}

pub struct Copilot {
    pub open: bool,
    pub(super) settings: Settings,
    client: llm::Client,
    local: Vec<LocalModel>,
    local_err: Option<String>,
    remote: Vec<orr::ModelInfo>,
    remote_filter: String,
    browse: bool,
    key_status: Option<Result<String, String>>,
    show_settings: bool,
    msgs: Vec<Msg>,
    input: String,
    pictures: Vec<Picture>,
    pub busy: bool,
    history: Vec<ChatMsg>,
    /// Scene before the answer started (pushed to undo on the first change).
    before: Option<Scene>,
    pushed: bool,
    ctx: Ctx,
    /// The request being answered, and whether its one check-and-fix round has run.
    turn_prompt: String,
    turn_model: String,
    review_round: u32,
    startup_prompt: Option<String>,
    focus: bool,
}

impl Copilot {
    pub fn new(ctx: &egui::Context) -> Self {
        let mut settings = Settings::load();
        let args: Vec<String> = std::env::args().collect();
        let after = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned();
        if let Some(m) = after("--copilot-model") {
            settings.model = m;
        }
        orr::set_key(&settings.openrouter_key);
        let repaint = ctx.clone();
        let client = llm::Client::new(settings.ollama_host.clone(), move || repaint.request_repaint());
        client.send(Request::ListLocal);
        if orr::has_key() {
            client.send(Request::ListRemote); // prices for cost estimates
        }
        Copilot {
            open: settings.copilot_open,
            settings,
            client,
            local: vec![],
            local_err: None,
            remote: vec![],
            remote_filter: String::new(),
            browse: false,
            key_status: None,
            show_settings: false,
            msgs: vec![],
            input: String::new(),
            pictures: vec![],
            busy: false,
            history: vec![],
            before: None,
            pushed: false,
            ctx: Ctx::default(),
            turn_prompt: String::new(),
            turn_model: String::new(),
            review_round: 0,
            startup_prompt: after("--copilot"),
            focus: false,
        }
    }

    fn builder_model(&self) -> Option<String> {
        if !self.settings.model.is_empty() {
            return Some(self.settings.model.clone());
        }
        llm::pick_builder(&self.local)
    }

    fn vision_model(&self, builder: &str) -> Option<String> {
        if !self.settings.vision_model.is_empty() {
            return Some(self.settings.vision_model.clone());
        }
        if orr::is_remote(builder) {
            return Some(builder.to_string()); // cloud models used here can see pictures
        }
        llm::pick_vision(&self.local)
    }

    pub(super) fn save_settings(&mut self) {
        self.settings.copilot_open = self.open;
        let mut s = self.settings.clone();
        // don't persist a --copilot-model override
        if std::env::args().any(|a| a == "--copilot-model") {
            s.model = Settings::load().model;
        }
        s.save();
    }
}

impl App {
    /// Installed local models that can do the job (vision = can read pictures).
    pub(super) fn copilot_local_models(&self, vision: bool) -> Vec<String> {
        self.copilot.local.iter().filter(|m| if vision { m.vision } else { m.builder }).map(|m| m.name.clone()).collect()
    }

    pub(super) fn copilot_remote_models(&self) -> Vec<String> {
        self.copilot.settings.remote_models.clone()
    }

    pub(super) fn copilot_builder(&self) -> Option<String> {
        self.copilot.builder_model()
    }

    pub(super) fn copilot_vision(&self, builder: &str) -> Option<String> {
        self.copilot.vision_model(builder)
    }

    pub(super) fn copilot_client_send(&self, r: Request) {
        self.copilot.client.send(r);
    }

    pub(super) fn apply_view(&mut self, v: &str) {
        match v {
            "front" => self.cam.set_angles(-90.0, 0.0),
            "side" => self.cam.set_angles(0.0, 0.0),
            "top" => self.cam.set_angles(-90.0, 89.0),
            "perspective" => self.cam.set_angles(-62.0, 22.0),
            _ => self.fit_view(),
        }
    }

    pub(super) fn copilot_mcp_settings(&self) -> (bool, u16) {
        (self.copilot.settings.mcp_enabled, self.copilot.settings.mcp_port)
    }

    pub(super) fn copilot_set_mcp(&mut self, on: bool, port: u16) {
        self.copilot.settings.mcp_enabled = on;
        self.copilot.settings.mcp_port = port;
        self.copilot.save_settings();
    }

    /// --mcp: serve for this run without changing the saved setting.
    pub(super) fn copilot_enable_mcp_for_session(&mut self) {
        self.copilot.settings.mcp_enabled = true;
    }

    /// A note in the chat (e.g. what an external agent did), with its log lines.
    pub(super) fn copilot_note(&mut self, text: String, log: Vec<String>) {
        let mut m = Msg::new(Role::Note, text);
        m.log = log.into_iter().map(|l| (if l.starts_with("error") || l.starts_with("skipped") { LogKind::Err } else { LogKind::Ok }, l)).collect();
        self.copilot.msgs.push(m);
    }

    pub(super) fn copilot_last_answer(&self) -> String {
        let Some(m) = self.copilot.msgs.iter().rev().find(|m| matches!(m.role, Role::Ai) || m.error) else {
            return "(no answer)".into();
        };
        let mut s = m.text.clone();
        for (_, l) in &m.log {
            s.push_str("\n- ");
            s.push_str(l);
        }
        s
    }

    /// Commands from outside the chat (an MCP agent): one undo step, one log line each.
    pub(super) fn copilot_run_external(&mut self, cmds: &[Command]) -> Vec<String> {
        self.copilot.before = None;
        self.copilot.pushed = false;
        self.copilot.ctx.character = self.sel.map(|s| s.ch);
        self.copilot.ctx.bone = self.sel.map(|s| s.bone);
        let log = cmds
            .iter()
            .map(|c| match self.copilot_apply(c) {
                (LogKind::Err, l) => format!("error: {l}"),
                (_, l) => l,
            })
            .collect();
        self.copilot.pushed = false;
        log
    }

    pub(super) fn copilot_focus(&mut self) {
        self.copilot.focus = true;
    }

    fn streaming_msg(&mut self) -> Option<&mut Msg> {
        self.copilot.msgs.iter_mut().rev().find(|m| m.streaming)
    }

    pub(super) fn copilot_poll(&mut self) {
        if let Some(p) = self.copilot.startup_prompt.take() {
            if self.copilot.local.is_empty() && self.copilot.local_err.is_none() && !orr::is_remote(&self.copilot.settings.model) {
                self.copilot.startup_prompt = Some(p); // wait for the model list
            } else {
                self.copilot.open = true;
                self.copilot_send(p);
            }
        }
        while let Ok(ev) = self.copilot.client.rx.try_recv() {
            match ev {
                Event::LocalModels(r) => match r {
                    Ok(m) => {
                        self.copilot.local = m;
                        self.copilot.local_err = None;
                    }
                    Err(e) => self.copilot.local_err = Some(e),
                },
                Event::RemoteModels(r) => match r {
                    Ok(m) => self.copilot.remote = m,
                    Err(e) => self.copilot.key_status = Some(Err(e)),
                },
                Event::KeyStatus(r) => self.copilot.key_status = Some(r),
                Event::Status(s) => {
                    if let Some(m) = self.streaming_msg() {
                        m.status = s;
                    }
                }
                Event::Described { model, text, secs } => {
                    if let Some(m) = self.streaming_msg() {
                        m.described = Some(text);
                        m.meta = format!("picture read by {} in {secs:.0}s", llm::display_model(&model));
                    }
                }
                Event::Delta { reply, commands } => {
                    if let Some(m) = self.streaming_msg() {
                        m.text = reply;
                    }
                    self.copilot_apply_all(&commands);
                }
                Event::Usage(u) => {
                    let month = checks::this_month();
                    if self.copilot.settings.spend_month != month {
                        self.copilot.settings.spend_month = month;
                        self.copilot.settings.spend_usd = 0.0;
                    }
                    self.copilot.settings.spend_usd += u.cost;
                    self.copilot.save_settings();
                    if let Some(m) = self.streaming_msg() {
                        let line = format!("{} tokens, {}", u.prompt_tokens + u.completion_tokens, checks::dollars(u.cost));
                        m.meta = if m.meta.is_empty() { line } else { format!("{} · {line}", m.meta) };
                    }
                }
                Event::Done { model, reply, commands, secs } => {
                    self.copilot_apply_all(&commands);
                    if self.copilot_maybe_review(&model, &reply, secs) {
                        continue;
                    }
                    let mut summary = String::new();
                    if let Some(m) = self.streaming_msg() {
                        if !reply.trim().is_empty() {
                            m.text = reply;
                        }
                        if m.text.trim().is_empty() {
                            m.text = if m.log.is_empty() { "(no changes)".into() } else { "Done.".into() };
                        }
                        m.streaming = false;
                        m.status.clear();
                        let lead = if m.meta.is_empty() { String::new() } else { format!("{} · ", m.meta) };
                        m.meta = format!("{lead}{} · {secs:.1}s", llm::display_model(&model));
                        summary = m.text.clone();
                    }
                    self.copilot.history.push(ChatMsg { role: "assistant".into(), content: summary });
                    self.copilot_finish();
                }
                Event::PoseStatus(s) => self.ref_status(s),
                Event::PosePlanned(r) => self.ref_planned(r),
                Event::Error(e) => {
                    let cancelled = e == "cancelled";
                    if let Some(m) = self.streaming_msg() {
                        m.streaming = false;
                        m.status.clear();
                        m.error = !cancelled;
                        let applied = m.log.iter().filter(|(k, _)| *k == LogKind::Ok).count();
                        m.text = if cancelled {
                            format!("Stopped.{}", if applied > 0 { " Undo reverts the changes made so far." } else { "" })
                        } else {
                            e
                        };
                    }
                    self.copilot_finish();
                }
            }
        }
    }

    /// After an answer: if it introduced animation problems, ask the model once to fix them
    /// (the fix lands in the same undo step). Returns true if a review started.
    fn copilot_maybe_review(&mut self, model: &str, reply: &str, secs: f32) -> bool {
        if !self.copilot.settings.review || self.copilot.review_round > 0 {
            return false;
        }
        let Some(before) = self.copilot.before.clone() else { return false };
        let old = checks::check_scene(&before);
        let new: Vec<String> = checks::check_scene(&self.scene).into_iter().filter(|p| !old.contains(p)).collect();
        if new.is_empty() {
            return false;
        }
        if let Some(m) = self.streaming_msg() {
            if !reply.trim().is_empty() {
                m.text = reply.to_string();
            }
            m.streaming = false;
            m.status.clear();
            m.meta = format!("{} · {secs:.1}s", llm::display_model(model));
            for p in &new {
                m.log.push((LogKind::Err, format!("check: {p}")));
            }
        }
        let mut m = Msg::new(Role::Ai, "");
        m.streaming = true;
        m.status = format!("Fixing {} problem(s)…", new.len());
        self.copilot.msgs.push(m);
        self.copilot.review_round += 1;
        let scene = cp::describe_scene(&self.scene, self.frame.round(), self.sel.map(|s| (s.ch, s.bone)));
        self.copilot.client.send(Request::Chat(llm::ChatReq {
            model: model.to_string(),
            vision_model: None,
            history: self.copilot.history.clone(),
            scene,
            prompt: checks::review_prompt(&self.copilot.turn_prompt, &new),
            images: vec![],
            fallback: None,
        }));
        true
    }

    fn copilot_finish(&mut self) {
        self.copilot.review_round = 0;
        self.copilot.busy = false;
        self.copilot.before = None;
        self.copilot.pushed = false;
        if self.copilot.history.len() > 16 {
            let n = self.copilot.history.len() - 16;
            self.copilot.history.drain(..n);
        }
    }

    fn copilot_apply_all(&mut self, cmds: &[Command]) {
        for c in cmds {
            if c.action == "chat" {
                continue;
            }
            let (kind, line) = self.copilot_apply(c);
            if let Some(m) = self.streaming_msg() {
                m.log.push((kind, line));
            }
        }
    }

    /// Apply one command; the first change of an answer opens its single undo step.
    fn copilot_apply(&mut self, c: &Command) -> (LogKind, String) {
        if cp::is_mutating(&c.action) && !self.copilot.pushed {
            let b = self.copilot.before.clone().unwrap_or_else(|| self.scene.clone());
            self.undo.push(b);
            self.redo.clear();
            self.copilot.pushed = true;
            self.dirty = true;
        }
        self.copilot.ctx.frame = self.frame.round();
        match cp::apply(&mut self.scene, &mut self.copilot.ctx, c) {
            Ok((line, effect)) => {
                match effect {
                    Effect::Frame(f) => {
                        self.playing = false;
                        self.set_frame(f);
                    }
                    Effect::Play(p) => {
                        self.playing = p;
                        if p {
                            self.frame = self.scene.start as f32;
                        }
                    }
                    Effect::View(v) => self.apply_view(&v),
                    Effect::Undo => self.undo(),
                    Effect::Redo => self.redo(),
                    Effect::None => {}
                }
                self.after_structure_change();
                if let (Some(ci), Some(bi)) = (self.copilot.ctx.character, self.copilot.ctx.bone) {
                    self.sel = Some(Sel { ch: ci, bone: bi });
                }
                (LogKind::Ok, line)
            }
            Err(e) => (LogKind::Err, format!("{}: {e}", c.action)),
        }
    }

    pub(super) fn copilot_send(&mut self, text: String) {
        let text = text.trim().to_string();
        if self.copilot.busy || (text.is_empty() && self.copilot.pictures.is_empty()) {
            return;
        }
        self.copilot.input.clear();
        let pictures = std::mem::take(&mut self.copilot.pictures);
        let mut user = Msg::new(Role::User, if text.is_empty() { "(pose like the picture)".to_string() } else { text.clone() });
        if !pictures.is_empty() {
            user.meta = format!("{} picture(s)", pictures.len());
        }
        self.copilot.msgs.push(user);
        self.copilot.ctx.character = self.sel.map(|s| s.ch);
        self.copilot.ctx.bone = self.sel.map(|s| s.bone);

        // simple requests: instant, no model
        if pictures.is_empty() {
            if let Some(mut cmds) = cp::parse_simple(&text) {
                for c in &mut cmds {
                    if matches!(c.action.as_str(), "key" | "reset_pose") {
                        c.bone = self.sel.and_then(|s| self.bone(s)).map(|b| b.name.clone());
                    }
                }
                let mut m = Msg::new(Role::Ai, "");
                m.streaming = true;
                self.copilot.msgs.push(m);
                self.copilot.before = Some(self.scene.clone());
                self.copilot.pushed = false;
                self.copilot_apply_all(&cmds);
                if let Some(m) = self.streaming_msg() {
                    m.streaming = false;
                    m.text = if m.log.iter().all(|(k, _)| *k == LogKind::Ok) { "Done.".into() } else { "I couldn't do that.".into() };
                    m.meta = "instant, no model needed".into();
                }
                self.copilot_finish();
                return;
            }
        }
        // quick pose edits can go to a small fast model
        let quick = (self.copilot.settings.route_quick && pictures.is_empty() && checks::classify(&text) == Some(true))
            .then(|| Some(self.copilot.settings.quick_model.clone()).filter(|q| !q.is_empty()).or_else(|| llm::pick_quick(&self.copilot.local)))
            .flatten();
        let Some(model) = quick.clone().or_else(|| self.copilot.builder_model()) else {
            let mut m = Msg::new(
                Role::Note,
                format!("No AI model available. Install Ollama and run `ollama pull {}`, or add an OpenRouter key in settings to use a cloud model.", llm::RECOMMENDED_MODEL),
            );
            m.error = true;
            self.copilot.msgs.push(m);
            return;
        };
        if orr::is_remote(&model) && !orr::has_key() {
            let mut m = Msg::new(Role::Note, "That's a cloud model: add your OpenRouter API key in settings first.");
            m.error = true;
            self.copilot.msgs.push(m);
            return;
        }
        let s = &mut self.copilot.settings;
        if orr::is_remote(&model) && s.budget_usd > 0.0 {
            if s.spend_month != checks::this_month() {
                s.spend_month = checks::this_month();
                s.spend_usd = 0.0;
            }
            if s.spend_usd >= s.budget_usd {
                let mut m = Msg::new(Role::Note, format!("This month's cloud budget ({}) is used up. Raise it in Settings, or pick a local model.", checks::dollars(s.budget_usd)));
                m.error = true;
                self.copilot.msgs.push(m);
                return;
            }
        }
        let vision_model = if pictures.is_empty() { None } else { self.copilot.vision_model(&model) };
        let scene = cp::describe_scene(&self.scene, self.frame.round(), self.sel.map(|s| (s.ch, s.bone)));
        let mut m = Msg::new(Role::Ai, "");
        m.streaming = true;
        m.status = "Starting…".into();
        if quick.is_some() {
            m.meta = format!("quick edit, {}", llm::display_model(&model));
        }
        // estimate the cost up front when the model's price is known (system prompt ~6k chars)
        if let Some(info) = orr::is_remote(&model).then(|| self.copilot.remote.iter().find(|r| r.id == orr::model_id(&model))).flatten() {
            let est = checks::estimate_cost(6000 + scene.len() + text.len(), info.price_in, info.price_out);
            m.meta = format!("≈ {} est.", checks::dollars(est));
        }
        self.copilot.turn_prompt = text.clone();
        self.copilot.turn_model = model.clone();
        self.copilot.msgs.push(m);
        self.copilot.busy = true;
        self.copilot.before = Some(self.scene.clone());
        self.copilot.pushed = false;
        let fallback = if orr::is_remote(&model) { None } else { llm::pick_smaller(&self.copilot.local, &model) };
        self.copilot.history.push(ChatMsg { role: "user".into(), content: text.clone() });
        let history = self.copilot.history[..self.copilot.history.len() - 1].to_vec();
        self.copilot.client.send(Request::Chat(llm::ChatReq {
            model,
            vision_model,
            history,
            scene,
            prompt: text,
            images: pictures.into_iter().map(|p| p.b64).collect(),
            fallback,
        }));
    }

    pub(super) fn copilot_attach(&mut self, ctx: &egui::Context, name: String, bytes: &[u8]) {
        if self.copilot.pictures.len() >= MAX_PICTURES {
            self.status = format!("At most {MAX_PICTURES} pictures per request");
            return;
        }
        match llm::prepare_image(bytes) {
            Ok((b64, rgba)) => {
                let thumb = image::imageops::thumbnail(&rgba, 96, (96.0 * rgba.height() as f32 / rgba.width().max(1) as f32).max(1.0) as u32);
                let img = egui::ColorImage::from_rgba_unmultiplied([thumb.width() as usize, thumb.height() as usize], thumb.as_raw());
                let tex = ctx.load_texture(format!("pic-{name}"), img, egui::TextureOptions::LINEAR);
                self.copilot.pictures.push(Picture { name, b64, tex });
                self.copilot.open = true;
            }
            Err(e) => self.status = e,
        }
    }

    /// Files dropped on the window: pictures go to the Copilot, .pup files open.
    pub(super) fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let files = ctx.input(|i| i.raw.dropped_files.clone());
        for f in files {
            let name = f.path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or(f.name.clone());
            let ext = name.rsplit('.').next().unwrap_or("").to_lowercase();
            let bytes = match (&f.bytes, &f.path) {
                (Some(b), _) => b.to_vec(),
                (None, Some(p)) => std::fs::read(p).unwrap_or_default(),
                _ => continue,
            };
            match ext.as_str() {
                "png" | "jpg" | "jpeg" if self.refs.open => self.ref_add_picture(ctx, name, &bytes),
                "png" | "jpg" | "jpeg" => self.copilot_attach(ctx, name, &bytes),
                "pup" => {
                    if let Some(p) = &f.path {
                        match io::load_with_versions(p) {
                            Ok((s, v)) => {
                                self.checkpoint();
                                self.scene = s;
                                self.history.versions = v;
                                self.path = Some(p.clone());
                                self.sel = None;
                                self.after_structure_change();
                                self.status = format!("Opened {name}");
                            }
                            Err(e) => self.status = format!("Open failed: {e}"),
                        }
                    }
                }
                _ => self.status = format!("Can't open {name}"),
            }
        }
    }

    // ------------------------------------------------------------ panel

    pub(super) fn copilot_panel(&mut self, ctx: &egui::Context) {
        if !self.copilot.open {
            return;
        }
        egui::SidePanel::right("copilot").resizable(true).default_width(340.0).min_width(280.0).show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.heading("AI Copilot");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("x").on_hover_text("Close").clicked() {
                        self.copilot.open = false;
                        self.copilot.save_settings();
                    }
                    ui.toggle_value(&mut self.copilot.show_settings, "Settings");
                    if ui.small_button("Clear").on_hover_text("Clear the chat").clicked() {
                        self.copilot.msgs.clear();
                        self.copilot.history.clear();
                    }
                });
            });
            self.model_picker(ui);
            if self.copilot.show_settings {
                self.copilot_settings(ui);
            }
            ui.separator();
            let input_h = 120.0 + if self.copilot.pictures.is_empty() { 0.0 } else { 80.0 };
            egui::ScrollArea::vertical().max_height(ui.available_height() - input_h).stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
                if self.copilot.msgs.is_empty() {
                    ui.label("Describe a pose or an animation and the Copilot sets the keys for you. Try:");
                    for e in EXAMPLES {
                        if ui.add(egui::Button::new(egui::RichText::new(*e).size(12.0)).wrap()).clicked() {
                            self.copilot.input = e.to_string();
                        }
                    }
                }
                for m in &self.copilot.msgs {
                    let (bg, who) = match m.role {
                        Role::User => (Color32::from_rgb(225, 236, 252), "You"),
                        Role::Ai => (Color32::from_gray(245), "Copilot"),
                        Role::Note => (Color32::from_rgb(255, 243, 222), "Note"),
                    };
                    egui::Frame::new().fill(bg).corner_radius(6.0).inner_margin(6.0).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(egui::RichText::new(who).strong().size(12.0));
                        if !m.text.is_empty() {
                            ui.label(if m.error { egui::RichText::new(&m.text).color(Color32::from_rgb(190, 40, 30)) } else { egui::RichText::new(&m.text) });
                        }
                        if let Some(d) = &m.described {
                            egui::CollapsingHeader::new("What the picture shows").id_salt(d.len() + m.text.len()).show(ui, |ui| {
                                ui.label(egui::RichText::new(d).size(11.0));
                            });
                        }
                        for (k, l) in &m.log {
                            let col = if *k == LogKind::Ok { Color32::from_rgb(30, 120, 50) } else { Color32::from_rgb(190, 40, 30) };
                            ui.label(egui::RichText::new(format!("{} {l}", if *k == LogKind::Ok { "+" } else { "!" })).size(11.5).color(col));
                        }
                        if m.streaming {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(egui::RichText::new(&m.status).size(11.5).color(Color32::GRAY));
                            });
                        }
                        if !m.meta.is_empty() {
                            ui.label(egui::RichText::new(&m.meta).size(10.5).color(Color32::GRAY));
                        }
                    });
                    ui.add_space(4.0);
                }
            });
            ui.separator();
            if !self.copilot.pictures.is_empty() {
                let mut remove = None;
                ui.horizontal_wrapped(|ui| {
                    for (i, p) in self.copilot.pictures.iter().enumerate() {
                        ui.vertical(|ui| {
                            ui.add(egui::Image::new(&p.tex).max_size(vec2(60.0, 60.0))).on_hover_text(&p.name);
                            if ui.small_button("x").clicked() {
                                remove = Some(i);
                            }
                        });
                    }
                });
                if let Some(i) = remove {
                    self.copilot.pictures.remove(i);
                }
            }
            let r = ui.add(
                egui::TextEdit::multiline(&mut self.copilot.input)
                    .hint_text("Describe a pose or animation… (Enter sends, Shift+Enter = new line)")
                    .desired_rows(3)
                    .desired_width(f32::INFINITY),
            );
            if self.copilot.focus {
                r.request_focus();
                self.copilot.focus = false;
            }
            let mut send = r.has_focus() && ui.input(|i| i.key_pressed(Key::Enter) && !i.modifiers.shift);
            if send {
                // drop the newline the Enter key just typed
                while self.copilot.input.ends_with('\n') {
                    self.copilot.input.pop();
                }
            }
            ui.horizontal(|ui| {
                if ui.button("Picture…").on_hover_text("Attach 1-9 pictures (or drop them on the window) to pose a character like them").clicked() {
                    if let Some(files) = rfd::FileDialog::new().add_filter("Pictures", &["png", "jpg", "jpeg"]).pick_files() {
                        let c = ui.ctx().clone();
                        for p in files {
                            if let Ok(b) = std::fs::read(&p) {
                                let n = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                                self.copilot_attach(&c, n, &b);
                            }
                        }
                    }
                }
                self.voice_buttons(ui);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if self.copilot.busy {
                        if ui.button("Stop").clicked() {
                            self.copilot.client.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                        }
                    } else if ui.add_enabled(!self.copilot.input.trim().is_empty() || !self.copilot.pictures.is_empty(), egui::Button::new("Send")).clicked() {
                        send = true;
                    }
                });
            });
            self.voice_status(ui);
            if send && !self.copilot.busy {
                let t = self.copilot.input.clone();
                self.copilot_send(t);
            }
        });
    }

    fn model_picker(&mut self, ui: &mut egui::Ui) {
        let auto = llm::pick_builder(&self.copilot.local);
        let cur = self.copilot.settings.model.clone();
        let shown = if cur.is_empty() {
            format!("Auto ({})", auto.as_deref().map(llm::display_model).unwrap_or_else(|| "no local model".into()))
        } else {
            llm::display_model(&cur)
        };
        let mut pick: Option<String> = None;
        ui.horizontal(|ui| {
            ui.label("Model");
            egui::ComboBox::from_id_salt("cp-model").selected_text(shown).width(ui.available_width() - 8.0).show_ui(ui, |ui| {
                if ui.selectable_label(cur.is_empty(), "Auto (best installed)").clicked() {
                    pick = Some(String::new());
                }
                for m in self.copilot.local.iter().filter(|m| m.builder && !m.vision) {
                    if ui.selectable_label(cur == m.name, format!("{}  {}", m.name, m.params)).clicked() {
                        pick = Some(m.name.clone());
                    }
                }
                for r in &self.copilot.settings.remote_models {
                    if ui.selectable_label(&cur == r, llm::display_model(r)).clicked() {
                        pick = Some(r.clone());
                    }
                }
            });
        });
        if let Some(e) = &self.copilot.local_err {
            ui.label(egui::RichText::new(e).size(11.0).color(Color32::from_rgb(170, 90, 0)));
        }
        if let Some(p) = pick {
            self.copilot.settings.model = p;
            self.copilot.save_settings();
        }
    }

    fn copilot_settings(&mut self, ui: &mut egui::Ui) {
        egui::Frame::new().fill(Color32::from_gray(246)).corner_radius(6.0).inner_margin(6.0).show(ui, |ui| {
            let mut changed = false;
            ui.horizontal(|ui| {
                ui.label("Ollama");
                if ui.text_edit_singleline(&mut self.copilot.settings.ollama_host).lost_focus() {
                    self.copilot.client.set_host(&self.copilot.settings.ollama_host);
                    self.copilot.client.send(Request::ListLocal);
                    changed = true;
                }
            });
            ui.horizontal(|ui| {
                ui.label("Vision model");
                let cur = self.copilot.settings.vision_model.clone();
                egui::ComboBox::from_id_salt("cp-vision").selected_text(if cur.is_empty() { "Auto".to_string() } else { llm::display_model(&cur) }).show_ui(ui, |ui| {
                    changed |= ui.selectable_value(&mut self.copilot.settings.vision_model, String::new(), "Auto").changed();
                    for m in self.copilot.local.iter().filter(|m| m.vision) {
                        changed |= ui.selectable_value(&mut self.copilot.settings.vision_model, m.name.clone(), &m.name).changed();
                    }
                    for r in self.copilot.settings.remote_models.clone() {
                        changed |= ui.selectable_value(&mut self.copilot.settings.vision_model, r.clone(), llm::display_model(&r)).changed();
                    }
                });
            });
            ui.horizontal(|ui| {
                ui.label("OpenRouter key");
                let r = ui.add(egui::TextEdit::singleline(&mut self.copilot.settings.openrouter_key).password(true).desired_width(150.0));
                if r.changed() {
                    orr::set_key(&self.copilot.settings.openrouter_key);
                    changed = true;
                }
                if ui.small_button("Test").clicked() {
                    self.copilot.key_status = None;
                    self.copilot.client.send(Request::CheckKey);
                }
            });
            match &self.copilot.key_status {
                Some(Ok(s)) => {
                    ui.label(egui::RichText::new(s).size(11.0).color(Color32::from_rgb(30, 120, 50)));
                }
                Some(Err(e)) => {
                    ui.label(egui::RichText::new(e).size(11.0).color(Color32::from_rgb(190, 40, 30)));
                }
                None => {}
            }
            ui.label(egui::RichText::new("Keys are saved only in your settings file on this computer.").size(10.5).color(Color32::GRAY));
            changed |= ui
                .checkbox(&mut self.copilot.settings.review, "Check & fix AI animations")
                .on_hover_text("After an answer, check joint limits, the floor, loops and the frame range, and ask the model once to fix new problems")
                .changed();
            changed |= ui
                .checkbox(&mut self.copilot.settings.route_quick, "Quick pose edits use a fast model")
                .on_hover_text("\"bend the knee more\" goes to a small model; animations use the main one")
                .changed();
            ui.horizontal(|ui| {
                ui.label("Cloud budget / month");
                changed |= ui.add(egui::DragValue::new(&mut self.copilot.settings.budget_usd).range(0.0..=1000.0).speed(0.1).prefix("$").max_decimals(2)).on_hover_text("0 = no limit").changed();
            });
            let spent = if self.copilot.settings.spend_month == checks::this_month() { self.copilot.settings.spend_usd } else { 0.0 };
            ui.label(egui::RichText::new(format!("Spent this month: {}", checks::dollars(spent))).size(11.0).color(Color32::GRAY));
            if ui.toggle_value(&mut self.copilot.browse, "Browse cloud models…").clicked() && self.copilot.browse && self.copilot.remote.is_empty() {
                self.copilot.client.send(Request::ListRemote);
            }
            if self.copilot.browse {
                ui.add(egui::TextEdit::singleline(&mut self.copilot.remote_filter).hint_text("Filter, e.g. claude, gpt, gemini"));
                let f = self.copilot.remote_filter.to_lowercase();
                let mut add = None;
                egui::ScrollArea::vertical().id_salt("remote").max_height(160.0).show(ui, |ui| {
                    if self.copilot.remote.is_empty() {
                        ui.label("Loading the catalogue…");
                    }
                    for m in self.copilot.remote.iter().filter(|m| f.is_empty() || m.id.to_lowercase().contains(&f)).take(80) {
                        let full = format!("{}{}", orr::PREFIX, m.id);
                        let have = self.copilot.settings.remote_models.contains(&full);
                        ui.horizontal(|ui| {
                            if ui.add_enabled(!have, egui::Button::new(if have { "added" } else { "add" }).small()).clicked() {
                                add = Some(full.clone());
                            }
                            ui.label(egui::RichText::new(format!("{}  ${:.2}/${:.2} per M", m.id, m.price_in, m.price_out)).size(11.0));
                        });
                    }
                });
                if let Some(a) = add {
                    self.copilot.settings.remote_models.push(a);
                    changed = true;
                }
            }
            self.mcp_settings(ui);
            self.voice_settings(ui);
            if changed {
                self.copilot.save_settings();
            }
        });
    }
}
