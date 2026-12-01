//! Voice direction UI: Talk button (push-to-talk), hands-free mode, transport commands
//! carried out directly, and spoken confirmations of what the Copilot did.

use super::*;
use crate::voice::{self, Transport, Voice, VoiceEvent};

#[derive(Default)]
pub struct VoiceState {
    voice: Option<Voice>,
    ready: bool,
    listening: bool,
    pub handsfree: bool,
    /// A spoken request is being answered: speak the result when the Copilot is done.
    awaiting: bool,
    error: Option<String>,
    pub last_heard: String,
}

impl App {
    fn voice_engine(&mut self, ctx: &egui::Context) -> Option<&mut Voice> {
        if self.voice.voice.is_none() && self.voice.error.is_none() {
            let c = ctx.clone();
            match Voice::start(move || c.request_repaint()) {
                Ok(v) => self.voice.voice = Some(v),
                Err(e) => self.voice.error = Some(e),
            }
        }
        self.voice.voice.as_mut()
    }

    fn voice_listen(&mut self, ctx: &egui::Context) {
        if let Some(v) = self.voice_engine(ctx) {
            v.listen();
            self.voice.listening = true;
        }
    }

    pub(super) fn voice_poll(&mut self, ctx: &egui::Context) {
        let events: Vec<VoiceEvent> = match &self.voice.voice {
            Some(v) => v.events.try_iter().collect(),
            None => return,
        };
        for ev in events {
            match ev {
                VoiceEvent::Ready => self.voice.ready = true,
                VoiceEvent::Listening => self.voice.listening = true,
                VoiceEvent::Heard { text, confidence } => {
                    self.voice.listening = false;
                    let fixed = voice::fix_terms(&text);
                    self.voice.last_heard = format!("\"{fixed}\" ({:.0}% sure)", confidence * 100.0);
                    let lower = fixed.to_lowercase();
                    if self.voice.handsfree && lower.trim_end_matches('.') == "stop listening" {
                        self.voice.handsfree = false;
                        self.say("Stopped listening");
                    } else if confidence < 0.3 {
                        self.say("Sorry, I didn't catch that");
                        if self.voice.handsfree {
                            self.voice_listen(ctx);
                        }
                    } else if let Some(t) = voice::transport(&fixed) {
                        let said = self.voice_transport(t);
                        if self.copilot.settings.voice_speak {
                            self.say(&said);
                        }
                        if self.voice.handsfree {
                            self.voice_listen(ctx);
                        }
                    } else if !self.copilot.busy {
                        self.voice.awaiting = true;
                        self.copilot_focus();
                        self.copilot_send(fixed);
                    }
                }
                VoiceEvent::Nothing => {
                    self.voice.listening = false;
                    if self.voice.handsfree && !self.copilot.busy {
                        self.voice_listen(ctx);
                    }
                }
                VoiceEvent::Error(e) => {
                    self.voice.listening = false;
                    self.voice.handsfree = false;
                    self.voice.error = Some(if e.contains("audio device") || e.contains("input device") {
                        "No microphone found: plug one in or check Windows' microphone privacy setting.".into()
                    } else {
                        format!("Voice: {e}")
                    });
                    self.voice.voice = None;
                }
            }
        }
        // the spoken request has been answered: say what happened, then keep listening if hands-free
        if self.voice.awaiting && !self.copilot.busy {
            self.voice.awaiting = false;
            if self.copilot.settings.voice_speak {
                let answer = self.copilot_last_answer();
                let mut lines = answer.lines().map(|l| l.trim_start_matches("- ").trim()).filter(|l| !l.is_empty());
                let head = lines.next().unwrap_or("Done").to_string();
                let detail: Vec<String> = lines.take(2).map(voice::speakable).collect();
                let mut speech = voice::speakable(&head);
                if !detail.is_empty() {
                    speech = format!("{speech}. {}", detail.join(". "));
                }
                self.say(&speech);
            }
            if self.voice.handsfree {
                self.voice_listen(ctx);
            }
        }
    }

    /// Carry out a spoken transport command; returns what to say back.
    fn voice_transport(&mut self, t: Transport) -> String {
        let (start, end) = (self.scene.start as f32, self.scene.end as f32);
        match t {
            Transport::Play => {
                self.playing = true;
                return "Playing".into();
            }
            Transport::Stop => {
                self.playing = false;
                self.set_frame(self.frame.round());
                return "Stopped".into();
            }
            Transport::NextFrame => self.set_frame(self.frame.round() + 1.0),
            Transport::PrevFrame => self.set_frame(self.frame.round() - 1.0),
            Transport::First => self.set_frame(start),
            Transport::Last => self.set_frame(end),
            Transport::Frame(f) => self.set_frame(f),
            Transport::Key | Transport::KeyAll => {
                self.key_selected(t == Transport::KeyAll);
                return self.status.clone();
            }
            Transport::Undo => {
                self.undo();
                return "Undone".into();
            }
            Transport::Redo => {
                self.redo();
                return "Redone".into();
            }
        }
        self.playing = false;
        format!("Frame {}", self.frame.round())
    }

    fn say(&mut self, text: &str) {
        if let Some(v) = self.voice.voice.as_mut() {
            v.say(text);
        }
    }

    /// Talk button and hands-free toggle next to Send.
    pub(super) fn voice_buttons(&mut self, ui: &mut egui::Ui) {
        let busy = self.copilot.busy;
        let label = if self.voice.listening { "Listening…" } else { "Talk" };
        let r = ui
            .add_enabled(!busy && !self.voice.listening, egui::Button::new(label))
            .on_hover_text("Speak a request (Windows speech, works offline). Say e.g. \"raise the right arm\", \"key it\", \"go to frame 12\" or \"play\".");
        if r.clicked() {
            self.voice.error = None;
            let ctx = ui.ctx().clone();
            self.voice_listen(&ctx);
        }
        if ui
            .selectable_label(self.voice.handsfree, "Hands-free")
            .on_hover_text("Keep listening after each answer; say \"stop listening\" to end")
            .clicked()
        {
            self.voice.handsfree = !self.voice.handsfree;
            if self.voice.handsfree && !self.voice.listening && !busy {
                self.voice.error = None;
                let ctx = ui.ctx().clone();
                self.voice_listen(&ctx);
            }
        }
    }

    /// Status line under the input (what was heard, or a problem).
    pub(super) fn voice_status(&mut self, ui: &mut egui::Ui) {
        if let Some(e) = &self.voice.error {
            ui.colored_label(Color32::from_rgb(200, 40, 30), e);
        } else if self.voice.listening {
            ui.weak("Listening… speak now");
        } else if !self.voice.last_heard.is_empty() {
            ui.weak(format!("Heard {}", self.voice.last_heard));
        }
    }

    pub(super) fn voice_settings(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        ui.strong("Voice");
        if ui
            .checkbox(&mut self.copilot.settings.voice_speak, "Speak confirmations")
            .on_hover_text("After a spoken request, say what changed (\"Pip waves with his right hand\")")
            .changed()
        {
            self.copilot.save_settings();
        }
        ui.weak("Uses the speech recognizer built into Windows (offline, English). Train it in Windows Speech Recognition for better accuracy.");
    }
}
