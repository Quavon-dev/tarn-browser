// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::page_history::{self, Entry, List};
use browser_core::tabs::TabKey;
use nsh_base::button;
use nsh_core::AccessibilityActionDef;
use nsh_core::prelude::*;
use serde_json::{Value, json};
use tarn_nsh_shared::controls::group;
use tarn_nsh_shared::icons as glyphs;
use tarn_nsh_shared::motion::{Grow, Grows, SCRIM, fade_to, pop_out};

use super::{Screen, Ui, caption, label};
use crate::theme::{ICON, SHEET_WIDTH, TOUCH_TARGET, Theme};

const TILE: f32 = 28.;
const BACK_ACTION: &str = "back-history";
const FORWARD_ACTION: &str = "forward-history";

/// Asks the active tab for its back list, its forward list or (`None`) both; `answered` shows them.
pub(super) fn ask(ui: Ui, back: Option<bool>) {
    let (can_back, can_forward) = ui.read(|s| s.active_page().map_or((false, false), |p| (p.back, p.forward)));
    let sides: Vec<bool> =
        [(true, can_back), (false, can_forward)].into_iter().filter(|(side, can)| *can && back.is_none_or(|b| b == *side)).map(|(side, _)| side).collect();
    if sides.is_empty() {
        return;
    }
    tarn_nsh_shared::haptics::play(browser_core::haptics::Event::LongPress);
    ui.page_history.set(None);
    ui.asked_history.set(sides.len());
    ui.act_on_screen(|s| sides.iter().flat_map(|back| s.active_command(page_history::READ, json!({ "back": back }))).collect());
}

/// Adds a side a web view answered with, and opens the sheet once every side asked for is in,
/// while its tab is still the one shown.
pub(super) fn answered(ui: Ui, key: TabKey, data: &Value) {
    let Some((back, items)) = page_history::parse(data) else { return };
    if ui.read(|s| s.model.active) != Some(key) || ui.asked_history.get_untracked() == 0 {
        return;
    }
    let mut list = ui.page_history.get_untracked().filter(|(k, _)| *k == key).map(|(_, l)| l).unwrap_or_default();
    let side = List::one(&items, back);
    if back {
        list.back = side.back
    } else {
        list.forward = side.forward
    }
    ui.page_history.set(Some((key, list.clone())));
    ui.asked_history.set(ui.asked_history.get_untracked() - 1);
    if ui.asked_history.get_untracked() == 0 && !list.is_empty() {
        ui.show(Screen::PageHistory);
    }
}

/// What a long press, a right-click or the screen reader's action on Back (`true`) or Forward
/// does, under that action's name: lists that side.
pub(super) fn hold(ui: Ui, back: bool) -> (&'static str, impl Fn() + Clone + 'static) {
    (page_history::heading(back), move || ask(ui, Some(back)))
}

/// VoiceOver's and TalkBack's way to the lists a long press on the Gestures pill shows.
pub(super) fn actions() -> Vec<AccessibilityActionDef> {
    [(true, BACK_ACTION), (false, FORWARD_ACTION)]
        .map(|(back, name)| AccessibilityActionDef { name: name.into(), label: Some(page_history::heading(back).into()) })
        .to_vec()
}

pub(super) fn act_on(ui: Ui, action: &str) {
    match action {
        BACK_ACTION => ask(ui, Some(true)),
        FORWARD_ACTION => ask(ui, Some(false)),
        _ => {}
    }
}

pub fn sheet(ui: Ui) -> impl IntoElement {
    when(move || ui.screen.get() == Screen::PageHistory, move || panel(ui))
}

fn panel(ui: Ui) -> AnyElement {
    let Some((key, list)) = ui.page_history.get_untracked() else { return view().into_element() };
    let scrim = fade_to(SCRIM);
    let grow = Grow::from_press();
    let close = move || {
        pop_out(scrim, SCRIM, || {});
        grow.leave(move || ui.show(Screen::Browse));
    };
    let one_side = list.back.is_empty() || list.forward.is_empty();
    let heading = if one_side { page_history::heading(!list.back.is_empty()) } else { "Page History" };
    let sections: Vec<AnyElement> = list
        .sections()
        .into_iter()
        .map(|(name, entries)| {
            let rows: Vec<AnyElement> = entries.iter().map(|e| row(ui, key, e.clone(), close).into_element()).collect();
            view().gap_1().children((!one_side).then(|| caption(name).px_4().into_element())).child(group().overflow_hidden().children(rows)).into_element()
        })
        .collect();
    view()
        .absolute()
        .inset_0()
        .z_index(3)
        .justify_end()
        .items_center()
        .child(button().accessibility_label("Close Page History").absolute().inset_0().bg(rgb(0x000000)).bind_motion(&scrim).on_press(close))
        .child(
            view()
                .w_full()
                .max_w(px(SHEET_WIDTH))
                .max_h(relative(0.8))
                .rounded_tl(px(Theme::radius_card()))
                .rounded_tr(px(Theme::radius_card()))
                .bg(Theme::surface)
                .border_1()
                .border_color(Theme::surface_edge)
                .shadow(Theme::elevation(-4., 24.))
                .pb_safe_area_plus(px(12.))
                .grows(grow)
                .child(view().items_center().pt_2().child(view().w(px(36.)).h(px(5.)).rounded_full().bg(Theme::faint)))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .pl_4()
                        .pr_2()
                        .pt_2()
                        .child(label(heading).font_weight(FontWeight::SEMIBOLD).flex_1())
                        .child(tarn_nsh_shared::controls::icon_button(view().child(glyphs::icon(glyphs::CLOSE, ICON)), "Close", close)),
                )
                .child(scroll().flex_shrink(1.).child(view().px_3().pt_2().gap_3().children(sections))),
        )
        .into_element()
}

fn row(ui: Ui, key: TabKey, entry: Entry, close: impl Fn() + Copy + 'static) -> impl IntoElement {
    let icon = ui.read(|s| s.site_icon(entry.url.as_str()));
    let site = browser_core::command::host_of(entry.url.as_str()).unwrap_or_else(|| entry.host.clone());
    let (title, host) = (entry.title.clone(), entry.host.clone());
    button()
        .accessibility_label(entry.accessibility_label())
        .on_press(move || {
            close();
            let args = entry.go_args();
            ui.act_on_screen(move |s| if s.model.active == Some(key) { s.active_command(page_history::GO, args) } else { Vec::new() });
        })
        .flex_row()
        .items_center()
        .gap_3()
        .min_h(px(TOUCH_TARGET + 8.))
        .px_3()
        .border_b_1()
        .border_color(Theme::separator)
        .active(|s| tarn_nsh_shared::motion::pressed(s.bg(Theme::pressed())))
        .child(tarn_nsh_shared::controls::site_tile(icon, &site, TILE))
        .child(view().flex_1().min_w(px(0.)).child(label(title).number_of_lines(1)).child(caption(host).number_of_lines(1)))
}
