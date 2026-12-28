// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The shell's one-shot reads of and commands to a page: its selection, its media and snapshot
//! areas. Every answer comes from the page, so it is bounded and cleaned here before use.

use engine::page_scripts::{MEDIA_SEEK_MAX, MEET_HOST, MEET_LINES, MediaCommand};
use engine::view_policy::SnapshotArea;
use serde_json::Value;
use url::Url;

use crate::text;

/// What Retry on a failed load does.
#[derive(Debug, Clone, PartialEq)]
pub enum Retry {
    /// Reloads what the tab shows.
    Reload,
    /// Loads the address again as the user's own.
    Typed(Url),
    /// Loads it again as the page's link, so the checks on what a page may open still apply.
    Link(Url),
}

/// `failed` is the address that did not load, `reloads` what a reload of the tab would load and
/// `asked` the address the shell last loaded there, if no page has come since; `link` when it was a
/// page's or an agent's link and not the user's own load.
pub fn retry(failed: Option<Url>, reloads: Option<&Url>, asked: Option<&Url>, link: bool) -> Retry {
    match failed {
        Some(url) if reloads == Some(&url) => Retry::Reload,
        Some(url) if asked == Some(&url) && !link => Retry::Typed(url),
        Some(url) => Retry::Link(url),
        None => Retry::Reload,
    }
}

pub const SELECTION_MAX_BYTES: usize = 64 * 1024;

/// The page's selected text without surrounding white space, at most `SELECTION_MAX_BYTES`;
/// `None` when nothing is selected.
pub fn selection(raw: &str) -> Option<String> {
    let text = raw.trim();
    let mut end = text.len().min(SELECTION_MAX_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let text = text[..end].trim_end();
    (!text.is_empty()).then(|| text.to_owned())
}

/// What a component hands on from `SELECTED_TEXT`'s answer: `selection`, empty for none.
pub fn selection_answer(raw: &str) -> String {
    selection(raw).unwrap_or_default()
}

/// What a component hands on from `media_state_script`'s answer: `MediaState::parse` written back
/// as JSON, empty for none or a malformed answer.
pub fn media_answer(raw: &str) -> String {
    MediaState::parse(raw)
        .map(|m| serde_json::json!({ "playing": m.playing, "title": m.title, "duration": m.duration, "position": m.position, "audible": m.audible, "pip": m.pip, "back": m.back }).to_string())
        .unwrap_or_default()
}

/// The page's media, as `media_state_script` reads it.
#[derive(Debug, Clone, PartialEq)]
pub struct MediaState {
    pub playing: bool,
    pub title: String,
    pub duration: Option<f64>,
    pub position: Option<f64>,
    /// Whether an audible element answered; without one only `pip` and `back` say something.
    pub audible: bool,
    /// A video of the page, this one or another, is in Picture in Picture.
    pub pip: bool,
    /// Once `pip` ended: the video that was there plays on.
    pub back: bool,
}

impl MediaState {
    /// `None` for an empty or malformed answer; the title is cleaned and cut for display, and
    /// times are finite, not negative and the position no later than the duration.
    pub fn parse(raw: &str) -> Option<Self> {
        let value: Value = serde_json::from_str(raw).ok()?;
        let time = |key: &str| value[key].as_f64().filter(|t| t.is_finite() && *t >= 0.);
        let duration = time("duration");
        let position = time("position").map(|p| duration.map_or(p, |d| p.min(d)));
        let flag = |key: &str, default| value[key].as_bool().unwrap_or(default);
        Some(MediaState {
            playing: value["playing"].as_bool()?,
            title: text::bounded_title(value["title"].as_str().unwrap_or_default()),
            duration,
            position,
            audible: flag("audible", true),
            pip: flag("pip", false),
            back: flag("back", false),
        })
    }
}

/// A shell's media command `{action: "play" | "pause" | "seekBy", seconds}`; a seek moves at
/// most `MEDIA_SEEK_MAX` seconds either way and at least some.
pub fn media_command(args: &Value) -> Option<MediaCommand> {
    match args["action"].as_str()? {
        "play" => Some(MediaCommand::Play),
        "pause" => Some(MediaCommand::Pause),
        "seekBy" => {
            let by = args["seconds"].as_f64().filter(|s| s.is_finite() && *s != 0.)?;
            Some(MediaCommand::SeekBy(by.clamp(-MEDIA_SEEK_MAX, MEDIA_SEEK_MAX)))
        }
        _ => None,
    }
}

/// The most characters of a Meet chat line Tarn shows or sends (S37).
pub const MEET_LINE_MAX: usize = 500;

/// A Meet call's chat as `meet_chat_script` reads it: the latest `MEET_LINES` lines as
/// (sender, text), cleaned (S14).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MeetChat {
    pub lines: Vec<(String, String)>,
}

impl MeetChat {
    /// `None` for an empty or malformed answer; lines without text are dropped.
    pub fn parse(raw: &str) -> Option<Self> {
        let value: Value = serde_json::from_str(raw).ok()?;
        let lines = value.as_array()?;
        let lines = lines[lines.len().saturating_sub(MEET_LINES)..]
            .iter()
            .filter_map(|line| Some((text::bounded_title(line[0].as_str().unwrap_or_default()), meet_line(line[1].as_str()?)?)))
            .collect();
        Some(MeetChat { lines })
    }
}

/// What a component hands on from `meet_chat_script`'s answer: `MeetChat::parse` written back as
/// JSON, empty for none or a malformed answer.
pub fn meet_answer(raw: &str) -> String {
    MeetChat::parse(raw).map(|chat| serde_json::json!(chat.lines).to_string()).unwrap_or_default()
}

/// A chat line read from Meet or typed by the user: cleaned like a title (S14) and cut to
/// `MEET_LINE_MAX` characters; `None` when blank.
pub fn meet_line(raw: &str) -> Option<String> {
    let line: String = text::clean_title(raw).chars().take(MEET_LINE_MAX).collect();
    (!line.is_empty()).then_some(line)
}

/// Whether Tarn's Meet script may run on `url`: a page of exactly `MEET_HOST` over HTTPS, outside
/// private spaces, where burner tabs live too, and never at Lockdown (S37).
pub fn meet_chat_allowed(url: &str, private: bool, level: shield::ShieldLevel) -> bool {
    !private && level != shield::ShieldLevel::Lockdown && url::Url::parse(url).is_ok_and(|u| u.scheme() == "https" && u.host_str() == Some(MEET_HOST))
}

/// A shell's snapshot request: `{fullPage: true}` or `{x, y, width, height}` in CSS pixels of the
/// visible page, for an engine drawing `scale` device pixels per CSS pixel.
pub fn snapshot_area(args: &Value, scale: f64) -> Option<SnapshotArea> {
    if args["fullPage"].as_bool() == Some(true) {
        return Some(SnapshotArea::FullPage);
    }
    let number = |key: &str| args[key].as_f64();
    SnapshotArea::rect(number("x")?, number("y")?, number("width")?, number("height")?, scale)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn retry_loads_the_address_that_failed_as_whoever_asked_for_it() {
        let u = |s: &str| Url::parse(s).unwrap();
        let (a, b) = (u("https://a.test/"), u("https://b.test/"));
        assert_eq!(retry(Some(b.clone()), Some(&a), Some(&b), false), Retry::Typed(b.clone()));
        assert_eq!(retry(Some(b.clone()), Some(&a), Some(&b), true), Retry::Link(b.clone()), "an agent's link stays one");
        assert_eq!(retry(Some(b.clone()), Some(&a), None, false), Retry::Link(b.clone()), "the page's own link");
        assert_eq!(retry(Some(b.clone()), Some(&a), Some(&a), false), Retry::Link(b.clone()), "a redirect the user did not type");
        assert_eq!(retry(Some(a.clone()), Some(&a), None, false), Retry::Reload);
        assert_eq!(retry(Some(b.clone()), None, None, false), Retry::Link(b));
        assert_eq!(retry(None, Some(&a), None, false), Retry::Reload, "a crash names no address");
    }

    #[test]
    fn a_selection_is_trimmed_capped_on_a_char_boundary_and_never_blank() {
        assert_eq!(selection("  the reef \n"), Some("the reef".into()));
        assert_eq!(selection(" \n\t "), None);
        assert_eq!(selection(""), None);
        let long = "é".repeat(SELECTION_MAX_BYTES);
        let cut = selection(&long).unwrap();
        assert!(cut.len() <= SELECTION_MAX_BYTES && cut.chars().all(|c| c == 'é'));
        assert_eq!(cut.len(), SELECTION_MAX_BYTES);
    }

    #[test]
    fn media_state_is_cleaned_and_bounded() {
        let state = MediaState::parse(r#"{"playing":true,"title":" Song\u202e\n  one ","duration":200.5,"position":12}"#).unwrap();
        assert_eq!(
            state,
            MediaState { playing: true, title: "Song one".into(), duration: Some(200.5), position: Some(12.), audible: true, pip: false, back: false }
        );
        let quiet = MediaState::parse(r#"{"playing":false,"audible":false,"pip":true,"back":true}"#).unwrap();
        assert!(!quiet.audible && quiet.pip && quiet.back && MediaState::parse(&media_answer(r#"{"playing":true,"back":true}"#)).is_some_and(|m| m.back));
        assert!(MediaState::parse(r#"{"playing":true,"pip":true}"#).unwrap().pip);
        let live = MediaState::parse(r#"{"playing":false,"title":"","duration":null,"position":-3}"#).unwrap();
        assert_eq!((live.duration, live.position), (None, None), "a live stream has no duration");
        assert_eq!(MediaState::parse(r#"{"playing":true,"duration":10,"position":99}"#).unwrap().position, Some(10.));
        assert_eq!(MediaState::parse(&format!(r#"{{"playing":true,"title":"{}"}}"#, "x".repeat(5000))).unwrap().title.chars().count(), text::MAX_TITLE_CHARS);
        assert_eq!(MediaState::parse(""), None, "no audible media, or Lockdown");
        assert_eq!(MediaState::parse(r#"{"playing":"yes"}"#), None);
    }

    #[test]
    fn meet_chat_is_cleaned_bounded_and_only_on_meet() {
        let raw = serde_json::json!([["Ana\u{202e}", " hi \n there "], ["Bo", " "], ["", "x".repeat(5000)]]).to_string();
        let chat = MeetChat::parse(&raw).unwrap();
        assert_eq!(chat.lines[0], ("Ana".to_owned(), "hi there".to_owned()));
        assert_eq!(chat.lines.len(), 2, "a blank line is dropped");
        assert_eq!(chat.lines[1].1.chars().count(), MEET_LINE_MAX);
        let many: Vec<_> = (0..80).map(|i| serde_json::json!(["A", i.to_string()])).collect();
        let chat = MeetChat::parse(&serde_json::json!(many).to_string()).unwrap();
        assert_eq!((chat.lines.len(), chat.lines[0].1.as_str()), (MEET_LINES, "30"), "the latest lines");
        assert_eq!(MeetChat::parse(""), None);
        assert_eq!(meet_answer(&raw), serde_json::json!([["Ana", "hi there"], ["", "x".repeat(MEET_LINE_MAX)]]).to_string());
        assert_eq!(meet_line(" \u{200b}\n"), None);
        let level = shield::ShieldLevel::Standard;
        assert!(meet_chat_allowed("https://meet.google.com/abc-defg-hij", false, level));
        assert!(!meet_chat_allowed("https://meet.google.com/abc", true, level), "never in a private space");
        assert!(!meet_chat_allowed("https://meet.google.com/abc", false, shield::ShieldLevel::Lockdown));
        for url in ["http://meet.google.com/abc", "https://evil.meet.google.com/", "https://meet.google.com.evil.test/", "https://google.com/"] {
            assert!(!meet_chat_allowed(url, false, level), "{url}");
        }
    }

    #[test]
    fn components_hand_on_only_checked_answers() {
        assert_eq!(selection_answer("  the reef \n"), "the reef");
        assert_eq!(selection_answer(&"a".repeat(SELECTION_MAX_BYTES * 4)).len(), SELECTION_MAX_BYTES);
        let forged = format!(r#"{{"playing":true,"title":"{}\u202e","duration":5,"position":99,"extra":"{}"}}"#, "x".repeat(5000), "y".repeat(5000));
        let answer = media_answer(&forged);
        assert!(!answer.contains("extra") && !answer.contains('\u{202e}'), "{answer}");
        assert_eq!(MediaState::parse(&answer), MediaState::parse(&forged), "the answer parses as what it came from");
        assert_eq!(MediaState::parse(&answer).unwrap().position, Some(5.));
        assert_eq!(media_answer("not json"), "");
        let bare = MediaState { playing: true, title: String::new(), duration: None, position: None, audible: true, pip: false, back: false };
        assert_eq!(MediaState::parse(&media_answer(r#"{"playing":true}"#)), Some(bare), "no video is known to be back");
    }

    #[test]
    fn media_commands_parse_and_seeks_are_bounded() {
        assert_eq!(media_command(&json!({ "action": "play" })), Some(MediaCommand::Play));
        assert_eq!(media_command(&json!({ "action": "pause" })), Some(MediaCommand::Pause));
        assert_eq!(media_command(&json!({ "action": "seekBy", "seconds": -10 })), Some(MediaCommand::SeekBy(-10.)));
        assert_eq!(media_command(&json!({ "action": "seekBy", "seconds": 1e9 })), Some(MediaCommand::SeekBy(MEDIA_SEEK_MAX)));
        assert_eq!(media_command(&json!({ "action": "seekBy", "seconds": 0 })), None);
        assert_eq!(media_command(&json!({ "action": "seekBy" })), None);
        assert_eq!(media_command(&json!({ "action": "stop" })), None);
        assert_eq!(media_command(&json!(null)), None);
    }

    #[test]
    fn snapshot_areas_are_a_full_page_or_a_sane_rectangle() {
        assert_eq!(snapshot_area(&json!({ "fullPage": true }), 1.), Some(SnapshotArea::FullPage));
        assert_eq!(
            snapshot_area(&json!({ "x": 0, "y": 10.5, "width": 300, "height": 200 }), 1.),
            Some(SnapshotArea::Rect { x: 0., y: 10.5, width: 300., height: 200. })
        );
        assert_eq!(
            snapshot_area(&json!({ "x": 0, "y": 0, "width": 1e9, "height": 20 }), 1.),
            Some(SnapshotArea::Rect { x: 0., y: 0., width: engine::view_policy::SNAPSHOT_MAX_SIDE, height: 20. })
        );
        assert_eq!(snapshot_area(&json!({ "x": -1, "y": 0, "width": 10, "height": 10 }), 1.), None);
        assert_eq!(snapshot_area(&json!({ "x": 0, "y": 0, "width": 0, "height": 10 }), 1.), None);
        assert_eq!(snapshot_area(&json!({ "x": 0, "y": 0, "width": 10 }), 1.), None);
        assert_eq!(snapshot_area(&json!({ "fullPage": false }), 1.), None);
    }
}
