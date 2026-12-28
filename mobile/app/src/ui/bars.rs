// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::suggest::step_selection;
use nsh_base::{button, input};
use nsh_core::keymap::When;
use nsh_core::prelude::*;
use serde_json::Value;
use shield::ShieldLevel;
use tarn_nsh_shared::motion::Grows;

use super::controls::icon;
use super::{Screen, Ui, accent_pill, address_caption, detail_row, glass_icon_button, icon_button, icons, label, pill, small, surface};
use crate::shell::Page;
use tarn_nsh_shared::icons as glyphs;

use crate::theme::{BADGE_SIZE, ICON, SYSTEM_FONT, Secure, TEXT_SMALL, TEXT_TITLE, TOOLBAR_HEIGHT, TOUCH_TARGET, Theme, themed};

const PILL_HEIGHT: f32 = 46.;
const PILL_RADIUS: f32 = 15.;
const CHIP_INSET: f32 = 6.;
const CHIP_HEIGHT: f32 = PILL_HEIGHT - 2. - 2. * CHIP_INSET;
const CHIP_GLYPH: f32 = 15.;
const BURNER: &str = "Burner";

pub(super) fn level_name(level: Option<ShieldLevel>) -> &'static str {
    level.unwrap_or_default().label()
}

fn history_button(ui: Ui, asset: ImageAsset, name: &'static str, command: &'static str, can: fn(&Page) -> bool) -> impl IntoElement {
    let back = command == "back";
    let press = move || ui.act_on_screen(|s| s.active_command(command, Value::Null));
    tarn_nsh_shared::controls::hold_icon_button(icon(asset, Theme::text), name, true, press, super::page_history::hold(ui, back))
        .disabled(move || !ui.read(|s| s.active_page().is_some_and(can)))
        .disabled_style(|s| s.opacity(0.35))
}

pub(super) fn back(ui: Ui) -> impl IntoElement {
    history_button(ui, icons::BACK, "Back", "back", |p| p.back)
}

pub(super) fn forward(ui: Ui) -> impl IntoElement {
    history_button(ui, icons::FORWARD, "Forward", "forward", |p| p.forward)
}

fn tabs(ui: Ui) -> impl IntoElement {
    button()
        .accessibility_label(move || SharedString::from(format!("Tabs {}", ui.read(|s| s.tab_count()))))
        .w(px(TOUCH_TARGET))
        .h(px(TOUCH_TARGET))
        .items_center()
        .justify_center()
        .rounded_full()
        .active(|s| tarn_nsh_shared::motion::pressed(s.bg(Theme::pressed)))
        .on_press(move || ui.toggle(Screen::Tabs))
        .child(tarn_nsh_shared::glass::backdrop(TOUCH_TARGET / 2., Theme::surface))
        .child(
            view()
                .min_w(px(BADGE_SIZE))
                .h(px(BADGE_SIZE))
                .px_1()
                .items_center()
                .justify_center()
                .rounded(px(Theme::radius_small()))
                .border_2()
                .border_color(Theme::text)
                .child(text(move || ui.read(|s| s.tab_count()).to_string()).text_size(px(TEXT_SMALL)).font_weight(FontWeight::BOLD).text_color(Theme::text)),
        )
}

fn new_tab(ui: Ui) -> impl IntoElement {
    glass_icon_button(icons::PLUS, "New Tab", move || open_new_tab(ui))
}

/// Opens the address field over the current page; the tab is created once the user opens
/// something from it, or at once when Settings asks for an empty tab. A blank tab is kept.
pub(super) fn open_new_tab(ui: Ui) {
    super::gesture::remember(ui);
    let reuse = ui.read(|s| s.new_tab_reuses());
    let empty = !reuse && ui.read(|s| s.switch_on(browser_core::prefs::NEW_TAB_START_PAGE));
    if empty {
        ui.act(|s| {
            s.new_tab(None);
            Vec::new()
        });
    }
    ui.show(Screen::Browse);
    tarn_nsh_shared::motion::opening_new_tab();
    ui.new_tab.set(!reuse && !empty);
    ui.edit_address();
}

pub(super) fn cancel(ui: Ui) {
    ui.editing.set(false);
    ui.actions.set(None);
    dismiss_keyboard();
    ui.new_tab.set(false);
}

fn shield_button(ui: Ui) -> impl IntoElement {
    let level = move || ui.read(|s| s.site_level());
    let named = move || level().is_some_and(|l| l != ShieldLevel::Standard);
    button()
        .accessibility_label(move || shield_look(ui).2)
        .min_w(px(TOUCH_TARGET))
        .h(px(TOUCH_TARGET))
        .px_2()
        .flex_row()
        .gap_1()
        .items_center()
        .justify_center()
        .rounded(px(Theme::radius_control(TOUCH_TARGET)))
        .active(|s| tarn_nsh_shared::motion::pressed(s.bg(Theme::pressed)))
        .on_press(move || ui.show(Screen::Shield))
        .child(dynamic(move || {
            let (glyph, tint, _) = shield_look(ui);
            view().text_color(tint).child(glyphs::icon(glyph, ICON))
        }))
        .child(dynamic(move || named().then(|| small(level_name(level())).text_color(Secure::accent).font_family(SYSTEM_FONT))))
        .child(private_label(ui))
}

pub(super) fn mode_name(ui: Ui) -> Option<&'static str> {
    ui.read(|s| if s.in_burner() { Some(BURNER) } else { s.model.private().then_some("Private") })
}

pub(super) fn private_badge(ui: Ui) -> impl IntoElement {
    dynamic(move || {
        mode_name(ui).filter(|_| !ui.mac.get()).map(|name| {
            let (glyph, note) = if name == BURNER {
                (glyphs::FLAME, "Burner tab: nothing is kept after it closes")
            } else {
                (glyphs::HAND, "Private space: kept in memory only")
            };
            view()
                .accessible(true)
                .role(AccessibilityRole::Text)
                .label(note)
                .flex_row()
                .items_center()
                .gap_2()
                .px_3()
                .py_1()
                .rounded_full()
                .bg(Secure::chip)
                .border_1()
                .border_color(Secure::warning)
                .text_color(Secure::warning)
                .child(glyphs::icon(glyph, CHIP_GLYPH))
                .child(text(note).text_size(px(TEXT_SMALL)).font_weight(FontWeight::MEDIUM).text_color(Secure::warning).font_family(SYSTEM_FONT))
        })
    })
}

pub(super) fn private_label(ui: Ui) -> impl IntoElement {
    dynamic(move || mode_name(ui).map(|name| small(name).text_color(Secure::warning).font_family(SYSTEM_FONT).font_weight(FontWeight::SEMIBOLD)))
}

pub(super) fn reload_page(ui: Ui) {
    tarn_nsh_shared::haptics::play(browser_core::haptics::Event::Refresh);
    ui.act(|s| s.reload_active("reload"));
}

pub(super) fn loading(ui: Ui) -> bool {
    ui.read(|s| s.active_page().is_some_and(|p| p.loading))
}

pub(super) fn reload(ui: Ui) -> impl IntoElement {
    let reloaded = signal(0u64);
    let again = move || {
        reload_page(ui);
        reloaded.update(|n| *n += 1);
        let serial = reloaded.get_untracked();
        set_timeout(tarn_nsh_shared::motion::RELOAD_SPIN, move || {
            if reloaded.get_untracked() == serial {
                reloaded.set(0);
            }
        });
    };
    let state = computed(move || (loading(ui), reloaded.get() > 0));
    dynamic(move || {
        let (loading, again_spinning) = state.get();
        if !loading && !again_spinning {
            return glass_icon_button(icons::RELOAD, "Reload", again)
                .disabled(move || ui.read(|s| s.active_url().is_empty()))
                .disabled_style(|s| s.opacity(0.35))
                .into_element();
        }
        let press = move || {
            if untracked(|| super::bars::loading(ui)) {
                ui.act(|s| s.active_command("stop", Value::Null));
            } else {
                again();
            }
        };
        let name = if loading { "Stop Loading" } else { "Reload" };
        if tarn_nsh_shared::motion::reduced() {
            return glass_icon_button(icons::CLOSE, name, press).into_element();
        }
        tarn_nsh_shared::controls::glass_icon_button(tarn_nsh_shared::motion::spinner(20., icon(icons::RELOAD, Theme::text)), name, press).into_element()
    })
}

pub(super) fn resting(ui: Ui) -> impl Fn() -> String + Copy + 'static {
    let warned = super::cert::warned(ui);
    move || {
        let host = ui.read(|s| url::Url::parse(&s.active_url()).map(|url| browser_core::command::address(&url).0).unwrap_or_default());
        if warned() { format!("Not Secure — {host}") } else { host }
    }
}

pub(super) fn address_input(ui: Ui) -> nsh_base::Input {
    let field = ui.field;
    let typed = signal(String::new());
    let completed = signal(None::<(String, String)>);
    let history = signal(std::rc::Rc::new(Vec::<store::HistoryEntry>::new()));
    let resting = resting(ui);

    ui.shaking(input())
        .element_ref(&field)
        .value(move || if ui.editing.get() { ui.address.get() } else { resting() })
        .on_focus(move || {
            let current = if ui.new_tab.get_untracked() || untracked(|| super::phone::on(ui)) { String::new() } else { ui.read(|s| s.active_url()) };
            let end = current.encode_utf16().count() as u32;
            ui.address.set(current);
            typed.set(String::new());
            completed.set(None);
            ui.picked.set(None);
            ui.suggest.set(Vec::new());
            ui.actions.set(None);
            ui.rejected.set(0);
            history.set(std::rc::Rc::new(ui.read(|s| s.suggestion_history())));
            ui.editing.set(true);
            field.set_selection(0, end);
        })
        .on_change(move |value: &str| {
            if !ui.editing.get_untracked() || value == ui.address.get_untracked() {
                return;
            }
            ui.rejected.set(0);
            if let Some(full) = ui.read(|s| s.expand_snippet(value)) {
                typed.set(full.clone());
                completed.set(None);
                ui.suggest.set(Vec::new());
                return super::caret_at_end(ui.address, field, full);
            }
            let (rows, completion) = ui.read(|s| s.suggest_from(&history.get_untracked(), &typed.get_untracked(), value));
            typed.set(value.to_owned());
            ui.picked.set(None);
            ui.suggest.set(rows);
            let full = format!("{value}{}", completion.as_ref().map_or("", |c| c.suffix.as_str()));
            completed.set(completion.map(|c| (full.clone(), c.url.to_string())));
            ui.address.set(full.clone());
            if full.len() > value.len() {
                field.set_selection(value.encode_utf16().count() as u32, full.encode_utf16().count() as u32);
            }
        })
        .on_submit(move |value: &str| {
            let picked = ui.picked.get_untracked().and_then(|ix| ui.suggest.with_untracked(|rows| rows.get(ix).map(|h| h.url.clone())));
            let typed = picked.or_else(|| completed.get_untracked().filter(|(full, _)| full == value).map(|(_, url)| url)).unwrap_or_else(|| value.to_owned());
            if ui.rejects(&typed) {
                return;
            }
            ui.screen.set(Screen::Browse);
            dismiss_keyboard();
            ui.open_typed(&typed);
        })
        .return_key_type(ReturnKeyType::Go)
        .auto_capitalize(AutoCapitalize::None)
        .auto_correct(false)
        .placeholder("Search or enter an address")
        .placeholder_color(Secure::faint)
        .label("Address")
        .test_id("address")
        .auto_focus(move || ui.gesture.get())
        .flex_1()
        .px_2()
        .text_size(px(TEXT_TITLE))
        .style_when(move || !ui.editing.get() && !ui.wide(), |s| s.text_center())
        .caret_color(move || Hsla::from(typed_ink(ui)))
        .text_color(move || match (ui.editing.get(), resting().starts_with("Not Secure")) {
            (true, _) => typed_ink(ui),
            (false, false) => Secure::text(),
            (false, true) => Secure::warning(),
        })
}

fn typed_ink(ui: Ui) -> Rgba {
    if super::phone::on(ui) { Secure::text() } else { Theme::text() }
}

pub(super) fn cancel_button(ui: Ui) -> impl IntoElement {
    dynamic(move || {
        ui.editing.get().then(|| {
            button()
                .accessibility_label("Cancel")
                .h(px(TOUCH_TARGET))
                .px_2()
                .justify_center()
                .on_press(move || cancel(ui))
                .child(text("Cancel").text_size(px(TEXT_TITLE)).text_color(Theme::accent_text))
        })
    })
}

fn page_actions(ui: Ui) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .child(themed(move || {
            dynamic(move || {
                (!ui.editing.get() && ui.read(|s| s.active_page().is_some_and(|p| p.article)))
                    .then(|| icon_button(icons::BOOK_OPEN, "Reader", move || ui.act(|s| s.open_reader())))
            })
        }))
        .child(themed(move || {
            dynamic(move || {
                (!ui.editing.get() && !ui.read(|s| s.active_url().is_empty())).then(|| {
                    tarn_nsh_shared::controls::icon_button(view().text_color(Theme::text).child(glyphs::icon(glyphs::SHARE, ICON)), "Share", move || {
                        ui.show(Screen::Share)
                    })
                    .element_ref(&ui.popovers.share)
                })
            })
        }))
}

pub fn top_bar(ui: Ui) -> impl IntoElement {
    when(
        move || ui.wide(),
        move || {
            view()
                .flex_row()
                .items_center()
                .gap_1()
                .px_2()
                .py_1()
                .min_h(px(TOOLBAR_HEIGHT))
                .child(themed(move || view().flex_row().child(back(ui)).child(forward(ui)).child(reload(ui))))
                .child(
                    view()
                        .flex_1()
                        .flex_row()
                        .items_center()
                        .h(px(TOUCH_TARGET))
                        .pl_1()
                        .rounded(move || px(Theme::radius_group()))
                        .bg(move || pill_fill(ui))
                        .border_1()
                        .border_color(move || pill_edge(ui))
                        .font_family(SYSTEM_FONT)
                        .map(|v| tarn_nsh_shared::glass::secure(v, Theme::radius_group, move || pill_glass(ui)))
                        .on_layout(move |_: &Bounds<Points>| tarn_nsh_shared::request::remeasure(ui.pointer))
                        .child(themed(move || dynamic(move || (!ui.editing.get()).then(|| shield_button(ui)))))
                        .child(address_input(ui))
                        .child(dynamic(move || (!ui.editing.get()).then(|| super::prompt::request_mark(ui))))
                        .child(page_actions(ui)),
                )
                .child(cancel_button(ui))
                .child(themed(move || {
                    dynamic(move || (!ui.editing.get()).then(|| view().flex_row().child(new_tab(ui)).child(tabs(ui)).child(menu_button(ui))))
                }))
        },
    )
}

pub fn page_error(ui: Ui) -> impl IntoElement {
    dynamic(move || {
        let error = ui.read(|s| s.active_page().and_then(|p| p.error.clone()));
        error.filter(|_| ui.screen.get() == Screen::Browse && !ui.editing.get()).map(|e| {
            surface(Theme::radius_control(TOUCH_TARGET + 16.))
                .flex_row()
                .items_center()
                .gap_2()
                .mx_3()
                .my_1()
                .pl_4()
                .pr_2()
                .py_2()
                .shadow(Theme::elevation(4., 14.))
                .child(label(format!("This page could not be loaded: {e}")).flex_1().test_id("page-error").text_color(Theme::danger))
                .child(accent_pill("Retry", move || ui.act(|s| s.reload_active("reload"))))
                .child(pill("Dismiss", move || ui.act(|s| s.dismiss_error())))
        })
    })
}

pub fn page_hang(ui: Ui) -> impl IntoElement {
    dynamic(move || {
        let hung = ui.read(|s| s.hung(nsh_core::time::now()) && s.active_page().is_none_or(|p| p.error.is_none()));
        (hung && ui.screen.get() == Screen::Browse && !ui.editing.get()).then(|| {
            surface(Theme::radius_control(TOUCH_TARGET + 16.))
                .flex_row()
                .items_center()
                .gap_2()
                .mx_3()
                .my_1()
                .pl_4()
                .pr_2()
                .py_2()
                .shadow(Theme::elevation(4., 14.))
                .child(label(engine::lifecycle::HANG_NOTE).flex_1().test_id("page-hang").text_color(Theme::warning))
                .child(pill("Wait", move || ui.act(|s| s.wait_for_page(nsh_core::time::now()))))
                .child(accent_pill("Reload", move || ui.act(|s| s.reload_hung())))
        })
    })
}

pub(super) fn shield_glyph(burner: bool, level: Option<ShieldLevel>, private: bool) -> (&'static str, fn() -> nsh_core::Rgba) {
    match (burner, level) {
        (true, _) => (glyphs::FLAME, Secure::warning),
        (false, Some(ShieldLevel::Strict | ShieldLevel::Lockdown)) => (glyphs::SHIELD_CHECK, if private { Secure::warning } else { Secure::shield_raised }),
        (false, _) => (glyphs::SHIELD, if private { Secure::warning } else { Secure::muted }),
    }
}

pub(super) fn shield_look(ui: Ui) -> (&'static str, fn() -> nsh_core::Rgba, SharedString) {
    let (level, n, private, burner) = ui.read(|s| (s.site_level(), s.site_shield_total(), s.model.private(), s.in_burner()));
    let (glyph, tint) = shield_glyph(burner, level, private);
    let kind = if burner {
        "Burner, "
    } else if private {
        "Private, "
    } else {
        ""
    };
    let stopped = if n > 0 { format!(", {n} stopped on this site") } else { String::new() };
    (glyph, tint, SharedString::from(format!("Shield: {kind}{}{stopped}", level_name(level))))
}

fn shield_chip(ui: Ui) -> impl IntoElement {
    let level = computed(move || ui.read(|s| s.site_level()));
    let count = move || ui.read(|s| s.site_shield_total());
    let shown = tarn_nsh_shared::motion::rolling(move || ui.read(|s| s.active_host()), move || count().max(0) as u64);
    let private = move || ui.read(|s| s.model.private());
    let burner = move || ui.read(|s| s.in_burner());
    // Memoised, so the glyph fades in when it changes and not on every page event.
    let look = computed(move || (burner(), level.get(), private()));
    button()
        .accessibility_label(move || shield_look(ui).2)
        .h(px(CHIP_HEIGHT))
        .min_w(px(CHIP_HEIGHT))
        .px_2()
        .flex_row()
        .gap_1()
        .items_center()
        .justify_center()
        .rounded(px(PILL_RADIUS - 1. - CHIP_INSET))
        .bg(Secure::control)
        .active(|s| tarn_nsh_shared::motion::pressed(s.bg(Secure::pressed())))
        .element_ref(&ui.popovers.shield)
        .on_press(move || ui.show(Screen::Shield))
        .child(dynamic(move || {
            let (burner, level, private) = look.get();
            let (glyph, tint) = shield_glyph(burner, level, private);
            view().text_color(tint).bind_motion(&tarn_nsh_shared::motion::fade_in()).child(glyphs::icon(glyph, CHIP_GLYPH))
        }))
        .child(dynamic(move || {
            let raised = matches!(level.get(), Some(ShieldLevel::Strict | ShieldLevel::Lockdown));
            raised.then(|| small(level_name(level.get())).text_color(Secure::accent).font_family(SYSTEM_FONT).font_weight(FontWeight::MEDIUM))
        }))
        .child(dynamic(move || {
            (count() > 0).then(|| small(move || browser_core::shield_card::thousands(shown())).text_color(Secure::muted).font_family(SYSTEM_FONT))
        }))
        .child(private_label(ui))
}

pub(super) fn address_pill(ui: Ui) -> impl IntoElement {
    let (left, right) = (signal(0f32), signal(0f32));
    let side = move || px(left.get().max(right.get()));
    let measured = |width: Signal<f32>, inner: AnyElement| {
        view().flex_row().justify_center().min_w(side).child(view().on_layout(move |b: &Bounds<Points>| width.set(b.size.width.0)).child(inner))
    };
    view()
        .flex_row()
        .items_center()
        .h(px(PILL_HEIGHT))
        .px(px(CHIP_INSET))
        .gap_1()
        .rounded(px(PILL_RADIUS))
        .bg(move || pill_fill(ui))
        .border_1()
        .border_color(move || pill_edge(ui))
        .font_family(SYSTEM_FONT)
        .map(|v| tarn_nsh_shared::glass::secure(v, || PILL_RADIUS, move || pill_glass(ui)))
        .on_layout(move |_: &Bounds<Points>| tarn_nsh_shared::request::remeasure(ui.pointer))
        .child(measured(left, themed(move || dynamic(move || (!ui.editing.get()).then(|| shield_chip(ui))))))
        .child(address_input(ui))
        .child(dynamic(move || (!ui.editing.get()).then(|| super::prompt::request_mark(ui))))
        .child(measured(right, page_actions(ui).into_element()))
}

fn pill_fill(ui: Ui) -> Rgba {
    if ui.editing.get() { Theme::raised() } else { Secure::chip() }
}

fn pill_glass(ui: Ui) -> Rgba {
    if ui.editing.get() { Secure::pressed() } else { Secure::chip() }
}

fn pill_edge(ui: Ui) -> Rgba {
    match (ui.editing.get(), mode_name(ui).is_some()) {
        (true, _) => Theme::accent_text(),
        (false, true) => Secure::warning(),
        (false, false) => Secure::hairline(),
    }
}

fn menu_button(ui: Ui) -> impl IntoElement {
    tarn_nsh_shared::controls::glass_icon_button(view().text_color(Theme::text).child(glyphs::icon(glyphs::ELLIPSIS, ICON)), "Menu", move || {
        ui.toggle(Screen::Menu)
    })
    .element_ref(&ui.popovers.menu)
}

pub(super) fn hold_menu(ui: Ui) {
    if ui.read(|s| s.share_url().is_some()) {
        tarn_nsh_shared::haptics::play(browser_core::haptics::Event::LongPress);
        ui.show(Screen::Share);
    }
}

pub fn bottom_bar(ui: Ui) -> impl IntoElement {
    when(
        move || !ui.wide(),
        move || {
            view()
                .px_2()
                .pt_2()
                .gap_1()
                .border_t_1()
                .border_color(Theme::hairline)
                .style_with(move |s| if ui.editing.get() { super::above_keyboard(s) } else { s.pb_safe_area() })
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_1()
                        .rises(tarn_nsh_shared::motion::Rise::new(move || ui.editing.get(), false))
                        .child(view().flex_1().child(address_pill(ui)))
                        .child(cancel_button(ui)),
                )
                .child(themed(move || {
                    view()
                        .flex_row()
                        .justify_around()
                        .items_center()
                        .style_when(move || ui.editing.get(), |s| s.hidden())
                        .child(back(ui))
                        .child(forward(ui))
                        .child(reload(ui))
                        .child(new_tab(ui))
                        .child(tabs(ui))
                        .child(menu_button(ui))
                }))
        },
    )
}

/// While the address field is edited, Up and Down step through the rows and wrap at the ends; Page
/// Up and Page Down jump to the first and last. Elsewhere the keys stay with the page.
pub(super) fn suggestion_keys(ui: Ui) -> impl IntoElement {
    dynamic(move || {
        (ui.editing.get() && !ui.mac.get()).then(|| {
            bind_suggestion_keys(ui);
            view()
        })
    })
}

fn bind_suggestion_keys(ui: Ui) {
    for key in ["up", "down", "pageup", "pagedown"] {
        on_key_with(key, KeyOptions { when: When::Always, repeat: true, ..KeyOptions::default() }, move |_| {
            let rises = super::phone::on(ui);
            let len = ui.suggest.with_untracked(Vec::len).min(if rises { super::phone::FOUND } else { usize::MAX });
            if len == 0 {
                return;
            }
            let forward = matches!(key, "down" | "pagedown") != rises;
            let next = match (key, ui.picked.get_untracked()) {
                ("pageup" | "pagedown", _) if forward => len - 1,
                ("pageup" | "pagedown", _) => 0,
                (_, Some(at)) => step_selection(at, len, forward),
                (_, None) => step_selection(if forward { len - 1 } else { 0 }, len, forward),
            };
            ui.picked.set(Some(next));
        });
    }
}

/// A row with a trailing button that opens the row's actions page.
fn with_more(ui: Ui, row: impl IntoElement, item: browser_core::palette::Item, name: String) -> View {
    let more = button()
        .accessibility_label(SharedString::from(format!("Actions for {name}")))
        .w(px(TOUCH_TARGET))
        .h(px(TOUCH_TARGET))
        .items_center()
        .justify_center()
        .rounded(px(Theme::radius_row()))
        .active(|s| tarn_nsh_shared::motion::pressed(s.bg(Theme::pressed)))
        .on_press(move || {
            ui.picked.set(None);
            ui.actions.set(Some((item.clone(), name.clone(), None)));
        })
        .child(view().text_color(row_inks(ui)[1]).child(glyphs::icon(glyphs::ELLIPSIS, ICON)));
    view().flex_row().items_center().child(view().flex_1().child(row)).child(more)
}

/// What a list's words and icons are written in: the phone's glass keeps the fixed ones readable.
fn row_inks(ui: Ui) -> [fn() -> nsh_core::Rgba; 2] {
    if super::phone::on(ui) { [Secure::text, Secure::muted] } else { [Theme::text, Theme::muted] }
}

/// The actions page of the row the More button was pressed on, with Back to the list.
pub(super) fn action_rows(ui: Ui, item: browser_core::palette::Item, name: String) -> View {
    let [text, muted] = row_inks(ui);
    let back = button()
        .accessibility_label("Back to List")
        .flex_row()
        .items_center()
        .gap_2()
        .min_h(px(TOUCH_TARGET))
        .px_3()
        .active(|s| tarn_nsh_shared::motion::pressed(s.bg(Theme::pressed)))
        .on_press(move || ui.actions.set(None))
        .child(view().text_color(Theme::accent_text).child(glyphs::icon(glyphs::CHEVRON_LEFT, ICON)))
        .child(label(name).number_of_lines(1).flex_1().text_color(text));
    let rows_ = super::mac::item_actions(ui, &item).into_iter().map(move |(name, action)| {
        let item = item.clone();
        let glyph = glyphs::glyph(browser_core::command::glyph(&name));
        button()
            .accessibility_label(SharedString::from(name.clone()))
            .flex_row()
            .items_center()
            .gap_3()
            .min_h(px(TOUCH_TARGET))
            .px_3()
            .rounded(px(Theme::radius_row()))
            .active(|s| tarn_nsh_shared::motion::pressed(s.bg(Theme::pressed)))
            .on_press(move || super::mac::run_action(ui, item.clone(), action))
            .child(view().text_color(muted).child(glyphs::icon(glyph, ICON)))
            .child(label(name).number_of_lines(1).flex_1().text_color(text))
            .into_element()
    });
    view().flex_col().child(back).children(rows_.collect::<Vec<_>>())
}

/// The empty field's sections on a phone: a caps header per section and a touch-sized row per entry.
pub(super) fn section_rows(ui: Ui, sectioned: &super::mac::Sectioned, rise: impl Fn(usize) -> Motion) -> View {
    let [text, muted] = row_inks(ui);
    let mut list = view().flex_col();
    for (ix, (section, entry)) in sectioned.iter().enumerate() {
        if ix == 0 || sectioned[ix - 1].0 != *section {
            list = list.child(
                view()
                    .px_3()
                    .pt_2()
                    .pb_1()
                    .child(tarn_nsh_shared::controls::small_label(&browser_core::type_scale::sentence_case(section.title())).text_color(muted)),
            );
        }
        let glyph = match &entry.item {
            browser_core::palette::Item::Command(_) => glyphs::glyph(browser_core::command::glyph(&entry.label)),
            browser_core::palette::Item::Tab(_) => glyphs::APP_WINDOW,
            browser_core::palette::Item::Bookmark(_) => glyphs::BOOKMARK,
            browser_core::palette::Item::History(_) => glyphs::GLOBE,
        };
        let item = entry.item.clone();
        let row_ = button()
            .accessibility_label(SharedString::from(entry.label.clone()))
            .flex_row()
            .items_center()
            .gap_3()
            .min_h(px(TOUCH_TARGET))
            .px_3()
            .rounded(px(Theme::radius_row()))
            .active(|s| tarn_nsh_shared::motion::pressed(s.bg(Theme::pressed)))
            .on_press(move || super::mac::open_entry(ui, item.clone()))
            .child(view().text_color(muted).child(glyphs::icon(glyph, ICON)))
            .child(
                view()
                    .flex_1()
                    .child(label(entry.label.clone()).number_of_lines(1).text_color(text))
                    .children((!entry.detail.is_empty()).then(|| small(entry.detail.clone()).number_of_lines(1).text_color(muted))),
            );
        list = list.child(with_more(ui, row_, entry.item.clone(), entry.label.clone()).bind_motion(&rise(ix)));
    }
    list
}

pub fn suggestions(ui: Ui) -> impl IntoElement {
    let opening = tarn_nsh_shared::motion::Opening::default();
    let rise = move |ix: usize| opening.row(ix);
    let sinks = tarn_nsh_shared::motion::Rise::new(move || ui.editing.get() && !ui.mac.get(), true);
    let open = computed(move || sinks.visible());
    let paged = move || sinks.visible() && ui.actions.with(Option::is_some);
    let sectioned = move || sinks.visible() && !paged() && ui.address.with(|a| browser_core::palette::sectioned(a));
    let action_list = dynamic(move || ui.actions.get().filter(|_| sinks.visible()).map(|(item, name, _)| action_rows(ui, item, name)));
    // Built before the rows below, once per opening, so the rows built as the field opens rise in
    // and rows a keystroke brings show at once.
    let section_list = dynamic(move || {
        open.get().then(|| {
            untracked(|| opening.open());
            let listed = super::mac::sections(ui);
            dynamic(move || sectioned().then(|| section_rows(ui, &listed, rise)))
        })
    });
    let found = move || if sinks.visible() && !paged() { ui.suggest.get() } else { Vec::new() };
    let answers = move || if sinks.visible() && !paged() { ui.address.with(|a| browser_core::palette::answers(a)) } else { Vec::new() };
    let answer_rows = each(
        answers,
        |a: &browser_core::palette::Answer| a.label.clone(),
        move |a, ix| {
            let answer = a.get_untracked();
            let copy = answer.copy.clone();
            detail_row(None, answer.label, Some(small(browser_core::palette::ANSWER_DETAIL).into_element()), move || {
                ui.editing.set(false);
                dismiss_keyboard();
                ui.copy_answer(copy.clone());
            })
            .border_b(px(0.))
            .rounded(px(Theme::radius_row()))
            .bind_motion(&rise(ix.get_untracked()))
        },
    );
    let list = scroll().flex_shrink(1.).style_when(move || ui.wide(), |s| s.flex_1()).child(suggestion_keys(ui)).child(ui.invalid_note()).child(
        surface(Theme::radius_panel())
            .p_1()
            .m_2()
            .style_when(move || found().is_empty() && answers().is_empty() && !sectioned() && !paged(), |s| s.hidden())
            .child(action_list)
            .child(section_list)
            .child(answer_rows)
            .child(each(
                found,
                |h: &store::HistoryEntry| h.url.clone(),
                move |h, ix| {
                    let entry = h.get_untracked();
                    let url = entry.url.clone();
                    let name = browser_core::command::display_title("", &entry.title, &url);
                    let item = browser_core::palette::Item::History(url.clone());
                    let row_ = detail_row(Some(icons::GLOBE), name.clone(), Some(address_caption(&url, 1, true)), move || {
                        dismiss_keyboard();
                        ui.open_typed(&url);
                    })
                    .border_b(px(0.))
                    .rounded(px(Theme::radius_row()));
                    with_more(ui, row_, item, name)
                        .bind_motion(&rise(ix.get_untracked()))
                        .rounded(px(Theme::radius_row()))
                        .bg(move || if ui.picked.get() == Some(ix.get()) { Theme::selected() } else { Theme::clear() })
                },
            )),
    );
    view()
        .flex_1()
        .style_when(move || !sinks.visible(), |s| s.hidden())
        .pointer_events(move || if ui.editing.get() { PointerEvents::Auto } else { PointerEvents::None })
        .rises(sinks)
        .style_when(move || !ui.wide() || ui.gesture.get(), |s| s.justify_end())
        .child(list.keyboard_taps(KeyboardTaps::Handled))
}

#[cfg(test)]
mod tests {
    /// Every address field's glass keeps the field's own edge and Secure tint (threat model S29).
    #[test]
    fn address_fields_take_the_secure_glass() {
        let sources = [
            (include_str!("bars.rs"), ["pub fn top_bar(", "pub(super) fn address_pill("].as_slice()),
            (include_str!("gesture/bar.rs"), ["fn page_pill("].as_slice()),
        ];
        for (source, names) in sources {
            for name in names {
                let start = source.find(name).unwrap_or_else(|| panic!("{name} not found"));
                let body = &source[start..start + source[start..].find("\n}\n").unwrap()];
                assert!(body.contains("glass::secure(") && !body.contains("glass::behind("), "{name} takes the secure glass");
            }
        }
    }
}
