// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tabs, Search and Developer.

use browser_core::closed::{ARCHIVE_AFTER, archive_after_index};
use browser_core::command::ENGINES;
use browser_core::prefs;
use browser_core::settings::{
    self, LIVE_TABS, LIVE_TABS_DEFAULT, LIVE_TABS_KEY, SEARCH_SHORTCUTS, SEARCH_SHORTCUTS_NOTE, SLEEP_AFTER_DEFAULT, SLEEP_AFTER_KEY, SUGGESTIONS,
    SUGGESTIONS_NOTE, sleep_after_options,
};
use browser_core::settings_layout::{Fold, fold_info};
use serde_json::{Value, json};

use super::rows::{self, act, acts, block, call, choice, option};
use super::{Ctx, done, index, show, text};
use crate::clock::Change;
use crate::data::Platform;
use crate::scripts::{HISTORY_TEXT, SORT_DOWNLOADS};
use crate::session::{Out, Session};
use crate::shell::Shell;

const LOCALHOST_NOTE: &str =
    "A link to this device opens like a typed address and may lead elsewhere on your network. Off: Tarn refuses it. Applies to every profile.";

/// The settings kept as "on" or "off" that a row may turn.
const SETTINGS: [&str; 6] = [SUGGESTIONS, SEARCH_SHORTCUTS, HISTORY_TEXT, SORT_DOWNLOADS, settings::SITE_SCRIPTS, devkit::SETTING];

pub(super) fn setting(key: &str, label: &str, note: &str, on: bool) -> Value {
    rows::switch(key, label, note, on, |on| call("set", json!({ "key": key, "on": on })))
}

fn tab_choice<D: Platform>(c: &Ctx<D>, key: &str, label: &str, note: &str, names: &[&str], default: usize) -> Value {
    let now = settings::choice(&c.s.core.disk, key, names, default);
    choice(key, label, note, names.iter().enumerate().map(|(ix, name)| option(name, ix == now, call("tabs", json!({ "key": key, "ix": ix })))).collect())
}

pub(super) fn tabs<D: Platform>(c: &Ctx<D>) -> Vec<Value> {
    let archive = archive_after_index(&c.s.core.disk);
    let archived = ARCHIVE_AFTER.iter().enumerate().map(|(ix, (name, _))| option(name, ix == archive, call("archive", json!({ "ix": ix })))).collect();
    let mut blocks = vec![
        block(
            "Memory",
            "Sleeping tabs reload when you return; pinned tabs, tiles and tabs playing media stay awake.",
            vec![
                tab_choice(c, LIVE_TABS_KEY, "Tabs kept awake", "Fewer saves memory.", &LIVE_TABS, LIVE_TABS_DEFAULT),
                tab_choice(
                    c,
                    SLEEP_AFTER_KEY,
                    "Sleep background tabs after",
                    "Sooner when memory is short or the device saves power.",
                    &sleep_after_options(),
                    SLEEP_AFTER_DEFAULT,
                ),
                choice("archive", "Close unused tabs after", "Clean Up and this choice move them to the Archived Tabs bookmarks.", archived),
            ],
        ),
        block(
            "Opening and closing",
            "",
            vec![
                c.sides(prefs::NEW_TAB_START_PAGE, "New tab opens", "", [("Address bar", false), ("Empty tab", true)]),
                c.sides(prefs::CLOSE_SELECTS_PREVIOUS, "After closing a tab", "", [("Next tab", false), ("Previous tab", true)]),
            ],
        ),
    ];
    if crate::device::PICTURE_IN_PICTURE {
        let note = "A playing video floats while you are in another tab. Only a video playing with sound; it goes back into its page when you return.";
        blocks.push(block("", "", vec![c.switch(prefs::AUTO_PICTURE_IN_PICTURE, "Picture in Picture when switching tabs", note)]));
    }
    blocks
}

pub(super) fn search<D: Platform>(c: &Ctx<D>) -> Vec<Value> {
    let s = c.s;
    let engines =
        ENGINES.iter().enumerate().map(|(ix, e)| option(e.name, ix == s.search_engine(), json!({ "do": "choose", "key": "engine", "ix": ix }))).collect();
    let text_note = "Keeps up to 4 KB of each page's text on this device for History search. Never in a private space; turning it off deletes it.";
    let sort_note = "Images, Videos, Audio, Documents, Archives and Installers inside Downloads.";
    let mut blocks = vec![
        block("Search engine", "", vec![rows::menu("engine", "Search engine", "", engines)]),
        block("Suggestions", "", vec![setting(SUGGESTIONS, "Suggest open tabs and history", SUGGESTIONS_NOTE, s.suggesting())]),
        block(
            fold_info(Fold::SearchMore).title,
            "",
            vec![
                setting(HISTORY_TEXT, "Search the text of visited pages", text_note, s.setting_on(HISTORY_TEXT)),
                setting(SEARCH_SHORTCUTS, "Search shortcuts", SEARCH_SHORTCUTS_NOTE, s.search_shortcuts()),
            ],
        ),
    ];
    if crate::device::RECEIVES_LINKS {
        let (note, more) = prefs::MINI_WINDOW_NOTE;
        let [mini, tab] = prefs::MINI_WINDOW_CHOICES;
        let mini =
            s.mini_windows.then(|| c.sides(prefs::MINI_WINDOW, "Open links from other apps in", &format!("{note} {more}"), [(mini, true), (tab, false)]));
        let localhost = c.switch(prefs::LOCALHOST_FROM_APPS_MOBILE, "Open localhost links from other apps", LOCALHOST_NOTE);
        blocks.push(block(fold_info(Fold::Links).title, "", mini.into_iter().chain([localhost]).collect()));
    }
    blocks.push(block(
        fold_info(Fold::Downloads).title,
        "",
        vec![setting(SORT_DOWNLOADS, "Sort downloads into folders", sort_note, s.setting_on(SORT_DOWNLOADS))],
    ));
    blocks
}

pub(super) fn developer<D: Platform>(c: &Ctx<D>) -> Vec<Value> {
    let s = c.s;
    let android = cfg!(target_os = "android");
    let inspector = if android {
        "Lets Chrome's DevTools on a connected computer inspect pages. Never while a page is at Lockdown."
    } else {
        "Lets Safari's Web Inspector on a connected Mac inspect pages. Never on Lockdown pages."
    };
    let mut tools = vec![setting(devkit::SETTING, "Web Inspector", inspector, s.developer())];
    if !android {
        tools.push(c.switch(
            browser_core::devtools::LOCAL_PAGES,
            "Developer tools on local pages",
            "Lets Safari's Web Inspector inspect pages on localhost, 127.0.0.1 and ::1 in any profile, never in a private space or at Lockdown.",
        ));
    }
    let profile = if s.has_dev_profile() { "Open Developer Profile" } else { "Create Developer Profile" };
    let servers = s.local_servers.as_deref();
    let ports = servers.unwrap_or_default().iter().map(|port| act(format!("localhost:{port}"), call("server", json!({ "port": port }))));
    vec![
        block("", "", tools),
        block("", "", vec![rows::runs("profile", profile, "A separate profile where Web Inspector is always on.", "code", call("devProfile", json!({})))]),
        block(
            "",
            "With Web Inspector on, Tarn also shows JSON pages as a tree, and lists servers on common dev ports (3000, 5173, 8080 and others) here and on the start page.",
            vec![acts(
                "servers",
                servers.map_or("Local servers", |found| devkit::localhost::heading(Some(found))),
                "",
                ports.chain([act("Refresh", call("servers", json!({})))]).collect(),
            )],
        ),
    ]
}

pub(super) fn look_for_servers<D: Platform>(s: &mut Shell<D>) {
    s.local_servers = None;
    s.probing_servers = true;
    s.off_thread(|| {
        let ports = devkit::localhost::open_dev_ports();
        move |s: &mut Shell<D>| {
            s.local_servers = Some(ports);
            s.probing_servers = false;
        }
    });
}

/// Looks for local servers once a start page that lists them is on screen.
pub(crate) fn follow_servers<D: Platform>(s: &mut Shell<D>) {
    if crate::state::empty(s) && s.measures() && s.local_servers.is_none() && !s.probing_servers {
        look_for_servers(s);
    }
}

/// The local servers a start page lists while Web Inspector is on.
pub(crate) fn servers<D: Platform>(s: &Shell<D>) -> Option<Value> {
    let found = s.local_servers.as_deref();
    let ports = found.unwrap_or_default().iter().map(|port| act(format!("localhost:{port}"), call("server", json!({ "port": port }))));
    let refresh = act("Refresh", call("servers", json!({})));
    s.measures().then(|| json!({ "title": devkit::localhost::heading(found), "acts": ports.chain([refresh]).collect::<Vec<_>>() }))
}

pub(super) fn run<D: Platform>(session: &mut Session<D>, name: &str, args: &Value) -> Option<Out> {
    let (key, on, ix) = (text(args, "key"), args["on"] == true, index(args, "ix"));
    Some(match name {
        "set" => {
            let key = SETTINGS.into_iter().find(|k| *k == key)?;
            Out::data(session.shell.step(|s| s.set_setting_on(key, on)))
        }
        "tabs" => {
            let sleep = sleep_after_options();
            let (key, name) = match key {
                LIVE_TABS_KEY => (LIVE_TABS_KEY, *LIVE_TABS.get(ix)?),
                SLEEP_AFTER_KEY => (SLEEP_AFTER_KEY, *sleep.get(ix)?),
                _ => return None,
            };
            Out::data(session.shell.step(|s| s.set_tab_choice(key, name)))
        }
        "archive" => done(session, |s| s.set_archive_after(ix)),
        "devProfile" => done(session, |s| s.open_dev_profile()).ask(show("page")),
        "server" => {
            let port = session.shell.local_servers.iter().flatten().copied().find(|port| args["port"] == *port)?;
            done(session, |s| s.open_local_server(port)).ask(show("page"))
        }
        "servers" => {
            look_for_servers(&mut session.shell);
            Out::of(Change::Screen)
        }
        _ => return None,
    })
}
