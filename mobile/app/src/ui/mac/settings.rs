// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::shortcuts::{self, Keystrokes};
use nsh_base::button;
use nsh_core::keymap::When;
use nsh_core::prelude::*;
use tarn_nsh_shared::controls::{group, icon_button, label, pressable, section};
use tarn_nsh_shared::icons as glyphs;
use tarn_nsh_shared::motion::Grows;
use tarn_nsh_shared::panes::{self, Pane, TAB_ICONS, TABS};

use super::super::{Screen, Ui, panels, sheets};
use crate::theme::{Paint, TEXT, TEXT_SMALL, TEXT_TITLE, Theme};

const WIDTH: f32 = 1000.;
const HEIGHT: f32 = 700.;
const NAV_WIDTH: f32 = 196.;
const HEADER_HEIGHT: f32 = 52.;
const CONTENT_WIDTH: f32 = 760.;
const WINDOW_SHARE: f32 = 0.94;
const PANE_INSET: f32 = 64.;
const NAV_ROW: f32 = 30.;
const NAV_GLYPH: f32 = 15.;
const LIGHT: f32 = 12.;
const LIGHT_INSET: f32 = 18.;
const LIGHT_TOP: f32 = 10.;
const LIGHT_GAP: f32 = 8.;
const CLOSE_RED: u32 = 0xff5f_57ff;
const CLOSE_EDGE: u32 = 0xe044_3eff;
const CLOSE_MARK: u32 = 0x4d00_00ff;
const DIM: u32 = 0x0000_0059;

pub(super) fn owns(screen: Screen) -> bool {
    matches!(screen, Screen::Settings | Screen::Extensions | Screen::Licences | Screen::Licence(_))
}

fn private(ui: Ui) -> bool {
    ui.read(|s| s.model.private())
}

fn nav_row(
    name: impl Fn() -> String + Copy + 'static,
    glyph: &'static str,
    selected: impl Fn() -> bool + Copy + 'static,
    press: impl Fn() + 'static,
) -> impl IntoElement {
    let color = move || if selected() { Theme::text() } else { Theme::muted() };
    pressable(move || SharedString::from(name()), press)
        .flex_row()
        .items_center()
        .gap_2()
        .h(px(NAV_ROW))
        .px_2()
        .rounded(px(Theme::radius_small()))
        .bg(move || if selected() { Theme::lifted() } else { Theme::clear() })
        .style_with(move |s| if selected() { s.shadow(Theme::raise()) } else { s })
        .selected(selected)
        .text_color(color)
        .child(glyphs::icon(glyph, NAV_GLYPH))
        .child(text(name).text_size(px(TEXT)).text_color(color).number_of_lines(1))
}

fn nav(ui: Ui, pane: Signal<Pane>, field: ElementRef) -> impl IntoElement {
    let rows = (0..TABS.len()).map(move |ix| {
        let shown = move || match ui.screen.get() {
            Screen::Extensions => panes::tab_of(Pane::Extensions) == ix,
            _ => panes::tab_of(pane.get()) == ix,
        };
        let name = move || panels::tab_name(ui, ix);
        nav_row(name, TAB_ICONS[ix], shown, move || {
            pane.set(panes::first(ix));
            ui.settings_query.set(String::new());
            if ui.screen.get_untracked() != Screen::Settings {
                ui.show(Screen::Settings);
            }
        })
        .into_element()
    });
    view()
        .w(px(NAV_WIDTH))
        .flex_none()
        .h_full()
        .pt(px(HEADER_HEIGHT))
        .px_2()
        .gap(px(2.))
        .bg(Theme::panel_nav)
        .border_r_1()
        .border_color(Theme::separator)
        .child(view().pb_2().child(panels::search_field(ui).element_ref(&field).h(px(NAV_ROW)).text_size(px(TEXT))))
        .child(scroll().flex_1().keyboard_taps(KeyboardTaps::Handled).child(view().gap(px(2.)).pb_4().children(rows.collect::<Vec<_>>())))
}

fn traffic_lights(ui: Ui) -> impl IntoElement {
    let hovered = signal(false);
    let off = move || view().w(px(LIGHT)).h(px(LIGHT)).rounded_full().bg(Theme::hairline);
    view()
        .absolute()
        .top(px(LIGHT_TOP))
        .left(px(LIGHT_INSET))
        .flex_row()
        .items_center()
        .gap(px(LIGHT_GAP))
        .on_mouse_enter(move |_: &MouseEvent| hovered.set(true))
        .on_mouse_leave(move |_: &MouseEvent| hovered.set(false))
        .child(
            button()
                .accessibility_label("Close Settings")
                .on_press(move || ui.show(Screen::Browse))
                .w(px(LIGHT))
                .h(px(LIGHT))
                .rounded_full()
                .items_center()
                .justify_center()
                .bg(rgba(CLOSE_RED))
                .border_1()
                .border_color(rgba(CLOSE_EDGE))
                .text_color(rgba(CLOSE_MARK))
                .child(when(move || hovered.get(), || glyphs::icon(glyphs::CLOSE, LIGHT - 4.))),
        )
        .child(off())
        .child(off())
}

fn title(ui: Ui, pane: Signal<Pane>) -> String {
    match ui.screen.get() {
        Screen::Extensions => panes::name(Pane::Extensions).to_owned(),
        screen => sheets::heading_for(screen).map_or_else(|| panels::tab_name(ui, panes::tab_of(pane.get())), str::to_owned),
    }
}

fn kept_chip(ui: Ui) -> impl IntoElement {
    view()
        .flex_row()
        .flex_none()
        .items_center()
        .gap_1()
        .px_2()
        .py(px(2.))
        .rounded_full()
        .sunken()
        .text_color(Theme::muted)
        .child(glyphs::icon(glyphs::LOCK, 11.))
        .child(text(move || if private(ui) { "Kept in memory only" } else { "Counted on this device only" }).text_size(px(TEXT_SMALL)).text_color(Theme::muted))
}

pub(super) fn up(screen: Screen) -> Option<Screen> {
    match screen {
        Screen::Licences => Some(Screen::Settings),
        Screen::Licence(_) => Some(Screen::Licences),
        _ => None,
    }
}

fn header(ui: Ui, pane: Signal<Pane>) -> impl IntoElement {
    let up = move || up(ui.screen.get());
    view()
        .flex_row()
        .flex_none()
        .items_center()
        .gap_2()
        .h(px(HEADER_HEIGHT))
        .px_8()
        .child(dynamic(move || {
            up().map(|to| {
                icon_button(glyphs::icon(glyphs::CHEVRON_LEFT, NAV_GLYPH), "Back", move || {
                    ui.show(to);
                })
                .ml(px(-8.))
            })
        }))
        .child(text(move || title(ui, pane)).flex_1().text_size(px(TEXT_TITLE)).font_weight(FontWeight::SEMIBOLD).text_color(Theme::text).number_of_lines(1))
        .child(when(move || ui.screen.get() == Screen::Settings && panes::tab_of(pane.get()) == 0, move || kept_chip(ui)))
}

fn changed(ui: Ui, editing: Signal<Option<shortcuts::Action>>, error: Signal<Option<String>>, result: Result<(), String>) {
    error.set(result.err());
    editing.set(None);
    ui.act(|_| Vec::new());
}

fn shortcut_row(
    ui: Ui,
    does: &'static str,
    shown: String,
    action: Option<shortcuts::Action>,
    edit: (Signal<Option<shortcuts::Action>>, Signal<String>, Signal<Option<String>>),
) -> View {
    let (editing, typed, error) = edit;
    let control: AnyElement = match action {
        Some(action) if editing.get_untracked() == Some(action) => super::super::controls::text_field(super::input::keys().example(), "Shortcut")
            .auto_focus(true)
            .w(px(180.))
            .value(move || typed.get())
            .on_change(move |v: &str| typed.set(v.to_owned()))
            .on_submit(move |v: &str| {
                let raw = v.to_owned();
                changed(ui, editing, error, ui.read(|s| shortcuts::save(&super::input::keys(), &s.core.disk, action, &raw)));
            })
            .into_element(),
        Some(action) => tarn_nsh_shared::controls::pill(shown, move || {
            typed.set(String::new());
            error.set(None);
            editing.set(Some(action));
        })
        .accessibility_label(format!("Change {does}"))
        .into_element(),
        None => text(shown).text_size(px(TEXT)).text_color(Theme::muted).into_element(),
    };
    let custom = action.filter(|a| ui.read_data(|s| shortcuts::stored(&s.core.disk).contains_key(&a.setting_key())));
    let reset = custom.map(|action| {
        tarn_nsh_shared::controls::row_action(glyphs::UNDO_2, format!("Reset {does}"), move || {
            changed(ui, editing, error, ui.read(|s| shortcuts::reset(&super::input::keys(), &s.core.disk, Some(action))));
        })
    });
    view().flex_row().items_center().gap_3().min_h(px(44.)).px_3().relative().child(label(does).flex_1().number_of_lines(1)).children(reset).child(control)
}

/// Settings' Keyboard Shortcuts: a press on a shortcut takes new keys typed as text, Return saves.
pub(in crate::ui) fn shortcuts(ui: Ui) -> View {
    let edit = (signal(None), signal(String::new()), signal(None::<String>));
    let (editing, _, error) = edit;
    let keys = super::input::keys();
    let note = format!(
        "Shortcuts work with a hardware keyboard{}. Press a shortcut and type new keys with {}, such as {}; Return saves.",
        if cfg!(target_os = "android") { "; Ctrl stands for ⌘" } else { "" },
        if keys.apple { "cmd" } else { "ctrl" },
        keys.example(),
    );
    let sections = move || {
        let _ = editing.get();
        let k = super::input::keys();
        let map = ui.read_data(|s| shortcuts::keymap(&k, &shortcuts::stored(&s.core.disk)));
        let rebindable: Vec<(&'static str, shortcuts::Action)> = shortcuts::rebindable(&k).collect();
        let any_custom = ui.read_data(|s| !shortcuts::stored(&s.core.disk).is_empty());
        let groups = shortcuts::table(k.keyboard(), super::input::offered).into_iter().map(move |(name, rows)| {
            let rows = rows.into_iter().enumerate().map(|(ix, (does, fixed))| {
                let action = rebindable.iter().find(|(l, _)| *l == does).map(|(_, a)| *a);
                let shown = action.and_then(|a| map.iter().find(|(_, b)| *b == a)).map_or(fixed, |(keys, _)| k.display(keys));
                shortcut_row(ui, does, shown, action, edit).when(ix > 0, |v| v.child(tarn_nsh_shared::grouped::rule_above())).into_element()
            });
            view().child(section(name)).child(group().children(rows)).into_element()
        });
        let reset_all = any_custom.then(|| {
            view().flex_row().justify_end().child(tarn_nsh_shared::controls::pill("Reset All", move || {
                changed(ui, editing, error, ui.read(|s| shortcuts::reset(&super::input::keys(), &s.core.disk, None)));
            }))
        });
        Some(view().gap_2().children(groups.collect::<Vec<_>>()).children(reset_all))
    };
    view()
        .gap_2()
        .child(text(note).pt_3().px_1().text_size(px(TEXT_SMALL)).text_color(Theme::muted))
        .child(dynamic(move || error.get().map(|e| text(e).px_1().text_size(px(TEXT_SMALL)).text_color(Theme::warning))))
        .child(dynamic(sections))
}

/// Settings › your profile › Profiles: a press switches to the profile, the pencil edits it.
pub(in crate::ui) fn profiles(ui: Ui) -> View {
    let (list, current) = ui.read_data(|s| (s.profiles(), s.model.profile()));
    let rows = list.into_iter().enumerate().map(move |(ix, p)| {
        let this = current == Some((p.is_private, p.id));
        let mark = if p.is_private {
            view().text_color(Theme::warning).child(glyphs::icon(glyphs::PERSON, 14.))
        } else {
            view().w(px(12.)).h(px(12.)).rounded_full().bg(Theme::profile_color(&p.color).unwrap_or_else(Theme::muted))
        };
        let value = |t: &str| text(t.to_owned()).text_size(px(TEXT)).text_color(Theme::muted);
        let id = p.id;
        let switch = move || {
            if let Some(space) = ui.read(|s| s.profile_space(id)) {
                ui.choose_space(space);
                ui.show(Screen::Browse);
            }
        };
        let edit = (!p.is_private).then(|| icon_button(glyphs::icon(glyphs::PENCIL, 14.), "Edit Profile", move || ui.show(Screen::ProfileEdit(id))));
        pressable(p.name.clone(), switch)
            .flex_row()
            .items_center()
            .gap_3()
            .min_h(px(40.))
            .px_3()
            .relative()
            .when(ix > 0, |v| v.child(tarn_nsh_shared::grouped::rule_above()))
            .child(view().w(px(14.)).items_center().child(mark))
            .child(label(p.name.clone()).flex_1().number_of_lines(1))
            .child(this.then(|| value("This window")))
            .child(p.is_private.then(|| value("Private, not saved")))
            .child(value(browser_core::shield_card::motto(p.shield_level).0))
            .children(edit)
            .into_element()
    });
    view().child(section("Profiles")).child(group().children(rows))
}

fn body(ui: Ui, pane: Signal<Pane>) -> AnyElement {
    match ui.screen.get() {
        Screen::Extensions => super::super::extensions::pane(ui),
        Screen::Licences => sheets::licences(ui).into_element(),
        Screen::Licence(ix) => sheets::licence(ix).into_element(),
        _ if panels::searching(ui) => view().pt_4().child(panels::search_results(ui)).into_element(),
        _ => panels::tab_body(ui, panes::tab_of(pane.get()), pane_body).pt_4().into_element(),
    }
}

fn pane_body(ui: Ui, pane: Pane) -> Option<View> {
    match pane {
        Pane::Extensions => Some(view().child(super::super::extensions::pane(ui))),
        p => panels::pane_body(ui, p),
    }
}

pub(super) fn pane_width() -> f32 {
    ((nsh_core::prelude::window().width.0 * WINDOW_SHARE).min(WIDTH) - NAV_WIDTH).min(CONTENT_WIDTH) - PANE_INSET
}

fn content(ui: Ui, pane: Signal<Pane>) -> impl IntoElement {
    let key = computed(move || format!("{:?}{:?}{}", ui.screen.get(), panes::tab_of(pane.get()), panels::searching(ui)));
    view().flex_1().min_w(px(0.)).h_full().child(header(ui, pane)).child(dynamic(move || {
        let shown = key.get();
        Some(
            scroll()
                .key(shown)
                .flex_1()
                .keyboard_taps(KeyboardTaps::Handled)
                .child(view().w_full().max_w(px(CONTENT_WIDTH)).self_center().px_8().pt_1().pb_8().child(untracked(|| body(ui, pane)))),
        )
    }))
}

pub(super) fn window(ui: Ui) -> impl IntoElement {
    let pane = ui.settings_pane;
    if ui.screen.get_untracked() == Screen::Settings {
        pane.set(Pane::Appearance);
    }
    tarn_nsh_shared::motion::presence(
        move || owns(ui.screen.get()).then_some(()),
        |_| false,
        move |_| {
            let always = KeyOptions { when: When::Always, ..KeyOptions::default() };
            let live = move || owns(ui.screen.get());
            on_key_with("escape", always, move |_| {
                if live() {
                    ui.show(Screen::Browse);
                }
            });
            let field = element_ref();
            for ix in 0..TABS.len() {
                on_key_with(&format!("mod+{}", ix + 1), always, move |_| {
                    if live() {
                        pane.set(panes::first(ix));
                        ui.settings_query.set(String::new());
                        ui.show(Screen::Settings);
                    }
                });
            }
            on_key_with("mod+f", always, move |_| {
                if live() {
                    field.focus();
                }
            });
            view()
                .absolute()
                .inset_0()
                .items_center()
                .justify_center()
                .bg(rgba(DIM))
                .pointer_events(move || if live() { PointerEvents::Auto } else { PointerEvents::None })
                .child(
                    view()
                        .grows(tarn_nsh_shared::motion::Grow::from_press().leave_when(move || !live()))
                        .relative()
                        .w(px(WIDTH))
                        .max_w(relative(WINDOW_SHARE))
                        .h(px(HEIGHT))
                        .max_h(relative(0.9))
                        .flex_row()
                        .rounded(px(Theme::radius_card()))
                        .overflow_hidden()
                        .bg(Theme::panel)
                        .style_with(|s| s.shadow(Theme::raise().into_iter().chain(Theme::elevation(16., 40.))))
                        .child(nav(ui, pane, field))
                        .child(content(ui, pane))
                        .child(traffic_lights(ui)),
                )
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_takes_every_settings_screen() {
        assert!([Screen::Settings, Screen::Extensions, Screen::Licences, Screen::Licence(0)].into_iter().all(owns));
        assert!(!owns(Screen::Browse) && !owns(Screen::Shield));
    }

    #[test]
    fn back_steps_up_from_a_licence_to_the_pane() {
        assert_eq!(up(Screen::Licence(3)), Some(Screen::Licences));
        assert_eq!(up(Screen::Licences), Some(Screen::Settings));
        assert_eq!(up(Screen::Settings), None);
        assert_eq!(up(Screen::Extensions), None);
    }
}
