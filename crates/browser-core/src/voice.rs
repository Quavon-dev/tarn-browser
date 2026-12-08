// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The voice question (S41): held to talk, recognised on the device only, and its text put in the
//! question field as if typed. Nothing is sent until the user presses Send; no audio is kept.

use std::time::{Duration, Instant};

use crate::assistant::{Origin, allowed};

/// Listening stops this long after the press, whether or not the press was released.
pub const MAX_LISTEN: Duration = Duration::from_secs(30);
/// The most recognised text one press adds to the question field.
pub const MAX_CHARS: usize = 2_000;
/// How long after `MAX_LISTEN` a press waits for its last report before it is let go.
pub const LAST_REPORT: Duration = Duration::from_secs(5);

pub const ASK: &str = "Ask by Voice";
pub const HOLD: &str = "Hold to Ask by Voice";
pub const LISTENING: &str = "Listening on this device.";
pub const UNAVAILABLE: &str = "Speech recognition on this device is not available.";
pub const DENIED: &str = "Allow Tarn to use the microphone and speech recognition in the system's settings.";
pub const FAILED: &str = "Tarn could not listen. Try again.";

pub use engine::listen::Heard;

/// The notice a final report shows; `None` for text and a normal end.
pub fn notice(heard: &Heard) -> Option<&'static str> {
    match heard {
        Heard::Text(_) | Heard::Ended => None,
        Heard::Unavailable => Some(UNAVAILABLE),
        Heard::Denied => Some(DENIED),
        Heard::Failed => Some(FAILED),
    }
}

/// One press: where it started, when, the question field's text before it and what was heard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listening {
    origin: Origin,
    started: Instant,
    draft: String,
    heard: String,
    released: bool,
}

/// What the shell does after a call: start or stop the recogniser, or nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Start,
    Stop,
    None,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Voice {
    listening: Option<Listening>,
}

impl Voice {
    pub fn listening(&self) -> bool {
        self.listening.as_ref().is_some_and(|l| !l.released)
    }

    /// Whether a press is under way or its last text has yet to arrive; the indicator shows then.
    pub fn active(&self) -> bool {
        self.listening.is_some()
    }

    /// Seconds left before listening stops on its own.
    pub fn left(&self, now: Instant) -> u64 {
        self.listening.as_ref().map_or(0, |l| MAX_LISTEN.saturating_sub(now.saturating_duration_since(l.started)).as_secs())
    }

    /// The press: starts only where the assistant runs (S3) and while no press is under way.
    pub fn press(&mut self, origin: Option<Origin>, draft: &str, now: Instant) -> Act {
        match origin.filter(|o| allowed(*o)) {
            Some(origin) if self.listening.is_none() => {
                self.listening = Some(Listening { origin, started: now, draft: draft.to_owned(), heard: String::new(), released: false });
                Act::Start
            }
            _ => Act::None,
        }
    }

    /// The release, or the 30 s limit passed.
    pub fn release(&mut self) -> Act {
        match self.listening.as_mut() {
            Some(l) if !l.released => {
                l.released = true;
                Act::Stop
            }
            _ => Act::None,
        }
    }

    /// An activation that is not held, from an assistive technology or a key: the first starts
    /// listening, the next stops it, with the same limits as a held press.
    pub fn toggle(&mut self, origin: Option<Origin>, draft: &str, now: Instant) -> Act {
        if self.listening() { self.release() } else { self.press(origin, draft, now) }
    }

    /// The window or chat that pressed went away: listening stops now and nothing heard is kept.
    pub fn abandon(&mut self) -> Act {
        let act = if self.listening() { Act::Stop } else { Act::None };
        self.listening = None;
        act
    }

    /// Stops a press that ran for `MAX_LISTEN`, or whose page or space the assistant may no longer
    /// see: another profile, a private space, a burner tab or a Lockdown page. A stopped press
    /// keeps nothing it heard.
    pub fn check(&mut self, origin: Option<Origin>, now: Instant) -> Act {
        let Some(l) = self.listening.as_ref() else { return Act::None };
        let ran = now.saturating_duration_since(l.started);
        if !origin.is_some_and(|o| allowed(o) && o.profile == l.origin.profile) || ran >= MAX_LISTEN + LAST_REPORT {
            let act = if l.released { Act::None } else { Act::Stop };
            self.listening = None;
            return act;
        }
        if ran >= MAX_LISTEN { self.release() } else { Act::None }
    }

    /// A report from the recogniser; the question field's new text when it changes.
    pub fn heard(&mut self, heard: Heard) -> Option<String> {
        let l = self.listening.as_mut()?;
        match heard {
            Heard::Text(text) => {
                l.heard = clean(&text);
                Some(question(&l.draft, &l.heard))
            }
            _ => {
                self.listening = None;
                None
            }
        }
    }
}

/// Recognised text as one line of at most `MAX_CHARS`, with control characters dropped.
pub fn clean(text: &str) -> String {
    let words: Vec<&str> = text.split(|c: char| c.is_whitespace() || c.is_control()).filter(|w| !w.is_empty()).collect();
    words.join(" ").chars().take(MAX_CHARS).collect()
}

/// The question field after a press: what was typed before it, then what was heard.
pub fn question(draft: &str, heard: &str) -> String {
    let draft = draft.trim_end();
    match (draft.is_empty(), heard.is_empty()) {
        (_, true) => draft.to_owned(),
        (true, false) => heard.to_owned(),
        (false, false) => format!("{draft} {heard}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assistant::ProfileKind;
    use shield::ShieldLevel;

    const ME: Origin = Origin { profile: 1, kind: ProfileKind::Normal, level: ShieldLevel::Standard };

    #[test]
    fn starts_only_where_the_assistant_runs() {
        let now = Instant::now();
        for origin in [
            None,
            Some(Origin { kind: ProfileKind::Private, ..ME }),
            Some(Origin { kind: ProfileKind::Burner, ..ME }),
            Some(Origin { level: ShieldLevel::Lockdown, ..ME }),
        ] {
            let mut voice = Voice::default();
            assert_eq!(voice.press(origin, "", now), Act::None, "{origin:?}");
            assert!(!voice.active());
        }
        let mut voice = Voice::default();
        assert_eq!(voice.press(Some(ME), "", now), Act::Start);
        assert!(voice.listening());
        assert_eq!(voice.press(Some(ME), "", now), Act::None, "a second press while one runs");
    }

    #[test]
    fn stops_on_release_and_after_thirty_seconds() {
        let now = Instant::now();
        let mut voice = Voice::default();
        voice.press(Some(ME), "", now);
        assert_eq!(voice.release(), Act::Stop);
        assert_eq!(voice.release(), Act::None);
        assert!(!voice.listening() && voice.active(), "the last text may still arrive");
        assert_eq!(voice.heard(Heard::Ended), None);
        assert!(!voice.active());

        let mut voice = Voice::default();
        voice.press(Some(ME), "", now);
        assert_eq!(voice.check(Some(ME), now + Duration::from_secs(29)), Act::None);
        assert_eq!(voice.left(now + Duration::from_secs(29)), 1);
        assert_eq!(voice.check(Some(ME), now + MAX_LISTEN), Act::Stop);
        assert!(!voice.listening());
        assert!(voice.active());
        assert_eq!(voice.check(Some(ME), now + MAX_LISTEN + LAST_REPORT), Act::None);
        assert!(!voice.active(), "a final report that never comes does not hold the next press");
        assert_eq!(voice.press(Some(ME), "", now + MAX_LISTEN + LAST_REPORT), Act::Start);

        let mut voice = Voice::default();
        voice.press(Some(ME), "", now);
        assert_eq!(voice.check(Some(ME), now + MAX_LISTEN + LAST_REPORT), Act::Stop, "no tick ran between 30 and 35 s");
        assert!(!voice.active());
    }

    #[test]
    fn an_activation_that_is_not_held_toggles_within_the_same_limits() {
        let now = Instant::now();
        let mut voice = Voice::default();
        assert_eq!(voice.toggle(Some(Origin { kind: ProfileKind::Private, ..ME }), "", now), Act::None);
        assert_eq!(voice.toggle(Some(ME), "", now), Act::Start);
        assert!(voice.listening());
        assert_eq!(voice.toggle(Some(ME), "", now), Act::Stop);
        assert!(!voice.listening() && voice.active());
        assert_eq!(voice.toggle(Some(ME), "", now), Act::None, "waits for the last report");
        voice.heard(Heard::Ended);
        assert_eq!(voice.toggle(Some(ME), "", now), Act::Start);
        assert_eq!(voice.check(Some(ME), now + MAX_LISTEN), Act::Stop);
    }

    #[test]
    fn a_window_that_goes_away_stops_listening_and_keeps_nothing() {
        let now = Instant::now();
        let mut voice = Voice::default();
        assert_eq!(voice.abandon(), Act::None);
        voice.press(Some(ME), "typed", now);
        voice.heard(Heard::Text("half".into()));
        assert_eq!(voice.abandon(), Act::Stop);
        assert!(!voice.active());
        assert_eq!(voice.heard(Heard::Text("more".into())), None);
        voice.press(Some(ME), "", now);
        voice.release();
        assert_eq!(voice.abandon(), Act::None, "already stopped");
        assert!(!voice.active());
    }

    #[test]
    fn a_press_ends_when_its_space_is_left() {
        let now = Instant::now();
        for moved in
            [None, Some(Origin { profile: 2, ..ME }), Some(Origin { kind: ProfileKind::Private, ..ME }), Some(Origin { level: ShieldLevel::Lockdown, ..ME })]
        {
            let mut voice = Voice::default();
            voice.press(Some(ME), "typed", now);
            assert_eq!(voice.check(moved, now), Act::Stop, "{moved:?}");
            assert!(!voice.active());
            assert_eq!(voice.heard(Heard::Text("secret".into())), None, "text after leaving is dropped");
        }
    }

    #[test]
    fn heard_text_fills_the_question_field_after_what_was_typed() {
        let now = Instant::now();
        let mut voice = Voice::default();
        voice.press(Some(ME), "Summarise ", now);
        assert_eq!(voice.heard(Heard::Text("this\npage".into())), Some("Summarise this page".into()));
        assert_eq!(voice.heard(Heard::Text("this page please".into())), Some("Summarise this page please".into()), "a later report replaces");
        assert_eq!(voice.heard(Heard::Denied), None);
        assert_eq!(voice.heard(Heard::Text("late".into())), None);
        assert_eq!(notice(&Heard::Denied), Some(DENIED));
        assert_eq!(notice(&Heard::Ended), None);
    }

    #[test]
    fn recognised_text_is_one_bounded_line() {
        assert_eq!(clean(" a\u{7}b \t c\u{2028}d "), "a b c d");
        assert_eq!(clean(&"é".repeat(MAX_CHARS + 10)).chars().count(), MAX_CHARS);
        assert_eq!(question("", "hi"), "hi");
        assert_eq!(question("typed  ", ""), "typed");
    }
}
