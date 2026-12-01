//! App side of the MCP server: carry out external agents' tool calls on the UI thread,
//! show them in the Copilot chat, and the settings section that turns the server on.

use super::*;
use crate::checks;
use crate::copilot::{self as cp, Command};
use crate::mcp::{self, Call, Content, ToolResult};
use base64::Engine;
use std::sync::mpsc::Sender;
use std::time::Instant;

#[derive(Default)]
pub struct McpState {
    server: Option<mcp::Server>,
    error: Option<String>,
    /// An ask_copilot call waiting for the Copilot to finish.
    ask: Option<(Sender<ToolResult>, Instant)>,
    /// A render_frame call waiting for the screenshot.
    shot: Option<(Sender<ToolResult>, Instant)>,
    /// A playblast call waiting for the GIF to be written.
    blast: Option<(Sender<ToolResult>, Instant)>,
    calls: usize,
}

fn text(s: impl Into<String>) -> ToolResult {
    Ok(vec![Content::Text(s.into())])
}

impl App {
    /// Start or stop the server to match the settings.
    pub(super) fn mcp_sync(&mut self, ctx: &egui::Context) {
        let (want, port) = self.copilot_mcp_settings();
        if want && self.mcp.server.as_ref().is_some_and(|s| s.port != port) {
            self.mcp.server = None;
        }
        if want && self.mcp.server.is_none() && self.mcp.error.is_none() {
            let c = ctx.clone();
            match mcp::Server::start(port, move || c.request_repaint()) {
                Ok(s) => self.mcp.server = Some(s),
                Err(e) => self.mcp.error = Some(e),
            }
        }
        if !want {
            self.mcp.server = None;
            self.mcp.error = None;
        }
    }

    pub(super) fn mcp_poll(&mut self, ctx: &egui::Context) {
        if let Some((_, t)) = &self.mcp.ask {
            if !self.copilot.busy {
                let (tx, _) = self.mcp.ask.take().unwrap();
                let _ = tx.send(text(self.copilot_last_answer()));
            } else if t.elapsed().as_secs() > 590 {
                let (tx, _) = self.mcp.ask.take().unwrap();
                let _ = tx.send(Err("the Copilot is still working; check get_scene later".into()));
            }
        }
        if self.mcp.shot.as_ref().is_some_and(|(_, t)| t.elapsed().as_secs() > 15) {
            let (tx, _) = self.mcp.shot.take().unwrap();
            let _ = tx.send(Err("no picture: is the Puppeteer RS window minimised?".into()));
        }
        if let Some((_, t)) = &self.mcp.blast {
            if !self.playblast_busy() {
                let (tx, _) = self.mcp.blast.take().unwrap();
                let s = self.status.clone();
                let _ = tx.send(if s.starts_with("Playblast:") { text(s) } else { Err(s) });
            } else if t.elapsed().as_secs() > 590 {
                let (tx, _) = self.mcp.blast.take().unwrap();
                let _ = tx.send(Err("the playblast is still running".into()));
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(250));
            }
        }
        let calls: Vec<Call> = match &self.mcp.server {
            Some(s) => s.calls.try_iter().collect(),
            None => return,
        };
        for c in calls {
            self.mcp.calls += 1;
            self.mcp_call(ctx, c);
        }
    }

    /// A screenshot for a waiting render_frame call. Returns false when none is waiting.
    pub(super) fn mcp_shot(&mut self, img: &egui::ColorImage, ppp: f32) -> bool {
        let Some((tx, _)) = self.mcp.shot.take() else { return false };
        let r = super::playblast::crop_rgba(img, self.history.view_rect, ppp, 1280)
            .and_then(|im| {
                let mut out = std::io::Cursor::new(Vec::new());
                im.write_to(&mut out, image::ImageFormat::Png).ok()?;
                Some(out.into_inner())
            })
            .map(|png| vec![Content::Png(base64::engine::general_purpose::STANDARD.encode(png)), Content::Text(format!("Frame {}", self.frame.round()))])
            .ok_or_else(|| "the 3D view is too small to capture".to_string());
        let _ = tx.send(r);
        true
    }

    fn mcp_call(&mut self, ctx: &egui::Context, c: Call) {
        let reply = c.reply;
        let busy_blast = self.playblast_busy();
        match c.tool.as_str() {
            "get_scene" => {
                let sel = self.sel.map(|s| (s.ch, s.bone));
                let _ = reply.send(text(cp::describe_scene(&self.scene, self.frame, sel)));
            }
            "run_commands" => {
                let list = c.args["commands"].as_array().cloned().unwrap_or_default();
                if list.is_empty() {
                    let _ = reply.send(Err("\"commands\" must be a non-empty array".into()));
                    return;
                }
                if self.copilot.busy || busy_blast {
                    let _ = reply.send(Err("the app is busy (Copilot answer or playblast); try again shortly".into()));
                    return;
                }
                let mut cmds = vec![];
                let mut log = vec![];
                for v in list {
                    match serde_json::from_value::<Command>(v.clone()) {
                        Ok(c) => cmds.push(c),
                        Err(e) => log.push(format!("skipped {v}: {e}")),
                    }
                }
                log.extend(self.copilot_run_external(&cmds));
                let failed = log.iter().filter(|l| l.starts_with("error") || l.starts_with("skipped")).count();
                self.copilot_note(format!("Agent: an external AI agent ran {} command(s) (one undo step)", cmds.len()), log.clone());
                let mut out = log.join("\n");
                if failed > 0 {
                    out.push_str(&format!("\n{failed} command(s) failed"));
                }
                let _ = reply.send(text(out));
            }
            "check_scene" => {
                let problems = checks::check_scene(&self.scene);
                let _ = reply.send(text(if problems.is_empty() { "OK: no problems found".to_string() } else { problems.iter().map(|p| format!("PROBLEM: {p}")).collect::<Vec<_>>().join("\n") }));
            }
            "ask_copilot" => {
                let prompt = c.args["prompt"].as_str().unwrap_or("").trim().to_string();
                if prompt.is_empty() {
                    let _ = reply.send(Err("\"prompt\" is required".into()));
                } else if self.copilot.busy || self.mcp.ask.is_some() || busy_blast {
                    let _ = reply.send(Err("the Copilot is busy with another request; try again shortly".into()));
                } else {
                    self.copilot.open = true;
                    self.copilot_send(prompt);
                    self.mcp.ask = Some((reply, Instant::now()));
                }
            }
            "render_frame" => {
                if busy_blast || self.mcp.shot.is_some() {
                    let _ = reply.send(Err("another picture or playblast is being taken".into()));
                    return;
                }
                if let Some(f) = c.args["frame"].as_f64() {
                    self.playing = false;
                    self.set_frame(f as f32);
                }
                if let Some(v) = c.args["view"].as_str() {
                    self.apply_view(v);
                }
                self.mcp.shot = Some((reply, Instant::now()));
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
            }
            "playblast" => {
                if busy_blast || self.mcp.blast.is_some() {
                    let _ = reply.send(Err("a playblast is already running".into()));
                    return;
                }
                let stem = self.path.as_ref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "untitled".into());
                let mut path = match c.args["path"].as_str().filter(|p| !p.trim().is_empty()) {
                    Some(p) => PathBuf::from(p.trim()),
                    None => dirs::document_dir().unwrap_or_else(std::env::temp_dir).join("Puppeteer").join(format!("{stem}.gif")),
                };
                if path.extension().is_none_or(|e| !e.eq_ignore_ascii_case("gif")) {
                    path.set_extension("gif");
                }
                if let Some(d) = path.parent() {
                    let _ = std::fs::create_dir_all(d);
                }
                self.blast.gif = true;
                self.blast.turntable = c.args["turntable"].as_bool().unwrap_or(false);
                self.copilot_note(format!("Agent: an external AI agent is recording a playblast to {}", path.display()), vec![]);
                self.playblast_start(path);
                self.mcp.blast = Some((reply, Instant::now()));
            }
            other => {
                let _ = reply.send(Err(format!("unknown tool {other}")));
            }
        }
    }

    pub(super) fn mcp_settings(&mut self, ui: &mut egui::Ui) -> bool {
        ui.add_space(6.0);
        ui.strong("External AI agents (MCP)");
        let (mut on, mut port) = self.copilot_mcp_settings();
        let mut changed = ui
            .checkbox(&mut on, "Let AI agents use Puppeteer RS")
            .on_hover_text("Runs a Model Context Protocol server on this computer only (127.0.0.1) so Claude Code, Claude Desktop, Cursor or VS Code agents can animate in this window")
            .changed();
        ui.horizontal(|ui| {
            ui.label("Port");
            changed |= ui.add(egui::DragValue::new(&mut port).range(1024..=65535)).changed();
        });
        if changed {
            self.mcp.error = None;
            self.copilot_set_mcp(on, port);
        }
        if let Some(e) = &self.mcp.error {
            ui.colored_label(Color32::from_rgb(200, 40, 30), e);
        }
        if let Some(s) = &self.mcp.server {
            let url = s.url();
            ui.label(format!("Listening on {url} ({} calls)", self.mcp.calls));
            let cmd = format!("claude mcp add --transport http puppeteer {url}");
            ui.horizontal(|ui| {
                ui.monospace(egui::RichText::new(&cmd).size(10.5));
                if ui.small_button("Copy").on_hover_text("Command that adds it to Claude Code").clicked() {
                    ui.ctx().copy_text(cmd.clone());
                }
            });
            ui.weak("Other clients: add an HTTP (streamable) MCP server with that URL.");
        }
        changed
    }
}
