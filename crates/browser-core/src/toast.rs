// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::{Duration, Instant};

/// How long a passing message shows, the same on every client.
pub const TOAST_TIME: Duration = Duration::from_secs(5);
/// One with a button stays longer, so there is time to reach it.
pub const ACTION_TIME: Duration = Duration::from_secs(10);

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

/// The toast after copying a link, `removed` tracking parameters shorter.
pub fn link_copied(removed: i64) -> String {
    match removed {
        0 => "Link copied".to_owned(),
        1 => "Link copied, 1 tracking parameter removed".to_owned(),
        n => format!("Link copied, {n} tracking parameters removed"),
    }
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

/// The toast for a download that started saving.
pub fn started(name: &str) -> (Tone, String) {
    (Tone::Info, format!("Downloading “{}”…", crate::text::bounded_title(name)))
}

/// The toast for a download that finished, `quarantined` or not: a warning when `mark` could not be
/// set or the file's type can run code.
pub fn finished(name: &str, quarantined: bool, mark: &str) -> (Tone, String) {
    download(&crate::text::bounded_title(name), Ok((quarantined, engine::downloads::is_dangerous(name))), mark)
}

/// The notices waiting, the first one shown here in front and the next ones stacked behind it: a
/// warning waits until dismissed, while a harmless notice gives way to the next one.
pub struct Queue<T>(Vec<T>);

impl<T> Default for Queue<T> {
    fn default() -> Self {
        Queue(Vec::new())
    }
}

impl<T> Queue<T> {
    pub fn push(&mut self, notice: T, warns: impl Fn(&T) -> bool) {
        self.0.retain(&warns);
        self.0.push(notice);
    }

    /// The first notice `shown` here.
    pub fn front(&self, shown: impl Fn(&T) -> bool) -> Option<&T> {
        self.0.iter().find(|t| shown(t))
    }

    /// The notices that peek out behind the one in front, nearest first: those `shown` here, past
    /// the first when it is the one in front, as many as the stack draws.
    pub fn behind(&self, shown: impl Fn(&T) -> bool, front_shown: bool) -> Vec<&T> {
        self.0.iter().filter(|t| shown(t)).skip(usize::from(front_shown)).take(crate::motion::STACK_SHOWN - 1).collect()
    }

    /// Takes away the first notice that `is` it.
    pub fn take(&mut self, is: impl Fn(&T) -> bool) -> Option<T> {
        let ix = self.0.iter().position(is)?;
        Some(self.0.remove(ix))
    }

    /// Keeps the notices `keep` takes; whether any went.
    pub fn retain(&mut self, keep: impl FnMut(&T) -> bool) -> bool {
        let waiting = self.0.len();
        self.0.retain(keep);
        waiting != self.0.len()
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn iter_mut(&mut self) -> std::slice::IterMut<'_, T> {
        self.0.iter_mut()
    }

    pub fn iter(&self) -> std::slice::Iter<'_, T> {
        self.0.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copied_link_says_what_was_taken_out() {
        assert_eq!(link_copied(0), "Link copied");
        assert_eq!(link_copied(1), "Link copied, 1 tracking parameter removed");
        assert_eq!(link_copied(3), "Link copied, 3 tracking parameters removed");
    }

    #[test]
    fn a_harmless_notice_never_replaces_a_warning() {
        let mut queue = Queue::default();
        let warns = |n: &&str| n.starts_with('!');
        queue.push("saved a", warns);
        queue.push("saved b", warns);
        assert!(queue.iter().eq(&["saved b"]));
        queue.push("!unquarantined", warns);
        queue.push("saved c", warns);
        assert!(queue.iter().eq(&["!unquarantined", "saved c"]));
        queue.push("!failed", warns);
        assert!(queue.iter().eq(&["!unquarantined", "!failed"]));
    }

    #[test]
    fn a_started_download_is_named() {
        assert_eq!(started("report.pdf"), (Tone::Info, "Downloading “report.pdf”…".to_owned()));
    }

    #[test]
    fn the_front_notice_is_the_first_shown_here_and_goes_when_taken() {
        let mut queue = Queue::default();
        for n in ["!a1", "!b1", "!a2"] {
            queue.push(n, |_| true);
        }
        assert_eq!(queue.front(|n| n.starts_with("!b")), Some(&"!b1"));
        assert_eq!(queue.take(|n| n.starts_with("!a")), Some("!a1"));
        assert_eq!(queue.front(|_| true), Some(&"!b1"));
        assert_eq!(queue.take(|n| n.starts_with("!c")), None);
        assert!(queue.retain(|n| *n != "!b1"));
        assert!(!queue.retain(|_| true));
        assert!(queue.iter().eq(&["!a2"]));
        queue.clear();
        assert_eq!(queue.front(|_| true), None);
    }

    #[test]
    fn the_stack_shows_the_waiting_notices_but_the_front_one_up_to_what_it_draws() {
        let mut queue = Queue::default();
        for n in ["a", "b", "c", "d"] {
            queue.push(n, |_| true);
        }
        assert_eq!(queue.behind(|_| true, true), [&"b", &"c"]);
        assert_eq!(queue.behind(|_| true, false), [&"a", &"b"], "a notice of its own shows in front");
        assert_eq!(queue.behind(|n| *n != "b", true), [&"c", &"d"]);
        queue.push("b", |_| true);
        assert_eq!(queue.behind(|n| *n == "b", true), [&"b"], "a second notice with the same text still peeks out");
        queue.retain(|n| *n == "a");
        assert!(queue.behind(|_| true, true).is_empty());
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
