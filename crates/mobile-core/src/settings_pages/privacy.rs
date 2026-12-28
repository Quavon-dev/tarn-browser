// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Privacy & Shield: what is blocked, what is set for single sites and what Tarn asks on its own.

use browser_core::command::bounded_host;
use browser_core::permissions::SitePermission;
use browser_core::prefs;
use browser_core::settings::{SITE_SCRIPTS, SITE_SCRIPTS_NOTE};
use browser_core::settings_layout::{self as layout, Connection, Connections, Fold, SiteSection};
use browser_core::theme_fetch::{DOWNLOADS_SETTING, downloads_on};
use browser_core::toast::Tone;
use serde_json::{Value, json};
use shield::ShieldLevel;

use super::browsing::setting;
use super::rows::{self, act, block, call, item, option, says, small};
use super::{Ctx, asks, done, fold_row, text};
use crate::data::Platform;
use crate::session::{Out, Session};
use crate::shell::FILTER_SWITCHES;

const SAFE_BROWSING_NOTE: &str = if cfg!(target_os = "android") {
    "Malware also turns on Google Safe Browsing, which sees shortened hashes of the addresses you visit."
} else {
    "Malware also turns on Apple's fraudulent-website check, which relays Google Safe Browsing and sees shortened hashes of the addresses you visit."
};

/// The profile's Shield levels; `confirm::question` asks before Lockdown deletes its site data.
pub(super) fn levels<D: Platform>(c: &Ctx<D>) -> Value {
    let now = c.s.default_level();
    let level = |level: ShieldLevel| {
        option(browser_core::shield_card::motto(level).0, level == now, json!({ "do": "choose", "key": "level", "level": level.as_str() }))
    };
    let options = [ShieldLevel::Standard, ShieldLevel::Strict, ShieldLevel::Lockdown].map(level);
    rows::with(rows::choice("level", "Shield level", browser_core::shield_card::motto(now).1, options.into()), json!({ "words": "protection" }))
}

pub(super) fn page<D: Platform>(c: &Ctx<D>) -> Vec<Value> {
    let s = c.s;
    let on = FILTER_SWITCHES.iter().filter(|(key, _, _)| s.filter_switch(key)).count();
    let set = s.site_overrides().len() + s.permissions().len() + s.cert_exceptions().len() + s.space_rule_rows().len();
    vec![
        block("", &s.levels_note(), vec![levels(c)]),
        block(
            "",
            "",
            vec![
                rows::with(
                    fold_row(Fold::Blocking, "blocking", None),
                    json!({ "note": layout::blocking_summary(on, FILTER_SWITCHES.len()), "glyph": "shield-check" }),
                ),
                rows::with(fold_row(Fold::Sites, "sites", None), json!({ "note": layout::sites_summary(set), "glyph": "globe" })),
                rows::with(fold_row(Fold::Connections, "connections", None), json!({ "glyph": "link" })),
            ],
        ),
        block("Your data", "", vec![rows::runs("clear", "Clear Browsing Data…", "", "trash", call("clearData", json!({})))]),
    ]
}

pub(super) fn blocking<D: Platform>(c: &Ctx<D>) -> Vec<Value> {
    let lists =
        FILTER_SWITCHES.iter().map(|(key, name, _)| rows::switch(key, name, "", c.s.filter_switch(key), |on| json!({ "do": "set", "key": key, "on": on })));
    let card = browser_core::onboarding::privacy::choice(prefs::SHIELD_SITES).map(|choice| c.switch(choice.switch, choice.name, choice.note));
    vec![
        block("Filter lists", "Shield's built-in rules always apply. Nothing is accepted or refused for you.", lists.collect()),
        block("", "", vec![says("lists", "muted", c.s.lists_note()), says("safe", "muted", SAFE_BROWSING_NOTE)]),
        block("Shield card", "", card.into_iter().collect()),
    ]
}

/// Rows, or what an empty list says.
fn listed(rows: Vec<Value>, key: &str, empty: &str) -> Vec<Value> {
    if rows.is_empty() { vec![says(key, "muted", empty)] } else { rows }
}

fn answer(p: &SitePermission) -> Value {
    let set = |to: &str| call("permission", json!({ "origin": p.origin, "kind": p.kind, "to": to }));
    let forget = small("trash", format!("Forget {} for {}", p.label, p.site), set("ask"));
    let options = vec![option("Allow", p.allowed, set("allow")), option("Block", !p.allowed, set("block"))];
    rows::with(item(&format!("answer:{}:{}", p.origin, p.kind), &p.site, &p.label, vec![forget]), json!({ "options": options }))
}

pub(super) fn sites<D: Platform>(c: &Ctx<D>) -> Vec<Value> {
    let s = c.s;
    let overrides = s.site_overrides().into_iter().map(|(host, level)| {
        let name = engine::view_policy::title(&host);
        item(
            &format!("level:{host}"),
            &name,
            level.label(),
            vec![small("trash", format!("Remove the override for {name}"), call("override", json!({ "host": host })))],
        )
    });
    let certificates: Vec<Value> = s
        .cert_exceptions()
        .iter()
        .map(|e| {
            let site = bounded_host(&if e.port == 443 { e.host.clone() } else { format!("{}:{}", e.host, e.port) });
            let print = format!("SHA-256 {}…", e.fingerprint.get(..16).unwrap_or(&e.fingerprint).to_ascii_uppercase());
            let remove = small("trash", format!("Remove the certificate of {site}"), call("certificate", json!({ "host": e.host, "port": e.port })));
            item(&format!("certificate:{}:{}", e.host, e.port), &site, &print, vec![remove])
        })
        .collect();
    let rules = s.space_rule_rows().into_iter().map(|(id, host, space)| {
        item(
            &format!("rule:{id}"),
            &host,
            &format!("Opens in {space}"),
            vec![small("trash", format!("Remove the rule for {host}"), call("rule", json!({ "id": id })))],
        )
    });
    let undone = |hosts: Vec<String>, name: &'static str, does: &'static str| -> Vec<Value> {
        hosts.into_iter().map(|host| item(&format!("{name}:{host}"), &bounded_host(&host), "", vec![act(does, call(name, json!({ "host": host })))])).collect()
    };
    let (paused, muted) = (undone(s.paused_sites(), "resume", "Turn On"), undone(s.muted_sites(), "unmute", "Unmute"));
    let mut blocks = vec![
        block("", "", vec![setting(SITE_SCRIPTS, "Site scripts", SITE_SCRIPTS_NOTE, s.site_scripts_on())]),
        block(
            SiteSection::Overrides.title(),
            "Shield levels you set for single sites.",
            listed(overrides.collect(), "overrides", "No site overrides. Set one with the Shield button in the address bar."),
        ),
        block(
            "Site answers",
            "A site you forget asks again next time; Lockdown sites never ask.",
            listed(s.permissions().iter().map(answer).collect(), "answers", "No site has asked yet. Answers you remember show here."),
        ),
    ];
    if !certificates.is_empty() {
        blocks.push(block(
            SiteSection::Certificates.title(),
            "Certificates you trusted on a certificate error page. These sites show as not secure; one you remove shows the error page again.",
            certificates,
        ));
    }
    blocks.push(block(
        SiteSection::SpaceRules.title(),
        "",
        listed(rules.collect(), "rules", "No rules. “Always open in” in a site's settings sends its new tabs to a space."),
    ));
    if !paused.is_empty() {
        blocks.push(block(SiteSection::Paused.title(), "Dangerous sites stay blocked there.", paused));
    }
    if !muted.is_empty() {
        blocks.push(block("Muted sites", "Sites whose sound stays off in this profile.", muted));
    }
    blocks
}

pub(super) fn connections<D: Platform>(c: &Ctx<D>) -> Vec<Value> {
    let s = c.s;
    let mut blocks = Vec::new();
    if shield::update::configured() && !D::private_process() {
        let key = shield::update::SETTING;
        let turn = |on| json!({ "do": "set", "key": key, "on": on });
        let row = rows::switch(key, "Download filter-list updates", crate::filters::UPDATES_NOTE, s.filter_updates(), turn);
        blocks.push(block("Filter-list updates", &s.filter_status(), vec![row]));
    }
    let listed = layout::connections(&Connections { filters: "", updates: None, translation: false });
    let downloads = listed.into_iter().find(|c| c.connection == Connection::Downloads);
    blocks.extend(
        downloads.map(|c| {
            block("", "", vec![rows::switch("downloads", c.name, &c.detail, downloads_on(&s.core.disk), |on| call("downloads", json!({ "on": on })))])
        }),
    );
    blocks
}

pub(super) fn question(act: &str) -> Option<Value> {
    (act == "clearData").then(|| asks("Clear browsing data?", "History, downloads list, closed tabs and this profile's website data are removed.", "Clear"))
}

pub(super) fn run<D: Platform>(session: &mut Session<D>, name: &str, args: &Value) -> Option<Out> {
    let host = text(args, "host");
    Some(match name {
        "clearData" => done(session, |s| s.clear_data()),
        "override" => done(session, |s| s.remove_site_override(host)),
        "certificate" => {
            let port = u16::try_from(args["port"].as_u64()?).ok()?;
            done(session, |s| s.remove_cert_exception(host, port))
        }
        "rule" => {
            let id = args["id"].as_i64()?;
            done(session, |s| s.delete_space_rule(id))
        }
        "resume" => done(session, |s| s.set_host_paused(host.to_owned(), false)),
        "unmute" => Out::data(session.shell.step(|s| s.unmute_site(host))),
        "permission" => {
            let answer = match text(args, "to") {
                "allow" => Some(true),
                "block" => Some(false),
                "ask" => None,
                _ => return None,
            };
            let (origin, kind) = (text(args, "origin"), text(args, "kind"));
            session.shell.permissions().iter().find(|p| p.origin == origin && p.kind == kind)?;
            done(session, |s| {
                if let Some((private, profile)) = s.model.profile() {
                    s.core.set_permission(private, profile, origin, kind, answer).ok();
                }
            })
        }
        "downloads" => done(session, |s| {
            if s.core.disk.set_setting(DOWNLOADS_SETTING, if args["on"] == true { "on" } else { "off" }).is_err() {
                s.toast_as(Tone::Warning, prefs::not_saved(DOWNLOADS_SETTING));
            }
        }),
        _ => return None,
    })
}
