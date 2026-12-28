// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the cards over a page say besides its questions (`state::prompts`): the site card, held
//! downloads, a page that failed or hangs, and the way into and out of the private space.

use browser_core::cert_error::Step;
use browser_core::command::bounded_host;
use browser_core::permissions::DECISIONS;
use browser_core::prompts::BYPASS_DELAY;
use browser_core::text::{bounded_message, bounded_title};
use serde_json::{Value, json};
use shield::ShieldLevel;

use crate::data::Platform;
use crate::scripts::TransferState;
use crate::session::Session;
use crate::shell::Shell;

pub(crate) const COVERED: &str = "Another app is drawn over Tarn. Close it to allow this.";
/// What a screen reader says of an answer that waits.
pub(crate) const WAITING: &str = "Available in a moment, so you can read the question first.";

pub(crate) fn waits(guarded: bool) -> u64 {
    if guarded { BYPASS_DELAY.as_millis() as u64 } else { 0 }
}

pub(crate) fn act(label: &str, main: bool, guarded: bool, call: Value) -> Value {
    json!({ "label": label, "main": main, "waits": waits(guarded), "call": call })
}

/// The call that answers the card on screen without allowing anything: its refusal, one step back
/// from a certificate's details, or leaving the page.
pub(crate) fn refusal<D: Platform>(session: &Session<D>) -> Option<Value> {
    let (id, _) = session.asked.as_ref()?;
    let page = session.shell.active_page();
    let mut call = match id.split_once(':')?.0 {
        "prompt" => json!({ "do": "answer", "accept": session.shell.active_prompt()?.kind == "alert" }),
        kind @ ("external" | "extension" | "servers" | "spaces" | "proposal") => json!({ "do": kind, "accept": false }),
        "cert" => match page?.cert.as_ref()?.step {
            Step::Summary => json!({ "do": "leave" }),
            Step::Details => json!({ "do": "cert", "step": "summary" }),
            Step::Confirm => json!({ "do": "cert", "step": "details" }),
        },
        _ => json!({ "do": "leave" }),
    };
    call["id"] = json!(id);
    Some(call)
}

/// Whether the page came over a connection nobody else can read, and why not.
pub(crate) fn connection<D: Platform>(s: &Shell<D>) -> Value {
    let not_secure = |why: &str| json!({ "text": "Not Secure", "note": why, "tone": "warning" });
    let page = s.active_page();
    if page.is_some_and(|p| p.cert.is_some()) {
        not_secure("This site could not prove who it is, so Tarn did not open the page.")
    } else if page.is_some_and(|p| p.https.is_some()) {
        not_secure("This site did not open over a secure connection.")
    } else if page.is_some_and(|p| p.blocked.is_some()) {
        not_secure("Tarn stopped this page before it opened.")
    } else if s.active_cert_excepted() {
        not_secure("You trusted this site\u{2019}s certificate. The connection may be intercepted by someone who reads what you send.")
    } else if s.page_not_secure() {
        not_secure("This site uses plain HTTP. Others on the network can read or change what you see and send.")
    } else if s.page_secure() {
        json!({ "text": "Connection is secure", "note": "Others on the network cannot read what you see and send.", "tone": "muted" })
    } else {
        Value::Null
    }
}

fn own_level<D: Platform>(s: &Shell<D>, host: &str) -> Option<ShieldLevel> {
    let (private, profile) = s.model.profile()?;
    s.core.store(private).site_override(profile, host).ok().flatten()
}

/// The site's own level or the profile's, with the line that says what it does.
pub(crate) fn level<D: Platform>(s: &Shell<D>, host: &str) -> (Vec<Value>, String) {
    let (own, about) = (own_level(s, host), s.site_about());
    let choice = |label: &str, level: Option<ShieldLevel>| json!({ "label": label, "chosen": own == level, "call": { "do": "siteLevel", "about": about, "level": level.map(ShieldLevel::as_str) } });
    let levels = [ShieldLevel::Standard, ShieldLevel::Strict, ShieldLevel::Lockdown];
    let choices = std::iter::once(choice("Default", None)).chain(levels.map(|l| choice(l.label(), Some(l)))).collect();
    (choices, browser_core::shield_card::site_shield_line(own, s.default_level(), s.site_shield_total()))
}

/// What the site and the frames in it may do, as answered before.
pub(crate) fn permissions<D: Platform>(s: &Shell<D>) -> Vec<Value> {
    let about = s.site_about();
    let row = |row: browser_core::permissions::PermissionRow| {
        let call = |decision: Option<&str>| json!({ "do": "sitePermission", "about": about, "origin": row.origin, "kind": row.kind, "decision": decision });
        json!({
            "origin": bounded_host(&row.origin), "label": row.label, "remove": call(None), "removes": format!("Remove {}", row.label),
            "options": DECISIONS.map(|(id, label)| json!({ "label": label, "chosen": row.decision == id, "call": call(Some(id)) })),
        })
    };
    s.site_permissions().into_iter().map(row).collect()
}

/// Changes an answer the site card lists, and no other.
pub(crate) fn set_permission<D: Platform>(s: &mut Shell<D>, call: &Value) {
    let named = |name: &str| call[name].as_str().unwrap_or_default();
    let decision = call["decision"].as_str();
    let listed = s.site_permissions().iter().any(|row| row.origin == named("origin") && row.kind == named("kind"));
    if listed && decision.is_none_or(|decision| DECISIONS.iter().any(|(id, _)| *id == decision)) {
        s.set_site_permission(named("origin"), named("kind"), decision);
    }
}

/// Downloads from a site on the malware list, which wait until the user keeps them.
pub(crate) fn held<D: Platform>(s: &Shell<D>) -> Vec<Value> {
    let row = |t: &crate::scripts::Transfer| {
        let TransferState::Flagged(host) = &t.state else { return None };
        let call = |act: &str| json!({ "do": "transfer", "id": t.id, "act": act });
        Some(json!({
            "id": t.id, "name": bounded_title(&t.name), "note": engine::downloads::flagged_note(&bounded_host(host)),
            "buttons": [act("Delete", true, false, call("delete")), act("Keep", false, true, call("keep"))],
        }))
    };
    s.listed_transfers().filter_map(row).collect()
}

pub(crate) fn failed(error: &str) -> Value {
    json!({
        "text": format!("This page could not be loaded: {}", bounded_message(error)),
        "buttons": [act("Retry", true, false, json!({ "do": "reload" })), act("Dismiss", false, false, json!({ "do": "dismissError" }))],
    })
}

pub(crate) fn hung() -> Value {
    json!({
        "text": engine::lifecycle::HANG_NOTE,
        "buttons": [act("Reload", true, false, json!({ "do": "reloadHung" })), act("Wait", false, false, json!({ "do": "wait" }))],
    })
}

pub(crate) fn enter_private<D: Platform>(s: &Shell<D>) -> Value {
    if s.model.private() || D::private_process() {
        return Value::Null;
    }
    json!({ "label": "Private Space", "note": "Kept apart from your other spaces. Closing it deletes its tabs, history and website data.", "call": { "do": "private", "on": true } })
}

pub(crate) fn leave_private<D: Platform>(s: &Shell<D>) -> Value {
    if !s.model.private() || s.in_burner() {
        return Value::Null;
    }
    json!({ "label": "Close Private Space", "note": "Its tabs, history and website data are deleted.", "call": { "do": "private", "on": false } })
}
