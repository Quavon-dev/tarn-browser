// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The sidebar calendar (threat model S36): in the Mac layout's sidebar, and on a phone's start
//! page, where the sidebar's content lives on touch.

use browser_core::calendar::{Access, LABEL, NOTE, PRIVATE, START_LABEL};
use nsh_core::prelude::*;
use store::Id;
use tarn_nsh_shared::controls::{described, switch_row};

use super::{AppShell, Screen, Ui};
use crate::platform::CALENDAR;

fn available() -> bool {
    (CALENDAR.access)() != Access::Unavailable
}

/// The profile shown, outside a private space and a burner tab.
fn profile(s: &AppShell) -> Option<Id> {
    s.model.profile().filter(|(private, _)| !private).map(|(_, id)| id).filter(|_| !s.in_burner())
}

fn shown(ui: Ui) -> Option<Id> {
    ui.read_data(|s| profile(s).filter(|id| browser_core::calendar::shown(&s.core.disk, *id, false)))
}

pub(super) fn on(ui: Ui) -> bool {
    shown(ui).is_some()
}

/// Turns the calendar on or off in the profile shown, asking the system first when it has not.
pub(super) fn set(ui: Ui, on: bool) {
    let result = ui.read(|s| match profile(s) {
        Some(id) => ui.calendar.set(&CALENDAR, &s.core.disk, id, false, on),
        None => Err(PRIVATE),
    });
    if result == Ok(true) {
        ui.calendar.ask(&CALENDAR);
    }
    ui.act(|s| {
        if let Err(notice) = result {
            s.notice = Some(notice.to_owned());
        }
        Vec::new()
    });
}

pub(super) fn section(ui: Ui) -> AnyElement {
    tarn_nsh_shared::calendar::section(
        &CALENDAR,
        ui.calendar,
        move || shown(ui),
        move |url| {
            ui.act(|s| {
                s.new_tab(Some(url.as_str()));
                Vec::new()
            });
            ui.show(Screen::Browse);
        },
    )
}

/// On a phone's start page; the Mac layout shows it in its sidebar instead.
pub(super) fn start(ui: Ui) -> AnyElement {
    when(move || !ui.mac.get(), move || section(ui)).into_element()
}

/// Settings › Appearance › Design: the switch, in a profile outside a private space on a device
/// with a calendar.
pub(super) fn settings_line(ui: Ui) -> AnyElement {
    when(
        move || available() && ui.read_data(|s| profile(s).is_some()),
        move || {
            let name = move || if ui.mac.get() { LABEL } else { START_LABEL };
            described(dynamic(move || Some(switch_row(name(), move || on(ui), move || set(ui, !on(ui))))), NOTE)
        },
    )
    .into_element()
}
