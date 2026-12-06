// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::{Duration, Instant};

/// How a toast reads, which sets its icon and tint on every client.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    Info,
    Success,
    Warning,
    Undo,
}

/// A passing toast's time: it runs down while the toast shows and stands still while the pointer
/// holds it, so the ring and the dismissal read the same clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Countdown {
    wait: Duration,
    spent: Duration,
    since: Option<Instant>,
}

impl Countdown {
    pub fn start(wait: Duration, now: Instant) -> Countdown {
        Countdown { wait, spent: Duration::ZERO, since: Some(now) }
    }

    pub fn hold(&mut self, now: Instant) {
        if let Some(since) = self.since.take() {
            self.spent += now.saturating_duration_since(since);
        }
    }

    pub fn resume(&mut self, now: Instant) {
        self.since.get_or_insert(now);
    }

    pub fn running(&self) -> bool {
        self.since.is_some()
    }

    pub fn left(&self, now: Instant) -> Duration {
        let running = self.since.map_or(Duration::ZERO, |since| now.saturating_duration_since(since));
        self.wait.saturating_sub(self.spent + running)
    }

    /// The share of the time left, from 1 when shown to 0 when due.
    pub fn share(&self, now: Instant) -> f32 {
        if self.wait.is_zero() { 0. } else { self.left(now).as_secs_f32() / self.wait.as_secs_f32() }
    }
}

/// The toast after saving a page to the Reading List.
pub fn reading_list(saved: bool) -> (Tone, &'static str) {
    if saved { (Tone::Success, "Saved to Reading List") } else { (Tone::Warning, "Could not save to Reading List") }
}

/// The toast after closing tabs: a whole group, or `count` tabs.
pub fn closed(group: bool, count: usize) -> String {
    match (group, count) {
        (true, _) => "Group closed".to_owned(),
        (false, 1) => "Tab closed".to_owned(),
        (false, n) => format!("{n} tabs closed"),
    }
}

/// The toast for a download that ended: `Ok((quarantined, executable))` or the failure message.
/// `mark` names what flags a downloaded file on the platform.
pub fn download(name: &str, result: Result<(bool, bool), &str>, mark: &str) -> (Tone, String) {
    match result {
        Ok((false, _)) => (Tone::Warning, format!("Do not open it unless you trust it: {mark} could not be set on “{name}”.")),
        Ok((true, true)) => (Tone::Warning, format!("This file type can run code; open it only if you trust the site it came from. File: “{name}”")),
        Ok((true, false)) => (Tone::Success, format!("Downloaded “{name}”")),
        Err(message) => (Tone::Warning, format!("Download failed: {message}")),
    }
}

/// The toast for a download that finished, `quarantined` or not: a warning when `mark` could not be
/// set or the file's type can run code.
pub fn finished(name: &str, quarantined: bool, mark: &str) -> (Tone, String) {
    download(&crate::text::bounded_title(name), Ok((quarantined, engine::downloads::is_dangerous(name))), mark)
}

/// Adds a notice to those waiting, the first of which shows: a warning waits until dismissed,
/// while a harmless notice gives way to the next one.
pub fn push_notice<T>(queue: &mut Vec<T>, notice: T, warns: impl Fn(&T) -> bool) {
    queue.retain(&warns);
    queue.push(notice);
}

/// The notices that peek out behind the one shown, nearest first: those waiting but `shown`, as
/// many as the stack draws.
pub fn behind<T>(waiting: impl IntoIterator<Item = T>, shown: impl Fn(&T) -> bool) -> Vec<T> {
    waiting.into_iter().filter(|t| !shown(t)).take(crate::motion::STACK_SHOWN - 1).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_harmless_notice_never_replaces_a_warning() {
        let mut queue = Vec::new();
        let warns = |n: &&str| n.starts_with('!');
        push_notice(&mut queue, "saved a", warns);
        push_notice(&mut queue, "saved b", warns);
        assert_eq!(queue, ["saved b"]);
        push_notice(&mut queue, "!unquarantined", warns);
        push_notice(&mut queue, "saved c", warns);
        assert_eq!(queue, ["!unquarantined", "saved c"]);
        push_notice(&mut queue, "!failed", warns);
        assert_eq!(queue, ["!unquarantined", "!failed"]);
    }

    #[test]
    fn the_stack_shows_the_waiting_notices_but_the_front_one_up_to_what_it_draws() {
        assert_eq!(behind(["a", "b", "c", "d"], |n| *n == "a"), ["b", "c"]);
        assert_eq!(behind(["a", "b", "c", "d"], |n| *n == "x").len(), crate::motion::STACK_SHOWN - 1);
        assert!(behind(["a"], |n| *n == "a").is_empty());
    }

    #[test]
    fn a_download_warns_when_unmarked_runnable_or_failed() {
        assert_eq!(download("a.pdf", Ok((true, false)), "macOS quarantine"), (Tone::Success, "Downloaded “a.pdf”".into()));
        assert_eq!(download("a.pdf", Ok((false, false)), "macOS quarantine").0, Tone::Warning);
        assert!(download("a.pdf", Ok((false, false)), "the mark of the web").1.contains("the mark of the web could not be set"));
        assert_eq!(
            download("a.app", Ok((true, true)), "macOS quarantine").1,
            "This file type can run code; open it only if you trust the site it came from. File: “a.app”"
        );
        // The warning comes before the name, so a long name cannot push it past the toast's last line.
        let long = "x".repeat(120);
        for warning in [download(&long, Ok((false, false)), "macOS quarantine").1, download(&long, Ok((true, true)), "macOS quarantine").1] {
            assert!(warning.find("trust").unwrap() < warning.find(&long).unwrap(), "{warning}");
        }
        assert_eq!(download("a.pdf", Err("disk full"), "macOS quarantine"), (Tone::Warning, "Download failed: disk full".into()));
    }

    #[test]
    fn a_finished_download_that_can_run_code_warns() {
        assert_eq!(finished("a.zip", true, ""), (Tone::Success, "Downloaded “a.zip”".into()));
        let (tone, text) = finished("photo.jpg.app", true, "");
        assert_eq!(tone, Tone::Warning);
        assert!(text.contains("can run code") && text.contains("photo.jpg.app"), "{text}");
        assert!(finished("evil\u{202e}gpj.exe", true, "").1.contains("evilgpj.exe"), "the name is bounded");
        assert_eq!(finished("a.pdf", false, "macOS quarantine"), download("a.pdf", Ok((false, false)), "macOS quarantine"));
    }

    #[test]
    fn a_toast_ring_runs_down_over_its_time() {
        let (wait, at) = (Duration::from_secs(5), Instant::now());
        let clock = Countdown::start(wait, at);
        assert_eq!(clock.share(at), 1.);
        assert!((clock.share(at + Duration::from_millis(1_250)) - 0.75).abs() < 1e-6);
        assert_eq!(clock.share(at + Duration::from_secs(9)), 0.);
        assert_eq!(clock.left(at + Duration::from_secs(9)), Duration::ZERO);
        assert_eq!(Countdown::start(Duration::ZERO, at).share(at), 0.);
    }

    #[test]
    fn a_held_toast_keeps_the_time_it_had_left() {
        let (wait, at) = (Duration::from_secs(5), Instant::now());
        let mut clock = Countdown::start(wait, at);
        clock.hold(at + Duration::from_secs(2));
        assert!(!clock.running());
        assert_eq!(clock.left(at + Duration::from_secs(30)), Duration::from_secs(3));
        clock.hold(at + Duration::from_secs(40));
        clock.resume(at + Duration::from_secs(60));
        clock.resume(at + Duration::from_secs(61));
        assert!(clock.running());
        assert_eq!(clock.left(at + Duration::from_secs(61)), Duration::from_secs(2));
        assert_eq!(clock.left(at + Duration::from_secs(62)), Duration::from_secs(1));
        assert_eq!(clock.left(at + Duration::from_secs(70)), Duration::ZERO);
    }

    #[test]
    fn closing_names_the_group_or_counts_the_tabs() {
        assert_eq!((closed(true, 3), closed(false, 1), closed(false, 2)), ("Group closed".into(), "Tab closed".into(), "2 tabs closed".into()));
    }

    #[test]
    fn a_failed_save_warns() {
        assert_eq!(reading_list(true), (Tone::Success, "Saved to Reading List"));
        assert_eq!(reading_list(false), (Tone::Warning, "Could not save to Reading List"));
    }
}
