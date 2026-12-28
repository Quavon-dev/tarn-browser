// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::library::{Counts, Shelf};
use nsh_base::{ButtonElement, button};
use nsh_core::prelude::*;
use tarn_nsh_shared::controls::{icon_pill, site_tile};
use tarn_nsh_shared::icons as glyphs;
use tarn_nsh_shared::motion;
use tarn_nsh_shared::popover::{self as pop, Anchor};

use super::{MenuPage, Screen, Ui, bars, command_glyph, command_row, framed, glyph_icon, glyph_row, label, panels, pill, sheets, small};
use crate::theme::{TOUCH_TARGET, Theme};

const CARD_WIDTH: f32 = 384.;
const TILE_HEIGHT: f32 = 66.;
const FAVICON: f32 = 30.;
const CHIP_HEIGHT: f32 = 30.;
const CHIP_GLYPH: f32 = 15.;
const PAGE_DIM: f32 = 0.12;
const DISABLED: f32 = 0.35;

pub(super) fn carded(ui: Ui) -> bool {
    ui.wide() && !ui.mac.get()
}

pub(super) fn menu(ui: Ui) -> impl IntoElement {
    let page = computed(move || ui.menu_page.get());
    dynamic(move || {
        let page = page.get();
        untracked(|| match page {
            MenuPage::Main => main(ui).into_element(),
            MenuPage::Capture => sub(ui, capture(ui)).into_element(),
            MenuPage::More => sub(ui, more(ui)).into_element(),
        })
    })
}

pub(super) fn card(ui: Ui) -> impl IntoElement {
    let shown = computed(move || (ui.screen.get() == Screen::Menu && carded(ui)).then(|| ui.read(|s| s.model.private())));
    motion::presence_with(
        move || shown.get(),
        |&private| private,
        move |_, fade| {
            let live = move || shown.get().is_some();
            let anchor = if ui.gesture.get_untracked() { Anchor::Above(ui.popovers.menu, Align::End) } else { Anchor::Below(ui.popovers.menu, Align::End) };
            let private = untracked(|| ui.read(|s| s.model.private()));
            view()
                .absolute()
                .inset_0()
                .pointer_events(PointerEvents::BoxNone)
                .child(
                    view()
                        .absolute()
                        .inset_0()
                        .pointer_events(PointerEvents::None)
                        .bind_motion(&fade)
                        .child(view().flex_1().bg(rgb(0x000000)).opacity(PAGE_DIM)),
                )
                .child(pop::fitted_live(anchor, CARD_WIDTH, move || ui.show(Screen::Browse), view().p_3().child(menu(ui)), None, (fade, private), live))
        },
    )
}

fn main(ui: Ui) -> View {
    let shareable = computed(move || ui.read(|s| s.share_url().is_some()));
    let tab = computed(move || ui.read(|s| s.model.active.is_some()));
    let capture = move || ui.read(|s| s.offers_capture());
    let zappable = move || ui.read(|s| s.zappable());
    view()
        .gap_3()
        .child(header(ui, shareable))
        .child(when(move || shareable.get() || tab.get(), move || tiles(ui, shareable, tab)))
        .child(pills(ui))
        .child(when(
            move || tab.get() || shareable.get() || capture() || zappable(),
            move || {
                framed(
                    panels::group()
                        .child(when(move || tab.get(), move || zoom(ui)))
                        .child(when(capture, move || submenu_row(ui, "Capture", glyphs::CAMERA, MenuPage::Capture)))
                        .child(when(zappable, move || {
                            command_row("Zap Element", glyphs::ZAP, move || {
                                ui.show(Screen::Browse);
                                ui.act(|s| s.pick());
                            })
                        }))
                        .child(when(
                            move || ui.read(|s| s.offers_responsive()),
                            move || {
                                command_row("Responsive Size", glyphs::SMARTPHONE, move || super::devtools::cycle_responsive(ui))
                                    .child(dynamic(move || super::devtools::responsive_label(ui).map(|text| small(text).text_color(Theme::text))))
                            },
                        ))
                        .child(when(move || shareable.get(), move || command_row("Show QR Code", glyphs::QR_CODE, move || ui.show(Screen::Qr))))
                        .child(when(capture, move || command_row("Insert Snippet\u{2026}", glyphs::FILE_TEXT, move || sheets::open_insert_snippet(ui)))),
                )
            },
        ))
        .child(super::extensions::actions(ui))
        .child(framed(
            panels::group()
                .child(command_row("Reading List", glyphs::BOOK_OPEN, move || ui.show(Screen::ReadingList)).child(dynamic(move || {
                    let marks = ui.read_data(|s| s.bookmarks());
                    menu_count(Counts::new(&marks, [], 0, None), Shelf::ReadingList)
                })))
                .child(command_row("Bookmarks", glyphs::BOOKMARK, move || ui.show(Screen::Bookmarks(None))))
                .child(command_row("History", glyphs::HISTORY, move || ui.show(Screen::History)))
                .child(command_row("Downloads", glyphs::CIRCLE_ARROW_DOWN, move || ui.show(Screen::Downloads)).child(dynamic(move || {
                    let stages = ui.read(|s| s.listed_transfers().map(|t| t.state.stage()).collect::<Vec<_>>());
                    menu_count(Counts::new(&[], stages, 0, None), Shelf::Downloads)
                })))
                .child(when(move || !ui.read(|s| s.model.private()), move || command_row("Notes", glyphs::PENCIL, move || ui.show(Screen::Notes))))
                .child(when(move || !ui.read(|s| s.model.private()), move || command_row("Snippets", glyphs::FILE_TEXT, move || ui.show(Screen::SnippetList))))
                .child(when(move || !ui.read(|s| s.model.private()), move || command_row("Easels", glyphs::LAYOUT_GRID, move || ui.show(Screen::Easels))))
                .child(submenu_row(ui, "More", glyphs::ELLIPSIS, MenuPage::More)),
        ))
}

fn header(ui: Ui, shareable: Memo<bool>) -> View {
    let site = computed(move || {
        ui.read(|s| {
            let url = s.active_url();
            let title = s.active_page().map(|p| p.title.trim().to_owned()).filter(|t| !t.is_empty());
            (s.site_icon(&url), s.active_host(), title)
        })
    });
    let top = view()
        .flex_row()
        .items_center()
        .gap_2()
        .child(dynamic(move || {
            let (icon, host, _) = site.get();
            match host {
                Some(host) => site_tile(icon, &host, FAVICON).into_element(),
                None => image(super::logo(ui)).w(px(FAVICON)).h(px(FAVICON)).into_element(),
            }
        }))
        .child(
            view()
                .flex_1()
                .min_w(px(0.))
                .child(
                    label(move || {
                        let (_, host, title) = site.get();
                        title.or(host).unwrap_or_else(|| "New Tab".to_owned())
                    })
                    .font_weight(FontWeight::SEMIBOLD)
                    .number_of_lines(1),
                )
                .child(dynamic(move || {
                    let (_, host, title) = site.get();
                    title.filter(|t| Some(t) != host.as_ref()).and(host).map(|host| small(host).number_of_lines(1))
                })),
        )
        .child(shield_chip(ui))
        .child(when(move || shareable.get(), move || star(ui)));
    view().gap_2().child(top).child(when(
        move || ui.gesture.get(),
        move || view().flex_row().gap_2().items_center().child(bars::back(ui)).child(bars::forward(ui)).child(bars::reload(ui)),
    ))
}

fn shield_chip(ui: Ui) -> ButtonElement {
    let look = computed(move || ui.read(|s| (s.in_burner(), s.site_level(), s.model.private())));
    button()
        .accessibility_label("Shield and Settings for This Site")
        .flex_row()
        .items_center()
        .gap_1()
        .h(px(CHIP_HEIGHT))
        .px_2()
        .rounded_full()
        .bg(Theme::panel_row)
        .border_1()
        .border_color(Theme::surface_edge)
        .active(|s| motion::pressed(s.bg(Theme::pressed)))
        .on_press(move || ui.show(Screen::Shield))
        .child(dynamic(move || {
            let (burner, level, private) = look.get();
            let (glyph, tint) = bars::shield_glyph(burner, level, private);
            view().text_color(tint).child(glyphs::icon(glyph, CHIP_GLYPH))
        }))
        .child(small(move || bars::level_name(look.get().1)).text_color(Theme::text))
}

fn star(ui: Ui) -> ButtonElement {
    tarn_nsh_shared::controls::icon_button(glyph_icon(glyphs::STAR), "Save to Reading List", move || {
        ui.act(|s| {
            s.save_for_later(browser_core::now());
            Vec::new()
        });
        ui.show(Screen::Browse);
    })
}

fn tiles(ui: Ui, shareable: Memo<bool>, tab: Memo<bool>) -> View {
    view()
        .flex_row()
        .gap_2()
        .child(tile("Share", "Share\u{2026}", glyphs::SHARE, move || shareable.get(), move || ui.show(Screen::Share)))
        .child(tile(
            "Copy Link",
            "Copy Clean Link",
            glyphs::LINK,
            move || shareable.get(),
            move || {
                ui.copy_link(None, true);
                ui.show(Screen::Browse);
            },
        ))
        .child(tile("Reader", "Reader", glyphs::BOOK_OPEN, move || ui.read(|s| s.offers_reader()), move || ui.act(|s| s.open_reader())))
        .child(tile("Find", "Find in Page", glyphs::SEARCH, move || tab.get(), move || ui.show(Screen::Find)))
}

fn tile(name: &'static str, spoken: &'static str, glyph: &'static str, can: impl Fn() -> bool + 'static, press: impl Fn() + 'static) -> ButtonElement {
    button()
        .accessibility_label(spoken)
        .flex_1()
        .min_h(px(TILE_HEIGHT))
        .py_1()
        .items_center()
        .justify_center()
        .gap_1p5()
        .rounded(move || px(Theme::radius_group()))
        .bg(Theme::panel_row)
        .border_1()
        .border_color(Theme::surface_edge)
        .active(|s| motion::pressed(s.bg(Theme::pressed)))
        .disabled(move || !can())
        .disabled_style(|s| s.opacity(DISABLED))
        .on_press(press)
        .child(glyph_icon(glyph))
        .child(small(name).text_color(Theme::text).text_center().number_of_lines(2))
}

fn pills(ui: Ui) -> impl IntoElement {
    view()
        .flex_row()
        .gap_2()
        .child(when(
            move || !ui.read(|s| s.in_burner() || <crate::data::Data as crate::data::Platform>::private_process()),
            move || {
                icon_pill(glyphs::FLAME, "New Burner Tab", move || {
                    ui.act(|s| {
                        s.open_burner();
                        Vec::new()
                    });
                    ui.show(Screen::Browse);
                })
            },
        ))
        .child(when(
            move || ui.read(|s| !s.model.closed_tabs.is_empty()),
            move || {
                icon_pill(glyphs::UNDO_2, "Reopen Closed Tab", move || {
                    ui.act(|s| {
                        if !s.reopen_closed() {
                            s.notice = Some("No closed tab to reopen.".into());
                        }
                        Vec::new()
                    });
                    ui.show(Screen::Browse);
                })
            },
        ))
        .child(dynamic(move || {
            let (key, muted) = ui.read(|s| s.model.active.filter(|k| s.can_mute(*k)).map(|k| (k, s.tab_muted(k))))?;
            Some(icon_pill(if muted { glyphs::VOLUME_2 } else { glyphs::VOLUME_X }, if muted { "Unmute Site" } else { "Mute Site" }, move || {
                ui.act(|s| s.toggle_site_muted(key));
                ui.show(Screen::Browse);
            }))
        }))
        .child(when(
            move || ui.read(|s| s.model.assistant_offered(&s.core, Some(&s.active_url()).filter(|u| !u.is_empty()).map(String::as_str))),
            move || icon_pill(glyphs::SPARKLES, "Ask Assistant", move || super::assistant::open(ui, false)),
        ))
        .child(
            when(
                move || ui.read(|s| s.model.private()),
                move || {
                    icon_pill(glyphs::HAND, "Close Private Space", move || {
                        ui.act(|s| {
                            s.close_private();
                            Vec::new()
                        });
                        ui.show(Screen::Browse);
                    })
                },
            )
            .otherwise(move || {
                icon_pill(glyphs::HAND, "Private Space", move || {
                    ui.act(|s| {
                        s.enter_private();
                        Vec::new()
                    });
                    ui.show(Screen::Browse);
                })
            }),
        )
        .flex_wrap()
}

/// The Library's quiet count of what `shelf` holds, at the end of its menu row.
fn menu_count(counts: Counts, shelf: Shelf) -> Option<Text> {
    counts.label(shelf).map(tarn_nsh_shared::grouped::quiet_count)
}

fn zoom(ui: Ui) -> View {
    let zoom = move |delta: f64| ui.act(|s| s.zoom_by(delta));
    let level = computed(move || ui.read(|s| (s.active_page().map_or(1.0, |p| p.zoom) * 100.).round() as i64));
    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_3()
        .px_3()
        .py_1()
        .min_h(px(TOUCH_TARGET))
        .relative()
        .child(tarn_nsh_shared::grouped::rule())
        .child(glyph_icon(glyphs::ZOOM_IN))
        .child(label("Zoom").number_of_lines(1).flex_1().min_w(px(96.)))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_3()
                .child(pill("\u{2212}", move || zoom(-0.1)).accessibility_label("Zoom Out"))
                .child(dynamic(move || Some(pill(format!("{}%", level.get()), move || zoom(0.0)).accessibility_label("Actual Size"))))
                .child(pill("+", move || zoom(0.1)).accessibility_label("Zoom In")),
        )
}

fn submenu_row(ui: Ui, name: &'static str, glyph: &'static str, page: MenuPage) -> ButtonElement {
    glyph_row(glyph, name, move || ui.menu_page.set(page)).child(glyph_icon(glyphs::CHEVRON_RIGHT))
}

fn sub(ui: Ui, rows: View) -> View {
    view()
        .gap_3()
        .child(framed(
            panels::group().child(glyph_row(glyphs::CHEVRON_LEFT, "Menu", move || ui.menu_page.set(MenuPage::Main)).accessibility_label("Back to Menu")),
        ))
        .child(framed(rows))
}

fn capture(ui: Ui) -> View {
    let row = |name: &'static str, spoken: &'static str, press: Box<dyn Fn()>| {
        glyph_row(command_glyph(spoken, glyphs::CAMERA), name, press).accessibility_label(spoken)
    };
    panels::group()
        .child(row(
            "Screenshot",
            "Take Screenshot",
            Box::new(move || {
                ui.show(Screen::Browse);
                ui.act(|s| s.take_screenshot());
            }),
        ))
        .child(when(move || !ui.read(|s| s.model.private()), move || row("Clip", "Clip to Easel", Box::new(move || super::capture::clip_to_easel(ui)))))
        .child(row("Area", "Capture Area", Box::new(move || super::capture::capture_area(ui))))
        .child(row("Element", "Capture Element", Box::new(move || super::capture::capture_element(ui))))
        .child(row(
            "Full Page",
            "Capture Full Page",
            Box::new(move || {
                ui.show(Screen::Browse);
                ui.act(|s| s.capture_full_page());
            }),
        ))
        .child(when(move || ui.read_data(|s| s.measures()), move || row("Measure", "Measure", Box::new(move || super::capture::measure(ui)))))
}

fn more(ui: Ui) -> View {
    panels::group()
        .child(command_row("Find in Tabs", glyphs::SEARCH, move || ui.show(Screen::FindTabs)))
        .child(command_row("Spaces and Profiles", glyphs::PERSON, move || ui.show(Screen::Spaces)))
        .child(when(move || !ui.read(|s| s.model.private()), move || command_row("Extensions", glyphs::BRACES, move || ui.show(Screen::Extensions))))
        .child(command_row("Settings", glyphs::GEAR, move || ui.show(Screen::Settings)))
        .child(command_row("Open File\u{2026}", glyphs::FOLDER_OPEN, move || panels::open_file(ui)))
        .child(command_row("New Tab", glyphs::PLUS, move || bars::open_new_tab(ui)))
}
