// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Sync through a folder: what syncs, or the folder and passphrase to start or join a set with.

use browser_core::sync;
use serde_json::{Value, json};

use super::rows::{act, acts, block, call, field, form, item, says, with};
use super::{Ctx, text};
use crate::clock::Change;
use crate::data::Platform;
use crate::session::{Out, Session};

const FOLDER: &str = "syncFolder";

fn secret(name: &str, label: &str) -> Value {
    with(field(name, label, "", ""), json!({ "secret": true }))
}

pub(super) fn page<D: Platform>(c: &Ctx<D>) -> Vec<Value> {
    let s = c.s;
    let mut rows = Vec::new();
    let named = |id| s.core.disk.profile(id).map(|p| p.name).unwrap_or_default();
    if D::private_process() || s.model.private() {
        rows.push(says("private", "muted", "A private space does not sync."));
    } else if let Some(config) = s.syncing() {
        rows.push(item("synced", &format!("Syncing {}", named(config.profile)), s.sync.name.as_deref().unwrap_or_default(), Vec::new()));
        let status = if s.sync.running { "Syncing…".to_owned() } else { sync::status_line(&s.core.disk, browser_core::now()) };
        rows.push(says("status", "muted", &status));
        let now = with(act("Sync Now", call("syncNow", json!({}))), json!({ "main": true, "enabled": !s.sync.running }));
        rows.push(acts("sync", "", "", vec![act("Turn Off", call("syncOff", json!({}))), now]));
    } else if let Some(profile) = s.sync_profile() {
        let choose = act("Choose Folder…", call("pickSyncFolder", json!({})));
        rows.push(item("folder", &format!("Sync {}", named(profile)), s.sync.picked().unwrap_or("No folder chosen"), vec![choose]));
        let note = if s.sync.running { "Making the key…" } else { "Join a set another device made in this folder with its passphrase." };
        let fields = vec![secret("passphrase", "Passphrase"), secret("again", "Passphrase again, for a new sync set")];
        let start = |label: &str, join: bool| with(act(label, call("syncOn", json!({ "join": join }))), json!({ "enabled": !s.sync.running }));
        rows.push(form("syncOn", "", note, fields, vec![start("Join", true), with(start("Start New", false), json!({ "main": true }))]));
    }
    rows.extend(s.sync.error.as_ref().map(|why| says("error", "warning", why)));
    vec![block("", sync::ABOUT, rows), block("", sync::NEVER, Vec::new())]
}

pub(super) fn run<D: Platform>(session: &mut Session<D>, name: &str, args: &Value) -> Option<Out> {
    let s = &mut session.shell;
    let mut out = Out::of(Change::Data);
    let done = match name {
        "pickSyncFolder" => {
            let may = s.may_pick_sync_folder();
            if may.is_ok() {
                out = out.ask(json!({ "do": "pickFolder", "call": call(FOLDER, json!({})) }));
            }
            may
        }
        FOLDER => s.pick_sync_folder(text(args, "folder").to_owned()),
        "syncOn" => {
            let started = s.turn_sync_on(text(args, "passphrase").to_owned(), text(args, "again"), args["join"] == true);
            out.result = json!({ "clear": started.is_ok() });
            started
        }
        "syncOff" => s.turn_sync_off(),
        "syncNow" => {
            s.sync_now();
            Ok(())
        }
        _ => return None,
    };
    s.settings.report("sync", done, "");
    Some(out)
}
