// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use gpui::{App, Context, Div, InteractiveElement, actions};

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
    pub(crate) fn offers_logins(&self, key: TabKey, cx: &App) -> bool {
        let agent = self.model.agent_profile.is_some() || self.agent_gate.is_some() || crate::agent::gated(key, cx).is_some();
        browser_core::passwords::Tab { enabled: self.pref(Pref::Passwords), private: key.private, agent }.offers_logins()
    }

    pub(crate) fn fills_passwords(&self, cx: &App) -> bool {
        cfg!(target_os = "macos")
            && !self.current_is_dev()
            && self.model.active.is_some_and(|key| self.offers_logins(key, cx))
            && self.active_view().is_some_and(|view| !view.is_chromium())
    }
}
