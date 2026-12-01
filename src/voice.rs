//! Voice direction: speech input and spoken confirmations with the speech engine built
//! into Windows (System.Speech: offline, no model download), driven through a hidden
//! helper PowerShell process. Also cleans up mis-hearings of animation words and
//! recognises transport commands (play, stop, next frame, key it) that need no model.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};

#[derive(Debug, Clone, PartialEq)]
pub enum VoiceEvent {
    Ready,
    Listening,
    Heard { text: String, confidence: f32 },
    Nothing,
    Error(String),
}

/// Helper script: one command per stdin line (ONCE = listen for one utterance, SAY <text>).
const SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
function Out($s) { [Console]::Out.WriteLine($s); [Console]::Out.Flush() }
try {
    Add-Type -AssemblyName System.Speech
    $rec = New-Object System.Speech.Recognition.SpeechRecognitionEngine
    $rec.LoadGrammar((New-Object System.Speech.Recognition.DictationGrammar))
    $rec.SetInputToDefaultAudioDevice()
    $rec.InitialSilenceTimeout = [TimeSpan]::FromSeconds(6)
    $rec.EndSilenceTimeout = [TimeSpan]::FromSeconds(0.8)
    $rec.BabbleTimeout = [TimeSpan]::FromSeconds(4)
    $tts = New-Object System.Speech.Synthesis.SpeechSynthesizer
    $tts.SetOutputToDefaultAudioDevice()
} catch { Out ('ERROR ' + $_.Exception.Message); exit 1 }
Out 'READY'
while ($null -ne ($line = [Console]::In.ReadLine())) {
    if ($line -eq 'ONCE') {
        Out 'LISTENING'
        try {
            $r = $rec.Recognize([TimeSpan]::FromSeconds(15))
            if ($r -and $r.Text) { Out ('HEARD ' + [math]::Round($r.Confidence, 2) + ' ' + $r.Text) } else { Out 'NOTHING' }
        } catch { Out ('ERROR ' + $_.Exception.Message) }
    } elseif ($line.StartsWith('SAY ')) {
        try { $tts.Speak($line.Substring(4)) } catch { }
    } elseif ($line -eq 'QUIT') { break }
}
"#;

pub struct Voice {
    child: Child,
    stdin: ChildStdin,
    pub events: Receiver<VoiceEvent>,
}

impl Drop for Voice {
    fn drop(&mut self) {
        let _ = writeln!(self.stdin, "QUIT");
        let _ = self.child.kill();
    }
}

pub fn parse_line(line: &str) -> Option<VoiceEvent> {
    let line = line.trim();
    Some(if line == "READY" {
        VoiceEvent::Ready
    } else if line == "LISTENING" {
        VoiceEvent::Listening
    } else if line == "NOTHING" {
        VoiceEvent::Nothing
    } else if let Some(rest) = line.strip_prefix("HEARD ") {
        let (conf, text) = rest.split_once(' ').unwrap_or(("0", rest));
        VoiceEvent::Heard { text: text.trim().to_string(), confidence: conf.replace(',', ".").parse().unwrap_or(0.0) }
    } else if let Some(e) = line.strip_prefix("ERROR ") {
        VoiceEvent::Error(e.to_string())
    } else {
        return None;
    })
}

impl Voice {
    /// Start the speech helper; `wake` runs whenever an event arrives.
    pub fn start(wake: impl Fn() + Send + 'static) -> Result<Voice, String> {
        use base64::Engine;
        let utf16: Vec<u8> = SCRIPT.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        let encoded = base64::engine::general_purpose::STANDARD.encode(utf16);
        let mut cmd = Command::new("powershell");
        cmd.args(["-NoProfile", "-NonInteractive", "-EncodedCommand", &encoded])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let mut child = cmd.spawn().map_err(|e| format!("couldn't start Windows speech: {e}"))?;
        let stdin = child.stdin.take().ok_or("no stdin")?;
        let stdout = child.stdout.take().ok_or("no stdout")?;
        let (tx, rx) = channel();
        std::thread::Builder::new()
            .name("voice".into())
            .spawn(move || {
                for line in BufReader::new(stdout).lines() {
                    let Ok(line) = line else { break };
                    if let Some(ev) = parse_line(&line) {
                        if tx.send(ev).is_err() {
                            break;
                        }
                        wake();
                    }
                }
                let _ = tx.send(VoiceEvent::Error("speech helper stopped".into()));
                wake();
            })
            .map_err(|e| e.to_string())?;
        Ok(Voice { child, stdin, events: rx })
    }

    pub fn listen(&mut self) {
        let _ = writeln!(self.stdin, "ONCE");
        let _ = self.stdin.flush();
    }

    pub fn say(&mut self, text: &str) {
        let t = text.replace(['\r', '\n'], " ");
        if !t.trim().is_empty() {
            let _ = writeln!(self.stdin, "SAY {}", t.trim());
            let _ = self.stdin.flush();
        }
    }
}

// ------------------------------------------------------------------ text clean-up

const FIXES: &[(&str, &str)] = &[
    ("keyframe", "key"),
    ("keyframes", "keys"),
    ("kee", "key"),
    ("write", "right"),
    ("wright", "right"),
    ("rite", "right"),
    ("pep", "Pip"),
    ("pipp", "Pip"),
    ("nee", "knee"),
    ("knees", "knees"),
    ("elbo", "elbow"),
    ("elbows", "elbows"),
    ("rist", "wrist"),
    ("hips", "hips"),
    ("shin", "shin"),
    ("thai", "thigh"),
    ("centimeters", "cm"),
    ("centimetres", "cm"),
    ("centimeter", "cm"),
    ("centimetre", "cm"),
    ("degree", "°"),
    ("degrees", "°"),
];

fn small_number(w: &str) -> Option<u32> {
    const ONES: [&str; 20] = [
        "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen",
        "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen",
    ];
    const TENS: [&str; 8] = ["twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
    if let Some(i) = ONES.iter().position(|x| *x == w) {
        return Some(i as u32);
    }
    TENS.iter().position(|x| *x == w).map(|i| (i as u32 + 2) * 10)
}

/// Spoken numbers to digits: "twenty five" -> 25, "two point five" -> 2.5, "a hundred and twenty" -> 120.
fn numbers_to_digits(words: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let w = words[i].as_str();
        let start_hundred = (w == "a" || w == "one") && words.get(i + 1).is_some_and(|n| n == "hundred");
        if small_number(w).is_none() && !start_hundred && w != "hundred" {
            out.push(words[i].clone());
            i += 1;
            continue;
        }
        let mut value: u32 = 0;
        let mut cur: u32 = 0;
        let mut j = i;
        let mut any = false;
        while j < words.len() {
            let x = words[j].as_str();
            if let Some(n) = small_number(x) {
                // "twenty five" adds; "five five" would be two numbers
                if any && cur % 10 != 0 && n < 10 || any && n >= 10 && cur % 100 != 0 {
                    break;
                }
                cur += n;
                any = true;
            } else if x == "hundred" {
                cur = cur.max(1) * 100;
                any = true;
            } else if (x == "a" && j == i) || (x == "and" && any && words.get(j + 1).is_some_and(|n| small_number(n).is_some())) {
            } else {
                break;
            }
            j += 1;
        }
        value += cur;
        let mut text = value.to_string();
        // decimals: "point five", "point two five"
        if words.get(j).is_some_and(|p| p == "point") {
            let mut digits = String::new();
            let mut k = j + 1;
            while let Some(d) = words.get(k).and_then(|w| small_number(w)).filter(|d| *d < 10) {
                digits.push(char::from_digit(d, 10).unwrap());
                k += 1;
            }
            if !digits.is_empty() {
                text = format!("{text}.{digits}");
                j = k;
            }
        }
        out.push(text);
        i = j.max(i + 1);
    }
    out
}

/// Clean up a dictated request: animation-word mis-hearings, spoken numbers and units.
pub fn fix_terms(text: &str) -> String {
    let joined = text.to_lowercase().replace("key frame", "keyframe");
    let words: Vec<String> = joined
        .split_whitespace()
        .map(|w| {
            let core = w.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'');
            match FIXES.iter().find(|(a, _)| *a == core) {
                Some((_, b)) => b.to_string(),
                None => core.to_string(),
            }
        })
        .filter(|w| !w.is_empty())
        .collect();
    let words = numbers_to_digits(&words);
    let mut out: Vec<String> = Vec::new();
    for w in &words {
        if w == "°" && !out.is_empty() {
            let last = out.pop().unwrap();
            out.push(format!("{last}°"));
        } else {
            out.push(w.clone());
        }
    }
    out.join(" ")
}

/// Spoken commands the app carries out itself, without asking a model.
#[derive(Debug, Clone, PartialEq)]
pub enum Transport {
    Play,
    Stop,
    NextFrame,
    PrevFrame,
    First,
    Last,
    Frame(f32),
    Key,
    KeyAll,
    Undo,
    Redo,
}

/// Recognise a transport command in a cleaned-up request ("go to frame 12", "key it").
pub fn transport(text: &str) -> Option<Transport> {
    let t = text.trim().trim_end_matches(['.', '!']).to_lowercase();
    let t = t.strip_prefix("please ").unwrap_or(&t).trim();
    Some(match t {
        "play" | "play it" | "play the animation" | "start playing" | "playback" => Transport::Play,
        "stop" | "pause" | "stop playing" | "stop playback" => Transport::Stop,
        "next frame" | "next" | "forward one frame" => Transport::NextFrame,
        "previous frame" | "back one frame" | "back" => Transport::PrevFrame,
        "first frame" | "go to the start" | "go to start" | "rewind" => Transport::First,
        "last frame" | "go to the end" | "go to end" => Transport::Last,
        "key" | "key it" | "key this" | "set a key" | "set key" | "key the bone" => Transport::Key,
        "key everything" | "key all" | "key the whole character" | "key the character" => Transport::KeyAll,
        "undo" | "undo that" => Transport::Undo,
        "redo" | "redo that" => Transport::Redo,
        _ => {
            let rest = t.strip_prefix("go to ").unwrap_or(t);
            let n = rest.strip_prefix("frame ")?.trim();
            Transport::Frame(n.parse().ok()?)
        }
    })
}

/// Turn a Copilot log line into something pleasant to hear.
pub fn speakable(text: &str) -> String {
    let mut s = text.replace(['"', '“', '”'], "");
    // 20x30x5 mm -> 20 by 30 by 5 millimetres
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::new();
    for (i, c) in chars.iter().enumerate() {
        if *c == 'x' && i > 0 && i + 1 < chars.len() && chars[i - 1].is_ascii_digit() && chars[i + 1].is_ascii_digit() {
            out.push_str(" by ");
        } else {
            out.push(*c);
        }
    }
    s = out.replace(" cm", " centimetres").replace("°", " degrees");
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixes_common_mishearings() {
        assert_eq!(fix_terms("Raise the write arm ninety degrees"), "raise the right arm 90°");
        assert_eq!(fix_terms("set a key frame on frame twenty four"), "set a key on frame 24");
        assert_eq!(fix_terms("bend pep left nee forty five degrees"), "bend Pip left knee 45°");
        assert_eq!(fix_terms("make Pip jump two point five times"), "make pip jump 2.5 times");
        assert_eq!(fix_terms("a hundred and twenty frames"), "120 frames");
    }

    #[test]
    fn transport_commands() {
        assert_eq!(transport("play"), Some(Transport::Play));
        assert_eq!(transport("Please stop."), Some(Transport::Stop));
        assert_eq!(transport(&fix_terms("go to frame twelve")), Some(Transport::Frame(12.0)));
        assert_eq!(transport(&fix_terms("key it")), Some(Transport::Key));
        assert_eq!(transport("next frame"), Some(Transport::NextFrame));
        assert_eq!(transport("key everything"), Some(Transport::KeyAll));
        assert_eq!(transport("make pip wave"), None);
        assert_eq!(transport("frame banana"), None);
    }

    #[test]
    fn helper_protocol_and_speech() {
        assert_eq!(parse_line("HEARD 0.87 add a cube"), Some(VoiceEvent::Heard { text: "add a cube".into(), confidence: 0.87 }));
        assert_eq!(parse_line("HEARD 0,5 hi"), Some(VoiceEvent::Heard { text: "hi".into(), confidence: 0.5 }));
        assert_eq!(parse_line("ERROR no microphone"), Some(VoiceEvent::Error("no microphone".into())));
        assert_eq!(parse_line("garbage"), None);
        assert_eq!(speakable("posed \"UpperArm.R\" 90° up 10 cm"), "posed UpperArm.R 90 degrees up 10 centimetres");
    }
}
