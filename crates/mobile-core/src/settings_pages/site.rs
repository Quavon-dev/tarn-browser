// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A site's own settings, opened from its card: the space its new tabs go to, what is hidden on its
//! pages, and the script and style sheet the user wrote for it.

use browser_core::command::bounded_host;
use browser_core::settings::{site_script_note, site_script_warning};
use browser_core::text::bounded_title;
use browser_core::toast::Tone;
use serde_json::{Value, json};

use super::rows::{act, acts, block, call, field, form, menu, option, says, sends, switch, with};
use super::{Ctx, asks, done, forget, text};
use crate::data::Platform;
use crate::session::{Out, Session};
use crate::shell::Shell;
use store::Id;

pub(super) const CSS: &str = "siteCss";
pub(super) const SCRIPT: &str = "siteScript";
const TEXT: &str = "text";

/// Whether the page in front is one of `host`: the page may have gone on while its settings show.
fn here<D: Platform>(s: &Shell<D>, host: &str) -> bool {
    s.active_host().as_deref() == Some(host)
}

fn hidden(count: usize) -> String {
    match count {
        0 => "No hidden elements on this site.".to_owned(),
        1 => "1 element hidden on this site.".to_owned(),
        n => format!("{n} elements hidden on this site."),
    }
}

pub(super) fn page<D: Platform>(c: &Ctx<D>, host: &str) -> Vec<Value> {
    let s = c.s;
    if !here(s, host) {
        return vec![block("", "", vec![says("gone", "muted", "Open a page of this site to change its settings.")])];
    }
    let to = |act: &str, more: Value| call(act, with(json!({ "host": host }), more));
    let editor = |key: &str, label: &str, note: &str, stored: String, save: &str| {
        let typed = c.open.draft(key, TEXT).map_or(stored, str::to_owned);
        let lines = with(field(TEXT, label, &typed, ""), json!({ "lines": true }));
        form(key, "", note, vec![lines], vec![sends(save, to(key, json!({})))])
    };
    let mut blocks = Vec::new();
    if let Some(rule) = s.site_rule() {
        let any = option("Any space", rule.space.is_none(), to("siteSpace", json!({ "ix": null })));
        let spaces = rule.choices.iter().map(|(ix, name)| option(&bounded_title(name), rule.space == Some(*ix), to("siteSpace", json!({ "ix": ix }))));
        let options = std::iter::once(any).chain(spaces).collect();
        blocks.push(block("", "", vec![menu("space", "Always open in", "New tabs of this site open in this space.", options)]));
    }
    let zaps = s.site_zaps();
    let show = (zaps > 0).then(|| act("Show All", to("siteShowAll", json!({}))));
    blocks.push(block("Hidden elements", "", vec![acts("hidden", "", &hidden(zaps), show.into_iter().collect())]));
    if !s.model.private() {
        let script = s.site_script();
        let mut rows = Vec::new();
        if let Some(script) = &script {
            rows.push(switch("siteScriptOn", "Run this site's script", "", script.enabled, |on| to("siteScriptOn", json!({ "on": on }))));
        }
        let note = match s.site_scripts_on() {
            true => site_script_note(true, script.as_ref(), &bounded_host(host)),
            false => "Site scripts are off. Turn them on in Settings › Privacy & Shield › Sites.".to_owned(),
        };
        rows.push(editor(SCRIPT, "Site script", &note, script.map(|s| s.js).unwrap_or_default(), "Save Script"));
        blocks.push(block("Site script", "", rows));
    }
    blocks.push(block("Site CSS", "", vec![editor(CSS, "Site CSS", "A style sheet of yours for this site only.", s.site_css(), "Save CSS")]));
    blocks
}

/// Whether `profile` has something saved for `host` in the form `key`.
pub(super) fn stored<D: Platform>(s: &Shell<D>, profile: Option<(bool, Id)>, host: &str, key: &str) -> bool {
    profile.is_some_and(|(private, id)| match key {
        SCRIPT => !private && s.core.disk.site_script_for(id, host).is_ok_and(|script| script.is_some()),
        _ => s.core.store(private).site_css_for(id, host).is_ok_and(|css| !css.is_empty()),
    })
}

pub(super) fn question<D: Platform>(s: &Shell<D>, name: &str, args: &Value) -> Option<Value> {
    let host = text(args, "host");
    (name == "siteScriptOn" && args["on"] == true && here(s, host)).then(|| {
        let host = bounded_host(host);
        with(asks(format!("Turn on the script for {host}?"), &site_script_warning(&host), "Turn On"), json!({ "danger": false, "secure": true }))
    })
}

pub(super) fn run<D: Platform>(session: &mut Session<D>, name: &str, args: &Value) -> Option<Out> {
    if !matches!(name, "siteSpace" | "siteShowAll" | "siteScriptOn" | SCRIPT | CSS) {
        return None;
    }
    let host = text(args, "host");
    if !here(&session.shell, host) {
        return Some(Out::default());
    }
    let typed = session.settings.as_ref().and_then(|open| open.draft(name, TEXT)).map(str::to_owned);
    let mut saved = false;
    let out = done(session, |s| match name {
        "siteSpace" => _ = s.set_site_rule(args["ix"].as_u64().map(|ix| ix as usize)),
        "siteShowAll" => s.clear_site_zaps(),
        "siteScriptOn" => s.set_site_script_enabled(host, args["on"] == true),
        SCRIPT if typed.as_deref().is_some_and(|js| s.save_site_script(js)) => {
            saved = true;
            s.toast_as(Tone::Success, "Site script saved".into());
        }
        CSS if typed.as_deref().is_some_and(|css| s.set_site_css(css)) => {
            saved = true;
            s.toast_as(Tone::Success, "Site CSS saved".into());
        }
        _ => {}
    });
    if saved {
        forget(session, name);
    }
    Some(out)
}
