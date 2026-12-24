// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use gpui::{App, Context, Div, InteractiveElement, actions};
use shield::ShieldLevel;

use crate::browser::{Browser, TabKey};
use crate::prefs::Pref;

actions!(tarn, [FillPassword]);

pub fn listen(root: Div, cx: &mut Context<Browser>) -> Div {
    root.on_action(cx.listener(|b, _: &FillPassword, _, _| {
        if let Some(view) = b.active_view() {
            view.focus();
            view.open_passwords();
        }
    }))
}

impl Browser {
    pub(crate) fn offers_logins(&self, key: TabKey, level: Option<ShieldLevel>, cx: &App) -> bool {
        let agent = self.model.agent_profile.is_some() || self.agent_gate.is_some() || crate::agent::gated(key, cx).is_some();
        browser_core::passwords::Tab { enabled: self.pref(Pref::Passwords), private: key.private, agent, level }.offers_logins()
    }

    pub(crate) fn fills_passwords(&self, cx: &App) -> bool {
        cfg!(target_os = "macos")
            && !self.current_is_dev()
            && self.model.active.zip(self.active_view()).is_some_and(|(key, view)| {
                let level = self.level_for_tab(key, view.url().as_ref().map_or("", |u| u.as_str()));
                !view.is_chromium() && self.offers_logins(key, Some(level), cx)
            })
    }
}
