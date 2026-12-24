// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use nsh_base::button;
use nsh_core::prelude::*;
use tarn_nsh_shared::controls::group;
use tarn_nsh_shared::icons as glyphs;
use tarn_nsh_shared::motion::{Grow, Grows, SCRIM, fade_to, pop_out};

use super::{Screen, Ui, caption, label};
use crate::theme::{ICON, SHEET_WIDTH, TEXT_SMALL, TOUCH_TARGET, Theme};

const TARGET: f32 = 52.;
const TILE: f32 = 40.;

fn glyph(source: &'static str, size: f32) -> View {
    view().items_center().justify_center().child(glyphs::icon(source, size))
}

fn round_target(name: &'static str, source: impl Fn() -> &'static str + 'static, primary: bool, press: impl Fn() + 'static) -> impl IntoElement {
    view()
        .items_center()
        .gap_1()
        .w(px(TARGET + 16.))
        .child(
            button()
                .accessibility_label(name)
                .on_press(press)
                .w(px(TARGET))
                .h(px(TARGET))
                .rounded(px(Theme::radius_control(TARGET)))
                .items_center()
                .justify_center()
                .bg(move || if primary { Theme::accent() } else { Theme::control() })
                .text_color(move || if primary { Theme::accent_label() } else { Theme::text() })
                .active(move |s| tarn_nsh_shared::motion::pressed(if primary { s.bg(Theme::accent_pressed()) } else { s.opacity(0.75) }))
                .child({
                    let source = computed(source);
                    dynamic(move || glyph(source.get(), ICON).bind_motion(&tarn_nsh_shared::motion::fade_in()))
                }),
        )
        .child(text(name).text_size(px(TEXT_SMALL)).text_color(Theme::muted).text_center().number_of_lines(2).max_font_size_multiplier(1.6))
}

fn action_row(name: &'static str, source: &'static str, press: impl Fn() + 'static) -> impl IntoElement {
    glyph_row(name, glyphs::icon(source, ICON), press)
}

fn glyph_row(name: &'static str, glyph: impl IntoElement, press: impl Fn() + 'static) -> impl IntoElement {
    button()
        .accessibility_label(name)
        .on_press(press)
        .flex_row()
        .items_center()
        .min_h(px(TOUCH_TARGET))
        .px_4()
        .border_b_1()
        .border_color(Theme::separator)
        .active(|s| tarn_nsh_shared::motion::pressed(s.bg(Theme::pressed())))
        .child(label(name).flex_1())
        .child(view().text_color(Theme::muted).child(glyph))
}

pub fn share_sheet(ui: Ui) -> impl IntoElement {
    when(move || ui.screen.get() == Screen::Share && !ui.mac.get(), move || sheet(ui))
}

fn sheet(ui: Ui) -> impl IntoElement {
    let scrim = fade_to(SCRIM);
    let panel = Grow::from_press();
    let leaving = signal(false);
    let close = move |next: Screen| {
        leaving.set(true);
        pop_out(scrim, SCRIM, || {});
        panel.leave(move || ui.show(next));
    };
    let copied = signal(false);
    let bookmarked = signal(false);
    let page = ui.read(|s| (s.share_url(), s.active_page().map(|p| browser_core::text::bounded_title(&p.title)).unwrap_or_default()));
    let (url, title) = page;
    let site = url.as_deref().map(browser_core::command::display_host).unwrap_or_default();
    let icon = url.as_deref().and_then(|u| ui.read(|s| s.site_icon(u)));
    let shown_title = if title.trim().is_empty() { site.clone() } else { title };
    let link = url.clone();
    let shared = url.clone();
    let copy = move || {
        if let Some(url) = link.clone() {
            drop(set_clipboard_text(url));
            tarn_nsh_shared::haptics::play(browser_core::haptics::Event::Copied);
            copied.set(true);
            drop(set_timeout(tarn_nsh_shared::motion::CONFIRM, move || copied.set(false)));
        }
    };
    let actions = view()
        .child(glyph_row(
            "Bookmark Tab…",
            dynamic(move || {
                glyphs::icon(if bookmarked.get() { glyphs::CHECK } else { glyphs::BOOKMARK }, ICON).bind_motion(&tarn_nsh_shared::motion::fade_in())
            }),
            move || {
                if bookmarked.get_untracked() {
                    return;
                }
                let Some(id) = super::bookmarks::bookmark(ui, None) else { return close(Screen::Browse) };
                bookmarked.set(true);
                drop(set_timeout(tarn_nsh_shared::motion::CONFIRM, move || {
                    if leaving.try_get() == Some(false) {
                        close(Screen::Browse);
                        super::bookmarks::show(ui, id);
                    }
                }));
            },
        ))
        .child(action_row("Save to Reading List", glyphs::BOOKMARK, move || {
            ui.act(|s| {
                s.save_for_later(browser_core::now());
                Vec::new()
            });
            close(Screen::Browse);
        }))
        .child(dynamic(move || {
            ui.read(|s| s.offers_reader()).then(|| {
                action_row("Open Reader", glyphs::BOOK_OPEN, move || {
                    ui.screen.set(Screen::Browse);
                    ui.act(|s| s.open_reader());
                })
            })
        }))
        .child(action_row("Find in Page", glyphs::SEARCH, move || close(Screen::Find)))
        .children(crate::platform::SAVES_PDF.then(|| {
            action_row("Save Page as PDF", glyphs::FILE_DOWN, move || {
                close(Screen::Browse);
                ui.act(|s| s.save_pdf());
            })
        }))
        .child(action_row("Print…", glyphs::PRINTER, move || {
            close(Screen::Browse);
            ui.act(|s| s.print());
        }));
    view()
        .absolute()
        .inset_0()
        .z_index(3)
        .justify_end()
        .items_center()
        .child(button().accessibility_label("Close Share").absolute().inset_0().bg(rgb(0x000000)).bind_motion(&scrim).on_press(move || close(Screen::Browse)))
        .child(
            view()
                .w_full()
                .max_w(px(SHEET_WIDTH))
                .rounded_tl(px(Theme::radius_card()))
                .rounded_tr(px(Theme::radius_card()))
                .bg(Theme::surface)
                .border_1()
                .border_color(Theme::surface_edge)
                .shadow(Theme::elevation(-4., 24.))
                .pb_safe_area_plus(px(12.))
                .grows(panel)
                .child(view().items_center().pt_2().child(view().w(px(36.)).h(px(5.)).rounded_full().bg(Theme::faint)))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_3()
                        .pl_4()
                        .pr_2()
                        .pt_3()
                        .child(tarn_nsh_shared::controls::site_tile(icon, &site, TILE))
                        .child(
                            view()
                                .flex_1()
                                .child(label(shown_title).font_weight(FontWeight::SEMIBOLD).number_of_lines(1))
                                .child(caption(super::bars::resting(ui)()).number_of_lines(1)),
                        )
                        .child(tarn_nsh_shared::controls::icon_button(glyph(glyphs::CLOSE, ICON), "Close", move || close(Screen::Browse))),
                )
                .child(
                    view()
                        .flex_row()
                        .justify_center()
                        .gap_2()
                        .pt_4()
                        .pb_3()
                        .child(round_target("Copy", move || if copied.get() { glyphs::CHECK } else { glyphs::LINK }, true, copy))
                        .child(round_target("QR Code", || glyphs::QR_CODE, false, move || ui.show(Screen::Qr)))
                        .child(round_target(
                            "More…",
                            || glyphs::ELLIPSIS,
                            false,
                            move || {
                                if let Some(url) = shared.clone() {
                                    super::panels::share(ui, url);
                                }
                            },
                        )),
                )
                .child(view().px_3().child(group().overflow_hidden().child(actions))),
        )
}
