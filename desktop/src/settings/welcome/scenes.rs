// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The first start's five scenes over the whole window: they are laid out on a stage of their own
//! size and scaled down to a smaller window. Everything that moves is drawn from the time passed.

use std::cell::{Cell, RefCell};
use std::f32::consts::{FRAC_PI_2, PI};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use browser_core::backdrop::{Paint, Prim, Stage, dim};
use browser_core::motion::{HOVER_IN, HOVER_OUT};
use browser_core::onboarding::import_step::Kind;
use browser_core::onboarding::tour::{ARTICLE, EVERY_DETAIL, LookColours, SKIP, WORDMARK};
use browser_core::onboarding::{glide, opening, shield_label};
use browser_core::tilt::TILT;
use rune::{Align, Anim, Curve, Easing, Shadow, ShapeGradient, Waker};

use super::flow::FROM;
use super::look::{self, Own};
use super::*;
use crate::settings::shield_image::raster_with;

const STAGE: (f32, f32) = (1120.0, 700.0);
const DELAYS: [f32; 6] = [0.0, 0.12, 0.24, 0.38, 0.55, 0.75];
const RECOLOUR: f32 = 1.2;
/// How long a skipped opening takes to give way to its end.
const SKIPS: f32 = 0.45;
/// Where the sample article lies on the stage and how it leans, as `browser_core::tilt` has it.
const PAGE_AT: (f32, f32) = (560.0, 130.0);
const LEAN: (f32, f32) = (0.785, -0.175);
const EYE: f32 = 750.0;
const PAGE_FRAMES: usize = 12;
/// When the blocks start to leave after the scene opens, apart from each other, and how long each takes.
const BLOCKS_LEAVE: (f32, f32, f32) = (1.4, 0.35, 0.7);
const EDGE: f32 = 548.0;
/// Where the Shield scene's words end; the streaks show only between it and the edge.
const TEXT_END: f32 = 500.0;
const GLARE: f32 = 44.0;
/// A line's height where nothing sets another, as a share of its size.
const LINE: f32 = 1.618;
const TITLE_BAR: f32 = 46.0;
const DOTS: f32 = 38.0;
/// Where the brand stands beside the window's own buttons.
const BESIDE_BUTTONS: f32 = 92.0;
const SERIF: [&str; 5] = [
    "/System/Library/Fonts/NewYork.ttf",
    "/System/Library/Fonts/Supplemental/Georgia.ttf",
    "/System/Library/Fonts/Supplemental/Georgia Bold.ttf",
    r"C:\Windows\Fonts\georgia.ttf",
    r"C:\Windows\Fonts\georgiab.ttf",
];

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
    born: Instant,
    /// The look before, the one shown and when it was picked; none before the first frame.
    look: Option<(Look, Look, Instant)>,
    /// The control under the pointer.
    over: Option<String>,
    streaks: Vec<Streak>,
    stepped: Instant,
    burst: u32,
    seed: u32,
    /// The backdrop in the Look scene's window.
    pub(super) window: RefCell<Option<Stage>>,
    /// The user's own theme, once it was in front during setup.
    pub(super) own: Option<Own>,
    /// When the opening began, whose lake moves on behind every scene; none before its first frame.
    began: Cell<Option<Instant>>,
    /// Where the opening was skipped, and when.
    skipped: Option<(f32, Instant)>,
    article: Vec<Option<Pixels>>,
    drawing: Option<Receiver<(usize, Pixels)>>,
}

impl Tour {
    pub(super) fn new() -> Tour {
        Tour {
            born: Instant::now(),
            look: None,
            over: None,
            streaks: Vec::new(),
            stepped: Instant::now(),
            burst: 0,
            seed: 0x9e37_79b9,
            window: RefCell::default(),
            own: None,
            began: Cell::new(Instant::now().checked_sub(opening::DURATION)),
            skipped: None,
            article: Vec::new(),
            drawing: None,
        }
    }

    /// The opening's progress, over 1 once it has ended.
    pub(super) fn lake(&self) -> f32 {
        self.began.get().map_or(0.0, |began| began.elapsed().as_secs_f32() / opening::DURATION.as_secs_f32())
    }

    /// Plays the opening from the first frame that shows it.
    pub(super) fn play(&self) {
        self.began.set(None);
    }

    /// Goes to the opening's end, unless its icon has landed: true if it went.
    pub(super) fn skip(&mut self) -> bool {
        let at = self.lake();
        if at >= opening::LANDS {
            return false;
        }
        let now = Instant::now();
        self.skipped = Some((at, now));
        self.began.set(now.checked_sub(opening::DURATION));
        true
    }

    /// The scene `to` opens: the Shield scene has its article drawn, which goes with it.
    pub(super) fn arrive(&mut self, to: Option<Scene>, level: ShieldLevel, wake: Option<Waker>) {
        self.over = None;
        self.streaks.clear();
        (self.article, self.drawing) = (Vec::new(), None);
        if to == Some(Scene::Shield) {
            self.burst = 0;
            self.more_streaks(level);
            self.draw_article(wake);
        }
    }

    pub(super) fn more_streaks(&mut self, level: ShieldLevel) {
        self.burst += 14 + 8 * level as u32;
    }

    /// Draws the article's frames off the main thread, the last one first.
    fn draw_article(&mut self, wake: Option<Waker>) {
        self.article = vec![None; PAGE_FRAMES + 1];
        let (send, answer) = channel();
        self.drawing = Some(answer);
        std::thread::spawn(move || {
            for ix in std::iter::once(PAGE_FRAMES).chain(0..PAGE_FRAMES) {
                let Some((w, h, rgba)) = raster_with(&tour::article_svg(gone_at(ix)), 3, &SERIF) else { continue };
                if send.send((ix, Pixels::from_rgba(w, h, rgba))).is_err() {
                    return;
                }
                if let Some(wake) = &wake {
                    wake();
                }
            }
        });
    }

    fn random(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        self.seed as f32 / u32::MAX as f32
    }

    fn spawn(&mut self) {
        let streak = Streak {
            y: 150.0 + self.random() * 380.0,
            x: -60.0 - self.random() * 200.0,
            speed: 7.0 + self.random() * 7.0,
            len: 60.0 + self.random() * 90.0,
            life: 1.0,
            hit: false,
            sparks: Vec::new(),
        };
        self.streaks.push(streak);
    }

    /// Moves the streaks on by whole frames of a 60 Hz display.
    fn step_streaks(&mut self) {
        let frames = ((self.stepped.elapsed().as_secs_f32() * 60.0) as usize).min(4);
        if frames == 0 {
            return;
        }
        self.stepped = Instant::now();
        for _ in 0..frames {
            if self.random() < 0.08 || (self.burst > 0 && self.random() < 0.3) {
                self.burst = self.burst.saturating_sub(1);
                self.spawn();
            }
            let mut streaks = std::mem::take(&mut self.streaks);
            for s in &mut streaks {
                for p in &mut s.sparks {
                    p[0] += p[2];
                    p[1] += p[3];
                    p[4] -= 0.035;
                }
                if s.hit {
                    s.life -= 0.04;
                    continue;
                }
                s.x += s.speed;
                if s.x >= EDGE - 4.0 {
                    s.hit = true;
                    s.sparks = (0..7).map(|_| [EDGE - 4.0, s.y, -self.random() * 2.5, (self.random() - 0.5) * 3.0, 1.0]).collect();
                }
            }
            streaks.retain(|s| s.life > 0.0);
            self.streaks = streaks;
        }
    }

    /// Takes in what was drawn and moves what moves; true when there is something new to show.
    pub(super) fn poll(&mut self, scene: Option<Scene>, shown: Look, still: bool) -> bool {
        let mut came = false;
        while let Some(answer) = &self.drawing {
            match answer.try_recv() {
                Ok((ix, pixels)) => {
                    self.article[ix] = Some(pixels);
                    came = true;
                }
                Err(TryRecvError::Disconnected) => self.drawing = None,
                Err(TryRecvError::Empty) => break,
            }
        }
        match self.look {
            None => self.look = Some((shown, shown, Instant::now())),
            Some((_, to, _)) if to != shown => {
                self.look = Some((to, shown, Instant::now()));
                came = true;
            }
            Some(_) => {}
        }
        if scene == Some(Scene::Shield) && !still {
            self.step_streaks();
        }
        came
    }

    fn frame(&self, wanted: usize) -> Option<&Pixels> {
        self.article.iter().take(wanted + 1).rev().chain(&self.article).flatten().next()
    }
}

/// How far each blocked block has left, from 0 to 1, in frame `ix` of `PAGE_FRAMES`.
fn gone_at(ix: usize) -> [f32; 2] {
    let (_, apart, length) = BLOCKS_LEAVE;
    let at = ix as f32 / PAGE_FRAMES as f32 * (apart + length);
    if ix >= PAGE_FRAMES { [1.0; 2] } else { [(at / length).min(1.0), ((at - apart) / length).clamp(0.0, 1.0)] }
}

pub(super) fn quart(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(4)
}

fn ease_in_out(t: f32) -> f32 {
    if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 }
}

/// `a` to `b` by `t`, channel by channel, alpha included where the colours carry one.
fn mix(a: u32, b: u32, t: f32) -> u32 {
    [24, 16, 8, 0].into_iter().fold(0, |out, shift| {
        let (x, y) = (((a >> shift) & 0xff) as f32, ((b >> shift) & 0xff) as f32);
        out | ((x + (y - x) * t).round() as u32) << shift
    })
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

fn rgba(r: u8, g: u8, b: u8, a: f32) -> Color {
    Color::srgba_u8(r, g, b, (a.clamp(0.0, 1.0) * 255.0).round() as u8)
}

fn whole() -> El {
    el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
}

pub(super) fn column() -> El {
    col().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).items_center().justify_center()
}

pub(super) fn shadow(y: f32, blur: f32, spread: f32, color: Color) -> Shadow {
    Shadow { y, blur: 2.0 * blur, spread, color, ..Shadow::default() }
}

/// `el` on the shadows of a card that floats `y` high with `blur` around it, as strong as `strength`.
pub(super) fn elevated(el: El, y: f32, blur: f32, strength: f32) -> El {
    let shades = [(0.18, 3.0 * y, 3.0 * blur), (0.28, y, blur), (0.25, 1.0, 2.0)];
    shades.into_iter().fold(el, |el, (a, y, blur)| el.box_shadow(shadow(y, blur, 0.0, Color::BLACK.alpha(f32::min(a * strength, 1.0)))))
}

/// What one scene draws with: the stage's colours, its scale and how long it has been open.
pub(super) struct Paints<'a> {
    pub(super) s: &'a State,
    pub(super) setup: &'a Setup,
    pub(super) c: LookColours,
    pub(super) shown: Look,
    /// The look before, and how far the one shown has replaced it.
    was: (Look, f32),
    /// The progress of the opening behind the scene.
    lake: f32,
    /// How strongly the stars show, 0 on a look without them.
    stars: f32,
    size: (f32, f32),
    pub(super) k: f32,
    pub(super) still: bool,
    pub(super) age: f32,
}

impl Paints<'_> {
    pub(super) fn u(&self, v: f32) -> f32 {
        v * self.k
    }

    pub(super) fn fg(&self) -> Color {
        Color::srgb(self.c.text)
    }

    pub(super) fn fg2(&self) -> Color {
        Color::srgba(self.c.muted)
    }

    fn light(&self) -> bool {
        let part = |shift: u32| ((self.c.text >> shift) & 0xff) as f32 / 255.0;
        0.2126 * part(16) + 0.7152 * part(8) + 0.0722 * part(0) < 0.5
    }

    /// The fill of a chosen segment: a faint light on a dark stage, near white on a light one.
    pub(super) fn lit(&self) -> Color {
        Color::WHITE.alpha(if self.light() { 0.9 } else { 0.14 })
    }

    /// The shadow of what floats over the stage, small and soft on a light one.
    pub(super) fn shade(&self, y: f32, blur: f32, spread: f32, strength: f32) -> Shadow {
        let (k, color) = if self.light() { (0.5, Color::srgb(0x142846).alpha(0.35 * strength)) } else { (1.0, Color::BLACK.alpha(strength)) };
        shadow(self.u(k * y), self.u(k * blur), self.u(k * spread), color)
    }

    fn rising(&self, el: El, since: f32, travel: f32) -> El {
        if self.still || since >= 1.1 {
            return el;
        }
        let since = since.max(0.0);
        el.opacity(quart(since / 0.9)).opacity_motion(Anim::INSTANT).offset(0.0, travel * (1.0 - quart(since / 1.1))).offset_motion(Anim::INSTANT)
    }

    /// `el` rising into place with the scene, `ix` steps after the first.
    pub(super) fn rise(&self, el: El, ix: usize) -> El {
        self.rising(col().items_center().child(el), self.age - DELAYS[ix], 14.0)
    }

    pub(super) fn words(&self, words: impl Into<String>, size: f32, weight: f32) -> El {
        let size = self.u(size);
        text(words.into()).font(TextStyle::new(size, weight).lh((size * LINE).round())).color(self.fg())
    }

    pub(super) fn h1(&self, words: &str) -> El {
        text(words.to_owned()).font(TextStyle::new(self.u(54.0), 600.0).lh(self.u(54.0 * 1.04))).color(self.fg()).role("heading")
    }

    fn sub(&self, words: String) -> El {
        let style = TextStyle::new(self.u(17.0), 400.0).lh(self.u(17.0 * 1.5));
        text(words).font(style).color(self.fg2()).wrap().align(Align::Center).mt(self.u(14.0)).max_w(self.u(520.0))
    }

    /// `el` on the stage's glass, which its shadow shows through; what goes on it is added after.
    fn on_glass(&self, el: El, radius: f32, (fill, line): (Color, Color), shade: Shadow) -> El {
        let radius = self.u(radius);
        el.radius(radius)
            .box_shadow(shade)
            .child(whole().radius(radius).backdrop_blur(rune::BackdropBlur::new(self.u(14.0))).fill(fill).border(1.0, line).a11y_hidden())
    }

    pub(super) fn glass(&self, el: El, radius: f32) -> El {
        self.on_glass(el, radius, (Color::srgba(self.c.glass), Color::srgba(self.c.line)), self.shade(20.0, 40.0, -24.0, 0.6))
    }

    pub(super) fn over(&self, key: &str) -> bool {
        self.setup.tour.over.as_deref() == Some(key)
    }

    /// `el` lifted by `by` points while the pointer is over it.
    fn lifts(&self, el: El, key: &str, by: f32) -> El {
        let over = self.over(key);
        let length = if self.still { Duration::ZERO } else { [HOVER_OUT, HOVER_IN][usize::from(over)] };
        watched(el, key).offset(0.0, if over { -self.u(by) } else { 0.0 }).offset_motion(Curve::tween(length.as_secs_f32(), Easing::EASE_OUT))
    }

    pub(super) fn cta(&self, label: &'static str, act: fn(&mut State, &mut Tx)) -> El {
        let key = "setup-next";
        let glow = shadow(self.u(10.0), self.u(30.0), self.u(-10.0), rgba(90, 168, 240, 0.6));
        let button = row().key(key).role("button").label(label).focusable(true).h(self.u(46.0)).px(self.u(24.0)).gap(self.u(10.0)).radius(self.u(23.0));
        let ink = Color::srgb(self.c.button[1]);
        let button = button.center_y().fill(Color::srgb(self.c.button[0])).box_shadow(glow).on_press(move |s: &mut State, tx: &mut Tx| act(s, tx));
        let hint = TextStyle::new(self.u(10.0), 400.0);
        let hint = if cfg!(target_os = "macos") { hint.mono() } else { hint };
        let key_hint = text("↵").font(hint).color(ink.alpha(0.5)).a11y_hidden();
        let button = button.child(self.words(label, 15.0, 600.0).color(ink)).child(key_hint);
        col().mt(self.u(34.0)).child(self.lifts(button, key, 1.0))
    }

    /// Words to press, in the text's colour while the pointer is over them.
    fn ghost(&self, key: &'static str, words: String, size: f32, act: fn(&mut State)) -> El {
        let colour = if self.over(key) { self.fg() } else { self.fg2() };
        let line = text(words.clone()).font(TextStyle::new(size, 400.0).lh((size * LINE).round())).color(colour);
        let button = row().key(key).role("button").label(words).focusable(true).radius(4.0).motion(crate::design::motion::BLEND);
        watched(button, key).on_press(move |s: &mut State| act(s)).child(line)
    }

    fn segments<T: Copy + PartialEq + 'static>(
        &self,
        key: &'static str,
        label: &'static str,
        choices: Vec<(T, &'static str)>,
        current: T,
        pick: impl Fn(&mut State, T) + Clone + 'static,
    ) -> El {
        let values: Vec<T> = choices.iter().map(|c| c.0).collect();
        let segments = choices.into_iter().enumerate().map(|(ix, (value, words))| {
            let on = value == current;
            let segment = row().key(format!("{key}-{ix}")).role("radio").label(words).checked(on).focusable(true);
            let (values, by_key, pick) = (values.clone(), pick.clone(), pick.clone());
            let segment = arrows(segment, key, ix, values.len(), move |s, to| by_key(s, values[to]));
            let segment = segment.px(self.u(16.0)).py(self.u(7.0)).radius(self.u(17.0)).on_press(move |s: &mut State| pick(s, value));
            let segment = if on { segment.fill(self.lit()) } else { segment };
            segment.child(self.words(words, 12.5, 500.0).color(if on { self.fg() } else { self.fg2() }))
        });
        let track = self.glass(row().role("radiogroup").label(label), 21.0).padding(self.u(3.0) + 1.0).gap(self.u(2.0));
        track.mt(self.u(22.0)).children(segments)
    }
}

pub(super) fn watched(el: El, key: &str) -> El {
    let key = key.to_owned();
    el.on_hover_change(move |s: &mut State, inside: bool, _: &mut Tx| {
        let Some(setup) = &mut s.setup else { return };
        if inside {
            setup.tour.over = Some(key.clone());
        } else if setup.tour.over.as_deref() == Some(&key) {
            setup.tour.over = None;
        }
    })
}

/// The drifting lights, the stars and the vignette behind every scene.
fn atmosphere(p: &Paints) -> El {
    let ((w, h), c) = (p.size, &p.c);
    let elapsed = if p.still { 0.0 } else { p.setup.tour.born.elapsed().as_secs_f32() };
    let (sx, sy) = (w / STAGE.0, h / STAGE.1);
    let swing = |period: f32, reverse: bool| {
        let t = (elapsed / period).rem_euclid(2.0);
        let t = if t > 1.0 { 2.0 - t } else { t };
        ease_in_out(if reverse { 1.0 - t } else { t })
    };
    let lights = [
        (190.0, 50.0, 400.0, c.glow[0], 0.35 / 0.55 * c.lights[0], (120.0, 60.0, 1.1), swing(22.0, false)),
        (1000.0, 310.0, 330.0, c.glow[1], 0.16 / 0.28 * c.lights[1], (-100.0, -40.0, 0.92), swing(26.0, false)),
        (550.0, 770.0, 420.0, c.low_glow, 0.45 / 0.6 * c.lights[2], (120.0, 60.0, 1.1), swing(30.0, true)),
    ];
    let lights = lights.map(|(x, y, r, colour, a, (dx, dy, grow), t)| Prim::Circle {
        center: ((x + dx * t) * sx, (y + dy * t) * sy),
        radius: r * (1.0 + (grow - 1.0) * t) * sx.max(sy),
        paint: Paint::Radial { inner: colour << 8 | (a * 255.0).round() as u32, outer: colour << 8 },
    });
    let stars = (0..140).filter(|_| p.stars > 0.0).fold(Shape::new(), |shape, i| {
        let r = if hash(i, 3) < 0.9 { 0.5 + hash(i, 4) * 0.6 } else { 1.2 };
        let at = [hash(i, 1) * w - r, hash(i, 2) * h * 0.8 - r, 2.0 * r, 2.0 * r];
        shape.rounded_rect(at, r, rgba(0xdc, 0xec, 0xff, (0.15 + hash(i, 5) * 0.6) * 0.7 * p.stars))
    });
    let edge = Color::srgba(c.vignette);
    let bands = [
        ([0.0, 0.0, w, h * 0.3], 0.0),
        ([0.0, h * 0.6, w, h * 0.4], PI),
        ([0.0, 0.0, w * 0.22, h], 3.0 * FRAC_PI_2),
        ([w * 0.78, 0.0, w * 0.22, h], FRAC_PI_2),
    ];
    let clear = edge.alpha(0.0);
    let vignette = bands
        .into_iter()
        .fold(Shape::new(), |shape, (at, angle)| shape.rounded_rect_gradient(at, 0.0, ShapeGradient::linear_angle(angle, [(0.0, clear), (1.0, edge)])));
    let layer = |shape: Shape| el().absolute(0.0, 0.0).size(w, h).shape(shape);
    let lights = crate::backdrop::paint(lights.into(), [w, h], Color::TRANSPARENT);
    whole().clip_rounded(0.0).a11y_hidden().children(lights).child(layer(stars)).child(layer(vignette))
}

/// The opening's lake and range, playing or moving on after it, behind every scene. What it
/// replaces, the place it was skipped at or another look's, fades out under it.
fn scenery(p: &Paints) -> El {
    let (w, h) = p.size;
    let skipped = p.setup.tour.skipped;
    let leaving = skipped.map(|(at, since)| ((p.shown, at), since.elapsed().as_secs_f32() / SKIPS)).filter(|(_, part)| *part < 1.0);
    let recoloured = if p.was.0.glide_palette() == p.shown.glide_palette() { 1.0 } else { p.was.1 };
    let (before, part) = leaving.unwrap_or(((p.was.0, p.lake), recoloured));
    let part = if p.still { 1.0 } else { part };
    // The sky and its three lights are the stage's own.
    let layer = |(look, at): (Look, f32), part: f32| {
        let prims = opening::frame_in(&look.glide_palette(), w, h, at).into_iter().skip(4);
        prims.map(|prim| if part < 1.0 { dim(prim, part) } else { prim }).collect::<Vec<_>>()
    };
    let mut prims = if part < 1.0 { layer(before, 1.0 - part) } else { Vec::new() };
    prims.extend(layer((p.shown, p.lake), part));
    whole().clip_rounded(0.0).a11y_hidden().children(crate::backdrop::paint(prims, [w, h], Color::TRANSPARENT))
}

/// The brand, Skip and the progress dots over every scene but the first.
fn chrome(p: &Paints, scene: Scene, (lead, trail): (f32, f32)) -> El {
    let beside = lead > 0.0;
    let line = |words: &'static str| text(words).font(TextStyle::new(13.0, 600.0).lh(21.0)).color(p.fg());
    let (left, middle) = if beside { (BESIDE_BUTTONS, crate::design::size::HEADER / 2.0) } else { (28.0, 35.0) };
    let brand = row().absolute(left, middle - 11.0).h(22.0).gap(9.0).center_y();
    let brand = brand.a11y_hidden().child(mark(p.setup, 22.0)).child(line(WORDMARK));
    let skip = row().pin(None, Some(middle - 11.0), Some(28.0 + trail), None).h(22.0).center_y().child(p.ghost(
        "setup-skip",
        SKIP.to_owned(),
        12.0,
        State::setup_skip,
    ));
    let dots = Scene::ALL.into_iter().map(|to| {
        let on = to == scene;
        let dot = el().h(6.0).w(if on { 22.0 } else { 6.0 }).radius(3.0).fill(if on { p.fg() } else { Color::srgba(p.c.dots) });
        let hit = row().key(format!("setup-dot-{}", to.index())).role("tab").label(to.heading()).a11y_selected(on).focusable(true).h(18.0).px(3.0).center();
        hit.radius(6.0).on_press(move |s: &mut State| s.setup_go(to)).child(dot)
    });
    let dots = row().pin(Some(0.0), None, Some(0.0), Some(DOTS - 18.0)).justify_center().child(row().role("tablist").label("Steps").children(dots));
    whole().child(brand).child(skip).child(dots)
}

pub(super) fn mark(setup: &Setup, side: f32) -> El {
    let mark = el().size(side, side).a11y_hidden();
    match &setup.mark {
        Some(pixels) => mark.pixels_fit(pixels, SurfaceFit::Stretch),
        None => mark,
    }
}

/// The name's letters and where each stands across a `w` × `h` window.
pub(super) fn letters(w: f32, h: f32) -> Vec<(f32, El)> {
    let name = glide::name(w, h, 1.0);
    let style = TextStyle::new(name.size, 700.0).lh(name.size);
    let wide = |words: &str| rune::text::measure(words, &[], style, None).0;
    let left = name.centre_x - wide(WORDMARK) / 2.0;
    let letter = |(at, ch): (usize, char)| {
        let ch = ch.to_string();
        (left + wide(&WORDMARK[..at + ch.len()]) - wide(&ch), text(ch).font(style).a11y_hidden())
    };
    WORDMARK.char_indices().map(letter).collect()
}

/// The icon, the name and what Tarn is, where the opening lands them, and the button after it.
fn hello(p: &Paints) -> El {
    let ((w, h), t) = (p.size, p.lake);
    let palette = p.shown.glide_palette();
    let landing = |el: El, opacity: f32| if opacity < 1.0 { el.opacity(opacity).opacity_motion(Anim::INSTANT) } else { el };
    let ((rect, seen), name, tagline) = (opening::icon(w, h, t), glide::name(w, h, 1.0), opening::tagline(w, h, t));
    let icon = landing(p.rising(mark(p.setup, rect.w).absolute(rect.x, rect.y), p.age, 14.0), seen);
    let letters = letters(w, h).into_iter().enumerate().map(|(ix, (x, letter))| {
        let at = opening::letter(w, h, t, ix);
        landing(p.rising(letter.color(Color::srgba(palette.name)).absolute(x, at.top), p.age - 0.08 * ix as f32, 22.0), at.opacity)
    });
    let title = el().absolute(name.centre_x - 1.5 * name.size, name.top).size(3.0 * name.size, name.size).role("heading").label(WORDMARK);
    let centred = |top: f32| col().absolute(name.centre_x - w, top).w(2.0 * w).items_center();
    let says = text(Scene::Hello.body()).font(TextStyle::new(tagline.size, 400.0).lh(tagline.size)).color(Color::srgba(palette.tagline));
    let button = p.s.intro.is_none().then(|| {
        let later = Paints { k: name.size / glide::NAME_SIZE, c: p.c, age: p.setup.clear.elapsed().as_secs_f32(), ..*p };
        let top = opening::tagline(w, h, 1.0).top + tagline.size * 1.5;
        centred(top).child(later.rise(later.cta(Scene::Hello.primary(), State::setup_primary), 0))
    });
    let says = landing(centred(tagline.top).child(p.rise(says, 3)), tagline.opacity);
    whole().child(icon).child(title).children(letters).child(says).children(button)
}

fn bring(p: &Paints) -> El {
    let (s, setup) = (p.s, p.setup);
    let mut sources: Vec<_> = FROM.into_iter().filter(|(source, _)| source.here()).collect();
    sources.sort_by_key(|from| setup.browser_icon(*from).is_none());
    sources.truncate(sources.iter().filter(|from| setup.browser_icon(**from).is_some()).count().max(6));
    let (order, len) = (sources.clone(), sources.len());
    let tiles = sources.into_iter().enumerate().map(|(ix, from)| {
        let (source, only) = from;
        let (on, name) = (setup.flow.picked(source, only), only.map_or(source.label(), import::Browser::name));
        let key = format!("setup-source-{ix}");
        let order = order.clone();
        let tile = col().key(key.clone()).role("radio").label(name).checked(on).focusable(true).size(p.u(112.0), p.u(120.0));
        let tile = arrows(tile, "setup-source", ix, len, move |s, to| s.setup_source(order[to])).on_press(move |s: &mut State| s.setup_source(from));
        let tile = if on {
            let ring = Shadow { spread: p.u(4.0), color: rgba(90, 168, 240, 0.15), ..Shadow::default() };
            p.on_glass(tile, 20.0, (rgba(120, 180, 255, 0.12), rgba(160, 205, 255, 0.6)), ring)
        } else {
            p.glass(tile, 20.0)
        };
        let label = p.words(name, 12.5, 400.0).color(if on { p.fg() } else { p.fg2() });
        p.lifts(tile.center().gap(p.u(10.0)), &key, 3.0).child(source_tile(setup, from, p.u(56.0))).child(label)
    });
    let tiles = row().mt(p.u(36.0)).gap(p.u(14.0)).role("radiogroup").label("The browser you come from").children(tiles);
    let kinds = setup.flow.bring_kinds();
    let sheet = (!kinds.is_empty()).then(|| {
        let cells = kinds.iter().enumerate().map(|(ix, kind)| {
            let length = if *kind == Kind::History { 1.3 } else { 0.9 };
            let count = setup.count_brought(ix, length, p.still).map_or_else(|| "–".to_owned(), thousands);
            let cell = col().grow(1.0).w(0.0).px(p.u(14.0)).py(p.u(12.0)).radius(p.u(13.0)).fill(p.fg().alpha(0.05)).gap(p.u(2.0));
            cell.child(p.words(count, 22.0, 600.0)).child(p.words(kind.label(), 11.5, 400.0).color(p.fg2()))
        });
        let at = setup.flow.choices.source.map_or(0, |x| x as usize);
        let sheet = p.glass(row().key(format!("setup-kinds-{at}")), 18.0).mt(p.u(18.0)).w(p.u(520.0)).padding(p.u(6.0) + 1.0).gap(p.u(4.0));
        sheet.transition(Transition::offset(0.0, 8.0)).children(cells)
    });
    let note = setup.flow.bring_note().map(|n| p.words(n, 13.0, 400.0).color(p.fg2()).wrap().align(Align::Center).mt(p.u(18.0)).max_w(p.u(520.0)));
    let main = if setup.flow.bring() == Bring::Running { "Importing…" } else { Scene::Bring.primary() };
    column()
        .child(p.rise(p.h1(Scene::Bring.heading()), 1))
        .child(p.rise(p.sub(Scene::Bring.body()), 2))
        .child(p.rise(tiles, 3))
        .children(sheet)
        .children(note)
        .children(error(p, s))
        .child(p.rise(p.cta(main, State::setup_primary), 4))
        .child(p.rise(p.ghost("setup-fresh", START_FRESH.to_owned(), p.u(13.0), State::setup_fresh).mt(p.u(14.0)), 5))
}

pub(super) fn error(p: &Paints, s: &State) -> Option<El> {
    let words = p.setup.error.clone()?;
    let words = p.words(words, 12.0, 400.0).color(s.palette(s.drawn_dark.get()).warning);
    Some(words.key("setup-error").role("status").wrap().align(Align::Center).mt(p.u(12.0)).max_w(p.u(520.0)))
}

/// The requests that stop at the edge of the page, as streaks that burst into sparks.
fn streaks(p: &Paints) -> El {
    let k = p.k;
    let shape = p.setup.tour.streaks.iter().fold(Shape::new(), |shape, s| {
        let (from, to) = ((s.x - s.len).max(TEXT_END), s.x.min(EDGE - 4.0));
        let along = |at: f32| {
            let t = (at - (s.x - s.len)) / s.len;
            rgba(255, (120.0 + 50.0 * t) as u8, (120.0 + 40.0 * t) as u8, 0.85 * t)
        };
        let shape = if (!s.hit || s.life > 0.7) && to > from {
            let colours = ShapeGradient::linear_angle(FRAC_PI_2, [(0.0, along(from)), (1.0, along(to))]);
            shape.rounded_rect_gradient([from * k, (s.y - 0.7) * k, (to - from) * k, 1.4 * k], 0.0, colours)
        } else {
            shape
        };
        s.sparks
            .iter()
            .filter(|[x, _, _, _, life]| *life > 0.0 && *x >= TEXT_END)
            .fold(shape, |shape, [x, y, _, _, life]| shape.rounded_rect([x * k, y * k, 1.6 * k, 1.6 * k], 0.0, rgba(170, 215, 255, *life)))
    });
    whole().a11y_hidden().shape(shape)
}

/// The sample article, leaning, whose blocks leave once the streaks have stopped at the edge.
fn article(p: &Paints) -> El {
    let (w, h) = (ARTICLE.0 as f32, ARTICLE.1 as f32);
    let wanted = ((p.age - BLOCKS_LEAVE.0) / (BLOCKS_LEAVE.1 + BLOCKS_LEAVE.2) * PAGE_FRAMES as f32).clamp(0.0, PAGE_FRAMES as f32) as usize;
    let frame = p.setup.tour.frame(if p.still { PAGE_FRAMES } else { wanted });
    let (across, down) = (LEAN.0 * TILT, LEAN.1 * TILT);
    // The page turns about its nearest edge, so it stands a little further away than flat.
    let away = across.sin().abs() * w / 2.0 + down.sin().abs() * h / 2.0;
    let share = EYE / (EYE + away);
    let shade = el()
        .absolute(p.u(PAGE_AT.0 + 10.0), p.u(PAGE_AT.1 + 14.0))
        .size(p.u(w * 0.96), p.u(h - 28.0))
        .radius(p.u(14.0))
        .box_shadow(p.shade(50.0, 100.0, -40.0, 0.8));
    let page = frame.map(|pixels| {
        let (pw, ph) = (w * share, h * share);
        let page = el().absolute(p.u(PAGE_AT.0 + (w - pw) / 2.0), p.u(PAGE_AT.1 + (h - ph) / 2.0)).size(p.u(pw), p.u(ph));
        let page = page.perspective(p.u(EYE)).rotate_y(across).rotate_x(-down).label("A sample page, built into Tarn").key("setup-sample");
        let shown = if p.still { 1.0 } else { quart(p.age - 0.3) };
        page.opacity(shown).opacity_motion(Anim::INSTANT).pixels_fit(pixels, SurfaceFit::Stretch)
    });
    whole().child(shade).children(page)
}

fn shield(p: &Paints) -> El {
    let level = p.s.shield();
    let light = rgba(140, 200, 255, 0.9);
    let edge = el().absolute(p.u(546.0), p.u(120.0)).size(p.u(10.0), p.u(420.0)).radius(p.u(5.0)).opacity(0.9);
    let edge = edge
        .box_shadow(shadow(0.0, p.u(6.0), 0.0, light.alpha(0.5)))
        .child(whole().radius(p.u(5.0)).linear_gradient(PI, [(0.0, light.alpha(0.0)), (0.5, light)]));
    let count = p.setup.count(level, p.still);
    let number = text(count.to_string()).key("setup-stopped").font(TextStyle::new(p.u(64.0), 600.0).lh(p.u(64.0))).color(p.fg());
    let label = text(SAMPLE_LABEL).font(TextStyle::new(p.u(14.0), 400.0).lh(p.u(14.0 * 1.3))).color(p.fg2()).wrap().max_w(p.u(150.0)).pb(p.u(4.0));
    let count = row().key("setup-count").mt(p.u(28.0)).items_end().gap(p.u(12.0)).child(number).child(label);
    let levels = ShieldLevel::ALL.map(|level| (level, shield_label(level)));
    let note = p.words(shield_note(level), 12.5, 400.0).color(p.fg2()).wrap().mt(p.u(10.0)).min_h(p.u(18.0));
    let left = col().pin(Some(p.u(100.0)), Some(0.0), None, Some(0.0)).w(p.u(TEXT_END - 100.0)).justify_center().items_start();
    let left = left
        .child(p.rise(p.h1(Scene::Shield.heading()).wrap(), 1))
        .child(p.rise(p.sub(Scene::Shield.body()).align(Align::Start).max_w(p.u(380.0)), 2))
        .child(p.rise(count, 3))
        .child(p.rise(p.segments("setup-level", "Shield level", levels.into(), level, State::setup_level), 4))
        .child(p.rise(note, 4))
        .children(error(p, p.s))
        .child(p.rise(p.cta(Scene::Shield.primary(), State::setup_primary), 5));
    let ((w, h), (sw, sh)) = (p.size, (p.u(STAGE.0), p.u(STAGE.1)));
    let stage = el().absolute((w - sw).max(0.0) / 2.0, (h - sh).max(0.0) / 2.0).size(sw, sh);
    stage.child(streaks(p)).child(edge).child(article(p)).child(left)
}

/// The light over the Shield card, which follows the pointer.
fn glare(s: &State) -> El {
    let (w, h) = shield_face::SIZE;
    let ((x, y), facing) = (s.shield_card_aim().map_or((0.3, 0.0), |(x, y)| ((x + 1.0) / 2.0, (y + 1.0) / 2.0)), Color::WHITE.alpha(0.22));
    let reach = 2.0 * GLARE;
    let at = |v: f32, size: f32| (v * size).clamp(reach, size - reach) - GLARE / 2.0;
    let shine = shadow(0.0, GLARE, 0.0, facing);
    let shine = el().absolute(at(x, w), at(y, h)).size(GLARE, GLARE).radius(GLARE / 2.0).box_shadow(shine).box_shadow(shine);
    whole().clip_rounded(crate::design::radius::card()).inert().a11y_hidden().child(shine)
}

/// The Shield card as it stands on the stage, with its light.
pub(super) fn card_face(s: &State) -> Option<El> {
    let strength = s.shown_theme(s.drawn_dark.get()).active.parsed.tokens.shadow;
    let card = s.shield_card()?;
    Some(elevated(el().radius(18.0), 5.0, 9.0, strength).child(shield_face::view(s, &card)).child(glare(s)))
}

fn card(p: &Paints) -> El {
    let s = p.s;
    let heading = Scene::Card.heading();
    let at = heading.find(", ").map_or(heading.len(), |at| at + 1);
    let title = col().items_center().role("heading").label(heading).children([&heading[..at], heading[at..].trim_start()].map(|line| p.h1(line).a11y_hidden()));
    let hint = p.words(tour::card_hint(Client::Desktop), 12.0, 400.0).color(p.fg2()).mt(p.u(22.0));
    column()
        .child(p.rise(title, 1))
        .child(p.rise(col().mt(p.u(34.0)).children(card_face(s)), 2))
        .child(p.rise(hint, 3))
        .children(error(p, s))
        .child(p.rise(p.cta(Scene::Card.primary(), State::setup_primary), 4))
        .child(p.rise(p.ghost("setup-details", format!("{EVERY_DETAIL} ›"), p.u(13.0), State::setup_details).mt(p.u(14.0)), 5))
}

/// The scene that is open, over the whole window, and the colour of its text; none while setup waits or asks about a detail.
pub fn view(s: &State, (w, h): (f32, f32), room: (f32, f32)) -> Option<(El, Color)> {
    let setup = s.setup_shown()?;
    let scene = setup.flow.scene()?;
    let still = s.still();
    let shown = s.setup_stage_look();
    let (from, to, since) = setup.tour.look.unwrap_or((shown, shown, setup.tour.born));
    let t = if still { 1.0 } else { ease_in_out((since.elapsed().as_secs_f32() / RECOLOUR).min(1.0)) };
    if s.intro.is_some() && setup.tour.began.get().is_none() {
        setup.tour.began.set(Some(Instant::now()));
    }
    let lake = if still { 1.0 } else { setup.tour.lake() };
    let stars = |look: Look| if look.stars() { 1.0 } else { 0.0 };
    let p = Paints {
        s,
        setup,
        c: mixed(from.colours(), to.colours(), t),
        shown,
        was: (from, t),
        lake,
        stars: stars(from) + (stars(to) - stars(from)) * t,
        size: (w, h),
        k: (w / STAGE.0).min(h / STAGE.1).min(1.0),
        still,
        age: setup.since.elapsed().as_secs_f32(),
    };
    let body = match scene {
        Scene::Hello => hello(&p),
        Scene::Bring => bring(&p),
        Scene::Look => look::view(&p),
        Scene::Shield => shield(&p),
        Scene::Card => card(&p),
    };
    let ground = Shape::new().rounded_rect_gradient(
        [0.0, 0.0, w, h],
        0.0,
        ShapeGradient::linear_angle(PI, [(0.0, Color::srgb(p.c.stage[0])), (1.0, Color::srgb(p.c.stage[1]))]),
    );
    let stage = el().key("setup").label("Set up Tarn").w_full().h_full().clip_rounded(0.0).motion(crate::design::motion::INSTANT);
    let stage = stage.on_key_preview(flow::stage_key).child(el().absolute(0.0, 0.0).size(w, h).shape(ground)).child(atmosphere(&p));
    let stage = stage.child(scenery(&p));
    let stage = stage.child(whole().key(format!("setup-{}", scene.index())).child(body));
    let stage = stage.child(el().pin(Some(0.0), Some(0.0), Some(0.0), None).h(TITLE_BAR).window_drag());
    let stage = stage.children(scene.chrome().then(|| chrome(&p, scene, room)));
    let toast = crate::toast::view(s, s.toast.as_ref()).map(|toast| {
        if scene != Scene::Shield {
            return toast;
        }
        let left = (w - p.u(STAGE.0)).max(0.0) / 2.0 + p.u(EDGE);
        el().absolute(left, 0.0).size(w - left - space::S6, h - DOTS).child(toast)
    });
    let stage = stage.children(toast);
    Some((stage, p.fg()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sample_articles_blocks_leave_one_after_the_other() {
        assert_eq!((gone_at(0), gone_at(PAGE_FRAMES)), ([0.0; 2], [1.0; 2]));
        for ix in 0..PAGE_FRAMES {
            let ([a, b], next) = (gone_at(ix), gone_at(ix + 1));
            assert!(b <= a && next[0] >= a && next[1] >= b, "{ix}");
        }
        let (w, h, _) = raster_with(&tour::article_svg(gone_at(3)), 1, &SERIF).expect("the article draws");
        assert!((w as f32 / h as f32 - ARTICLE.0 as f32 / ARTICLE.1 as f32).abs() < 0.01);
    }

    #[test]
    fn a_skipped_opening_goes_to_its_end_and_a_landed_one_plays_on() {
        let mut t = Tour::new();
        assert!(t.lake() >= 1.0, "without an intro the lake has long landed");
        t.play();
        assert_eq!(t.lake(), 0.0);
        assert!(t.skip() && t.lake() >= 1.0 && t.skipped.is_some_and(|(at, _)| at == 0.0));
        let landed = Instant::now().checked_sub(opening::DURATION.mul_f32(opening::LANDS + 0.01));
        (t.began, t.skipped) = (Cell::new(landed), None);
        assert!(!t.skip() && t.lake() < 1.0 && t.skipped.is_none());
    }

    #[test]
    fn a_colour_changes_channel_by_channel() {
        assert_eq!((mix(0x1020_30ff, 0x3040_5000, 0.0), mix(0x1020_30ff, 0x3040_5000, 1.0)), (0x1020_30ff, 0x3040_5000));
        assert_eq!(mix(0x0010_2030, 0x0030_4050, 0.5), 0x0020_3040);
    }

    #[test]
    fn streaks_burst_at_the_edge_and_go() {
        let mut t = Tour::new();
        t.spawn();
        for _ in 0..400 {
            t.stepped = Instant::now() - Duration::from_millis(17);
            t.step_streaks();
            assert!(t.streaks.iter().all(|s| s.x < EDGE + 14.0 && s.life <= 1.0));
        }
        assert!(t.streaks.len() < 60, "{}", t.streaks.len());
    }
}
