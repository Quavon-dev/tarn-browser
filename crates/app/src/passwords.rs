// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use gpui::{Context, Div, InteractiveElement, actions};

use crate::browser::Browser;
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
    pub(crate) fn fills_passwords(&self) -> bool {
        cfg!(target_os = "macos")
            && self.pref(Pref::Passwords)
            && self.model.agent_profile.is_none()
            && self.agent_gate.is_none()
            && self.active_view().is_some_and(|view| !view.is_chromium())
    }
}
