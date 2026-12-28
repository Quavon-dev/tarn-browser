// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::profiles;
use serde_json::{Value, json};
use shield::ShieldLevel;

use crate::data::Platform;
use crate::shell::Shell;

/// The question a command needs answered before it runs: `Session` answers it with this
/// until it comes with `"confirmed": true`.
pub(crate) fn question<D: Platform>(s: &Shell<D>, call: &Value) -> Option<Value> {
    let text = |name: &str| call[name].as_str().unwrap_or_default();
    match (text("do"), text("key")) {
        ("choose", "level") => {
            let profile = s.shield_wipes_data(ShieldLevel::parse(text("level"))?)?;
            Some(ask(profiles::lockdown_question(&profile), profiles::LOCKDOWN_WIPE, "Use Lockdown"))
        }
        ("setup", _) => {
            let profile = s.shield_wipes_data(crate::setup_scenes::level(call)?)?;
            Some(ask(profiles::lockdown_question(&profile), profiles::LOCKDOWN_WIPE, "Use Lockdown"))
        }
        ("siteClear", _) => {
            let host = browser_core::command::bounded_host(&s.active_host()?);
            let detail = "Its cookies, storage and caches are deleted, with the elements you hid there and any certificate you trusted. You may be signed out.";
            Some(ask(format!("Clear what {host} stored?"), detail, "Clear"))
        }
        ("assistant", _) => crate::assistant::question(s, call),
        ("panelAct", _) => crate::panels::question(s, call).map(|(title, detail, act)| ask(title, detail, act)),
        ("sidebarCommand", _) => crate::tablet::question(s, call).map(|(title, detail, act)| ask(title, detail, act)),
        ("setting", _) => crate::settings_pages::question(s, call),
        _ => None,
    }
}

pub(crate) fn ask(title: String, detail: &str, act: &str) -> Value {
    json!({ "title": title, "detail": detail, "act": act, "danger": true, "secure": false })
}
