// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! General, About Tarn and the licences of what Tarn is built from.

use std::sync::LazyLock;

use browser_core::calendar;
use browser_core::licences::{self, Section};
use browser_core::settings_layout::Fold;
use serde_json::{Value, json};

use super::rows::{self, act, acts, block, call, field, form, opens, says};
use super::{Ctx, Open, fold_row, profiles, show};
use crate::clock::Change;
use crate::data::Platform;
use crate::session::{Out, Session};

#[cfg(not(target_os = "ios"))]
const LICENCES_TEXT: &str = include_str!("../../../../packaging/third-party-licenses-android.txt");
#[cfg(target_os = "ios")]
const LICENCES_TEXT: &str = include_str!("../../../../packaging/third-party-licenses-ios.txt");

static LICENCES: LazyLock<Vec<Section>> = LazyLock::new(|| licences::sections(LICENCES_TEXT));

pub(super) fn general<D: Platform>(c: &Ctx<D>) -> Vec<Value> {
    let mut blocks = profiles::overview(c);
    if c.s.calendar_offered() {
        let label = if c.s.sidebar_layout { calendar::LABEL } else { calendar::START_LABEL };
        let row = rows::switch("calendar", label, calendar::NOTE, c.s.calendar_on(), |on| call("calendar", json!({ "on": on })));
        blocks.push(block("", "", vec![row]));
    }
    blocks.push(block(
        "Tarn",
        "",
        vec![
            rows::runs("setup", "Set Up Tarn Again…", "", "sparkles", call("setup", json!({}))),
            rows::with(fold_row(Fold::About, "about", None), json!({ "glyph": "info" })),
        ],
    ));
    blocks
}

pub(super) fn page() -> Vec<Value> {
    let link = |label: &str, url: &str| act(label, json!({ "do": "open", "text": url, "new": true }));
    vec![
        block(
            "",
            "",
            vec![acts(
                "about",
                "Tarn",
                &format!("Version {}", browser_core::VERSION),
                vec![
                    link(browser_core::LICENCE, browser_core::LICENCE_URL),
                    link("Source code", browser_core::SOURCE_URL),
                    link("Privacy notice", browser_core::PRIVACY_URL),
                    link("Imprint", browser_core::IMPRINT_URL),
                ],
            )],
        ),
        block("", "", vec![opens("licences", "Open-source licences", "", "licences")]),
    ]
}

pub(super) fn licences(open: &Open) -> Vec<Value> {
    let query = open.draft("licences", "query").unwrap_or_default();
    let search = rows::with(field("query", "Search licences", query, "Search licences"), json!({ "live": true }));
    let found = licences::matching(&LICENCES, query);
    vec![
        block("", "The software Tarn is built from and its licences, as shipped with this version.", vec![form("licences", "", "", vec![search], Vec::new())]),
        block("", "", found.into_iter().map(|(ix, s)| opens(&format!("licence:{ix}"), &s.title, "", &format!("licence:{ix}"))).collect()),
    ]
}

pub(super) fn licence(ix: &str) -> Vec<Value> {
    let section = ix.parse::<usize>().ok().and_then(|ix| LICENCES.get(ix));
    section.map(|s| block(&s.title, "", vec![says("licence", "text", &s.body)])).into_iter().collect()
}

pub(super) fn run<D: Platform>(session: &mut Session<D>, name: &str, args: &Value) -> Option<Out> {
    Some(match name {
        "setup" => Out::of(Change::Screen).ask(show("setup")),
        "calendar" => session.done(|s| s.set_calendar(args["on"] == true)),
        _ => return None,
    })
}
