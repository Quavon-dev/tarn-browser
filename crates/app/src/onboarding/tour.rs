// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use browser_core::backdrop::{Paint, Prim};
use browser_core::onboarding::import_step::Kind;
use browser_core::onboarding::tour::{
    self, Block, Bring, EVERY_DETAIL, Look, LookColours, Proceed, SAMPLE_HOST, SAMPLE_LABEL, SAMPLE_PAGE, SAMPLE_PICTURE, START_FRESH, Scene, WORDMARK,
};
use browser_core::onboarding::{self as setup, Client, Follow, Source, glide, lake};
use gpui::{
    AnyElement, Bounds, Context, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, RenderImage, Rgba,
    StatefulInteractiveElement, Styled, Window, canvas, div, linear_color_stop, linear_gradient, point, prelude::FluentBuilder, px, relative, size,
};
use shield::ShieldLevel;
use ui::controls::tab_stop;
use ui::motion::{animate_linear, on_pointer};
use ui::theme::{MONO_FONT, TOOLBAR_HEIGHT, TRAFFIC_LIGHT_INSET, Theme};

use super::{INTRO_ICON, Setup, alpha, arrow_keys, mark, source_logo};
use crate::browser::Browser;
use crate::shield_card;

/// The prototype's stage; scenes are laid out on it and scaled down to fit a smaller page.
const STAGE: (f32, f32) = (1120., 700.);
const DELAYS: [f32; 6] = [0., 0.12, 0.24, 0.38, 0.55, 0.75];
const RECOLOUR: Duration = Duration::from_millis(1200);
/// The card turns over this long after it arrives, and back again.
const CARD_TURNS: (f32, f32) = (2.6, 5.6);
/// The sample article: where it sits on the stage, its size and the frames of its blocks leaving.
const PAGE_AT: (f32, f32) = (560., 130.);
const PAGE: (u32, u32) = (420, 400);
const PAGE_MARGIN: u32 = 24;
const PAGE_FRAMES: usize = 12;
/// When the blocks start to leave after the scene opens, apart from each other, and how long each takes.
const BLOCKS_LEAVE: (f32, f32, f32) = (1.4, 0.35, 0.7);
const EDGE: f32 = 548.;
/// Where the Shield scene's text column ends; the streaks show only between it and the edge.
const TEXT_END: f32 = 500.;
/// The glare's size and blur. GPUI clips square, so the glare stays inside the card instead of being clipped to it.
const GLARE: f32 = 44.;
/// The glide at rest, just before it fades, which Hello keeps faintly behind it.
const SETTLED: f32 = 0.94;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Import {
    Idle,
    /// Bookmarks, history and sign-ins brought over, and when the import finished.
    Done([usize; 3], Instant),
}

/// A number easing from one value to the next.
#[derive(Clone, Copy)]
struct Counter {
    from: f32,
    to: f32,
    since: Instant,
    length: f32,
}

impl Counter {
    fn new() -> Counter {
        Counter { from: 0., to: 0., since: Instant::now(), length: 1.1 }
    }

    fn value(&self) -> f32 {
        let t = (self.since.elapsed().as_secs_f32() / self.length).clamp(0., 1.);
        self.from + (self.to - self.from) * quart(t)
    }

    fn head_for(&mut self, to: f32, delay: f32) {
        if to != self.to {
            *self = Counter { from: self.value(), to, since: Instant::now() + Duration::from_secs_f32(delay), length: self.length };
        }
    }
}

struct Streak {
    y: f32,
    x: f32,
    speed: f32,
    len: f32,
    life: f32,
    hit: bool,
    sparks: Vec<[f32; 5]>,
}

pub(super) struct Tour {
    bounds: Rc<Cell<Bounds<Pixels>>>,
    shown: Option<(Option<Scene>, usize)>,
    pub(super) visit: usize,
    pub(super) since: Instant,
    born: Instant,
    look: (Look, Look, Instant),
    pub(super) import: Import,
    count: Counter,
    pub(super) card: shield_card::Motion,
    card_auto: Option<bool>,
    card_cache: Option<((u64, ShieldLevel), Option<shield_card::Card>)>,
    streaks: Vec<Streak>,
    stepped: Instant,
    burst: u32,
    seed: u32,
    lakes: Option<[Vec<Prim>; 3]>,
    article: Vec<Option<Arc<RenderImage>>>,
    article_drawing: bool,
}

impl Tour {
    pub(super) fn shown_look(&self) -> Look {
        self.look.1
    }

    pub(super) fn new() -> Tour {
        let now = Instant::now();
        Tour {
            bounds: Rc::default(),
            shown: None,
            visit: 0,
            since: now,
            born: now,
            look: (Look::Night, Look::Night, now),
            import: Import::Idle,
            count: Counter::new(),
            card: shield_card::Motion::default(),
            card_auto: None,
            card_cache: None,
            streaks: Vec::new(),
            stepped: now,
            burst: 0,
            seed: 0x9e37_79b9,
            lakes: None,
            article: Vec::new(),
            article_drawing: false,
        }
    }

    fn random(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        self.seed as f32 / u32::MAX as f32
    }

    fn spawn(&mut self) {
        let streak = Streak {
            y: 150. + self.random() * 380.,
            x: -60. - self.random() * 200.,
            speed: 7. + self.random() * 7.,
            len: 60. + self.random() * 90.,
            life: 1.,
            hit: false,
            sparks: Vec::new(),
        };
        self.streaks.push(streak);
    }

    /// Moves the streaks on by whole frames of a 60 Hz display, as the prototype does.
    fn step_streaks(&mut self) {
        let frames = ((self.stepped.elapsed().as_secs_f32() * 60.) as usize).min(4);
        if frames == 0 {
            return;
        }
        self.stepped = Instant::now();
        for _ in 0..frames {
            if self.random() < 0.08 || (self.burst > 0 && self.random() < 0.3) {
                self.burst = self.burst.saturating_sub(1);
                self.spawn();
            }
            let mut sparks = Vec::new();
            for s in &mut self.streaks {
                if s.hit {
                    s.life -= 0.04;
                } else {
                    s.x += s.speed;
                    if s.x >= EDGE - 4. {
                        s.hit = true;
                        sparks.push(s.y);
                    }
                }
                for p in &mut s.sparks {
                    p[0] += p[2];
                    p[1] += p[3];
                    p[4] -= 0.035;
                }
            }
            for y in sparks {
                let new: Vec<[f32; 5]> = (0..7).map(|_| [EDGE - 4., y, -self.random() * 2.5, (self.random() - 0.5) * 3., 1.]).collect();
                if let Some(s) = self.streaks.iter_mut().find(|s| s.hit && s.y == y && s.sparks.is_empty()) {
                    s.sparks = new;
                }
            }
            self.streaks.retain(|s| s.life > 0.);
        }
    }
}

fn quart(t: f32) -> f32 {
    1. - (1. - t).powi(4)
}

fn ease_in_out(t: f32) -> f32 {
    if t < 0.5 { 4. * t * t * t } else { 1. - (-2. * t + 2.).powi(3) / 2. }
}

fn rgb_of(colour: u32) -> Rgba {
    gpui::rgb(colour)
}

/// `a` to `b` by `t`, channel by channel, alpha included where the colours carry one.
fn mix(a: u32, b: u32, t: f32) -> u32 {
    let channel = |shift: u32| {
        let (x, y) = (((a >> shift) & 0xff) as f32, ((b >> shift) & 0xff) as f32);
        ((x + (y - x) * t).round() as u32) << shift
    };
    channel(24) | channel(16) | channel(8) | channel(0)
}

fn mixed(from: LookColours, to: LookColours, t: f32) -> LookColours {
    let pair = |a: [u32; 2], b: [u32; 2]| [mix(a[0], b[0], t), mix(a[1], b[1], t)];
    LookColours {
        stage: pair(from.stage, to.stage),
        glow: pair(from.glow, to.glow),
        low_glow: mix(from.low_glow, to.low_glow, t),
        lights: [0, 1, 2].map(|ix| from.lights[ix] + (to.lights[ix] - from.lights[ix]) * t),
        vignette: mix(from.vignette, to.vignette, t),
        text: mix(from.text, to.text, t),
        muted: mix(from.muted, to.muted, t),
        line: mix(from.line, to.line, t),
        glass: mix(from.glass, to.glass, t),
        button: pair(from.button, to.button),
        dots: mix(from.dots, to.dots, t),
        ..to
    }
}

fn hash(x: i32, y: i32) -> f32 {
    let h = (x.wrapping_mul(374_761_393)).wrapping_add(y.wrapping_mul(668_265_263)) as u32;
    let h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    (h ^ (h >> 16)) as f32 / u32::MAX as f32
}

/// What one scene draws with: the stage's colours, its scale and the motion setting.
#[derive(Clone, Copy)]
struct Paints {
    c: LookColours,
    /// How strongly the stars show, 0 on a look without them.
    stars: f32,
    k: f32,
    reduce: bool,
    visit: usize,
}

impl Paints {
    fn u(&self, v: f32) -> Pixels {
        px(v * self.k)
    }

    fn fg(&self) -> Rgba {
        rgb_of(self.c.text)
    }

    fn fg2(&self) -> Rgba {
        gpui::rgba(self.c.muted)
    }

    /// Whether the stage is light, its text dark.
    fn light(&self) -> bool {
        let c = self.fg();
        0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b < 0.5
    }

    /// The fill of a chosen segment: a faint light on a dark stage, near white on a light one.
    fn lit(&self) -> Rgba {
        white(if self.light() { 0.9 } else { 0.14 })
    }

    /// `element` rising into place with the scene, `ix` steps after the first.
    fn rise<E: Styled + IntoElement + 'static>(&self, element: E, ix: usize) -> AnyElement {
        let delay = DELAYS[ix.min(5)];
        let total = delay + 1.1;
        animate_linear(element, ("tour-rise", self.visit * 16 + ix), Duration::from_secs_f32(total), self.reduce, move |e, t| {
            let s = (t * total - delay).max(0.);
            e.opacity(quart((s / 0.9).min(1.))).relative().top(px(14. * (1. - quart((s / 1.1).min(1.)))))
        })
    }

    fn h1(&self, text: &str) -> gpui::Div {
        div().text_size(self.u(54.)).line_height(relative(1.04)).font_weight(FontWeight::SEMIBOLD).text_color(self.fg()).child(text.to_owned())
    }

    fn sub(&self, text: String) -> gpui::Div {
        div().mt(self.u(14.)).max_w(self.u(520.)).text_size(self.u(17.)).line_height(relative(1.5)).text_color(self.fg2()).child(text)
    }

    fn glass(&self, d: gpui::Div, radius: f32) -> gpui::Div {
        let black = Rgba { r: 0., g: 0., b: 0., a: 0.6 };
        d.rounded(self.u(radius)).bg(gpui::rgba(self.c.glass)).border_1().border_color(gpui::rgba(self.c.line)).shadow(vec![gpui::BoxShadow {
            color: black.into(),
            offset: point(px(0.), self.u(20.)),
            blur_radius: self.u(40.),
            spread_radius: self.u(-24.),
        }])
    }

    fn cta(&self, id: &'static str, label: &str, cx: &mut Context<Browser>, act: fn(&mut Browser, &mut Window, &mut Context<Browser>)) -> AnyElement {
        let glow = Rgba { r: 90. / 255., g: 168. / 255., b: 240. / 255., a: 0.6 };
        let k = self.k;
        let button = tab_stop(div().id(id))
            .mt(self.u(34.))
            .h(self.u(46.))
            .px(self.u(24.))
            .flex()
            .items_center()
            .gap(self.u(10.))
            .rounded_full()
            .bg(rgb_of(self.c.button[0]))
            .text_color(rgb_of(self.c.button[1]))
            .text_size(self.u(15.))
            .font_weight(FontWeight::SEMIBOLD)
            .cursor_pointer()
            .shadow(vec![gpui::BoxShadow { color: glow.into(), offset: point(px(0.), self.u(10.)), blur_radius: self.u(30.), spread_radius: self.u(-10.) }])
            .child(label.to_owned())
            .child(div().font_family(MONO_FONT).text_size(self.u(10.)).opacity(0.5).child("↵"))
            .on_click(cx.listener(move |b, _, window, cx| act(b, window, cx)));
        on_pointer(id, button, move |e, hovered, _| e.relative().top(px(-hovered * k))).into_any_element()
    }

    fn ghost(&self, id: &'static str, label: &str, cx: &mut Context<Browser>, act: fn(&mut Browser, &mut Window, &mut Context<Browser>)) -> AnyElement {
        let text = tab_stop(div().id(id)).mt(self.u(14.)).text_size(self.u(13.)).cursor_pointer().child(label.to_owned());
        ui::motion::hover_text(id, text, self.fg2(), self.fg()).on_click(cx.listener(move |b, _, window, cx| act(b, window, cx))).into_any_element()
    }

    fn segmented(&self, d: gpui::Div) -> gpui::Div {
        self.glass(d, 12.).flex().p(self.u(3.)).gap(self.u(2.))
    }

    fn segment(&self, id: (&'static str, usize), label: &str, on: bool) -> gpui::Stateful<gpui::Div> {
        tab_stop(div().id(id))
            .px(self.u(16.))
            .py(self.u(7.))
            .rounded(self.u(9.))
            .text_size(self.u(12.5))
            .font_weight(FontWeight::MEDIUM)
            .cursor_pointer()
            .text_color(if on { self.fg() } else { self.fg2() })
            .when(on, |d| d.bg(self.lit()))
            .child(label.to_owned())
    }
}

fn white(a: f32) -> Rgba {
    Rgba { r: 1., g: 1., b: 1., a }
}

fn faded(prim: &Prim, by: f32) -> Prim {
    let fade = |c: u32| (c & 0xffff_ff00) | (((c & 0xff) as f32 * by).round() as u32);
    let paint = |p: Paint| match p {
        Paint::Solid(c) => Paint::Solid(fade(c)),
        Paint::Linear { angle, from, to } => Paint::Linear { angle, from: fade(from), to: fade(to) },
        Paint::Radial { inner, outer } => Paint::Radial { inner: fade(inner), outer: fade(outer) },
    };
    match prim.clone() {
        Prim::Rect { rect, radius, paint: p } => Prim::Rect { rect, radius, paint: paint(p) },
        Prim::Circle { center, radius, paint: p } => Prim::Circle { center, radius, paint: paint(p) },
        Prim::Line { from, to, width, color } => Prim::Line { from, to, width, color: fade(color) },
        Prim::Text { origin, text, size, color } => Prim::Text { origin, text, size, color: fade(color) },
        other => other,
    }
}

/// The drifting lights, the stars and the vignette behind every scene.
fn atmosphere(p: Paints, born: Instant, bounds: Rc<Cell<Bounds<Pixels>>>) -> AnyElement {
    let elapsed = if p.reduce { 0. } else { born.elapsed().as_secs_f32() };
    let c = p.c;
    canvas(
        move |b, _, _| bounds.set(b),
        move |b, _, window, cx| {
            let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
            let (sx, sy) = (w / STAGE.0, h / STAGE.1);
            let swing = |period: f32, reverse: bool| {
                let t = (elapsed / period).rem_euclid(2.);
                let t = if t > 1. { 2. - t } else { t };
                ease_in_out(if reverse { 1. - t } else { t })
            };
            let lights = [
                (190., 50., 400., c.glow[0], 0.35 / 0.55 * c.lights[0], (120., 60., 1.1), swing(22., false)),
                (1000., 310., 330., c.glow[1], 0.16 / 0.28 * c.lights[1], (-100., -40., 0.92), swing(26., false)),
                (550., 770., 420., c.low_glow, 0.45 / 0.6 * c.lights[2], (120., 60., 1.1), swing(30., true)),
            ];
            let mut alphabet = None;
            for (x, y, r, colour, a, (dx, dy, grow), t) in lights {
                let a = (a * 255.).round() as u32;
                let prim = Prim::Circle {
                    center: ((x + dx * t) * sx, (y + dy * t) * sy),
                    radius: r * (1. + (grow - 1.) * t) * sx.max(sy),
                    paint: Paint::Radial { inner: colour << 8 | a, outer: colour << 8 },
                };
                crate::content::backdrop::paint(&prim, b.origin, &mut alphabet, window, cx);
            }
            for i in (0..140).filter(|_| p.stars > 0.) {
                let r = if hash(i, 3) < 0.9 { 0.5 + hash(i, 4) * 0.6 } else { 1.2 };
                let at = b.origin + point(px(hash(i, 1) * w - r), px(hash(i, 2) * h * 0.8 - r));
                let star = Rgba { r: 0xdc as f32 / 255., g: 0xec as f32 / 255., b: 1., a: (0.15 + hash(i, 5) * 0.6) * 0.7 * p.stars };
                window.paint_quad(gpui::fill(Bounds::new(at, size(px(2. * r), px(2. * r))), star).corner_radii(px(r)));
            }
            let edge = gpui::rgba(c.vignette);
            let shade = |a: f32| Rgba { a: edge.a * a, ..edge };
            let bands = [
                (Bounds::new(b.origin, size(b.size.width, b.size.height * 0.3)), 0.),
                (Bounds::new(b.origin + point(px(0.), b.size.height * 0.6), size(b.size.width, b.size.height * 0.4)), 180.),
                (Bounds::new(b.origin, size(b.size.width * 0.22, b.size.height)), 270.),
                (Bounds::new(b.origin + point(b.size.width * 0.78, px(0.)), size(b.size.width * 0.22, b.size.height)), 90.),
            ];
            for (area, angle) in bands {
                window.paint_quad(gpui::fill(area, linear_gradient(angle, linear_color_stop(shade(0.), 0.), linear_color_stop(shade(1.), 1.))));
            }
        },
    )
    .absolute()
    .size_full()
    .into_any_element()
}

/// The brand, Skip and the progress dots over every scene but the first.
fn chrome(p: Paints, scene: Scene, lights: bool, cx: &mut Context<Browser>) -> impl IntoElement {
    let brand = div()
        .absolute()
        .left(px(if lights { TRAFFIC_LIGHT_INSET + 8. } else { 28. }))
        .top(px(if lights { 16. } else { 24. }))
        .flex()
        .items_center()
        .gap(px(9.))
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.fg())
        .child(mark(22.))
        .child(WORDMARK);
    let skip = ui::motion::hover_text("tour-skip", tab_stop(div().id("tour-skip")).text_size(px(12.)).cursor_pointer().child(tour::SKIP), p.fg2(), p.fg())
        .on_click(cx.listener(|b, _, window, cx| b.setup_skip(window, cx)));
    let dots = Scene::ALL.into_iter().map(|at| {
        let on = at == scene;
        div()
            .id(("tour-dot", at.index()))
            .h(px(6.))
            .w(px(if on { 22. } else { 6. }))
            .rounded(px(3.))
            .cursor_pointer()
            .bg(if on { p.fg() } else { gpui::rgba(p.c.dots) })
            .on_click(cx.listener(move |b, _, window, cx| b.setup_go(at, window, cx)))
    });
    div()
        .absolute()
        .inset_0()
        .child(brand)
        .child(div().absolute().right(px(28. + CAPTION_BUTTONS)).top(px(26.)).child(skip))
        .child(div().absolute().bottom(px(26.)).left_0().right_0().flex().justify_center().child(div().flex().gap(px(6.)).children(dots)))
}

/// Room for the window's buttons on Windows, which the tour draws over its top right.
const CAPTION_BUTTONS: f32 = if cfg!(windows) { 120. } else { 0. };

/// The strip that moves the window, with the window's buttons where the system has none.
fn title_bar() -> gpui::Div {
    div()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .h(px(TOOLBAR_HEIGHT))
        .flex()
        .justify_end()
        .window_control_area(gpui::WindowControlArea::Drag)
        .children(ui::controls::window_controls())
}

fn column() -> gpui::Div {
    div().absolute().inset_0().flex().flex_col().items_center().justify_center().text_center()
}

fn hello(s: &Setup, p: Paints, palette: glide::Palette, window: &Window, cx: &mut Context<Browser>) -> AnyElement {
    let viewport = window.viewport_size();
    let (w, h) = (f32::from(viewport.width), f32::from(viewport.height));
    let origin = s.tour.bounds.get().origin;
    let (ox, oy) = (f32::from(origin.x), f32::from(origin.y));
    let (rect, _) = glide::icon(w, h, 1.);
    let (name, tagline) = (glide::name(w, h, 1.), glide::tagline(w, h, 1.));
    let covered = s.intro_covers();
    let lake = canvas(
        |_, _, _| {},
        move |_, _, window, cx| {
            if covered {
                return;
            }
            let mut alphabet = None;
            for prim in glide::frame_in(&palette, w, h, SETTLED).iter().skip(1) {
                let shown = match prim {
                    Prim::Text { .. } => faded(prim, 0.24),
                    Prim::Rect { .. } => prim.clone(),
                    _ => continue,
                };
                crate::content::backdrop::paint(&shown, gpui::Point::default(), &mut alphabet, window, cx);
            }
        },
    )
    .absolute()
    .size_full();
    let icon = INTRO_ICON.clone().map_or_else(|| gpui::img(ui::icon::MARK), gpui::img).size_full();
    let icon = div().absolute().left(px(rect.x - ox)).top(px(rect.y - oy)).size(px(rect.w)).child(p.rise(div().size_full().child(icon), 0));
    let centred = |top: f32| div().absolute().left(px(name.centre_x - ox - w)).w(px(2. * w)).top(px(top - oy)).flex().justify_center();
    let font = gpui::Font { weight: FontWeight::BOLD, ..gpui::font(Theme::font()) };
    let run = gpui::TextRun { len: WORDMARK.len(), font, color: gpui::black(), background_color: None, underline: None, strikethrough: None };
    let shaped = window.text_system().shape_line(WORDMARK.into(), px(name.size), &[run], None);
    let at = |ix: usize| shaped.runs.iter().flat_map(|r| &r.glyphs).find(|g| g.index == ix).map_or(px(0.), |g| g.position.x);
    let letters = WORDMARK.char_indices().enumerate().map(|(ix, (byte, ch))| {
        let delay = 0.08 * ix as f32;
        let letter =
            animate_linear(div().child(ch.to_string()), ("tour-letter", p.visit * 8 + ix), Duration::from_secs_f32(delay + 1.1), p.reduce, move |e, t| {
                let s = (t * (delay + 1.1) - delay).max(0.);
                e.opacity(quart((s / 0.9).min(1.))).relative().top(px(22. * (1. - quart((s / 1.1).min(1.)))))
            });
        div().absolute().left(at(byte)).top_0().child(letter)
    });
    let word = centred(name.top)
        .text_size(px(name.size))
        .line_height(relative(1.))
        .font_weight(FontWeight::BOLD)
        .text_color(gpui::rgba(palette.name))
        .child(div().relative().w(shaped.width.ceil()).h(px(name.size)).children(letters));
    let tag = div().text_size(px(tagline.size)).line_height(relative(1.)).text_color(gpui::rgba(palette.tagline));
    let button_top = tagline.top + tagline.size * 1.5;
    let button = (!s.intro).then(|| {
        let mut later = p;
        later.visit = p.visit * 2 + 1;
        later.k = name.size / glide::NAME_SIZE;
        centred(button_top).child(later.rise(div().child(later.cta("tour-hello", Scene::Hello.primary(), cx, Browser::setup_continue)), 0))
    });
    div()
        .absolute()
        .inset_0()
        .child(lake)
        .child(icon)
        .child(word)
        .child(centred(tagline.top).child(p.rise(tag.child(Scene::Hello.body()), 3)))
        .children(button)
        .into_any_element()
}

fn bring(s: &Setup, p: Paints, cx: &mut Context<Browser>) -> AnyElement {
    let c = &s.flow.choices;
    let installed = |source: Source| s.icons.get(source as usize).is_some_and(Option::is_some);
    let mut order: Vec<Source> = Source::ALL.into_iter().filter(|x| *x != Source::Fresh && x.here()).collect();
    order.sort_by_key(|x| !installed(*x));
    let tiles = order.into_iter().take(6).map(|source| {
        let on = c.source == Some(source);
        let ring = Rgba { r: 90. / 255., g: 168. / 255., b: 240. / 255., a: 0.15 };
        let tile = p
            .glass(div(), 20.)
            .w(p.u(112.))
            .h(p.u(120.))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(p.u(10.))
            .text_size(p.u(12.5))
            .text_color(if on { p.fg() } else { p.fg2() })
            .when(on, |d| {
                d.border_color(Rgba { r: 160. / 255., g: 205. / 255., b: 1., a: 0.6 })
                    .bg(Rgba { r: 120. / 255., g: 180. / 255., b: 1., a: 0.12 })
                    .shadow(vec![gpui::BoxShadow { color: ring.into(), offset: point(px(0.), px(0.)), blur_radius: px(0.), spread_radius: p.u(4.) }])
            })
            .child(source_logo(s, source, 56. * p.k))
            .child(source.label());
        let k = p.k;
        let tile = tab_stop(div().id(("tour-source", source as usize)))
            .cursor_pointer()
            .child(tile)
            .on_click(cx.listener(move |b, _, window, cx| b.tour_pick(source, window, cx)));
        on_pointer(("tour-source", source as usize), tile, move |e, hovered, _| e.relative().top(px(-3. * hovered * k)))
    });
    let kinds = s.flow.bring_kinds();
    let sheet = (!kinds.is_empty()).then(|| {
        let done = match s.tour.import {
            Import::Done(counts, at) => Some((counts, at)),
            _ => None,
        };
        let items = kinds.iter().map(|kind| {
            let ix = match kind {
                Kind::Bookmarks => 0,
                Kind::History => 1,
                Kind::SignIns => 2,
            };
            let number = done.map_or_else(
                || "–".to_owned(),
                |(counts, at)| {
                    let length = if ix == 1 { 1.3 } else { 0.9 };
                    let t = if p.reduce { 1. } else { (at.elapsed().as_secs_f32() / length).min(1.) };
                    crate::settings::thousands((counts[ix] as f32 * quart(t)).round() as u64)
                },
            );
            div()
                .flex_1()
                .px(p.u(14.))
                .py(p.u(12.))
                .rounded(p.u(13.))
                .bg(alpha(p.fg(), 0.05))
                .flex()
                .flex_col()
                .gap(p.u(2.))
                .text_left()
                .child(div().text_size(p.u(22.)).font_weight(FontWeight::SEMIBOLD).text_color(p.fg()).child(number))
                .child(div().text_size(p.u(11.5)).text_color(p.fg2()).child(kind.label()))
        });
        let sheet = p.glass(div(), 18.).mt(p.u(18.)).w(p.u(520.)).p(p.u(6.)).flex().gap(p.u(4.)).children(items);
        ui::motion::rise_in(sheet, ("tour-sheet", c.source.map_or(0, |x| x as usize)), 8., p.reduce)
    });
    let primary = if s.flow.bring() == Bring::Running { "Importing…" } else { Scene::Bring.primary() };
    column()
        .child(p.rise(p.h1(Scene::Bring.heading()), 1))
        .child(p.rise(p.sub(Scene::Bring.body()), 2))
        .child(p.rise(div().mt(p.u(36.)).flex().gap(p.u(14.)).children(tiles), 3))
        .children(sheet)
        .children(s.flow.bring_note().map(|n| div().mt(p.u(18.)).max_w(p.u(520.)).text_center().text_size(p.u(13.)).text_color(p.fg2()).child(n)))
        .children(s.error.clone().map(|e| div().mt(p.u(12.)).text_size(p.u(12.)).text_color(Theme::warning()).child(e)))
        .child(p.rise(div().child(p.cta("tour-bring", primary, cx, Browser::tour_primary)), 4))
        .child(p.rise(div().child(p.ghost("tour-fresh", START_FRESH, cx, Browser::tour_fresh)), 5))
        .into_any_element()
}

fn preview_window(look: Look, lake: Vec<Prim>, p: Paints) -> gpui::Div {
    let c = look.colours();
    let lights = div()
        .absolute()
        .left(p.u(8.))
        .top(p.u(8.))
        .flex()
        .gap(p.u(3.))
        .children((0..3).map(|_| div().size(p.u(5.)).rounded_full().bg(alpha(rgb_of(c.window_text), 0.35))));
    let k = p.k;
    let drawn = canvas(
        |_, _, _| {},
        move |b, _, window, cx| {
            let mut alphabet = None;
            for prim in &lake {
                let prim = match prim {
                    Prim::Text { origin, text, size, color } => {
                        Prim::Text { origin: (origin.0 * k, origin.1 * k), text: text.clone(), size: size * k, color: *color }
                    }
                    other => other.clone(),
                };
                crate::content::backdrop::paint(&prim, b.origin, &mut alphabet, window, cx);
            }
        },
    )
    .absolute()
    .size_full();
    let grey = Rgba { r: 0.5, g: 0.5, b: 0.5, a: 0.25 };
    div()
        .relative()
        .h(p.u(176.))
        .rounded(p.u(16.))
        .overflow_hidden()
        .border_1()
        .border_color(gpui::rgba(c.line))
        .bg(linear_gradient(180., linear_color_stop(rgb_of(c.window[0]), 0.), linear_color_stop(rgb_of(c.window[1]), 1.)))
        .child(drawn)
        .child(
            div()
                .absolute()
                .left_0()
                .top_0()
                .bottom_0()
                .w(relative(0.22))
                .rounded_l(p.u(16.) - px(1.))
                .bg(rgb_of(c.side))
                .border_r_1()
                .border_color(alpha(rgb_of(c.window_text), 0.06))
                .child(lights),
        )
        .child(
            div()
                .absolute()
                .left(relative(0.34))
                .right(relative(0.12))
                .top(relative(0.38))
                .h(p.u(18.))
                .rounded(p.u(6.))
                .bg(rgb_of(c.side))
                .border_1()
                .border_color(grey),
        )
}

fn looks(s: &Setup, shown: Look, p: Paints, cx: &mut Context<Browser>) -> AnyElement {
    let lakes = s.tour.lakes.clone().unwrap_or_default();
    let previews = Look::ALL
        .into_iter()
        .zip(lakes)
        .enumerate()
        .map(|(ix, (look, lake))| {
            let on = look == shown;
            let black = Rgba { r: 0., g: 0., b: 0., a: 0.7 };
            let ring =
                |c: Rgba, spread: f32| gpui::BoxShadow { color: c.into(), offset: point(px(0.), px(0.)), blur_radius: px(0.), spread_radius: p.u(spread) };
            let shadow = if on {
                vec![ring(white(0.85), 2.), ring(Rgba { r: 90. / 255., g: 168. / 255., b: 240. / 255., a: 0.25 }, 6.)]
            } else {
                vec![gpui::BoxShadow { color: black.into(), offset: point(px(0.), p.u(24.)), blur_radius: p.u(50.), spread_radius: p.u(-26.) }]
            };
            let k = p.k;
            let window = on_pointer(("tour-look-window", look as usize), preview_window(look, lake, p).shadow(shadow), move |e, hovered, _| {
                e.top(px(-4. * hovered * k))
            });
            let card = tab_stop(div().id(("tour-look", look as usize)))
                .w(p.u(280.))
                .rounded(p.u(16.))
                .cursor_pointer()
                .text_size(p.u(13.))
                .text_color(if on { p.fg() } else { p.fg2() })
                .child(window)
                .child(div().mt(p.u(12.)).font_weight(FontWeight::MEDIUM).child(look.label()))
                .on_click(cx.listener(move |b, _, window, cx| b.setup_choose(window, cx, |s| s.flow.choices.pick_look(look))));
            let card =
                arrow_keys(card, ix, Look::ALL.len(), cx, |b, to, window, cx| b.setup_choose(window, cx, move |s| s.flow.choices.pick_look(Look::ALL[to])));
            card.when(ix == 0, |card| {
                card.on_key_down(cx.listener(|b, e: &gpui::KeyDownEvent, window, cx| {
                    if !e.keystroke.modifiers.modified()
                        && tour::arrow_key(&e.keystroke.key, Scene::Look, tour::TourFocus::Look(0), 0) == Some(tour::ArrowKey::Back)
                    {
                        b.setup_back(window, cx);
                        cx.stop_propagation();
                    }
                }))
            })
        })
        .collect::<Vec<_>>();
    let tabs = s.flow.offers_tabs().then(|| {
        let current = s.flow.choices.tabs;
        let placements = [browser_core::layout::TabPlacement::Side, browser_core::layout::TabPlacement::Top];
        let segments = placements.into_iter().enumerate().map(|(ix, placement)| {
            let segment = p
                .segment(("tour-tabs", ix), tour::tabs_label(placement), placement == current)
                .on_click(cx.listener(move |b, _, window, cx| b.setup_choose(window, cx, |s| s.flow.choices.tabs = placement)));
            arrow_keys(segment, ix, placements.len(), cx, move |b, to, window, cx| b.setup_choose(window, cx, move |s| s.flow.choices.tabs = placements[to]))
        });
        p.rise(p.segmented(div().mt(p.u(22.))).children(segments), 4)
    });
    column()
        .child(p.rise(p.h1(Scene::Look.heading()), 1))
        .child(p.rise(p.sub(Scene::Look.body()), 2))
        .child(p.rise(div().mt(p.u(34.)).flex().gap(p.u(18.)).children(previews), 3))
        .children(tabs)
        .child(p.rise(div().child(p.cta("tour-look-next", Scene::Look.primary(), cx, Browser::setup_continue)), 5))
        .into_any_element()
}

/// The sample article as SVG at `gone`, how far each blocked block has left, from 0 to 1.
fn article_svg(gone: [f32; 2]) -> String {
    let (w, h) = PAGE;
    let esc = |t: &str| t.replace('&', "&amp;").replace('<', "&lt;");
    let mut out = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}"><defs><clipPath id="page"><rect width="{w}" height="{h}" rx="14"/></clipPath><pattern id="stripes" width="16" height="16" patternUnits="userSpaceOnUse" patternTransform="rotate(45)"><rect width="8" height="16" fill="#eceae6"/><rect x="8" width="8" height="16" fill="#e6e3de"/></pattern><linearGradient id="sky" x1="0" y1="0" x2="0" y2="1">{}</linearGradient></defs><g clip-path="url(#page)"><rect width="{w}" height="{h}" fill="#fbfaf8"/><rect y="33" width="{w}" height="1" fill="#eeeeee"/>"##,
        SAMPLE_PICTURE.iter().map(|(at, c)| format!(r##"<stop offset="{at}" stop-color="#{c:06x}"/>"##)).collect::<String>()
    );
    for ix in 0..3 {
        out += &format!(r##"<circle cx="{}" cy="17" r="3.5" fill="#e3e1dd"/>"##, 15.5 + ix as f32 * 13.);
    }
    let host_w = SAMPLE_HOST.len() as f32 * 5.6 + 20.;
    out += &format!(
        r##"<rect x="61" y="7.5" width="{host_w}" height="19" rx="6" fill="#f1efeb"/><text x="71" y="21" font-family="SF Pro Text, Helvetica Neue, sans-serif" font-size="11" fill="#8a93a0">{}</text>"##,
        SAMPLE_HOST
    );
    let wrap = |text: &str, per_line: usize| {
        let mut lines: Vec<String> = vec![String::new()];
        for word in text.split(' ') {
            let line = lines.last_mut().expect("one line at least");
            if !line.is_empty() && line.len() + 1 + word.len() > per_line {
                lines.push(word.to_owned());
            } else {
                if !line.is_empty() {
                    line.push(' ');
                }
                line.push_str(word);
            }
        }
        lines
    };
    let serif = "New York, Georgia, serif";
    let (mut y, mut gap, mut blocked) = (54., 0., 0);
    for block in SAMPLE_PAGE {
        match block {
            Block::Picture { height } => {
                out += &format!(r##"<rect x="24" y="{y}" width="372" height="{height}" rx="8" fill="url(#sky)"/>"##);
                y += f32::from(height);
                gap = 14.;
            }
            Block::Title(text) => {
                y += gap;
                for line in wrap(text, 31) {
                    out += &format!(
                        r##"<text x="24" y="{}" font-family="{serif}" font-size="22" font-weight="bold" fill="#1d2430">{}</text>"##,
                        y + 20.,
                        esc(&line)
                    );
                    y += 26.4;
                }
                gap = 10.;
            }
            Block::Paragraph(text) => {
                y += gap;
                for line in wrap(text, 62) {
                    out += &format!(r##"<text x="24" y="{}" font-family="{serif}" font-size="12.5" fill="#4a5260">{}</text>"##, y + 14.5, esc(&line));
                    y += 20.;
                }
                gap = 9.;
            }
            Block::Blocked { marker, height } => {
                let t = gone[blocked.min(1)];
                blocked += 1;
                let eased = ease_in_out(t);
                let margin = 12. * (1. - eased);
                y += gap.max(margin);
                let shown = f32::from(height) * (1. - eased);
                let opacity = (1. - t / (0.5 / 0.7)).max(0.);
                if shown > 0.5 {
                    out += &format!(
                        r##"<g opacity="{opacity}"><svg x="24" y="{y}" width="372" height="{shown}"><rect width="372" height="{shown}" rx="8" fill="url(#stripes)"/><text x="186" y="{}" text-anchor="middle" font-family="SF Pro Text, Helvetica Neue, sans-serif" font-size="10" font-weight="bold" letter-spacing="1.2" fill="#000000" fill-opacity="0.35">{marker}</text></svg></g>"##,
                        f32::from(height) / 2. + 3.5 - (f32::from(height) - shown) / 2.
                    );
                }
                y += shown;
                gap = margin;
            }
        }
    }
    out + "</g></svg>"
}

/// When each blocked block leaves, frame `ix` of `PAGE_FRAMES` catches them.
fn gone_at(ix: usize) -> [f32; 2] {
    let (_, apart, length) = BLOCKS_LEAVE;
    let span = apart + length;
    let at = ix.min(PAGE_FRAMES) as f32 / PAGE_FRAMES as f32;
    [(at * span / length).min(1.), ((at * span - apart) / length).clamp(0., 1.)].map(|t| if ix >= PAGE_FRAMES { 1. } else { t })
}

fn article_frame(ix: usize) -> Option<image::RgbaImage> {
    let page = shield_card::rasterize(&article_svg(gone_at(ix)), PAGE.0 * 2, true)?;
    let none = resvg::tiny_skia::Pixmap::new(1, 1)?;
    fn texture(p: &resvg::tiny_skia::Pixmap) -> ui::tilt::Texture<'_> {
        ui::tilt::Texture { rgba: p.data(), width: p.width(), height: p.height() }
    }
    let (front, raised) = (texture(&page), texture(&none));
    let pose = ui::tilt::Pose { tilt: (0.785, -0.175), glow: 0., flip: 0., press: 0. };
    let bytes = ui::tilt::frame(&front, &front, (&raised, 0., 0., 0.), PAGE_MARGIN * 2, &pose);
    image::RgbaImage::from_raw((PAGE.0 + 2 * PAGE_MARGIN) * 2, (PAGE.1 + 2 * PAGE_MARGIN) * 2, bytes)
}

impl Browser {
    /// Draws the sample article's frames in the background, the first one first.
    fn draw_article(&mut self, cx: &mut Context<Self>) {
        let Some(s) = &mut self.setup else { return };
        if s.tour.article_drawing || !s.tour.article.is_empty() {
            return;
        }
        s.tour.article_drawing = true;
        s.tour.article = vec![None; PAGE_FRAMES + 1];
        cx.spawn(async move |this, cx| {
            for ix in (0..=PAGE_FRAMES).rev().take(1).chain(0..PAGE_FRAMES) {
                let Some(drawn) = cx.background_executor().spawn(async move { article_frame(ix) }).await else { continue };
                let image = Arc::new(RenderImage::new([image::Frame::new(drawn)]));
                let kept = this
                    .update(cx, |b, cx| {
                        let Some(slot) = b.setup.as_mut().and_then(|s| s.tour.article.get_mut(ix)) else { return false };
                        *slot = Some(image);
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !kept {
                    break;
                }
            }
            this.update(cx, |b, _| {
                if let Some(s) = &mut b.setup {
                    s.tour.article_drawing = false;
                }
            })
            .ok();
        })
        .detach();
    }

    fn drop_article(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = &mut self.setup else { return };
        for image in std::mem::take(&mut s.tour.article).into_iter().flatten() {
            cx.drop_image(image, Some(window));
        }
    }
}

fn shield(s: &Setup, p: Paints, cx: &mut Context<Browser>) -> AnyElement {
    let level = s.flow.choices.shield;
    let k = p.k;
    let streaks: Vec<([f32; 4], f32, Vec<[f32; 5]>)> =
        s.tour.streaks.iter().map(|st| ([st.x, st.y, st.len, if !st.hit || st.life > 0.7 { 1. } else { 0. }], st.life, st.sparks.clone())).collect();
    let field = canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let o = b.origin;
            let at = |x: f32, y: f32| o + point(px(x * k), px(y * k));
            for ([x, y, len, shown], _, sparks) in &streaks {
                if *shown > 0. {
                    let (from, to) = ((x - len).max(TEXT_END), x.min(EDGE - 4.));
                    if to > from {
                        let along = |at: f32| {
                            let t = (at - (x - len)) / len;
                            Rgba { r: 1., g: (120. + 50. * t) / 255., b: (120. + 40. * t) / 255., a: 0.85 * t }
                        };
                        let area = Bounds::new(at(from, y - 0.7), size(px((to - from) * k), px(1.4 * k)));
                        window.paint_quad(gpui::fill(area, linear_gradient(90., linear_color_stop(along(from), 0.), linear_color_stop(along(to), 1.))));
                    }
                }
                for [sx, sy, _, _, life] in sparks {
                    if *life > 0. && *sx >= TEXT_END {
                        let spark = Rgba { r: 170. / 255., g: 215. / 255., b: 1., a: *life };
                        window.paint_quad(gpui::fill(Bounds::new(at(*sx, *sy), size(px(1.6 * k), px(1.6 * k))), spark));
                    }
                }
            }
        },
    )
    .absolute()
    .size_full();
    let edge_light = Rgba { r: 140. / 255., g: 200. / 255., b: 1., a: 0.9 };
    let edge = div()
        .absolute()
        .left(p.u(546.))
        .top(p.u(120.))
        .w(p.u(10.))
        .h(p.u(420.))
        .rounded(p.u(5.))
        .opacity(0.9)
        .bg(linear_gradient(180., linear_color_stop(alpha(edge_light, 0.), 0.), linear_color_stop(edge_light, 0.5)))
        .shadow(vec![gpui::BoxShadow { color: alpha(edge_light, 0.5).into(), offset: point(px(0.), px(0.)), blur_radius: p.u(6.), spread_radius: px(0.) }]);
    let since = s.tour.since.elapsed().as_secs_f32();
    let wanted = if p.reduce {
        PAGE_FRAMES
    } else {
        ((since - BLOCKS_LEAVE.0) / (BLOCKS_LEAVE.1 + BLOCKS_LEAVE.2) * PAGE_FRAMES as f32).clamp(0., PAGE_FRAMES as f32) as usize
    };
    let frame = (0..=wanted).rev().find_map(|ix| s.tour.article.get(ix).cloned().flatten()).or_else(|| s.tour.article.first().cloned().flatten());
    let (pw, ph, m) = (PAGE.0 as f32, PAGE.1 as f32, PAGE_MARGIN as f32);
    let black = Rgba { r: 0., g: 0., b: 0., a: 0.8 };
    let page_shadow = div()
        .absolute()
        .left(p.u(PAGE_AT.0 + 10.))
        .top(p.u(PAGE_AT.1 + 14.))
        .w(p.u(pw * 0.96))
        .h(p.u(ph - 28.))
        .rounded(p.u(14.))
        .shadow(vec![gpui::BoxShadow { color: black.into(), offset: point(px(0.), p.u(50.)), blur_radius: p.u(100.), spread_radius: p.u(-40.) }]);
    let page = frame.map(|f| {
        let image = gpui::img(f).absolute().left(p.u(PAGE_AT.0 - m)).top(p.u(PAGE_AT.1 - m)).w(p.u(pw + 2. * m)).h(p.u(ph + 2. * m));
        let total = 1.3;
        animate_linear(image, ("tour-page", p.visit), Duration::from_secs_f32(total), p.reduce, move |e, t| {
            e.opacity(quart(((t * total - 0.3) / 1.).clamp(0., 1.)))
        })
    });
    let count = s.tour.count.value().round() as u64;
    let left = div()
        .absolute()
        .left(p.u(100.))
        .top_0()
        .bottom_0()
        .w(p.u(TEXT_END - 100.))
        .flex()
        .flex_col()
        .justify_center()
        .items_start()
        .child(p.rise(p.h1(Scene::Shield.heading()), 1))
        .child(p.rise(p.sub(Scene::Shield.body()).max_w(p.u(380.)), 2))
        .child(
            p.rise(
                div()
                    .mt(p.u(28.))
                    .flex()
                    .items_end()
                    .gap(p.u(12.))
                    .child(div().text_size(p.u(64.)).line_height(relative(1.)).font_weight(FontWeight::SEMIBOLD).text_color(p.fg()).child(count.to_string()))
                    .child(div().max_w(p.u(150.)).pb(p.u(4.)).text_size(p.u(14.)).line_height(relative(1.3)).text_color(p.fg2()).child(SAMPLE_LABEL)),
                3,
            ),
        )
        .child(p.rise(
            p.segmented(div().mt(p.u(22.))).children(ShieldLevel::ALL.into_iter().enumerate().map(|(ix, l)| {
                let segment = p
                    .segment(("tour-level", ix), setup::shield_label(l), l == level)
                    .on_click(cx.listener(move |b, _, window, cx| b.tour_level(l, window, cx)));
                arrow_keys(segment, ix, ShieldLevel::ALL.len(), cx, |b, to, window, cx| b.tour_level(ShieldLevel::ALL[to], window, cx))
            })),
            4,
        ))
        .child(p.rise(div().mt(p.u(10.)).min_h(p.u(18.)).text_size(p.u(12.5)).text_color(p.fg2()).child(setup::shield_note(level)), 4))
        .child(p.rise(div().child(p.cta("tour-shield-next", Scene::Shield.primary(), cx, Browser::setup_continue)), 5));
    div().absolute().inset_0().child(field).child(edge).child(page_shadow).children(page).child(left).into_any_element()
}

/// The setup's Shield card, leaning towards the pointer under a moving glare.
pub(super) fn card(b: &mut Browser, id: &'static str, reduce: bool, window: &mut Window, cx: &mut Context<Browser>) -> Option<AnyElement> {
    let level = b.setup.as_ref()?.flow.choices.shield;
    let key = (shield_card::changes(), level);
    let cached = b.setup.as_ref()?.tour.card_cache.as_ref().filter(|(k, _)| *k == key).map(|(_, c)| c.clone());
    let card = match cached {
        Some(card) => card,
        None => {
            let card = shield_card::for_profile(b);
            b.setup.as_mut()?.tour.card_cache = Some((key, card.clone()));
            card
        }
    }?;
    let tour = &mut b.setup.as_mut()?.tour;
    if let Some(auto) = tour.card_auto {
        if tour.card.flipped != auto {
            tour.card_auto = None;
        } else {
            let at = tour.since.elapsed().as_secs_f32();
            let turned = !reduce && (CARD_TURNS.0..CARD_TURNS.1).contains(&at);
            tour.card.flipped = turned;
            tour.card_auto = (at < CARD_TURNS.1 && !reduce).then_some(turned);
        }
    }
    let (aim, turn) = (tour.card.aim(), tour.card.turned());
    let face = shield_card::face(b, id, &card, reduce, window, cx, |b: &mut Browser| b.setup.as_mut().map(|s| &mut s.tour.card));
    let (x, y) = aim.map_or((0.3, 0.), |(x, y)| ((x + 1.) / 2., (y + 1.) / 2.));
    let facing = (turn * std::f32::consts::PI).cos().abs();
    let (w, h) = (shield_card::W as f32, shield_card::H as f32);
    let shine = gpui::BoxShadow { color: white(0.22 * facing).into(), offset: point(px(0.), px(0.)), blur_radius: px(GLARE), spread_radius: px(0.) };
    let reach = 1.5 * GLARE + GLARE / 2.;
    let (gx, gy) = ((x * w).clamp(reach, w - reach), (y * h).clamp(reach, h - reach));
    let glare = div().absolute().left(px(gx - GLARE / 2.)).top(px(gy - GLARE / 2.)).size(px(GLARE)).rounded_full().shadow(vec![shine; 2]);
    Some(face.child(glare).into_any_element())
}

fn card_scene(card: Option<AnyElement>, client: Client, p: Paints, cx: &mut Context<Browser>) -> AnyElement {
    let heading = Scene::Card.heading();
    let (first, second) = heading.split_once(", ").map_or((heading.to_owned(), String::new()), |(a, b)| (format!("{a},"), b.to_owned()));
    column()
        .child(p.rise(div().flex().flex_col().items_center().child(p.h1(&first)).child(p.h1(&second)), 1))
        .child(p.rise(div().mt(p.u(34.)).children(card), 2))
        .child(p.rise(div().mt(p.u(22.)).text_size(p.u(12.)).text_color(p.fg2()).child(tour::card_hint(client)), 3))
        .child(p.rise(div().child(p.cta("tour-start", Scene::Card.primary(), cx, Browser::setup_continue)), 4))
        .child(p.rise(div().child(p.ghost("tour-every-detail", &format!("{EVERY_DETAIL} ›"), cx, Browser::tour_every_detail)), 5))
        .into_any_element()
}

/// Notes a new scene or step: the scene rises in afresh, its card turns over once, its counter
/// counts again.
pub(super) fn arrive(b: &mut Browser, window: &mut Window, cx: &mut Context<Browser>) {
    let Some(s) = &mut b.setup else { return };
    let now = (s.flow.scene(), s.flow.at);
    if s.tour.shown == Some(now) {
        return;
    }
    let left_shield = s.tour.shown.is_some_and(|(scene, _)| scene == Some(Scene::Shield));
    let t = &mut s.tour;
    t.shown = Some(now);
    t.visit += 1;
    t.since = Instant::now();
    t.card.flipped = false;
    t.card_auto = Some(false);
    t.count = Counter::new();
    t.streaks.clear();
    if now.0 == Some(Scene::Shield) {
        t.count.head_for(tour::sample_stopped(s.flow.choices.shield) as f32, 0.9);
        t.burst = 14 + 8 * s.flow.choices.shield as u32;
        b.draw_article(cx);
    } else if left_shield {
        b.drop_article(window, cx);
    }
}

pub(super) fn render(b: &mut Browser, window: &mut Window, cx: &mut Context<Browser>) -> Option<AnyElement> {
    arrive(b, window, cx);
    let reduce = ui::motion::reduced();
    let system_light = matches!(window.appearance(), gpui::WindowAppearance::Light | gpui::WindowAppearance::VibrantLight);
    let s = b.setup.as_mut()?;
    let scene = s.flow.scene()?;
    let shown = s.flow.shown_look(system_light);
    if s.tour.look.2 == s.tour.born {
        s.tour.look = (shown, shown, Instant::now());
    } else if shown != s.tour.look.1 {
        s.tour.look = (s.tour.look.1, shown, Instant::now());
    }
    if s.tour.lakes.is_none() {
        s.tour.lakes = Some(Look::ALL.map(|look| lake::preview(look, 280., 176., 70)));
    }
    if scene == Scene::Shield && !reduce {
        s.tour.step_streaks();
    }
    let (from, to, since) = s.tour.look;
    let t = if reduce { 1. } else { (since.elapsed().as_secs_f32() / RECOLOUR.as_secs_f32()).min(1.) };
    let eased = ease_in_out(t);
    let colours = mixed(from.colours(), to.colours(), eased);
    let stars = |look: Look| if look.stars() { 1. } else { 0. };
    let stars = stars(from) + (stars(to) - stars(from)) * eased;
    let bounds = s.tour.bounds.get();
    let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let k = if w > 0. && h > 0. { (w / STAGE.0).min(h / STAGE.1).min(1.) } else { 1. };
    let p = Paints { c: colours, stars, k, reduce, visit: s.tour.visit };
    let (born, client, lights) = (s.tour.born, s.flow.client, b.traffic_lights());
    if !reduce {
        window.request_animation_frame();
    }
    let card = if scene == Scene::Card { card(b, "tour-card", reduce, window, cx) } else { None };
    let s = b.setup.as_ref()?;
    let body = match scene {
        Scene::Hello => hello(s, p, shown.glide_palette(), window, cx),
        Scene::Bring => bring(s, p, cx),
        Scene::Look => looks(s, shown, p, cx),
        Scene::Shield => shield(s, p, cx),
        Scene::Card => card_scene(card, client, p, cx),
    };
    let stage_box = if scene == Scene::Shield {
        div().absolute().top(px((h - STAGE.1 * k).max(0.) / 2.)).left(px((w - STAGE.0 * k).max(0.) / 2.)).w(px(STAGE.0 * k)).h(px(STAGE.1 * k)).child(body)
    } else {
        div().absolute().inset_0().child(body)
    };
    let backdrop = linear_gradient(180., linear_color_stop(rgb_of(colours.stage[0]), 0.), linear_color_stop(rgb_of(colours.stage[1]), 1.));
    Some(
        div()
            .id("setup")
            .track_focus(&s.focus)
            .absolute()
            .inset_0()
            .occlude()
            .overflow_hidden()
            .bg(backdrop)
            .text_color(p.fg())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|b, _, window, cx| {
                    if window.focused(cx).is_none()
                        && let Some(s) = &b.setup
                    {
                        window.focus(&s.focus);
                    }
                }),
            )
            .child(atmosphere(p, born, s.tour.bounds.clone()))
            .child(stage_box)
            .child(title_bar())
            .when(scene.chrome(), |d| d.child(chrome(p, scene, lights, cx)))
            .into_any_element(),
    )
}

impl Browser {
    /// Return and the main button of the scene: on Bring, the first press imports what was found.
    pub(super) fn tour_primary(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = &self.setup else { return };
        match s.flow.proceed() {
            Proceed::Wait => {}
            Proceed::Ask(source) => self.tour_import(source, window, cx),
            Proceed::Next => self.setup_continue(window, cx),
        }
    }

    fn tour_pick(&mut self, source: Source, window: &mut Window, cx: &mut Context<Self>) {
        self.setup_act(window, cx, |s, t| s.flow.pick_source(t, source));
        self.forget_import();
    }

    fn tour_fresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.setup_act(window, cx, |s, t| s.flow.start_fresh(t));
        self.forget_import();
    }

    fn forget_import(&mut self) {
        if let Some(s) = &mut self.setup
            && s.flow.bring() == Bring::Unasked
        {
            s.tour.import = Import::Idle;
        }
    }

    fn set_bring(&mut self, bring: Bring) {
        if let Some(s) = &mut self.setup {
            s.flow.set_bring(bring);
        }
    }

    fn tour_every_detail(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.setup_act(window, cx, |s, t| {
            s.flow.every_detail(t);
            Follow::default()
        });
    }

    pub(super) fn setup_go(&mut self, scene: Scene, window: &mut Window, cx: &mut Context<Self>) {
        self.setup_act(window, cx, |s, t| {
            s.flow.go(t, scene);
            Follow::default()
        });
    }

    fn tour_level(&mut self, level: ShieldLevel, window: &mut Window, cx: &mut Context<Self>) {
        self.setup_choose(window, cx, |s| s.flow.choices.shield = level);
        if let Some(s) = &mut self.setup {
            s.tour.count.head_for(tour::sample_stopped(s.flow.choices.shield) as f32, 0.);
            s.tour.burst += 14 + 8 * level as u32;
        }
    }

    /// Imports what the picked browser holds, after the same question the Library asks; the
    /// sheet then counts up what came over.
    fn tour_import(&mut self, source: browser_core::import::Source, window: &mut Window, cx: &mut Context<Self>) {
        let Some((core, profile_id, _)) = self.setup_target() else { return };
        let refusal = if core.importing.get() {
            Some("An import is already running.")
        } else if core.import_target(false, profile_id).is_err() {
            Some("Switch to a space of a normal profile to import into it.")
        } else {
            None
        };
        if let Some(why) = refusal {
            if let Some(s) = &mut self.setup {
                s.error = Some(why.to_owned());
            }
            return cx.notify();
        }
        let profile = core.disk.profile(profile_id).map(|p| p.name).unwrap_or_default();
        let browser_core::import::Confirm { message, detail, cookies } = browser_core::import::confirm(&source, &profile, ui::controls::THIS_DEVICE);
        let buttons: &[&str] = if cookies { &["Import All", "History and Bookmarks Only", "Cancel"] } else { &["Import", "Cancel"] };
        let answer = crate::dialog::ask(gpui::PromptLevel::Info, &message, Some(&detail), buttons, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let everything = match answer.await {
                Ok(0) => true,
                Ok(1) if cookies => false,
                _ => {
                    this.update(cx, |b, cx| {
                        b.set_bring(Bring::Declined);
                        cx.notify();
                    })
                    .ok();
                    return;
                }
            };
            if core.importing.replace(true) {
                return;
            }
            let running = this.update(cx, |b, cx| {
                b.set_bring(Bring::Running);
                if let Some(s) = &mut b.setup {
                    s.error = None;
                }
                cx.notify();
            });
            if running.is_err() {
                core.importing.set(false);
                return;
            }
            let result = crate::library::run_import(&core, source, everything, profile_id, cx.background_executor().clone()).await;
            this.update(cx, |b, cx| {
                cx.defer(|cx| crate::shared::each(cx, |b, window, cx| b.sync_shared(window, cx)));
                let Some(s) = &mut b.setup else { return };
                s.flow.import_ended(result.is_ok());
                let count = |r: &Option<Result<browser_core::import::Outcome, browser_core::import::Error>>| {
                    r.as_ref().and_then(|r| r.as_ref().ok()).map_or(0, |o| o.imported)
                };
                s.tour.import = match result {
                    Ok(report) => {
                        let r = report.unwrap_or_default();
                        Import::Done([count(&r.bookmarks) + count(&r.spaces), count(&r.history), count(&r.cookies)], Instant::now())
                    }
                    Err(_) => {
                        s.error = Some("Nothing was imported: this profile can no longer take imported data.".to_owned());
                        Import::Idle
                    }
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sample_article_draws_and_its_blocks_leave() {
        let (before, after) = (article_svg([0., 0.]), article_svg([1., 1.]));
        assert!(before.contains("ADVERTISEMENT") && before.contains("SPONSORED"));
        assert!(!after.contains("ADVERTISEMENT") && !after.contains("SPONSORED"));
        assert!(resvg::usvg::Tree::from_str(&before, &resvg::usvg::Options::default()).is_ok());
        assert_eq!((gone_at(0), gone_at(PAGE_FRAMES)), ([0., 0.], [1., 1.]));
        let frame = article_frame(PAGE_FRAMES).expect("the article projects");
        assert_eq!(frame.width(), (PAGE.0 + 2 * PAGE_MARGIN) * 2);
        assert!(frame.pixels().any(|p| p.0[3] == 255) && frame.get_pixel(1, 1).0[3] == 0, "the page is drawn inside a clear margin");
    }
}
