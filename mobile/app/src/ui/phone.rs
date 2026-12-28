// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::floating;
use browser_core::haptics::Event;
use browser_core::prefs;
use browser_core::site::POPUP_RULES;
use browser_core::tabs::TabKey;
use browser_core::theme::Selection;
use browser_core::theme_library::{self as library, Offer};
use nsh_base::{alert_dialog, button};
use nsh_core::platform::Appearance;
use nsh_core::prelude::*;
use shield::ShieldLevel;
use tarn_nsh_shared::controls::site_tile;
use tarn_nsh_shared::haptics::play;
use tarn_nsh_shared::icons as glyphs;
use tarn_nsh_shared::motion as m;
use tarn_nsh_shared::motion::Smooth;
use tarn_nsh_shared::panes::{self, Pane};
use tarn_nsh_shared::question;

use super::controls::text_field;
use super::gesture::{PressStyle, held, light, page_shown, still};
use super::{Screen, Ui, bars, panels, sheets};
use crate::theme::{Paint, Secure, Theme, themed};
use browser_core::find;

pub(super) const BAR: f32 = 92.;
pub(super) const KNOB: f32 = 50.;
const CAPSULE: f32 = 38.;
pub(super) const CAPSULE_BOTTOM: f32 = 24.;
pub(super) const SHEET_RADIUS: f32 = 32.;
const ROW: f32 = 51.;
const FADE: f32 = 54.;
const FIELD: f32 = 52.;
const TILE_ROW: f32 = 81.;
const TILE_GAP: f32 = 20.;
/// The share of the start page's height at which its sites begin.
const SITES: f32 = 0.62;
pub(super) const FOUND: usize = 4;
const PEAK_SHAPE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="14 16 72 62"><path fill="#fff" d="M50 21C53.4 21 55.6 23.2 57.6 26.4L79 63.2C81.4 67 78.5 71.8 74 71.8C68 71.8 68 67.6 62 67.6S56 71.8 50 71.8S44 67.6 38 67.6S32 71.8 26 71.8C21.5 71.8 18.6 67 21 63.2L42.4 26.4C44.4 23.2 46.6 21 50 21Z"/></svg>"##;

/// Whether the iPhone's floating chrome shows: the gestures layout on the system's glass.
pub(super) fn on(ui: Ui) -> bool {
    super::page_beneath(ui) && !ui.wide()
}

fn floats(ui: Ui, screen: Screen) -> bool {
    match screen {
        Screen::Menu | Screen::Shield => !ui.full.get(),
        Screen::Tabs => !ui.listing.get(),
        _ => false,
    }
}

pub(super) fn settings_shown(ui: Ui) -> bool {
    on(ui) && ui.screen.get() == Screen::Settings && !ui.full.get() && ui.settings_pane.get() == Pane::Profile
}

/// Whether one of the floating cards takes the place of the sheet for `screen`.
pub(super) fn carded(ui: Ui, screen: Screen) -> bool {
    on(ui) && (floats(ui, screen) || screen == Screen::Settings && settings_shown(ui))
}

/// Whether the page stays in view beneath something of the floating chrome.
pub(super) fn over_page(ui: Ui) -> bool {
    on(ui) && (floats(ui, ui.screen.get()) || ui.editing.get()) && ui.read(|s| s.active_prompt().is_none() && s.external.is_none())
}

/// Whether the chrome lies on the start page's backdrop.
pub(super) fn starts(ui: Ui) -> bool {
    on(ui) && grounded(ui) && ui.screen.get() != Screen::Tabs && (over_page(ui) || ui.browsing() || ui.asked())
}

/// The appearance over a start page backdrop of the other scheme than the chosen theme.
pub(super) fn start_tone(ui: Ui) -> Option<Appearance> {
    let light = (starts(ui) && !lake_shown(ui)).then(|| browser_core::theme::reads_light(Theme::scene().ground(&Theme::tokens())))?;
    (light == ui.read_data(|s| s.themes.dark)).then_some(if light { Appearance::Light } else { Appearance::Dark })
}

fn grounded(ui: Ui) -> bool {
    ui.read(|s| s.active_url().is_empty() || warns(s))
}

fn page_color(ui: Ui) -> Rgba {
    page_tone(ui).map_or_else(|| solid(base()), |[r, g, b]| Rgba { r, g, b, a: 1. })
}

/// Fades the page out beneath what floats at the bottom, so no cut line of it shows in the gaps:
/// solid up to `height` above the screen's edge, which lies `below` its parent's.
pub(super) fn floor(ui: Ui, height: impl Fn() -> f32 + Copy + 'static, below: f32) -> impl IntoElement {
    when(
        move || on(ui) && page_shown(ui) && !ui.read(warns),
        move || {
            let faded = move || page_color(ui).alpha(0.);
            view()
                .absolute()
                .left(px(0.))
                .right(px(0.))
                .bottom(px(-below))
                .pointer_events(PointerEvents::None)
                .bind_motion(&m::fade_in())
                .child(view().h(px(FADE)).bg_linear(deg(180.)).gradient_from(faded).gradient_to(move || page_color(ui)))
                .child(view().h(move || px(height())).bg(move || page_color(ui)))
        },
    )
}

fn page_tone(ui: Ui) -> Option<[f32; 3]> {
    let (key, dark) = ui.read(|s| {
        let key = s.model.active?;
        Some((key, s.site_dark() && s.model.level_for(&s.core, key, &s.tab_url(key)) != ShieldLevel::Lockdown))
    })?;
    let page = ui.tones.with(|t| t.get(&key).copied())?;
    let shown = if dark { browser_core::theme::forced_dark(packed(page)) } else { packed(page) };
    Some([24, 16, 8].map(|at| (shown >> at & 0xff) as f32 / 255.))
}

fn packed(page: [f32; 3]) -> u32 {
    page.iter().fold(0, |all, v| all << 8 | (v.clamp(0., 1.) * 255.).round() as u32) << 8 | 0xff
}

/// The appearance the chrome takes from the page it floats over; the system's elsewhere.
pub(super) fn tone(ui: Ui) -> Option<Appearance> {
    let over = on(ui) && page_shown(ui) && !ui.read(warns) && (over_page(ui) || ui.browsing() || ui.asked());
    let page = over.then(|| page_tone(ui)).flatten()?;
    Some(if browser_core::theme::reads_light(packed(page)) { Appearance::Light } else { Appearance::Dark })
}

fn base() -> Rgba {
    Theme::guarded(rgba(Theme::floating().bar), &[ink(), soft()])
}

fn panel() -> Rgba {
    Theme::guarded(rgba(Theme::floating().card), &[ink(), soft(), Secure::warning()])
}

fn site_panel() -> Rgba {
    Theme::guarded(Secure::surface(), &[ink(), soft(), Secure::warning()])
}

fn question_panel() -> Rgba {
    Theme::guarded(Secure::surface(), &[ink(), soft(), Secure::accent_text()])
}

fn warning_panel() -> Rgba {
    Theme::guarded(Secure::surface(), &[ink(), soft(), Secure::accent_text(), Secure::warning(), Secure::danger()])
}

fn ink() -> Rgba {
    Secure::text()
}

fn soft() -> Rgba {
    Secure::muted()
}

fn fill() -> Rgba {
    Secure::control()
}

fn track() -> Rgba {
    ink().alpha(0.16)
}

fn solid(c: Rgba) -> Rgba {
    c.alpha(1.)
}

fn rim() -> Rgba {
    if Theme::outlined() { ink().alpha(0.6) } else { rgb(0xffffff).alpha(if Theme::is_light() { 0.35 } else { 0.15 }) }
}

fn veil(radius: f32, color: impl Fn() -> Rgba + 'static) -> View {
    view().absolute().inset_0().rounded(px(radius)).pointer_events(PointerEvents::None).bg(color).border(px(0.5)).border_color(rim)
}

/// The system's glass under the theme's colour, which hides as much of the page as its words need.
fn glass(shown: View, radius: f32, color: fn() -> Rgba) -> View {
    shown.child(tarn_nsh_shared::glass::backdrop(radius, move || solid(color()))).child(veil(radius, color))
}

fn line(words: impl IntoReactive<SharedString>, size: f32, weight: FontWeight) -> Text {
    text(words).number_of_lines(1).text_size(px(size)).font_weight(weight).text_color(ink).font_family(crate::theme::SYSTEM_FONT)
}

/// `size` for a label in a row of fixed height, which grows with the user's text size only as far as the row holds.
fn fitted(size: f32) -> f32 {
    size * (1.3 / font_scale()).min(1.)
}

fn glyph(source: &'static str, size: f32) -> View {
    view().text_color(ink).child(glyphs::icon(source, size))
}

fn knob(name: impl IntoReactive<SharedString>) -> View {
    glass(held(name).w(px(KNOB)).h(px(KNOB)).items_center().justify_center().rounded(px(KNOB / 2.)).smooth_press(), KNOB / 2., base)
}

pub(super) fn tabs_button(ui: Ui) -> impl IntoElement {
    let count = computed(move || ui.read(|s| s.tab_count()));
    knob(move || SharedString::from(format!("Tabs {}", count.get())))
        .on_press(move || {
            play(Event::Overview);
            ui.toggle(Screen::Tabs);
        })
        .child(view().min_w(px(22.)).h(px(22.)).px(px(3.)).rounded(px(7.)).border_2().border_color(ink).items_center().justify_center().child(line(
            move || SharedString::from(count.get().to_string()),
            12.5,
            FontWeight::BOLD,
        )))
}

pub(super) fn end_button(ui: Ui) -> AnyElement {
    dynamic(move || {
        let screen = ui.screen.get();
        let (name, source) = match screen {
            Screen::Menu => ("Close Menu", glyphs::CLOSE),
            Screen::Tabs => ("Back to Page", glyphs::CHECK),
            Screen::Settings if settings_shown(ui) => ("Done", glyphs::CHECK),
            _ => ("Menu", glyphs::ELLIPSIS),
        };
        let menu = name == "Menu";
        let shown = knob(name).child(glyph(source, 22.)).on_press(move || {
            light();
            ui.show(if menu { Screen::Menu } else { Screen::Browse });
        });
        if menu { shown.on_long_press(move || bars::hold_menu(ui)) } else { shown }.into_element()
    })
    .into_element()
}

pub(super) fn wide_pill(name: &'static str, source: Option<&'static str>, press: impl Fn() + 'static) -> View {
    glass(held(name).w_full().h(px(KNOB)).rounded(px(KNOB / 2.)).smooth_press(), KNOB / 2., base)
        .on_press(press)
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .children(source.map(|g| glyph(g, 17.)))
        .child(line(name, fitted(16.5), FontWeight::MEDIUM))
}

/// The host as the bar shows it, and whether the page is not secure.
pub(super) fn named(ui: Ui) -> impl Fn() -> (String, bool) + Copy + 'static {
    let resting = bars::resting(ui);
    move || {
        let mut host = resting();
        let mut warned = false;
        while let Some(rest) = host.strip_prefix("Not Secure — ") {
            (host, warned) = (rest.to_owned(), true);
        }
        (host, warned)
    }
}

/// The pill's words: the whole warning beside a short host, its sign alone beside a longer one.
pub(super) fn host(ui: Ui) -> impl IntoElement {
    const SHORT: usize = 8;
    const LONGEST: usize = 21;
    let named = named(ui);
    dynamic(move || {
        let (host, warned) = named();
        let words = |t: String, color: fn() -> Rgba| {
            text(t).number_of_lines(1).text_size(px(16.5)).font_weight(FontWeight::MEDIUM).text_color(color).font_family(crate::theme::SYSTEM_FONT)
        };
        let short = host.chars().count() <= SHORT;
        let shown = browser_core::command::host_tail(&host, if warned { LONGEST - 2 } else { LONGEST });
        Some(
            view()
                .flex_row()
                .items_center()
                .justify_center()
                .gap(px(6.))
                .child(bars::private_label(ui))
                .children(warned.then(|| view().flex_none().text_color(Secure::warning).child(glyphs::icon(glyphs::TRIANGLE_ALERT, 15.))))
                .children((warned && short).then(|| words("Not Secure".to_owned(), Secure::warning)))
                .child(words(shown, Secure::text).flex_shrink(1.).min_w_0()),
        )
    })
}

/// The address's fill: as clear as the theme's glass while its fixed colours read on it.
fn address_fill(ui: Ui, warned: bool) -> Rgba {
    let inks = [Secure::text(), bars::shield_look(ui).1(), Secure::warning()];
    Theme::hiding(Secure::chip(), if warned || bars::mode_name(ui).is_some() { &inks } else { &inks[..2] })
}

/// Lies over the pill's own glass, denser while it warns.
pub(super) fn pill_veil(ui: Ui) -> View {
    let named = named(ui);
    veil(KNOB / 2., move || address_fill(ui, named().1))
}

/// Whether a wide New Tab button takes the address's place, which then sits above the bar.
pub(super) fn plus_bar(ui: Ui) -> bool {
    ui.read_data(|s| s.switch_on(prefs::PLUS_BAR))
}

/// The address in small. With `parts` its shield and its address are buttons of their own.
pub(super) fn capsule(ui: Ui, below: f32, parts: bool) -> View {
    let named = named(ui);
    let part = move |press: fn(Ui), name: fn(Ui) -> SharedString| {
        if parts { held(move || name(ui)).h_full().justify_center().hit_slop(Edges::all(px(4.))).on_press(move || press(ui)) } else { view() }
    };
    let shape = view().h(px(CAPSULE)).mb(px(below)).rounded(px(CAPSULE / 2.)).px(px(18.)).flex_row().items_center().gap(px(7.));
    tarn_nsh_shared::glass::secure(shape.bg(Secure::chip), || CAPSULE / 2., Secure::chip)
        .child(veil(CAPSULE / 2., move || address_fill(ui, named().1)))
        .child(part(|ui| ui.show(Screen::Shield), |ui| bars::shield_look(ui).2).child(dynamic(move || {
            let (glyph, tint, _) = bars::shield_look(ui);
            view().text_color(tint).child(glyphs::icon(glyph, 14.))
        })))
        .child(part(|ui| ui.edit_address(), |ui| format!("Address: {}", bars::resting(ui)()).into()).child(dynamic(move || {
            let (host, warned) = named();
            Some(
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(5.))
                    .children(warned.then(|| view().text_color(Secure::warning).child(glyphs::icon(glyphs::TRIANGLE_ALERT, 14.))))
                    .child(line(browser_core::command::host_tail(&host, 30), 15., FontWeight::MEDIUM).text_color(Secure::text)),
            )
        })))
        .child(loading_line(ui, CAPSULE / 2.))
}

/// The sign of a load under way, along the pill's lower edge.
pub(super) fn loading_line(ui: Ui, radius: f32) -> impl IntoElement {
    const WIDTH: f32 = 72.;
    when(
        move || bars::loading(ui),
        move || {
            let run = motion();
            let timing = KeyframeTiming::new(1300.).easing(Easing::EaseInOut).infinite();
            if !m::reduced() {
                drop(run.play(MotionSpec::new(timing).values(MotionChannel::TranslateX, [-WIDTH, window().width.0 - 150.])));
            }
            let bar = view().h(px(2.)).rounded(px(1.)).bg(Secure::accent_text);
            view().absolute().inset_0().rounded(px(radius)).overflow_hidden().pointer_events(PointerEvents::None).test_id("loading").child(
                view().absolute().left(px(0.)).right(px(0.)).bottom(px(0.)).child(if m::reduced() {
                    bar.mx(px(radius))
                } else {
                    bar.w(px(WIDTH)).bind_motion(&run)
                }),
            )
        },
    )
}

fn switch(on: impl Fn() -> bool + Copy + 'static, lit: fn() -> Rgba) -> View {
    view().w(px(48.)).h(px(29.)).rounded(px(14.5)).bg(move || if on() { lit() } else { track() }).smooth().child(
        view()
            .absolute()
            .top(px(2.5))
            .left(px(0.))
            .w(px(24.))
            .h(px(24.))
            .rounded_full()
            .bg(rgb(0xffffff))
            .translate_x(move || px(if on() { 21.5 } else { 2.5 }))
            .smooth(),
    )
}

fn row(source: &'static str, name: &'static str, press: impl Fn() + 'static) -> View {
    held(name)
        .on_press(press)
        .flex_row()
        .items_center()
        .h(px(ROW))
        .gap(px(16.))
        .active(|s| s.opacity(0.6))
        .child(glyph(source, 21.))
        .child(view().flex_1().child(line(name, 17., FontWeight::NORMAL)))
}

fn opens(source: &'static str, name: &'static str, press: impl Fn() + 'static) -> View {
    row(source, name, press).child(glyph(glyphs::CHEVRON_RIGHT, 21.))
}

fn switches(source: &'static str, name: &'static str, lit: fn() -> Rgba, on: impl Fn() -> bool + Copy + 'static, press: impl Fn() + 'static) -> View {
    row(source, name, move || {
        play(Event::Toggle);
        press();
    })
    .label(move || SharedString::from(format!("{name}: {}", if on() { "On" } else { "Off" })))
    .role(AccessibilityRole::Switch)
    .child(switch(on, lit))
}

fn value(words: impl IntoReactive<SharedString>) -> Text {
    line(words, 17., FontWeight::NORMAL).text_color(soft)
}

fn heading(ui: Ui) -> View {
    let site = computed(move || {
        ui.read(|s| {
            let url = s.active_url();
            let host = s.active_host().unwrap_or_default();
            let title = s.active_page().map(|p| p.title.trim().to_owned()).filter(|t| !t.is_empty());
            (s.site_icon(&url), title.unwrap_or_else(|| if host.is_empty() { "New Tab".to_owned() } else { host.clone() }), host)
        })
    });
    view()
        .flex_row()
        .items_center()
        .gap(px(12.))
        .mb(px(22.))
        .child(dynamic(move || {
            let (icon, _, host) = site.get();
            Some(if host.is_empty() { image(super::logo(ui)).w(px(42.)).h(px(42.)).into_element() } else { site_tile(icon, &host, 42.).into_element() })
        }))
        .child(view().flex_1().min_w_0().gap(px(2.)).child(line(move || SharedString::from(site.get().1), 17., FontWeight::BOLD)).child(dynamic({
            let named = named(ui);
            move || {
                let (host, warned) = named();
                (!host.is_empty()).then(|| {
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(4.))
                        .children(warned.then(|| view().text_color(Secure::warning).child(glyphs::icon(glyphs::TRIANGLE_ALERT, 13.))))
                        .child(line(host, 14., FontWeight::NORMAL).text_color(soft))
                })
            }
        })))
}

fn tile(name: &'static str, spoken: &'static str, source: &'static str, can: impl Fn() -> bool + Copy + 'static, press: impl Fn() + 'static) -> View {
    held(spoken)
        .flex_1()
        .items_center()
        .gap(px(7.))
        .opacity(move || if can() { 1. } else { 0.35_f32 })
        .active(|s| s.opacity(0.6))
        .on_press(move || {
            if can() {
                press();
            }
        })
        .child(view().w_full().h(px(58.)).rounded(px(18.)).bg(fill).items_center().justify_center().child(glyph(source, 23.)))
        .child(line(name, 13., FontWeight::MEDIUM))
}

/// Back, Forward and Reload, or Stop while the page loads.
fn steps(ui: Ui) -> View {
    let step = |name: &'static str, can: fn(&crate::shell::Page) -> bool, press: Box<dyn Fn()>| {
        let can = move || ui.read(|s| s.active_page().is_some_and(can));
        held(name)
            .flex_1()
            .h(px(44.))
            .rounded(px(16.))
            .bg(fill)
            .items_center()
            .justify_center()
            .disabled(move || !can())
            .disabled_style(|s| s.opacity(0.35))
            .smooth_press()
            .on_press(press)
    };
    let turn = move |command: &'static str| Box::new(move || ui.act_on_screen(|s| s.active_command(command, serde_json::Value::Null))) as Box<dyn Fn()>;
    let reload = move || {
        if untracked(|| bars::loading(ui)) { ui.act(|s| s.active_command("stop", serde_json::Value::Null)) } else { bars::reload_page(ui) }
    };
    view()
        .flex_row()
        .gap(px(10.))
        .mb(px(12.))
        .child(step("Back", |p| p.back, turn("back")).on_long_press(move || super::page_history::ask(ui, Some(true))).child(glyph(glyphs::BACK, 21.)))
        .child(
            step("Forward", |p| p.forward, turn("forward")).on_long_press(move || super::page_history::ask(ui, Some(false))).child(glyph(glyphs::FORWARD, 21.)),
        )
        .child(
            step("Reload", |p| !p.url.is_empty(), Box::new(reload))
                .label(move || SharedString::from(if bars::loading(ui) { "Stop Loading" } else { "Reload" }))
                .child(dynamic(move || Some(glyph(if bars::loading(ui) { glyphs::CLOSE } else { glyphs::RELOAD }, 20.)))),
        )
}

fn act(ui: Ui, f: impl FnOnce(&mut super::AppShell)) {
    ui.act(|s| {
        f(s);
        Vec::new()
    });
}

fn zoom(ui: Ui) -> View {
    let percent = move || (ui.read(|s| s.active_page().map_or(1.0, |p| p.zoom)) * 100.).round() as i64;
    let step = move |name: &'static str, sign: &'static str, by: f64| {
        held(name)
            .w(px(44.))
            .h(px(36.))
            .rounded(px(12.))
            .bg(fill)
            .items_center()
            .justify_center()
            .smooth_press()
            .on_press(move || ui.act(|s| s.zoom_by(by)))
            .child(line(sign, 19., FontWeight::MEDIUM))
    };
    view()
        .flex_row()
        .items_center()
        .h(px(ROW))
        .gap(px(10.))
        .child(glyph(glyphs::ZOOM_IN, 21.))
        .child(view().flex_1().pl(px(6.)).child(line("Zoom", 17., FontWeight::NORMAL)))
        .child(step("Zoom Out", "\u{2212}", -0.1))
        .child(
            held("Actual Size")
                .min_w(px(52.))
                .items_center()
                .on_press(move || ui.act(|s| s.zoom_by(0.)))
                .child(value(move || SharedString::from(format!("{}%", percent())))),
        )
        .child(step("Zoom In", "+", 0.1))
}

fn miniature(offer: &Offer, light: bool) -> View {
    let (width, height) = ((window().width.0 - 24. - 40. - 24. - 6. - 1.) / 3., 74.);
    let Some((tokens, light)) = offer.shown(light) else { return view() };
    let shown = floating::Floating::of(tokens, light, true);
    let picture = floating::lake(tokens, light, width, height, height * 0.77);
    let edge = if tokens.glass == 0 { rgba(tokens.surface_edge) } else { rgb(0xffffff).alpha(0.3) };
    let bar = move |w: f32| view().h(px(11.)).w(px(w)).rounded(px(5.5)).bg(rgba(shown.bar)).border(px(0.5)).border_color(edge);
    view()
        .w(px(width))
        .h(px(height))
        .rounded(px(16.))
        .overflow_hidden()
        .bg(rgba(tokens.backdrop.from | 0xff))
        .children(picture.map(|p| view().absolute().inset_0().child(glyphs::picture(&p, width, height))))
        .child(
            view()
                .absolute()
                .left(px(7.))
                .right(px(7.))
                .bottom(px(7.))
                .flex_row()
                .gap(px(4.))
                .child(bar(11.))
                .child(bar(1.).flex_1().items_center().justify_center().child(view().w(px(22.)).h(px(2.5)).rounded(px(1.25)).bg(rgba(shown.text))))
                .child(bar(11.).bg(rgba(tokens.accent | 0xff))),
        )
}

fn change_theme(ui: Ui, change: impl FnOnce(&store::Store) -> Result<(), String>) {
    play(Event::Toggle);
    act(ui, move |s| {
        if let Err(e) = change(&s.core.disk) {
            s.toast_as(browser_core::toast::Tone::Warning, e);
        }
        s.apply_theme();
    });
}

fn theme_picker(ui: Ui) -> View {
    let light = ui.read_data(|s| !s.themes.dark);
    let (offers, selection, accent) = ui.read_data(|s| (library::offers(&s.core.disk), Selection::load(&s.core.disk), prefs::accent_choice(&s.core.disk)));
    let themes = offers.into_iter().map(|offer| {
        let (name, chosen) = (offer.name.clone(), offer.chosen(&selection));
        let small = miniature(&offer, light);
        held(if chosen { format!("{name}, chosen") } else { name.clone() })
            .items_center()
            .gap(px(6.))
            .smooth_press()
            .on_press(move || {
                let offer = offer.clone();
                change_theme(ui, move |store| library::take(store, &offer));
            })
            .child(view().child(small).child(view().absolute().inset(px(-3.)).rounded(px(19.)).border(px(2.5)).border_color(if chosen {
                Theme::accent()
            } else {
                Theme::clear()
            })))
            .child(line(name, 13., if chosen { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM }))
    });
    let own = ui.read_data(|s| s.themes.active.parsed.tokens.accent >> 8);
    let accents = std::iter::once((prefs::THEME_ACCENT, own)).chain(prefs::ACCENTS).enumerate().map(|(ix, (name, color))| {
        held(format!("Accent: {name}"))
            .w(px(28.))
            .h(px(28.))
            .items_center()
            .justify_center()
            .smooth_press()
            .on_press(move || {
                change_theme(ui, move |store| if prefs::set_accent_choice(store, ix) { Ok(()) } else { Err("The accent could not be saved.".into()) })
            })
            .child(view().absolute().inset_0().rounded_full().border(px(2.)).border_color(if ix == accent { ink() } else { Theme::clear() }))
            .child(view().w(px(20.)).h(px(20.)).rounded_full().bg(rgb(color)))
    });
    view()
        .child(view().flex_row().items_center().mb(px(16.)).child(line("Theme", 24., FontWeight::BOLD).letter_spacing(px(-0.5)).flex_1()))
        .child(scroll().max_h(px(322.)).child(view().flex_row().flex_wrap().gap(px(12.)).p(px(3.)).children(themes.collect::<Vec<_>>())))
        .child(view().flex_row().justify_between().mt(px(18.)).children(accents.collect::<Vec<_>>()))
        .children(ui.read(|s| s.themes.space.is_some()).then(|| {
            line("This space has a theme of its own, which stays until you change it in Spaces.", 13., FontWeight::NORMAL)
                .number_of_lines(2)
                .text_color(soft)
                .mt(px(14.))
        }))
        .child(opens(glyphs::PALETTE, "All appearance settings", move || {
            ui.settings_pane.set(Pane::Appearance);
            ui.show(Screen::Settings);
        }))
}

fn menu(ui: Ui) -> View {
    let theming = ui.theming;
    if theming.get() {
        return view().child(themed(move || theme_picker(ui)));
    }
    let shareable = move || ui.read(|s| s.share_url().is_some());
    let star = move || {
        held("Save to Reading List")
            .w(px(42.))
            .h(px(42.))
            .rounded_full()
            .bg(fill)
            .items_center()
            .justify_center()
            .smooth_press()
            .on_press(move || {
                act(ui, |s| {
                    s.save_for_later(browser_core::now());
                });
                ui.show(Screen::Browse);
            })
            .child(glyph(glyphs::STAR, 22.))
    };
    view()
        .child(heading(ui).child(when(shareable, star)))
        .child(when(move || page_shown(ui), move || steps(ui)))
        .child(
            view()
                .flex_row()
                .gap(px(10.))
                .mb(px(15.))
                .child(tile("Share", "Share\u{2026}", glyphs::SHARE, shareable, move || ui.show(Screen::Share)))
                .child(tile("Copy link", "Copy Clean Link", glyphs::COPY, shareable, move || {
                    ui.copy_link(None, true);
                    ui.show(Screen::Browse);
                }))
                .child(tile("Reader", "Reader", glyphs::BOOK_OPEN, move || ui.read(|s| s.offers_reader()), move || ui.act(|s| s.open_reader())))
                .child(tile("Find", "Find in Page", glyphs::SEARCH, move || ui.read(|s| s.model.active.is_some()), move || ui.show(Screen::Find))),
        )
        .child(switches(
            glyphs::MOON,
            "Dark mode",
            Theme::accent,
            move || ui.read(|s| s.site_dark()),
            move || {
                act(ui, |s| {
                    s.set_site_dark(!s.site_dark());
                })
            },
        ))
        .child(zoom(ui))
        .child(dynamic(move || {
            let private = ui.read(|s| s.model.private());
            Some(row(glyphs::EYE_OFF, if private { "Close Private Space" } else { "Private Space" }, move || {
                act(ui, |s| if private { s.close_private() } else { s.enter_private() });
                ui.show(Screen::Browse);
            }))
        }))
        .child(opens(glyphs::PALETTE, "Theme", move || theming.set(true)))
        .child(opens(glyphs::BOOKMARK, "Library", move || ui.show(Screen::Bookmarks(None))))
        .child(opens(glyphs::GEAR, "Settings", move || ui.show(Screen::Settings)))
        .child(opens(glyphs::ELLIPSIS, "More", move || ui.full.set(true)))
}

fn segments(ui: Ui) -> View {
    let level = move || ui.read(|s| s.site_level()).unwrap_or_default();
    let items = [ShieldLevel::Standard, ShieldLevel::Strict, ShieldLevel::Lockdown].map(|l| {
        let on = move || level() == l;
        held(l.label())
            .flex_1()
            .h(px(40.))
            .rounded(px(11.))
            .items_center()
            .justify_center()
            .bg(move || if on() { solid(site_panel()) } else { site_panel().alpha(0.) })
            .style_when(on, |s| s.shadow_sm())
            .on_press(move || {
                play(Event::Toggle);
                act(ui, |s| {
                    s.set_site_level(Some(l));
                });
            })
            .child(themed(move || line(l.label(), 15., if on() { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })))
    });
    view().flex_row().p(px(3.)).rounded(px(14.)).bg(fill).mt(px(20.)).mb(px(10.)).children(items)
}

fn site(ui: Ui) -> View {
    let total = move || ui.read(|s| s.site_shield_total());
    let key = move || ui.read(|s| s.model.active);
    let muted = move || key().is_some_and(|k| ui.read(|s| s.tab_muted(k)));
    let named = named(ui);
    let blocking = move || ui.read(|s| !s.site_paused());
    let rule = move || POPUP_RULES.iter().position(|(rule, _)| *rule == ui.read(|s| s.site_popups())).unwrap_or(0);
    let pops = move || POPUP_RULES[rule()].1;
    let web = move || ui.read(|s| s.active_host().is_some());
    let block = held(move || SharedString::from(if blocking() { "Block ads and trackers here: On" } else { "Block ads and trackers here: Off" }))
        .role(AccessibilityRole::Switch)
        .h(px(44.))
        .justify_center()
        .on_press(move || {
            play(Event::Toggle);
            act(ui, move |s| s.set_site_paused(!s.site_paused()));
        })
        .child(switch(blocking, Secure::accent));
    view()
        .child(heading(ui).child(when(web, move || block.clone())))
        .child(line(move || SharedString::from(grouped(total())), 46., FontWeight::BOLD).line_height(px(46.)).letter_spacing(px(-1.8)))
        .child(
            line(move || if blocking() { "trackers and ads stopped here" } else { "Blocking is off on this site" }, 17., FontWeight::NORMAL)
                .text_color(soft)
                .mt(px(4.)),
        )
        .child(segments(ui))
        .child(row(glyphs::LOCK, "Connection", move || ui.full.set(true)).child(dynamic(move || {
            if named().1 {
                return Some(value("Not Secure").text_color(Secure::warning));
            }
            ui.read(|s| s.page_secure()).then(|| value("Secure"))
        })))
        .child(when(web, move || {
            row(glyphs::APP_WINDOW, "Pop-ups", move || {
                play(Event::Toggle);
                let next = POPUP_RULES[(untracked(rule) + 1) % POPUP_RULES.len()].0;
                act(ui, move |s| s.set_site_popups(next));
            })
            .label(move || SharedString::from(format!("Pop-ups: {}", pops())))
            .child(value(move || SharedString::from(pops())))
        }))
        .child(zoom(ui))
        .child(when(
            move || key().is_some_and(|k| ui.read(|s| s.can_mute(k))),
            move || {
                switches(glyphs::VOLUME_X, "Mute site", Secure::accent, muted, move || {
                    if let Some(k) = untracked(key) {
                        ui.act(|s| s.toggle_site_muted(k));
                    }
                })
            },
        ))
        .child(opens(glyphs::ELLIPSIS, "More for this site", move || ui.full.set(true)))
}

fn grouped(n: i64) -> String {
    let digits = n.max(0).to_string();
    let mut out = String::new();
    for (ix, c) in digits.chars().enumerate() {
        if ix > 0 && (digits.len() - ix).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// The page menu and the site card, grown from the control that opened them.
pub(super) fn cards(ui: Ui) -> impl IntoElement {
    let shown = computed(move || {
        let screen = ui.screen.get();
        (matches!(screen, Screen::Menu | Screen::Shield) && carded(ui, screen)).then_some(screen)
    });
    m::presence(
        move || shown.get(),
        move |_| ui.read(|s| s.model.private()),
        move |screen| {
            let leaving = move || shown.get().is_none();
            view()
                .absolute()
                .inset_0()
                .pointer_events(move || if leaving() { PointerEvents::None } else { PointerEvents::Auto })
                .child(floor(ui, || BAR + SHEET_RADIUS, BAR))
                .child(button().accessibility_label("Close").absolute().inset_0().on_press(move || ui.show(Screen::Browse)))
                .child(dynamic(move || {
                    let (body, color): (_, fn() -> Rgba) = if screen.get() == Screen::Menu { (menu(ui), panel) } else { (site(ui), site_panel) };
                    let card = glass(view().absolute().left(px(12.)).right(px(12.)).bottom(px(0.)).rounded(px(SHEET_RADIUS)), SHEET_RADIUS, color);
                    Some(
                        m::Grow::from_press()
                            .leave_when(leaving)
                            .bind(card.child(scroll().max_h(move || px(ui.area.get().size.height.0 - 8.)).child(body.p(px(20.))))),
                    )
                }))
        },
    )
}

/// A question's card, or one that `alarms` with a warning's colours, on the system's glass while
/// the chrome floats.
pub(super) fn question(ui: Ui, alarms: bool, rows: Vec<AnyElement>) -> View {
    if !computed(move || on(ui)).get() {
        return question::card(rows);
    }
    question::rows_in(glass(view().rounded(px(SHEET_RADIUS)), SHEET_RADIUS, if alarms { warning_panel } else { question_panel }), rows)
}

/// Where that card stands: above the bar on a phone, under the address elsewhere.
pub(super) fn placed(ui: Ui, card: impl IntoElement) -> View {
    let room = view().p(px(12.)).pointer_events(PointerEvents::BoxNone);
    let card = view().flex_shrink(1.).min_h(px(0.)).bind_motion(&m::popup_in()).child(card);
    if computed(move || ui.wide()).get() { room.items_center().child(card.w(px(question::WIDTH + 44.))) } else { room.justify_end().child(card) }
}

fn card_width(whole: bool) -> f32 {
    let room = window().width.0 - 32.;
    if whole { room } else { (room - 14.) / 2. }
}

fn open_tab(ui: Ui, key: TabKey) {
    light();
    act(ui, |s| s.activate(key));
    ui.show(Screen::Browse);
}

fn thumb(ui: Ui, key: TabKey, whole: bool) -> View {
    let close = glass(
        held(move || SharedString::from(format!("Close {}", ui.read(|s| s.tab_title(key)))))
            .absolute()
            .right(px(8.))
            .top(px(8.))
            .w(px(30.))
            .h(px(30.))
            .rounded(px(15.))
            .items_center()
            .justify_center()
            .hit_slop(Edges::all(px(7.)))
            .smooth_press(),
        15.,
        base,
    )
    .on_press(move || {
        play(Event::TabClosed);
        act(ui, |s| s.close_tab(key));
    })
    .child(glyph(glyphs::CLOSE, 14.));
    let on = move || ui.read(|s| s.model.active == Some(key));
    let shot = computed(move || still(ui, key));
    held(move || SharedString::from(ui.read(|s| s.tab_title(key))))
        .w(px(card_width(whole)))
        .active(|s| s.scale(0.97))
        .smooth()
        .on_press(move || open_tab(ui, key))
        .on_long_press(move || panels::tab_menu(ui, key))
        .child(
            view()
                .h(px(if whole { 230. } else { 176. }))
                .child(
                    view().absolute().inset(px(-3.)).rounded(px(21.)).border(px(3.)).border_color(move || if on() { Theme::accent() } else { Theme::clear() }),
                )
                .child(view().flex_1().rounded(px(18.)).overflow_hidden().bg(|| solid(base())).border(px(0.5)).border_color(track).child(dynamic(move || {
                    Some(match shot.get() {
                        Some(png) => image(SharedString::from(png)).w_full().h_full().object_top().into_element(),
                        None => view().flex_1().items_center().justify_center().child(small_icon(ui, key, 44.)).into_element(),
                    })
                })))
                .child(close),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(7.))
                .mt(px(7.))
                .px(px(4.))
                .h(px(20.))
                .child(small_icon(ui, key, 18.))
                .child(line(move || SharedString::from(ui.read(|s| s.tab_title(key))), 13.5, FontWeight::MEDIUM).flex_1()),
        )
}

fn small_icon(ui: Ui, key: TabKey, size: f32) -> impl IntoElement {
    dynamic(move || {
        let (icon, url) = ui.read(|s| {
            let url = s.tab_url(key);
            (s.site_icon(&url), url)
        });
        let host = browser_core::command::host_of(&url).unwrap_or_default();
        Some(if host.is_empty() { image(super::logo(ui)).w(px(size)).h(px(size)).into_element() } else { site_tile(icon, &host, size).into_element() })
    })
}

pub(super) fn tabs(ui: Ui) -> impl IntoElement {
    let name = move || {
        let space = ui.read(|s| s.model.current_space().map(|c| c.space.name.clone()).unwrap_or_default());
        bars::mode_name(ui).map_or(space, str::to_owned)
    };
    let query = signal(None::<String>);
    let order = move || {
        let query = query.get().unwrap_or_default();
        let query = query.trim();
        ui.read(|s| {
            let shown = if query.is_empty() { s.model.visible_tab_order() } else { s.model.tabs.iter().map(|t| s.model.key(t)).collect() };
            shown.into_iter().filter(|k| find::matches(query, &s.tab_title(*k), &s.tab_url(*k))).collect::<Vec<_>>()
        })
    };
    let whole = ui.read_data(|s| s.switch_on(prefs::TAB_CARDS));
    let closable = move || query.with(|q| q.as_ref().is_none_or(|q| q.trim().is_empty())) && ui.read(|s| !s.model.ephemeral_keys().is_empty());
    let round = |name: &'static str, source: &'static str| {
        held(name).w(px(40.)).h(px(40.)).rounded(px(20.)).bg(fill).items_center().justify_center().smooth_press().child(glyph(source, 18.))
    };
    let searching = move || {
        text_field("Search tabs", "Search Tabs")
            .mb(px(16.))
            .value(move || query.get().unwrap_or_default())
            .on_change(move |v: &str| query.set(Some(v.to_owned())))
            .return_key_type(ReturnKeyType::Search)
            .auto_capitalize(AutoCapitalize::None)
            .auto_correct(false)
            .auto_focus(true)
            .test_id("tabs-search")
    };
    view()
        .absolute()
        .inset_0()
        .child(
            view()
                .absolute()
                .left(px(0.))
                .right(px(0.))
                .top(move || px(-safe_area().top.0))
                .bottom(px(-BAR))
                .backdrop_blur(px(30.))
                .bg(|| base().alpha(base().a.max(if Theme::is_light() { 0.95 } else { 0.72 })))
                .bind_motion(&m::fade_in()),
        )
        .child(
            scroll().flex_1().mb(px(-BAR)).child(
                view()
                    .px(px(16.))
                    .pt(px(6.))
                    .pb(px(BAR + 24.))
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap(px(8.))
                            .mx(px(4.))
                            .mt(px(4.))
                            .mb(px(16.))
                            .child(
                                held(move || SharedString::from(format!("Spaces: {}", name())))
                                    .flex_1()
                                    .min_w_0()
                                    .on_press(move || ui.show(Screen::Spaces))
                                    .on_long_press(move || ui.listing.set(true))
                                    .child(line(move || SharedString::from(name()), fitted(32.), FontWeight::BOLD).letter_spacing(px(-1.))),
                            )
                            .child(when(closable, move || {
                                held("Close All")
                                    .h(px(40.))
                                    .px(px(14.))
                                    .rounded(px(20.))
                                    .bg(fill)
                                    .justify_center()
                                    .hit_slop(Edges::all(px(2.)))
                                    .smooth_press()
                                    .on_press(move || {
                                        play(Event::TabClosed);
                                        act(ui, |s| {
                                            let keys = s.model.ephemeral_keys();
                                            s.close_many(&keys);
                                        });
                                    })
                                    .child(line("Close All", fitted(15.), FontWeight::MEDIUM))
                            }))
                            .child(
                                round("Search Tabs", glyphs::SEARCH)
                                    .on_press(move || query.update(|q| *q = if q.is_some() { None } else { Some(String::new()) })),
                            )
                            .child(round("Tab List", glyphs::ELLIPSIS).on_press(move || ui.listing.set(true))),
                    )
                    .child(when(move || query.with(Option::is_some), searching))
                    .child(when(
                        move || query.with(|q| q.as_ref().is_some_and(|q| !q.trim().is_empty())) && order().is_empty(),
                        || line("No tabs match", 17., FontWeight::NORMAL).text_color(soft).mt(px(16.)),
                    ))
                    .child(view().flex_row().flex_wrap().gap_x(px(14.)).gap_y(px(16.)).child(each(
                        order,
                        |k: &TabKey| *k,
                        move |key, _| thumb(ui, key.get_untracked(), whole),
                    ))),
            ),
        )
}

/// What lies behind an empty tab: the lake in the theme's colours, unless the user picked another
/// backdrop or the theme has no glass.
fn lake() -> Option<String> {
    let size = window();
    floating::lake(&Theme::tokens(), Theme::is_light(), size.width.0, size.height.0, size.height.0 * SITES + 58.)
}

fn lake_shown(ui: Ui) -> bool {
    ui.read_data(|s| s.themes.lake)
}

/// The lake behind an empty tab or a warning, and the plain ground behind Settings.
pub(super) fn ground(ui: Ui) -> impl IntoElement {
    let empty = computed(move || on(ui) && grounded(ui) && !settings_shown(ui));
    view().absolute().inset_0().pointer_events(PointerEvents::None).child(when(move || settings_shown(ui), || view().flex_1().bg(|| solid(base())))).child(
        when(
            move || empty.get(),
            move || {
                themed(move || {
                    let size = window();
                    match lake().filter(|_| lake_shown(ui)) {
                        Some(markup) => glyphs::picture(&markup, size.width.0, size.height.0).into_element(),
                        None => view()
                            .flex_1()
                            .paint(Theme::backdrop())
                            .child(tarn_nsh_shared::backdrop::behind(browser_core::backdrop::Rect::default, ui.touches))
                            .into_element(),
                    }
                })
            },
        ),
    )
}

fn warns(s: &super::AppShell) -> bool {
    s.active_page().is_some_and(|p| p.stopped() || p.load_failed)
}

fn start_tile(ink: Rgba, name: String, host: String, icon: Option<String>, press: impl Fn() + 'static, hold: Option<Box<dyn Fn()>>) -> View {
    let tile = held(name.clone())
        .w(relative(0.25))
        .h(px(TILE_ROW))
        .px(px(4.))
        .items_center()
        .gap(px(7.))
        .active(|s| s.opacity(0.7))
        .on_press(press)
        .child(site_tile(icon, &host, 58.))
        .child(line(name, fitted(13.), FontWeight::MEDIUM).w_full().text_center().text_color(move || ink));
    match hold {
        Some(hold) => tile.on_long_press(hold),
        None => tile,
    }
}

fn tiles(ui: Ui) -> Vec<View> {
    let ink = if lake_shown(ui) { rgb(0xffffff) } else { rgba(Theme::scene().ink(&Theme::tokens())) };
    let host = |url: &str| browser_core::command::host_of(url).unwrap_or_default();
    let shown = ui.read_data(|s| s.switch_on(browser_core::quick_links::SHOW));
    let links = if shown { ui.read_data(|s| s.core.quick_links(s.model.profile())) } else { Default::default() };
    let pins = ui.read(|s| browser_core::sidebar::all_start_favourites(&s.model));
    let editable = ui.read_data(|s| s.core.quick_links_editable(s.model.profile()));
    let links = links.iter().enumerate().map(|(ix, link)| {
        let url = link.url.clone();
        let icon = ui.read(|s| s.site_icon(&url));
        let hold = editable.then(|| Box::new(move || ui.show(Screen::QuickLink(Some(ix)))) as Box<dyn Fn()>);
        start_tile(ink, link.label(), host(&link.url), icon, move || ui.act(|s| s.navigate(&url)), hold)
    });
    let pins = pins.into_iter().map(|key| {
        let (title, url) = ui.read(|s| (s.tab_title(key), s.tab_url(key)));
        let icon = ui.read(|s| s.site_icon(&url));
        start_tile(ink, title, host(&url), icon, move || open_tab(ui, key), Some(Box::new(move || panels::tab_menu(ui, key))))
    });
    links.chain(pins).collect()
}

/// The sites in rows of four from the shore down. Rows the bar would cover scroll, and fade where
/// they leave.
fn sites(ui: Ui) -> View {
    let step = TILE_ROW + TILE_GAP;
    let mut tiles = tiles(ui).into_iter().peekable();
    let rows: Vec<Vec<View>> = std::iter::from_fn(|| tiles.peek().is_some().then(|| tiles.by_ref().take(4).collect())).collect();
    let top = move || window().height.0 * SITES - safe_area().top.0;
    let room = move || ui.area.get().size.height.0 - top();
    let full = rows.len() as f32 * step - TILE_GAP;
    let at = signal(0_f32);
    let rows = rows.into_iter().enumerate().map(move |(ix, row)| {
        let shown = move || {
            let y = ix as f32 * step - at.get();
            (1. + y / TILE_GAP).min(1. - (y + TILE_ROW - room()) / TILE_ROW).clamp(0., 1.)
        };
        view().flex_row().opacity(shown).children(row)
    });
    let rows = view().px(px(24. - 5.)).pt(px(TILE_GAP)).gap(px(TILE_GAP)).pointer_events(PointerEvents::BoxNone).children(rows.collect::<Vec<_>>());
    let place = view().absolute().left(px(0.)).right(px(0.)).top(move || px(top() - TILE_GAP)).pointer_events(PointerEvents::BoxNone);
    if computed(move || full <= room()).get() {
        return place.child(rows);
    }
    place.bottom(px(-BAR)).child(scroll().flex_1().scrollbar(false).on_scroll(move |e: &ScrollEvent| at.set(e.offset.y.0)).child(rows.pb(px(BAR + 8.))))
}

pub(super) fn start(ui: Ui) -> impl IntoElement {
    let hidden = move || over_page(ui);
    view()
        .flex_1()
        .child(themed(move || {
            if tarn_nsh_shared::backdrop::takes_input() && !lake_shown(ui) {
                return tarn_nsh_shared::backdrop::catcher(ui.touches).top(move || px(-safe_area().top.0)).bottom(px(-BAR)).into_element();
            }
            button().accessibility_label("Search or enter an address").absolute().inset_0().on_press(move || ui.edit_address()).into_element()
        }))
        .child(
            view()
                .px(px(16.))
                .pt(px(8.))
                .gap_3()
                .items_center()
                .pointer_events(PointerEvents::BoxNone)
                .child(themed(move || bars::private_badge(ui)))
                .child(themed(move || view().w_full().child(super::calendar::start(ui))))
                .child(themed(move || view().w_full().child(super::devtools::server_strip(ui)))),
        )
        .child(
            view()
                .absolute()
                .inset_0()
                .pointer_events(PointerEvents::BoxNone)
                .opacity(move || if hidden() { 0_f32 } else { 1. })
                .accessibility_elements_hidden(hidden)
                .smooth()
                .child(themed(move || sites(ui))),
        )
}

fn found(icon: AnyElement, name: String, right: &'static str, picked: impl Fn() -> bool + 'static, press: impl Fn() + 'static) -> View {
    held(name.clone())
        .flex_row()
        .items_center()
        .h(px(54.))
        .gap(px(14.))
        .px(px(12.))
        .rounded(px(18.))
        .bg(move || if picked() { fill() } else { fill().alpha(0.) })
        .active(|s| s.bg(fill()))
        .on_press(press)
        .child(view().w(px(28.)).items_center().child(icon))
        .child(view().flex_1().min_w_0().child(line(name, 17., FontWeight::NORMAL)))
        .child(line(right, 14., FontWeight::NORMAL).text_color(soft))
}

/// The best match sits nearest the thumb, above the row that does what Go does.
fn found_rows(ui: Ui) -> View {
    let typed = ui.address.get();
    let searches = ui.read(|s| s.searches(&typed));
    let answers = browser_core::palette::answers(&typed).into_iter().take(1).map(|a| {
        let copy = a.copy.clone();
        found(
            glyph(glyphs::SPARKLES, 18.).into_element(),
            a.label,
            browser_core::palette::ANSWER_DETAIL,
            || false,
            move || {
                bars::cancel(ui);
                ui.copy_answer(copy.clone());
            },
        )
    });
    let rows = ui.suggest.get().into_iter().take(FOUND).enumerate().map(|(ix, h)| {
        let name = browser_core::command::display_title("", &h.title, &h.url);
        let icon = ui.read(|s| s.site_icon(&h.url));
        let host = browser_core::command::host_of(&h.url).unwrap_or_default();
        let (url, item, title) = (h.url.clone(), browser_core::palette::Item::History(h.url), name.clone());
        found(
            site_tile(icon, &host, 28.).into_element(),
            name,
            "",
            move || ui.picked.get() == Some(ix),
            move || {
                dismiss_keyboard();
                ui.open_typed(&url);
            },
        )
        .on_long_press(move || ui.actions.set(Some((item.clone(), title.clone(), None))))
    });
    let mut listed: Vec<View> = rows.collect();
    listed.reverse();
    let (source, does) = if searches { (glyphs::SEARCH, "Search") } else { (glyphs::GLOBE, "Open") };
    let text = typed.clone();
    let go = found(
        glyph(source, 18.).into_element(),
        typed.trim().to_owned(),
        does,
        move || ui.picked.get().is_none(),
        move || {
            dismiss_keyboard();
            ui.open_typed(&text);
        },
    );
    view().children(listed).children(answers.collect::<Vec<_>>()).child(go)
}

fn search_card(ui: Ui) -> View {
    let blank = computed(move || ui.address.with(|a| a.trim().is_empty()));
    glass(view().rounded(px(28.)), 28., panel)
        .child(scroll().max_h(px((FOUND + 2) as f32 * 54. + 20.)).keyboard_taps(KeyboardTaps::Handled).child(
            view().p(px(10.)).style_when(move || blank.get(), |s| s.pb(px(28.))).child(dynamic(move || {
                if let Some((item, name, _)) = ui.actions.get() {
                    return Some(bars::action_rows(ui, item, name));
                }
                Some(if blank.get() { untracked(|| bars::section_rows(ui, &super::mac::sections(ui), |_| m::fade_in())) } else { found_rows(ui) })
            })),
        ))
        .child(when(
            move || blank.get(),
            || {
                view()
                    .absolute()
                    .left(px(0.))
                    .right(px(0.))
                    .bottom(px(0.))
                    .h(px(36.))
                    .rounded_b(px(28.))
                    .pointer_events(PointerEvents::None)
                    .bg_linear(deg(180.))
                    .gradient_from(|| panel().alpha(0.))
                    .gradient_to(|| solid(panel()))
            },
        ))
}

fn field(ui: Ui) -> View {
    let editable = move || ui.address.with(String::is_empty) && !ui.new_tab.get() && page_shown(ui);
    glass(view().h(px(FIELD)).rounded(px(FIELD / 2.)).px(px(12.)).flex_row().items_center(), FIELD / 2., panel)
        .child(bars::address_input(ui).text_size(px(17.)).placeholder("Search or address").placeholder_color(Secure::faint))
        .child(when(editable, move || {
            held("Edit This Address")
                .w(px(36.))
                .h(px(44.))
                .items_center()
                .justify_center()
                .on_press(move || super::caret_at_end(ui.address, ui.field, ui.read(|s| s.active_url())))
                .child(view().text_color(soft).child(glyphs::icon(glyphs::PENCIL, 17.)))
        }))
}

/// What floats over everything: the page's own colour under the clock while the bar is tucked
/// away, and the search field with its card.
pub(super) fn layer(ui: Ui) -> impl IntoElement {
    let tucked = move || on(ui) && page_shown(ui) && ui.collapsed.get() && ui.screen.get() == Screen::Browse && !ui.editing.get();
    let color = move || page_color(ui);
    let typing = computed(move || on(ui) && ui.editing.get());
    view()
        .absolute()
        .inset_0()
        .pointer_events(PointerEvents::BoxNone)
        .child(when(tucked, move || {
            themed(move || {
                view()
                    .absolute()
                    .left(px(0.))
                    .right(px(0.))
                    .top(px(0.))
                    .h(px(FADE))
                    .pointer_events(PointerEvents::None)
                    .bg_linear(deg(180.))
                    .gradient_from(color())
                    .gradient_via(color())
                    .gradient_via_position(percentage(0.6))
                    .gradient_to(color().alpha(0.))
            })
        }))
        .child(when(
            move || typing.get(),
            move || {
                view()
                    .absolute()
                    .inset_0()
                    .justify_end()
                    .px(px(12.))
                    .style_with(|s| if keyboard_height().0 > 0. { s.pb_keyboard_plus(px(12.)) } else { s.pb_safe_area_plus(px(12.)) })
                    .gap(px(12.))
                    .child(floor(ui, || keyboard_height().0.max(safe_area().bottom.0) + 12. + FIELD + 12. + 28., 0.))
                    .child(button().accessibility_label("Cancel").absolute().inset_0().on_press(move || bars::cancel(ui)))
                    .child(bars::suggestion_keys(ui))
                    .child(ui.invalid_note())
                    .child(search_card(ui).bind_motion(&m::pop_in()))
                    .child(field(ui).bind_motion(&m::fade_in()))
            },
        ))
}

fn group(rows: impl IntoIterator<Item = View>) -> View {
    view().mt(px(16.)).px(px(18.)).py(px(4.)).rounded(px(20.)).bg(fill).children(rows)
}

fn choose_level(ui: Ui) {
    let levels = [ShieldLevel::Standard, ShieldLevel::Strict, ShieldLevel::Lockdown];
    let dialog = levels.iter().fold(alert_dialog().title("Shield level").action_sheet(), |d, l| d.action(l.as_str(), l.label()));
    let answer = dialog.cancel("cancel", "Cancel").show();
    spawn(async move {
        if let Some(picked) = answer.await.ok().and_then(|a| a.action)
            && let Some(level) = levels.into_iter().find(|l| *l.as_str() == *picked)
        {
            panels::set_default_level(ui, level, || {});
        }
    });
}

pub(super) fn settings(ui: Ui) -> impl IntoElement {
    let week = computed(move || {
        let (card, private) = sheets::read_card(ui)?;
        let days = browser_core::shield_card::day_totals(&card.week);
        Some((card.name, if private { 0 } else { days.iter().map(|(_, n)| n).sum::<i64>() }))
    });
    let banner = held("Profile and Shield Card")
        .on_press(move || ui.full.set(true))
        .h(px(206.))
        .rounded(px(24.))
        .overflow_hidden()
        .bg_linear(deg(140.))
        .gradient_from(|| rgba(floating::banner(&Theme::tokens())[0]))
        .gradient_to(|| rgba(floating::banner(&Theme::tokens())[1]))
        .child(view().absolute().right(px(-26.)).top(px(-14.)).opacity(0.2).child(glyphs::picture(PEAK_SHAPE, 190., 190. * 62. / 72.)))
        .child(dynamic(move || {
            let (name, stopped) = week.get().unwrap_or_default();
            let white = |t: Text| t.text_color(|| rgb(0xffffff));
            Some(
                view()
                    .flex_1()
                    .p(px(22.))
                    .child(white(line(name, 19., FontWeight::SEMIBOLD)))
                    .child(view().flex_1())
                    .child(white(line(grouped(stopped), 46., FontWeight::BOLD)).letter_spacing(px(-1.8)).line_height(px(48.)))
                    .child(white(line("trackers and ads stopped this week", 15., FontWeight::NORMAL))),
            )
        }));
    let to = move |tab: usize| move || ui.settings_pane.set(panes::first(tab));
    scroll().flex_1().child(
        view()
            .px(px(20.))
            .pt(px(6.))
            .pb(px(24.))
            .child(line("Settings", 32., FontWeight::BOLD).letter_spacing(px(-1.)).mt(px(4.)).mb(px(19.)))
            .child(banner)
            .child(group([
                row(glyphs::SHIELD, "Shield level", move || choose_level(ui))
                    .child(value(move || SharedString::from(ui.read_data(|s| s.default_level()).label()))),
                opens(glyphs::PERSON, "Profiles", move || ui.show(Screen::Spaces)),
            ]))
            .child(group([
                opens(glyphs::GLOBE, "Browsing", to(1)),
                opens(glyphs::PALETTE, "Appearance", to(2)),
                opens(glyphs::LOCK, "Protection", to(3)),
                opens(glyphs::SPARKLES, "Extensions and AI", to(4)),
                opens(glyphs::GEAR, "Advanced", to(5)),
            ])),
    )
}
