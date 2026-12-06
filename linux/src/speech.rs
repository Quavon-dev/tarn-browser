// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;

const PROGRAM: &str = "spd-say";
pub const SPEEDS: [f32; 5] = [1., 1.25, 1.5, 2., 0.75];
/// `spd-say` reads its pipe in lines of at most 16 KiB, and each line has to be a whole SSML document.
const LINE: usize = 8 * 1024;

static SPEAKING: Mutex<Option<Child>> = Mutex::new(None);
/// Which run of `spd-say` is current, and the offset into its text of the last word it reached.
static HEARD: Mutex<(u64, usize)> = Mutex::new((0, 0));

fn slot() -> std::sync::MutexGuard<'static, Option<Child>> {
    SPEAKING.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn find(path: Option<&std::ffi::OsStr>) -> Option<PathBuf> {
    std::env::split_paths(path?).map(|dir| dir.join(PROGRAM)).find(|p| Path::new(p).is_file())
}

pub fn available() -> bool {
    find(std::env::var_os("PATH").as_deref()).is_some()
}

pub fn rate(speed: f32) -> i32 {
    (((speed - 1.) * 100.).round() as i32).clamp(-100, 100)
}

pub fn speaking() -> bool {
    slot().as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None)))
}

fn heard_slot() -> std::sync::MutexGuard<'static, (u64, usize)> {
    HEARD.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The offset into the text of the last word spoken, where reading resumes after a pause.
pub fn heard() -> usize {
    heard_slot().1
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

/// Speaks `text` from byte offset `from`, which a pause took from [`heard`].
pub fn speak(text: &str, from: usize, speed: f32) -> bool {
    stop();
    let from = if text.is_char_boundary(from) { from } else { 0 };
    let Some(program) = find(std::env::var_os("PATH").as_deref()) else { return false };
    let spawned = Command::new(program)
        .args(["--wait", "--pipe-mode", "--ssml", "--rate", &rate(speed).to_string()])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn();
    let Ok(mut child) = spawned else { return false };
    let run = {
        let mut heard = heard_slot();
        *heard = (heard.0 + 1, from);
        heard.0
    };
    let lines = ssml(text, from);
    if let Some(mut stdin) = child.stdin.take() {
        std::thread::spawn(move || drop(stdin.write_all(lines.as_bytes())));
    }
    if let Some(stderr) = child.stderr.take() {
        std::thread::spawn(move || {
            for at in BufReader::new(stderr).lines().map_while(Result::ok).filter_map(|l| mark(&l)) {
                let mut heard = heard_slot();
                if heard.0 != run {
                    break;
                }
                heard.1 = at;
            }
        });
    }
    *slot() = Some(child);
    true
}

pub fn stop() {
    let Some(mut child) = slot().take() else { return };
    child.kill().ok();
    std::thread::spawn(move || child.wait());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speeds_map_to_speech_dispatcher_rates_and_the_program_is_found_on_path() {
        assert_eq!(SPEEDS.map(rate), [0, 25, 50, 100, -25]);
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
        let child = Command::new("sleep").arg("30").spawn().unwrap();
        let pid = child.id();
        std::thread::spawn(move || *slot() = Some(child)).join().unwrap();
        assert!(speaking());
        stop();
        assert!(!speaking());
        let gone = (0..100).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(20));
            Command::new("kill").args(["-0", &pid.to_string()]).stderr(Stdio::null()).status().is_ok_and(|s| !s.success())
        });
        assert!(gone);
    }
}
