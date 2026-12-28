// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Keyboard Shortcuts: the keys in use, each with a page that takes new ones.

use browser_core::shortcuts::{self, Action};
use serde_json::{Value, json};

use super::rows::{act, acts, block, call, field, form, item, opens, saves, small, with};
use super::{Ctx, back, forget, text};
use crate::clock::Change;
use crate::data::Platform;
use crate::keys::{self, Keys};
use crate::session::{Out, Session};
use crate::shell::Shell;

const PAGE: &str = "shortcut:";
pub(super) const FORM: &str = "shortcut";
const KEYS: &str = "keys";

fn action_of(keys: &Keys, id: &str) -> Option<(&'static str, Action)> {
    shortcuts::rebindable(keys).find(|(_, action)| action.setting_key() == id)
}

fn note(keys: &Keys) -> String {
    format!("Shortcuts work with a hardware keyboard. To change one, type its new keys as words, such as {}.", keys.example())
}

pub(super) fn page<D: Platform>(c: &Ctx<D>) -> Vec<Value> {
    let keys = keys::of(c.s);
    let stored = shortcuts::stored(&c.s.core.disk);
    let own = |action: Action| stored.contains_key(&action.setting_key());
    let mut blocks = vec![block("", &note(&keys), Vec::new())];
    for (title, rows) in keys.list(&stored) {
        let rows = rows.into_iter().map(|(label, shown)| match shortcuts::rebindable(&keys).find(|(name, _)| *name == label) {
            Some((_, action)) => {
                let id = action.setting_key();
                let reset = own(action).then(|| small("undo-2", format!("Reset {label}"), call("resetShortcut", json!({ "id": id }))));
                let page = format!("{PAGE}{id}");
                with(opens(&page, label, "", &page), json!({ "value": shown, "acts": reset.into_iter().collect::<Vec<_>>() }))
            }
            None => item(label, label, &shown, Vec::new()),
        });
        blocks.push(block(title, "", rows.collect()));
    }
    if shortcuts::rebindable(&keys).any(|(_, action)| own(action)) {
        blocks.push(block("", "", vec![acts("resetAll", "", "", vec![act("Reset All", call("resetShortcut", json!({ "id": null })))])]));
    }
    blocks
}

pub(super) fn title<D: Platform>(s: &Shell<D>, id: &str) -> String {
    action_of(&keys::of(s), id).map_or("Keyboard Shortcuts", |(label, _)| label).to_owned()
}

pub(super) fn one<D: Platform>(c: &Ctx<D>, id: &str) -> Vec<Value> {
    let keys = keys::of(c.s);
    let Some((_, action)) = action_of(&keys, id) else { return Vec::new() };
    let map = shortcuts::keymap(&keys, &shortcuts::stored(&c.s.core.disk));
    let now = map.iter().find(|(_, a)| *a == action).map(|(shown, _)| format!("Now {}.", shortcuts::Keystrokes::display(&keys, shown)));
    let typed = field(KEYS, "New keys", c.open.draft(FORM, KEYS).unwrap_or_default(), keys.example());
    let save = saves(FORM, "Save", call("saveShortcut", json!({ "id": id })));
    vec![block("", &note(&keys), vec![form(FORM, "", &now.unwrap_or_default(), vec![typed], vec![save])])]
}

pub(super) fn run<D: Platform>(session: &mut Session<D>, page: &str, name: &str, args: &Value) -> Option<Out> {
    let saves = match name {
        "saveShortcut" => true,
        "resetShortcut" => false,
        _ => return None,
    };
    let keys = keys::of(&session.shell);
    let action = match args["id"].is_null() {
        true => None,
        false => Some(action_of(&keys, text(args, "id"))?.1),
    };
    let typed = session.settings.as_ref().and_then(|open| open.draft(FORM, KEYS)).unwrap_or_default().to_owned();
    let disk = &session.shell.core.disk;
    let result = if saves { shortcuts::save(&keys, disk, action?, &typed) } else { shortcuts::reset(&keys, disk, action) };
    let saved = result.is_ok();
    session.shell.settings.report(page, result, "");
    let out = Out::of(Change::Data);
    if !(saves && saved) {
        return Some(out);
    }
    forget(session, FORM);
    Some(back(out))
}
