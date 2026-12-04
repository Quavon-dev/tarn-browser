// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use browser_core::command::ENGINES;
use browser_core::layout::TabPlacement;
use browser_core::onboarding::dive::{self, Layer};
use browser_core::onboarding::intro::LAKE;
use browser_core::onboarding::privacy;
use browser_core::onboarding::{self as setup, ANGLES, APPS, Bar, Client, Flow, Follow, Pace, SAMPLE_TABS, Source, Step, Target};
use browser_core::shortcuts::CtrlTab;
use browser_core::theme_library::Tint;
use gpui::{
    Animation, AnimationExt, AnyElement, Bounds, Context, ElementId, FocusHandle, FontWeight, Image, ImageFormat, InteractiveElement, IntoElement,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, ParentElement, Pixels, Point, Rgba, Stateful, StatefulInteractiveElement, Styled, Window,
    canvas, div, linear_color_stop, linear_gradient, prelude::FluentBuilder, px, relative, rgb,
};
use shield::ShieldLevel;
use ui::controls::{Depth, button, group, segment, segmented, tab_stop};
use ui::icon::{Icon, icon};
use ui::motion::{animate, hover_fill, pop_in, stagger_in};
use ui::theme::{Elevation, TEXT, TEXT_SMALL, Theme};

use crate::browser::Browser;

mod import_scene;

const LOOP: Duration = Duration::from_millis(2400);

type Icons = Vec<Option<Arc<Image>>>;

pub(crate) struct Setup {
    flow: Flow,
    error: Option<String>,
    focus: FocusHandle,
    bars: [Rc<Cell<Bounds<Pixels>>>; 4],
    dragging: Option<Bar>,
    /// Installed app icons: `Source::ALL`, then `APPS`.
    icons: Icons,
    /// The first-launch intro plays over the window; its timer starts with its first frame, once
    /// the mark's parts are rendered (`intro_layers`, kept only while setup lasts).
    intro: bool,
    intro_timed: Cell<bool>,
    intro_layers: Option<IntroLayers>,
    intro_rendering: bool,
    /// The tab that was showing when setup opened over it, shown again when setup ends.
    resume: Option<browser_core::tabs::TabKey>,
    /// The profile's first bookmarks, whose stored icons the import step's pages show.
    pages: Vec<String>,
}

fn installed_icons() -> Icons {
    let load = |bundles: &[&str]| engine::app_icon_png(bundles, 128).map(|png| Arc::new(Image::from_bytes(ImageFormat::Png, png)));
    Source::ALL.iter().map(|s| load(s.mac_bundles())).chain((0..APPS.len()).map(|ix| load(setup::app_icons(ix).0))).collect()
}

impl Browser {
    fn setup_space(&self) -> Option<(Rc<crate::shared::AppCore>, store::Id, store::Id)> {
        let space = self.model.current_space().filter(|s| !s.private && self.model.agent_profile.is_none())?;
        Some((self.core.clone(), space.space.profile_id, space.space.id))
    }

    /// The space setup opened in, while it is the current one; elsewhere setup waits.
    fn setup_target(&self) -> Option<(Rc<crate::shared::AppCore>, store::Id, store::Id)> {
        self.setup_space().filter(|(_, profile, space)| self.setup.as_ref().is_none_or(|s| (s.flow.profile, s.flow.space) == (*profile, *space)))
    }

    /// Opens setup on this window's start page; it never shows in a private one.
    pub(crate) fn open_setup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((core, profile, space)) = self.setup_space() else { return };
        setup::begin(&core.disk).ok();
        let t = Target { store: &core.disk, keys: &crate::shortcuts::MAC, profile, space, now: browser_core::now() };
        let found = std::env::home_dir().map(|home| browser_core::import::sources(&home)).unwrap_or_default();
        let flow = Flow::new(&t, Client::Desktop, found, browser_core::import::available());
        if let Some(view) = self.active_view() {
            view.set_visible(false);
        }
        let resume = self.model.active.take().or_else(|| self.setup.as_ref().and_then(|s| s.resume));
        let focus = cx.focus_handle();
        window.focus(&focus);
        self.setup = Some(Setup {
            flow,
            error: None,
            focus,
            bars: Default::default(),
            dragging: None,
            icons: Vec::new(),
            intro: false,
            intro_timed: Cell::new(false),
            intro_layers: None,
            intro_rendering: false,
            resume,
            pages: setup::import_step::pages(&core.disk, profile),
        });
        cx.spawn(async move |this, cx| {
            let icons = cx.background_executor().spawn(async { installed_icons() }).await;
            this.update(cx, |b, cx| {
                if let Some(s) = &mut b.setup {
                    s.icons = icons;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Setup takes the start page, so a tab or the command bar leaves it waiting.
    fn setup_shown(&self) -> bool {
        self.model.active.is_none() && self.command_mode.is_none() && !self.overlay_open() && self.setup_target().is_some()
    }

    /// The first launch opens setup behind a short intro: the view falls into the mark's lake.
    pub(crate) fn play_setup_intro(&mut self) {
        if self.pref(crate::prefs::Pref::ReduceMotion) {
            return;
        }
        if let Some(s) = &mut self.setup {
            s.intro = true;
        }
    }

    /// Renders the mark's parts off the main thread, so they are ready when the dive begins.
    pub(crate) fn warm_intro_layers(&mut self, cx: &mut Context<Self>) {
        let Some(s) = self.setup.as_mut().filter(|s| s.intro && !s.intro_rendering) else { return };
        s.intro_rendering = true;
        let started = PRERENDER.lock().ok().and_then(|mut p| p.take());
        cx.spawn(async move |this, cx| {
            let layers = cx
                .background_executor()
                .spawn(async move {
                    match started {
                        Some(render) => render.join().ok().flatten(),
                        None => render_layers().map(Arc::new),
                    }
                })
                .await;
            this.update(cx, |b, cx| {
                if let Some(s) = &mut b.setup {
                    s.intro_layers = Some(layers);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn end_intro_later(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(dive::DURATION).await;
            this.update(cx, |b, cx| {
                if let Some(s) = &mut b.setup {
                    s.intro = false;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Runs `act` on the flow with this window's target, then does what it asks of the shell.
    fn setup_act(&mut self, window: &mut Window, cx: &mut Context<Self>, act: impl FnOnce(&mut Setup, &Target<crate::shortcuts::Mac>) -> Follow) {
        let Some((core, profile, space)) = self.setup_target() else { return };
        let Some(s) = &mut self.setup else { return };
        let t = Target { store: &core.disk, keys: &crate::shortcuts::MAC, profile, space, now: browser_core::now() };
        let follow = act(s, &t);
        s.error = follow.error.clone();
        let top = s.flow.choices.tabs == TabPlacement::Top;
        if follow.tabs {
            self.set_tabs_on_top(top, cx);
        }
        if follow.theme {
            cx.defer(crate::themes::changed);
        }
        if follow.keys {
            cx.defer(crate::shortcuts::rebind);
        }
        if !follow.privacy.is_empty() {
            self.apply_privacy(&follow.privacy, cx);
        }
        if follow.prefs {
            self.core.prefs.set(crate::prefs::Prefs::load(&self.core.disk));
            self.archive_unused_tabs(cx);
            cx.refresh_windows();
        }
        if follow.space {
            self.seed_pin_icons();
            self.reload_space();
        }
        if let Some(level) = follow.shield {
            self.set_profile_shield(level, window, cx);
        }
        if follow.finished {
            self.end_setup(window, cx);
        }
        cx.notify();
    }

    /// Pinned apps show an icon before their first visit: the installed app's, else the brand's
    /// on its colour. Nothing is fetched; the site's own icon replaces it when the tile first loads.
    fn seed_pin_icons(&mut self) {
        let Some((core, profile, _)) = self.setup_target() else { return };
        let Some(s) = &self.setup else { return };
        if !core.keeps_records(false, profile) {
            return;
        }
        for &ix in &s.flow.choices.apps {
            let Some(host) = url::Url::parse(APPS[ix].1).ok().and_then(|u| u.host_str().map(str::to_owned)) else { continue };
            let installed = s.icons.get(Source::ALL.len() + ix).cloned().flatten().map(|image| image.bytes().to_vec());
            if let Some(png) = installed.or_else(|| brand_png(ix)) {
                core.disk.seed_favicon(profile, &host, &png).ok();
            }
        }
        self.forget_favicons((false, profile));
    }

    /// After a Lockdown question was cancelled, setup shows the level the profile kept.
    pub(crate) fn sync_setup_shield(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.setup_act(window, cx, |s, t| {
            s.flow.sync_shield(t);
            Follow::default()
        });
    }

    fn privacy_shown(&self, choice: &privacy::Choice) -> bool {
        match choice.switch {
            privacy::UPDATE_CHECKS => self.core.updater.is_some(),
            _ => true,
        }
    }

    fn privacy_rows(&self, client: Client, group: privacy::Group) -> Vec<(usize, &'static privacy::Choice)> {
        privacy::choices(client, group).filter(|(_, c)| self.privacy_shown(c)).collect()
    }

    fn apply_privacy(&mut self, changed: &[browser_core::prefs::Switch], cx: &mut Context<Self>) {
        for &switch in changed {
            let on = switch.on(&self.core.disk);
            match privacy_setter(switch) {
                Some(PrivacySetter::FilterUpdates) => self.set_filter_updates(on, cx),
                Some(PrivacySetter::Pref(pref)) => self.set_pref(pref, on, cx),
                None => {}
            }
        }
    }

    fn setup_choose(&mut self, window: &mut Window, cx: &mut Context<Self>, change: impl FnOnce(&mut Setup)) {
        self.setup_act(window, cx, |s, t| {
            let before = s.flow.choices.clone();
            change(s);
            let after = std::mem::replace(&mut s.flow.choices, before);
            s.flow.choose(t, |c| *c = after)
        });
    }

    fn finish_setup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.setup_target().is_some() {
            return self.setup_act(window, cx, |s, t| s.flow.close(t));
        }
        if let Err(e) = setup::finish(&self.core.disk) {
            if let Some(s) = &mut self.setup {
                s.error = Some(e);
            }
            return cx.notify();
        }
        self.end_setup(window, cx);
        cx.notify();
    }

    /// Opens setup at launch without covering a tab that a link opened; it shows on the start page.
    pub(crate) fn queue_setup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_setup(window, cx);
        if let Some(key) = self.setup.as_mut().and_then(|s| s.resume.take()) {
            self.activate(key, window, cx);
        }
    }

    /// A tab picked while setup waits is where the user went: setup does not return to the old one,
    /// and an intro still playing gives way to it.
    pub(crate) fn forget_setup_resume(&mut self) {
        if let Some(s) = &mut self.setup {
            s.resume = None;
            s.intro = false;
        }
    }

    fn end_setup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(key) = self.setup.take().and_then(|s| s.resume) {
            self.activate(key, window, cx);
        }
    }

    fn setup_continue(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.setup_act(window, cx, |s, t| s.flow.next(t));
    }

    fn setup_skip(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.setup_act(window, cx, |s, t| s.flow.skip(t));
    }

    fn setup_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.setup_act(window, cx, |s, t| {
            s.flow.back(t);
            Follow::default()
        });
    }

    fn set_bar(&mut self, which: Bar, value: f32, window: &mut Window, cx: &mut Context<Self>) {
        self.setup_act(window, cx, |s, t| s.flow.set_bar(t, which, value));
    }

    fn drag_bar(&mut self, which: Bar, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = &self.setup else { return };
        let bounds = s.bars[which as usize].get();
        let width = f32::from(bounds.size.width);
        if width > 0. {
            self.set_bar(which, f32::from(at.x - bounds.origin.x) / width, window, cx);
        }
    }

    fn pick_swatch(&mut self, colour: u32, window: &mut Window, cx: &mut Context<Self>) {
        self.setup_act(window, cx, |s, t| s.flow.pick_swatch(t, colour));
    }

    /// Esc, bound to `CloseOverlay`, ends the intro or else closes setup.
    pub(crate) fn setup_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(s) = self.setup.as_mut().filter(|s| s.intro) {
            s.intro = false;
            return cx.notify();
        }
        if self.setup.is_some() && self.setup_shown() {
            self.finish_setup(window, cx);
        }
    }

    /// Return continues, unless a control has the keyboard, which keeps its own Return.
    pub(crate) fn setup_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.setup.as_ref().filter(|_| self.setup_shown()) else { return };
        if s.intro {
            if let Some(s) = &mut self.setup {
                s.intro = false;
            }
            cx.notify();
            return cx.stop_propagation();
        }
        let on_control = window.focused(cx).is_some_and(|f| f != s.focus && f != self.focus);
        let k = &e.keystroke;
        match k.key.as_str() {
            "enter" if !on_control && !k.modifiers.modified() => self.setup_continue(window, cx),
            "[" if k.modifiers.platform || k.modifiers.control => self.setup_back(window, cx),
            "left" if k.modifiers.alt => self.setup_back(window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }
}

/// `APPS[ix]`'s brand glyph, white on a tile of its colour, as a 64 px PNG.
fn brand_png(ix: usize) -> Option<Vec<u8>> {
    use gpui::AssetSource;
    let svg = ui::icon::Assets.load(&ui::icon::brand_path(setup::app_brand(ix)?)).ok()??;
    let inner = std::str::from_utf8(&svg).ok()?.split_once('>')?.1.rsplit_once("</svg>")?.0.to_owned();
    let doc = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><rect width="64" height="64" rx="14" fill="#{:06x}"/><g transform="translate(14 14) scale(1.5)" fill="#fff">{inner}</g></svg>"##,
        APPS[ix].2
    );
    let tree = resvg::usvg::Tree::from_str(&doc, &resvg::usvg::Options::default()).ok()?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(64, 64)?;
    resvg::render(&tree, resvg::tiny_skia::Transform::default(), &mut pixmap.as_mut());
    pixmap.encode_png().ok()
}

fn alpha(colour: Rgba, a: f32) -> Rgba {
    Rgba { a, ..colour }
}

fn heading(text: &str, size: f32) -> gpui::Div {
    div().text_size(px(size)).font_weight(FontWeight::MEDIUM).text_color(Theme::text()).child(text.to_owned())
}

fn one_line(d: gpui::Div) -> gpui::Div {
    d.min_w_0().whitespace_nowrap().overflow_hidden().text_ellipsis()
}

fn monogram(colour: u32, size: f32) -> gpui::Div {
    div()
        .size(px(size))
        .flex_none()
        .rounded(px(size * 0.28))
        .bg(rgb(colour))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(size * 0.5))
        .font_weight(FontWeight::BOLD)
        .text_color(gpui::white())
}

/// A real icon where the device has one, else the brand's glyph on its colour, else its letter.
fn logo(image: Option<Arc<Image>>, brand: Option<&str>, (letter, colour): (char, u32), size: f32) -> AnyElement {
    match (image, brand) {
        (Some(image), _) => gpui::img(image).size(px(size)).flex_none().rounded(px(size * 0.22)).into_any_element(),
        (None, Some(brand)) => {
            monogram(colour, size).child(gpui::svg().path(ui::icon::brand_path(brand)).size(px(size * 0.58)).text_color(gpui::white())).into_any_element()
        }
        (None, None) => monogram(colour, size).child(letter.to_string()).into_any_element(),
    }
}

fn sample_logo(tab: usize, size: f32) -> AnyElement {
    let (name, _, colour) = APPS[SAMPLE_TABS[tab].1];
    logo(None, setup::app_brand(SAMPLE_TABS[tab].1), (name.chars().next().unwrap_or('?'), colour), size)
}

fn source_logo(s: &Setup, source: Source, size: f32) -> AnyElement {
    if source == Source::Fresh {
        return mark(size).into_any_element();
    }
    let ix = Source::ALL.iter().position(|x| *x == source).unwrap_or(0);
    logo(s.icons.get(ix).cloned().flatten(), source.brand(), source.monogram(), size)
}

/// The app's installed icon, else the profile's stored icon of its site, else its letter.
fn app_logo(b: &Browser, s: &Setup, ix: usize, size: f32) -> AnyElement {
    let (name, url, colour) = APPS[ix];
    let image = s.icons.get(Source::ALL.len() + ix).cloned().flatten().or_else(|| b.favicon(url));
    logo(image, setup::app_brand(ix), (name.chars().next().unwrap_or('?'), colour), size)
}

fn engine_logo(b: &Browser, ix: usize, size: f32) -> AnyElement {
    logo(ENGINES.get(ix).and_then(|e| b.favicon(e.site())), setup::engine_brand(ix), setup::engine_mark(ix), size)
}

/// A raised tile with a logo; the chosen one takes the accent's wash, a ring and a small check.
fn tile(id: (&'static str, usize), label: &str, mark: AnyElement, on: bool) -> Stateful<gpui::Div> {
    let wash = linear_gradient(180., linear_color_stop(alpha(Theme::accent(), 0.16), 0.), linear_color_stop(alpha(Theme::accent(), 0.05), 1.));
    let tick = div().size(px(16.)).rounded_full().bg(Theme::accent()).flex().items_center().justify_center().child(icon(Icon::Check, 10., Theme::on_accent()));
    tab_stop(div().id(id))
        .relative()
        .h(px(92.))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_2()
        .px_1()
        .rounded(px(LIST_RADIUS))
        .bg(Theme::panel_row())
        .map(|d| match on {
            true => d
                .border(px(1.5))
                .border_color(Theme::accent())
                .shadow(vec![gpui::BoxShadow {
                    color: alpha(Theme::accent(), 0.5).into(),
                    offset: gpui::point(px(0.), px(4.)),
                    blur_radius: px(12.),
                    spread_radius: px(-4.),
                }])
                .child(div().absolute().inset_0().rounded(px(LIST_RADIUS - 1.5)).bg(wash)),
            false => d.raised(LIST_RADIUS).child(hover_fill(LIST_RADIUS - 1.)),
        })
        .cursor_pointer()
        .text_size(px(TEXT_SMALL))
        .font_weight(FontWeight::MEDIUM)
        .text_color(Theme::text())
        .child(mark)
        .child(div().text_center().child(label.to_owned()))
        .when(on, |d| d.child(div().absolute().top(px(6.)).right(px(6.)).child(tick)))
}

/// How a row of a choice list is marked: a radio dot where one of the rows is picked, or what
/// `setup::ON_OFF` picks where each turns on by itself.
#[derive(Clone, Copy)]
enum Mark {
    Radio(bool),
    OnOff(bool),
}

/// One row of a choice list: its mark, an optional icon, the title and its note. The chosen row
/// takes a soft wash of the accent fading to the right, unless a switch shows its state.
fn option(id: (&'static str, usize), lead: Option<AnyElement>, title: &str, note: &str, mark: Mark, (first, last): (bool, bool)) -> Stateful<gpui::Div> {
    let (Mark::Radio(on) | Mark::OnOff(on)) = mark;
    let switch = matches!(mark, Mark::OnOff(_)) && setup::ON_OFF == setup::OnOff::Switch;
    let washed = on && !switch;
    let corner = px(LIST_RADIUS - 1.);
    let text = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap_0p5()
        .child(div().font_weight(if on { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM }).text_color(Theme::text()).child(title.to_owned()))
        .when(!note.is_empty(), |d| d.child(div().text_size(px(TEXT_SMALL)).text_color(Theme::muted()).child(note.to_owned())));
    let wash = linear_gradient(90., linear_color_stop(alpha(Theme::accent(), 0.12), 0.), linear_color_stop(alpha(Theme::accent(), 0.04), 1.));
    let mark_box = match mark {
        Mark::Radio(on) => Some(radio_dot(on)),
        Mark::OnOff(on) => (!switch).then(|| check_box(on)),
    };
    tab_stop(div().id(id))
        .flex()
        .items_start()
        .gap(px(OPTION_GAP))
        .px(px(OPTION_PAD))
        .py_3()
        .when(first, |d| d.rounded_t(corner))
        .when(last, |d| d.rounded_b(corner))
        .relative()
        .when(!first, |d| d.child(div().absolute().top_0().left(px(OPTION_PAD + MARK + OPTION_GAP)).right_0().h(px(1.)).bg(Theme::separator())))
        .when(washed, |d| d.bg(wash))
        .when(!washed, |d| {
            let fill = div().when(first, |d| d.rounded_t(corner)).when(last, |d| d.rounded_b(corner));
            d.child(ui::motion::hover_fill_in(fill, Theme::hover(), Theme::hover()))
        })
        .cursor_pointer()
        .text_size(px(TEXT))
        .children(mark_box.map(|m| m.mt(px(1.))))
        .children(lead)
        .child(text)
        .when(switch, |d| d.child(ui::controls::switch(on).mt(px(1.))))
}

const LIST_RADIUS: f32 = 12.;
const OPTION_PAD: f32 = 14.;
const OPTION_GAP: f32 = 11.;
const MARK: f32 = 16.;

/// A radio dot: a faint ring, or a thick ring of the accent with a soft halo when chosen.
fn radio_dot(on: bool) -> gpui::Div {
    let dot = div().size(px(MARK)).flex_none().rounded_full();
    if on { dot.border(px(5.)).border_color(Theme::accent()).shadow(halo()) } else { dot.border(px(1.5)).border_color(alpha(Theme::text(), 0.35)) }
}

/// A square check box: a faint outline, or filled with the accent and checked, with a soft halo.
fn check_box(on: bool) -> gpui::Div {
    let square = div().size(px(MARK)).flex_none().rounded(px(4.)).flex().items_center().justify_center();
    if on {
        square.bg(Theme::accent()).shadow(halo()).child(icon(Icon::Check, 11., Theme::on_accent()))
    } else {
        square.border(px(1.5)).border_color(alpha(Theme::text(), 0.35))
    }
}

fn halo() -> Vec<gpui::BoxShadow> {
    vec![gpui::BoxShadow { color: alpha(Theme::accent(), 0.2).into(), offset: gpui::point(px(0.), px(0.)), blur_radius: px(0.), spread_radius: px(3.) }]
}

fn list() -> gpui::Div {
    div().flex().flex_col().relative().rounded(px(LIST_RADIUS)).bg(Theme::panel_row()).raised(LIST_RADIUS).overflow_hidden()
}

const TRACK: f32 = 22.;
const KNOB: f32 = 20.;

/// A slider: a track sunk into the surface and a raised white knob.
fn bar(s: &Setup, which: Bar, fill: AnyElement, cx: &mut Context<Browser>) -> Stateful<gpui::Div> {
    let bounds = s.bars[which as usize].clone();
    let value = s.flow.bar(which);
    let knob = div()
        .absolute()
        .top(px((TRACK - KNOB) / 2.))
        .left(relative(value.clamp(0., 1.)))
        .ml(px(-KNOB / 2.))
        .size(px(KNOB))
        .rounded_full()
        .bg(gpui::white())
        .border(px(0.5))
        .border_color(gpui::hsla(0., 0., 0., 0.2))
        .shadow(vec![gpui::BoxShadow { color: gpui::hsla(0., 0., 0., 0.35), offset: gpui::point(px(0.), px(1.)), blur_radius: px(3.), spread_radius: px(0.) }]);
    tab_stop(div().id(("setup-bar", which as usize)))
        .relative()
        .h(px(TRACK))
        .w_full()
        .cursor_pointer()
        .child(div().absolute().inset_0().child(fill))
        .child(div().absolute().inset_0().rounded_full().border_1().border_color(Theme::ring()))
        .child(div().absolute().inset_0().rounded_full().border_t_1().border_color(Theme::well_edge()))
        .child(canvas(move |b, _, _| bounds.set(b), |_, _, _, _| {}).absolute().inset_0())
        .child(knob)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |b, e: &MouseDownEvent, window, cx| {
                if let Some(s) = &mut b.setup {
                    s.dragging = Some(which);
                }
                b.drag_bar(which, e.position, window, cx);
            }),
        )
        .on_key_down(cx.listener(move |b, e: &KeyDownEvent, window, cx| {
            use browser_core::frame::{MAX, STEPS};
            let unit = if which == Bar::Thickness { f32::from(STEPS[1] - STEPS[0]) / f32::from(MAX) } else { 0.05 };
            let step = match e.keystroke.key.as_str() {
                "left" | "down" => -unit,
                "right" | "up" => unit,
                _ => return,
            };
            b.set_bar(which, value + step, window, cx);
            cx.stop_propagation();
        }))
}

/// A track blended through `stops`; the end pieces round their outer corners themselves.
fn gradient_fill(stops: &[u32]) -> AnyElement {
    let pieces = stops.len().saturating_sub(1);
    div()
        .size_full()
        .flex()
        .children(stops.windows(2).enumerate().map(|(ix, w)| {
            div().flex_1().h_full().when(ix == 0, |d| d.rounded_l(px(TRACK / 2.))).when(ix + 1 == pieces, |d| d.rounded_r(px(TRACK / 2.))).bg(linear_gradient(
                90.,
                linear_color_stop(rgb(w[0]), 0.),
                linear_color_stop(rgb(w[1]), 1.),
            ))
        }))
        .into_any_element()
}

fn level_fill(value: f32) -> AnyElement {
    div()
        .size_full()
        .rounded_full()
        .bg(alpha(Theme::text(), 0.12))
        .child(div().h_full().w(relative(value)).rounded_full().bg(Theme::accent()))
        .into_any_element()
}

/// A small heading over a control or a group of rows.
fn labelled(label: &str, control: impl IntoElement) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(div().pl(px(2.)).text_size(px(TEXT_SMALL)).font_weight(FontWeight::SEMIBOLD).text_color(Theme::muted()).child(label.to_owned()))
        .child(control)
}

/// A colour to pick: the chosen one ringed in the accent, apart from it by a sliver of the surface.
fn colour_dot(id: impl Into<ElementId>, colour: Rgba, on: bool, size: f32) -> ui::motion::Hover<Stateful<gpui::Div>> {
    let id = id.into();
    let ring = |c: Rgba, spread: f32| gpui::BoxShadow { color: c.into(), offset: gpui::point(px(0.), px(0.)), blur_radius: px(0.), spread_radius: px(spread) };
    let dot = tab_stop(div().id(id.clone())).size(px(size)).flex_none().rounded_full().cursor_pointer().bg(colour).shadow(if on {
        vec![ring(Theme::accent(), 4.), ring(Theme::panel(), 2.)]
    } else {
        vec![ring(Theme::ring(), 1.)]
    });
    ui::motion::on_pointer(id, dot, |d, hovered, held| d.opacity(1. - 0.15 * hovered - 0.15 * held))
}

fn body(b: &Browser, s: &Setup, step: Step, cx: &mut Context<Browser>) -> AnyElement {
    let c = &s.flow.choices;
    match step {
        Step::Welcome => choices(Pace::ALL.map(|p| (p, p.label(), p.note())), c.pace, "setup-pace", |s, v| s.flow.choices.pace = v, cx),
        Step::Address => choices(
            [(true, "In the sidebar", "Above your tabs, out of the page's way"), (false, "Above the page", "A toolbar across the top of the page")],
            c.address_in_sidebar,
            "setup-address",
            |s, v| s.flow.choices.address_in_sidebar = v,
            cx,
        ),
        Step::NewTab => choices(browser_core::onboarding::NEW_TAB, c.start_page, "setup-new-tab", |s, v| s.flow.choices.start_page = v, cx),
        Step::Archive => {
            let count = browser_core::closed::ARCHIVE_AFTER.len();
            list()
                .children((0..count).map(|ix| {
                    option(("setup-archive", ix), None, setup::archive_label(ix), "", Mark::Radio(ix == c.archive), (ix == 0, ix + 1 == count))
                        .on_click(cx.listener(move |b, _, window, cx| b.setup_choose(window, cx, |s| s.flow.choices.archive = ix)))
                }))
                .into_any_element()
        }
        Step::Habits => {
            let habits: Vec<_> = setup::habits(s.flow.client).collect();
            let count = habits.len();
            list()
                .children(habits.into_iter().enumerate().map(|(row, (ix, habit))| {
                    option(("setup-habit", ix), None, habit.title, habit.note, Mark::OnOff(c.habits[ix]), (row == 0, row + 1 == count))
                        .on_click(cx.listener(move |b, _, window, cx| b.setup_choose(window, cx, |s| s.flow.choices.habits[ix] ^= true)))
                }))
                .into_any_element()
        }
        Step::Privacy => div()
            .flex()
            .flex_col()
            .gap_4()
            .children(privacy::Group::ALL.into_iter().filter_map(|group| {
                let rows = b.privacy_rows(s.flow.client, group);
                let count = rows.len();
                (count > 0).then(|| {
                    labelled(
                        group.title(),
                        list().children(rows.into_iter().enumerate().map(|(row, (ix, choice))| {
                            option(("setup-privacy", ix), None, choice.name, choice.note, Mark::OnOff(c.privacy[ix]), (row == 0, row + 1 == count))
                                .on_click(cx.listener(move |b, _, window, cx| b.setup_choose(window, cx, |s| s.flow.choices.privacy[ix] ^= true)))
                        })),
                    )
                })
            }))
            .into_any_element(),
        Step::Source => {
            let installed = |source: Source| source != Source::Fresh && s.icons.get(source as usize).is_some_and(Option::is_some);
            let mut order = Source::ALL;
            order.sort_by_key(|source| (!installed(*source), *source == Source::Fresh));
            let grid = div().grid().grid_cols(4).gap_3().children(order.into_iter().map(|source| {
                let ix = source as usize;
                tile(("setup-source", ix), source.label(), source_logo(s, source, 36.), c.source == Some(source))
                    .on_click(cx.listener(move |b, _, window, cx| b.setup_choose(window, cx, |s| s.flow.choices.pick_source(source))))
            }));
            div()
                .flex()
                .flex_col()
                .gap_4()
                .child(grid)
                .children(c.source.map(|source| div().text_size(px(TEXT_SMALL)).text_color(Theme::accent_text()).child(source.style())))
                .into_any_element()
        }
        Step::Import => {
            let source = c.source.unwrap_or(Source::Fresh);
            import_scene::found(
                source,
                source_logo(s, source, 36.),
                button("setup-import", "Choose What to Import…", false)
                    .on_click(cx.listener(|b, _, window, cx| b.open_library(crate::library::Page::Import, None, window, cx))),
            )
        }
        Step::Tabs => choices(
            [
                (TabPlacement::Side, "In the sidebar", "Tabs run down the side, like Arc"),
                (TabPlacement::Top, "Across the top", "Tabs run along the top, like Chrome"),
            ],
            c.tabs,
            "setup-tabs",
            |s, v| s.flow.choices.tabs = v,
            cx,
        ),
        Step::Colour => colour_body(s, cx),
        Step::Design => choices(
            [
                (true, "Glass", if cfg!(target_os = "macos") { "Panels catch the light; the desktop shows through" } else { "Rounder, softer panels" }),
                (false, "Classic", "Flat and quiet"),
            ],
            c.glass,
            "setup-design",
            |s, v| s.flow.choices.glass = v,
            cx,
        ),
        Step::CtrlTab => choices(CtrlTab::ALL.map(|m| (m, m.label(), m.note())), c.ctrl_tab, "setup-ctrl-tab", |s, v| s.flow.choices.ctrl_tab = v, cx),
        Step::Frame => {
            use browser_core::frame::Preset;
            let preset = Preset::of(c.margin);
            let list = choices(Preset::ALL.map(|p| (p, p.label(), p.note())), preset, "setup-frame", |s, p: Preset| s.flow.choices.margin = p.margin(), cx);
            let value = s.flow.bar(Bar::Thickness);
            div()
                .flex()
                .flex_col()
                .gap_5()
                .child(list)
                .when(c.margin > 0, |d| d.child(labelled(&format!("Thickness · {} pt", c.margin), bar(s, Bar::Thickness, level_fill(value), cx))))
                .into_any_element()
        }
        Step::Search => list()
            .children(ENGINES.iter().enumerate().map(|(ix, engine)| {
                option(("setup-engine", ix), Some(engine_logo(b, ix, 22.)), engine.name, "", Mark::Radio(ix == c.engine), (ix == 0, ix + 1 == ENGINES.len()))
                    .on_click(cx.listener(move |b, _, window, cx| b.setup_choose(window, cx, |s| s.flow.choices.engine = ix)))
            }))
            .into_any_element(),
        Step::Shield => choices(
            ShieldLevel::ALL.map(|l| (l, setup::shield_label(l), setup::shield_note(l))),
            c.shield,
            "setup-shield",
            |s, v| s.flow.choices.shield = v,
            cx,
        ),
        Step::Apps => div()
            .grid()
            .grid_cols(4)
            .gap_3()
            .children(APPS.iter().enumerate().map(|(ix, (name, _, _))| {
                tile(("setup-app", ix), name, app_logo(b, s, ix, 36.), c.apps.contains(&ix))
                    .on_click(cx.listener(move |b, _, window, cx| b.setup_choose(window, cx, |s| s.flow.choices.toggle_app(ix))))
            }))
            .into_any_element(),
        Step::Ready => {
            let lines = c.summary(&s.flow.steps, |p| p.offered(s.flow.client) && b.privacy_shown(p));
            list()
                .children(lines.into_iter().enumerate().map(|(ix, line)| {
                    let (what, value) = line.split_once(": ").unwrap_or((line.as_str(), ""));
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .px(px(OPTION_PAD))
                        .min_h(px(40.))
                        .when(ix > 0, |d| d.border_t_1().border_color(Theme::separator()))
                        .child(icon(Icon::Check, 14., Theme::accent_text()))
                        .child(div().flex_1().text_color(Theme::muted()).child(what.to_owned()))
                        .child(one_line(div()).max_w(relative(0.6)).font_weight(FontWeight::MEDIUM).text_color(Theme::text()).child(value.to_owned()))
                }))
                .into_any_element()
        }
    }
}

fn choices<T: Copy + PartialEq + 'static, const N: usize>(
    choices: [(T, &'static str, &'static str); N],
    current: T,
    key: &'static str,
    set: fn(&mut Setup, T),
    cx: &mut Context<Browser>,
) -> AnyElement {
    list()
        .children(choices.into_iter().enumerate().map(|(ix, (value, title, note))| {
            option((key, ix), None, title, note, Mark::Radio(value == current), (ix == 0, ix + 1 == N))
                .on_click(cx.listener(move |b, _, window, cx| b.setup_choose(window, cx, |s| set(s, value))))
        }))
        .into_any_element()
}

fn colour_body(s: &Setup, cx: &mut Context<Browser>) -> AnyElement {
    let tint = s.flow.choices.tint.clone();
    let editing = s.flow.editing();
    let (hue, shade) = s.flow.hue_shade();
    let current = tint.as_ref().and_then(|t| t.colours.get(editing).copied());
    let swatches = div().flex().flex_wrap().gap_2().children(ui::theme::ACCENTS.iter().enumerate().map(|(ix, (name, colour))| {
        let colour = *colour;
        colour_dot(("setup-swatch", ix), rgb(colour), current == Some(colour), 24.)
            .tooltip(ui::controls::tooltip(*name, None))
            .on_click(cx.listener(move |b, _, window, cx| b.pick_swatch(colour, window, cx)))
    }));
    let hues: Vec<u32> = (0..=12).map(|i| setup::colour(i as f32 * 30., shade)).collect();
    let shades: Vec<u32> = (0..=4).map(|i| setup::colour(hue, i as f32 / 4.)).collect();
    let count = tint.as_ref().map_or(0, |t| t.colours.len());
    let colours_row = div()
        .flex()
        .items_center()
        .gap_2()
        .text_size(px(TEXT_SMALL))
        .text_color(Theme::muted())
        .child(format!("Colour {} of {count}", editing + 1))
        .children((0..count).map(|ix| {
            let colour = tint.as_ref().and_then(|t| t.colours.get(ix).copied()).unwrap_or(0);
            colour_dot(("setup-editing", ix), rgb(colour), ix == editing, 20.).on_click(cx.listener(move |b, _, _, cx| {
                if let Some(s) = &mut b.setup {
                    s.flow.edit_colour(ix);
                }
                cx.notify();
            }))
        }))
        .child(div().flex_1())
        .when(count == 1, |d| {
            d.child(
                button("setup-colour-add", "Add Colour", false).on_click(cx.listener(|b, _, window, cx| b.setup_act(window, cx, |s, t| s.flow.add_colour(t)))),
            )
        })
        .when(count == 2, |d| {
            d.child(
                button("setup-colour-remove", "Remove", false)
                    .on_click(cx.listener(|b, _, window, cx| b.setup_act(window, cx, |s, t| s.flow.remove_colour(t)))),
            )
        });
    let intensity = tint.as_ref().map_or(60, |t| t.intensity);
    let angle = tint.as_ref().map_or(135, |t| t.angle);
    let light = tint.as_ref().is_some_and(|t| t.light);
    let base = tint.as_ref().and_then(|t| t.colours.first().copied()).unwrap_or(0x8c8c8c);
    let direction = segmented("setup-angle").children(ANGLES.into_iter().enumerate().map(|(ix, (deg, arrow))| {
        segment(("setup-angle", ix), arrow, deg == angle)
            .on_click(cx.listener(move |b, _, window, cx| b.setup_choose(window, cx, |s| s.flow.choices.tint.get_or_insert_with(Tint::default).angle = deg)))
    }));
    let scheme = segmented("setup-scheme").children([(false, "Dark"), (true, "Light")].into_iter().enumerate().map(|(ix, (value, label))| {
        segment(("setup-scheme", ix), label, value == light)
            .on_click(cx.listener(move |b, _, window, cx| b.setup_choose(window, cx, |s| s.flow.choices.tint.get_or_insert_with(Tint::default).light = value)))
    }));
    let editor = group()
        .p_4()
        .gap_4()
        .when(count > 0, |d| d.child(colours_row))
        .child(labelled("Colour", bar(s, Bar::Hue, gradient_fill(&hues), cx)))
        .child(labelled("Shade", bar(s, Bar::Shade, gradient_fill(&shades), cx)))
        .child(labelled(&format!("Intensity · {intensity} %"), bar(s, Bar::Intensity, gradient_fill(&[0x3a3a3c, base]), cx)))
        .child(div().flex().flex_wrap().gap_6().child(labelled("Direction", direction)).child(labelled("Appearance", scheme)));
    div().flex().flex_col().gap_4().child(swatches).child(editor).into_any_element()
}

fn dots() -> gpui::Div {
    div().flex().flex_none().gap_1().children([0xff5f57u32, 0xfebc2e, 0x28c840].map(|c| div().size(px(7.)).rounded_full().bg(rgb(c))))
}

fn small(text: &str) -> gpui::Div {
    one_line(div().text_size(px(10.))).text_color(Theme::text()).child(text.to_owned())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PrivacySetter {
    Pref(crate::prefs::Pref),
    FilterUpdates,
}

fn privacy_setter(switch: browser_core::prefs::Switch) -> Option<PrivacySetter> {
    if switch == privacy::FILTER_UPDATES {
        return Some(PrivacySetter::FilterUpdates);
    }
    crate::prefs::Pref::ALL.into_iter().find(|p| p.key() == switch.key).map(PrivacySetter::Pref)
}

fn habit_on(c: &setup::Choices, switch: browser_core::prefs::Switch) -> bool {
    setup::HABITS.iter().position(|h| h.switch == switch).is_some_and(|ix| c.habits[ix])
}

/// A sample tab row; the last one sleeps and the first has news, as the habits show them.
fn sample_tab(c: &setup::Choices, ix: usize, active: bool) -> gpui::Div {
    use browser_core::prefs::{COMPACT, DIM_SLEEPING, UNREAD_DOTS};
    let title = SAMPLE_TABS[ix].0;
    let dim = !active && ix + 1 == SAMPLE_TABS.len() && habit_on(c, DIM_SLEEPING);
    let unread = !active && ix == 0 && habit_on(c, UNREAD_DOTS);
    div()
        .flex()
        .items_center()
        .gap_1p5()
        .px_1p5()
        .h(px(if habit_on(c, COMPACT) { 16. } else { 20. }))
        .rounded(px(5.))
        .when(active, |d| d.bg(Theme::selected()))
        .when(dim, |d| d.opacity(0.4))
        .child(sample_logo(ix, 12.))
        .child(small(title).when(!active, |d| d.text_color(Theme::muted())))
        .when(unread, |d| d.child(div().flex_1()).child(div().size(px(5.)).flex_none().rounded_full().bg(Theme::accent())))
}

fn bar_of(colour: u32, width: f32) -> gpui::Div {
    div().h(px(4.)).w(relative(width)).rounded_full().bg(rgb(colour))
}

/// The page of sample tab `tab` in its site's own colours: a document, an inbox, an issue list.
fn site(tab: usize) -> AnyElement {
    let head = |bg: u32, fg: u32| {
        div()
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .h(px(26.))
            .bg(rgb(bg))
            .child(sample_logo(tab, 14.))
            .child(div().text_size(px(10.)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(fg)).child(SAMPLE_TABS[tab].0))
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
            div()
                .flex_1()
                .flex()
                .flex_col()
                .bg(rgb(0xffffff))
                .child(head(0xf6f8fc, 0x202124))
                .children(mails.into_iter().map(|(from, colour, unread)| {
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_3()
                        .h(px(26.))
                        .border_b_1()
                        .border_color(rgb(0xf1f3f4))
                        .child(div().size(px(14.)).rounded_full().bg(rgb(colour)))
                        .child(div().w(px(64.)).text_size(px(9.)).when(unread, |d| d.font_weight(FontWeight::BOLD)).text_color(rgb(0x202124)).child(from))
                        .child(div().flex_1().child(bar_of(if unread { 0x5f6368 } else { 0xdadce0 }, 0.8)))
                }))
                .into_any_element()
        }
        2 => {
            let issues = [(0xf2c94c, 0.7), (0x5e6ad2, 0.55), (0x5e6ad2, 0.8), (0x4cb782, 0.6), (0x95a2b3, 0.5)];
            div()
                .flex_1()
                .flex()
                .flex_col()
                .bg(rgb(0x191a23))
                .child(head(0x1f2028, 0xe6e6eb))
                .children(issues.into_iter().enumerate().map(|(ix, (status, width))| {
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_3()
                        .h(px(24.))
                        .border_b_1()
                        .border_color(rgb(0x262733))
                        .child(div().text_size(px(8.)).text_color(rgb(0x858699)).child(format!("TRN-{}", 12 + ix)))
                        .child(div().size(px(9.)).rounded_full().border_2().border_color(rgb(status)))
                        .child(div().flex_1().child(bar_of(0x3c3d4a, width)))
                }))
                .into_any_element()
        }
        _ => div()
            .flex_1()
            .flex()
            .flex_col()
            .bg(rgb(0xf1f3f4))
            .child(head(0xffffff, 0x202124))
            .child(
                div().flex_1().flex().justify_center().pt_3().child(
                    div()
                        .w(relative(0.78))
                        .h_full()
                        .bg(rgb(0xffffff))
                        .shadow(Elevation::Popover.shadow())
                        .p_4()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(div().text_size(px(14.)).font_weight(FontWeight::BOLD).text_color(rgb(0x202124)).child(SAMPLE_TABS[1].0))
                        .child(div().text_size(px(9.)).text_color(rgb(0x5f6368)).child("Saturday · Lake Tarn"))
                        .child(bar_of(0xdadce0, 0.95))
                        .child(bar_of(0xdadce0, 0.85))
                        .child(bar_of(0xdadce0, 0.9))
                        .child(bar_of(0xdadce0, 0.6)),
                ),
            )
            .into_any_element(),
    }
}

/// Pinned apps the preview shows: the picked ones, else a few Tarn suggests.
fn shown_pins(c: &setup::Choices) -> Vec<usize> {
    let picked: Vec<usize> = c.apps.iter().copied().filter(|ix| *ix < APPS.len()).collect();
    if picked.is_empty() { vec![0, 1, 5] } else { picked }
}

fn tool(glyph: Icon) -> gpui::Svg {
    icon(glyph, 11., Theme::muted())
}

/// Tarn's window at a small scale, drawn from the setup's choices and the live theme: the same
/// toolbar, address field, raised pinned tiles, tab rows and space bar as the real one.
/// With no `active` tab it shows the start page.
fn mini_window(b: &Browser, s: &Setup, active: Option<usize>, overlay: Option<AnyElement>) -> gpui::Div {
    let c = &s.flow.choices;
    let margin = f32::from(c.margin) * 0.8;
    let radius = browser_core::frame::page_radius(c.margin, Theme::radius_group()) * 0.7;
    let page = div()
        .flex_1()
        .relative()
        .rounded(px(radius))
        .when(margin > 0., |d| d.border_1().border_color(Theme::hairline()))
        .overflow_hidden()
        .flex()
        .child(active.map_or_else(|| start_preview(b, s), site));
    let pins = shown_pins(c);
    let field = || {
        div()
            .h(px(22.))
            .px_2()
            .flex()
            .items_center()
            .gap_1p5()
            .rounded_full()
            .bg(Theme::control())
            .border_1()
            .border_color(Theme::hairline())
            .child(icon(Icon::Shield, 10., Theme::accent_text()))
            .child(small(active.map_or("Search or enter address", |ix| ["mail.google.com", "docs.google.com", "linear.app"][ix])).text_color(Theme::muted()))
    };
    let toolbar =
        || div().flex().items_center().gap_2().px_2().child(tool(Icon::Back)).child(tool(Icon::Forward)).child(tool(Icon::Reload)).child(field().flex_1());
    let pin = |ix: usize, size: f32| {
        div()
            .h(px(size))
            .rounded(px(Theme::radius_tile() * 0.6))
            .bg(Theme::raised())
            .border_1()
            .border_color(Theme::hairline())
            .flex()
            .items_center()
            .justify_center()
            .child(app_logo(b, s, ix, 14.))
    };
    let body = if c.tabs == TabPlacement::Top {
        let strip = div()
            .flex()
            .flex_1()
            .min_w_0()
            .gap_1()
            .children(pins.iter().take(4).map(|ix| pin(*ix, 22.).w(px(28.))))
            .children((0..SAMPLE_TABS.len()).map(|ix| sample_tab(c, ix, Some(ix) == active).w(px(92.))));
        div()
            .flex_1()
            .flex()
            .flex_col()
            .gap_1p5()
            .child(div().flex().items_center().gap_2().px_2().child(dots()).child(strip))
            .child(toolbar())
            .child(div().flex_1().flex().p(px(margin)).pt_0().child(page))
    } else {
        let sidebar = div()
            .w(px(140.))
            .flex_none()
            .flex()
            .flex_col()
            .gap_1p5()
            .p_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(dots())
                    .child(tool(Icon::Sidebar))
                    .child(div().flex_1())
                    .when(c.address_in_sidebar, |d| d.child(tool(Icon::Back)).child(tool(Icon::Forward)).child(tool(Icon::Reload))),
            )
            .when(c.address_in_sidebar, |d| d.child(field()))
            .child(div().grid().grid_cols(3).gap_1().pt_1().children(pins.iter().take(6).map(|ix| pin(*ix, 26.))))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .px_1p5()
                    .h(px(20.))
                    .child(icon(Icon::Plus, 10., Theme::muted()))
                    .child(small("New tab").text_color(Theme::muted())),
            )
            .children((0..SAMPLE_TABS.len()).map(|ix| sample_tab(c, ix, Some(ix) == active)))
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .items_center()
                    .px_1()
                    .child(icon(Icon::Download, 10., Theme::muted()))
                    .child(div().flex_1().flex().justify_center().child(small("Home").font_weight(FontWeight::SEMIBOLD)))
                    .child(
                        div()
                            .size(px(14.))
                            .rounded_full()
                            .bg(Theme::control())
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(8.))
                            .text_color(Theme::text())
                            .child("P"),
                    ),
            );
        let main = div().flex_1().flex().flex_col().gap_1p5().when(!c.address_in_sidebar, |d| d.child(toolbar().pl_0().pr(px(margin.max(8.)))));
        div()
            .flex_1()
            .flex()
            .child(sidebar)
            .child(main.child(div().flex_1().flex().p(px(margin)).pl(px(margin.min(4.))).when(!c.address_in_sidebar, |d| d.pt_0()).child(page)))
    };
    div()
        .w(px(470.))
        .h(px(320.))
        .flex()
        .flex_col()
        .pt_2()
        .rounded(px(Theme::radius_card()))
        .bg(Theme::backdrop())
        .border_1()
        .border_color(Theme::ring())
        .shadow(floating())
        .overflow_hidden()
        .relative()
        .child(ui::controls::lit_top(Theme::radius_card() - 1., Theme::lit()))
        .child(body)
        .children(overlay)
}

/// The start page at a small scale: the mark, the pinned apps and recent pages.
fn start_preview(b: &Browser, s: &Setup) -> AnyElement {
    let tiles = shown_pins(&s.flow.choices).into_iter().take(8).map(|ix| {
        div()
            .size(px(34.))
            .rounded(px(Theme::radius_tile() * 0.6))
            .bg(Theme::raised())
            .border_1()
            .border_color(Theme::hairline())
            .flex()
            .items_center()
            .justify_center()
            .child(app_logo(b, s, ix, 18.))
    });
    let recent = (0..SAMPLE_TABS.len())
        .map(|ix| div().flex().items_center().gap_1p5().child(sample_logo(ix, 10.)).child(small(SAMPLE_TABS[ix].0).text_color(Theme::muted())));
    div()
        .flex_1()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_3()
        .bg(Theme::page())
        .child(mark(28.))
        .child(div().flex().flex_wrap().justify_center().gap_2().max_w(px(180.)).children(tiles))
        .child(div().flex().flex_col().gap_1().w(px(160.)).children(recent))
        .into_any_element()
}

/// The command bar over the page, ready for a search or an address.
fn command_overlay() -> AnyElement {
    let row = |glyph: Icon, text: &'static str, selected: bool| {
        div().flex().items_center().gap_2().px_2().h(px(22.)).rounded(px(5.)).when(selected, |d| d.bg(Theme::selected())).child(tool(glyph)).child(small(text))
    };
    let field = div()
        .flex()
        .items_center()
        .gap_2()
        .px_2()
        .h(px(28.))
        .child(icon(Icon::Search, 12., Theme::muted()))
        .child(div().w(px(1.5)).h(px(13.)).bg(Theme::accent()))
        .child(small("Search or enter address").text_color(Theme::muted()));
    div()
        .absolute()
        .inset_0()
        .bg(Theme::scrim(0.35))
        .flex()
        .justify_center()
        .pt(px(64.))
        .child(
            div()
                .w(px(300.))
                .h(px(108.))
                .flex()
                .flex_col()
                .gap_1()
                .p_2()
                .rounded(px(Theme::radius_panel()))
                .bg(alpha(Theme::panel(), 0.96))
                .border_1()
                .border_color(Theme::surface_edge())
                .shadow(Elevation::Floating.shadow())
                .child(field)
                .child(div().h(px(1.)).bg(Theme::separator()))
                .child(row(Icon::Search, "weekend trip ideas", true))
                .child(row(Icon::Globe, "docs.google.com", false)),
        )
        .into_any_element()
}

/// The recent-tabs switcher as Tarn shows it: a still of each tab with its icon, the chosen one
/// ringed, over a dimmed window.
fn switcher_overlay() -> AnyElement {
    let card = |ix: usize| {
        let title = SAMPLE_TABS[ix].0;
        let selected = ix == 1;
        let still = div()
            .relative()
            .w(px(112.))
            .h(px(72.))
            .rounded(px(8.))
            .overflow_hidden()
            .border_1()
            .border_color(alpha(Theme::text(), 0.12))
            .flex()
            .child(site(ix))
            .child(div().absolute().left(px(5.)).bottom(px(5.)).p(px(2.)).rounded(px(5.)).bg(Theme::surface()).child(sample_logo(ix, 14.)));
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap_1()
            .when(!selected, |d| d.opacity(0.8))
            .child(div().p(px(3.)).rounded(px(11.)).border_2().border_color(if selected { Theme::accent() } else { alpha(Theme::accent(), 0.) }).child(still))
            .child(small(title).when(selected, |d| d.font_weight(FontWeight::SEMIBOLD)))
    };
    div()
        .absolute()
        .inset_0()
        .bg(Theme::scrim(0.35))
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .flex()
                .gap_2()
                .p_3()
                .rounded(px(Theme::radius_panel()))
                .bg(alpha(Theme::panel(), 0.92))
                .border_1()
                .border_color(Theme::surface_edge())
                .shadow(Elevation::Floating.shadow())
                .children((0..SAMPLE_TABS.len()).map(card)),
        )
        .into_any_element()
}

fn keycap(text: &str) -> gpui::Div {
    div()
        .px_2()
        .py_0p5()
        .rounded(px(6.))
        .bg(Theme::panel())
        .border_1()
        .border_color(Theme::surface_edge())
        .shadow(Elevation::Popover.shadow())
        .text_size(px(TEXT_SMALL))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(Theme::text())
        .child(text.to_owned())
}

fn mark(size: f32) -> gpui::Img {
    crate::content::MARK_IMAGE.clone().map_or_else(|| gpui::img(ui::icon::MARK), gpui::img).size(px(size)).flex_none()
}

fn pill(text: impl Into<gpui::SharedString>) -> gpui::Div {
    div()
        .px_3()
        .py_1()
        .rounded_full()
        .bg(Theme::control())
        .text_size(px(TEXT_SMALL))
        .font_weight(FontWeight::MEDIUM)
        .text_color(Theme::text())
        .child(text.into())
}

fn caption(text: impl Into<gpui::SharedString>) -> gpui::Div {
    div().text_size(px(TEXT_SMALL)).text_color(Theme::muted()).child(text.into())
}

/// Runs `step` over and over while the element shows; reduced motion keeps it still.
fn looping<E: IntoElement + 'static>(element: E, id: impl Into<ElementId>, reduce: bool, step: impl Fn(E, f32) -> E + 'static) -> AnyElement {
    if reduce {
        return element.into_any_element();
    }
    element.with_animation(id, Animation::new(LOOP).repeat(), step).into_any_element()
}

/// A soft light behind the preview's subject: rings of the accent, faintest outside.
fn glow(size: f32) -> gpui::Div {
    let ring = |scale: f32, a: f32| div().size(px(size * scale)).rounded_full().bg(alpha(Theme::accent(), a)).flex().items_center().justify_center();
    div()
        .absolute()
        .top(relative(0.3))
        .left(relative(0.5))
        .mt(px(-size / 2.))
        .ml(px(-size / 2.))
        .child(ring(1., 0.04).child(ring(0.72, 0.05).child(ring(0.46, 0.07))))
}

/// The light the main button gives off, in the accent.
fn accent_glow() -> Vec<gpui::BoxShadow> {
    vec![gpui::BoxShadow { color: alpha(Theme::accent(), 0.45).into(), offset: gpui::point(px(0.), px(4.)), blur_radius: px(12.), spread_radius: px(-2.) }]
}

/// The main button's sheen: white fading down from its top.
fn sheen() -> gpui::Div {
    let white = |a: f32| Rgba { r: 1., g: 1., b: 1., a };
    div().absolute().inset_0().rounded_full().bg(linear_gradient(180., linear_color_stop(white(0.14), 0.), linear_color_stop(white(0.), 1.)))
}

/// The soft shadow the preview card floats on: deep in the dark, light in the light.
fn floating() -> Vec<gpui::BoxShadow> {
    let shadow = |colour: Rgba, y: f32, blur: f32, spread: f32| gpui::BoxShadow {
        color: colour.into(),
        offset: gpui::point(px(0.), px(y)),
        blur_radius: px(blur),
        spread_radius: px(spread),
    };
    let black = |a: f32| Rgba { r: 0., g: 0., b: 0., a };
    if Theme::is_light() {
        vec![shadow(Rgba { r: 20. / 255., g: 40. / 255., b: 70. / 255., a: 0.22 }, 22., 44., -10.)]
    } else {
        vec![shadow(black(0.18), 2., 6., 0.), shadow(black(0.55), 22., 48., -10.)]
    }
}

fn stage(subject: impl IntoElement) -> gpui::Div {
    div().relative().flex().flex_col().items_center().gap_5().child(subject)
}

/// Where you come from, a trail of light, and Tarn.
fn from_to(s: &Setup, source: Option<Source>, reduce: bool) -> AnyElement {
    let trail = div().flex().items_center().children((0..9usize).map(|ix| {
        let dot = div().size(px(6.)).rounded_full().bg(Theme::accent_text()).opacity(0.5);
        div().size(px(14.)).flex().items_center().justify_center().child(looping(dot, ("setup-trail", ix), reduce, move |e, t| {
            let lit = (1. - ((t - ix as f32 / 12.).rem_euclid(1.) * 4.)).max(0.);
            e.opacity(0.2 + 0.8 * lit).size(px(5. + 3. * lit))
        }))
    }));
    let from = source.map(|source| {
        let key = Source::ALL.iter().position(|x| *x == source).unwrap_or(0);
        let logo = div().rounded(px(22.)).shadow(Elevation::Page.shadow()).child(source_logo(s, source, 88.));
        animate(logo, ("setup-from", key), Duration::from_millis(520), reduce, |e, t| e.opacity(t).relative().left(px((1. - t) * -36.)))
    });
    let tarn = div().rounded(px(24.)).shadow(Elevation::Page.shadow()).child(mark(96.));
    div()
        .flex()
        .items_center()
        .gap_3()
        .children(from.map(|from| div().flex().items_center().gap_3().child(from).child(trail)))
        .child(looping(tarn, "setup-tarn", reduce, |e, t| e.relative().top(px((t * std::f32::consts::TAU).sin() * 3.))))
        .into_any_element()
}

/// Runs `step` over a long `period`, for slow motion like orbits; reduced motion keeps it still.
fn drift<E: IntoElement + 'static>(element: E, id: impl Into<ElementId>, period: Duration, reduce: bool, step: impl Fn(E, f32) -> E + 'static) -> AnyElement {
    if reduce {
        return step(element, 0.).into_any_element();
    }
    element.with_animation(id, Animation::new(period).repeat(), step).into_any_element()
}

/// A logo on a raised glass tile, so logos of every shape sit alike.
fn chip(logo: AnyElement, size: f32) -> gpui::Div {
    div()
        .size(px(size))
        .rounded(px(size * 0.3))
        .bg(Theme::panel())
        .border_1()
        .border_color(Theme::surface_edge())
        .shadow(Elevation::Floating.shadow())
        .flex()
        .items_center()
        .justify_center()
        .child(logo)
}

/// Tarn's lake at the centre and the browsers and sites you use on two rings around it, turning
/// slowly in opposite directions.
fn constellation(b: &Browser, s: &Setup, reduce: bool) -> AnyElement {
    const SIZE: f32 = 400.;
    const C: f32 = SIZE / 2.;
    let ring = |radius: f32| {
        div().absolute().left(px(C - radius)).top(px(C - radius)).size(px(radius * 2.)).rounded_full().border_1().border_color(alpha(Theme::text(), 0.07))
    };
    let orbit = |id: (&'static str, usize), tile: gpui::Div, size: f32, radius: f32, start: f32, turn: f32, period: u64| {
        drift(div().absolute().child(tile), id, Duration::from_secs(period), reduce, move |e, t| {
            let angle = (start + turn * t * 360.).to_radians();
            e.left(px(C + angle.cos() * radius - size / 2.)).top(px(C + angle.sin() * radius - size / 2.))
        })
    };
    let browsers: Vec<Source> = Source::ALL.into_iter().filter(|s| *s != Source::Fresh).collect();
    let count = browsers.len() as f32;
    let outer = browsers
        .into_iter()
        .enumerate()
        .map(|(ix, source)| orbit(("setup-outer", ix), chip(source_logo(s, source, 34.), 54.), 54., 168., -90. + ix as f32 * 360. / count, 1., 120));
    let inner = [0usize, 7, 5, 10, 11, 3]
        .into_iter()
        .enumerate()
        .map(|(ix, app)| orbit(("setup-inner", ix), chip(app_logo(b, s, app, 20.), 36.), 36., 104., -60. + ix as f32 * 60., -1., 90));
    let lake = |size: f32, a: f32| div().absolute().left(px(C - size / 2.)).top(px(C - size / 2.)).size(px(size)).rounded_full().bg(alpha(rgb(LAKE), a));
    let centre = drift(
        div().absolute().left(px(C - 48.)).top(px(C - 48.)).rounded(px(24.)).shadow(Elevation::Page.shadow()).child(mark(96.)),
        "setup-centre",
        LOOP,
        reduce,
        |e, t| e.top(px(C - 48. + (t * std::f32::consts::TAU).sin() * 3.)),
    );
    div()
        .relative()
        .size(px(SIZE))
        .child(lake(220., 0.05))
        .child(lake(150., 0.07))
        .child(ring(168.))
        .child(ring(104.))
        .children(inner)
        .children(outer)
        .child(centre)
        .into_any_element()
}

/// The mark's parts as images, back to front: mountains, ridge, foreground and lake, each drawn
/// where it sits in the mark; `None` when the mark could not be drawn.
type IntroLayers = Option<Arc<[Arc<gpui::RenderImage>; 4]>>;
static PRERENDER: std::sync::Mutex<Option<std::thread::JoinHandle<IntroLayers>>> = std::sync::Mutex::new(None);

/// Lets go of a launch render nobody took, when the intro did not play after all.
pub(crate) fn drop_prerender() {
    drop(PRERENDER.lock().ok().and_then(|mut p| p.take()));
}

/// Starts rendering the mark's parts at launch, before any window opens, when the intro is due.
pub(crate) fn prerender_intro_layers() {
    if let Ok(mut pending) = PRERENDER.lock() {
        *pending = Some(std::thread::spawn(|| render_layers().map(Arc::new)));
    }
}
const LAYER_SIDE: u32 = 1600;

fn mark_parts(svg: &str) -> Option<Vec<resvg::usvg::Group>> {
    let tree = resvg::usvg::Tree::from_str(svg, &resvg::usvg::Options::default()).ok()?;
    // The parts are the groups beside the mark's background, inside its app-icon clip.
    fn find(group: &resvg::usvg::Group) -> Option<Vec<resvg::usvg::Group>> {
        let parts: Vec<resvg::usvg::Group> =
            group.children().iter().filter_map(|n| if let resvg::usvg::Node::Group(g) = n { Some((**g).clone()) } else { None }).collect();
        if parts.len() == 4 && matches!(group.children().first(), Some(resvg::usvg::Node::Path(_))) {
            return Some(parts);
        }
        group.children().iter().find_map(|n| if let resvg::usvg::Node::Group(g) = n { find(g) } else { None })
    }
    find(tree.root())
}

fn render_layers() -> Option<[Arc<gpui::RenderImage>; 4]> {
    use gpui::AssetSource;
    let svg = ui::icon::Assets.load(ui::icon::MARK).ok()??;
    let parts = mark_parts(std::str::from_utf8(&svg).ok()?)?;
    let scale = LAYER_SIDE as f32 / 1024.;
    let render = |part: &resvg::usvg::Group| {
        let node = resvg::usvg::Node::Group(Box::new(part.clone()));
        let bbox = node.abs_layer_bounding_box()?;
        let mut pixmap = resvg::tiny_skia::Pixmap::new(LAYER_SIDE, LAYER_SIDE)?;
        let transform = resvg::tiny_skia::Transform::from_scale(scale, scale).pre_translate(bbox.x(), bbox.y());
        resvg::render_node(&node, transform, &mut pixmap.as_mut())?;
        Some(pixmap)
    };
    let pixmaps: Vec<Option<resvg::tiny_skia::Pixmap>> = std::thread::scope(|scope| {
        parts.iter().map(|part| scope.spawn(move || render(part))).collect::<Vec<_>>().into_iter().map(|h| h.join().ok().flatten()).collect()
    });
    let images: Option<Vec<Arc<gpui::RenderImage>>> = pixmaps.into_iter().map(|p| crate::content::pixmap_image(p?)).collect();
    images?.try_into().ok()
}

/// The first-launch dive over the whole window, as `browser_core::onboarding::dive` choreographs it.
fn intro(size: gpui::Size<Pixels>, parts: IntroLayers) -> AnyElement {
    let (w, h) = (f32::from(size.width), f32::from(size.height));
    let white = |a: f32| alpha(rgb(0xffffff), a);
    let mark_layers = [Layer::Mountains, Layer::Ridge, Layer::Front, Layer::Lake].into_iter().enumerate().filter_map(|(ix, layer)| {
        let image = parts.as_ref()?[ix].clone();
        Some(animate_linear_once(div().absolute().child(gpui::img(image).size_full()), ("setup-dive-mark", ix), move |e, t| {
            let p = dive::pose(layer, t);
            let (side, lake_x, lake_y) = dive::place(w, h, t);
            let shown = side * p.scale;
            e.opacity(p.opacity).left(px(lake_x - dive::FOCUS.0 * shown + p.x * side)).top(px(lake_y - dive::FOCUS.1 * shown + p.y * side)).size(px(shown))
        }))
    });
    let water = animate_linear_once(div().absolute().inset_0(), "setup-dive-water", |e, t| {
        let [top, bottom] = dive::water(t);
        e.opacity(dive::pose(Layer::Water, t).opacity).bg(linear_gradient(180., linear_color_stop(rgb(top), 0.), linear_color_stop(rgb(bottom), 1.)))
    });
    let half = |angle: f32| div().flex_1().w_full().bg(linear_gradient(angle, linear_color_stop(white(0.), 0.), linear_color_stop(white(0.75), 1.)));
    let surface = animate_linear_once(
        div().absolute().left_0().right_0().h(px(h * 0.3)).flex().flex_col().child(half(180.)).child(half(0.)),
        "setup-dive-surface",
        move |e, t| {
            let p = dive::pose(Layer::Surface, t);
            e.opacity(p.opacity).top(px(h * p.y - h * 0.15))
        },
    );
    let glow = animate_linear_once(
        div().absolute().left_0().right_0().h(px(h * 0.7)).bg(linear_gradient(180., linear_color_stop(white(0.32), 0.), linear_color_stop(white(0.), 1.))),
        "setup-dive-glow",
        move |e, t| {
            let p = dive::pose(Layer::Glow, t);
            e.opacity(p.opacity).top(px(h * (p.y + 0.12)))
        },
    );
    let motes = (0..dive::MOTES).map(move |ix| {
        let (x, y, d) = dive::spot(Layer::Mote(ix));
        animate_linear_once(div().absolute().size(px(d)).rounded_full().bg(white(1.)).left(px(x * w)), ("setup-dive-mote", ix), move |e, t| {
            let p = dive::pose(Layer::Mote(ix), t);
            e.opacity(p.opacity).top(px((y + p.y) * h))
        })
    });
    let line = animate_linear_once(
        div().absolute().left_0().right_0().flex().justify_center().font_family("Georgia").text_size(px(34.)).text_color(white(0.94)).child(dive::LINE),
        "setup-dive-line",
        move |e, t| {
            let p = dive::pose(Layer::Line, t);
            e.opacity(p.opacity).top(px(h * (0.46 + p.y)))
        },
    );
    let fade_in = |a: f32| linear_gradient(90., linear_color_stop(white(0.), 0.), linear_color_stop(white(a), 1.));
    let trail = animate_linear_once(
        div()
            .absolute()
            .left(px(w * 0.06))
            .bottom(px(h * 0.12))
            .h(px(8.))
            .flex()
            .items_center()
            .child(div().absolute().left_0().right_0().h(px(8.)).rounded_full().bg(fade_in(0.12)))
            .child(div().absolute().left_0().right_0().h(px(2.)).rounded_full().bg(fade_in(0.9))),
        "setup-dive-trail",
        move |e, t| {
            let p = dive::pose(Layer::Trail, t);
            e.opacity(p.opacity).w(px(w * 0.6 * p.scale))
        },
    );
    let hint = animate_linear_once(
        div().absolute().bottom_6().left_0().right_0().flex().justify_center().text_size(px(TEXT_SMALL)).child("Press any key to skip"),
        "setup-dive-hint",
        move |e, t| {
            let p = dive::pose(Layer::Hint, t);
            let deep = dive::pose(Layer::Water, t).opacity > 0.5;
            e.opacity(p.opacity).text_color(if deep { white(0.7) } else { alpha(rgb(0x5b6478), 1.) })
        },
    );
    let veil = div()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .bg(rgb(dive::SKY))
        .children(mark_layers)
        .child(water)
        .child(glow)
        .children(motes)
        .child(surface)
        .child(line)
        .child(trail)
        .child(hint);
    animate_linear_once(veil, "setup-dive", |e, t| e.opacity(dive::pose(Layer::Veil, t).opacity))
}

fn animate_linear_once<E: IntoElement + 'static>(element: E, id: impl Into<ElementId>, step: impl Fn(E, f32) -> E + 'static) -> AnyElement {
    ui::motion::animate_linear(element, id, dive::DURATION, false, step)
}

/// Rings that keep spreading out from the shield, as if it pushed trackers away.
fn shield_rings(reduce: bool) -> gpui::Div {
    let core = div()
        .size(px(116.))
        .rounded_full()
        .bg(Theme::accent_soft())
        .border_1()
        .border_color(alpha(Theme::accent(), 0.6))
        .shadow(Elevation::Page.shadow())
        .flex()
        .items_center()
        .justify_center()
        .child(icon(Icon::Shield, 56., Theme::accent_text()));
    let rings = (0..3usize).map(move |ix| {
        let ring = div().absolute().rounded_full().border_1().border_color(alpha(Theme::accent_text(), 0.)).top(relative(0.5)).left(relative(0.5));
        looping(ring, ("setup-ring", ix), reduce, move |e, t| {
            let p = (t + ix as f32 / 3.).rem_euclid(1.);
            let size = 116. + p * 200.;
            e.size(px(size)).mt(px(-size / 2.)).ml(px(-size / 2.)).border_color(alpha(Theme::accent_text(), 0.45 * (1. - p)))
        })
    });
    div().relative().size(px(116.)).children(rings).child(core)
}

fn preview(b: &Browser, s: &Setup, reduce: bool) -> AnyElement {
    let c = &s.flow.choices;
    let centre = div().flex().flex_col().items_center().gap_4();
    match s.flow.step() {
        Step::Welcome => {
            let words = div()
                .flex()
                .flex_col()
                .items_center()
                .gap_3()
                .child(heading("Welcome to Tarn", 30.).font_weight(FontWeight::SEMIBOLD))
                .child(pill(c.pace.label()));
            stage(centre.gap_8().child(constellation(b, s, reduce)).child(pop_in(words, ("setup-pace-title", c.pace as usize), reduce))).into_any_element()
        }
        Step::Address => centre
            .child(mini_window(b, s, Some(1), None))
            .child(pill(if c.address_in_sidebar { "Address in the sidebar" } else { "Address above the page" }))
            .into_any_element(),
        Step::NewTab => {
            let (active, overlay) = if c.start_page { (None, None) } else { (Some(1), Some(command_overlay())) };
            let label = format!("New tab · {}", browser_core::onboarding::new_tab_label(c.start_page));
            centre.child(mini_window(b, s, active, overlay)).child(pill(label)).into_any_element()
        }
        Step::Archive => {
            let label = match c.archive {
                0 => "Tabs stay until you close them".to_owned(),
                ix => format!("Unused for {} · then Archived Tabs", setup::archive_label(ix)),
            };
            centre
                .child(mini_window(b, s, Some(1), None))
                .child(div().flex().items_center().gap_2().child(icon(Icon::Archive, 14., Theme::accent_text())).child(pill(label)))
                .into_any_element()
        }
        Step::Habits => {
            let habits: Vec<_> = setup::habits(s.flow.client).collect();
            let on = habits.iter().filter(|(ix, _)| c.habits[*ix]).count();
            centre.child(mini_window(b, s, Some(1), None)).child(pill(format!("{on} of {} on", habits.len()))).into_any_element()
        }
        Step::Source => {
            let title = Source::heading(c.source);
            let words = div()
                .flex()
                .flex_col()
                .items_center()
                .gap_3()
                .child(heading(&title, 30.).font_weight(FontWeight::SEMIBOLD))
                .child(pill(c.source.map_or_else(|| "Private by default".to_owned(), Source::style)));
            stage(
                centre
                    .gap_8()
                    .child(if Source::browser(c.source).is_some() { from_to(s, c.source, reduce) } else { constellation(b, s, reduce) })
                    .child(pop_in(words, ("setup-from-title", c.source.map_or(9, |x| x as usize)), reduce)),
            )
            .into_any_element()
        }
        Step::Import => {
            let icons = s.pages.iter().map(|url| b.favicon(url)).collect();
            stage(centre.gap_6().child(import_scene::stage(c.source.unwrap_or(Source::Fresh), icons, reduce)).child(caption("Read from this device only")))
                .into_any_element()
        }
        Step::CtrlTab => {
            let (overlay, active) = match c.ctrl_tab {
                CtrlTab::Recent => (switcher_overlay(), 0),
                CtrlTab::Step => (
                    div()
                        .absolute()
                        .bottom(px(12.))
                        .right(px(12.))
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(keycap(setup::CTRL_TAB))
                        .child(caption("next tab"))
                        .into_any_element(),
                    1,
                ),
            };
            centre.child(mini_window(b, s, Some(active), Some(overlay))).child(pill(format!("{} · {}", setup::CTRL_TAB, c.ctrl_tab.label()))).into_any_element()
        }
        Step::Search => {
            let engine = ENGINES.get(c.engine).unwrap_or(&ENGINES[0]).name;
            let field = div()
                .w(px(420.))
                .h(px(52.))
                .px_4()
                .flex()
                .items_center()
                .gap_3()
                .rounded_full()
                .bg(Theme::panel_row())
                .border_1()
                .border_color(Theme::surface_edge())
                .shadow(Elevation::Page.shadow())
                .child(engine_logo(b, c.engine, 22.))
                .child(div().flex_1().text_color(Theme::muted()).child(format!("Search with {engine}")))
                .child(icon(Icon::Search, 16., Theme::faint()));
            stage(centre.child(pop_in(field, ("setup-engine-field", c.engine), reduce)).child(caption("Nothing is sent until you search"))).into_any_element()
        }
        Step::Shield => {
            let key = ShieldLevel::ALL.iter().position(|l| *l == c.shield).unwrap_or(0);
            let rows = group().w(px(340.)).p_3().gap_2().children(setup::shield_rows(c.shield).into_iter().enumerate().map(|(ix, (what, on))| {
                stagger_in(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .text_size(px(TEXT_SMALL))
                        .text_color(if on { Theme::text() } else { Theme::faint() })
                        .child(if on {
                            icon(Icon::Check, 14., Theme::accent_text()).into_any_element()
                        } else {
                            div().w(px(14.)).child("–").into_any_element()
                        })
                        .child(what),
                    ("setup-shield-row", key * 8 + ix),
                    ix,
                    reduce,
                )
            }));
            centre
                .gap_6()
                .child(shield_rings(reduce))
                .child(div().flex().flex_col().items_center().gap_1().child(heading(setup::shield_label(c.shield), 26.).font_weight(FontWeight::SEMIBOLD)))
                .child(rows)
                .into_any_element()
        }
        Step::Privacy => {
            let shown: Vec<_> = privacy::Group::ALL.into_iter().flat_map(|group| b.privacy_rows(s.flow.client, group)).collect();
            let on = shown.iter().filter(|(ix, _)| c.privacy[*ix]).count();
            let rows = group().w(px(340.)).p_3().gap_2().children(shown.iter().map(|(ix, choice)| {
                let on = c.privacy[*ix];
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_size(px(TEXT_SMALL))
                    .text_color(if on { Theme::text() } else { Theme::faint() })
                    .child(if on { icon(Icon::Check, 14., Theme::accent_text()).into_any_element() } else { div().w(px(14.)).child("–").into_any_element() })
                    .child(choice.name)
            }));
            centre.gap_6().child(rows).child(pill(format!("{on} of {} on", shown.len()))).into_any_element()
        }
        Step::Apps => centre
            .child(mini_window(b, s, Some(0), None))
            .child(pill(match c.apps.len() {
                0 => "Pick apps to pin".to_owned(),
                n => format!("{n} pinned · asleep until you open them"),
            }))
            .into_any_element(),
        Step::Ready => stage(
            centre
                .gap_6()
                .child(mini_window(b, s, Some(1), None))
                .child(div().flex().items_center().gap_3().child(mark(28.)).child(heading("Ready when you are", 20.))),
        )
        .into_any_element(),
        Step::Tabs | Step::Colour | Step::Design | Step::Frame => {
            let label = match s.flow.step() {
                Step::Tabs => if c.tabs == TabPlacement::Top { "Tabs across the top" } else { "Tabs in the sidebar" }.to_owned(),
                Step::Design => if c.glass { "Glass" } else { "Classic" }.to_owned(),
                Step::Frame => format!("{} · {} pt", browser_core::frame::Preset::of(c.margin).label(), c.margin),
                _ => c.tint.as_ref().map_or("Theme colours", |_| browser_core::theme_library::YOUR_COLOURS_NAME).to_owned(),
            };
            centre.child(mini_window(b, s, Some(1), None)).child(pill(label)).into_any_element()
        }
    }
}

/// One segment per step. When the number of steps changes (Quick start or Every detail) the
/// segments ripple in afresh from the left, and the current step's segment fills as it opens.
fn progress_bar(s: &Setup, reduce: bool) -> gpui::Div {
    let count = s.flow.steps.len();
    let at = s.flow.at;
    div().flex().gap_1().w_full().children((0..count).map(move |ix| {
        let lead = ix as f32 / count.max(1) as f32 * 0.55;
        let track = div().relative().flex_1().h(px(4.)).rounded_full().overflow_hidden().bg(if ix < at {
            alpha(Theme::accent(), 0.55)
        } else {
            alpha(Theme::text(), 0.12)
        });
        let track = if ix == at {
            track.child(ui::motion::animate(
                div().absolute().top_0().left_0().h_full().w_full().bg(Theme::accent()),
                ("setup-progress-fill", at),
                STEP_FADE,
                reduce,
                |e, t| e.w(relative(t)),
            ))
        } else {
            track
        };
        ui::motion::animate_linear(track, ("setup-progress", count * 64 + ix), STEP_FADE * 2, reduce, move |e, t| {
            let p = ui::motion::phase(t, lead, lead + 0.45);
            e.opacity(p).mt(px((1. - p) * 3.))
        })
    }))
}

/// The questions column's side and bottom padding, which the footer band reaches across.
const QUESTIONS_X: f32 = 40.;
const QUESTIONS_BOTTOM: f32 = 24.;

/// How long a step takes to fade in.
const STEP_FADE: Duration = Duration::from_millis(360);

/// The way a step and its preview come in: a slow fade with a short rise.
fn step_in<E: Styled + IntoElement + 'static>(element: E, id: impl Into<ElementId>, reduce: bool) -> AnyElement {
    ui::motion::animate(element, id, STEP_FADE, reduce, |e, t| e.opacity(t).relative().top(px((1. - t) * 10.)))
}

/// What the next step asks, readable below the current one, so the column is never empty.
fn up_next(step: Step) -> gpui::Div {
    div()
        .opacity(0.75)
        .pt_10()
        .flex()
        .flex_col()
        .gap_1()
        .child(div().text_size(px(TEXT_SMALL)).font_weight(FontWeight::SEMIBOLD).text_color(Theme::faint()).child("Up next"))
        .child(heading(step.title(), 20.).text_color(Theme::muted()))
        .child(div().text_size(px(TEXT_SMALL)).text_color(Theme::faint()).child(step.note()))
}

/// The setup card in place of the start page while setup runs: the questions on the left, a
/// preview drawn from the choices on the right, and the window around both follows live.
/// Opening a tab leaves setup waiting until the start page shows again.
pub(crate) fn render(b: &Browser, cx: &mut Context<Browser>) -> Option<AnyElement> {
    let s = b.setup.as_ref().filter(|_| b.setup_shown())?;
    let reduce = ui::motion::reduced();
    let step = s.flow.step();
    let windows_keys = cfg!(windows);
    let last = s.flow.last();
    let primary = match step {
        Step::Apps => setup::pin_label(s.flow.choices.apps.len()),
        _ if last => "Start Browsing".to_owned(),
        _ => "Continue".to_owned(),
    };
    let header = div()
        .flex()
        .flex_col()
        .gap_3()
        .child(
            div()
                .flex()
                .items_center()
                .child(div().flex_1().text_size(px(TEXT_SMALL)).text_color(Theme::faint()).child(format!("Step {} of {}", s.flow.at + 1, s.flow.steps.len())))
                .child(
                    ui::controls::icon_button("setup-close", Icon::Close, true)
                        .tooltip(ui::controls::tooltip("Close Setup", Some("Esc".into())))
                        .on_click(cx.listener(|b, _, window, cx| b.finish_setup(window, cx))),
                ),
        )
        .child(progress_bar(s, reduce));
    let content = div()
        .flex()
        .flex_col()
        .gap_2()
        .child(heading(step.title(), 28.).font_weight(FontWeight::SEMIBOLD))
        .child(div().text_color(Theme::muted()).pb_5().child(step.note()))
        .child(body(b, s, step, cx))
        .children(s.error.clone().map(|e| div().pt_2().text_size(px(TEXT_SMALL)).text_color(Theme::warning()).child(e)))
        .children(s.flow.steps.get(s.flow.at + 1).map(|n| up_next(*n)));
    let footer = div()
        .flex()
        .items_center()
        .gap_2()
        .mx(px(-QUESTIONS_X))
        .mb(px(-QUESTIONS_BOTTOM))
        .px(px(QUESTIONS_X))
        .py(px(14.))
        .bg(alpha(Theme::text(), 0.035))
        .when(s.flow.at > 0, |d| {
            d.child(
                ui::controls::icon_button("setup-back", Icon::ChevronLeft, true)
                    .relative()
                    .rounded(px(Theme::radius_row()))
                    .bg(Theme::raised())
                    .raised(Theme::radius_row())
                    .tooltip(ui::controls::tooltip("Back", Some(if windows_keys { "Alt+Left" } else { "⌘[" }.into())))
                    .on_click(cx.listener(|b, _, window, cx| b.setup_back(window, cx))),
            )
        })
        .child(
            button("setup-continue", primary, true)
                .h(px(34.))
                .px_6()
                .shadow(accent_glow())
                .child(sheen())
                .on_click(cx.listener(|b, _, window, cx| b.setup_continue(window, cx))),
        )
        .when(!last, |d| d.child(button("setup-skip", "Skip", false).on_click(cx.listener(|b, _, window, cx| b.setup_skip(window, cx)))))
        .child(div().flex_1())
        .child(caption(if windows_keys { "Enter to continue" } else { "Return to continue" }));
    let questions = div()
        .w(relative(0.48))
        .min_w(px(380.))
        .max_w(px(620.))
        .h_full()
        .flex()
        .flex_col()
        .gap_6()
        .px(px(QUESTIONS_X))
        .pt_8()
        .pb(px(QUESTIONS_BOTTOM))
        .child(header)
        .child(div().id("setup-scroll").flex_1().min_h_0().overflow_y_scroll().child(step_in(content, ("setup-step", s.flow.at), reduce)))
        .child(footer);
    let stage = div()
        .flex_1()
        .min_w_0()
        .m_3()
        .rounded(px(Theme::radius_card()))
        .bg(alpha(Theme::text(), 0.03))
        .flex()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .relative()
        .child(glow(560.))
        .child(step_in(div().child(preview(b, s, reduce)), ("setup-preview", s.flow.at), reduce));
    Some(
        div()
            .id("setup")
            .track_focus(&s.focus)
            .flex_1()
            .min_h_0()
            .flex()
            .rounded(px(Theme::radius_page()))
            .bg(Theme::page())
            .border_1()
            .border_color(Theme::hairline())
            .overflow_hidden()
            .text_size(px(TEXT))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|b, _: &MouseDownEvent, window, cx| {
                    if window.focused(cx).is_none()
                        && let Some(s) = &b.setup
                    {
                        window.focus(&s.focus);
                    }
                }),
            )
            .on_mouse_move(cx.listener(|b, e: &MouseMoveEvent, window, cx| {
                if let Some(which) = b.setup.as_ref().and_then(|s| s.dragging) {
                    if e.dragging() {
                        b.drag_bar(which, e.position, window, cx);
                    } else if let Some(s) = &mut b.setup {
                        s.dragging = None;
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|b, _, _, _| {
                    if let Some(s) = &mut b.setup {
                        s.dragging = None;
                    }
                }),
            )
            .relative()
            .child(questions)
            .child(stage)
            .into_any_element(),
    )
}

/// The first-launch intro over the whole window while setup waits under it.
pub(crate) fn intro_overlay(b: &Browser, size: gpui::Size<Pixels>, cx: &mut Context<Browser>) -> Option<AnyElement> {
    let s = b.setup.as_ref().filter(|s| s.intro && !ui::motion::reduced())?;
    let skip = cx.listener(|b, _: &MouseDownEvent, _, cx| {
        if let Some(s) = &mut b.setup {
            s.intro = false;
        }
        cx.notify();
    });
    let overlay = div().id("setup-intro").absolute().inset_0().occlude().on_mouse_down(MouseButton::Left, skip);
    let Some(layers) = s.intro_layers.clone() else { return Some(overlay.bg(rgb(dive::SKY)).into_any_element()) };
    if !s.intro_timed.replace(true) {
        Browser::end_intro_later(cx);
    }
    Some(overlay.child(intro(size, layers)).into_any_element())
}

#[cfg(test)]
mod tests {
    #[test]
    fn intro_layers_come_from_the_four_parts_of_the_mark() {
        assert!(super::render_layers().is_some(), "mountains, ridge, foreground and lake");
    }

    #[test]
    fn each_privacy_switch_on_desktop_has_a_setter_for_its_setting() {
        use super::{PrivacySetter, privacy, privacy_setter};
        use browser_core::onboarding::Client;
        let store = store::Store::open_in_memory().unwrap();
        let defaults = crate::prefs::Prefs::load(&store);
        for choice in privacy::CHOICES.iter().filter(|c| c.offered(Client::Desktop)) {
            match privacy_setter(choice.switch) {
                Some(PrivacySetter::Pref(pref)) => assert_eq!(defaults.get(pref), choice.switch.default, "{} starts as the shell reads it", choice.name),
                Some(PrivacySetter::FilterUpdates) => assert_eq!(crate::filters::SETTING, choice.switch.key),
                None => panic!("{} has no setter", choice.name),
            }
        }
        assert_eq!(privacy_setter(privacy::BLOCK_DANGEROUS), Some(PrivacySetter::Pref(crate::prefs::Pref::BlockMalware)));
        assert_eq!(privacy_setter(privacy::UPDATE_CHECKS), Some(PrivacySetter::Pref(crate::prefs::Pref::UpdateChecks)));
    }
}
