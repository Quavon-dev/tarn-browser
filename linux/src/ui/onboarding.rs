// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use browser_core::command::ENGINES;
use browser_core::frame::Preset;
use browser_core::layout::TabPlacement;
use browser_core::onboarding::intro::{self, DUSK, LAKE, Layer, NIGHT};
use browser_core::onboarding::{self as setup, ANGLES, APPS, Bar, Choices, Client, Flow, Follow, Pace, SAMPLE_TABS, Source, Step, Target, privacy};
use browser_core::shortcuts::CtrlTab;
use browser_core::theme_library::Tint;
use nsh_core::prelude::*;
use shield::ShieldLevel;
use tarn_nsh_shared::motion::{animates, popping, reduced};

use super::tools::note;
use super::{Panel, Ui, act, read, show};
use crate::browser::Browser;
use crate::controls::{accent_pill, label, pill, segmented, small};
use crate::icons;
use crate::theme::{Paint, Theme};

const LOOP: f32 = 2400.;
const INTRO: f32 = intro::DURATION.as_millis() as f32;

thread_local! {
    static FOCUSED_BAR: Cell<Option<Bar>> = const { Cell::new(None) };
}

#[derive(Clone)]
pub struct Setup {
    flow: Flow,
    error: Option<String>,
    /// The first-launch intro plays over the card.
    intro: bool,
    /// Installed app icon files: `Source::ALL`, then `APPS`.
    icons: Vec<Option<String>>,
}

/// What the panel shows of the flow, so the signal notices every change it draws.
impl PartialEq for Setup {
    fn eq(&self, o: &Self) -> bool {
        let shown = |s: &Setup| (s.flow.at, s.flow.steps.clone(), s.flow.choices.clone(), s.flow.editing(), s.flow.hue_shade(), s.error.clone(), s.intro);
        shown(self) == shown(o)
    }
}

/// The current space, while it is the one setup opened in; elsewhere setup waits.
fn target<R>(ui: Ui, f: impl FnOnce(&Target<crate::shortcuts::Linux>) -> R) -> Option<R> {
    let opened_in = ui.setup.with_untracked(|s| s.as_ref().map(|s| (s.flow.profile, s.flow.space)));
    read(ui, |b| {
        let space = b.model.current_space().filter(|s| !s.private && b.model.agent_profile.is_none())?;
        if opened_in.is_some_and(|o| o != (space.space.profile_id, space.space.id)) {
            return None;
        }
        let t =
            Target { store: &b.core.disk, keys: &crate::shortcuts::Linux, profile: space.space.profile_id, space: space.space.id, now: browser_core::now() };
        Some(f(&t))
    })
    .flatten()
}

/// The file of the first of `names` the GTK icon theme has.
fn installed_icon(names: &[&str]) -> Option<String> {
    use webkit6::gio::prelude::FileExt;
    use webkit6::gtk;
    if !gtk::is_initialized_main_thread() {
        return None;
    }
    let theme = gtk::IconTheme::for_display(&webkit6::gdk::Display::default()?);
    let name = names.iter().find(|n| theme.has_icon(n))?;
    let found = theme.lookup_icon(name, &[], 128, 1, gtk::TextDirection::None, gtk::IconLookupFlags::empty());
    found.file()?.path()?.to_str().map(str::to_owned)
}

/// Opens setup in this window, shown at once on the start page; never in a private space. False
/// when it could not open here.
pub fn open(ui: Ui) -> bool {
    let pending = ui.setup.get_untracked();
    ui.setup.set(None);
    let found = std::env::home_dir().map(|home| browser_core::import::sources(&home)).unwrap_or_default();
    let Some(flow) = target(ui, |t| {
        setup::begin(t.store).ok();
        Flow::new(t, Client::Desktop, found, browser_core::import::available())
    }) else {
        ui.setup.set(pending);
        return false;
    };
    let icons = Source::ALL.iter().map(|s| installed_icon(s.desktop_icons())).chain((0..APPS.len()).map(|ix| installed_icon(setup::app_icons(ix).1))).collect();
    ui.setup.set(Some(Setup { flow, error: None, intro: false, icons }));
    let start = ui.snap.with_untracked(|s| !s.tab || s.blank);
    if start && ui.panel.get_untracked() != Panel::Setup {
        show(ui, Panel::Setup);
    }
    true
}

/// Set Up Tarn Again: setup shows now, whatever tab or panel is open.
pub fn reopen(ui: Ui) {
    if open(ui) && ui.panel.get_untracked() != Panel::Setup {
        show(ui, Panel::Setup);
    }
}

/// The first launch opens setup behind a short intro: the lake rises and becomes the card.
pub fn play_intro(ui: Ui) {
    if reduced() {
        return;
    }
    ui.setup.update(|s| s.iter_mut().for_each(|s| s.intro = true));
    drop(set_timeout(Duration::from_secs_f32(INTRO / 1000.), move || end_intro(ui)));
}

/// Runs `action` on the flow with this window's target, then does what it asks of the shell.
fn run(ui: Ui, action: impl FnOnce(&mut Setup, &Target<crate::shortcuts::Linux>) -> Follow) {
    let Some(mut s) = ui.setup.get_untracked() else { return };
    let Some(follow) = target(ui, |t| action(&mut s, t)) else { return };
    s.error = follow.error.clone();
    let top = s.flow.choices.tabs == TabPlacement::Top;
    ui.setup.set(Some(s));
    if follow.tabs {
        super::set_tabs_on_top(top);
    }
    if follow.theme {
        super::themes_changed();
    }
    if follow.keys {
        ui.keys_rev.update(|r| *r += 1);
    }
    if follow.prefs {
        super::act_everywhere(|b| {
            b.archive_unused_tabs();
        });
        super::themes_changed();
    }
    if follow.space {
        act(ui, Browser::sync_shared);
    }
    if !follow.privacy.is_empty() {
        let changed = follow.privacy.clone();
        super::act_everywhere(move |b| b.apply_privacy(&changed));
    }
    if let Some(level) = follow.shield {
        super::pick_level(ui, level);
    }
    if follow.finished {
        ui.setup.set(None);
        if ui.panel.get_untracked() == Panel::Setup {
            show(ui, Panel::None);
        }
    }
    let on_shield = ui.setup.with_untracked(|s| s.as_ref().is_some_and(|s| s.flow.step() == Step::Shield));
    if !on_shield && ui.confirm.with_untracked(|c| c.as_deref() == Some("lockdown")) {
        ui.confirm.set(None);
    }
    if ui.setup.with_untracked(|s| s.as_ref().is_some_and(|s| s.flow.step() == Step::Import)) {
        super::import::load(ui);
    }
}

fn choose(ui: Ui, change: impl FnOnce(&mut Choices)) {
    run(ui, |s, t| s.flow.choose(t, change));
}

/// Close and Esc end setup; in a private space, where nothing else of it is written, too.
pub fn close(ui: Ui) {
    if ui.setup.with_untracked(|s| s.as_ref().is_some_and(|s| s.intro)) {
        return end_intro(ui);
    }
    if target(ui, |_| ()).is_some() {
        return run(ui, |s, t| s.flow.close(t));
    }
    if let Err(e) = setup::finish(&super::core().disk) {
        return ui.setup.update(|s| s.iter_mut().for_each(|s| s.error = Some(e.clone())));
    }
    ui.setup.set(None);
    if ui.panel.get_untracked() == Panel::Setup {
        show(ui, Panel::None);
    }
}

/// Setup left pending shows again on the start page of the space it opened in, never elsewhere.
pub fn follow(ui: Ui) {
    effect(move || {
        let opened_in = ui.setup.with(|s| s.as_ref().map(|s| s.flow.space));
        let pending = opened_in.is_some();
        let (start, elsewhere) = ui.snap.with(|s| (!s.tab || s.blank, s.space.is_none_or(|(private, id)| private || opened_in.is_some_and(|o| o != id))));
        let (panel, editing) = (ui.panel.get(), ui.editing.get());
        untracked(|| {
            if panel == Panel::Setup && elsewhere {
                show(ui, Panel::None);
            } else if pending && panel == Panel::None && start && !elsewhere && !editing {
                ui.panel.set(Panel::Setup);
            }
        });
    });
}

pub fn next(ui: Ui) {
    run(ui, |s, t| s.flow.next(t));
}

pub fn back(ui: Ui) {
    run(ui, |s, t| {
        s.flow.back(t);
        Follow::default()
    });
}

fn skip(ui: Ui) {
    run(ui, |s, t| s.flow.skip(t));
}

/// After the Lockdown question was cancelled, setup shows the level the profile kept.
pub fn sync_shield(ui: Ui) {
    run(ui, |s, t| {
        s.flow.sync_shield(t);
        Follow::default()
    });
}

fn set_bar(ui: Ui, which: Bar, value: f32) {
    run(ui, |s, t| s.flow.set_bar(t, which, value));
}

/// How far a key moves `which`: one offered thickness for the frame.
fn bar_step(which: Bar) -> f32 {
    match which {
        Bar::Thickness => f32::from(browser_core::frame::STEPS[1] - browser_core::frame::STEPS[0]) / f32::from(browser_core::frame::MAX),
        _ => 0.02,
    }
}

/// Left and Right move the focused slider, while its step shows.
fn nudge(ui: Ui, direction: f32) {
    let Some(which) = FOCUSED_BAR.get() else { return };
    let Some(value) = ui.setup.with_untracked(|s| {
        let s = s.as_ref()?;
        let shown = match which {
            Bar::Thickness => s.flow.step() == Step::Frame && s.flow.choices.margin > 0,
            _ => s.flow.step() == Step::Colour,
        };
        shown.then(|| s.flow.bar(which))
    }) else {
        return;
    };
    set_bar(ui, which, value + direction * bar_step(which));
}

fn alpha(colour: Rgba, a: f32) -> Rgba {
    Rgba { a, ..colour }
}

fn heading(content: &str, size: f32) -> Text {
    text(content.to_owned()).text_size(px(size)).font_weight(FontWeight::MEDIUM).text_color(Theme::text())
}

fn caption(content: impl Into<String>) -> Text {
    small(content.into()).text_color(Theme::muted())
}

fn tiny(content: &str) -> Text {
    text(content.to_owned()).text_size(px(10.)).text_color(Theme::text())
}

fn monogram(letter: char, colour: u32, size: f32) -> View {
    rounded_tile(colour, size).child(text(letter.to_string()).text_size(px((size * 0.5).round())).font_weight(FontWeight::BOLD).text_color(rgb(0xffffff)))
}

fn rounded_tile(colour: u32, size: f32) -> View {
    view().w(px(size)).h(px(size)).flex_none().rounded(px(size * 0.28)).items_center().justify_center().bg(rgb(colour))
}

/// A real icon where the device has one, else the brand's glyph on its colour, else its letter.
fn logo(icon: Option<String>, brand: Option<&str>, (letter, colour): (char, u32), size: f32) -> AnyElement {
    match icon {
        Some(file) if file.ends_with(".svg") => svg(file).w(px(size)).h(px(size)).into_element(),
        Some(file) => image(file).w(px(size)).h(px(size)).into_element(),
        None => match brand.and_then(|b| tarn_nsh_shared::brands::brand(b, size * 0.58)) {
            Some(glyph) => rounded_tile(colour, size).child(glyph).into_element(),
            None => monogram(letter, colour, size).into_element(),
        },
    }
}

fn favicon(ui: Ui, url: &str) -> Option<String> {
    let host = url::Url::parse(url).ok()?.host_str()?.to_owned();
    ui.icons.with(|i| i.find(&host)).map(|icon| icon.to_string())
}

fn source_logo(s: &Setup, source: Source, size: f32) -> AnyElement {
    if source == Source::Fresh {
        return icons::mark(size).into_element();
    }
    let ix = Source::ALL.iter().position(|x| *x == source).unwrap_or(0);
    logo(s.icons.get(ix).cloned().flatten(), source.brand(), source.monogram(), size)
}

/// The app's installed icon, else the profile's stored icon of its site, else its brand or letter.
fn app_logo(ui: Ui, s: &Setup, ix: usize, size: f32) -> AnyElement {
    let (name, url, colour) = APPS[ix];
    let icon = s.icons.get(Source::ALL.len() + ix).cloned().flatten().or_else(|| favicon(ui, url));
    logo(icon, setup::app_brand(ix), (name.chars().next().unwrap_or('?'), colour), size)
}

fn engine_logo(ui: Ui, ix: usize, size: f32) -> AnyElement {
    logo(ENGINES.get(ix).and_then(|e| favicon(ui, e.site())), setup::engine_brand(ix), setup::engine_mark(ix), size)
}

fn check_badge(on: bool) -> View {
    let badge = view().w(px(20.)).h(px(20.)).flex_none().rounded_full().items_center().justify_center();
    if on {
        badge.bg(Theme::accent()).child(icons::icon(icons::CHECK, 12.).text_color(Theme::on_accent()))
    } else {
        badge.border_1().border_color(Theme::faint())
    }
}

fn tile(name: &str, mark: AnyElement, on: bool, press: impl Fn() + 'static) -> AnyElement {
    tarn_nsh_shared::controls::pressable(name.to_owned(), press)
        .selected(on)
        .relative()
        .w(px(90.))
        .h(px(92.))
        .flex_col()
        .items_center()
        .justify_center()
        .gap_2()
        .rounded(px(Theme::radius_tile()))
        .bg(if on { Theme::accent_soft() } else { Theme::control() })
        .border_1()
        .border_color(if on { Theme::accent() } else { Theme::control() })
        .child(mark)
        .child(label(name.to_owned()).text_color(if on { Theme::text() } else { Theme::muted() }))
        .children(on.then(|| view().absolute().top(px(6.)).right(px(6.)).child(check_badge(true))))
        .into_element()
}

fn list() -> View {
    view().flex_col().rounded(px(Theme::radius_group())).bg(Theme::panel_row()).border_1().border_color(Theme::surface_edge())
}

/// One row of a choice list. The first and last rows round their own corners, since the list's
/// rounding does not clip them.
fn option(name: String, about: String, lead: Option<AnyElement>, on: bool, (first, last): (bool, bool), press: impl Fn() + 'static) -> AnyElement {
    let corner = px((Theme::radius_group() - 1.).max(0.));
    let words = view()
        .flex_col()
        .flex_1()
        .gap(px(2.))
        .child(label(name.clone()).font_weight(if on { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM }))
        .children((!about.is_empty()).then(|| caption(about.clone())));
    tarn_nsh_shared::controls::pressable(name, press)
        .selected(on)
        .flex_row()
        .items_center()
        .gap_3()
        .px_4()
        .py_2()
        .min_h(px(if about.is_empty() { 46. } else { 58. }))
        .when(first, |d| d.rounded_t(corner))
        .when(last, |d| d.rounded_b(corner))
        .when(!first, |d| d.border_t_1().border_color(Theme::separator()))
        .bg(if on { Theme::accent_soft() } else { rgba(0) })
        .children(lead)
        .child(words)
        .child(check_badge(on))
        .into_element()
}

fn options<T: Copy + PartialEq + 'static>(ui: Ui, list_of: Vec<(T, String, String)>, current: T, set: fn(&mut Choices, T)) -> View {
    let n = list_of.len();
    list().children(
        list_of
            .into_iter()
            .enumerate()
            .map(|(ix, (value, name, about))| option(name, about, None, value == current, (ix == 0, ix + 1 == n), move || choose(ui, |c| set(c, value)))),
    )
}

fn titled(name: &str, control: impl IntoElement) -> View {
    view().flex_col().gap_2().child(caption(name)).child(control)
}

fn dot(name: String, colour: u32, on: bool, press: impl Fn() + 'static) -> AnyElement {
    tarn_nsh_shared::controls::pressable(name, press)
        .selected(on)
        .w(px(24.))
        .h(px(24.))
        .rounded_full()
        .bg(rgb(colour))
        .border_color(if on { Theme::text() } else { Theme::hairline() })
        .when(on, |b| b.border_2())
        .when(!on, |b| b.border_1())
        .into_element()
}

/// A slider: a slim rounded track and a round knob filled with the value's own colour.
fn bar(ui: Ui, which: Bar, name: &str, value: f32, fill: View, knob: Rgba) -> View {
    let width = Rc::new(Cell::new(0f32));
    let (laid, pressed, dragged) = (width.clone(), width.clone(), width);
    let at = move |x: f32, w: f32| {
        if w > 0. {
            set_bar(ui, which, x / w);
        }
    };
    let r = element_ref();
    r.on_focus_in(move || FOCUSED_BAR.set(Some(which)));
    r.on_focus_out(move || {
        if FOCUSED_BAR.get() == Some(which) {
            FOCUSED_BAR.set(None);
        }
    });
    if FOCUSED_BAR.get() == Some(which) {
        drop(set_timeout(Duration::ZERO, move || r.focus()));
    }
    view()
        .relative()
        .h(px(24.))
        .w_full()
        .focusable(true)
        .accessible(true)
        .label(name.to_owned())
        .focus_visible(|s| s.ring(px(2.)).ring_color(Theme::accent_text()))
        .element_ref(&r)
        .on_layout(move |b: &Bounds<Points>| laid.set(b.size.width.0))
        .on_press_down(move |e: &PressEvent| at(e.position.x.0, pressed.get()))
        .on_mouse_move(move |e: &MouseEvent| {
            if e.pressed_button.is_some() {
                at(e.position.x.0, dragged.get());
            }
        })
        .on_accessibility_action(move |action: &str| match action {
            "increment" => set_bar(ui, which, value + bar_step(which)),
            "decrement" => set_bar(ui, which, value - bar_step(which)),
            _ => {}
        })
        .child(view().absolute().left_0().right_0().top(px(8.)).h(px(8.)).child(fill))
        .child(
            view()
                .absolute()
                .top(px(1.))
                .left(relative(value.clamp(0., 1.)))
                .ml(px(-11.))
                .w(px(22.))
                .h(px(22.))
                .rounded_full()
                .bg(knob)
                .border_2()
                .border_color(rgb(0xffffff))
                .shadow(Theme::elevation(1., 4.)),
        )
}

/// A track blended through `stops`; the end pieces round their outer ends themselves.
fn gradient_fill(stops: &[u32]) -> View {
    let pieces = stops.len().saturating_sub(1);
    view().w_full().h_full().flex_row().children(stops.windows(2).enumerate().map(|(ix, w)| {
        view()
            .flex_1()
            .h_full()
            .when(ix == 0, |d| d.rounded_l(px(4.)))
            .when(ix + 1 == pieces, |d| d.rounded_r(px(4.)))
            .bg_linear(deg(90.))
            .gradient_from(rgb(w[0]))
            .gradient_to(rgb(w[1]))
            .into_element()
    }))
}

fn level_fill(value: f32) -> View {
    view().w_full().h_full().rounded_full().bg(Theme::control()).child(view().h_full().w(relative(value)).rounded_full().bg(Theme::accent()))
}

fn colour_body(ui: Ui, s: &Setup) -> View {
    let tint = s.flow.choices.tint.clone();
    let count = tint.as_ref().map_or(0, |t| t.colours.len());
    let editing = s.flow.editing();
    let (hue, shade) = s.flow.hue_shade();
    let current = tint.as_ref().and_then(|t| t.colours.get(editing).copied());
    let swatches = view().flex_row().flex_wrap().gap_2().children(
        browser_core::prefs::ACCENTS
            .iter()
            .map(|(name, colour)| dot(name.to_string(), *colour, current == Some(*colour), move || run(ui, |s, t| s.flow.pick_swatch(t, *colour)))),
    );
    let hues: Vec<u32> = (0..=12).map(|i| setup::colour(i as f32 * 30., shade)).collect();
    let shades: Vec<u32> = (0..=4).map(|i| setup::colour(hue, i as f32 / 4.)).collect();
    let mut colours = view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_2()
        .child(caption(format!("Colour {} of {count}", editing + 1)))
        .children((0..count).map(|ix| {
            let colour = tint.as_ref().and_then(|t| t.colours.get(ix).copied()).unwrap_or(0);
            dot(format!("Edit colour {}", ix + 1), colour, ix == editing, move || ui.setup.update(|s| s.iter_mut().for_each(|s| s.flow.edit_colour(ix))))
        }))
        .child(view().flex_1());
    if count == 1 {
        colours = colours.child(pill("Add Colour", move || run(ui, |s, t| s.flow.add_colour(t))));
    }
    if count == 2 {
        colours = colours.child(pill("Remove", move || run(ui, |s, t| s.flow.remove_colour(t))));
    }
    let intensity = tint.as_ref().map_or(60, |t| t.intensity);
    let angle = tint.as_ref().map_or(135, |t| t.angle);
    let light = tint.as_ref().is_some_and(|t| t.light);
    let base = tint.as_ref().and_then(|t| t.colours.first().copied()).unwrap_or(0x8c8c8c);
    let picked = rgb(setup::colour(hue, shade));
    let set_tint = move |f: Box<dyn FnOnce(&mut Tint)>| choose(ui, |c| f(c.tint.get_or_insert_with(Tint::default)));
    let directions = segmented(ANGLES.map(|(a, n)| (a, n.to_owned())).to_vec(), angle, move |a| set_tint(Box::new(move |t| t.angle = a)));
    let scheme = segmented(vec![(false, "Dark".to_owned()), (true, "Light".to_owned())], light, move |l| set_tint(Box::new(move |t| t.light = l)));
    view().flex_col().gap_4().child(swatches).child(
        tarn_nsh_shared::controls::group()
            .p_4()
            .gap_4()
            .children((count > 0).then_some(colours))
            .child(titled("Colour", bar(ui, Bar::Hue, "Colour", s.flow.bar(Bar::Hue), gradient_fill(&hues), picked)))
            .child(titled("Shade", bar(ui, Bar::Shade, "Shade", s.flow.bar(Bar::Shade), gradient_fill(&shades), picked)))
            .child(titled(
                &format!("Intensity · {intensity} %"),
                bar(ui, Bar::Intensity, "Intensity", s.flow.bar(Bar::Intensity), gradient_fill(&[0x3a3a3c, base]), rgb(base)),
            ))
            .child(view().flex_row().flex_wrap().gap_6().child(titled("Direction", directions)).child(titled("Appearance", scheme))),
    )
}

fn privacy_shown(group: privacy::Group) -> Vec<(usize, &'static privacy::Choice)> {
    privacy::choices(Client::Desktop, group).collect()
}

fn body(ui: Ui, s: &Setup) -> View {
    let c = &s.flow.choices;
    match s.flow.step() {
        Step::Welcome => options(ui, Pace::ALL.map(|p| (p, p.label().into(), p.note().into())).to_vec(), c.pace, |c, v| c.pace = v),
        Step::Address => options(
            ui,
            vec![
                (true, "In the sidebar".into(), "Above your tabs, out of the page's way".into()),
                (false, "Above the page".into(), "A toolbar across the top of the page".into()),
            ],
            c.address_in_sidebar,
            |c, v| c.address_in_sidebar = v,
        ),
        Step::NewTab => options(
            ui,
            vec![
                (false, "Straight to typing".into(), "The command bar opens, ready for a search or an address".into()),
                (true, "The start page".into(), "Your pinned apps and recent pages first".into()),
            ],
            c.start_page,
            |c, v| c.start_page = v,
        ),
        Step::Archive => options(
            ui,
            (0..browser_core::closed::ARCHIVE_AFTER.len()).map(|ix| (ix, setup::archive_label(ix).into(), String::new())).collect(),
            c.archive,
            |c, v| c.archive = v,
        ),
        Step::Habits => {
            let shown: Vec<_> = setup::habits(Client::Desktop).collect();
            let n = shown.len();
            list().children(shown.into_iter().enumerate().map(|(row, (ix, habit))| {
                option(habit.title.into(), habit.note.into(), None, c.habits[ix], (row == 0, row + 1 == n), move || {
                    choose(ui, |c| c.habits[ix] = !c.habits[ix])
                })
            }))
        }
        Step::Privacy => view().flex_col().gap_5().children(privacy::Group::ALL.into_iter().filter_map(|group| {
            let shown = privacy_shown(group);
            let n = shown.len();
            (n > 0).then(|| {
                titled(
                    group.title(),
                    list().children(shown.into_iter().enumerate().map(|(row, (ix, choice))| {
                        option(choice.name.into(), choice.note.into(), None, c.privacy[ix], (row == 0, row + 1 == n), move || {
                            choose(ui, |c| c.privacy[ix] = !c.privacy[ix])
                        })
                    })),
                )
            })
        })),
        Step::Source => {
            let installed = |source: Source| source != Source::Fresh && s.icons.get(source as usize).is_some_and(Option::is_some);
            let mut order = Source::ALL;
            order.sort_by_key(|source| (!installed(*source), *source == Source::Fresh));
            let tiles =
                order.map(|source| tile(source.label(), source_logo(s, source, 36.), c.source == Some(source), move || choose(ui, |c| c.pick_source(source))));
            view()
                .flex_col()
                .gap_4()
                .child(view().flex_row().flex_wrap().gap_2().children(tiles))
                .children(c.source.map(|src| small(src.style()).text_color(Theme::accent_text())))
        }
        Step::Import => view()
            .flex_col()
            .gap_3()
            .child(note(format!("Tarn found {} on this computer. You choose what comes over.", c.source.map_or("", Source::label))))
            .child(super::import::body(ui)),
        Step::Tabs => options(
            ui,
            vec![
                (TabPlacement::Side, "In the sidebar".into(), "Tabs run down the side, like Arc".into()),
                (TabPlacement::Top, "Across the top".into(), "Tabs run along the top, like Chrome".into()),
            ],
            c.tabs,
            |c, v| c.tabs = v,
        ),
        Step::Colour => colour_body(ui, s),
        Step::Design => {
            options(ui, vec![(true, "Glass".into(), "Rounder, softer panels".into()), (false, "Classic".into(), "Flat and quiet".into())], c.glass, |c, v| {
                c.glass = v
            })
        }
        Step::CtrlTab => options(ui, CtrlTab::ALL.map(|m| (m, m.label().into(), m.note().into())).to_vec(), c.ctrl_tab, |c, v| c.ctrl_tab = v),
        Step::Frame => {
            let list = options(ui, Preset::ALL.map(|p| (p, p.label().into(), p.note().into())).to_vec(), Preset::of(c.margin), |c, p| c.margin = p.margin());
            let value = s.flow.bar(Bar::Thickness);
            let thickness = (c.margin > 0)
                .then(|| titled(&format!("Thickness · {} pt", c.margin), bar(ui, Bar::Thickness, "Thickness", value, level_fill(value), Theme::accent())));
            view().flex_col().gap_5().child(list).children(thickness)
        }
        Step::Search => list().children(ENGINES.iter().enumerate().map(|(ix, e)| {
            option(e.name.to_owned(), String::new(), Some(engine_logo(ui, ix, 22.)), ix == c.engine, (ix == 0, ix + 1 == ENGINES.len()), move || {
                choose(ui, |c| c.engine = ix)
            })
        })),
        Step::Shield => {
            options(ui, ShieldLevel::ALL.map(|l| (l, setup::shield_label(l).into(), setup::shield_note(l).into())).to_vec(), c.shield, |c, v| c.shield = v)
        }
        Step::Apps => view().flex_row().flex_wrap().gap_2().children(
            APPS.iter()
                .enumerate()
                .map(|(ix, (name, _, _))| tile(name, app_logo(ui, s, ix, 36.), c.apps.contains(&ix), move || choose(ui, |c| c.toggle_app(ix)))),
        ),
        Step::Ready => list().children(c.summary(&s.flow.steps, |p| p.offered(s.flow.client)).into_iter().enumerate().map(|(ix, line)| {
            let (what, value) = line.split_once(": ").unwrap_or((line.as_str(), ""));
            view()
                .flex_row()
                .items_center()
                .gap_3()
                .px_4()
                .h(px(40.))
                .when(ix > 0, |d| d.border_t_1().border_color(Theme::separator()))
                .child(icons::icon(icons::CHECK, 14.).text_color(Theme::accent_text()))
                .child(label(what.to_owned()).flex_1().text_color(Theme::muted()))
                .child(label(value.to_owned()).text_color(Theme::text()))
                .into_element()
        })),
    }
}

fn dots() -> View {
    view()
        .flex_row()
        .flex_none()
        .gap_1()
        .children([0xff5f57u32, 0xfebc2e, 0x28c840].map(|c| view().w(px(7.)).h(px(7.)).rounded_full().bg(rgb(c)).into_element()))
}

fn pill_label(content: impl Into<String>) -> View {
    view().px_3().py_1().rounded_full().bg(Theme::control()).child(small(content.into()).font_weight(FontWeight::MEDIUM).text_color(Theme::text()))
}

fn sample_tab(ui: Ui, s: &Setup, ix: usize, active: bool) -> View {
    let (name, app) = SAMPLE_TABS[ix];
    view()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .px(px(6.))
        .h(px(20.))
        .rounded(px(5.))
        .when(active, |d| d.bg(Theme::selected()))
        .child(app_logo(ui, s, app, 12.))
        .child(tiny(name).text_color(if active { Theme::text() } else { Theme::muted() }))
}

fn bar_of(colour: u32, width: f32) -> View {
    view().h(px(4.)).w(relative(width)).rounded_full().bg(rgb(colour))
}

/// The page of sample tab `tab` in its site's own colours: an inbox, a document, an issue list.
fn site(ui: Ui, s: &Setup, tab: usize) -> View {
    let (name, app) = SAMPLE_TABS[tab];
    let head = |bg: u32, fg: u32| {
        view()
            .flex_row()
            .items_center()
            .gap_2()
            .px_3()
            .h(px(26.))
            .bg(rgb(bg))
            .child(app_logo(ui, s, app, 14.))
            .child(tiny(name).font_weight(FontWeight::SEMIBOLD).text_color(rgb(fg)))
    };
    let row = |border: u32, height: f32| view().flex_row().items_center().gap_2().px_3().h(px(height)).border_b_1().border_color(rgb(border));
    match tab {
        0 => {
            let mails = [
                ("Mia Chen", 0x1a73e8, true),
                ("Flights", 0x188038, true),
                ("Jonas", 0xe37400, false),
                ("Team lunch", 0x9334e6, false),
                ("Receipts", 0x5f6368, false),
            ];
            view().flex_col().flex_1().bg(rgb(0xffffff)).child(head(0xf6f8fc, 0x202124)).children(mails.map(|(from, colour, unread)| {
                row(0xf1f3f4, 26.)
                    .child(view().w(px(14.)).h(px(14.)).rounded_full().bg(rgb(colour)))
                    .child(
                        text(from)
                            .w(px(64.))
                            .text_size(px(9.))
                            .font_weight(if unread { FontWeight::BOLD } else { FontWeight::NORMAL })
                            .text_color(rgb(0x202124)),
                    )
                    .child(view().flex_1().child(bar_of(if unread { 0x5f6368 } else { 0xdadce0 }, 0.8)))
                    .into_element()
            }))
        }
        2 => {
            let issues = [(0xf2c94c, 0.7), (0x5e6ad2, 0.55), (0x5e6ad2, 0.8), (0x4cb782, 0.6), (0x95a2b3, 0.5)];
            view().flex_col().flex_1().bg(rgb(0x191a23)).child(head(0x1f2028, 0xe6e6eb)).children(issues.into_iter().enumerate().map(
                |(ix, (status, width))| {
                    row(0x262733, 24.)
                        .child(text(format!("TRN-{}", 12 + ix)).text_size(px(8.)).text_color(rgb(0x858699)))
                        .child(view().w(px(9.)).h(px(9.)).rounded_full().border_2().border_color(rgb(status)))
                        .child(view().flex_1().child(bar_of(0x3c3d4a, width)))
                        .into_element()
                },
            ))
        }
        _ => view().flex_col().flex_1().bg(rgb(0xf1f3f4)).child(head(0xffffff, 0x202124)).child(
            view().flex_row().flex_1().justify_center().pt_3().child(
                view()
                    .flex_col()
                    .gap_2()
                    .w(relative(0.78))
                    .h_full()
                    .p_4()
                    .bg(rgb(0xffffff))
                    .shadow(Theme::elevation(1., 4.))
                    .child(text(SAMPLE_TABS[1].0).text_size(px(14.)).font_weight(FontWeight::BOLD).text_color(rgb(0x202124)))
                    .child(text("Saturday · Lake Tarn").text_size(px(9.)).text_color(rgb(0x5f6368)))
                    .child(bar_of(0xdadce0, 0.95))
                    .child(bar_of(0xdadce0, 0.85))
                    .child(bar_of(0xdadce0, 0.9))
                    .child(bar_of(0xdadce0, 0.6)),
            ),
        ),
    }
}

/// Pinned apps the preview shows: the picked ones, else a few Tarn suggests.
fn shown_pins(c: &setup::Choices) -> Vec<usize> {
    let picked: Vec<usize> = c.apps.iter().copied().filter(|ix| *ix < APPS.len()).collect();
    if picked.is_empty() { vec![0, 1, 5] } else { picked }
}

fn tool(glyph: &str) -> AnyElement {
    icons::icon(glyph, 11.).text_color(Theme::muted()).into_element()
}

/// Tarn's window at a small scale, drawn from the setup's choices and the live theme: the same
/// toolbar, address field, raised pinned tiles, tab rows and space bar as the real one.
fn mini_window(ui: Ui, s: &Setup, active: usize, overlay: Option<View>) -> View {
    let c = &s.flow.choices;
    let margin = f32::from(c.margin) * 0.8;
    let radius = browser_core::frame::page_radius(c.margin, Theme::radius_group()) * 0.7;
    let page = view()
        .flex_row()
        .flex_1()
        .rounded(px(radius))
        .overflow_hidden()
        .border_1()
        .border_color(if margin > 0. { Theme::hairline() } else { rgba(0) })
        .child(site(ui, s, active));
    let pins = shown_pins(c);
    let field = view()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .h(px(22.))
        .px_2()
        .rounded_full()
        .bg(Theme::control())
        .border_1()
        .border_color(Theme::hairline())
        .child(icons::icon(icons::SHIELD, 10.).text_color(Theme::accent_text()))
        .child(tiny(["mail.google.com", "docs.google.com", "linear.app"][active]).text_color(Theme::muted()));
    let pin = |ix: usize, width: f32, height: f32| {
        view()
            .w(px(width))
            .h(px(height))
            .rounded(px(Theme::radius_tile() * 0.6))
            .bg(Theme::raised())
            .border_1()
            .border_color(Theme::hairline())
            .items_center()
            .justify_center()
            .child(app_logo(ui, s, ix, 14.))
            .into_element()
    };
    let body = if c.tabs == TabPlacement::Top {
        let strip = view()
            .flex_row()
            .flex_1()
            .gap_1()
            .children(pins.iter().take(4).map(|ix| pin(*ix, 28., 22.)))
            .children((0..SAMPLE_TABS.len()).map(|ix| sample_tab(ui, s, ix, ix == active).w(px(92.)).into_element()));
        view()
            .flex_col()
            .flex_1()
            .gap(px(6.))
            .child(view().flex_row().items_center().gap_2().px_2().child(dots()).child(strip))
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .child(tool(icons::BACK))
                    .child(tool(icons::FORWARD))
                    .child(tool(icons::RELOAD))
                    .child(field.flex_1()),
            )
            .child(view().flex_row().flex_1().p(px(margin)).pt(px(0.)).child(page))
    } else {
        let nav = |row: View| row.child(tool(icons::BACK)).child(tool(icons::FORWARD)).child(tool(icons::RELOAD));
        let toolbar = view().flex_row().items_center().gap_2().child(dots()).child(tool(icons::SIDEBAR)).child(view().flex_1());
        let (toolbar, field, above) = if c.address_in_sidebar {
            (nav(toolbar), Some(field), None)
        } else {
            (toolbar, None, Some(nav(view().flex_row().items_center().gap_2().px_2().pb(px(6.))).child(field.flex_1())))
        };
        let new_tab =
            view().flex_row().items_center().gap(px(6.)).px(px(6.)).h(px(20.)).child(tool(icons::PLUS)).child(tiny("New tab").text_color(Theme::muted()));
        let avatar = view()
            .w(px(14.))
            .h(px(14.))
            .rounded_full()
            .bg(Theme::control())
            .items_center()
            .justify_center()
            .child(text("P").text_size(px(8.)).text_color(Theme::text()));
        let space_bar = view()
            .flex_row()
            .items_center()
            .px_1()
            .child(tool(icons::CIRCLE_ARROW_DOWN))
            .child(view().flex_row().flex_1().justify_center().child(tiny("Home").font_weight(FontWeight::SEMIBOLD)))
            .child(avatar);
        let sidebar = view()
            .flex_col()
            .w(px(140.))
            .flex_none()
            .gap(px(6.))
            .p_2()
            .child(toolbar)
            .children(field)
            .child(view().flex_row().flex_wrap().gap_1().pt_1().children(pins.iter().take(6).map(|ix| pin(*ix, 38., 26.))))
            .child(new_tab)
            .children((0..SAMPLE_TABS.len()).map(|ix| sample_tab(ui, s, ix, ix == active).into_element()))
            .child(view().flex_1())
            .child(space_bar);
        let content = view().flex_row().flex_1().p(px(margin)).pl(px(margin.min(4.))).child(page);
        view().flex_row().flex_1().child(sidebar).child(view().flex_col().flex_1().children(above).child(content))
    };
    view()
        .flex_col()
        .relative()
        .w(px(470.))
        .h(px(320.))
        .pt_2()
        .rounded(px(Theme::radius_card()))
        .overflow_hidden()
        .paint(Theme::backdrop())
        .border_1()
        .border_color(Theme::surface_edge())
        .shadow(Theme::elevation(8., 24.))
        .child(body)
        .children(overlay)
}

/// The recent-tabs switcher as Tarn shows it: a still of each tab with its icon, the chosen one
/// ringed, over a dimmed window.
fn switcher_overlay(ui: Ui, s: &Setup) -> View {
    let card = |ix: usize| {
        let (name, app) = SAMPLE_TABS[ix];
        let selected = ix == 1;
        let still = view()
            .relative()
            .flex_row()
            .w(px(112.))
            .h(px(72.))
            .rounded(px(8.))
            .overflow_hidden()
            .border_1()
            .border_color(alpha(Theme::text(), 0.12))
            .child(site(ui, s, ix))
            .child(view().absolute().left(px(5.)).bottom(px(5.)).p(px(2.)).rounded(px(5.)).bg(Theme::surface()).child(app_logo(ui, s, app, 14.)));
        view()
            .flex_col()
            .items_center()
            .gap_1()
            .opacity(if selected { 1. } else { 0.8 })
            .child(view().p(px(3.)).rounded(px(11.)).border_2().border_color(if selected { Theme::accent() } else { rgba(0) }).child(still))
            .child(tiny(name).font_weight(if selected { FontWeight::SEMIBOLD } else { FontWeight::NORMAL }))
            .into_element()
    };
    view().absolute().inset_0().bg(rgba(0x0000_0059)).items_center().justify_center().child(
        view()
            .flex_row()
            .gap_2()
            .p_3()
            .rounded(px(Theme::radius_panel()))
            .bg(alpha(Theme::panel(), 0.92))
            .border_1()
            .border_color(Theme::surface_edge())
            .shadow(Theme::elevation(12., 32.))
            .children((0..SAMPLE_TABS.len()).map(card)),
    )
}

/// The command bar a new tab opens, over a dimmed window.
fn command_overlay() -> View {
    let bar = view()
        .flex_row()
        .items_center()
        .gap_2()
        .w(px(300.))
        .h(px(36.))
        .px_3()
        .rounded(px(Theme::radius_group()))
        .bg(Theme::panel())
        .border_1()
        .border_color(Theme::surface_edge())
        .shadow(Theme::elevation(12., 32.))
        .child(icons::icon(icons::SEARCH, 12.).text_color(Theme::faint()))
        .child(tiny("Search or enter an address").text_color(Theme::muted()));
    view().absolute().inset_0().bg(rgba(0x0000_0040)).items_center().pt(px(70.)).child(bar)
}

/// The start page a new tab opens: pinned apps over recent pages.
fn start_overlay(ui: Ui, s: &Setup) -> View {
    let tiles = shown_pins(&s.flow.choices).into_iter().take(4).map(|ix| chip(app_logo(ui, s, ix, 18.), 34.).into_element());
    let recent = (0..SAMPLE_TABS.len()).map(|ix| sample_tab(ui, s, ix, false).into_element());
    let card = view()
        .flex_col()
        .items_center()
        .gap_3()
        .p_4()
        .rounded(px(Theme::radius_panel()))
        .bg(alpha(Theme::panel(), 0.94))
        .border_1()
        .border_color(Theme::surface_edge())
        .shadow(Theme::elevation(12., 32.))
        .child(view().flex_row().gap_2().children(tiles))
        .child(view().flex_col().w(px(160.)).children(recent));
    view().absolute().inset_0().bg(rgba(0x0000_0040)).items_center().justify_center().child(card)
}

fn keycap(content: &str) -> View {
    view()
        .px_2()
        .py(px(2.))
        .rounded(px(6.))
        .bg(Theme::panel())
        .border_1()
        .border_color(Theme::surface_edge())
        .shadow(Theme::elevation(1., 4.))
        .child(small(content.to_owned()).font_weight(FontWeight::SEMIBOLD).text_color(Theme::text()))
}

/// Plays `spec` over and over while the element shows; Reduce Motion keeps it still.
fn looping(element: View, spec: impl Fn() -> MotionSpec + 'static) -> View {
    let m = motion();
    effect(move || {
        if animates(reduced(), lifecycle()) {
            drop(untracked(|| m.play(spec())));
        } else {
            m.stop();
        }
    });
    element.bind_motion(&m)
}

fn cycle(delay: f32) -> KeyframeTiming {
    KeyframeTiming::new(LOOP).easing(Easing::Linear).delay(delay).infinite()
}

/// A soft light behind the preview's subject: rings of the accent, faintest outside.
fn glow(size: f32) -> View {
    let ring = |scale: f32, a: f32| view().w(px(size * scale)).h(px(size * scale)).rounded_full().bg(alpha(Theme::accent(), a)).items_center().justify_center();
    view()
        .absolute()
        .top(relative(0.5))
        .left(relative(0.5))
        .mt(px(-size / 2.))
        .ml(px(-size / 2.))
        .child(ring(1., 0.04).child(ring(0.72, 0.05).child(ring(0.46, 0.07))))
}

fn stage(subject: impl IntoElement, glow_size: f32) -> View {
    view().relative().flex_col().items_center().child(glow(glow_size)).child(subject)
}

/// Where you come from, a trail of light, and Tarn.
fn from_to(s: &Setup, source: Option<Source>) -> View {
    let trail = view().flex_row().items_center().children((0..9u8).map(|ix| {
        let dot = view().w(px(6.)).h(px(6.)).rounded_full().bg(Theme::accent_text()).opacity(0.5);
        let dot = looping(dot, move || {
            MotionSpec::new(cycle(f32::from(ix) * LOOP / 12.))
                .values(MotionChannel::Opacity, [1., 0.3, 0.3, 0.3, 1.])
                .values(MotionChannel::Scale, [1.4, 0.85, 0.85, 0.85, 1.4])
        });
        view().w(px(14.)).h(px(14.)).items_center().justify_center().child(dot).into_element()
    }));
    let from = source.map(|source| {
        let logo = view().rounded(px(22.)).shadow(Theme::elevation(8., 24.)).child(source_logo(s, source, 88.));
        view().flex_row().items_center().gap_3().child(popping(logo)).child(trail)
    });
    let tarn = view().rounded(px(24.)).shadow(Theme::elevation(8., 24.)).child(icons::mark(96.));
    let tarn = looping(tarn, || MotionSpec::new(cycle(0.).easing(Easing::EaseInOut)).values(MotionChannel::TranslateY, [0., -3., 0., 3., 0.]));
    view().flex_row().items_center().gap_3().children(from).child(tarn)
}

/// `f` at evenly spaced moments of one run, as keyframes.
fn sampled(f: impl Fn(f32) -> f32) -> Vec<f32> {
    (0..=64).map(|i| f(i as f32 / 64.)).collect()
}

/// A logo on a raised glass tile, so logos of every shape sit alike.
fn chip(logo: AnyElement, size: f32) -> View {
    view()
        .w(px(size))
        .h(px(size))
        .rounded(px(size * 0.3))
        .bg(Theme::panel())
        .border_1()
        .border_color(Theme::surface_edge())
        .shadow(Theme::elevation(6., 18.))
        .items_center()
        .justify_center()
        .child(logo)
}

/// One slow turn every `seconds`, clockwise or back; Reduce Motion keeps it still.
fn turning(element: View, seconds: f32, clockwise: bool) -> View {
    let end = if clockwise { 360. } else { -360. };
    looping(element, move || MotionSpec::new(KeyframeTiming::new(seconds * 1000.).easing(Easing::Linear).infinite()).values(MotionChannel::Rotate, [0., end]))
}

/// Tarn's lake at the centre and the browsers and sites you use on two rings around it, turning
/// slowly in opposite directions.
fn constellation(ui: Ui, s: &Setup) -> View {
    const SIZE: f32 = 400.;
    const C: f32 = SIZE / 2.;
    let disc = |size: f32| view().absolute().left(px(C - size / 2.)).top(px(C - size / 2.)).w(px(size)).h(px(size)).rounded_full();
    let ring = |radius: f32| disc(radius * 2.).border_1().border_color(alpha(Theme::text(), 0.07));
    let orbit = |tiles: Vec<(View, f32)>, radius: f32, start: f32, step: f32, seconds: f32, clockwise: bool| {
        let placed = tiles.into_iter().enumerate().map(|(ix, (tile, size))| {
            let angle = (start + ix as f32 * step).to_radians();
            let upright = turning(tile, seconds, !clockwise);
            view().absolute().left(px(C + angle.cos() * radius - size / 2.)).top(px(C + angle.sin() * radius - size / 2.)).child(upright).into_element()
        });
        turning(view().absolute().inset_0().children(placed), seconds, clockwise)
    };
    let browsers: Vec<(View, f32)> =
        Source::ALL.into_iter().filter(|s| *s != Source::Fresh).map(|source| (chip(source_logo(s, source, 34.), 54.), 54.)).collect();
    let step = 360. / browsers.len() as f32;
    let sites: Vec<(View, f32)> = [0usize, 7, 5, 10, 11, 3].into_iter().map(|app| (chip(app_logo(ui, s, app, 20.), 36.), 36.)).collect();
    let centre = view().absolute().left(px(C - 48.)).top(px(C - 48.)).rounded(px(24.)).shadow(Theme::elevation(8., 24.)).child(icons::mark(96.));
    let centre = looping(centre, || MotionSpec::new(cycle(0.).easing(Easing::EaseInOut)).values(MotionChannel::TranslateY, [0., -3., 0., 3., 0.]));
    view()
        .relative()
        .w(px(SIZE))
        .h(px(SIZE))
        .child(disc(220.).bg(alpha(rgb(LAKE), 0.05)))
        .child(disc(150.).bg(alpha(rgb(LAKE), 0.07)))
        .child(ring(168.))
        .child(ring(104.))
        .child(orbit(sites, 104., -60., 60., 90., false))
        .child(orbit(browsers, 168., -90., step, 120., true))
        .child(centre)
}

fn once(element: View, channels: Vec<(MotionChannel, Vec<f32>)>) -> View {
    let spec =
        channels.into_iter().fold(MotionSpec::new(KeyframeTiming::new(INTRO).easing(Easing::Linear)), |spec, (channel, values)| spec.values(channel, values));
    element.bind_motion(&motion().entering(spec))
}

fn end_intro(ui: Ui) {
    ui.setup.update(|s| s.iter_mut().for_each(|s| s.intro = false));
}

/// The first-launch intro over the card, as `browser_core::onboarding::intro` choreographs it.
/// A click, Return or Esc ends it early.
fn intro(ui: Ui) -> View {
    const W: f32 = 640.;
    const H: f32 = 470.;
    const HORIZON: f32 = 228.;
    const C: f32 = W / 2.;
    let white = |a: f32| alpha(rgb(0xffffff), a);
    let posed = |layer: Layer, size: MotionChannel, element: View| {
        once(
            element,
            vec![
                (MotionChannel::Opacity, sampled(move |t| intro::pose(layer, t).opacity)),
                (MotionChannel::TranslateY, sampled(move |t| intro::pose(layer, t).rise)),
                (size, sampled(move |t| intro::pose(layer, t).scale)),
            ],
        )
    };
    let stars = (0..intro::STARS).map(|ix| {
        let (x, y, size, bright) = intro::star(ix);
        view().absolute().left(px(x * W)).top(px(y * (HORIZON - 20.))).w(px(size)).h(px(size)).rounded_full().bg(white(bright))
    });
    let stars = posed(Layer::Stars, MotionChannel::Scale, view().absolute().inset_0().children(stars));
    let half = |from: f32, to: f32| view().flex_1().h_full().bg_linear(deg(90.)).gradient_from(alpha(rgb(LAKE), from)).gradient_to(alpha(rgb(LAKE), to));
    let beam = |height: f32, a: f32| view().absolute().left(px(0.)).w(px(W * 1.1)).h(px(height)).flex_row().child(half(0., a)).child(half(a, 0.));
    let horizon = posed(
        Layer::Horizon,
        MotionChannel::ScaleX,
        view().absolute().left(px(-W * 0.05)).top(px(HORIZON - 13.)).w(px(W * 1.1)).h(px(26.)).justify_center().child(beam(26., 0.08)).child(beam(2., 1.)),
    );
    let disc = |size: f32| view().absolute().left(px(C - size / 2.)).top(px(-size / 2.)).w(px(size)).h(px(size)).rounded_full();
    let glow = (1..=12usize).map(|ix| posed(Layer::Glow, MotionChannel::Scale, disc(44. * ix as f32).bg(alpha(rgb(LAKE), 0.035))));
    let ripples = (0..intro::RIPPLES).map(|ix| posed(Layer::Ripple(ix), MotionChannel::Scale, disc(620.).border_1().border_color(rgb(LAKE))));
    let water = view().absolute().left(px(0.)).top(px(HORIZON + 1.)).w(px(W)).h(px(330.)).overflow_hidden().children(glow).children(ripples);
    let mark = posed(
        Layer::Mark,
        MotionChannel::Scale,
        view().absolute().left(px(C - 60.)).top(px(HORIZON - 150.)).rounded(px(28.)).shadow(Theme::elevation(8., 24.)).child(icons::mark(120.)),
    );
    let letters = intro::NAME.chars().enumerate().map(|(ix, letter)| {
        posed(
            Layer::Letter(ix),
            MotionChannel::Scale,
            view().child(text(letter.to_string()).text_size(px(58.)).font_weight(FontWeight::SEMIBOLD).text_color(white(1.))),
        )
    });
    let name = view().absolute().left(px(0.)).w(px(W)).top(px(HORIZON + 44.)).flex_row().justify_center().gap(px(3.)).children(letters);
    let promises = intro::PROMISES.iter().enumerate().map(|(ix, promise)| {
        let chip = view()
            .flex_row()
            .items_center()
            .gap(px(6.))
            .px(px(12.))
            .py(px(4.))
            .rounded_full()
            .bg(white(0.06))
            .border_1()
            .border_color(white(0.1))
            .child(icons::icon(icons::CHECK, 12.).text_color(rgb(LAKE)))
            .child(text(promise.to_string()).text_size(px(12.)).text_color(white(0.75)));
        posed(Layer::Promise(ix), MotionChannel::Scale, chip)
    });
    let words = view()
        .absolute()
        .left(px(0.))
        .w(px(W))
        .top(px(HORIZON + 126.))
        .items_center()
        .gap_4()
        .child(posed(Layer::Tagline, MotionChannel::Scale, view().child(text(intro::TAGLINE).text_size(px(17.)).text_color(white(0.82)))))
        .child(view().flex_row().gap_2().children(promises));
    let scene = view().relative().w(px(W)).h(px(H)).child(stars).child(water).child(horizon).child(mark).child(name).child(words);
    let hint = posed(
        Layer::Hint,
        MotionChannel::Scale,
        view()
            .absolute()
            .left(px(0.))
            .right(px(0.))
            .bottom(px(24.))
            .items_center()
            .child(text("Click or press Enter to skip").text_size(px(12.)).text_color(white(0.6))),
    );
    let veil = view()
        .absolute()
        .inset_0()
        .bg_linear(deg(180.))
        .gradient_from(rgb(NIGHT))
        .gradient_to(rgb(DUSK))
        .items_center()
        .justify_center()
        .on_press(move || end_intro(ui))
        .child(scene)
        .child(hint);
    once(veil, vec![(MotionChannel::Opacity, sampled(|t| intro::pose(Layer::Veil, t).opacity))])
}

/// Rings that keep spreading out from the shield, as if it pushed trackers away.
fn shield_rings() -> View {
    let core = view()
        .w(px(116.))
        .h(px(116.))
        .rounded_full()
        .bg(Theme::accent_soft())
        .border_1()
        .border_color(alpha(Theme::accent(), 0.6))
        .shadow(Theme::elevation(8., 24.))
        .items_center()
        .justify_center()
        .child(icons::icon(icons::SHIELD, 56.).text_color(Theme::accent_text()));
    let rings = (0..3u8).map(|ix| {
        let ring = view().absolute().inset_0().rounded_full().border_1().border_color(Theme::accent_text()).opacity(0.);
        looping(ring, move || {
            MotionSpec::new(cycle(f32::from(ix) * LOOP / 3.)).values(MotionChannel::Scale, [1., 2.7]).values(MotionChannel::Opacity, [0.45, 0.])
        })
        .into_element()
    });
    view().relative().w(px(116.)).h(px(116.)).children(rings).child(core)
}

fn check_row(what: &str, on: bool) -> AnyElement {
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .child(if on { icons::icon(icons::CHECK, 14.).text_color(Theme::accent_text()).into_element() } else { small("–").w(px(14.)).into_element() })
        .child(small(what.to_owned()).text_color(if on { Theme::text() } else { Theme::faint() }))
        .into_element()
}

fn preview(ui: Ui, s: &Setup) -> View {
    let c = &s.flow.choices;
    let centre = view().flex_col().items_center().gap_4();
    match s.flow.step() {
        Step::Welcome => {
            let words = view()
                .flex_col()
                .items_center()
                .gap_3()
                .child(heading("Welcome to Tarn", 30.).font_weight(FontWeight::SEMIBOLD))
                .child(pill_label(c.pace.label()));
            stage(centre.gap_8().child(constellation(ui, s)).child(words), 520.)
        }
        Step::NewTab => {
            let overlay = if c.start_page { start_overlay(ui, s) } else { command_overlay() };
            centre.child(mini_window(ui, s, 1, Some(overlay))).child(pill_label(if c.start_page { "New tab · start page" } else { "New tab · command bar" }))
        }
        Step::Archive => {
            let kept = c.archive == 0;
            let note = if kept {
                "Tabs stay until you close them".to_owned()
            } else {
                format!("Unused for {} · moved to Archived Tabs", setup::archive_label(c.archive))
            };
            let row = |ix: usize| sample_tab(ui, s, ix, ix == 0).opacity(if kept || ix == 0 { 1. } else { 0.45 }).into_element();
            let archived = view()
                .flex_row()
                .items_center()
                .gap_2()
                .px(px(6.))
                .py_1()
                .border_t_1()
                .border_color(Theme::separator())
                .child(icons::icon(icons::CIRCLE_ARROW_DOWN, 12.).text_color(Theme::accent_text()))
                .child(small("Archived Tabs").text_color(Theme::text()));
            let card = tarn_nsh_shared::controls::group()
                .w(px(260.))
                .p_3()
                .gap_1()
                .child(row(0))
                .children((!kept).then_some(archived))
                .children((1..SAMPLE_TABS.len()).map(row));
            stage(centre.gap_6().child(card).child(pill_label(note)), 420.)
        }
        Step::Habits => centre.gap_6().child(mini_window(ui, s, 1, None)).child(
            tarn_nsh_shared::controls::group()
                .w(px(380.))
                .p_3()
                .gap_2()
                .children(setup::habits(Client::Desktop).map(|(ix, habit)| check_row(habit.title, c.habits[ix]))),
        ),
        Step::Privacy => stage(
            centre.child(
                tarn_nsh_shared::controls::group()
                    .w(px(380.))
                    .p_3()
                    .gap_2()
                    .children(privacy::Group::ALL.into_iter().flat_map(privacy_shown).map(|(ix, choice)| check_row(choice.name, c.privacy[ix]))),
            ),
            460.,
        ),
        Step::Source => {
            let name = Source::heading(c.source);
            let words = view()
                .flex_col()
                .items_center()
                .gap_3()
                .child(heading(&name, 30.).font_weight(FontWeight::SEMIBOLD))
                .child(pill_label(c.source.map_or_else(|| "Private by default".to_owned(), Source::style)));
            let subject = if Source::browser(c.source).is_some() { from_to(s, c.source) } else { constellation(ui, s) };
            stage(centre.gap_8().child(subject).child(words), 520.)
        }
        Step::Import => stage(
            centre
                .gap_6()
                .child(from_to(s, c.source))
                .child(view().flex_col().gap_2().children(["Bookmarks", "History", "Sign-ins"].map(|k| check_row(k, true))))
                .child(caption("Read from this device only")),
            460.,
        ),
        Step::CtrlTab => {
            let (overlay, active) = match c.ctrl_tab {
                CtrlTab::Recent => (switcher_overlay(ui, s), 0),
                CtrlTab::Step => (
                    view()
                        .absolute()
                        .bottom(px(12.))
                        .right(px(12.))
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(keycap(setup::CTRL_TAB))
                        .child(caption("next tab")),
                    1,
                ),
            };
            centre.child(mini_window(ui, s, active, Some(overlay))).child(pill_label(format!("{} · {}", setup::CTRL_TAB, c.ctrl_tab.label())))
        }
        Step::Search => {
            let engine = ENGINES.get(c.engine).unwrap_or(&ENGINES[0]).name;
            let field = view()
                .flex_row()
                .items_center()
                .gap_3()
                .w(px(420.))
                .h(px(52.))
                .px_4()
                .rounded_full()
                .bg(Theme::panel_row())
                .border_1()
                .border_color(Theme::surface_edge())
                .shadow(Theme::elevation(8., 24.))
                .child(engine_logo(ui, c.engine, 22.))
                .child(label(format!("Search with {engine}")).flex_1().text_color(Theme::muted()))
                .child(icons::icon(icons::SEARCH, 16.).text_color(Theme::faint()));
            stage(centre.child(field).child(caption("Nothing is sent until you search")), 480.)
        }
        Step::Shield => {
            centre.gap_6().child(shield_rings()).child(heading(setup::shield_label(c.shield), 26.).font_weight(FontWeight::SEMIBOLD)).child(
                tarn_nsh_shared::controls::group().w(px(340.)).p_3().gap_2().children(setup::shield_rows(c.shield).map(|(what, on)| check_row(what, on))),
            )
        }
        Step::Apps => centre.child(mini_window(ui, s, 0, None)).child(pill_label(match c.apps.len() {
            0 => "Pick apps to pin".to_owned(),
            n => format!("{n} pinned · asleep until you open them"),
        })),
        Step::Ready => stage(
            centre
                .gap_6()
                .child(mini_window(ui, s, 1, None))
                .child(view().flex_row().items_center().gap_3().child(icons::mark(28.)).child(heading("Ready when you are", 20.))),
            560.,
        ),
        step => {
            let caption = match step {
                Step::Tabs => if c.tabs == TabPlacement::Top { "Tabs across the top" } else { "Tabs in the sidebar" }.to_owned(),
                Step::Address => if c.address_in_sidebar { "Address field in the sidebar" } else { "Address field above the page" }.to_owned(),
                Step::Design => if c.glass { "Glass" } else { "Classic" }.to_owned(),
                Step::Frame => format!("{} · {} pt", Preset::of(c.margin).label(), c.margin),
                _ => c.tint.as_ref().map_or("Theme colours", |_| browser_core::theme_library::YOUR_COLOURS_NAME).to_owned(),
            };
            centre.child(mini_window(ui, s, 1, None)).child(pill_label(caption))
        }
    }
}

/// What the next step asks, readable below the current one, so the column is never empty.
fn up_next(step: Step) -> View {
    view()
        .flex_col()
        .gap_1()
        .pt_10()
        .child(small("Up next").font_weight(FontWeight::SEMIBOLD).text_color(Theme::faint()))
        .child(heading(step.title(), 20.).text_color(Theme::muted()))
        .child(small(step.note()).text_color(Theme::faint()))
}

/// Questions on the left, a preview drawn from the choices on the right; the window around both
/// follows live.
pub fn panel(ui: Ui) -> AnyElement {
    let Some(s) = ui.setup.get() else { return view().into_element() };
    let not_editing = KeyOptions { when: nsh_core::keymap::When::NotEditing, ..KeyOptions::default() };
    on_key_with("enter", not_editing, move |_| if ui.setup.with_untracked(|s| s.as_ref().is_some_and(|s| s.intro)) { end_intro(ui) } else { next(ui) });
    on_key_with("left", KeyOptions { pass_through: true, ..not_editing }, move |_| nudge(ui, -1.));
    on_key_with("right", KeyOptions { pass_through: true, ..not_editing }, move |_| nudge(ui, 1.));
    let step = s.flow.step();
    let last = s.flow.last();
    let primary = match step {
        Step::Apps => setup::pin_label(s.flow.choices.apps.len()),
        _ if last => "Start Browsing".to_owned(),
        _ => "Continue".to_owned(),
    };
    let header = view()
        .flex_col()
        .gap_3()
        .child(
            view()
                .flex_row()
                .items_center()
                .child(small(format!("Step {} of {}", s.flow.at + 1, s.flow.steps.len())).text_color(Theme::faint()).flex_1())
                .child(crate::controls::icon_button(icons::CLOSE, "Close Setup (Esc)", move || close(ui))),
        )
        .child(
            view().flex_row().gap_1().children(
                (0..s.flow.steps.len())
                    .map(|ix| view().flex_1().h(px(4.)).rounded_full().bg(if ix <= s.flow.at { Theme::accent() } else { Theme::control() }).into_element()),
            ),
        );
    let content = view()
        .flex_col()
        .gap_2()
        .child(heading(step.title(), 30.).font_weight(FontWeight::SEMIBOLD))
        .child(view().pb_5().child(note(step.note())))
        .child(body(ui, &s))
        .children(s.error.clone().map(|e| small(e).pt_2().text_color(Theme::warning())))
        .children((step == Step::Shield).then(|| view().pt_3().child(super::lockdown_confirm(ui))))
        .children(s.flow.steps.get(s.flow.at + 1).map(|n| up_next(*n)));
    let mut footer = view().flex_row().items_center().gap_2().pt_3().border_t_1().border_color(Theme::separator());
    if s.flow.at > 0 {
        footer = footer.child(crate::controls::icon_button(icons::CHEVRON_LEFT, "Back (Alt+Left)", move || back(ui)));
    }
    footer = footer.child(accent_pill(primary, move || next(ui)));
    if !last {
        footer = footer.child(pill("Skip", move || skip(ui)));
    }
    footer = footer.child(view().flex_1()).child(caption("Enter to continue"));
    let questions =
        view().flex_col().w(relative(0.46)).min_w(px(380.)).max_w(px(600.)).gap_4().p_6().child(header).child(scroll().flex_1().child(content)).child(footer);
    let stage = view()
        .flex_1()
        .m_3()
        .items_center()
        .justify_center()
        .rounded(px(Theme::radius_card()))
        .bg(Theme::panel())
        .border_1()
        .border_color(Theme::surface_edge())
        .overflow_hidden()
        .child(preview(ui, &s));
    tarn_nsh_shared::controls::card().relative().flex_row().flex_1().child(questions).child(stage).children(s.intro.then(|| intro(ui))).into_element()
}
