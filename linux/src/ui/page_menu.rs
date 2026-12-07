// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use nsh_core::prelude::*;
use tarn_nsh_shared::motion;

use super::panels::{capitalised, heading, menu_row, popover};
use super::tools::Command;
use super::{Panel, Ui, show, site_tile};
use crate::controls::{group, icon_button, small, title};
use crate::icons;
use crate::shortcuts::Action;
use crate::theme::Theme;

const TILE_HEIGHT: f32 = 58.;
const FAVICON: f32 = 28.;
const DISABLED: f32 = 0.35;

pub(super) fn top(ui: Ui, name: &str) -> View {
    let (host, article, shield) = ui.snap.with_untracked(|s| (s.host.clone(), s.article, capitalised(&s.level)));
    let site = !host.is_empty();
    let shown = host.trim_start_matches("www.").to_owned();
    let names = view()
        .flex_col()
        .flex_1()
        .min_w(px(0.))
        .child(title(name.to_owned()).truncate())
        .children((site && shown != name).then(|| small(shown).text_color(Theme::faint()).truncate()));
    let header = view()
        .flex_row()
        .items_center()
        .gap_2()
        .children(site.then(|| site_tile(ui, &host, FAVICON)))
        .child(names)
        .children(site.then(|| {
            crate::controls::row(format!("Shield {shield}, Site Settings"), move || show(ui, Panel::Shield))
                .flex_none()
                .px_2()
                .gap_1()
                .rounded_full()
                .border_1()
                .border_color(Theme::surface_edge())
                .child(icons::icon(icons::SHIELD_CHECK, 14.))
                .child(small(shield))
        }))
        .children(site.then(|| icon_button(icons::STAR, "Save to Reading List", move || leave(ui, Command::SaveForLater))))
        .child(icon_button(icons::CLOSE, "Close", move || show(ui, Panel::None)));
    let reader = ui.snap.with_untracked(|s| s.reader.is_some());
    let tiles = view()
        .flex_row()
        .gap_2()
        .child(tile("Share", "Share\u{2026}", icons::SHARE, site, move || show(ui, Panel::Share)))
        .child(tile("Copy Link", "Copy Clean Link", icons::LINK, site, move || {
            ui.panel.set(Panel::None);
            super::tools::copy_link(ui, true);
        }))
        .child(tile("Reader", if reader { "Hide Reader" } else { "Show Reader" }, icons::BOOK_OPEN, article, move || leave(ui, Command::Reader)))
        .child(tile("Find", "Find in Page", icons::SEARCH, true, move || {
            ui.panel.set(Panel::None);
            super::run_action(ui, Action::Find);
        }));
    view().flex_col().gap_3().child(header).child(tiles)
}

fn leave(ui: Ui, command: Command) {
    ui.panel.set(Panel::None);
    super::tools::run_from_menu(ui, command);
}

fn tile(name: &'static str, spoken: &'static str, glyph: &'static str, can: bool, press: impl Fn() + 'static) -> nsh_base::ButtonElement {
    nsh_base::button()
        .accessibility_label(spoken)
        .flex_1()
        .min_h(px(TILE_HEIGHT))
        .py_1()
        .items_center()
        .justify_center()
        .gap_1p5()
        .rounded(px(Theme::radius_group()))
        .bg(Theme::panel_row())
        .border_1()
        .border_color(Theme::surface_edge())
        .hover(|s| s.bg(Theme::hover()))
        .active(|s| motion::pressed(s.bg(Theme::pressed())))
        .disabled(move || !can)
        .disabled_style(|s| s.opacity(DISABLED))
        .on_press(press)
        .child(icons::icon(glyph, 16.))
        .child(small(name).text_color(Theme::text()).text_center())
}

pub(super) fn deeper(ui: Ui) -> View {
    let next = |name: &'static str, glyph: &'static str, panel: Panel| {
        super::panels::named_row(glyph, name, None, move || show(ui, panel)).child(icons::icon(icons::CHEVRON_RIGHT, 14.)).into_element()
    };
    group().child(next("Capture", "camera", Panel::PageCapture)).child(next("More", "ellipsis", Panel::PageMore))
}

fn sub(ui: Ui, name: &'static str, rows: Vec<AnyElement>) -> AnyElement {
    let back = super::panels::named_row("chevron-left", "Menu", None, move || show(ui, Panel::Tab)).accessibility_label("Back to Menu");
    popover().child(heading(ui, title(name))).child(group().child(back)).child(group().children(rows)).into_element()
}

fn tool(ui: Ui, name: &'static str, command: Command, action: Option<Action>) -> AnyElement {
    menu_row(name, action.and_then(|a| super::shortcut_of(ui, a)), move || leave(ui, command.clone())).into_element()
}

pub(super) fn capture_panel(ui: Ui) -> AnyElement {
    let clip = super::read(ui, |b| b.model.active.is_some_and(|k| !k.private)).unwrap_or(false);
    let mut rows = vec![tool(ui, "Take Screenshot", Command::Key(Action::TakeScreenshot), Some(Action::TakeScreenshot))];
    if clip {
        rows.push(tool(ui, "Clip to Easel", Command::ClipToEasel, None));
    }
    rows.extend([
        tool(ui, "Capture Area", Command::CaptureArea, None),
        tool(ui, "Capture Element", Command::CaptureElement, None),
        tool(ui, "Capture Full Page", Command::CaptureFullPage, None),
    ]);
    sub(ui, "Capture", rows)
}

pub(super) fn more_panel(ui: Ui) -> AnyElement {
    let duplicates = super::read(ui, |b| !b.duplicate_tabs().is_empty()).unwrap_or(false);
    let mut rows = vec![
        tool(ui, "Show QR Code", Command::ShowQrCode, None),
        tool(ui, "Zap Element", Command::ZapElement, None),
        tool(ui, "Insert Snippet\u{2026}", Command::InsertSnippet, None),
    ];
    if duplicates {
        rows.push(tool(ui, "Close Duplicate Tabs", Command::CloseDuplicates, None));
    }
    rows.push(tool(ui, "New Burner Tab", Command::BurnerTab, Some(Action::BurnerTab)));
    sub(ui, "More", rows)
}
