// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::rc::Rc;

use browser_core::command::ENGINES;
use browser_core::gesture as moves;
use browser_core::layout::Layout;
use browser_core::settings::{
    LIVE_TABS, LIVE_TABS_KEY, SEARCH_SHORTCUTS, SEARCH_SHORTCUTS_NOTE, SLEEP_AFTER_DEFAULT, SLEEP_AFTER_KEY, SUGGESTIONS, choice, sleep_after_options,
};
use browser_core::settings_layout as layout;
use browser_core::tabs::TabKey;
use nsh_base::{alert_dialog, button, input};
use nsh_core::keymap::When;
use nsh_core::prelude::*;
use serde_json::{Value, json};
use shield::ShieldLevel;
use tarn_nsh_shared::motion::Grows;

use super::controls::icon;
use super::sheets;
use super::{
    Screen, Ui, caption, command_row, detail_row, framed, glyph_icon, heading, icon_button, icons, label, pill, row, section, segmented, small, surface,
    switch_row, text_field,
};
use crate::shell::{FILTER_SWITCHES, LIVE_TABS_DEFAULT, SpaceItem};
use crate::theme::{GAP, SHEET_WIDTH, Secure, TAB_MIN_WIDTH, TAB_PREVIEW_HEIGHT, TEXT_TITLE, TOUCH_TARGET, Theme};
use tarn_nsh_shared::appearance::choice_row;
use tarn_nsh_shared::controls::{Segment, choices, described, empty, empty_state, list_row, row_action, section_with};
use tarn_nsh_shared::icons as glyphs;
use tarn_nsh_shared::panes::{self, Fold, Folds, Hit, Pane, TABS};

const FIND_RADIUS: f32 = 12.;
const SAFE_BROWSING_NOTE: &str = if cfg!(target_os = "android") {
    "Malware also turns on Google Safe Browsing, which sees shortened hashes of the addresses you visit."
} else {
    "Malware also turns on Apple's fraudulent-website check, which relays Google Safe Browsing and sees shortened hashes of the addresses you visit."
};
const TAB_ICON: f32 = 20.;
const FIND_WIDTH: f32 = 420.;
#[cfg(target_os = "android")]
const DOWNLOADS_SAVED: &str = "Downloads are kept in Tarn's own storage on this device and are never opened automatically.";
#[cfg(not(target_os = "android"))]
const DOWNLOADS_SAVED: &str = "Downloads are saved in the Files app under Tarn › Downloads and are never opened automatically.";

const LOCALHOST_NOTE: &str =
    "A link to this device opens like a typed address and may lead elsewhere on your network. Off: Tarn refuses it. Applies to every profile.";

fn title(screen: Screen) -> &'static str {
    match screen {
        Screen::Browse | Screen::Find => "",
        Screen::Share => "Share",
        Screen::PageHistory => "Page History",
        Screen::Tabs => "Tabs",
        Screen::Menu => "Menu",
        Screen::Shield => "Shield",
        Screen::Settings => "Settings",
        Screen::History => "History",
        Screen::Downloads => "Downloads",
        Screen::Notes => "Notes",
        Screen::SnippetList => "Snippets",
        Screen::Easels => "Easels",
        Screen::Shortcuts => "Keyboard Shortcuts",
        Screen::Spaces => "Spaces and Profiles",
        Screen::Extensions => "Extensions",
        other => sheets::heading_for(other).unwrap_or_default(),
    }
}

/// The screen the panels show, outside the Mac layout's own windows and pop-ups.
fn shown_screen(ui: Ui) -> Memo<Option<Screen>> {
    computed(move || {
        let screen = ui.screen.get();
        (!(ui.mac.get() && super::mac::owns(screen))).then_some(screen)
    })
}

/// Find in page and setup, which are not sheets; an extension's pop-up is `extensions::popup`.
pub fn panel(ui: Ui) -> impl IntoElement {
    let screen = shown_screen(ui);
    dynamic(move || match screen.get()? {
        Screen::Find => Some(find(ui).into_element()),
        Screen::Settings if super::phone::settings_shown(ui) => Some(super::phone::settings(ui).into_element()),
        Screen::Tabs if super::phone::carded(ui, Screen::Tabs) => Some(super::phone::tabs(ui).into_element()),
        Screen::Tabs if deck_shown(ui) => Some(super::gesture::deck(ui).into_element()),
        Screen::Setup => Some(super::onboarding::page(ui).into_element()),
        _ => None,
    })
}

fn sheet_body(ui: Ui, screen: Screen) -> Option<AnyElement> {
    Some(match screen {
        Screen::Tabs => tabs(ui).into_element(),
        Screen::Menu => super::menu::menu(ui).into_element(),
        Screen::Shield => site_shield(ui).into_element(),
        Screen::Settings => settings(ui).into_element(),
        Screen::History => history(ui).into_element(),
        Screen::Downloads => downloads(ui).into_element(),
        Screen::Notes => view().child(tarn_nsh_shared::notes::pane(Notes(ui))).into_element(),
        Screen::SnippetList => view().child(tarn_nsh_shared::snippets::pane(Notes(ui))).into_element(),
        Screen::Easels => view().child(tarn_nsh_shared::easels::pane(Notes(ui), ui.live)).into_element(),
        Screen::Shortcuts => super::mac::shortcuts(ui).into_element(),
        Screen::Spaces => spaces(ui).into_element(),
        Screen::Reader => sheets::reader(ui).into_element(),
        Screen::Source => sheets::source(ui).into_element(),
        Screen::FindTabs => sheets::find_tabs(ui).into_element(),
        Screen::Qr => sheets::qr(ui).into_element(),
        Screen::Snippets => sheets::insert_snippet(ui).into_element(),
        Screen::Assistant => tarn_nsh_shared::assistant::body(super::assistant::Host(ui), ui.chat),
        Screen::ReadingList => sheets::reading_list(ui).into_element(),
        Screen::Bookmarks(folder) => super::bookmarks::sheet(ui, folder).into_element(),
        Screen::Move(key) => sheets::move_tab(ui, key).into_element(),
        Screen::SpaceNew => sheets::space_card(ui, None).into_element(),
        Screen::SpaceEdit(ix) => sheets::space_card(ui, Some(ix)).into_element(),
        Screen::ProfileEdit(id) => sheets::profile_card(ui, id).into_element(),
        Screen::QuickLink(ix) => super::quick_links::sheet(ui, ix).into_element(),
        Screen::Licences => sheets::licences(ui).into_element(),
        Screen::Licence(ix) => sheets::licence(ix).into_element(),
        Screen::Extensions => super::extensions::pane(ui),
        Screen::Browse | Screen::Share | Screen::PageHistory | Screen::Find | Screen::Setup | Screen::ExtensionPopup => return None,
    })
}

fn deck_shown(ui: Ui) -> bool {
    ui.gesture.get() && !ui.listing.get()
}

fn has_sheet(screen: Screen) -> bool {
    !matches!(screen, Screen::Browse | Screen::Share | Screen::PageHistory | Screen::Find | Screen::Setup | Screen::ExtensionPopup)
}

/// The sheet on screen: it pops in, the next sheet pops in in its place, and the last fades out
/// over the page once closed, which lays out at once beneath it. In a private space it goes at once.
pub fn sheets(ui: Ui) -> impl IntoElement {
    let screen = shown_screen(ui);
    let sheet_screen = computed(move || {
        screen.get().filter(|s| {
            has_sheet(*s) && !super::phone::carded(ui, *s) && !(*s == Screen::Tabs && deck_shown(ui)) && !(*s == Screen::Menu && super::menu::carded(ui))
        })
    });
    tarn_nsh_shared::motion::presence(
        move || sheet_screen.get(),
        move |_| ui.read(|s| s.model.private()) || (ui.screen.get_untracked() == Screen::Tabs && deck_shown(ui)),
        move |shown| {
            let leaving = move || sheet_screen.get().is_none();
            // Fading out it takes no taps, so nothing in it acts once the screen is the page again.
            view()
                .flex_1()
                .flex_col()
                .style_when(leaving, |s| s.absolute().inset_0())
                .pointer_events(move || if leaving() { PointerEvents::None } else { PointerEvents::Auto })
                .child(dynamic(move || {
                    let screen = shown.get();
                    sheet_body(ui, screen).map(|body| sheet(ui, screen, body, leaving).into_element())
                }))
        },
    )
}

pub(super) fn parent(ui: Ui, screen: Screen) -> Option<Screen> {
    let opener = ui.opener.get_untracked();
    match screen {
        Screen::Extensions if !ui.mac.get_untracked() => matches!(opener, Screen::Settings | Screen::Menu).then_some(opener),
        Screen::Qr if opener == Screen::Share => Some(Screen::Share),
        Screen::Move(_) => Some(Screen::Tabs),
        Screen::SpaceNew | Screen::SpaceEdit(_) => Some(Screen::Spaces),
        Screen::ProfileEdit(_) => Some(Screen::Settings),
        Screen::Licences => Some(Screen::Settings),
        Screen::Licence(_) => Some(Screen::Licences),
        Screen::History
        | Screen::Downloads
        | Screen::Notes
        | Screen::SnippetList
        | Screen::Easels
        | Screen::Spaces
        | Screen::Settings
        | Screen::Qr
        | Screen::ReadingList
        | Screen::Bookmarks(_)
        | Screen::FindTabs => Some(Screen::Menu),
        _ => None,
    }
}

pub(super) fn leave(ui: Ui, to: Screen) {
    ui.act(|s| {
        s.close_reader();
        Vec::new()
    });
    ui.show(to);
}

pub(super) fn typing_in_sheet(ui: Ui) -> bool {
    keyboard_height().0 > 0.
        && !ui.editing.get()
        && !ui.mac.get()
        && (ui.asked() || !matches!(ui.screen.get(), Screen::Browse | Screen::Find | Screen::Share | Screen::PageHistory))
}

const GRABBER: f32 = 5.;

pub(super) fn header_height(ui: Ui) -> f32 {
    let grabber = if ui.wide() { 0. } else { 8. + GRABBER };
    grabber + 8. + TOUCH_TARGET
}

fn sheet(ui: Ui, screen: Screen, body: AnyElement, leaving: impl Fn() -> bool + 'static) -> impl IntoElement {
    let name = title(screen);
    let inside = move || (screen == Screen::Settings && !ui.mac.get()).then(|| ui.settings_pane.get()).and_then(|pane| touch_up(pane).map(|up| (pane, up)));
    let header = view().flex_row().items_center().pt_2();
    let header = match parent(ui, screen) {
        Some(up) => header.pl_1().child(tarn_nsh_shared::controls::icon_button(
            icon(icons::BACK, Theme::text),
            move || Some(SharedString::from(format!("Back to {}", inside().map_or(title(up), |(_, to)| page_title(to))))),
            move || {
                if !(screen == Screen::Settings && settings_back(ui)) {
                    leave(ui, up);
                }
            },
        )),
        None => header.pl_3(),
    };
    let shown = move || inside().map_or(name, |(pane, _)| page_title(pane));
    let header = header.child(view().flex_1().child(dynamic(move || Some(heading(shown()))))).child(
        button()
            .accessibility_label("Done")
            .h(px(TOUCH_TARGET))
            .px_3()
            .justify_center()
            .on_press(move || leave(ui, Screen::Browse))
            .child(text("Done").text_size(px(TEXT_TITLE)).font_weight(FontWeight::SEMIBOLD).text_color(Theme::accent_text)),
    );
    let scroller = element_ref();
    if screen == Screen::Settings {
        let page = computed(move || ui.settings_pane.get());
        effect(move || {
            page.get();
            scroller.scroll_to(Point::default(), false);
        });
    }
    let pulled = animated_value(0.);
    let height = Rc::new(std::cell::Cell::new(0.));
    let laid = height.clone();
    let reduced = tarn_nsh_shared::motion::reduced();
    let top = view()
        .child(dynamic(move || (!ui.wide()).then(|| view().items_center().pt_2().child(view().w(px(36.)).h(px(GRABBER)).rounded_full().bg(Theme::faint)))))
        .child(header)
        .claim_touches(TouchClaim::on_pan(PanActivation::vertical(px(moves::SLOP), px(moves::SLOP))))
        .pan_enabled(move || !ui.wide());
    let top = if reduced { top } else { top.pan_values(None, Some(&pulled)) };
    let top = top.on_pan_end(move |e: &PanEvent| {
        let far = height.get();
        if e.cancelled || !moves::closes(-e.translation.y.0, -e.velocity_y, far) {
            return super::gesture::settle(pulled);
        }
        if reduced {
            return leave(ui, Screen::Browse);
        }
        spawn(async move {
            pulled.timing(far, tarn_nsh_shared::motion::ms(tarn_nsh_shared::motion::EXIT), Easing::EaseIn).await;
            if ui.screen.get_untracked() == screen {
                leave(ui, Screen::Browse);
            }
        });
    });
    let card = surface(Theme::radius_card())
        .flex_1()
        .style_when(move || ui.wide(), |s| s.self_center().w(px(SHEET_WIDTH)))
        .mx_2()
        .mt_1()
        .mb_2()
        .style_when(move || ui.mac.get() || !ui.editing.get() || (ui.wide() && !ui.gesture.get()), |s| s.mb_keyboard_plus(px(8.)))
        .overflow_hidden()
        .on_layout(move |b: &Bounds<Points>| laid.set(b.size.height.0))
        .child(top)
        .child(scroll().key(name).element_ref(&scroller).flex_1().keyboard_taps(KeyboardTaps::Handled).child(view().gap_3().px_3().pt_2().pb_6().child(body)));
    let holder = view().flex_1();
    let holder = if reduced { holder } else { holder.bind_translate_y(&pulled.interpolate(&[0., 4000.], &[0., 4000.])) };
    holder.child(tarn_nsh_shared::motion::Grow::from_press().leave_when(leaving).bind(card))
}

pub(super) fn group() -> View {
    view().mb(px(-1.))
}

fn card_width(ui: Ui) -> Points {
    let columns = if ui.wide() { 3.0 } else { 1.0 };
    let sheet = window().width.0.min(SHEET_WIDTH);
    px(((sheet - GAP * 4.0 - (columns - 1.0) * GAP) / columns).max(TAB_MIN_WIDTH))
}

/// A card of `panes` tabs side by side, as wide as that many cards and their gaps, within the sheet.
fn card_span(ui: Ui, panes: usize) -> Points {
    let card = card_width(ui).0;
    let n = panes as f32;
    px((card * n + GAP * (n - 1.0)).min(window().width.0.min(SHEET_WIDTH) - GAP * 4.0).max(card))
}

/// A card of split panes, or the name of the group whose cards follow.
type Card = (Option<(store::Id, String)>, Vec<(TabKey, String, String)>);

fn tabs(ui: Ui) -> impl IntoElement {
    let cards = move || {
        ui.read(|s| {
            let order = s.sheet_order();
            let keys: Vec<TabKey> = order.iter().map(|(k, _)| *k).collect();
            let card = |key: TabKey| {
                let t = s.model.tab(key)?;
                let page = s.pages.get(&key);
                let url = page.map(|p| p.url.clone()).filter(|u| !u.is_empty()).unwrap_or(t.url.clone());
                Some((key, s.tab_title(key), url))
            };
            let mut cards: Vec<Card> = Vec::new();
            for (key, heading) in order {
                let Some(panes) = s.splits.entry(key, &keys) else { continue };
                if let Some(heading) = heading {
                    cards.push((Some(heading), Vec::new()));
                }
                cards.push((None, panes.into_iter().filter_map(card).collect()));
            }
            cards
        })
    };
    let split = move |f: fn(&mut super::AppShell, TabKey) -> bool| {
        move || {
            ui.act(|s| {
                if let Some(active) = s.model.active {
                    f(s, active);
                }
                Vec::new()
            })
        }
    };
    let editing = signal(None::<store::Id>);
    // On a phone the cards stand in one column, where the selected card's fill glides between them.
    let track = (!ui.wide()).then(|| tarn_nsh_shared::motion::Track::new(false));
    let list = view().flex_row().flex_wrap().gap_3().child(each(
        cards,
        |c: &Card| (c.0.clone(), c.1.iter().map(|p| p.0).collect::<Vec<_>>()),
        move |card, ix| {
            let (heading, panes) = card.get_untracked();
            if let Some((group, name)) = heading {
                return group_heading(ui, group, name, editing);
            }
            let keys: Vec<TabKey> = panes.iter().map(|p| p.0).collect();
            let id = keys.first().map_or(0, |k| k.id.cast_unsigned());
            let count = panes.len();
            let current = computed(move || ui.read(|s| s.model.active.is_some_and(|a| keys.contains(&a))));
            let current = move || current.get();
            let glides = move || current() && track.is_some();
            let card = view()
                .bind_motion(&tarn_nsh_shared::motion::stagger_in(ix.get_untracked()))
                .w(move || card_span(ui, count))
                .rounded(px(Theme::radius_tile()))
                .bg(move || {
                    if glides() {
                        Theme::clear()
                    } else if current() {
                        Theme::selected()
                    } else {
                        Theme::surface()
                    }
                })
                .border_2()
                .border_color(move || if current() { Theme::accent_text() } else { Theme::surface_edge() })
                .style_with(move |s| if glides() { s } else { s.shadow(Theme::elevation(2., 6.)) })
                .child(view().flex_row().children(panes.into_iter().map(|(key, title, url)| tab_card(ui, key, title, url).flex_1().min_w_0())));
            match track {
                Some(track) => track.row(id, current, card),
                None => card,
            }
        },
    ));
    let list = match track {
        Some(track) => track.around(Theme::selected, Theme::hover, Theme::radius_tile(), vec![list.into_element()]),
        None => list,
    };
    view()
        .gap_3()
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_1()
                .child(caption(move || ui.read(|s| s.model.current_space().map(|c| c.space.name.clone()).unwrap_or_default())).text_color(Theme::space_label))
                .child(separate_mark(ui)),
        )
        .child(tiles(ui))
        .child(list)
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .gap_2()
                .child(pill("New Tab", move || super::bars::open_new_tab(ui)))
                .child(pill("Burner Tab", move || {
                    ui.act(|s| {
                        s.open_burner();
                        Vec::new()
                    });
                    ui.show(Screen::Browse);
                }))
                .child(dynamic(move || {
                    ui.read(|s| !s.duplicate_tabs().is_empty()).then(|| {
                        pill("Close Duplicates", move || {
                            ui.act(|s| {
                                s.close_duplicates();
                                Vec::new()
                            })
                        })
                    })
                }))
                .child(dynamic(move || {
                    ui.read(|s| !s.model.ephemeral_keys().is_empty()).then(|| {
                        pill("Close All Tabs", move || {
                            tarn_nsh_shared::haptics::play(browser_core::haptics::Event::TabClosed);
                            ui.act(|s| {
                                let keys = s.model.ephemeral_keys();
                                s.close_many(&keys);
                                Vec::new()
                            })
                        })
                    })
                }))
                .child(dynamic(move || {
                    ui.read(|s| s.can_sleep_inactive()).then(|| {
                        pill("Sleep Inactive Tabs", move || {
                            ui.act(|s| {
                                s.sleep_inactive_tabs();
                                Vec::new()
                            })
                        })
                    })
                }))
                .child(dynamic(move || {
                    ui.read(|s| browser_core::sidebar::cleanable(&s.model)).then(|| {
                        pill("Clean Up", move || {
                            tarn_nsh_shared::motion::resort();
                            ui.act(|s| {
                                s.clean_up();
                                Vec::new()
                            })
                        })
                    })
                }))
                .child(dynamic(move || {
                    ui.read(|s| browser_core::sidebar::cleanable(&s.model) && s.model.assistant_offered(&s.core, None))
                        .then(|| pill("Group with Assistant", move || super::assistant::group_tabs(ui)))
                }))
                .child(dynamic(move || {
                    ui.read(|s| browser_core::sidebar::tidy_offered(&s.model, &s.core))
                        .then(|| pill(browser_core::ai_features::AiFeature::TidyTitles.label(), move || super::assistant::tidy_titles(ui)))
                }))
                .child(dynamic(move || {
                    (ui.wide() && ui.read(|s| s.shown_split().is_some())).then(|| {
                        view()
                            .flex_row()
                            .gap_2()
                            .child(pill("Rotate Layout", split(|s, k| s.splits.rotate(k))))
                            .child(pill("Close Split View", split(|s, k| s.splits.close(k))))
                    })
                }))
                .child(pill("Find in Tabs", move || ui.show(Screen::FindTabs)))
                .child(pill("Spaces", move || ui.show(Screen::Spaces))),
        )
}

/// The tiles above the cards, one row while they fit, then as few rows as fit, filled evenly.
fn tiles(ui: Ui) -> View {
    let keys = computed(move || ui.read(|s| s.model.tabs.iter().filter(|t| t.kind == store::TabKind::Tile).map(|t| s.model.key(t)).collect::<Vec<TabKey>>()));
    let width = move || browser_core::tabs::tile_row(window().width.0.min(SHEET_WIDTH) - GAP * 4.0, GAP, keys.with(Vec::len)).1;
    view().flex_row().flex_wrap().gap(px(GAP)).child(each(
        move || keys.get(),
        |k: &TabKey| *k,
        move |key, _| {
            let key = key.get_untracked();
            let current = move || ui.read(|s| s.model.active == Some(key));
            let url = move || ui.read(|s| s.tab_url(key));
            view()
                .accessible(true)
                .role(AccessibilityRole::Button)
                .label(move || SharedString::from(ui.read(|s| s.tab_title(key))))
                .w(move || px(width()))
                .h(px(TOUCH_TARGET))
                .items_center()
                .justify_center()
                .rounded(px(Theme::radius_tile()))
                .bg(move || if current() { Theme::selected() } else { Theme::surface() })
                .border_2()
                .border_color(move || if current() { Theme::accent_text() } else { Theme::surface_edge() })
                .active(|s| tarn_nsh_shared::motion::pressed(s.bg(Theme::panel_row())))
                .on_press(move || {
                    ui.act(|s| {
                        s.activate(key);
                        Vec::new()
                    });
                    ui.show(Screen::Browse);
                })
                .on_long_press(move |_: &PressEvent| tile_menu(ui, key))
                .test_id("tile")
                .child(dynamic(move || {
                    let url = url();
                    let host = browser_core::command::host_of(&url).unwrap_or_default();
                    tarn_nsh_shared::controls::site_tile(ui.read(|s| s.site_icon(&url)), &host, TAB_ICON)
                }))
        },
    ))
}

fn tile_menu(ui: Ui, key: TabKey) {
    tarn_nsh_shared::haptics::play(browser_core::haptics::Event::LongPress);
    let answer = alert_dialog()
        .title(browser_core::text::bounded_title(&ui.read(|s| s.tab_title(key))))
        .action_sheet()
        .action("remove", "Remove from Tiles")
        .cancel("cancel", "Cancel")
        .show();
    spawn(async move {
        if answer.await.ok().and_then(|a| a.action).as_deref() == Some("remove") {
            toggle_tile(ui, key);
        }
    });
}

fn toggle_tile(ui: Ui, key: TabKey) {
    ui.act(|s| {
        browser_core::sidebar::toggle_tile(&mut s.model, &s.core, key);
        Vec::new()
    });
}

pub(super) fn tab_menu(ui: Ui, key: TabKey) {
    use browser_core::tab_menu::Command as C;
    tarn_nsh_shared::haptics::play(browser_core::haptics::Event::LongPress);
    let Some(tab) = ui.read(|s| s.tab_menu(key, ui.wide())) else { return };
    let items = browser_core::tab_menu::items(&tab, |c| !matches!(c, C::Open | C::SwitchEngine | C::RotateSplit | C::CloseSplit));
    tab_sheet(ui, key, ui.read(|s| s.tab_title(key)), items);
}

/// The tab menu as an action sheet; a submenu opens a sheet of its own.
fn tab_sheet(ui: Ui, key: TabKey, title: String, items: Vec<browser_core::tab_menu::Item>) {
    use browser_core::tab_menu::Item;
    let mut dialog = alert_dialog().title(browser_core::text::bounded_title(&title)).action_sheet();
    let mut picks = Vec::new();
    for item in items {
        let label = match &item {
            Item::Command(_, label, true, _) => label.clone(),
            Item::Submenu(name, inner) if inner.iter().any(|i| matches!(i, Item::Command(_, _, true, _))) => format!("{name}…"),
            _ => continue,
        };
        dialog = dialog.action(picks.len().to_string(), label);
        picks.push(item);
    }
    let answer = dialog.cancel("cancel", "Cancel").show();
    spawn(async move {
        match answer.await.ok().and_then(|a| a.action).and_then(|ix| ix.parse::<usize>().ok()).and_then(|ix| picks.into_iter().nth(ix)) {
            Some(Item::Command(command, ..)) => ui.run_tab_command(key, command, move || {
                if untracked(|| super::phone::on(ui)) {
                    ui.show(Screen::Tabs);
                    ui.listing.set(true);
                }
                ui.renaming.set(Some(key));
            }),
            Some(Item::Submenu(name, inner)) => tab_sheet(ui, key, name.to_owned(), inner),
            _ => {}
        }
    });
}

/// A group's name over its cards, with its icon and a button that shows the icons to choose from.
fn group_heading(ui: Ui, id: store::Id, name: String, editing: Signal<Option<store::Id>>) -> View {
    let stored = computed(move || ui.read(|s| s.model.groups.iter().find(|g| g.id == id).map(|g| g.icon.clone()).unwrap_or_default()));
    let open = move || editing.get() == Some(id);
    let set = move |icon: &str| {
        ui.act(|s| {
            s.set_icon(false, id, icon);
            Vec::new()
        })
    };
    let symbols = move || {
        browser_core::icon::SYMBOLS.iter().filter_map(move |name| {
            let glyph = glyphs::named(name)?;
            let chosen = move || stored.get() == *name;
            Some(
                button()
                    .accessibility_label(*name)
                    .selected(chosen)
                    .on_press(move || set(name))
                    .w(px(TOUCH_TARGET))
                    .h(px(TOUCH_TARGET))
                    .items_center()
                    .justify_center()
                    .rounded(px(Theme::radius_row()))
                    .bg(move || if chosen() { Theme::selected() } else { Theme::clear() })
                    .text_color(Theme::muted)
                    .active(|s| tarn_nsh_shared::motion::pressed(s.bg(Theme::pressed)))
                    .child(glyphs::icon(glyph, 18.))
                    .into_element(),
            )
        })
    };
    let picker = move || {
        let emoji = signal(untracked(|| browser_core::icon::emoji(&stored.get()).to_owned()));
        view().gap_2().child(view().flex_row().flex_wrap().children(symbols())).child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(
                    text_field("Emoji", "Group emoji")
                        .flex_1()
                        .value(move || emoji.get())
                        .on_change(move |v: &str| emoji.set(v.to_owned()))
                        .on_submit(move |v: &str| set(v.trim())),
                )
                .child(dynamic(move || (!stored.get().is_empty()).then(|| pill("Remove Icon", move || set(""))))),
        )
    };
    view()
        .w_full()
        .pt_1()
        .gap_2()
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(dynamic(move || tarn_nsh_shared::sidebar::chosen_icon(&stored.get(), 14.)))
                .child(caption(name).text_color(Theme::space_label).flex_1())
                .child(tarn_nsh_shared::controls::icon_button(glyph_icon(glyphs::ELLIPSIS), "Change Group Icon", move || {
                    editing.set((!open()).then_some(id));
                })),
        )
        .child(dynamic(move || open().then(picker)))
}

fn rename_field(ui: Ui, key: TabKey) -> AnyElement {
    let draft = signal(untracked(|| ui.read(|s| s.tab_title(key))));
    let done = move || {
        if ui.renaming.get_untracked() == Some(key) {
            let typed = draft.get_untracked();
            ui.renaming.set(None);
            ui.act(|s| {
                s.rename_tab(key, &typed);
                Vec::new()
            });
        }
    };
    text_field("Name", "Tab name")
        .auto_focus(true)
        .flex_1()
        .value(move || draft.get())
        .on_change(move |v: &str| draft.set(v.to_owned()))
        .on_submit(move |_: &str| done())
        .into_element()
}

fn tab_card(ui: Ui, key: TabKey, title: String, url: String) -> View {
    let current = move || ui.read(|s| s.model.active == Some(key));
    let movable = move || ui.read(|s| !s.in_burner() && !s.move_targets(key).is_empty());
    view()
        .child(
            view()
                .flex_row()
                .items_center()
                .pl_3()
                .on_long_press(move |_: &PressEvent| tab_menu(ui, key))
                .child(dynamic(move || ui.read(|s| s.in_burner()).then(|| icon(icons::FLAME, Secure::warning))))
                .child(dynamic({
                    let url = url.clone();
                    move || {
                        let host = browser_core::command::host_of(&url).unwrap_or_default();
                        if host.is_empty() {
                            return image(super::logo(ui)()).w(px(TAB_ICON)).h(px(TAB_ICON)).mr_2().into_element();
                        }
                        tarn_nsh_shared::controls::site_tile(ui.read(|s| s.site_icon(&url)), &host, TAB_ICON).mr_2().into_element()
                    }
                }))
                .child(dynamic(move || {
                    if ui.renaming.get() == Some(key) {
                        return rename_field(ui, key);
                    }
                    label(move || SharedString::from(ui.read(|s| s.tab_title(key))))
                        .font_weight(FontWeight::SEMIBOLD)
                        .number_of_lines(1)
                        .flex_1()
                        .text_color(move || if ui.read(|s| s.model.lifecycle.live().any(|l| l == key)) { Theme::text() } else { Theme::asleep() })
                        .into_element()
                }))
                .child(tarn_nsh_shared::controls::icon_button(glyph_icon(glyphs::ELLIPSIS), "Tab Actions", move || tab_menu(ui, key)))
                .child(dynamic(move || movable().then(|| icon_button(icons::CHEVRON_RIGHT, "Move to Space", move || ui.show(Screen::Move(key))))))
                .child(dynamic(move || {
                    ui.read(|s| !s.in_burner())
                        .then(|| tarn_nsh_shared::controls::icon_button(glyph_icon(glyphs::LAYOUT_GRID), "Add to Tiles", move || toggle_tile(ui, key)))
                }))
                .child(dynamic(move || {
                    let menu = ui.read(|s| s.splits.menu(s.model.active, key));
                    (ui.wide() && menu.enabled).then(|| {
                        icon_button(icons::APP_WINDOW, menu.entry.label(), move || {
                            ui.act(|s| {
                                s.split_with(key);
                                Vec::new()
                            });
                            ui.show(Screen::Browse);
                        })
                    })
                }))
                .child(dynamic(move || {
                    (ui.wide() && ui.read(|s| s.splits.contains(key))).then(|| {
                        icon_button(icons::SHARE, "Remove from Split View", move || {
                            ui.act(|s| {
                                s.leave_split(key);
                                Vec::new()
                            })
                        })
                    })
                }))
                .child(dynamic(move || match ui.read(|s| s.return_url(key).filter(|_| s.model.tab(key).is_some_and(|t| t.kind == store::TabKind::Pinned))) {
                    Some(_) => icon_button(icons::MINUS, "Return to Pinned URL", move || {
                        ui.act(|s| {
                            s.return_to_pinned(key);
                            Vec::new()
                        })
                    }),
                    None => icon_button(icons::CLOSE, "Close Tab", move || {
                        tarn_nsh_shared::haptics::play(browser_core::haptics::Event::TabClosed);
                        ui.act(|s| {
                            s.close_or_unload(key);
                            Vec::new()
                        })
                    }),
                })),
        )
        .child(
            button()
                .accessibility_label(title.clone())
                .h(px(TAB_PREVIEW_HEIGHT))
                .mx_2()
                .mb_2()
                .overflow_hidden()
                .rounded(px(Theme::radius_row()))
                .bg(Theme::page)
                .active(|s| tarn_nsh_shared::motion::pressed(s.bg(Theme::panel_row)))
                .selected(current)
                .on_press(move || {
                    ui.act(|s| {
                        s.activate(key);
                        Vec::new()
                    });
                    ui.show(Screen::Browse);
                })
                .child(super::gesture::top_of_face(ui, key)),
        )
}

pub(super) fn default_levels(ui: Ui) -> View {
    levels(
        move || Some(ui.read_data(|s| s.default_level())),
        move |level| {
            if let Some(level) = level {
                set_default_level(ui, level, || {});
            }
        },
        false,
    )
}

/// Sets the profile's level, asking first when Lockdown would delete its site data.
pub(super) fn set_default_level(ui: Ui, level: ShieldLevel, cancelled: impl FnOnce() + 'static) {
    let set = move || {
        ui.act(|s| {
            s.set_default_level(level);
            Vec::new()
        })
    };
    let Some(profile) = ui.read(|s| s.shield_wipes_data(level)) else { return set() };
    let asked = ui.read(|s| s.model.profile());
    let options = alert_dialog()
        .title(browser_core::profiles::lockdown_question(&profile))
        .description(browser_core::profiles::LOCKDOWN_WIPE)
        .cancel("cancel", "Cancel")
        .destructive("confirm", "Use Lockdown")
        .close_on_escape(true);
    tarn_nsh_shared::confirm::ask_in(Some(ui.confirmations), options, true, move |answer| {
        // The answer is about the profile it named; a space switch while it was up voids it.
        if answer.as_deref() == Some("confirm") && ui.read(|s| s.model.profile()) == asked {
            set();
        } else {
            cancelled();
        }
    });
}

fn levels(current: impl Fn() -> Option<ShieldLevel> + Copy + 'static, set: impl Fn(Option<ShieldLevel>) + Copy + 'static, with_default: bool) -> View {
    let choices: Vec<(&str, Option<ShieldLevel>)> = [
        ("Profile Default", None),
        ("Standard", Some(ShieldLevel::Standard)),
        ("Strict", Some(ShieldLevel::Strict)),
        ("Lockdown", Some(ShieldLevel::Lockdown)),
    ]
    .into_iter()
    .filter(|(_, l)| with_default || l.is_some())
    .collect();
    segmented(
        if with_default { "site-shield" } else { "default-shield" },
        choices
            .into_iter()
            .map(|(name, level)| {
                (name.to_owned(), Box::new(move || current() == level) as Box<dyn Fn() -> bool>, Box::new(move || set(level)) as Box<dyn Fn()>)
            })
            .collect(),
    )
}

fn site_shield(ui: Ui) -> impl IntoElement {
    let host = move || ui.read(|s| s.active_host());
    let own = move || {
        ui.read(|s| {
            let (private, id) = s.model.profile()?;
            let host = s.active_host()?;
            s.core.has_override(private, id, &host).then(|| s.site_level()).flatten()
        })
    };
    view()
        .gap_3()
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(label(move || match host() {
                    Some(host) => format!("Level for {host}"),
                    None => "Open a site to choose its level.".into(),
                }))
                .child(dynamic(move || {
                    host()
                        .and_then(|_| browser_core::shield_card::stopped_chip(ui.read(|s| s.site_shield_total())).map(tarn_nsh_shared::controls::stopped_chip))
                })),
        )
        .child(dynamic(move || {
            host().map(|_| {
                levels(
                    own,
                    move |level| {
                        ui.act(|s| {
                            s.set_site_level(level);
                            Vec::new()
                        })
                    },
                    true,
                )
            })
        }))
        .child(super::cert::trusted(ui))
        .child(caption(move || {
            let default = ui.read_data(|s| s.default_level());
            match host() {
                Some(_) => browser_core::shield_card::site_shield_line(own(), default, ui.read(|s| s.site_shield_total())),
                None => format!("Profile default: {}", super::bars::level_name(Some(default))),
            }
        }))
        .child(caption(move || ui.read_data(|s| s.levels_note())))
        .child(when(move || host().is_some(), move || site_blocking(ui)))
        .child(sheets::site(ui))
}

fn site_blocking(ui: Ui) -> View {
    let pops = browser_core::site::POPUP_RULES.map(|(rule, name)| {
        let choose = move || {
            ui.act(|s| {
                s.set_site_popups(rule);
                Vec::new()
            })
        };
        (name.to_owned(), Box::new(move || ui.read(|s| s.site_popups()) == rule) as Box<dyn Fn() -> bool>, Box::new(choose) as Box<dyn Fn()>)
    });
    let toggle = move || {
        ui.act(|s| {
            s.set_site_paused(!s.site_paused());
            Vec::new()
        })
    };
    framed(view().child(switch_row("Block ads and trackers here", move || ui.read(|s| !s.site_paused()), toggle)).child(choice_row(
        "Pop-ups",
        "Windows this site may open.",
        segmented("Pop-ups", pops.into_iter().collect()),
    )))
}

pub(super) fn open_file(ui: Ui) {
    ui.show(Screen::Browse);
    ui.root.run(|| {
        drop(spawn(async move {
            let Some(file) = pick_files(nsh_core::picker::FilePickRequest::new(false, 1)).await.into_iter().next() else { return };
            let staged = browser_core::open_file::stage(&ui.read(|s| s.opened_dir()), &file.name, file.data.bytes());
            ui.act(|s| {
                match staged {
                    Ok(url) => s.open_file(&url),
                    Err(e) => s.notice = Some(format!("The file could not be opened: {e}")),
                }
                Vec::new()
            });
        }))
    });
}

pub fn share(ui: Ui, url: String) {
    spawn(async move {
        if !crate::platform::share(url.clone()).await {
            drop(set_clipboard_text(url));
            tarn_nsh_shared::haptics::play(browser_core::haptics::Event::Copied);
            ui.act(|s| {
                s.toast_as(browser_core::toast::Tone::Success, "Link copied".into());
                Vec::new()
            });
        }
    });
}

fn layout_choice(ui: Ui) -> impl IntoElement {
    let offered = computed(move || {
        let size = window();
        Layout::offered(size.width.0, size.height.0)
    });
    dynamic(move || {
        let layouts = offered.get();
        let mac = layouts.contains(&Layout::Mac);
        view()
            .gap_2()
            .child(section("Layout"))
            .child(segmented(
                "layout",
                layouts
                    .into_iter()
                    .map(|layout| {
                        (
                            layout.label().to_owned(),
                            Box::new(move || {
                                let size = window();
                                browser_core::layout::effective(ui.read_data(|s| s.layout), size.width.0, size.height.0) == layout
                            }) as Box<dyn Fn() -> bool>,
                            Box::new(move || ui.act(|s| s.set_layout(layout))) as Box<dyn Fn()>,
                        )
                    })
                    .collect(),
            ))
            .child(when(
                move || {
                    let size = window();
                    browser_core::layout::effective(ui.read_data(|s| s.layout), size.width.0, size.height.0) == Layout::Gesture
                },
                || {
                    caption(
                        "Gestures keeps one slim bar at the bottom: swipe it sideways to switch tabs, up to see every tab, and down to give the page the room.",
                    )
                    .number_of_lines(0)
                    .px_1()
                },
            ))
            .child(mac.then(|| {
                caption("Mac arranges Tarn like the Mac app, with a sidebar, a toolbar and desktop-sized controls for a pointer and keyboard.")
                    .number_of_lines(0)
                    .px_1()
            }))
    })
}

/// Settings › Appearance › Design, above the window's rows: where the Mac layout lists tabs.
pub(super) fn layout_rows(ui: Ui) -> Vec<AnyElement> {
    let pick = move |top: bool| {
        ui.act(|s| {
            if s.tabs_on_top() != top {
                s.toggle_tabs_on_top();
            }
            Vec::new()
        })
    };
    let tabs = move || {
        segmented(
            "tabs-on-top",
            vec![
                (
                    "Sidebar".to_owned(),
                    Box::new(move || !ui.read_data(|s| s.tabs_on_top())) as Box<dyn Fn() -> bool>,
                    Box::new(move || pick(false)) as Box<dyn Fn()>,
                ),
                ("Top".to_owned(), Box::new(move || ui.read_data(|s| s.tabs_on_top())) as Box<dyn Fn() -> bool>, Box::new(move || pick(true)) as Box<dyn Fn()>),
            ],
        )
    };
    let set_margin = move |margin: u8| {
        ui.act(|s| {
            if let Err(e) = browser_core::frame::set_margin(&s.core.disk, margin) {
                s.toast_as(browser_core::toast::Tone::Warning, e);
            }
            s.apply_theme();
            Vec::new()
        })
    };
    let margin = move || ui.read_data(|s| browser_core::frame::margin(&s.core.disk));
    let presets = move || {
        segmented(
            "frame",
            browser_core::frame::Preset::ALL
                .into_iter()
                .map(|p| {
                    (
                        p.label().to_owned(),
                        Box::new(move || browser_core::frame::Preset::of(margin()) == p) as Box<dyn Fn() -> bool>,
                        Box::new(move || set_margin(p.margin())) as Box<dyn Fn()>,
                    )
                })
                .collect(),
        )
    };
    let thickness = move || {
        segmented(
            "frame-thickness",
            browser_core::frame::STEPS
                .into_iter()
                .map(|m| {
                    (
                        format!("{m} pt"),
                        Box::new(move || browser_core::frame::snap(margin()) == m) as Box<dyn Fn() -> bool>,
                        Box::new(move || set_margin(m)) as Box<dyn Fn()>,
                    )
                })
                .collect(),
        )
    };
    vec![
        switch_line(ui, browser_core::quick_links::SHOW, browser_core::quick_links::SHOW_LABEL, browser_core::quick_links::SHOW_NOTE),
        super::quick_links::settings_row(ui),
        mac_only(ui, move || choice_row("Tabs", "In the sidebar, or in a strip across the top with the sidebar hidden.", tabs())),
        mac_only(ui, move || {
            choice_row("Design", format!("{} {}", browser_core::settings::DESIGN_NOTE.0, browser_core::settings::DESIGN_NOTE.1), toolbar_design(ui))
        }),
        mac_only(ui, move || choice_row("Frame", "The room between the page and the window.", presets())),
        when(move || ui.mac.get() && margin() > 0, move || choice_row("Thickness", "How wide the frame is.", thickness())).into_element(),
    ]
}

fn toolbar_design(ui: Ui) -> View {
    use browser_core::prefs::ToolbarDesign;
    segmented(
        "toolbar-design",
        ToolbarDesign::ALL
            .into_iter()
            .map(|design| -> Segment {
                (
                    design.name().to_owned(),
                    Box::new(move || ui.read_data(|s| ToolbarDesign::of(&s.core.disk)) == design),
                    Box::new(move || {
                        ui.act(|s| {
                            for (switch, on) in design.switches() {
                                s.set_choice(switch, on);
                            }
                            Vec::new()
                        })
                    }),
                )
            })
            .collect(),
    )
}

/// Settings › Appearance › Design, below Corners: the Mac layout's sidebar; the address stays in the toolbar on touch.
pub(super) fn sidebar_rows(ui: Ui) -> Vec<AnyElement> {
    use browser_core::prefs::{
        DIM_SLEEPING, FAVORITES_EVERYWHERE, LEFT_HANDED, PLUS_BAR, PULL_REQUEST_GROUP, SHRINK_BAR, SIDEBAR_BOOKMARKS, SIDEBAR_CARDS, SIDEBAR_CHATS, TAB_CARDS,
        TileShape, UNREAD_DOTS,
    };
    use browser_core::settings::{FAVORITES_NOTE, GROUPS_NOTE, PREVIEWS_NOTE, UNREAD_NOTE};
    let phone_only = move |row: fn(Ui) -> View| when(move || super::phone::on(ui), move || row(ui)).into_element();
    vec![
        phone_only(|ui| {
            choice_row(
                "Address bar",
                "The page's address in the bar, or a wide New Tab button with the address above it.",
                switch_choice(ui, PLUS_BAR, [("Address", false), ("Big plus", true)]),
            )
        }),
        phone_only(|ui| {
            choice_row("Tab overview", "Small pages side by side, or one wide card per row.", switch_choice(ui, TAB_CARDS, [("Grid", false), ("Cards", true)]))
        }),
        phone_only(|ui| view().child(switch_line(ui, SHRINK_BAR, "Shrink the bar", "While you read on, only the address stays in view."))),
        phone_only(|ui| view().child(switch_line(ui, LEFT_HANDED, "Left-handed bar", "The menu moves to the left, the tabs button to the right."))),
        super::calendar::settings_line(ui),
        switch_line(ui, PULL_REQUEST_GROUP, "Group pull requests", "Pull and merge request tabs you open from now on gather under the pinned tabs."),
        switch_line(ui, FAVORITES_EVERYWHERE, "Favorites in every space", FAVORITES_NOTE),
        mac_only(ui, move || choice_row("Pinned sites", TileShape::NOTE, tile_shape_choice(ui))),
        mac_only(ui, move || {
            choice_row(
                "Groups and folders",
                format!("{} {}", GROUPS_NOTE.0, GROUPS_NOTE.1),
                switch_choice(ui, SIDEBAR_CARDS, [("Cards", true), ("Classic", false)]),
            )
        }),
        mac_only(ui, move || switch_line(ui, SIDEBAR_CHATS, "Chats", "Your latest assistant chats under the pinned sites, while the profile's AI is on.")),
        mac_only(ui, move || switch_line(ui, SIDEBAR_BOOKMARKS, "Bookmarks", "The profile's bookmarks and folders, folded until you open them.")),
        mac_only(ui, move || switch_line(ui, UNREAD_DOTS, "Mark changed tabs", format!("{} {}", UNREAD_NOTE.0, UNREAD_NOTE.1))),
        mac_only(ui, move || {
            switch_line(ui, DIM_SLEEPING, "Dim sleeping tabs", "Grey out the icons of tabs that sleep to save memory, with a moon beside them.")
        }),
        mac_only(ui, move || choice_row("Tab previews", format!("{} {}", PREVIEWS_NOTE.0, PREVIEWS_NOTE.1), tab_previews(ui))),
        mac_only(ui, move || auto_hide_line(ui)),
    ]
}

/// Settings › Protection › Sites › Muted sites: the profile's muted sites, each with Unmute.
fn muted_sites(ui: Ui) -> impl IntoElement {
    listed_sites(ui, ["Muted sites", "Sites whose sound stays off in this profile.", "Unmute"], |s| s.muted_sites(), |s, host| s.unmute_site(&host))
}

/// The profile's sites with blocking paused, each with Turn On.
fn paused_sites(ui: Ui) -> impl IntoElement {
    let title = layout::SiteSection::Paused.title();
    listed_sites(
        ui,
        [title, "Dangerous sites stay blocked there.", "Turn On"],
        |s| s.paused_sites(),
        |s, host| {
            s.set_host_paused(host, false);
            Vec::new()
        },
    )
}

fn listed_sites(
    ui: Ui,
    [title, about, does]: [&'static str; 3],
    read: fn(&super::AppShell) -> Vec<String>,
    undo: fn(&mut super::AppShell, String) -> Vec<crate::shell::Effect>,
) -> impl IntoElement {
    dynamic(move || {
        let sites = ui.read(read);
        (!sites.is_empty()).then(|| {
            let rows = sites.into_iter().map(move |host| {
                let undone = {
                    let host = host.clone();
                    move || ui.act(|s| undo(s, host.clone()))
                };
                view()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .min_h(px(TOUCH_TARGET))
                    .px_3()
                    .relative()
                    .child(tarn_nsh_shared::grouped::rule())
                    .child(label(browser_core::text::bounded_title(&host)).flex_1().number_of_lines(1))
                    .child(pill(does, undone))
                    .into_element()
            });
            view().gap_2().child(section_with(title, about)).child(framed(view().children(rows.collect::<Vec<_>>())))
        })
    })
}

fn tab_previews(ui: Ui) -> View {
    use browser_core::prefs::{HOVER_CARDS, PAGE_PREVIEWS};
    let shown = move || ui.read_data(|s| (s.switch_on(HOVER_CARDS), s.switch_on(PAGE_PREVIEWS)));
    let set = move |cards: bool, page: bool| {
        ui.act(|s| {
            s.set_switch(HOVER_CARDS, cards);
            s.set_switch(PAGE_PREVIEWS, page);
            Vec::new()
        })
    };
    segmented(
        "tab-previews",
        [("Page", (true, true)), ("Title", (true, false)), ("Off", (false, false))]
            .into_iter()
            .map(|(name, (cards, page))| -> Segment {
                (
                    name.to_owned(),
                    Box::new(move || {
                        let (on, pictured) = shown();
                        on == cards && (!on || pictured == page)
                    }),
                    Box::new(move || set(cards, page)),
                )
            })
            .collect(),
    )
}

fn mac_only<E: IntoElement>(ui: Ui, row: impl Fn() -> E + 'static) -> AnyElement {
    when(move || ui.mac.get(), row).into_element()
}

fn switch_choice(ui: Ui, switch: browser_core::prefs::Switch, choices: [(&str, bool); 2]) -> View {
    segmented(
        switch.key,
        choices
            .into_iter()
            .map(|(name, on)| -> Segment {
                (
                    name.to_owned(),
                    Box::new(move || ui.read_data(|s| s.switch_on(switch)) == on),
                    Box::new(move || {
                        ui.act(|s| {
                            s.set_switch(switch, on);
                            Vec::new()
                        })
                    }),
                )
            })
            .collect(),
    )
}

fn tile_shape_choice(ui: Ui) -> View {
    use browser_core::prefs::{SMALL_TILES, TileShape, WIDE_TILES};
    let shape = move || ui.read_data(|s| TileShape::new(s.switch_on(SMALL_TILES), s.switch_on(WIDE_TILES)));
    segmented(
        "tile-shape",
        TileShape::NAMES
            .iter()
            .enumerate()
            .map(|(ix, name)| -> Segment {
                (
                    (*name).to_owned(),
                    Box::new(move || shape().index() == ix),
                    Box::new(move || {
                        ui.act(|s| {
                            for (switch, on) in TileShape::from_index(ix).switches() {
                                s.set_switch(switch, on);
                            }
                            Vec::new()
                        })
                    }),
                )
            })
            .collect(),
    )
}

fn switch_segment(ui: Ui, switch: browser_core::prefs::Switch, name: &str, on: bool) -> Segment {
    (
        name.to_owned(),
        Box::new(move || ui.read_data(|s| s.switch_on(switch)) == on),
        Box::new(move || {
            ui.act(|s| {
                s.set_switch(switch, on);
                Vec::new()
            })
        }),
    )
}

fn switch_line(ui: Ui, switch: browser_core::prefs::Switch, name: &'static str, about: impl Into<SharedString>) -> AnyElement {
    let flip = move || {
        ui.act(|s| {
            s.set_choice(switch, !s.switch_on(switch));
            Vec::new()
        })
    };
    described(switch_row(name, move || ui.read_data(|s| s.switch_on(switch)), flip), about.into()).into_element()
}

fn auto_hide_line(ui: Ui) -> AnyElement {
    use browser_core::prefs::AUTO_HIDE_SIDEBAR;
    let flip = move || {
        ui.act(|s| {
            s.set_auto_hide_sidebar(!s.switch_on(AUTO_HIDE_SIDEBAR));
            Vec::new()
        })
    };
    let about = "The sidebar hides and slides in over the page while the pointer rests at the left edge; the sidebar button shows it too.";
    described(switch_row("Hide sidebar automatically", move || ui.read_data(|s| s.switch_on(AUTO_HIDE_SIDEBAR)), flip), about).into_element()
}

fn pane_heading(name: &'static str) -> impl IntoElement {
    label(name).text_size(px(TEXT_TITLE)).font_weight(FontWeight::BOLD).pt_4()
}

pub(super) fn leave_settings(ui: Ui) {
    if ui.settings_query.with_untracked(|q| !q.is_empty()) {
        ui.settings_query.set(String::new());
    }
    if ui.settings_folds.with_untracked(|f| !f.is_empty()) {
        ui.settings_folds.set(Vec::new());
    }
    if ui.settings_pane.get_untracked() != Pane::Profile {
        ui.settings_pane.set(Pane::Profile);
    }
}

/// The touch Settings page a pane's page steps back to: its tab from a pane under More, the
/// first tab from another tab.
fn touch_up(pane: Pane) -> Option<Pane> {
    let tab = panes::tab_of(pane);
    if TABS[tab].more.contains(&pane) { Some(panes::first(tab)) } else { (tab != 0).then_some(Pane::Profile) }
}

fn page_title(pane: Pane) -> &'static str {
    let tab = panes::tab_of(pane);
    match TABS[tab].name {
        _ if TABS[tab].more.contains(&pane) => panes::name(pane),
        "" => "Settings",
        name => name,
    }
}

pub(super) fn settings_back(ui: Ui) -> bool {
    let up = (!ui.mac.get_untracked()).then(|| touch_up(ui.settings_pane.get_untracked())).flatten();
    if let Some(up) = up {
        ui.settings_pane.set(up);
    }
    up.is_some()
}

pub(super) fn tab_name(ui: Ui, tab: usize) -> String {
    match TABS[tab].name {
        "" => ui
            .read_data(|s| {
                let current = s.model.profile();
                s.profiles().into_iter().find(|p| current == Some((p.is_private, p.id))).map(|p| p.name)
            })
            .unwrap_or_else(|| panes::name(Pane::Profile).to_owned()),
        name => name.to_owned(),
    }
}

fn offered(ui: Ui, pane: Pane) -> bool {
    untracked(|| match pane {
        Pane::Ai => tarn_nsh_shared::assistant::offered(super::assistant::Host(ui)),
        Pane::Extensions => !ui.mac.get() || !ui.read(|s| s.model.private()),
        _ => true,
    })
}

fn has_fold(ui: Ui, fold: Fold) -> bool {
    match fold {
        Fold::Week
        | Fold::SearchMore
        | Fold::Downloads
        | Fold::Blocking
        | Fold::Sites
        | Fold::About
        | Fold::Themes
        | Fold::Effects
        | Fold::Window
        | Fold::ExtensionAccess
        | Fold::Commands
        | Fold::Chats => true,
        Fold::Links => crate::platform::RECEIVES_LINKS,
        Fold::Connections => shield::update::configured(),
        Fold::Motion => untracked(|| ui.mac.get()),
        Fold::OfficialExtensions => browser_core::extensions::install::catalog_configured(),
        Fold::Passkeys | Fold::AgentControl | Fold::Engine => false,
    }
}

fn nav_row(
    glyph: &'static str,
    title: &str,
    summary: impl IntoReactive<SharedString>,
    open: impl Fn() -> bool + 'static,
    press: impl Fn() + 'static,
) -> nsh_base::ButtonElement {
    button()
        .accessibility_label(SharedString::from(title.to_owned()))
        .flex_row()
        .items_center()
        .gap_3()
        .min_h(px(TOUCH_TARGET))
        .px_3()
        .py_2()
        .relative()
        .child(tarn_nsh_shared::grouped::rule())
        .active(|s| tarn_nsh_shared::motion::pressed(s.bg(Theme::pressed)))
        .on_press(press)
        .child(glyph_icon(glyph))
        .child(view().flex_1().min_w(px(0.)).child(label(title.to_owned()).number_of_lines(1)).child(small(summary).number_of_lines(0)))
        .child(dynamic(move || {
            Some(view().text_color(Theme::faint).child(glyphs::icon(if open() { glyphs::CHEVRON_DOWN } else { glyphs::CHEVRON_RIGHT }, 14.)))
        }))
}

fn about(fold: Fold) -> &'static str {
    panes::fold_info(fold).summary
}

/// A pane kept under More: its row opens it below the group (`inline`), or as a page of its own.
fn more_row(ui: Ui, pane: Pane, inline: bool) -> nsh_base::ButtonElement {
    let open = computed(move || ui.settings_pane.get() == pane);
    let main = panes::first(panes::tab_of(pane));
    let press = move || ui.settings_pane.set(if open.get_untracked() { main } else { pane });
    nav_row(panes::icon(pane), panes::name(pane), panes::info(pane).summary, move || inline && open.get(), press)
}

/// The More heading over `folds`, joined by the tab's More panes when `pane` is its last main pane.
fn more(ui: Ui, pane: Pane, folds: Folds) -> View {
    let inline = untracked(|| ui.mac.get());
    let tab = &TABS[panes::tab_of(pane)];
    let panes = if tab.main.last() == Some(&pane) { tab.more } else { &[] };
    let folds = panes.iter().filter(|p| offered(ui, **p)).fold(folds, |f, &p| f.row(more_row(ui, p, inline)));
    view().gap_2().children((!folds.is_empty()).then(|| view().child(section("More")).child(folds.view())))
}

fn tab_rows(ui: Ui) -> View {
    framed(group().children((1..TABS.len()).map(move |ix| {
        let shown: Vec<Pane> = TABS[ix].main.iter().chain(TABS[ix].more).copied().filter(|p| offered(ui, *p)).collect();
        let summary = match shown.as_slice() {
            [one] => panes::info(*one).summary.to_owned(),
            many => many.iter().map(|p| panes::name(*p)).collect::<Vec<_>>().join(", "),
        };
        nav_row(panes::TAB_ICONS[ix], TABS[ix].name, summary, || false, move || ui.settings_pane.set(panes::first(ix))).into_element()
    })))
}

/// A Settings tab: the panes it shows first, then the five other tabs under the touch Profile;
/// the pane of More that is open follows below them where it opens inline.
pub(super) fn tab_body(ui: Ui, tab: usize, body: fn(Ui, Pane) -> Option<View>) -> View {
    let inline = untracked(|| ui.mac.get());
    let t = &TABS[tab];
    let headed = t.main.len() > 1;
    let main: Vec<View> = t
        .main
        .iter()
        .filter(|p| offered(ui, **p))
        .filter_map(|&p| body(ui, p).map(|b| if headed { view().gap_2().child(pane_heading(panes::name(p))).child(b) } else { b }))
        .collect();
    let open = inline.then(|| {
        dynamic(move || {
            TABS[tab].more.contains(&ui.settings_pane.get()).then(|| untracked(|| view().pl_2().children(body(ui, ui.settings_pane.get_untracked()))))
        })
    });
    view().gap_2().children(main).when(tab == 0 && !inline, |v| v.child(tab_rows(ui))).children(open)
}

fn hits(ui: Ui, query: &str) -> Vec<Hit> {
    panes::search(query).into_iter().filter(|h| offered(ui, h.pane) && h.fold.is_none_or(|f| has_fold(ui, f))).collect()
}

fn open_hit(ui: Ui, hit: Hit) {
    ui.settings_pane.set(hit.pane);
    if let Some(fold) = hit.fold.filter(|f| !ui.settings_folds.with_untracked(|open| open.contains(f))) {
        ui.settings_folds.update(|open| open.push(fold));
    }
    ui.settings_query.set(String::new());
}

/// Beside the name of a space that keeps its own sign-ins.
pub(super) fn separate_mark(ui: Ui) -> impl IntoElement {
    dynamic(move || ui.read(|s| s.model.current_space().is_some_and(|c| c.space.data_store_uuid.is_some())).then(tarn_nsh_shared::sidebar::separate_mark))
}

/// The page outside Settings a palette command of `settings_layout::elsewhere` opens.
fn elsewhere_screen(ui: Ui, command: browser_core::palette::Command) -> Option<Screen> {
    use browser_core::palette::Command;
    match command {
        Command::OpenNotes => Some(Screen::Notes),
        Command::OpenSnippets => Some(Screen::SnippetList),
        Command::KeyboardShortcuts => untracked(|| ui.mac.get()).then_some(Screen::Shortcuts),
        _ => None,
    }
}

/// Every site with a setting of the profile, once each; a row opens Protection › Sites.
fn sites(ui: Ui) -> impl IntoElement {
    dynamic(move || {
        let entries = ui.read_data(|s| {
            s.site_overrides()
                .into_iter()
                .map(|(h, _)| (layout::SiteSection::Overrides, h))
                .chain(s.permissions().into_iter().map(|p| (layout::SiteSection::Answers, p.site)))
                .chain(s.cert_exceptions().into_iter().map(|e| (layout::SiteSection::Certificates, e.host)))
                .chain(s.space_rule_rows().into_iter().map(|(_, h, _)| (layout::SiteSection::SpaceRules, h)))
                .collect::<Vec<_>>()
        });
        let open = move || open_hit(ui, Hit { pane: Pane::Privacy, fold: Some(Fold::Sites) });
        Some(view().gap_2().child(section("Sites")).child(framed(panes::sites(panes::site_rows(entries), open))).into_element())
    })
}

pub(super) fn search_results(ui: Ui) -> impl IntoElement {
    dynamic(move || {
        let found = ui.settings_query.with(|q| hits(ui, q));
        let away: Vec<_> = ui.settings_query.with(|q| panes::elsewhere(q)).into_iter().filter_map(|e| Some((e, elsewhere_screen(ui, e.command)?))).collect();
        if found.is_empty() && away.is_empty() {
            return Some(empty_state("No settings match.").into_element());
        }
        let away = away.into_iter().map(move |(e, screen)| {
            nav_row(
                glyphs::EXTERNAL_LINK,
                e.name,
                e.summary,
                || false,
                move || {
                    ui.settings_query.set(String::new());
                    ui.show(screen);
                },
            )
            .into_element()
        });
        let rows = found.into_iter().map(move |hit| {
            let (title, summary) = match hit.fold {
                Some(f) => (panes::fold_info(f).title, format!("{} · {}", panes::name(hit.pane), about(f))),
                None => (panes::name(hit.pane), panes::info(hit.pane).summary.to_owned()),
            };
            nav_row(panes::icon(hit.pane), title, summary, || false, move || open_hit(ui, hit)).into_element()
        });
        Some(framed(group().children(rows.chain(away).collect::<Vec<_>>())).into_element())
    })
}

pub(super) fn search_field(ui: Ui) -> Input {
    let query = ui.settings_query;
    text_field("Search settings", "Search settings")
        .value(move || query.get())
        .on_change(move |q: &str| query.set(q.to_owned()))
        .auto_capitalize(AutoCapitalize::None)
}

pub(super) fn searching(ui: Ui) -> bool {
    ui.settings_query.with(|q| !q.trim().is_empty())
}

pub(super) fn settings(ui: Ui) -> impl IntoElement {
    let page = computed(move || {
        let pane = ui.settings_pane.get();
        let tab = panes::tab_of(pane);
        (tab, TABS[tab].more.contains(&pane).then_some(pane))
    });
    let searching = computed(move || searching(ui));
    view().gap_2().child(when(move || page.get() == (0, None), move || search_field(ui))).child(dynamic(move || {
        let (tab, more) = page.get();
        Some(match (searching.get(), more) {
            (true, _) => search_results(ui).into_element(),
            (false, Some(pane)) => untracked(|| view().children(pane_body(ui, pane))).into_element(),
            (false, None) => untracked(|| tab_body(ui, tab, pane_body)).into_element(),
        })
    }))
}

#[derive(Clone, Copy)]
pub(super) struct Notes(pub(super) Ui);

impl tarn_nsh_shared::snippets::Host for Notes {
    fn profile(self) -> Option<store::Id> {
        self.0.read_data(|s| s.model.profile().filter(|(private, _)| !private).map(|(_, id)| id))
    }
    fn with_store<R>(self, f: impl FnOnce(&store::Store) -> R) -> R {
        self.0.read_data(|s| f(&s.core.disk))
    }
    fn changed(self) {
        self.0.act(|s| {
            s.snippets_changed();
            Vec::new()
        });
    }
    fn warn(self, text: String) {
        self.0.act(|s| {
            s.toast_as(browser_core::toast::Tone::Warning, text);
            Vec::new()
        });
    }
}

impl tarn_nsh_shared::easels::Host for Notes {
    fn profile(self) -> Option<store::Id> {
        tarn_nsh_shared::snippets::Host::profile(self)
    }
    fn with_store<R>(self, f: impl FnOnce(&store::Store) -> R) -> R {
        tarn_nsh_shared::snippets::Host::with_store(self, f)
    }
    fn open(self, url: &str) {
        self.0.show(Screen::Browse);
        let url = url.to_owned();
        self.0.act(move |s| {
            s.new_tab(Some(&url));
            Vec::new()
        });
    }
    fn level_of(self, url: &url::Url) -> shield::ShieldLevel {
        tarn_nsh_shared::assistant::Host::level_of(super::assistant::Host(self.0), url)
    }
    fn refresh(self, step: tarn_nsh_shared::easels::RefreshStep) {
        super::hidden::refresh(self.0, step);
    }
}

impl tarn_nsh_shared::notes::Host for Notes {
    fn profile(self) -> Option<store::Id> {
        tarn_nsh_shared::snippets::Host::profile(self)
    }
    fn with_store<R>(self, f: impl FnOnce(&store::Store) -> R) -> R {
        tarn_nsh_shared::snippets::Host::with_store(self, f)
    }
    fn ask(self, note: &store::Note) {
        super::assistant::open(self.0, false);
        self.0.chat.attach_note(super::assistant::Host(self.0), note);
    }
    fn export(self, markdown: String) {
        let ui = self.0;
        spawn(async move {
            let path = browser_core::shield_card::export_path(browser_core::notes::EXPORT_NAME);
            if let Some(path) = path.ok().filter(|path| std::fs::write(path, &markdown).is_ok())
                && crate::platform::share_file(path).await
            {
                return;
            }
            ui.act(|s| {
                s.notice = Some("Tarn could not share the notes.".to_owned());
                Vec::new()
            });
        });
    }
}

pub(super) fn pane_body(ui: Ui, pane: Pane) -> Option<View> {
    let body = view().gap_2();
    Some(match pane {
        Pane::Profile => body.child(sheets::shield_card(ui)).child(spaces(ui)).child(super::mac::settings::profiles(ui)).child(sites(ui)).child(more(
            ui,
            pane,
            Folds::default().fold(ui.settings_folds, Fold::Week, glyphs::GAUGE, None, move || sheets::shield_week(ui).into_element()),
        )),
        Pane::General => body.child(framed(group().child(row(icons::SPARKLES, "Set Up Tarn Again…", move || super::onboarding::open(ui))))).child(more(
            ui,
            pane,
            Folds::default().fold(ui.settings_folds, Fold::About, glyphs::INFO, None, move || {
                view()
                    .flex_row()
                    .flex_wrap()
                    .gap_2()
                    .child(link_pill(ui, browser_core::LICENCE, browser_core::LICENCE_URL))
                    .child(link_pill(ui, "Source code", browser_core::SOURCE_URL))
                    .child(link_pill(ui, "Privacy notice", browser_core::PRIVACY_URL))
                    .child(link_pill(ui, "Imprint", browser_core::IMPRINT_URL))
                    .child(pill("Open-source licences", move || ui.show(Screen::Licences)))
                    .into_element()
            }),
        )),
        Pane::Appearance => body.child(layout_choice(ui)).child(super::appearance::pane(ui)),
        Pane::Tabs => body
            .child(section_with("Memory", "Sleeping tabs reload when you return; pinned tabs, tiles and tabs playing media stay awake."))
            .child(framed(
                group()
                    .child(choice_row(
                        "Tabs kept awake",
                        "Fewer saves memory.",
                        tab_choices(ui, "Tabs kept awake", LIVE_TABS_KEY, LIVE_TABS.to_vec(), LIVE_TABS_DEFAULT),
                    ))
                    .child(choice_row(
                        "Sleep background tabs after",
                        "Sooner when memory is short or the device saves power.",
                        tab_choices(ui, "Sleep background tabs after", SLEEP_AFTER_KEY, sleep_after_options(), SLEEP_AFTER_DEFAULT),
                    ))
                    .child(choice_row(
                        "Close unused tabs after",
                        "Clean Up and this choice move them to the Archived Tabs bookmarks.",
                        choices(
                            "Close unused tabs after",
                            browser_core::closed::ARCHIVE_AFTER
                                .iter()
                                .enumerate()
                                .map(|(ix, (name, _))| {
                                    (
                                        (*name).to_owned(),
                                        Box::new(move || ui.read_data(|s| browser_core::closed::archive_after_index(&s.core.disk)) == ix)
                                            as Box<dyn Fn() -> bool>,
                                        Box::new(move || {
                                            ui.act(|s| {
                                                s.set_archive_after(ix);
                                                Vec::new()
                                            })
                                        }) as Box<dyn Fn()>,
                                    )
                                })
                                .collect(),
                        ),
                    )),
            ))
            .child(section("New tab opens"))
            .child(segmented(
                "new-tab-opens",
                [("Address bar", false), ("Empty tab", true)]
                    .into_iter()
                    .map(|(name, empty)| switch_segment(ui, browser_core::prefs::NEW_TAB_START_PAGE, name, empty))
                    .collect(),
            ))
            .child(section("After closing a tab"))
            .child(segmented(
                "after-closing-a-tab",
                [("Next tab", false), ("Previous tab", true)]
                    .into_iter()
                    .map(|(name, previous)| switch_segment(ui, browser_core::prefs::CLOSE_SELECTS_PREVIOUS, name, previous))
                    .collect(),
            ))
            .children(crate::platform::PICTURE_IN_PICTURE.then(|| {
                framed(group().child(switch_line(
                    ui,
                    browser_core::prefs::AUTO_PICTURE_IN_PICTURE,
                    "Picture in Picture when switching tabs",
                    "A playing video floats while you are in another tab. Only a video playing with sound; it goes back into its page when you return.",
                )))
            })),
        Pane::Search => body
            .child(section("Search engine"))
            .child(choices(
                "Search engine",
                ENGINES
                    .iter()
                    .enumerate()
                    .map(|(ix, engine)| {
                        (
                            engine.name.to_owned(),
                            Box::new(move || ui.read_data(|s| s.search_engine()) == ix) as Box<dyn Fn() -> bool>,
                            Box::new(move || {
                                ui.act(|s| {
                                    s.set_search_engine(ix);
                                    Vec::new()
                                })
                            }) as Box<dyn Fn()>,
                        )
                    })
                    .collect(),
            ))
            .child(section("Suggestions"))
            .child(framed(group().child(described(
                switch_row(
                    "Suggest open tabs and history",
                    move || ui.read_data(|s| s.suggesting()),
                    move || {
                        ui.act(|s| {
                            let on = s.suggesting();
                            s.set_setting_on(SUGGESTIONS, !on)
                        })
                    },
                ),
                browser_core::settings::SUGGESTIONS_NOTE,
            ))))
            .child(more(ui, pane, {
                let folds = Folds::default().fold(ui.settings_folds, Fold::SearchMore, glyphs::ZAP, None, move || {
                    framed(
                        group()
                            .child(described(
                                switch_row(
                                    "Search the text of visited pages",
                                    move || ui.read_data(|s| s.setting_on(crate::scripts::HISTORY_TEXT)),
                                    move || {
                                        ui.act(|s| {
                                            let on = s.setting_on(crate::scripts::HISTORY_TEXT);
                                            s.set_setting_on(crate::scripts::HISTORY_TEXT, !on)
                                        })
                                    },
                                ),
                                "Keeps up to 4 KB of each page's text on this device for History search. Never in a private space; turning it off deletes it.",
                            ))
                            .child(described(
                                switch_row(
                                    "Search shortcuts",
                                    move || ui.read_data(|s| s.search_shortcuts()),
                                    move || {
                                        ui.act(|s| {
                                            let on = s.search_shortcuts();
                                            s.set_setting_on(SEARCH_SHORTCUTS, !on)
                                        })
                                    },
                                ),
                                SEARCH_SHORTCUTS_NOTE,
                            )),
                    )
                    .into_element()
                });
                let folds = if crate::platform::RECEIVES_LINKS {
                    folds.fold(ui.settings_folds, Fold::Links, glyphs::LINK, None, move || {
                        use browser_core::prefs::{LOCALHOST_FROM_APPS_MOBILE, MINI_WINDOW, MINI_WINDOW_CHOICES, MINI_WINDOW_NOTE};
                        let mini = when(
                            move || ui.read_data(|s| s.mini_windows),
                            move || {
                                choice_row(
                                    "Open links from other apps in",
                                    format!("{} {}", MINI_WINDOW_NOTE.0, MINI_WINDOW_NOTE.1),
                                    switch_choice(ui, MINI_WINDOW, [(MINI_WINDOW_CHOICES[0], true), (MINI_WINDOW_CHOICES[1], false)]),
                                )
                            },
                        );
                        let localhost = switch_line(ui, LOCALHOST_FROM_APPS_MOBILE, "Open localhost links from other apps", LOCALHOST_NOTE);
                        framed(group().child(mini).child(localhost)).into_element()
                    })
                } else {
                    folds
                };
                folds.fold(ui.settings_folds, Fold::Downloads, glyphs::FOLDER, None, move || {
                    framed(group().child(described(
                        switch_row(
                            "Sort downloads into folders",
                            move || ui.read_data(|s| s.setting_on(crate::scripts::SORT_DOWNLOADS)),
                            move || {
                                ui.act(|s| {
                                    let on = s.setting_on(crate::scripts::SORT_DOWNLOADS);
                                    s.set_setting_on(crate::scripts::SORT_DOWNLOADS, !on)
                                })
                            },
                        ),
                        "Images, Videos, Audio, Documents, Archives and Installers inside Downloads.",
                    )))
                    .into_element()
                })
            })),
        Pane::Privacy => {
            let lists_on = move || ui.read_data(|s| FILTER_SWITCHES.iter().filter(|(key, _, _)| s.filter_switch(key)).count());
            let site_settings =
                move || ui.read_data(|s| s.site_overrides().len() + s.permissions().len() + s.cert_exceptions().len() + s.space_rule_rows().len());
            body.child(
                Folds::default()
                    .fold(
                        ui.settings_folds,
                        Fold::Blocking,
                        glyphs::SHIELD_CHECK,
                        move || Some(SharedString::from(layout::blocking_summary(lists_on(), FILTER_SWITCHES.len()))),
                        move || {
                            view()
                                .gap_2()
                                .child(section_with("Filter lists", "Shield's built-in rules always apply. Nothing is accepted or refused for you."))
                                .child(framed(
                                    group().child(
                                        FILTER_SWITCHES
                                            .iter()
                                            .map(|(key, name, _)| {
                                                switch_row(
                                                    *name,
                                                    move || ui.read_data(|s| s.filter_switch(key)),
                                                    move || {
                                                        if browser_core::site::SET_SWITCHES.iter().any(|(_, set, _)| set == key) {
                                                            ui.act(|s| {
                                                                if let Some(change) = s.toggle_set_switch(key) {
                                                                    s.sets_switched(change);
                                                                }
                                                                Vec::new()
                                                            });
                                                            return;
                                                        }
                                                        ui.act(|s| {
                                                            if s.set_filter_switch(key, !s.filter_switch(key)) {
                                                                s.filters_switched();
                                                            }
                                                            Vec::new()
                                                        });
                                                    },
                                                )
                                                .relative()
                                                .child(tarn_nsh_shared::grouped::rule())
                                            })
                                            .collect::<Vec<_>>(),
                                    ),
                                ))
                                .child(caption(move || ui.read_data(|s| s.lists_note())).number_of_lines(0).px_1())
                                .child(caption(SAFE_BROWSING_NOTE).number_of_lines(0).px_1())
                                .child(section("Shield card"))
                                .children(
                                    browser_core::onboarding::privacy::choice(browser_core::prefs::SHIELD_SITES)
                                        .map(|c| framed(group().child(switch_line(ui, c.switch, c.name, c.note)))),
                                )
                                .into_element()
                        },
                    )
                    .fold(
                        ui.settings_folds,
                        Fold::Sites,
                        glyphs::GLOBE,
                        move || Some(SharedString::from(layout::sites_summary(site_settings()))),
                        move || {
                            view()
                                .gap_2()
                                .child(framed(group().child(described(
                                    switch_row(
                                        "Site scripts",
                                        move || ui.read_data(|s| s.site_scripts_on()),
                                        move || {
                                            ui.act(|s| {
                                                let on = s.site_scripts_on();
                                                s.set_setting_on(browser_core::settings::SITE_SCRIPTS, !on)
                                            })
                                        },
                                    ),
                                    browser_core::settings::SITE_SCRIPTS_NOTE,
                                ))))
                                .child(section_with(layout::SiteSection::Overrides.title(), "Shield levels you set for single sites."))
                                .child(overrides(ui))
                                .child(section_with("Site answers", "A site you forget asks again next time; Lockdown sites never ask."))
                                .child(permissions(ui))
                                .child(super::cert::settings(ui))
                                .child(section_with(layout::SiteSection::SpaceRules.title(), ""))
                                .child(space_rules(ui))
                                .child(paused_sites(ui))
                                .child(muted_sites(ui))
                                .into_element()
                        },
                    )
                    .fold(ui.settings_folds, Fold::Connections, glyphs::LINK, None, move || {
                        let listed = layout::connections(&layout::Connections { filters: "", updates: None, translation: false });
                        let downloads = listed.into_iter().find(|c| c.connection == layout::Connection::Downloads);
                        view()
                            .gap_2()
                            .child(when(shield::update::configured, move || {
                                view()
                                    .gap_2()
                                    .child(section("Filter-list updates"))
                                    .child(caption(move || ui.read_data(|s| s.filter_status())).number_of_lines(0).px_1())
                                    .child(framed(group().child(described(
                                        switch_row(
                                            "Download filter-list updates",
                                            move || ui.read_data(|s| s.filters.updates),
                                            move || {
                                                ui.act(|s| {
                                                    s.set_filter_updates(!s.filters.updates);
                                                    Vec::new()
                                                })
                                            },
                                        ),
                                        crate::filters::UPDATES_NOTE,
                                    ))))
                            }))
                            .children(downloads.map(|c| {
                                framed(group().child(described(
                                    switch_row(
                                        c.name,
                                        move || ui.read_data(|s| browser_core::theme_fetch::downloads_on(&s.core.disk)),
                                        move || {
                                            ui.act(|s| {
                                                let on = browser_core::theme_fetch::downloads_on(&s.core.disk);
                                                if s.core.disk.set_setting(browser_core::theme_fetch::DOWNLOADS_SETTING, if on { "off" } else { "on" }).is_err()
                                                {
                                                    s.toast_as(
                                                        browser_core::toast::Tone::Warning,
                                                        browser_core::prefs::not_saved(browser_core::theme_fetch::DOWNLOADS_SETTING),
                                                    );
                                                }
                                                Vec::new()
                                            })
                                        },
                                    ),
                                    c.detail,
                                )))
                            }))
                            .into_element()
                    })
                    .view(),
            )
            .child(your_data(ui))
        }
        Pane::Ai if !tarn_nsh_shared::assistant::offered(super::assistant::Host(ui)) => return None,
        Pane::Ai => body.child(tarn_nsh_shared::assistant::settings_pane(super::assistant::Host(ui), ui.chat, ui.settings_folds, |more| more)),
        Pane::Extensions => body.child(framed(group().child(command_row("Extensions", glyphs::BRACES, move || ui.show(Screen::Extensions))))),
        Pane::Sync => body.child(super::sync::pane(ui)),
        Pane::Developer => body
            .child(framed(group().child(described(
                switch_row(
                    "Web Inspector",
                    move || ui.read_data(|s| s.developer()),
                    move || {
                        ui.act(|s| {
                            let on = s.developer();
                            s.set_setting_on(devkit::SETTING, !on)
                        })
                    },
                ),
                if cfg!(target_os = "android") {
                    "Lets Chrome's DevTools on a connected computer inspect pages. Never while a page is at Lockdown."
                } else {
                    "Lets Safari's Web Inspector on a connected Mac inspect pages. Never on Lockdown pages."
                },
            ))))
            .when(!cfg!(target_os = "android"), |body| {
                body.child(framed(group().child(described(
                    switch_row(
                        "Developer tools on local pages",
                        move || ui.read_data(|s| s.switch_on(browser_core::devtools::LOCAL_PAGES)),
                        move || {
                            ui.act(|s| {
                                let on = s.switch_on(browser_core::devtools::LOCAL_PAGES);
                                s.set_switch(browser_core::devtools::LOCAL_PAGES, !on);
                                Vec::new()
                            })
                        },
                    ),
                    "Lets Safari's Web Inspector inspect pages on localhost, 127.0.0.1 and ::1 in any profile, never in a private space or at Lockdown.",
                ))))
            })
            .child(framed(group().child(described(
                command_row(
                    if ui.read_data(|s| s.has_dev_profile()) { "Open Developer Profile" } else { "Create Developer Profile" },
                    glyphs::CODE,
                    move || {
                        ui.act(|s| {
                            s.open_dev_profile();
                            Vec::new()
                        });
                        ui.show(Screen::Browse);
                    },
                ),
                "A separate profile where Web Inspector is always on.",
            ))))
            .child(super::devtools::servers_section(ui)),
    })
}

fn tab_choices(ui: Ui, name: &str, key: &'static str, options: Vec<&'static str>, default: usize) -> View {
    let all = Rc::new(options.clone());
    choices(
        name,
        options
            .into_iter()
            .enumerate()
            .map(|(ix, name)| {
                let all = all.clone();
                (
                    name.to_owned(),
                    Box::new(move || ui.read_data(|s| choice(&s.core.disk, key, &all, default)) == ix) as Box<dyn Fn() -> bool>,
                    Box::new(move || ui.act(|s| s.set_tab_choice(key, name))) as Box<dyn Fn()>,
                )
            })
            .collect(),
    )
}

pub(super) fn your_data(ui: Ui) -> View {
    view().gap_2().child(section("Your data")).child(framed(group().child(row(icons::TRASH, "Clear Browsing Data…", move || {
        confirm("Clear browsing data?", "History, downloads list, closed tabs and this profile's website data are removed.", "Clear", move || {
            ui.act(|s| {
                s.clear_data();
                Vec::new()
            });
            tarn_nsh_shared::assistant::forget_chats();
            ui.chat.close();
        })
    }))))
}

pub(super) use tarn_nsh_shared::controls::confirm;

/// The profile's remembered site permissions, each with Allow, Block and Forget.
fn overrides(ui: Ui) -> impl IntoElement {
    dynamic(move || {
        let rows = ui.read_data(|s| s.site_overrides());
        if rows.is_empty() {
            return framed(group().child(empty(glyphs::SHIELD, "No site overrides. Set one with the Shield button in the address bar.", None))).into_element();
        }
        let items: Vec<AnyElement> = rows
            .into_iter()
            .enumerate()
            .map(|(ix, (host, level))| {
                let name = engine::view_policy::title(&host);
                let remove = move || {
                    let host = host.clone();
                    ui.act(move |s| {
                        s.remove_site_override(&host);
                        Vec::new()
                    })
                };
                list_row(ix, name.clone(), level.label()).child(row_action(glyphs::TRASH, format!("Remove the override for {name}"), remove)).into_element()
            })
            .collect();
        framed(group().child(items)).into_element()
    })
}

fn space_rules(ui: Ui) -> impl IntoElement {
    dynamic(move || {
        let rows = ui.read_data(|s| s.space_rule_rows());
        if rows.is_empty() {
            return framed(group().child(empty(glyphs::FOLDER, "No rules. “Always open in” in a site's settings sends its new tabs to a space.", None)))
                .into_element();
        }
        let items: Vec<AnyElement> = rows
            .into_iter()
            .enumerate()
            .map(|(ix, (id, host, space))| {
                let remove = move || {
                    ui.act(move |s| {
                        s.delete_space_rule(id);
                        Vec::new()
                    })
                };
                list_row(ix, host.clone(), format!("Opens in {space}"))
                    .child(row_action(glyphs::TRASH, format!("Remove the rule for {host}"), remove))
                    .into_element()
            })
            .collect();
        framed(group().child(items)).into_element()
    })
}

fn permissions(ui: Ui) -> impl IntoElement {
    dynamic(move || {
        let rows = ui.read_data(|s| s.permissions());
        if rows.is_empty() {
            return framed(group().child(empty(glyphs::CAMERA, "No site has asked yet. Answers you remember show here.", None))).into_element();
        }
        let set = move |origin: String, kind: String, allow: Option<bool>| {
            move || {
                ui.act(|s| {
                    if let Some((private, profile)) = s.model.profile() {
                        s.core.set_permission(private, profile, &origin, &kind, allow).ok();
                    }
                    Vec::new()
                })
            }
        };
        let items: Vec<AnyElement> = rows
            .into_iter()
            .enumerate()
            .map(|(ix, p)| {
                let choice = |name: &str, allow: bool| -> Segment {
                    (
                        name.to_owned(),
                        Box::new(move || p.allowed == allow) as Box<dyn Fn() -> bool>,
                        Box::new(set(p.origin.clone(), p.kind.clone(), Some(allow))) as Box<dyn Fn()>,
                    )
                };
                list_row(ix, p.site.clone(), p.label.clone())
                    .child(segmented(format!("permission-{}-{}", p.origin, p.kind), vec![choice("Allow", true), choice("Block", false)]))
                    .child(row_action(glyphs::TRASH, format!("Forget {} for {}", p.label, p.site), set(p.origin.clone(), p.kind.clone(), None)))
                    .into_element()
            })
            .collect();
        framed(group().child(items)).into_element()
    })
}

fn link_pill(ui: Ui, name: &'static str, url: &'static str) -> impl IntoElement {
    pill(name, move || {
        ui.act(|s| {
            s.new_tab(Some(url));
            Vec::new()
        });
        ui.show(Screen::Browse);
    })
}

fn history(ui: Ui) -> impl IntoElement {
    let query = signal(String::new());
    let found = signal(Vec::new());
    let lookup = move |v: &str, text: bool| found.set(untracked(|| ui.read(|s| if text { s.search_history(v) } else { s.filter_history(v) })));
    lookup("", false);
    let search = move |v: &str| {
        let v = v.to_owned();
        query.set(v.clone());
        lookup(&v, false);
        if browser_core::suggest::searches_text(v.trim()) {
            set_timeout(browser_core::suggest::TEXT_SEARCH_DELAY, move || {
                if query.get_untracked() == v {
                    lookup(&v, true);
                }
            });
        }
    };
    let rows = move || found.get();
    view()
        .gap_2()
        .child(text_field("Search history", "Search history").value(move || query.get()).on_change(search).auto_capitalize(AutoCapitalize::None))
        .child(dynamic(move || {
            let closed = ui.read(|s| s.recently_closed());
            (!closed.is_empty() && query.get().trim().is_empty()).then(|| {
                view().gap_1().child(section("Recently Closed")).child(framed(group().children(closed.into_iter().map(|(serial, name, url)| {
                    let host = browser_core::command::host_of(&url).unwrap_or_default();
                    detail_row(Some(icons::GLOBE), name, Some(caption(host).number_of_lines(1).into_element()), move || {
                        ui.show(Screen::Browse);
                        ui.act(|s| {
                            s.reopen_chosen(serial);
                            Vec::new()
                        });
                    })
                }))))
            })
        }))
        .child(dynamic(move || {
            let (count, q) = (found.with(Vec::len), query.get());
            Some(match (count, q.trim().is_empty()) {
                (0, true) => empty_state("No history yet").into_element(),
                (0, false) => empty_state(format!("No results for “{}”", q.trim())).into_element(),
                (n, _) => small(if n == 1 { "1 page".to_owned() } else { format!("{n} pages") }).into_element(),
            })
        }))
        .child(dynamic(move || {
            let now = browser_core::now();
            let starts = ui.read(|s| s.day_starts(now));
            let mut days: Vec<(&'static str, Vec<store::HistoryEntry>)> = Vec::new();
            for h in rows() {
                let day = browser_core::library::history_day(h.visited_at, starts);
                match days.last_mut() {
                    Some((last, list)) if *last == day => list.push(h),
                    _ => days.push((day, vec![h])),
                }
            }
            let remove = move |url: String| {
                move || {
                    ui.act(|s| {
                        s.remove_history_url(&url);
                        Vec::new()
                    });
                    let q = query.get_untracked();
                    lookup(&q, browser_core::suggest::searches_text(q.trim()));
                }
            };
            Some(view().gap_2().children(days.into_iter().map(|(day, list)| {
                view().gap_1().child(section(day)).child(framed(group().children(list.into_iter().map(|entry| {
                    let url = entry.url.clone();
                    let name = browser_core::command::display_title("", &entry.title, &url);
                    let when = ui.read(|s| browser_core::library::ago(s.store(), entry.visited_at, now));
                    let host =
                        url::Url::parse(&entry.url).ok().and_then(|u| u.host_str().map(|h| h.trim_start_matches("www.").to_owned())).unwrap_or(entry.url);
                    let open = url.clone();
                    view()
                        .flex_row()
                        .items_center()
                        .relative()
                        .child(tarn_nsh_shared::grouped::rule())
                        .child(
                            detail_row(Some(icons::GLOBE), name, Some(caption(format!("{when} · {host}")).number_of_lines(1).into_element()), move || {
                                ui.show(Screen::Browse);
                                ui.act(|s| s.navigate(&open));
                            })
                            .flex_1(),
                        )
                        .child(tarn_nsh_shared::controls::icon_button(glyph_icon(glyphs::TRASH), "Remove from History", remove(url)))
                }))))
            })))
        }))
        .child(dynamic(move || {
            (!found.with(Vec::is_empty) || !query.get().trim().is_empty()).then(|| {
                framed(group().child(row(icons::TRASH, "Clear History…", move || {
                    clear_history(ui, move || {
                        let q = query.get_untracked();
                        lookup(&q, false);
                    })
                })))
            })
        }))
}

fn clear_history(ui: Ui, then: impl FnOnce() + 'static) {
    use browser_core::library::HistoryRange;
    let mut dialog = alert_dialog()
        .title("Clear history?")
        .description("Visits in the chosen range are removed from this profile's history.")
        .action_sheet()
        .cancel("cancel", "Cancel");
    for (ix, range) in HistoryRange::ALL.iter().enumerate() {
        dialog = dialog.destructive(ix.to_string(), range.label());
    }
    let answer = dialog.show();
    spawn(async move {
        let picked = answer.await.ok().and_then(|a| a.action).and_then(|id| id.parse::<usize>().ok()).and_then(|ix| HistoryRange::ALL.get(ix).copied());
        if let Some(range) = picked {
            ui.act(|s| {
                s.clear_history(range);
                Vec::new()
            });
            then();
        }
    });
}

/// Hands a finished download to another app; `None` for one that did not finish or of a private
/// space, whose files stay with its session.
pub(super) fn share_download(ui: Ui, d: &store::Download) -> Option<nsh_base::ButtonElement> {
    let shared = d.state == "finished" && !d.path.is_empty() && !ui.read(|s| s.model.private());
    let path = std::path::PathBuf::from(&d.path);
    shared.then(|| {
        icon_button(icons::SHARE, "Share", move || {
            let path = path.clone();
            spawn(async move {
                if !crate::platform::share_file(path).await {
                    ui.act(|s| {
                        s.notice = Some("Tarn could not share the file.".to_owned());
                        Vec::new()
                    });
                }
            });
        })
    })
}

fn downloads(ui: Ui) -> impl IntoElement {
    let rows = computed(move || ui.read(|s| s.downloads()));
    let idle = computed(move || ui.read(|s| s.listed_transfers().next().is_none()));
    view()
        .gap_2()
        .child(caption(DOWNLOADS_SAVED))
        .child(view().style_when(move || idle.get(), |s| s.hidden()).child(sheets::transfers(ui)))
        .child(dynamic(move || (rows.with(Vec::is_empty) && idle.get()).then(|| empty_state("No downloads yet"))))
        .child(dynamic(move || {
            (!rows.with(Vec::is_empty)).then(|| {
                view().flex_row().items_center().pt_2().child(label("Finished").font_weight(FontWeight::SEMIBOLD).flex_1()).child(
                    button()
                        .accessibility_label("Clear Downloads List")
                        .min_h(px(TOUCH_TARGET))
                        .px_2()
                        .justify_center()
                        .on_press(move || {
                            ui.act(|s| {
                                s.clear_downloads();
                                Vec::new()
                            })
                        })
                        .child(text("Clear").text_size(px(TEXT_TITLE)).text_color(Theme::accent_text)),
                )
            })
        }))
        .child(
            framed(group().child(each(
                move || rows.get(),
                |d: &store::Download| d.id,
                move |d, _| {
                    let d = d.get_untracked();
                    let (status, failed) = match d.state.as_str() {
                        "finished" => ("Saved", false),
                        "cancelled" => ("Cancelled", false),
                        _ => ("Failed", true),
                    };
                    view()
                        .flex_row()
                        .items_center()
                        .gap_3()
                        .min_h(px(TOUCH_TARGET))
                        .px_3()
                        .py_1()
                        .relative()
                        .child(tarn_nsh_shared::grouped::rule())
                        .child(sheets::file_tile(&d.url, false))
                        .child(
                            view()
                                .flex_1()
                                .child(label(d.url.clone()).number_of_lines(1))
                                .child(caption(status).text_color(move || if failed { Theme::danger() } else { Theme::muted() })),
                        )
                        .children(share_download(ui, &d))
                },
            )))
            .style_when(move || rows.with(Vec::is_empty), |s| s.hidden()),
        )
}

fn spaces(ui: Ui) -> impl IntoElement {
    let rows = move || ui.read_data(|s| s.spaces());
    let current = move || ui.read(|s| s.model.space_ix);
    view()
        .gap_2()
        .child(framed(group().child(each(
            rows,
            |s: &SpaceItem| (s.ix, s.private, s.name.clone()),
            move |item, _| {
                let item = item.get_untracked();
                let ix = item.ix;
                let name = if item.burner {
                    "Burner".to_owned()
                } else if item.private {
                    "Private".to_owned()
                } else {
                    format!("{} — {}", item.name, item.profile)
                };
                button()
                    .accessibility_label(SharedString::from(name.clone()))
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .min_h(px(TOUCH_TARGET))
                    .px_3()
                    .relative()
                    .child(tarn_nsh_shared::grouped::rule())
                    .bg(move || if current() == ix { Theme::selected() } else { Theme::clear() })
                    .selected(move || current() == ix)
                    .active(|s| tarn_nsh_shared::motion::pressed(s.bg(Theme::pressed)))
                    .on_press(move || {
                        tarn_nsh_shared::motion::space_switch();
                        ui.choose_space(ix);
                        ui.show(Screen::Browse);
                    })
                    .child(icon(
                        if item.private { icons::HAND } else { icons::PERSON },
                        move || if item.private { Theme::warning() } else { Theme::space_label() },
                    ))
                    .child(label(name).flex_1())
                    .child(icon_button(icons::PENCIL, "Edit Space", move || ui.show(Screen::SpaceEdit(ix))))
            },
        ))))
        .child(ui.read(|s| s.can_add_space()).then(|| {
            framed(
                group()
                    .child(row(icons::PLUS, "New Space", move || ui.show(Screen::SpaceNew)))
                    .child(row(icons::FOLDER_OPEN, "Import Space\u{2026}", move || super::space_share::import(ui)))
                    .child(row(icons::SHARE, "Share All Spaces\u{2026}", move || super::space_share::share_all(ui))),
            )
        }))
        .child(caption("A profile keeps its own cookies and website data; its spaces share them unless you keep their sign-ins separate."))
        .child(dynamic(move || (!ui.read(|s| s.model.private())).then(|| sheets::snapshots(ui))))
}

fn find(ui: Ui) -> impl IntoElement {
    let query = signal(String::new());
    let search = move |backwards: bool| {
        let text = query.get_untracked();
        ui.act(|s| s.active_command("find", json!({ "text": text, "backwards": backwards })));
    };
    let count = move || ui.read(|s| s.found).filter(|_| !query.get().is_empty());
    let shown_on: Rc<std::cell::Cell<Option<(TabKey, bool)>>> = Rc::new(std::cell::Cell::new(None));
    effect(move || {
        let now = ui.read(|s| s.model.active.map(|k| (k, s.active_page().is_none_or(|p| p.loading))));
        let before = shown_on.replace(now);
        let Some((key, loading)) = now.filter(|_| before.is_some()) else { return };
        let left = before.map(|(k, _)| k).filter(|k| *k != key);
        let loaded = before.is_some_and(|(k, was)| k != key || was) && !loading;
        untracked(|| {
            if let Some(left) = left {
                ui.act_on_screen(|s| {
                    s.found = None;
                    vec![crate::shell::Effect::Command(left, "clearFind", Value::Null)]
                });
            }
            if loaded && !query.get_untracked().is_empty() {
                search(false);
            }
        });
    });
    let always = KeyOptions { when: When::Always, ..KeyOptions::default() };
    on_key_with("mod+g", always, move |_| search(false));
    on_key_with("shift+mod+g", always, move |_| search(true));
    let shown = tarn_nsh_shared::motion::Grow::from_press();
    let close = move || {
        ui.act_on_screen(|s| s.active_command("clearFind", Value::Null));
        shown.leave(move || ui.show(Screen::Browse));
    };
    on_key_with("escape", always, move |_| close());
    surface(FIND_RADIUS)
        .absolute()
        .top(px(8.))
        .right(px(8.))
        .style_with(move |s| if ui.wide() { s.w(px(FIND_WIDTH)) } else { s.left(px(8.)) })
        .z_index(2)
        .flex_row()
        .items_center()
        .pl_3()
        .shadow(Theme::elevation(4., 14.))
        .grows(shown)
        .map(|v| tarn_nsh_shared::glass::behind(v, FIND_RADIUS, Theme::surface, || false))
        .child(icon(icons::SEARCH, Theme::muted))
        .child(tarn_nsh_shared::motion::shake_on(
            move || count().is_some_and(|(n, _)| n == 0),
            input()
                .flex_1()
                .auto_focus(true)
                .value(move || query.get())
                .on_change(move |v: &str| {
                    let typed = v.to_owned();
                    query.set(typed.clone());
                    ui.act_on_screen(|s| {
                        s.found = None;
                        if typed.is_empty() { s.active_command("clearFind", Value::Null) } else { Vec::new() }
                    });
                    set_timeout(browser_core::find::TYPING_DELAY, move || {
                        if query.get_untracked() == typed {
                            search(false);
                        }
                    });
                })
                .on_submit(move |_: &str| search(false))
                .return_key_type(ReturnKeyType::Search)
                .placeholder("Find in page")
                .placeholder_color(Theme::faint)
                .label("Find")
                .h(px(TOUCH_TARGET))
                .px_2()
                .text_size(px(TEXT_TITLE))
                .text_color(Theme::text),
        ))
        .child(
            small(move || count().map_or_else(String::new, |(n, at)| browser_core::find::count_label(Some(n), at)))
                .text_color(move || if count().is_some_and(|(n, _)| n == 0) { Theme::danger() } else { Theme::faint() }),
        )
        .child(view().w(px(1.)).h(px(20.)).mx_1().bg(Theme::separator))
        .child(tarn_nsh_shared::controls::icon_button(find_glyph(glyphs::CHEVRON_UP), "Previous", move || search(true)))
        .child(tarn_nsh_shared::controls::icon_button(find_glyph(glyphs::CHEVRON_DOWN), "Next", move || search(false)))
        .child(icon_button(icons::CLOSE, "Done", close))
}

fn find_glyph(source: &'static str) -> View {
    view().text_color(Theme::text).child(glyphs::icon(source, crate::theme::ICON))
}
