// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::rc::Rc;

use browser_core::command::ENGINES;
use browser_core::frame::Preset;
use browser_core::layout::TabPlacement;
use browser_core::onboarding::intro::{self, DUSK, LAKE, Layer, NIGHT};
use browser_core::onboarding::privacy::{self, Choice, Group};
use browser_core::onboarding::{self as setup, ANGLES, APPS, Bar, Client, Flow, Follow, Pace, SAMPLE_TABS, Source, Step, Target};
use browser_core::theme_library::Tint;
use nsh_core::prelude::*;
use shield::ShieldLevel;
use tarn_nsh_shared::controls::{described, group, pressable, segmented};

use super::mac::TouchKeys;
use super::{Screen, Ui, accent_pill, caption, icons, label, pill, small};
use crate::data::Platform;
use crate::shell::Shell;
use crate::theme::{Paint, TEXT_HEADING, TOUCH_TARGET, Theme};

const KNOB: f32 = 22.;
const INTRO: std::time::Duration = intro::DURATION;

#[derive(Clone)]
pub struct State {
    flow: Flow,
    error: Option<String>,
    /// The first-launch intro plays over the card.
    intro: bool,
}

impl PartialEq for State {
    fn eq(&self, o: &Self) -> bool {
        let f = (&self.flow, &o.flow);
        (f.0.at, &f.0.steps, &f.0.choices) == (f.1.at, &f.1.steps, &f.1.choices)
            && (f.0.editing(), f.0.hue_shade(), &self.error, self.intro) == (f.1.editing(), f.1.hue_shade(), &o.error, o.intro)
    }
}

impl<D: Platform> Shell<D> {
    fn setup_target(&self) -> Option<(store::Id, store::Id)> {
        self.model.current_space().filter(|s| !s.private).map(|s| (s.space.profile_id, s.space.id))
    }

    /// Catches the shell up with what a setup action wrote; the Shield level goes through the confirm path.
    fn follow_setup(&mut self, tabs: TabPlacement, follow: &Follow) {
        if follow.tabs && self.tab_placement != tabs {
            self.toggle_tabs_on_top();
        }
        if follow.theme || follow.prefs {
            self.apply_theme();
        }
        if follow.space {
            self.model.reload_space(&self.core);
        }
        for &switch in &follow.privacy {
            self.set_choice(switch, switch.on(&self.core.disk));
        }
    }
}

fn privacy_groups(client: Client) -> impl Iterator<Item = (Group, Vec<(usize, &'static Choice)>)> {
    Group::ALL.into_iter().map(move |g| (g, privacy::choices(client, g).collect::<Vec<_>>())).filter(|(_, rows)| !rows.is_empty())
}

/// Tabs and Frame show only in the Mac layout, so only it counts as a tablet.
fn client(ui: Ui) -> Client {
    if ui.mac.get_untracked() { Client::Tablet } else { Client::Phone }
}

/// Opens setup; never in a private space.
pub fn open(ui: Ui) {
    let Some(flow) = ui.read_data(|s| {
        let (profile, space) = s.setup_target()?;
        setup::begin(&s.core.disk).ok();
        Some(Flow::new(&Target { store: &s.core.disk, keys: &TouchKeys::current(), profile, space, now: browser_core::now() }, client(ui), Vec::new(), false))
    }) else {
        return;
    };
    ui.setup.set(Some(State { flow, error: None, intro: false }));
    ui.show(Screen::Setup);
}

/// Leaving setup keeps it pending: it shows again where the start page would.
pub fn watch(ui: Ui) {
    effect(move || {
        if ui.screen.get() == Screen::Browse
            && !ui.editing.get()
            && super::start_shown(ui)
            && ui.setup.with(Option::is_some)
            && ui.read_data(|s| s.setup_target() == ui.setup.with(|s| s.as_ref().map(|s| (s.flow.profile, s.flow.space))) && setup::needed(&s.core.disk))
        {
            untracked(|| ui.show(Screen::Setup));
        }
    });
    effect(move || {
        let away = ui.screen.get() == Screen::Setup
            && ui.setup.with(|s| s.as_ref().map(|s| (s.flow.profile, s.flow.space))).is_some_and(|opened| ui.read_data(|s| s.setup_target()) != Some(opened));
        if away {
            untracked(|| ui.show(Screen::Browse));
        }
    });
    if untracked(|| ui.read_data(|s| setup::needed(&s.core.disk))) {
        untracked(|| open(ui));
        let first = untracked(|| ui.read_data(|s| setup::take_intro(&s.core.disk)));
        if first && !tarn_nsh_shared::motion::reduced() {
            set_intro(ui, true);
            drop(set_timeout(INTRO, move || set_intro(ui, false)));
        }
    }
}

/// The system's back during the intro ends only the intro.
pub fn end_intro(ui: Ui) -> bool {
    let playing = ui.screen.get_untracked() == Screen::Setup && ui.setup.with_untracked(|s| s.as_ref().is_some_and(|s| s.intro));
    if playing {
        set_intro(ui, false);
    }
    playing
}

/// Close ends setup without a target too, as in a private space.
pub fn close(ui: Ui) {
    let mut result = Ok(());
    ui.act(|shell| {
        result = setup::finish(&shell.core.disk);
        Vec::new()
    });
    match result {
        Ok(()) => {
            ui.setup.set(None);
            if ui.screen.get_untracked() == Screen::Setup {
                ui.show(Screen::Browse);
            }
        }
        Err(e) => ui.setup.update(|s| s.iter_mut().for_each(|s| s.error = Some(e.clone()))),
    }
}

fn set_intro(ui: Ui, on: bool) {
    ui.setup.update(|s| s.iter_mut().for_each(|s| s.intro = on));
}

/// Runs a setup action against the shell's store, then follows what it wrote.
fn act(ui: Ui, f: impl FnOnce(&mut State, &Target<TouchKeys>) -> Follow) {
    let Some(mut state) = ui.setup.get_untracked() else { return };
    let mut follow = Follow::default();
    let mut malware = None;
    ui.act(|shell| {
        if let Some((profile, space)) = shell.setup_target().filter(|t| *t == (state.flow.profile, state.flow.space)) {
            follow = f(&mut state, &Target { store: &shell.core.disk, keys: &TouchKeys::current(), profile, space, now: browser_core::now() });
            shell.follow_setup(state.flow.choices.tabs, &follow);
            malware = follow.privacy.contains(&privacy::BLOCK_DANGEROUS).then(|| shell.sets_change());
        }
        Vec::new()
    });
    if let Some(change) = malware {
        super::filters::sets_switched(ui, change);
    }
    state.error = follow.error.clone();
    if follow.finished {
        ui.setup.set(None);
        if ui.screen.get_untracked() == Screen::Setup {
            ui.show(Screen::Browse);
        }
    } else {
        ui.setup.set(Some(state));
    }
    if let Some(level) = follow.shield {
        super::panels::set_default_level(ui, level, move || sync_shield(ui));
    }
}

/// Lockdown was not confirmed: setup shows the level the profile kept.
fn sync_shield(ui: Ui) {
    act(ui, |s, t| {
        s.flow.sync_shield(t);
        Follow::default()
    });
}

fn choose(ui: Ui, change: impl FnOnce(&mut State)) {
    act(ui, |s, t| {
        let before = s.flow.choices.clone();
        change(s);
        let after = std::mem::replace(&mut s.flow.choices, before);
        s.flow.choose(t, |c| *c = after)
    });
}

fn read<T: Default>(ui: Ui, f: impl FnOnce(&State) -> T) -> T {
    ui.setup.with(|s| s.as_ref().map(f)).unwrap_or_default()
}

fn picked<T: PartialEq + Copy + 'static>(ui: Ui, read: fn(&State) -> T, value: T) -> Rc<dyn Fn() -> bool> {
    Rc::new(move || ui.setup.with(|s| s.as_ref().is_some_and(|s| read(s) == value)))
}

fn hex(colour: u32) -> Rgba {
    rgba(colour << 8 | 0xff)
}

fn alpha(colour: Rgba, a: f32) -> Rgba {
    Rgba { a, ..colour }
}

fn monogram(letter: char, colour: u32, size: f32) -> View {
    view()
        .w(px(size))
        .h(px(size))
        .flex_none()
        .rounded(px(size * 0.28))
        .items_center()
        .justify_center()
        .bg(hex(colour))
        .child(text(letter.to_string()).text_size(px(size * 0.5)).font_weight(FontWeight::BOLD).text_color(|| rgba(0xffffffff)))
}

/// The stored favicon, else the brand's glyph on a tile in its colour, else its letter.
fn logo(icon: Option<String>, brand: Option<&str>, (letter, colour): (char, u32), size: f32) -> View {
    if let Some(icon) = icon {
        return view().w(px(size)).h(px(size)).flex_none().rounded(px(size * 0.22)).overflow_hidden().child(image(icon).w(px(size)).h(px(size)));
    }
    match brand.and_then(|b| tarn_nsh_shared::brands::brand(b, size * 0.58)) {
        Some(glyph) => view().w(px(size)).h(px(size)).flex_none().rounded(px(size * 0.28)).items_center().justify_center().bg(hex(colour)).child(glyph),
        None => monogram(letter, colour, size),
    }
}

fn site_icon(ui: Ui, url: &str) -> Option<String> {
    untracked(|| ui.read(|s| s.site_icon(url)))
}

fn mark(size: f32) -> View {
    view().flex_none().child(image(icons::MARK).w(px(size)).h(px(size)))
}

/// iOS and Android keep other apps' icons out of reach, so a browser shows its brand's glyph.
fn source_logo(source: Source, size: f32) -> View {
    if source == Source::Fresh {
        return mark(size);
    }
    logo(None, source.brand(), source.monogram(), size)
}

/// The profile's stored icon of the app's site, else its letter.
fn app_logo(ui: Ui, ix: usize, size: f32) -> View {
    let (name, url, colour) = APPS[ix];
    logo(site_icon(ui, url), setup::app_brand(ix), (name.chars().next().unwrap_or('?'), colour), size)
}

fn engine_logo(ui: Ui, ix: usize, size: f32) -> View {
    logo(ENGINES.get(ix).and_then(|e| site_icon(ui, e.site())), setup::engine_brand(ix), setup::engine_mark(ix), size)
}

fn check_badge(on: Rc<dyn Fn() -> bool>) -> View {
    let (fill, edge, shown) = (on.clone(), on.clone(), on);
    view()
        .w(px(20.))
        .h(px(20.))
        .flex_none()
        .rounded_full()
        .items_center()
        .justify_center()
        .bg(move || if fill() { Theme::accent() } else { rgba(0) })
        .border_1()
        .border_color(move || if edge() { Theme::accent() } else { Theme::faint() })
        .child(image(icons::CHECK).w(px(12.)).h(px(12.)).tint_color(Theme::on_accent).opacity(move || if shown() { 1_f32 } else { 0. }))
}

/// A choice list: the first and last rows round their own corners, since the list's rounding
/// does not clip a selected row's fill.
fn options<T: PartialEq + Copy + 'static>(ui: Ui, list: Vec<(T, Option<View>, String, String)>, read: fn(&State) -> T, set: fn(&mut State, T)) -> View {
    let count = list.len();
    let corner = px((Theme::radius_group() - 1.).max(0_f32));
    view().rounded(px(Theme::radius_group())).bg(Theme::panel_row).border_1().border_color(Theme::surface_edge).children(list.into_iter().enumerate().map(
        move |(ix, (value, lead, title, note))| {
            let on = picked(ui, read, value);
            let (selected, fill) = (on.clone(), on.clone());
            let row = pressable(title.clone(), move || choose(ui, |s| set(s, value)))
                .selected(move || selected())
                .flex_row()
                .items_center()
                .gap_3()
                .px_4()
                .py_2()
                .min_h(px(if note.is_empty() { TOUCH_TARGET + 4. } else { 60. }))
                .bg(move || if fill() { Theme::accent_soft() } else { rgba(0) })
                .children(lead)
                .child(
                    view()
                        .flex_1()
                        .gap_1()
                        .items_start()
                        .child(label(title).font_weight(FontWeight::MEDIUM))
                        .children((!note.is_empty()).then(|| small(note).text_color(Theme::muted))),
                )
                .child(check_badge(on));
            let row = if ix == 0 { row.rounded_t(corner) } else { row.border_t_1().border_color(Theme::separator) };
            if ix + 1 == count { row.rounded_b(corner) } else { row }.into_element()
        },
    ))
}

fn tile(name: String, logo: View, on: Rc<dyn Fn() -> bool>, press: impl Fn() + 'static) -> AnyElement {
    let (selected, fill, edge, badge) = (on.clone(), on.clone(), on.clone(), on.clone());
    pressable(name.clone(), press)
        .selected(move || selected())
        .relative()
        .w(relative(if window().width.0 < 380. { 0.3 } else { 0.225 }))
        .h(px(92.))
        .items_center()
        .justify_center()
        .gap_2()
        .px_1()
        .rounded(px(Theme::radius_tile()))
        .bg(move || if fill() { Theme::accent_soft() } else { Theme::control() })
        .border_1()
        .border_color(move || if edge() { Theme::accent() } else { Theme::control() })
        .child(logo)
        .child(small(name).text_color(Theme::text).number_of_lines(1u32))
        .child(view().absolute().top(px(6.)).right(px(6.)).opacity(move || if badge() { 1_f32 } else { 0. }).child(check_badge(on)))
        .into_element()
}

fn segments<T: PartialEq + Copy + 'static>(ui: Ui, list: Vec<(String, T)>, read: fn(&State) -> T, set: fn(&mut State, T)) -> View {
    segmented(
        list.into_iter()
            .map(|(name, value)| {
                let on = picked(ui, read, value);
                (name, Box::new(move || on()) as Box<dyn Fn() -> bool>, Box::new(move || choose(ui, |s| set(s, value))) as Box<dyn Fn()>)
            })
            .collect(),
    )
}

fn tint(s: &mut State) -> &mut Tint {
    s.flow.choices.tint.get_or_insert_with(Tint::default)
}

/// A track blended through the colours `stop` gives for `0..count`; the end pieces round their own corners.
fn track(count: usize, stop: impl Fn(usize) -> u32 + Copy + 'static) -> View {
    view().flex_row().h(px(8.)).children((0..count - 1).map(move |ix| {
        let piece = view().flex_1().h(px(8.)).bg_linear(deg(90.)).gradient_from(move || hex(stop(ix))).gradient_to(move || hex(stop(ix + 1)));
        let piece = if ix == 0 { piece.rounded_tl(px(4.)).rounded_bl(px(4.)) } else { piece };
        if ix + 2 == count { piece.rounded_tr(px(4.)).rounded_br(px(4.)) } else { piece }.into_element()
    }))
}

/// A slider: a slim rounded track and a round knob filled with the value's own colour, in a
/// band tall enough to touch.
fn slider(
    name: &'static str,
    step: f32,
    value: impl Fn() -> f32 + Copy + 'static,
    knob: impl Fn() -> Rgba + 'static,
    track: View,
    set: impl Fn(f32) + Copy + 'static,
) -> View {
    let width = Rc::new(Cell::new(0f32));
    let measured = width.clone();
    let at = move |e: &ResponderEvent| set((e.location.x.0 / width.get().max(1.)).clamp(0., 1.));
    view()
        .relative()
        .h(px(TOUCH_TARGET))
        .justify_center()
        .pointer_events(PointerEvents::BoxOnly)
        .accessible(true)
        .label(name)
        .role(AccessibilityRole::Adjustable)
        .accessibility_value(move || Some(nsh_core::AccessibilityValue { min: Some(0.), max: Some(100.), now: Some((value() * 100.).round()), text: None }))
        .accessibility_actions(["increment", "decrement"].map(|n| nsh_core::AccessibilityActionDef { name: n.into(), label: None }).to_vec())
        .on_accessibility_action(move |action: &str| match action {
            "increment" => set((value() + step).min(1.)),
            "decrement" => set((value() - step).max(0.)),
            _ => {}
        })
        .on_layout(move |b: &Bounds<Points>| measured.set(b.size.width.0))
        .claim_touches(TouchClaim::on_start())
        .on_responder_grant(at.clone())
        .on_responder_move(at)
        .child(track)
        .child(
            view()
                .absolute()
                .top(px((TOUCH_TARGET - KNOB) / 2.))
                .left(move || relative(value().clamp(0., 1.)))
                .ml(px(-KNOB / 2.))
                .w(px(KNOB))
                .h(px(KNOB))
                .rounded_full()
                .bg(knob)
                .border_2()
                .border_color(|| rgba(0xffffffff))
                .shadow(Theme::elevation(1., 4.)),
        )
}

fn labelled(name: impl IntoReactive<SharedString>, control: impl IntoElement) -> View {
    view().gap_1().child(small(name).text_color(Theme::muted)).child(control)
}

fn colours_row(ui: Ui) -> AnyElement {
    dynamic(move || {
        let (colours, editing) = read(ui, |s| (s.flow.choices.tint.as_ref().map(|t| t.colours.clone()).unwrap_or_default(), s.flow.editing()));
        let count = colours.len();
        (count > 0).then(|| {
            let editing = editing.min(count - 1);
            let dots = colours.into_iter().enumerate().map(move |(ix, colour)| {
                tarn_nsh_shared::controls::tab_stop(nsh_base::button())
                    .accessibility_label(format!("Colour {}", ix + 1))
                    .on_press(move || ui.setup.update(|s| s.iter_mut().for_each(|s| s.flow.edit_colour(ix))))
                    .w(px(28.))
                    .h(px(28.))
                    .rounded_full()
                    .bg(hex(colour))
                    .border_2()
                    .border_color(move || if ix == editing { Theme::accent_text() } else { Theme::hairline() })
                    .into_element()
            });
            let change = if count == 1 {
                pill("Add Colour", move || act(ui, |s, t| s.flow.add_colour(t)))
            } else {
                pill("Remove", move || act(ui, |s, t| s.flow.remove_colour(t)))
            };
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(small(format!("Colour {} of {count}", editing + 1)).text_color(Theme::muted))
                .children(dots)
                .child(view().flex_1())
                .child(change)
        })
    })
    .into_element()
}

fn colour_body(ui: Ui) -> View {
    let swatches = view().flex_row().flex_wrap().gap_2().children(crate::theme::ACCENTS.iter().map(|(name, colour)| {
        let colour = *colour;
        tarn_nsh_shared::controls::tab_stop(nsh_base::button())
            .accessibility_label(name.to_string())
            .on_press(move || act(ui, |s, t| s.flow.pick_swatch(t, colour)))
            .w(px(32.))
            .h(px(32.))
            .rounded_full()
            .bg(hex(colour))
            .border_1()
            .border_color(Theme::hairline)
            .into_element()
    }));
    let picker = move || read(ui, |s| s.flow.hue_shade());
    let picked_colour = move || {
        let (hue, shade) = picker();
        hex(setup::colour(hue, shade))
    };
    let at = move |bar: Bar| move || read(ui, |s| s.flow.bar(bar));
    let set = move |bar: Bar| move |v: f32| act(ui, |s, t| s.flow.set_bar(t, bar, v));
    let hue = slider("Colour", 0.05, at(Bar::Hue), picked_colour, track(13, move |ix| setup::colour(ix as f32 * 30., picker().1)), set(Bar::Hue));
    let shade = slider("Shade", 0.05, at(Bar::Shade), picked_colour, track(5, move |ix| setup::colour(picker().0, ix as f32 / 4.)), set(Bar::Shade));
    let intensity = move || read(ui, |s| s.flow.choices.tint.as_ref().map_or(60, |t| t.intensity));
    let base = move || read(ui, |s| s.flow.choices.tint.as_ref().and_then(|t| t.colours.first().copied())).unwrap_or(0x8c8c8c);
    let strength =
        slider("Intensity", 0.05, at(Bar::Intensity), move || hex(base()), track(2, move |ix| if ix == 0 { 0x3a3a3c } else { base() }), set(Bar::Intensity));
    let direction = segments(
        ui,
        ANGLES.iter().map(|(a, n)| (n.to_string(), *a)).collect(),
        |s| s.flow.choices.tint.as_ref().map_or(135, |t| t.angle),
        |s, a| tint(s).angle = a,
    );
    let scheme = segments(
        ui,
        vec![("Dark".to_owned(), false), ("Light".to_owned(), true)],
        |s| s.flow.choices.tint.as_ref().is_some_and(|t| t.light),
        |s, l| tint(s).light = l,
    );
    let editor = group()
        .p_4()
        .gap_3()
        .child(colours_row(ui))
        .child(labelled("Colour", hue))
        .child(labelled("Shade", shade))
        .child(labelled(move || format!("Intensity · {} %", intensity()), strength))
        .child(labelled("Direction", direction))
        .child(labelled("Appearance", scheme));
    view().gap_4().child(swatches).child(editor)
}

fn plain<T>(list: impl IntoIterator<Item = (T, &'static str, &'static str)>) -> Vec<(T, Option<View>, String, String)> {
    list.into_iter().map(|(v, title, note)| (v, None, title.to_owned(), note.to_owned())).collect()
}

fn body(ui: Ui, step: Step) -> AnyElement {
    match step {
        Step::Welcome => {
            options(ui, plain(Pace::ALL.map(|p| (p, p.label(), p.note()))), |s| s.flow.choices.pace, |s, v| s.flow.choices.pace = v).into_element()
        }
        Step::NewTab => options(
            ui,
            plain([
                (false, "Straight to typing", "The command bar opens, ready for a search or an address"),
                (true, "The start page", "Your pinned apps and recent pages first"),
            ]),
            |s| s.flow.choices.start_page,
            |s, v| s.flow.choices.start_page = v,
        )
        .into_element(),
        Step::Habits => group()
            .children(setup::habits(client(ui)).map(|(ix, habit)| {
                let on = move || ui.setup.with(|s| s.as_ref().is_some_and(|s| s.flow.choices.habits[ix]));
                described(super::switch_row(habit.title, on, move || choose(ui, |s| s.flow.choices.habits[ix] = !s.flow.choices.habits[ix])), habit.note)
                    .into_element()
            }))
            .into_element(),
        Step::Privacy => view()
            .gap_4()
            .children(privacy_groups(client(ui)).map(|(g, rows)| {
                view()
                    .gap_2()
                    .child(caption(g.title()))
                    .child(group().children(rows.into_iter().map(|(ix, choice)| {
                        let on = move || ui.setup.with(|s| s.as_ref().is_some_and(|s| s.flow.choices.privacy[ix]));
                        described(
                            super::switch_row(choice.name, on, move || choose(ui, |s| s.flow.choices.privacy[ix] = !s.flow.choices.privacy[ix])),
                            choice.note,
                        )
                        .into_element()
                    })))
                    .into_element()
            }))
            .into_element(),
        Step::Source | Step::Import => {
            let tiles = view().flex_row().flex_wrap().gap_2().children(Source::ALL.into_iter().filter(|s| s.here()).map(|source| {
                tile(source.label().to_owned(), source_logo(source, 36.), picked(ui, |s| s.flow.choices.source, Some(source)), move || {
                    choose(ui, |s| s.flow.choices.pick_source(source))
                })
            }));
            view()
                .gap_3()
                .child(tiles)
                .child(dynamic(move || read(ui, |s| s.flow.choices.source).map(|src| caption(src.style()).text_color(Theme::accent_text))))
                .into_element()
        }
        Step::Tabs => options(
            ui,
            plain([
                (TabPlacement::Side, "In the sidebar", "Tabs run down the side, like Arc"),
                (TabPlacement::Top, "Across the top", "Tabs run along the top, like Chrome"),
            ]),
            |s| s.flow.choices.tabs,
            |s, v| s.flow.choices.tabs = v,
        )
        .into_element(),
        Step::Colour => colour_body(ui).into_element(),
        Step::Design => options(
            ui,
            plain([(true, "Glass", "Rounder, softer panels"), (false, "Classic", "Flat and quiet")]),
            |s| s.flow.choices.glass,
            |s, v| s.flow.choices.glass = v,
        )
        .into_element(),
        Step::CtrlTab | Step::Address | Step::Archive => view().into_element(),
        Step::Frame => {
            let margin = move || read(ui, |s| s.flow.choices.margin);
            let framed = computed(move || margin() > 0);
            view()
                .gap_4()
                .child(options(
                    ui,
                    plain(Preset::ALL.map(|p| (p, p.label(), p.note()))),
                    |s| Preset::of(s.flow.choices.margin),
                    |s, p| s.flow.choices.margin = p.margin(),
                ))
                .child(dynamic(move || {
                    framed.get().then(|| {
                        labelled(
                            move || format!("Thickness · {} pt", margin()),
                            slider(
                                "Thickness",
                                f32::from(browser_core::frame::STEPS[1] - browser_core::frame::STEPS[0]) / f32::from(browser_core::frame::MAX),
                                move || read(ui, |s| s.flow.bar(Bar::Thickness)),
                                Theme::accent,
                                track(2, |_| 0),
                                move |v| act(ui, |s, t| s.flow.set_bar(t, Bar::Thickness, v)),
                            ),
                        )
                    })
                }))
                .into_element()
        }
        Step::Search => options(
            ui,
            ENGINES.iter().enumerate().map(|(ix, e)| (ix, Some(engine_logo(ui, ix, 24.)), e.name.to_owned(), String::new())).collect(),
            |s| s.flow.choices.engine,
            |s, v| s.flow.choices.engine = v,
        )
        .into_element(),
        Step::Shield => options(
            ui,
            plain(ShieldLevel::ALL.map(|l| (l, setup::shield_label(l), setup::shield_note(l)))),
            |s| s.flow.choices.shield,
            |s, v| s.flow.choices.shield = v,
        )
        .into_element(),
        Step::Apps => view()
            .flex_row()
            .flex_wrap()
            .gap_2()
            .children(APPS.iter().enumerate().map(|(ix, (name, _, _))| {
                let on: Rc<dyn Fn() -> bool> = Rc::new(move || ui.setup.with(|s| s.as_ref().is_some_and(|s| s.flow.choices.apps.contains(&ix))));
                tile(name.to_string(), app_logo(ui, ix, 36.), on, move || choose(ui, |s| s.flow.choices.toggle_app(ix)))
            }))
            .into_element(),
        Step::Ready => {
            let lines =
                ui.setup.with_untracked(|s| s.as_ref().map(|s| s.flow.choices.summary(&s.flow.steps, |c| c.offered(s.flow.client)))).unwrap_or_default();
            view()
                .rounded(px(Theme::radius_group()))
                .bg(Theme::panel_row)
                .border_1()
                .border_color(Theme::surface_edge)
                .children(lines.into_iter().enumerate().map(|(ix, line)| {
                    let (what, value) = line.split_once(": ").map_or((line.clone(), String::new()), |(a, b)| (a.to_owned(), b.to_owned()));
                    let row = view()
                        .flex_row()
                        .items_center()
                        .gap_3()
                        .px_4()
                        .min_h(px(TOUCH_TARGET))
                        .child(image(icons::CHECK).w(px(14.)).h(px(14.)).tint_color(Theme::accent_text))
                        .child(caption(what).flex_1())
                        .child(label(value).number_of_lines(1u32).max_w(relative(0.6)));
                    if ix > 0 { row.border_t_1().border_color(Theme::separator) } else { row }.into_element()
                }))
                .into_element()
        }
    }
}

fn preview_pill(content: String) -> View {
    view().px_3().py_1().rounded_full().bg(Theme::control).child(small(content).text_color(Theme::text).font_weight(FontWeight::MEDIUM))
}

fn title(content: impl Into<SharedString>, size: f32) -> nsh_core::element::Text {
    text(content.into()).text_size(px(size)).font_weight(FontWeight::SEMIBOLD).text_color(Theme::text).text_center()
}

fn tiny(content: &str) -> nsh_core::element::Text {
    text(content.to_owned()).text_size(px(10.)).text_color(Theme::text).number_of_lines(1u32)
}

/// A soft light behind the preview's subject: rings of the accent, faintest outside.
fn glow(size: f32) -> View {
    let ring = |scale: f32, a: f32| {
        view().w(px(size * scale)).h(px(size * scale)).rounded_full().items_center().justify_center().bg(move || alpha(Theme::accent(), a))
    };
    view()
        .absolute()
        .top(relative(0.5))
        .left(relative(0.5))
        .mt(px(-size / 2.))
        .ml(px(-size / 2.))
        .pointer_events(PointerEvents::None)
        .child(ring(1., 0.04).child(ring(0.72, 0.05).child(ring(0.46, 0.07))))
}

fn stage(subject: View, glow_size: f32) -> View {
    view().relative().items_center().child(glow(glow_size)).child(subject)
}

fn sample_tab(ui: Ui, ix: usize, active: bool) -> View {
    let (name, app) = SAMPLE_TABS[ix];
    let tab = view().flex_row().items_center().gap_1().px_1().h(px(20.)).rounded(px(5.)).child(app_logo(ui, app, 12.));
    if active { tab.bg(Theme::selected).child(tiny(name)) } else { tab.child(tiny(name).text_color(Theme::muted)) }
}

fn bar_of(colour: u32, width: f32) -> View {
    view().h(px(4.)).w(relative(width)).rounded_full().bg(hex(colour))
}

fn fixed(content: &'static str, size: f32, colour: u32, bold: bool) -> nsh_core::element::Text {
    text(content)
        .text_size(px(size))
        .font_weight(if bold { FontWeight::BOLD } else { FontWeight::NORMAL })
        .text_color(move || hex(colour))
        .number_of_lines(1u32)
}

/// The page of sample tab `tab` in its site's own colours: an inbox, a document, an issue list.
fn site(ui: Ui, tab: usize) -> View {
    let head = |bg: u32, fg: u32| {
        view().flex_row().items_center().gap_2().px_3().h(px(26.)).bg(hex(bg)).child(app_logo(ui, SAMPLE_TABS[tab].1, 14.)).child(fixed(
            SAMPLE_TABS[tab].0,
            10.,
            fg,
            true,
        ))
    };
    match tab {
        0 => {
            let mails = [
                ("Mia Chen", 0x1a73e8, true),
                ("Flights", 0x188038, true),
                ("Jonas", 0xe37400, false),
                ("Team lunch", 0x9334e6, false),
                ("Receipts", 0x5f6368, false),
            ];
            view().flex_1().bg(hex(0xffffff)).child(head(0xf6f8fc, 0x202124)).children(mails.into_iter().map(|(from, colour, unread)| {
                view()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .h(px(26.))
                    .border_b_1()
                    .border_color(|| hex(0xf1f3f4))
                    .child(view().w(px(14.)).h(px(14.)).rounded_full().bg(hex(colour)))
                    .child(view().w(px(64.)).child(fixed(from, 9., 0x202124, unread)))
                    .child(view().flex_1().child(bar_of(if unread { 0x5f6368 } else { 0xdadce0 }, 0.8)))
                    .into_element()
            }))
        }
        2 => {
            let issues = [(0xf2c94c, 0.7), (0x5e6ad2, 0.55), (0x5e6ad2, 0.8), (0x4cb782, 0.6), (0x95a2b3, 0.5)];
            view().flex_1().bg(hex(0x191a23)).child(head(0x1f2028, 0xe6e6eb)).children(issues.into_iter().enumerate().map(|(ix, (status, width))| {
                view()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .h(px(24.))
                    .border_b_1()
                    .border_color(|| hex(0x262733))
                    .child(text(format!("TRN-{}", 12 + ix)).text_size(px(8.)).text_color(|| hex(0x858699)))
                    .child(view().w(px(9.)).h(px(9.)).rounded_full().border_2().border_color(move || hex(status)))
                    .child(view().flex_1().child(bar_of(0x3c3d4a, width)))
                    .into_element()
            }))
        }
        _ => view().flex_1().bg(hex(0xf1f3f4)).child(head(0xffffff, 0x202124)).child(
            view().flex_1().items_center().pt_3().child(
                view()
                    .w(relative(0.78))
                    .flex_1()
                    .bg(hex(0xffffff))
                    .shadow(Theme::elevation(1., 4.))
                    .p_4()
                    .gap_2()
                    .child(fixed(SAMPLE_TABS[1].0, 14., 0x202124, true))
                    .child(fixed("Saturday · Lake Tarn", 9., 0x5f6368, false))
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

fn tool(glyph: ImageAsset) -> AnyElement {
    image(glyph).w(px(11.)).h(px(11.)).tint_color(Theme::muted).into_element()
}

/// Tarn's window at a small scale, drawn from the setup's choices and the live theme: the same
/// toolbar, address field, raised pinned tiles, tab rows and space bar as the real one.
fn mini_window(ui: Ui, c: &setup::Choices, width: f32, active: usize) -> View {
    let margin = f32::from(c.margin) * 0.7;
    let page = view()
        .flex_1()
        .rounded(px(browser_core::frame::page_radius(c.margin, Theme::radius_group()) * 0.7))
        .border_1()
        .border_color(if margin > 0. { Theme::hairline } else { Theme::page })
        .overflow_hidden()
        .child(site(ui, active));
    let pins = shown_pins(c);
    let field = view()
        .flex_row()
        .h(px(22.))
        .px_2()
        .items_center()
        .gap_1()
        .rounded_full()
        .bg(Theme::control)
        .border_1()
        .border_color(Theme::hairline)
        .child(image(icons::SHIELD).w(px(10.)).h(px(10.)).tint_color(Theme::accent_text))
        .child(tiny(["mail.google.com", "docs.google.com", "linear.app"][active]).text_color(Theme::muted));
    let pin = move |ix: usize, size: f32| {
        view()
            .h(px(size))
            .rounded(px(Theme::radius_tile() * 0.6))
            .bg(Theme::raised)
            .border_1()
            .border_color(Theme::hairline)
            .items_center()
            .justify_center()
            .child(app_logo(ui, ix, 14.))
    };
    let body = if c.tabs == TabPlacement::Top {
        let strip = view()
            .flex_row()
            .gap_1()
            .px_2()
            .children(pins.iter().take(3).map(|ix| pin(*ix, 22.).w(px(28.)).into_element()))
            .children((0..SAMPLE_TABS.len()).map(|ix| sample_tab(ui, ix, ix == active).flex_1().into_element()));
        let toolbar = view()
            .flex_row()
            .items_center()
            .gap_2()
            .px_2()
            .child(tool(icons::BACK))
            .child(tool(icons::FORWARD))
            .child(tool(icons::RELOAD))
            .child(field.flex_1());
        view().flex_1().gap_1().child(strip).child(toolbar).child(view().flex_1().p(px(margin)).child(page))
    } else {
        let pin_size = ((width * 0.3 - 20.) / 3.).floor();
        let toolbar = view()
            .flex_row()
            .items_center()
            .gap_2()
            .child(tool(icons::MENU))
            .child(view().flex_1())
            .child(tool(icons::BACK))
            .child(tool(icons::FORWARD))
            .child(tool(icons::RELOAD));
        let new_tab = view().flex_row().items_center().gap_1().px_1().h(px(20.)).child(tool(icons::PLUS)).child(tiny("New tab").text_color(Theme::muted));
        let avatar = view().w(px(14.)).h(px(14.)).rounded_full().bg(Theme::control).items_center().justify_center().child(tiny("P").text_size(px(8.)));
        let space = view()
            .flex_row()
            .items_center()
            .px_1()
            .child(tool(icons::DOWNLOADS))
            .child(view().flex_1().items_center().child(tiny("Home").font_weight(FontWeight::SEMIBOLD)))
            .child(avatar);
        let sidebar = view()
            .w(px(width * 0.3))
            .flex_none()
            .gap_1()
            .p_2()
            .child(toolbar)
            .child(field)
            .child(view().flex_row().flex_wrap().gap_1().pt_1().children(pins.iter().take(6).map(|ix| pin(*ix, pin_size).w(px(pin_size)).into_element())))
            .child(new_tab)
            .children((0..SAMPLE_TABS.len()).map(|ix| sample_tab(ui, ix, ix == active).into_element()))
            .child(view().flex_1())
            .child(space);
        view().flex_1().flex_row().child(sidebar).child(view().flex_1().p(px(margin)).pl(px(margin.min(4.))).child(page))
    };
    view()
        .w(px(width))
        .h(px(width * 0.68))
        .pt_2()
        .rounded(px(Theme::radius_card()))
        .paint(Theme::backdrop())
        .border_1()
        .border_color(Theme::surface_edge)
        .shadow(Theme::elevation(6., 18.))
        .overflow_hidden()
        .child(body)
}

type Track = Box<dyn Fn(f32) -> f32>;

/// A motion sampled from each track over `0..=1` in tenths of a second, once or looping.
fn keyed(duration: std::time::Duration, repeat: bool, channels: Vec<(MotionChannel, Track)>) -> Motion {
    let steps = (duration.as_millis() / 100).max(1) as usize;
    let timing = KeyframeTiming::new(tarn_nsh_shared::motion::ms(duration)).easing(Easing::Linear);
    let mut spec = MotionSpec::new(if repeat { timing.infinite() } else { timing });
    for (channel, f) in channels {
        spec = spec.values(channel, (0..=steps).map(|i| f(i as f32 / steps as f32)));
    }
    if tarn_nsh_shared::motion::reduced() { motion() } else { motion().entering(spec) }
}

/// The first-launch intro over the card, as `browser_core::onboarding::intro` choreographs it,
/// sized for a phone. A tap ends it.
fn intro_veil(ui: Ui) -> AnyElement {
    const W: f32 = 340.;
    const H: f32 = 440.;
    const HORIZON: f32 = 196.;
    const C: f32 = W / 2.;
    let white = |a: f32| move || alpha(hex(0xffffff), a);
    let lake = |a: f32| move || alpha(hex(LAKE), a);
    let posed = |layer: Layer, size: MotionChannel, element: View| {
        element.bind_motion(&keyed(
            INTRO,
            false,
            vec![
                (MotionChannel::Opacity, Box::new(move |t| intro::pose(layer, t).opacity) as Track),
                (MotionChannel::TranslateY, Box::new(move |t| intro::pose(layer, t).rise)),
                (size, Box::new(move |t| intro::pose(layer, t).scale)),
            ],
        ))
    };
    let stars = (0..intro::STARS).map(|ix| {
        let (x, y, size, bright) = intro::star(ix);
        view().absolute().left(px(x * W)).top(px(y * (HORIZON - 20.))).w(px(size)).h(px(size)).rounded_full().bg(white(bright))
    });
    let stars = posed(Layer::Stars, MotionChannel::Scale, view().absolute().inset_0().children(stars));
    let half = |from: f32, to: f32| view().flex_1().h_full().bg_linear(deg(90.)).gradient_from(lake(from)).gradient_to(lake(to));
    let beam = |height: f32, a: f32| view().absolute().left(px(0.)).w(px(W * 1.1)).h(px(height)).flex_row().child(half(0., a)).child(half(a, 0.));
    let horizon = posed(
        Layer::Horizon,
        MotionChannel::ScaleX,
        view().absolute().left(px(-W * 0.05)).top(px(HORIZON - 13.)).w(px(W * 1.1)).h(px(26.)).justify_center().child(beam(26., 0.08)).child(beam(2., 1.)),
    );
    let disc = |size: f32| view().absolute().left(px(C - size / 2.)).top(px(-size / 2.)).w(px(size)).h(px(size)).rounded_full();
    let glow = (1..=12usize).map(|ix| posed(Layer::Glow, MotionChannel::Scale, disc(28. * ix as f32).bg(lake(0.035))));
    let ripples = (0..intro::RIPPLES).map(|ix| posed(Layer::Ripple(ix), MotionChannel::Scale, disc(400.).border_1().border_color(lake(1.))));
    let water = view().absolute().left(px(0.)).top(px(HORIZON + 1.)).w(px(W)).h(px(H - HORIZON)).overflow_hidden().children(glow).children(ripples);
    let mark = posed(
        Layer::Mark,
        MotionChannel::Scale,
        view().absolute().left(px(C - 48.)).top(px(HORIZON - 124.)).shadow(Theme::elevation(8., 24.)).child(mark(96.)),
    );
    let letters = intro::NAME.chars().enumerate().map(|(ix, letter)| {
        posed(
            Layer::Letter(ix),
            MotionChannel::Scale,
            view().child(text(letter.to_string()).text_size(px(46.)).font_weight(FontWeight::SEMIBOLD).text_color(white(1.))),
        )
    });
    let name = view().absolute().left(px(0.)).w(px(W)).top(px(HORIZON + 34.)).flex_row().justify_center().gap(px(2.)).children(letters);
    let promises = intro::PROMISES.iter().enumerate().map(|(ix, promise)| {
        let chip = view()
            .flex_row()
            .items_center()
            .gap(px(4.))
            .px(px(9.))
            .py(px(4.))
            .rounded_full()
            .bg(white(0.06))
            .border_1()
            .border_color(white(0.1))
            .child(image(icons::CHECK).w(px(11.)).h(px(11.)).tint_color(lake(1.)))
            .child(text(promise.to_string()).text_size(px(11.)).text_color(white(0.75)));
        posed(Layer::Promise(ix), MotionChannel::Scale, chip)
    });
    let words = view()
        .absolute()
        .left(px(0.))
        .w(px(W))
        .top(px(HORIZON + 104.))
        .items_center()
        .gap_3()
        .child(posed(Layer::Tagline, MotionChannel::Scale, view().child(text(intro::TAGLINE).text_size(px(16.)).text_color(white(0.82)))))
        .child(view().flex_row().gap(px(6.)).children(promises));
    let scene =
        view().relative().w(px(W)).h(px(H)).pointer_events(PointerEvents::None).child(stars).child(water).child(horizon).child(mark).child(name).child(words);
    let hint = posed(
        Layer::Hint,
        MotionChannel::Scale,
        view()
            .absolute()
            .left(px(0.))
            .right(px(0.))
            .bottom(px(24.))
            .items_center()
            .pointer_events(PointerEvents::None)
            .child(text("Tap to skip").text_size(px(12.)).text_color(white(0.6))),
    );
    pressable("Skip Intro", move || set_intro(ui, false))
        .absolute()
        .inset_0()
        .items_center()
        .justify_center()
        .bg_linear(deg(180.))
        .gradient_from(move || hex(NIGHT))
        .gradient_to(move || hex(DUSK))
        .child(scene)
        .child(hint)
        .bind_motion(&keyed(INTRO, false, vec![(MotionChannel::Opacity, Box::new(|t| intro::pose(Layer::Veil, t).opacity))]))
        .into_element()
}

/// One full turn every `period`, clockwise or back; reduced motion keeps it still.
fn turning(period: std::time::Duration, clockwise: bool) -> Motion {
    let turn = if clockwise { 360. } else { -360. };
    let spec =
        MotionSpec::new(KeyframeTiming::new(tarn_nsh_shared::motion::ms(period)).easing(Easing::Linear).infinite()).values(MotionChannel::Rotate, [0., turn]);
    if tarn_nsh_shared::motion::reduced() { motion() } else { motion().entering(spec) }
}

/// A logo on a raised glass tile, so logos of every shape sit alike.
fn chip(logo: View, size: f32) -> View {
    view()
        .w(px(size))
        .h(px(size))
        .rounded(px(size * 0.3))
        .bg(Theme::panel)
        .border_1()
        .border_color(Theme::surface_edge)
        .shadow(Theme::elevation(4., 12.))
        .items_center()
        .justify_center()
        .child(logo)
}

/// Tarn's lake at the centre and the browsers and sites you use on two rings around it, turning
/// slowly in opposite directions; each chip turns back so its logo stays upright.
fn constellation(ui: Ui, big: bool) -> View {
    let size = if big { 400. } else { 300. };
    let k = size / 400.;
    let c = size / 2.;
    let ring = |radius: f32, chips: Vec<(View, f32)>, period: u64, clockwise: bool| {
        let period = std::time::Duration::from_secs(period);
        let count = chips.len() as f32;
        let start = if clockwise { -90. } else { -60. };
        view()
            .absolute()
            .left(px(c - radius))
            .top(px(c - radius))
            .w(px(radius * 2.))
            .h(px(radius * 2.))
            .rounded_full()
            .border_1()
            .border_color(|| alpha(Theme::text(), 0.07))
            .children(chips.into_iter().enumerate().map(|(ix, (chip, chip_size))| {
                let angle = (start + ix as f32 * 360. / count).to_radians();
                view()
                    .absolute()
                    .left(px(radius + angle.cos() * radius - chip_size / 2.))
                    .top(px(radius + angle.sin() * radius - chip_size / 2.))
                    .child(chip)
                    .bind_motion(&turning(period, !clockwise))
                    .into_element()
            }))
            .bind_motion(&turning(period, clockwise))
    };
    let (outer, inner) = (54. * k, 36. * k);
    let browsers = Source::ALL.into_iter().filter(|s| *s != Source::Fresh && s.here()).map(|source| (chip(source_logo(source, outer * 0.63), outer), outer)).collect();
    let sites = [0usize, 7, 5, 10, 11, 3].into_iter().map(|app| (chip(app_logo(ui, app, inner * 0.56), inner), inner)).collect();
    let lake = |d: f32, a: f32| view().absolute().left(px(c - d / 2.)).top(px(c - d / 2.)).w(px(d)).h(px(d)).rounded_full().bg(move || alpha(hex(LAKE), a));
    let centre = 96. * k;
    view()
        .relative()
        .w(px(size))
        .h(px(size))
        .child(lake(220. * k, 0.05))
        .child(lake(150. * k, 0.07))
        .child(ring(104. * k, sites, 90, false))
        .child(ring(168. * k, browsers, 120, true))
        .child(view().absolute().left(px(c - centre / 2.)).top(px(c - centre / 2.)).shadow(Theme::elevation(6., 18.)).child(mark(centre)))
}

/// Where you come from, a trail of light, and Tarn.
fn from_to(source: Option<Source>, big: bool) -> View {
    let size = if big { 88. } else { 56. };
    let trail = view().flex_row().items_center().gap_1().children((0..if big { 7 } else { 4 }).map(|ix| {
        let dot = 4. + ix as f32 * 0.5;
        view().w(px(dot)).h(px(dot)).rounded_full().bg(Theme::accent_text).opacity(0.25 + ix as f32 * 0.1).into_element()
    }));
    let from = source
        .map(|source| view().flex_row().items_center().gap_3().child(view().shadow(Theme::elevation(6., 18.)).child(source_logo(source, size))).child(trail));
    view().flex_row().items_center().gap_3().children(from).child(view().shadow(Theme::elevation(6., 18.)).child(mark(size * 1.1)))
}

fn shield_rings(big: bool) -> View {
    let core = if big { 116. } else { 84. };
    let ring = |grow: f32, a: f32| {
        let size = core + grow;
        view()
            .absolute()
            .top(px(-grow / 2.))
            .left(px(-grow / 2.))
            .w(px(size))
            .h(px(size))
            .rounded_full()
            .border_1()
            .border_color(move || alpha(Theme::accent_text(), a))
            .into_element()
    };
    view().relative().w(px(core)).h(px(core)).children([ring(core * 1.6, 0.12), ring(core * 1.0, 0.22), ring(core * 0.45, 0.36)]).child(
        view()
            .w(px(core))
            .h(px(core))
            .rounded_full()
            .items_center()
            .justify_center()
            .bg(Theme::accent_soft)
            .border_1()
            .border_color(|| alpha(Theme::accent(), 0.6))
            .shadow(Theme::elevation(6., 18.))
            .child(image(icons::SHIELD).w(px(core * 0.48)).h(px(core * 0.48)).tint_color(Theme::accent_text)),
    )
}

fn search_field(lead: View, words: String, big: bool) -> View {
    view()
        .flex_row()
        .items_center()
        .gap_3()
        .w(px(if big { 400. } else { 290. }))
        .h(px(if big { 52. } else { 44. }))
        .px_4()
        .rounded_full()
        .bg(Theme::panel_row)
        .border_1()
        .border_color(Theme::surface_edge)
        .shadow(Theme::elevation(6., 18.))
        .child(lead)
        .child(caption(words).flex_1().number_of_lines(1u32))
}

fn check_list(rows: impl IntoIterator<Item = (&'static str, bool)>, big: bool) -> View {
    group().w(px(if big { 340. } else { 280. })).p_3().gap_2().children(rows.into_iter().map(|(what, on)| {
        view()
            .flex_row()
            .items_center()
            .gap_2()
            .child(if on {
                image(icons::CHECK).w(px(14.)).h(px(14.)).tint_color(Theme::accent_text).into_element()
            } else {
                view().w(px(14.)).child(small("–")).into_element()
            })
            .child(small(what).text_color(if on { Theme::text } else { Theme::faint }))
            .into_element()
    }))
}

fn preview(ui: Ui, step: Step, big: bool) -> AnyElement {
    let Some(c) = ui.setup.with(|s| s.as_ref().map(|s| s.flow.choices.clone())) else { return view().into_element() };
    let window_width = if big { 420. } else { 300. };
    let centre = view().items_center().gap_4();
    match step {
        Step::Source | Step::Import => {
            let heading = Source::heading(c.source);
            let words = view()
                .items_center()
                .gap_3()
                .child(title(heading, if big { 30. } else { 22. }))
                .child(preview_pill(c.source.map_or_else(|| "Private by default".to_owned(), Source::style)));
            let subject = if Source::browser(c.source).is_some() { from_to(c.source, big) } else { constellation(ui, big) };
            stage(centre.gap_6().child(subject).child(words), if big { 520. } else { 340. }).into_element()
        }
        Step::Search => {
            let engine = ENGINES.get(c.engine).unwrap_or(&ENGINES[0]).name;
            let field = search_field(engine_logo(ui, c.engine, 22.), format!("Search with {engine}"), big)
                .child(image(icons::SEARCH).w(px(16.)).h(px(16.)).tint_color(Theme::faint));
            stage(centre.child(field).child(small("Nothing is sent until you search").text_color(Theme::muted)), if big { 480. } else { 320. }).into_element()
        }
        Step::Welcome => {
            stage(centre.gap_6().child(constellation(ui, big)).child(preview_pill(c.pace.label().to_owned())), if big { 520. } else { 340. }).into_element()
        }
        Step::NewTab => {
            let subject = if c.start_page {
                view()
                    .items_center()
                    .gap_4()
                    .child(mark(if big { 56. } else { 44. }))
                    .child(view().flex_row().gap_3().children(shown_pins(&c).into_iter().take(4).map(|ix| chip(app_logo(ui, ix, 22.), 40.).into_element())))
            } else {
                search_field(view().child(image(icons::SEARCH).w(px(16.)).h(px(16.)).tint_color(Theme::faint)), "Search or enter an address".to_owned(), big)
            };
            let note = if c.start_page { "The start page" } else { "Straight to typing" };
            stage(centre.gap_6().child(subject).child(preview_pill(note.to_owned())), if big { 480. } else { 320. }).into_element()
        }
        Step::Habits => centre
            .gap_6()
            .child(title(Step::Habits.title(), if big { 26. } else { 20. }))
            .child(check_list(setup::habits(client(ui)).map(|(ix, h)| (h.title, c.habits[ix])), big))
            .into_element(),
        Step::Privacy => centre
            .gap_6()
            .child(title(Step::Privacy.title(), if big { 26. } else { 20. }))
            .child(check_list(privacy_groups(client(ui)).flat_map(|(_, rows)| rows).map(|(ix, choice)| (choice.name, c.privacy[ix])), big))
            .into_element(),
        Step::Shield => centre
            .gap_6()
            .child(shield_rings(big))
            .child(title(setup::shield_label(c.shield), if big { 26. } else { 20. }))
            .child(check_list(setup::shield_rows(c.shield), big))
            .into_element(),
        Step::Ready => stage(
            centre
                .gap_6()
                .child(mini_window(ui, &c, window_width, 1))
                .child(view().flex_row().items_center().gap_3().child(mark(28.)).child(title("Ready when you are", 20.))),
            if big { 560. } else { 360. },
        )
        .into_element(),
        _ => {
            let note = match step {
                Step::Tabs => if c.tabs == TabPlacement::Top { "Tabs across the top" } else { "Tabs in the sidebar" }.to_owned(),
                Step::Design => if c.glass { "Glass" } else { "Classic" }.to_owned(),
                Step::Frame => format!("{} · {} pt", Preset::of(c.margin).label(), c.margin),
                Step::Apps => match c.apps.len() {
                    0 => "Pick apps to pin".to_owned(),
                    n => format!("{n} pinned · asleep until you open them"),
                },
                _ => c.tint.as_ref().map_or("Theme colours", |_| browser_core::theme_library::YOUR_COLOURS_NAME).to_owned(),
            };
            centre.child(mini_window(ui, &c, window_width, if step == Step::Apps { 0 } else { 1 })).child(preview_pill(note)).into_element()
        }
    }
}

fn progress(at: usize, count: usize) -> View {
    view()
        .flex_row()
        .gap_1()
        .children((0..count).map(|ix| view().flex_1().h(px(4.)).rounded_full().bg(if ix <= at { Theme::accent } else { Theme::control }).into_element()))
}

/// What the next step asks, readable below the current one, so the column is never empty.
fn up_next(step: Step) -> View {
    view()
        .pt_8()
        .gap_1()
        .child(small("Up next").font_weight(FontWeight::SEMIBOLD))
        .child(text(step.title()).text_size(px(TEXT_HEADING)).font_weight(FontWeight::MEDIUM).text_color(Theme::muted))
        .child(small(step.note()))
}

/// Setup in the page area: on a tablet the questions sit beside a live preview; a phone stacks
/// them with a compact preview and keeps the buttons at the bottom.
pub fn page(ui: Ui) -> impl IntoElement {
    let shown = computed(move || {
        let opened_in = ui.setup.with(|s| s.as_ref().map(|s| (s.flow.profile, s.flow.space)));
        if opened_in.is_none() || ui.read_data(|s| s.setup_target()) != opened_in {
            return None;
        }
        ui.setup.with(|s| {
            s.as_ref().map(|s| {
                (s.flow.step(), s.flow.at, s.flow.steps.get(s.flow.at + 1).copied(), s.flow.steps.len(), s.error.clone(), s.flow.choices.apps.len(), s.intro)
            })
        })
    });
    dynamic(move || {
        let (step, at, next, count, error, apps, intro) = shown.get()?;
        let wide = ui.wide();
        let primary = match step {
            Step::Apps => setup::pin_label(apps),
            _ if at + 1 == count => "Start Browsing".to_owned(),
            _ => "Continue".to_owned(),
        };
        let header = view()
            .gap_2()
            .child(view().flex_row().items_center().child(small(format!("Step {} of {count}", at + 1)).flex_1()).child(super::icon_button(
                icons::CLOSE,
                "Close Setup",
                move || close(ui),
            )))
            .child(progress(at, count));
        let questions = view()
            .gap_2()
            .child(text(step.title()).text_size(px(TEXT_HEADING + 6.)).font_weight(FontWeight::BOLD).text_color(Theme::text))
            .child(caption(step.note()))
            .child(view().pt_2().child(body(ui, step)))
            .children(error.map(|e| small(e).text_color(Theme::warning)))
            .children(next.filter(|_| wide).map(up_next))
            .children((!wide).then(|| {
                view()
                    .mt_4()
                    .py_6()
                    .items_center()
                    .overflow_hidden()
                    .rounded(px(Theme::radius_card()))
                    .bg(Theme::panel)
                    .child(dynamic(move || preview(ui, step, false)))
            }));
        let footer = view()
            .flex_row()
            .items_center()
            .gap_2()
            .pt_2()
            .border_t_1()
            .border_color(Theme::separator)
            .children((at > 0).then(|| {
                super::icon_button(icons::BACK, "Back", move || {
                    act(ui, |s, t| {
                        s.flow.back(t);
                        Follow::default()
                    })
                })
            }))
            .child(accent_pill(primary, move || act(ui, |s, t| s.flow.next(t))).flex_1())
            .children((at + 1 < count).then(|| pill("Skip", move || act(ui, |s, t| s.flow.skip(t)))));
        let column =
            view().flex_1().gap_3().p_4().child(header).child(scroll().key(format!("setup-{at}")).flex_1().child(view().pb_4().child(questions))).child(footer);
        let card = super::surface(Theme::radius_card()).flex_1().mx_2().mt_1().mb_2().overflow_hidden().bind_motion(&tarn_nsh_shared::motion::pop_in());
        let card = if intro { card.relative().child(intro_veil(ui)) } else { card };
        Some(if wide {
            card.flex_row().child(column.max_w(px(520.))).child(
                view()
                    .flex_1()
                    .m_3()
                    .items_center()
                    .justify_center()
                    .overflow_hidden()
                    .rounded(px(Theme::radius_card()))
                    .bg(Theme::panel)
                    .border_1()
                    .border_color(Theme::surface_edge)
                    .child(dynamic(move || preview(ui, step, true))),
            )
        } else {
            card.child(column)
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::Memory;

    #[test]
    fn setup_writes_its_choices_and_the_shell_follows() {
        let dir = tempfile::tempdir().unwrap();
        let mut shell = Shell::<Memory>::open(dir.path());
        assert!(setup::needed(&shell.core.disk), "a fresh install starts in setup");
        let (profile, space) = shell.setup_target().unwrap();
        let keys = TouchKeys(browser_core::shortcuts::Keyboard::Apple);
        let mut flow = Flow::new(&Target { store: &shell.core.disk, keys: &keys, profile, space, now: 1 }, Client::Tablet, Vec::new(), false);
        let mut step = |shell: &mut Shell<Memory>, act: &mut dyn FnMut(&mut Flow, &Target<TouchKeys>) -> Follow| {
            let follow = act(&mut flow, &Target { store: &shell.core.disk, keys: &keys, profile, space, now: 1 });
            shell.follow_setup(flow.choices.tabs, &follow);
            follow
        };
        step(&mut shell, &mut |f, t| {
            assert_eq!(f.step(), Step::Welcome);
            f.next(t)
        });
        step(&mut shell, &mut |f, t| f.choose(t, |c| c.pick_source(Source::Chrome)));
        assert_eq!((shell.tab_placement, browser_core::frame::margin(&shell.core.disk)), (TabPlacement::Top, 0));
        let mut shield = None;
        let mut finished = false;
        while !finished {
            let follow = step(&mut shell, &mut |f, t| match f.step() {
                Step::NewTab => {
                    let picked = f.choose(t, |c| c.start_page = false);
                    assert!(picked.prefs && !browser_core::prefs::NEW_TAB_START_PAGE.on(t.store), "the new-tab choice is written at once");
                    f.next(t)
                }
                Step::Habits => {
                    assert_eq!(setup::habits(Client::Tablet).count(), 3, "a tablet offers the touch habits");
                    let picked = f.choose(t, |c| c.habits[4] = true);
                    assert!(picked.prefs && browser_core::prefs::COMPACT.on(t.store));
                    f.next(t)
                }
                Step::Privacy => {
                    let at = |switch| privacy::CHOICES.iter().position(|c| c.switch == switch).unwrap();
                    let (dangerous, sites) = (at(privacy::BLOCK_DANGEROUS), at(browser_core::prefs::SHIELD_SITES));
                    f.choose(t, |c| (c.privacy[dangerous], c.privacy[sites]) = (false, false));
                    assert!(privacy::BLOCK_DANGEROUS.on(t.store), "privacy waits for Continue");
                    let follow = f.next(t);
                    assert_eq!(follow.privacy, [privacy::BLOCK_DANGEROUS, browser_core::prefs::SHIELD_SITES]);
                    assert!(!privacy::BLOCK_DANGEROUS.on(t.store));
                    follow
                }
                Step::Apps => {
                    f.choose(t, |c| c.apps = vec![0, 5]);
                    f.next(t)
                }
                Step::Shield => {
                    let picked = f.choose(t, |c| c.shield = ShieldLevel::Lockdown);
                    assert_eq!(picked.shield, Some(ShieldLevel::Lockdown), "Lockdown asks on its own step");
                    f.sync_shield(t);
                    assert_eq!(f.choices.shield, ShieldLevel::default(), "a cancelled question shows the level the profile kept");
                    Follow { shield: picked.shield, ..f.next(t) }
                }
                _ => f.next(t),
            });
            shield = shield.or(follow.shield);
            finished = follow.finished;
        }
        assert_eq!(shield, Some(ShieldLevel::Lockdown), "the level goes through the shell's confirm path");
        assert_eq!(shell.model.tabs.iter().filter(|t| t.kind == store::TabKind::Tile).count(), 2, "the sidebar shows the pinned apps at once");
        assert!(!setup::needed(&shell.core.disk));
        assert!(!shell.profile_props().unwrap().safe_browsing, "the views drop Safe Browsing");
        assert!(!browser_core::prefs::SHIELD_SITES.on(shell.core.store(true)), "the shell's setter also clears the private store's site list");
    }

    #[test]
    fn privacy_shows_what_the_device_honours() {
        let switches = |client| privacy_groups(client).flat_map(|(_, rows)| rows).map(|(_, c)| c.switch).collect::<Vec<_>>();
        let (phone, tablet) = (switches(Client::Phone), switches(Client::Tablet));
        assert!(!phone.contains(&browser_core::prefs::SIDEBAR_CHATS), "a phone has no sidebar");
        assert!(tablet.contains(&browser_core::prefs::SIDEBAR_CHATS));
        assert!(!tablet.contains(&privacy::UPDATE_CHECKS), "the stores update the app");
        assert_eq!(phone.contains(&privacy::FILTER_UPDATES), shield::update::configured(), "mobile downloads the filter lists too");
        assert_eq!(privacy_groups(Client::Phone).count(), Group::ALL.len(), "no group is empty");
    }
}
