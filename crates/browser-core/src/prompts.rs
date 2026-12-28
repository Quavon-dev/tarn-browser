// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A web view's `prompt` event and what the shell may remember of its answer.

use std::time::{Duration, Instant};

use serde_json::{Value, json};
use shield::ShieldLevel;

use crate::text::bounded_origin;

/// "Visit Anyway", Keep on a flagged download, a notice's offer, "Open" in another app and a
/// permission prompt's Allow ignore clicks this long after any of them appears or moves, so a page
/// cannot time a click to land on them.
pub const BYPASS_DELAY: Duration = Duration::from_millis(700);

/// What a screen reader adds to a button that takes no press for `BYPASS_DELAY`.
pub const WAITS_NOTE: &str = "This button works in a moment.";

/// The bar that stands for an extension's sign-in the user left for another tab.
pub fn sign_in_waits(host: &str) -> String {
    format!("The sign-in at {host} is waiting for you.")
}

/// The most questions one page may have waiting; more are declined unasked.
pub const MAX_QUEUED: usize = 8;

pub fn stable(since: Instant, now: Instant) -> bool {
    now.saturating_duration_since(since) >= BYPASS_DELAY
}

/// Restarts a guard's wait from `rest`, when what moved the guarded controls comes to rest. A wait
/// that already runs past it is kept, so a change during a slide does not end the slide's wait.
pub fn restart(since: &mut Instant, rest: Instant) {
    *since = (*since).max(rest);
}

/// Playing protected (DRM) video or music through the engine's content decryption module, which
/// may hand the site an identifier for this device. Only Android's WebView asks for it.
pub const PROTECTED_MEDIA: &str = "protected media";

/// Permission kinds a profile can remember per origin.
pub const PERMISSIONS: [&str; 5] = ["camera", "microphone", CAMERA_AND_MICROPHONE, "location", PROTECTED_MEDIA];

/// Under a sign-in the server refused; the name typed before stays, never the password.
pub const WRONG_SIGN_IN: &str = "Wrong user name or password.";

const CAMERA_AND_MICROPHONE: &str = "camera+microphone";

/// The remembered answer to a request for `kind`, `None` to ask; `stored` reads the origin's own
/// decision for one kind. An answer for camera and microphone together covers each of them, and
/// their own answers cover the pair: one Deny refuses it, both Allow allow it. A kind's own
/// decision, "ask" included, comes first, except that for the pair a Deny or "ask" for one part does.
pub fn remembered(kind: &str, stored: impl Fn(&str) -> Option<String>) -> Option<bool> {
    let read = |kind: &str| {
        stored(kind).map(|decision| match decision.as_str() {
            "allow" => Some(true),
            "deny" => Some(false),
            _ => None,
        })
    };
    if kind == CAMERA_AND_MICROPHONE {
        let parts = ["camera", "microphone"].map(read);
        if parts.contains(&Some(Some(false))) {
            return Some(false);
        } else if parts.contains(&Some(None)) {
            return None;
        }
    }
    if let Some(own) = read(kind) {
        return own;
    }
    match kind {
        "camera" | "microphone" => read(CAMERA_AND_MICROPHONE).flatten(),
        CAMERA_AND_MICROPHONE => match (read("camera").flatten(), read("microphone").flatten()) {
            (Some(true), Some(true)) => Some(true),
            _ => None,
        },
        _ => None,
    }
}

pub fn meaning(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "camera" => "The site sees your camera while this tab uses it.",
        "microphone" => "The site hears your microphone while this tab uses it.",
        "camera and microphone" | "camera+microphone" => "The site sees and hears you while this tab uses them.",
        "location" | "geolocation" => "The site sees where you are while this tab is open.",
        PROTECTED_MEDIA => "The site may receive an identifier for this device.",
        "notifications" => "The site can show notifications while Tarn runs.",
        "credentials" => "Your name and password go to this site only.",
        "certificate" => "The certificate you pick goes to this site only and tells it who you are.",
        "extension" => "The extension can read and change pages on this site.",
        "malicious download" => "The file comes from a site on the malware list.",
        "resend form" => "This page came from a form you sent, such as an order or a message. Showing it again sends the form again.",
        "external" => "Tarn hands the link to the app that opens it.",
        _ => return None,
    })
}

/// The question a prompt's card opens with, above the origin that asks.
pub fn title(kind: &str) -> &'static str {
    match kind {
        "camera" => "Use your camera?",
        "microphone" => "Use your microphone?",
        "camera and microphone" | CAMERA_AND_MICROPHONE => "Use camera and microphone?",
        "location" | "geolocation" => "Use your location?",
        PROTECTED_MEDIA => "Play protected content?",
        "credentials" => "Sign in",
        "certificate" => "Which certificate identifies you?",
        "extension" => "Let the extension read this site?",
        "malicious download" => "This file may be harmful",
        "resend form" => "Send your form again?",
        "external" => "Open in another app?",
        _ => "This page says",
    }
}

/// Who asks: the origin, and the page around it where `top` names another.
pub fn asker(origin: &str, top: Option<&str>) -> String {
    match top.filter(|top| !top.is_empty() && *top != origin) {
        Some(top) => format!("{} (embedded in {})", bounded_origin(origin), bounded_origin(top)),
        None => bounded_origin(origin),
    }
}

/// Who asks to open another app: `None` for a link the user opened in Tarn itself, an empty origin where the
/// engine does not say which page or frame it was.
pub fn app_asker(origin: Option<&str>) -> String {
    match origin {
        None => "You opened this link".to_owned(),
        Some("") => "A page asks".to_owned(),
        Some(origin) => format!("{} asks", bounded_origin(origin)),
    }
}

/// Whether a prompt's card draws the warning or danger colour, so its glass must keep them readable.
pub fn alarms(kind: &str, insecure: bool) -> bool {
    insecure || matches!(kind, "resend form" | "malicious download")
}

/// Return answers a prompt of `kind` with its main button, which then shows the key: only an
/// alert or a confirm. A permission, a download warning or a resend is answered only through its
/// buttons, behind their click guard, so a page cannot have a keypress grant it.
pub fn return_answers(kind: &str) -> bool {
    matches!(kind, "alert" | "confirm")
}

pub const TAIL: f32 = 6.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tail {
    Top(f32),
    Bottom(f32),
}

pub fn tail((centre, top, bottom): (f32, f32, f32), (left, right, card_top, card_bottom): (f32, f32, f32, f32), radius: f32) -> Option<Tail> {
    let x = centre - left;
    if x < radius + TAIL || x > right - left - radius - TAIL {
        return None;
    }
    if bottom <= card_top {
        Some(Tail::Top(x))
    } else if top >= card_bottom {
        Some(Tail::Bottom(x))
    } else {
        None
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Prompt {
    pub id: u64,
    pub kind: String,
    pub origin: String,
    pub message: Option<String>,
    pub default: Option<String>,
    pub realm: Option<String>,
    pub insecure: bool,
    pub top_origin: Option<String>,
}

/// What a site calls the place it asks to sign in to. The server sets it.
pub fn realm(realm: &str) -> Option<String> {
    let realm = crate::text::bounded_title(realm);
    (!realm.is_empty()).then(|| format!("The site calls this \u{201C}{realm}\u{201D}."))
}

impl Prompt {
    pub fn from_event(data: &Value) -> Option<Prompt> {
        let text = |field: &str| data.get(field).and_then(Value::as_str).map(str::to_owned);
        Some(Prompt {
            id: data.get("id").and_then(Value::as_u64)?,
            kind: text("kind").unwrap_or_default(),
            origin: text("origin").unwrap_or_default(),
            message: text("message"),
            default: text("default"),
            realm: text("realm"),
            insecure: data.get("insecure").and_then(Value::as_bool).unwrap_or(false),
            top_origin: text("topOrigin"),
        })
    }

    pub fn is_permission(&self) -> bool {
        PERMISSIONS.contains(&self.kind.as_str())
    }

    /// Only the top page's own requests are remembered, never an embedded frame's.
    pub fn rememberable(&self) -> bool {
        self.is_permission() && !self.origin.is_empty() && self.top_origin.as_deref().is_none_or(|top| top == self.origin)
    }

    /// Declined without asking: protected media in a private space or burner tab (`private`) or at
    /// Lockdown, so no device identifier reaches a site there.
    pub fn refused(&self, private: bool, level: ShieldLevel) -> bool {
        self.kind == PROTECTED_MEDIA && (private || level == ShieldLevel::Lockdown)
    }

    pub fn remembered_at(&self, level: ShieldLevel) -> bool {
        self.rememberable() && level == ShieldLevel::Standard
    }

    pub fn silence(&self) -> Value {
        json!({ "id": self.id, "accept": false, "silence": true })
    }

    /// The `answer` command's arguments.
    pub fn answer(&self, accept: bool, text: Option<String>, user: Option<String>, password: Option<String>) -> Value {
        let mut args = json!({ "id": self.id, "accept": accept });
        for (field, value) in [("text", text), ("user", user), ("password", password)] {
            if let Some(value) = value {
                args[field] = json!(value);
            }
        }
        args
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_for_camera_and_microphone_covers_each_of_them() {
        let answer = |kind: &str, stored: &[(&str, &str)]| remembered(kind, |k| stored.iter().find(|(s, _)| *s == k).map(|(_, d)| (*d).to_owned()));
        let pair = CAMERA_AND_MICROPHONE;
        assert_eq!(answer("camera", &[]), None);
        assert_eq!(answer("camera", &[("camera", "deny")]), Some(false));
        assert_eq!(answer("camera", &[(pair, "deny")]), Some(false));
        assert_eq!(answer("microphone", &[(pair, "allow")]), Some(true));
        assert_eq!(answer("microphone", &[(pair, "allow"), ("microphone", "deny")]), Some(false), "its own answer first");
        assert_eq!(answer("camera", &[(pair, "deny"), ("camera", "ask")]), None, "Ask set in Site Settings asks");
        assert_eq!(answer("microphone", &[("camera", "allow")]), None);
        assert_eq!(answer(pair, &[("camera", "allow")]), None, "one part is not both");
        assert_eq!(answer(pair, &[("camera", "allow"), ("microphone", "deny")]), Some(false));
        assert_eq!(answer(pair, &[("camera", "allow"), ("microphone", "allow")]), Some(true));
        assert_eq!(answer(pair, &[(pair, "allow"), ("camera", "deny")]), Some(false), "a later Deny for one part");
        assert_eq!(answer(pair, &[(pair, "ask"), ("microphone", "deny")]), Some(false));
        assert_eq!(answer(pair, &[(pair, "allow"), ("camera", "ask")]), None, "Ask for one part asks");
        assert_eq!(answer(pair, &[("camera", "ask"), ("microphone", "deny")]), Some(false));
        assert_eq!(answer(pair, &[(pair, "ask"), ("camera", "allow"), ("microphone", "allow")]), None);
        assert_eq!(answer("location", &[(pair, "allow")]), None);
    }

    #[test]
    fn return_answers_only_an_alert_or_a_confirm() {
        assert!(return_answers("alert") && return_answers("confirm"));
        for kind in ["camera", "microphone", "location", PROTECTED_MEDIA, "credentials", "malicious download", "resend form", "certificate"] {
            assert!(!return_answers(kind), "{kind}");
        }
    }

    #[test]
    fn a_prompt_tail_points_at_the_request_only_from_the_facing_edge() {
        let card = (100., 500., 60., 140.);
        assert_eq!(tail((460., 20., 44.), card, 14.), Some(Tail::Top(360.)));
        assert_eq!(tail((300., 700., 730.), card, 14.), Some(Tail::Bottom(200.)));
        assert_eq!(tail((60., 20., 44.), card, 14.), None, "beside the card, as in a sidebar");
        assert_eq!(tail((495., 20., 44.), card, 14.), None, "past the rounded corner");
        assert_eq!(tail((300., 80., 100.), card, 14.), None, "level with the card");
    }

    #[test]
    fn guarded_clicks_wait_for_a_stable_layout() {
        let since = Instant::now();
        assert!(!stable(since, since));
        assert!(!stable(since, since + BYPASS_DELAY - Duration::from_millis(1)));
        assert!(stable(since, since + BYPASS_DELAY));
        assert!(!stable(since + BYPASS_DELAY, since), "a change after `now` is not stable");
    }

    fn prompt(data: Value) -> Prompt {
        Prompt::from_event(&data).unwrap()
    }

    #[test]
    fn a_restart_never_ends_a_longer_wait() {
        let now = Instant::now();
        let mut since = now;
        restart(&mut since, now + Duration::from_millis(280));
        restart(&mut since, now + Duration::from_millis(10));
        assert_eq!(since, now + Duration::from_millis(280), "a change mid-slide keeps the slide's wait");
        restart(&mut since, now + Duration::from_secs(1));
        assert_eq!(since, now + Duration::from_secs(1));
    }

    #[test]
    fn prompts_need_an_id() {
        assert!(Prompt::from_event(&json!({ "kind": "alert" })).is_none());
        let alert = prompt(json!({ "id": 3, "kind": "alert", "origin": "https://a.test", "message": "hi" }));
        assert_eq!((alert.id, alert.message.as_deref(), alert.realm), (3, Some("hi"), None));
    }

    #[test]
    fn only_the_top_pages_permissions_are_remembered() {
        assert!(prompt(json!({ "id": 1, "kind": "camera", "origin": "https://a.test" })).rememberable());
        assert!(prompt(json!({ "id": 1, "kind": "camera", "origin": "https://a.test", "topOrigin": "https://a.test" })).rememberable());
        assert!(!prompt(json!({ "id": 1, "kind": "camera", "origin": "https://ads.test", "topOrigin": "https://a.test" })).rememberable());
        assert!(!prompt(json!({ "id": 1, "kind": "location", "origin": "" })).rememberable());
        assert!(!prompt(json!({ "id": 1, "kind": "confirm", "origin": "https://a.test" })).rememberable());
    }

    #[test]
    fn answers_are_remembered_only_at_standard() {
        let top = prompt(json!({ "id": 1, "kind": "camera", "origin": "https://a.test", "topOrigin": "https://a.test" }));
        assert!(top.remembered_at(ShieldLevel::Standard));
        assert!(!top.remembered_at(ShieldLevel::Strict));
        assert!(!top.remembered_at(ShieldLevel::Lockdown));
        let unknown_frame = prompt(json!({ "id": 1, "kind": "camera", "origin": "https://a.test", "topOrigin": "" }));
        assert!(!unknown_frame.remembered_at(ShieldLevel::Standard));
    }

    #[test]
    fn protected_media_is_never_asked_in_private_or_at_lockdown() {
        let drm = prompt(json!({ "id": 1, "kind": PROTECTED_MEDIA, "origin": "https://a.test", "topOrigin": "https://a.test" }));
        assert!(!drm.refused(false, ShieldLevel::Standard));
        assert!(!drm.refused(false, ShieldLevel::Strict));
        assert!(drm.refused(false, ShieldLevel::Lockdown));
        assert!(drm.refused(true, ShieldLevel::Standard), "private spaces and burner tabs");
        assert!(drm.remembered_at(ShieldLevel::Standard));
        assert_eq!(title(&drm.kind), "Play protected content?");
        assert!(meaning(PROTECTED_MEDIA).is_some_and(|m| m.contains("identifier")));
        let camera = prompt(json!({ "id": 2, "kind": "camera", "origin": "https://a.test" }));
        assert!(!camera.refused(true, ShieldLevel::Standard), "other permissions keep their own rules");
    }

    #[test]
    fn silencing_declines_and_names_the_page() {
        assert_eq!(prompt(json!({ "id": 4, "kind": "alert" })).silence(), json!({ "id": 4, "accept": false, "silence": true }));
    }

    #[test]
    fn answers_carry_only_the_fields_given() {
        let p = prompt(json!({ "id": 7, "kind": "credentials", "origin": "https://a.test" }));
        assert_eq!(p.answer(true, None, Some("u".into()), Some("p".into())), json!({ "id": 7, "accept": true, "user": "u", "password": "p" }));
        assert_eq!(p.answer(false, None, None, None), json!({ "id": 7, "accept": false }));
    }

    #[test]
    fn permissions_say_what_allowing_means() {
        assert!(meaning("location").is_some_and(|m| m.contains("where you are")));
        assert!(PERMISSIONS.iter().all(|kind| meaning(kind).is_some()));
        assert_eq!(meaning("alert"), None);
        assert_eq!(meaning("download"), None, "only a listed download names the malware list");
    }

    #[test]
    fn a_question_names_who_asks() {
        assert_eq!(asker("https://a.test", Some("https://b.test")), "https://a.test (embedded in https://b.test)");
        for top in [None, Some(""), Some("https://a.test")] {
            assert_eq!(asker("https://a.test", top), "https://a.test");
        }
        assert_eq!(app_asker(Some("https://a.test")), "https://a.test asks");
        assert_eq!(app_asker(Some("")), "A page asks", "an unnamed page is never shown as the user's own action");
        assert_eq!(app_asker(None), "You opened this link");
    }

    #[test]
    fn a_sign_in_names_what_the_site_calls_it_and_no_more_than_fits() {
        assert_eq!(realm("Admin").as_deref(), Some("The site calls this \u{201C}Admin\u{201D}."));
        assert_eq!(realm(""), None);
        assert!(realm(&"r".repeat(5000)).unwrap().len() < 600);
    }

    #[test]
    fn every_kind_has_its_own_question() {
        for kind in PERMISSIONS.into_iter().chain([CAMERA_AND_MICROPHONE, "resend form", "malicious download", "extension", "external"]) {
            assert_ne!(title(kind), title("alert"), "{kind} is Tarn's own question, not the page's words");
        }
        for page in ["alert", "confirm", "text"] {
            assert_eq!(title(page), "This page says");
        }
        assert!(meaning("resend form").is_some_and(|m| m.contains("sends the form again")));
    }
}
