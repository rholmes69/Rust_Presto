//! Background worker that talks to language models: local Ollama, or cloud models
//! through OpenRouter. Replies are streamed and parsed incrementally so the app can
//! apply each command the moment it has been generated.

use crate::copilot::{self, Command, StreamParser};
use crate::openrouter as orr;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

/// Builder models, best first (good JSON / spatial reasoning at workstation sizes).
pub const PREFERRED_MODELS: &[&str] = &[
    "qwen3:8b", "qwen3:14b", "qwen3", "qwen2.5:7b", "qwen2.5", "qwen3:4b", "llama3.1:8b", "llama3.1",
    "mistral-nemo", "gemma3", "llama3.2", "phi4", "mistral",
];
pub const RECOMMENDED_MODEL: &str = "qwen3:8b";
/// Vision models, best first.
pub const VISION_MODELS: &[&str] = &["qwen2.5vl", "qwen3-vl", "gemma3", "llama3.2-vision", "minicpm-v", "llava-llama3", "llava", "moondream"];
pub const RECOMMENDED_VISION: &str = "qwen2.5vl:7b";
/// Give up only if the server sends nothing at all for this long.
const STALL_SECS: u64 = 300;

#[derive(Clone, Debug, PartialEq)]
pub struct ChatMsg {
    pub role: String,
    pub content: String,
}

#[derive(Clone, Debug)]
pub struct LocalModel {
    pub name: String,
    pub vision: bool,
    /// Can't build (e.g. decision-only or embedding models).
    pub builder: bool,
    pub params: String,
}

pub struct ChatReq {
    pub model: String,
    pub vision_model: Option<String>,
    pub history: Vec<ChatMsg>,
    pub scene: String,
    pub prompt: String,
    /// Base64 PNG pictures to read first with the vision model.
    pub images: Vec<String>,
    /// Smaller local model to retry with if `model` doesn't fit in memory.
    pub fallback: Option<String>,
}

pub enum Request {
    ListLocal,
    ListRemote,
    CheckKey,
    Chat(ChatReq),
    PosePlan(PoseReq),
}

/// Reference pictures -> a pose table for one character.
pub struct PoseReq {
    pub vision_model: String,
    pub planner_model: String,
    /// (what the picture is, e.g. "frame 12, front view", base64 PNG)
    pub pictures: Vec<(String, String)>,
    /// The character's bone names.
    pub bones: Vec<String>,
    pub note: String,
}

#[derive(Debug)]
pub enum Event {
    LocalModels(Result<Vec<LocalModel>, String>),
    RemoteModels(Result<Vec<orr::ModelInfo>, String>),
    KeyStatus(Result<String, String>),
    /// Progress note shown in the chat ("Reading the picture with ...").
    Status(String),
    Described { model: String, text: String, secs: f32 },
    /// Reply text so far plus commands completed since the last delta.
    Delta { reply: String, commands: Vec<Command> },
    /// End of the answer; `commands` are any not already sent in a delta.
    /// `model` is the one that actually answered (may be the fallback).
    Done { model: String, reply: String, commands: Vec<Command>, secs: f32 },
    Error(String),
    /// OpenRouter tokens and cost of the request that just finished.
    Usage(orr::Usage),
    PoseStatus(String),
    /// (what the vision model saw, the pose table, seconds)
    PosePlanned(Result<(String, Vec<crate::refpose::PoseRow>, f32), String>),
}

pub struct Client {
    tx: Sender<Request>,
    pub rx: Receiver<Event>,
    pub cancel: Arc<AtomicBool>,
    pub host: Arc<RwLock<String>>,
}

impl Client {
    pub fn new(host: String, repaint: impl Fn() + Send + 'static) -> Self {
        let (tx, req_rx) = channel::<Request>();
        let (ev_tx, rx) = channel::<Event>();
        let cancel = Arc::new(AtomicBool::new(false));
        let host = Arc::new(RwLock::new(host));
        let (cancel2, host2) = (cancel.clone(), host.clone());
        std::thread::Builder::new()
            .name("copilot-llm".into())
            .spawn(move || {
                let agent: ureq::Agent = ureq::Agent::config_builder()
                    .timeout_connect(Some(Duration::from_secs(4)))
                    .timeout_per_read(Some(Duration::from_secs(STALL_SECS)))
                    .http_status_as_error(false)
                    .build()
                    .into();
                for req in req_rx {
                    let host = host2.read().map(|h| h.trim_end_matches('/').to_string()).unwrap_or_default();
                    let ev = match req {
                        Request::ListLocal => Event::LocalModels(list_local(&agent, &host)),
                        Request::ListRemote => Event::RemoteModels(orr::list_models(&agent)),
                        Request::CheckKey => Event::KeyStatus(orr::check_key(&agent)),
                        Request::Chat(r) => {
                            cancel2.store(false, Ordering::Relaxed);
                            run_chat(&agent, &host, r, &ev_tx, &repaint, &cancel2)
                        }
                        Request::PosePlan(r) => Event::PosePlanned(run_pose_plan(&agent, &host, r, &ev_tx, &repaint)),
                    };
                    let usage = orr::take_usage();
                    if !usage.is_empty() {
                        let _ = ev_tx.send(Event::Usage(usage));
                    }
                    let _ = ev_tx.send(ev);
                    repaint();
                }
            })
            .expect("spawn copilot thread");
        Self { tx, rx, cancel, host }
    }

    pub fn send(&self, r: Request) {
        let _ = self.tx.send(r);
    }

    pub fn set_host(&self, h: &str) {
        if let Ok(mut g) = self.host.write() {
            *g = h.trim().to_string();
        }
    }
}

fn is_memory_error(e: &str) -> bool {
    let l = e.to_lowercase();
    l.contains("failed to allocate")
        || l.contains("unable to allocate")
        || l.contains("out of memory")
        || l.contains("process has terminated")
        || l.contains("forcibly closed")
        || l.contains("connection reset")
}

fn friendly_error(e: &str, model: &str) -> String {
    let l = e.to_lowercase();
    if is_memory_error(e) {
        format!("Ollama couldn't run {model}; the computer probably doesn't have enough free memory for it. Close some programs or pick a smaller model such as qwen3:4b in Copilot settings. ({e})")
    } else if l.contains("timeout") || l.contains("timed out") {
        format!("Ollama stopped responding while running {model}. The model may not fit in GPU memory; try a smaller one such as qwen3:4b. ({e})")
    } else if l.contains("connect") || l.contains("refused") {
        format!("Can't reach Ollama. Start the Ollama app or run `ollama serve`. ({e})")
    } else if l.contains("not found") {
        format!("Ollama doesn't have {model}. Install it with `ollama pull {model}`. ({e})")
    } else {
        e.to_string()
    }
}

fn list_local(agent: &ureq::Agent, host: &str) -> Result<Vec<LocalModel>, String> {
    let mut resp = agent
        .get(&format!("{host}/api/tags"))
        .call()
        .map_err(|e| format!("Ollama not reachable at {host} ({e}). Is Ollama running?"))?;
    let v: Value = resp.body_mut().read_json().map_err(|e| e.to_string())?;
    Ok(v["models"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|m| {
                    let name = m["name"].as_str()?.to_string();
                    let caps: Vec<&str> = m["capabilities"].as_array().map(|c| c.iter().filter_map(|x| x.as_str()).collect()).unwrap_or_default();
                    let vision = caps.contains(&"vision") || VISION_MODELS.iter().any(|v| name.starts_with(v) && *v != "gemma3");
                    let builder = if caps.is_empty() {
                        !name.contains("embed")
                    } else {
                        caps.contains(&"completion")
                    };
                    Some(LocalModel { name, vision, builder, params: m["details"]["parameter_size"].as_str().unwrap_or("").to_string() })
                })
                .collect()
        })
        .unwrap_or_default())
}

/// Best installed builder model.
pub fn pick_builder(models: &[LocalModel]) -> Option<String> {
    let usable: Vec<&LocalModel> = models.iter().filter(|m| m.builder).collect();
    for pref in PREFERRED_MODELS {
        if let Some(m) = usable.iter().find(|m| m.name == *pref || m.name.starts_with(&format!("{pref}:")) || (pref.contains(':') && m.name.starts_with(pref))) {
            return Some(m.name.clone());
        }
    }
    usable.iter().find(|m| !m.vision).or(usable.first()).map(|m| m.name.clone())
}

/// Billions of parameters from Ollama's "8.2B" style label.
fn param_billions(m: &LocalModel) -> Option<f32> {
    let p = m.params.trim().to_uppercase();
    if let Some(b) = p.strip_suffix('B') {
        b.parse().ok()
    } else {
        p.strip_suffix('M').and_then(|x| x.parse::<f32>().ok()).map(|x| x / 1000.0)
    }
}

/// The best installed builder that is clearly smaller than `model` (low-memory retry).
pub fn pick_smaller(models: &[LocalModel], model: &str) -> Option<String> {
    let cur = models.iter().find(|m| m.name == model).and_then(param_billions)?;
    let smaller: Vec<LocalModel> = models
        .iter()
        .filter(|m| param_billions(m).is_some_and(|b| b < cur * 0.8))
        .cloned()
        .collect();
    pick_builder(&smaller)
}

/// The biggest installed builder up to ~4.5B parameters (the automatic quick-edit model).
pub fn pick_quick(models: &[LocalModel]) -> Option<String> {
    models
        .iter()
        .filter(|m| m.builder && !m.vision)
        .filter_map(|m| param_billions(m).filter(|b| *b <= 4.5).map(|b| (b, m)))
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, m)| m.name.clone())
}

/// Best installed vision model.
pub fn pick_vision(models: &[LocalModel]) -> Option<String> {
    for pref in VISION_MODELS {
        if let Some(m) = models.iter().find(|m| m.vision && (m.name == *pref || m.name.starts_with(&format!("{pref}:")))) {
            return Some(m.name.clone());
        }
    }
    models.iter().find(|m| m.vision).map(|m| m.name.clone())
}

const DESCRIBE_PROMPT: &str = "You are helping an animator pose or build a cartoon character. Describe what the picture shows for posing: which way the body faces, the angle of the head, each upper arm, forearm, thigh and shin (e.g. 'right upper arm raised about 60 degrees to the side, elbow bent 90 degrees forward'), and anything about proportions or colours. Be concrete and brief; no introduction.";

fn strip_think(s: &str) -> String {
    match s.find("</think>") {
        Some(i) => s[i + 8..].trim().to_string(),
        None => s.trim().to_string(),
    }
}

fn describe(agent: &ureq::Agent, host: &str, model: &str, images: &[String], request: &str) -> Result<String, String> {
    let mut prompt = DESCRIBE_PROMPT.to_string();
    if images.len() > 1 {
        prompt += &format!(" There are {} pictures: they show the SAME object from different views (e.g. front, side, top); combine them into one consistent description.", images.len());
    }
    if !request.trim().is_empty() {
        prompt += &format!("\nThe user wants: {request}");
    }
    let text = if orr::is_remote(model) {
        orr::complete(agent, model, &[orr::image_message(&prompt, images)], &orr::Opts { temperature: 0.2, json: false })?
    } else {
        let body = json!({
            "model": model,
            "messages": [{"role": "user", "content": prompt, "images": images}],
            "stream": false,
            "keep_alive": "30m",
            "options": {"temperature": 0.2, "num_ctx": 8192}
        });
        let mut resp = agent.post(&format!("{host}/api/chat")).send_json(&body).map_err(|e| friendly_error(&e.to_string(), model))?;
        let v: Value = resp.body_mut().read_json().map_err(|e| format!("bad response from {model}: {e}"))?;
        if let Some(e) = v["error"].as_str() {
            return Err(friendly_error(e, model));
        }
        v["message"]["content"].as_str().unwrap_or("").to_string()
    };
    let text = strip_think(&text);
    if text.is_empty() {
        return Err(format!("{model} returned an empty description"));
    }
    Ok(text)
}

fn run_pose_plan(
    agent: &ureq::Agent,
    host: &str,
    r: PoseReq,
    tx: &Sender<Event>,
    repaint: &dyn Fn(),
) -> Result<(String, Vec<crate::refpose::PoseRow>, f32), String> {
    let t0 = Instant::now();
    let status = |s: String| {
        let _ = tx.send(Event::PoseStatus(s));
        repaint();
    };
    let mut ask = String::new();
    for (i, (what, _)) in r.pictures.iter().enumerate() {
        ask += &format!("Picture {} is {what}. ", i + 1);
    }
    ask += "For EACH picture describe the angles of the head, spine, each upper arm, elbow, thigh and knee.";
    if !r.note.trim().is_empty() {
        ask += &format!(" Notes from the animator: {}", r.note.trim());
    }
    let images: Vec<String> = r.pictures.iter().map(|p| p.1.clone()).collect();
    status(format!("Reading {} picture(s) with {}…", images.len(), display_model(&r.vision_model)));
    let description = describe(agent, host, &r.vision_model, &images, &ask)?;
    status(format!("Planning poses with {}…", display_model(&r.planner_model)));
    let system = crate::refpose::plan_prompt(&r.bones);
    let user = format!("{ask}\n\nWhat the pictures show:\n{description}");
    let text = if orr::is_remote(&r.planner_model) {
        orr::complete(
            agent,
            &r.planner_model,
            &[json!({"role": "system", "content": system}), json!({"role": "user", "content": user})],
            &orr::Opts { temperature: 0.2, json: true },
        )?
    } else {
        let body = json!({
            "model": r.planner_model,
            "messages": [{"role": "system", "content": system}, {"role": "user", "content": user}],
            "stream": false,
            "think": false,
            "format": crate::refpose::plan_schema(),
            "keep_alive": "30m",
            "options": {"temperature": 0.2, "num_ctx": 8192}
        });
        let mut resp = agent.post(&format!("{host}/api/chat")).send_json(&body).map_err(|e| friendly_error(&e.to_string(), &r.planner_model))?;
        let v: Value = resp.body_mut().read_json().map_err(|e| format!("bad response from {}: {e}", r.planner_model))?;
        if let Some(e) = v["error"].as_str() {
            return Err(friendly_error(e, &r.planner_model));
        }
        v["message"]["content"].as_str().unwrap_or("").to_string()
    };
    let rows = crate::refpose::parse_rows(&text)?;
    Ok((description, rows, t0.elapsed().as_secs_f32()))
}

fn run_chat(agent: &ureq::Agent, host: &str, r: ChatReq, tx: &Sender<Event>, repaint: &dyn Fn(), cancel: &AtomicBool) -> Event {
    let t0 = Instant::now();
    let mut prompt = r.prompt.clone();
    if !r.images.is_empty() {
        let Some(vm) = r.vision_model.clone() else {
            return Event::Error(format!(
                "Reading pictures needs a vision model. Install one with `ollama pull {RECOMMENDED_VISION}`, or pick a cloud model with 👁 in Copilot settings."
            ));
        };
        let _ = tx.send(Event::Status(format!("Reading {} with {vm}…", if r.images.len() == 1 { "the picture".to_string() } else { format!("{} pictures", r.images.len()) })));
        repaint();
        match describe(agent, host, &vm, &r.images, &r.prompt) {
            Ok(text) => {
                let _ = tx.send(Event::Described { model: vm, text: text.clone(), secs: t0.elapsed().as_secs_f32() });
                repaint();
                let ask = if r.prompt.trim().is_empty() { "Pose the character like the picture." } else { r.prompt.as_str() };
                prompt = format!("{ask}\n\nA vision model described the attached picture(s) as follows. Use it:\n{text}");
            }
            Err(e) => return Event::Error(e),
        }
        if cancel.load(Ordering::Relaxed) {
            return Event::Error("cancelled".into());
        }
    }
    let mut model = r.model.clone();
    let mut fallback = r.fallback.clone().filter(|f| *f != model && !orr::is_remote(&model));
    loop {
        let _ = tx.send(Event::Status(format!("Thinking with {}…", display_model(&model))));
        repaint();
        let mut streamed = false;
        match chat(agent, host, &model, &r.history, &r.scene, &prompt, tx, repaint, cancel, &mut streamed) {
            Ok((reply, commands)) => return Event::Done { model, reply, commands, secs: t0.elapsed().as_secs_f32() },
            Err(e) if orr::is_remote(&model) || e == "cancelled" => return Event::Error(e),
            // the model didn't fit in memory before producing anything: try the smaller one
            Err(e) if is_memory_error(&e) && !streamed && fallback.is_some() => {
                let next = fallback.take().unwrap_or_default();
                let _ = tx.send(Event::Status(format!("Not enough memory for {model}; switching to {next}…")));
                repaint();
                model = next;
            }
            Err(e) => return Event::Error(friendly_error(&e, &model)),
        }
    }
}

pub fn display_model(m: &str) -> String {
    if orr::is_remote(m) {
        format!("☁ {}", orr::model_id(m))
    } else {
        m.to_string()
    }
}

fn build_messages(history: &[ChatMsg], scene: &str, prompt: &str, remote: bool) -> Vec<Value> {
    let mut sys = copilot::system_prompt(scene);
    if remote {
        sys += &format!(
            "\n\nAnswer with ONE JSON object only, no prose around it. Each command follows this JSON schema: {}",
            copilot::command_schema()["properties"]["commands"]["items"]
        );
    }
    let mut messages = vec![
        json!({"role": "system", "content": sys}),
        json!({"role": "user", "content": copilot::EXAMPLE_REQUEST}),
        json!({"role": "assistant", "content": copilot::EXAMPLE_ANSWER}),
        json!({"role": "user", "content": copilot::EXAMPLE2_REQUEST}),
        json!({"role": "assistant", "content": copilot::EXAMPLE2_ANSWER}),
    ];
    // newest turns first, within a character budget (keeps prompts fast on local GPUs)
    let mut budget = 6000usize;
    let mut recent = vec![];
    for m in history.iter().rev().take(8) {
        let c: String = m.content.chars().take(1500).collect();
        if c.len() > budget {
            break;
        }
        budget -= c.len();
        recent.push(json!({"role": m.role, "content": c}));
    }
    messages.extend(recent.into_iter().rev());
    messages.push(json!({"role": "user", "content": prompt}));
    messages
}

/// Stream a builder answer, sending deltas as commands complete.
#[allow(clippy::too_many_arguments)]
fn chat(
    agent: &ureq::Agent,
    host: &str,
    model: &str,
    history: &[ChatMsg],
    scene: &str,
    prompt: &str,
    tx: &Sender<Event>,
    repaint: &dyn Fn(),
    cancel: &AtomicBool,
    streamed: &mut bool,
) -> Result<(String, Vec<Command>), String> {
    let remote = orr::is_remote(model);
    let messages = build_messages(history, scene, prompt, remote);
    let mut parser = StreamParser::default();
    let mut sent = 0usize;
    let mut last_reply_len = 0usize;
    let mut on_chunk = |chunk: &str| {
        *streamed = true;
        let new_cmds = parser.push(chunk);
        let reply = parser.reply_so_far();
        if !new_cmds.is_empty() || reply.len() != last_reply_len {
            last_reply_len = reply.len();
            sent += new_cmds.len();
            let _ = tx.send(Event::Delta { reply, commands: new_cmds });
            repaint();
        }
    };

    let raw = if remote {
        let o = orr::Opts { temperature: 0.15, json: true };
        orr::stream(agent, model, &messages, &o, cancel, &mut on_chunk)?
    } else {
        stream_ollama(agent, host, model, &messages, cancel, &mut on_chunk)?
    };
    match copilot::parse_ai_content(&raw) {
        Ok((reply, cmds)) => Ok((reply, cmds.into_iter().skip(sent).collect())),
        Err(_) if sent > 0 => Ok((parser.reply_so_far(), vec![])),
        // a model that answered in plain words: show them
        Err(_) if !raw.trim().is_empty() && !raw.contains('{') => Ok((strip_think(&raw), vec![])),
        Err(e) => Err(e),
    }
}

fn stream_ollama(
    agent: &ureq::Agent,
    host: &str,
    model: &str,
    messages: &[Value],
    cancel: &AtomicBool,
    on_chunk: &mut dyn FnMut(&str),
) -> Result<String, String> {
    use std::io::BufRead;
    let mut body = json!({
        "model": model,
        "messages": messages,
        "stream": true,
        "format": copilot::command_schema(),
        "think": false,
        "keep_alive": "30m",
        "options": {"temperature": 0.15, "num_ctx": 8192}
    });
    for attempt in 0..2 {
        let resp = agent.post(&format!("{host}/api/chat")).send_json(&body).map_err(|e| format!("Ollama request failed: {e}"))?;
        let status = resp.status();
        if !status.is_success() {
            let mut resp = resp;
            let v: Value = resp.body_mut().read_json().unwrap_or_default();
            let err = v["error"].as_str().unwrap_or("unknown error").to_string();
            // older Ollama versions (and some models) reject the "think" flag
            if attempt == 0 && err.contains("think") {
                body.as_object_mut().unwrap().remove("think");
                continue;
            }
            return Err(format!("Ollama error ({status}): {err}"));
        }
        let reader = std::io::BufReader::new(resp.into_body().into_with_config().limit(64 * 1024 * 1024).reader());
        let mut all = String::new();
        for line in reader.lines() {
            if cancel.load(Ordering::Relaxed) {
                return Err("cancelled".into());
            }
            let line = line.map_err(|e| e.to_string())?;
            if line.trim().is_empty() {
                continue;
            }
            let v: Value = serde_json::from_str(&line).map_err(|e| format!("bad stream line: {e}"))?;
            if let Some(e) = v["error"].as_str() {
                return Err(format!("Ollama error: {e}"));
            }
            let chunk = v["message"]["content"].as_str().unwrap_or("");
            if !chunk.is_empty() {
                all.push_str(chunk);
                on_chunk(chunk);
            }
            if v["done"].as_bool() == Some(true) {
                break;
            }
        }
        return Ok(all);
    }
    Err("Ollama request failed".into())
}

/// Downscale (max 1024 px) and re-encode a picture for a vision model; returns base64 PNG.
pub fn prepare_image(bytes: &[u8]) -> Result<(String, image::RgbaImage), String> {
    use base64::Engine;
    let img = image::load_from_memory(bytes).map_err(|e| format!("can't read the picture: {e}"))?;
    let (w, h) = (img.width(), img.height());
    let s = (1024.0 / w.max(h) as f32).min(1.0);
    let img = if s < 1.0 {
        img.resize(((w as f32 * s) as u32).max(1), ((h as f32 * s) as u32).max(1), image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let rgba = img.to_rgba8();
    let mut png = Vec::new();
    rgba.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok((base64::engine::general_purpose::STANDARD.encode(png), rgba))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(name: &str, params: &str, builder: bool, vision: bool) -> LocalModel {
        LocalModel { name: name.into(), params: params.into(), builder, vision }
    }

    /// Live run on a real model (local is free; OpenRouter costs a little):
    /// `PR_TEST_MODEL=qwen3:4b PR_TEST_PROMPT="..." cargo test live_copilot -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_copilot_animates() {
        let model = std::env::var("PR_TEST_MODEL").expect("PR_TEST_MODEL");
        let prompt = std::env::var("PR_TEST_PROMPT").unwrap_or_else(|_| "Make Pip wave hello with his right hand for 2 seconds".into());
        orr::set_key(&crate::settings::Settings::load().openrouter_key);
        let agent: ureq::Agent = ureq::Agent::config_builder().timeout_per_read(Some(Duration::from_secs(STALL_SECS))).http_status_as_error(false).build().into();
        let mut scene = crate::rig::Scene::default();
        scene.characters.push(crate::templates::pip());
        let (tx, rx) = channel();
        let req = ChatReq {
            model: model.clone(),
            vision_model: None,
            history: vec![],
            scene: copilot::describe_scene(&scene, 1.0, None),
            prompt,
            images: vec![],
            fallback: None,
        };
        let t = Instant::now();
        let ev = run_chat(&agent, "http://127.0.0.1:11434", req, &tx, &|| {}, &AtomicBool::new(false));
        let mut cmds: Vec<Command> = rx.try_iter().filter_map(|e| if let Event::Delta { commands, .. } = e { Some(commands) } else { None }).flatten().collect();
        let Event::Done { reply, commands, .. } = ev else { panic!("{ev:?}") };
        cmds.extend(commands);
        println!("{model} in {:.1}s: {reply}", t.elapsed().as_secs_f32());
        let mut ctx = copilot::Ctx { frame: 1.0, ..Default::default() };
        let mut ok = 0;
        for c in &cmds {
            match copilot::apply(&mut scene, &mut ctx, c) {
                Ok((l, _)) => {
                    ok += 1;
                    println!("  + {l}");
                }
                Err(e) => println!("  ! {}: {e}
    {}", c.action, serde_json::to_string(c).unwrap_or_default()),
            }
        }
        let keys: usize = scene.characters[0].bones.iter().flat_map(|b| b.curves.iter()).map(|c| c.keys.len()).sum();
        println!("{ok}/{} commands ok, {keys} keys, range {}-{}", cmds.len(), scene.start, scene.end);
        if let Ok(p) = std::env::var("PR_TEST_SAVE") {
            crate::io::save(std::path::Path::new(&p), &scene).unwrap();
        }
        assert!(keys >= 2, "the answer should create keys");
    }

    #[test]
    fn picks_models() {
        let models = vec![m("tev1", "4.3B", false, false), m("qwen3:4b", "4.0B", true, false), m("qwen3:8b", "8.2B", true, false), m("qwen2.5vl:7b", "7B", true, true)];
        assert_eq!(pick_builder(&models).as_deref(), Some("qwen3:8b"));
        assert_eq!(pick_smaller(&models, "qwen3:8b").as_deref(), Some("qwen3:4b"));
        assert_eq!(pick_vision(&models).as_deref(), Some("qwen2.5vl:7b"));
        assert!(pick_builder(&models[..1]).is_none(), "decision-only models can't build");
        assert_eq!(pick_quick(&models).as_deref(), Some("qwen3:4b"));
        assert!(is_memory_error("model failed to allocate buffer") && friendly_error("connection refused", "x").contains("Ollama"));
    }

    #[test]
    fn messages_include_scene_and_example() {
        let msgs = build_messages(&[ChatMsg { role: "user".into(), content: "hi".into() }], "SCENE-TEXT", "wave", true);
        assert!(msgs[0]["content"].as_str().unwrap().contains("SCENE-TEXT"));
        assert!(msgs[0]["content"].as_str().unwrap().contains("JSON schema"));
        assert_eq!(msgs.last().unwrap()["content"], "wave");
        assert_eq!(msgs.len(), 7);
    }

    #[test]
    fn image_is_downscaled_png() {
        let img = image::RgbaImage::new(2000, 1000);
        let mut bytes = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png).unwrap();
        let (b64, rgba) = prepare_image(&bytes).unwrap();
        assert_eq!((rgba.width(), rgba.height()), (1024, 512));
        assert!(!b64.is_empty());
    }
}
