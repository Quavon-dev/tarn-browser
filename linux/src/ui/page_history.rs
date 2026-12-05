// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::page_history::{self, Entry, List};
use browser_core::tabs::TabKey;
use nsh_core::prelude::*;
use serde_json::Value;

use super::panels::{heading, popover};
use super::{Panel, Ui, act, read, show, site_tile};
use crate::controls::{group, label, pressable, small, title};

/// Asks the active tab's web view for its back (`true`) or forward list; `answered` shows it.
pub(super) fn ask(ui: Ui, back: bool) {
    act(ui, |b| b.read_history(back));
}

/// Opens the list a web view answered with, if its tab is still the active one.
pub(super) fn answered(ui: Ui, key: TabKey, data: &Value) {
    let Some((back, items)) = page_history::parse(data) else { return };
    if items.is_empty() || read(ui, |b| b.model.active) != Some(Some(key)) {
        return;
    }
    ui.page_history.set(Some((key, back, List::one(&items, back))));
    if ui.panel.get_untracked() != Panel::PageHistory {
        show(ui, Panel::PageHistory);
    }
}

pub(super) fn panel(ui: Ui) -> AnyElement {
    let Some((key, back, list)) = ui.page_history.get_untracked() else { return view().into_element() };
    let rows: Vec<AnyElement> = list.back.into_iter().chain(list.forward).map(|e| row(ui, key, e).into_element()).collect();
    popover().child(heading(ui, title(page_history::heading(back)))).child(group().children(rows)).into_element()
}

fn row(ui: Ui, key: TabKey, entry: Entry) -> impl IntoElement {
    let (name, host) = (entry.title.clone(), entry.host.clone());
    pressable(entry.accessibility_label(), move || {
        show(ui, Panel::None);
        let entry = entry.clone();
        act(ui, move |b| b.go_to_history(key, &entry));
    })
    .flex_row()
    .items_center()
    .gap(px(10.))
    .h(px(44.))
    .px_2()
    .rounded(px(crate::theme::Theme::radius_row()))
    .child(site_tile(ui, &host, 16.))
    .child(view().flex_col().flex_1().min_w(px(0.)).child(label(name).truncate()).child(small(host).truncate()))
}
