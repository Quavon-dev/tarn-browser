// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Read-aloud with the voices installed for Speech Dispatcher, through its `spd-say`.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

const PROGRAM: &str = "spd-say";
/// `spd-say` reads its pipe in lines of at most 16 KiB, and each line has to be a whole SSML document.
const LINE: usize = 8 * 1024;

/// The middle of the 0 to 1 range `speak` takes, as on macOS; Speech Dispatcher speaks it at normal speed.
pub const DEFAULT_RATE: f32 = 0.5;

/// Stops speaking when dropped.
#[derive(Default)]
pub struct Speech(Mutex<Voice>);

#[derive(Default)]
struct Voice {
    child: Option<Child>,
    text: String,
    speed: f32,
    /// The offset into `text` of the last word spoken, written by the thread that listens to `child`.
    heard: Arc<AtomicUsize>,
    paused: bool,
}

fn find(path: Option<&std::ffi::OsStr>) -> Option<PathBuf> {
    std::env::split_paths(path?).map(|dir| dir.join(PROGRAM)).find(|p| Path::new(p).is_file())
}

pub fn available() -> bool {
    find(std::env::var_os("PATH").as_deref()).is_some()
}

fn rate(speed: f32) -> i32 {
    (((speed - 1.) * 100.).round() as i32).clamp(-100, 100)
}

fn escape(word: &str) -> String {
    word.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// The text from `from` on as SSML documents, one per line, with a mark named after each word's offset.
fn ssml(text: &str, from: usize) -> String {
    let mut out = String::new();
    let mut line = String::new();
    let close = |line: &mut String, out: &mut String| {
        if !line.is_empty() {
            out.push_str("<speak>");
            out.push_str(line);
            out.push_str("</speak>\n");
            line.clear();
        }
    };
    let mut at = from;
    for piece in text[from..].split_inclusive(char::is_whitespace) {
        let word = piece.trim_end();
        if !word.is_empty() {
            if line.len() > LINE {
                close(&mut line, &mut out);
            }
            line.push_str(&format!("<mark name=\"{at}\"/>{} ", escape(word)));
        }
        if piece.ends_with('\n') {
            close(&mut line, &mut out);
        }
        at += piece.len();
    }
    close(&mut line, &mut out);
    out
}

fn mark(line: &str) -> Option<usize> {
    line.trim_end().strip_prefix("reached mark '")?.strip_suffix('\'')?.parse().ok()
}

impl Voice {
    fn start(&mut self, from: usize) -> bool {
        self.stop();
        let from = if self.text.is_char_boundary(from) { from } else { 0 };
        self.heard = Arc::new(AtomicUsize::new(from));
        let Some(program) = find(std::env::var_os("PATH").as_deref()) else { return false };
        let spawned = Command::new(program)
            .args(["--wait", "--pipe-mode", "--ssml", "--rate", &rate(self.speed).to_string()])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn();
        let Ok(mut child) = spawned else { return false };
        let lines = ssml(&self.text, from);
        if let Some(mut stdin) = child.stdin.take() {
            std::thread::spawn(move || drop(stdin.write_all(lines.as_bytes())));
        }
        if let Some(stderr) = child.stderr.take() {
            let heard = self.heard.clone();
            std::thread::spawn(move || {
                BufReader::new(stderr).lines().map_while(Result::ok).filter_map(|l| mark(&l)).for_each(|at| heard.store(at, Ordering::Release));
            });
        }
        self.child = Some(child);
        true
    }

    fn stop(&mut self) {
        self.paused = false;
        let Some(mut child) = self.child.take() else { return };
        child.kill().ok();
        std::thread::spawn(move || child.wait());
    }
}

impl Speech {
    /// `None` when `spd-say` is not installed.
    pub fn new() -> Option<Self> {
        available().then(Self::default)
    }

    fn voice(&self) -> MutexGuard<'_, Voice> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Speaks `text` in place of what is playing. `rate` runs from 0 to 1; the voice is the one
    /// the user chose for the system, whatever the language.
    pub fn speak(&self, text: &str, rate: f32, _language: Option<&str>) {
        self.speak_from(text, 0, rate / DEFAULT_RATE);
    }

    /// Speaks `text` from byte offset `from`, which a pause took from `heard`, at `speed` times the
    /// normal speed; whether it could start.
    pub fn speak_from(&self, text: &str, from: usize, speed: f32) -> bool {
        let mut voice = self.voice();
        (voice.text, voice.speed) = (text.to_owned(), speed);
        voice.start(from)
    }

    /// The offset into the text of the last word spoken, where reading resumes after a pause.
    pub fn heard(&self) -> usize {
        self.voice().heard.load(Ordering::Acquire)
    }

    /// True while an utterance is playing or paused.
    pub fn is_speaking(&self) -> bool {
        let mut voice = self.voice();
        voice.paused || voice.child.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None)))
    }

    /// Never: `new` already says whether the system can speak.
    pub fn failed(&self) -> bool {
        false
    }

    pub fn pause(&self) {
        if self.is_speaking() {
            let mut voice = self.voice();
            voice.stop();
            voice.paused = true;
        }
    }

    /// Goes on with the word it paused at.
    pub fn resume(&self) {
        let mut voice = self.voice();
        if voice.paused {
            let from = voice.heard.load(Ordering::Acquire);
            voice.start(from);
        }
    }

    pub fn stop(&self) {
        self.voice().stop();
    }
}

impl Drop for Speech {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speeds_map_to_speech_dispatcher_rates_and_the_program_is_found_on_path() {
        assert_eq!([1., 1.25, 1.5, 2., 0.75].map(rate), [0, 25, 50, 100, -25]);
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(find(Some(dir.path().as_os_str())), None);
        std::fs::write(dir.path().join(PROGRAM), b"").unwrap();
        assert_eq!(find(Some(dir.path().as_os_str())), Some(dir.path().join(PROGRAM)));
        assert_eq!(find(None), None);
    }

    #[test]
    fn text_becomes_one_ssml_line_per_paragraph_with_a_mark_at_each_word() {
        let text = "Title\n\nFish & <chips>\nnext";
        assert_eq!(
            ssml(text, 0),
            "<speak><mark name=\"0\"/>Title </speak>\n<speak><mark name=\"7\"/>Fish <mark name=\"12\"/>&amp; <mark name=\"14\"/>&lt;chips&gt; </speak>\n<speak><mark name=\"22\"/>next </speak>\n"
        );
        assert_eq!(&text[12..13], "&");
        assert_eq!(ssml(text, 22), "<speak><mark name=\"22\"/>next </speak>\n");
        let long = "word ".repeat(4000);
        assert!(ssml(&long, 0).lines().count() > 1 && ssml(&long, 0).lines().all(|l| l.len() < 16 * 1024 && l.ends_with("</speak>")));
        assert_eq!(mark("reached mark '42'\n"), Some(42));
        assert_eq!(mark("reached mark 'x'"), None);
    }

    #[test]
    fn stopping_on_another_thread_kills_only_our_own_speaker() {
        let speech = Arc::new(Speech::default());
        let child = Command::new("sleep").arg("30").spawn().unwrap();
        let pid = child.id();
        let other = speech.clone();
        std::thread::spawn(move || other.voice().child = Some(child)).join().unwrap();
        assert!(speech.is_speaking());
        drop(Speech::default());
        assert!(speech.is_speaking(), "another reader closed");
        speech.stop();
        assert!(!speech.is_speaking());
        let gone = (0..100).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(20));
            Command::new("kill").args(["-0", &pid.to_string()]).stderr(Stdio::null()).status().is_ok_and(|s| !s.success())
        });
        assert!(gone);
    }

    #[test]
    fn a_pause_keeps_its_word_until_reading_goes_on_or_stops() {
        let speech = Speech::default();
        speech.pause();
        assert!(!speech.is_speaking(), "nothing to pause");
        {
            let mut voice = speech.voice();
            voice.child = Some(Command::new("sleep").arg("30").spawn().unwrap());
            voice.heard.store(7, Ordering::Release);
        }
        speech.pause();
        assert!(speech.is_speaking() && speech.voice().child.is_none());
        assert_eq!(speech.heard(), 7);
        speech.stop();
        assert!(!speech.is_speaking());
    }
}
