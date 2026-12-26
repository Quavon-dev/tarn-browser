//! The first start's five scenes over the whole window: they are laid out on a stage of their own
//! size and scaled down to a smaller window. Everything that moves is drawn from the time passed.

use std::cell::{OnceCell, RefCell};
use std::f32::consts::{FRAC_PI_2, PI};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use browser_core::backdrop::{Paint, Prim};
use browser_core::motion::{HOVER_IN, HOVER_OUT};
use browser_core::onboarding::import_step::Kind;
use browser_core::onboarding::tour::{ARTICLE, ArrowKey, EVERY_DETAIL, LookColours, SKIP, TourFocus, WORDMARK, arrow_key, tabs_label};
use browser_core::onboarding::{glide, shield_label};
use browser_core::tilt::TILT;
use rune::{Align, Anim, Curve, Easing, Shadow, ShapeGradient, Waker};

use super::flow::placement;
use super::*;
use crate::settings::shield_image::raster_with;

const STAGE: (f32, f32) = (1120.0, 700.0);
const DELAYS: [f32; 6] = [0.0, 0.12, 0.24, 0.38, 0.55, 0.75];
const RECOLOUR: f32 = 1.2;
/// The look previews: their size and how many glyphs their lake is across.
const PREVIEW: (f32, f32) = (280.0, 176.0);
const GLYPHS: i32 = 70;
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
/// The glide at rest, just before it fades, which Hello keeps faintly behind it.
const SETTLED: f32 = 0.94;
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

/// The opening's lake, and the size and look it was drawn for.
type Settled = ((f32, f32, Look), Vec<Prim>);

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
    lakes: OnceCell<[Vec<Prim>; 3]>,
    settled: RefCell<Option<Settled>>,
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
            lakes: OnceCell::new(),
            settled: RefCell::default(),
            article: Vec::new(),
            drawing: None,
        }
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

fn column() -> El {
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

fn faded(prim: Prim, by: f32) -> Prim {
    match prim {
        Prim::Text { origin, text, size, color } => {
            Prim::Text { origin, text, size, color: (color & 0xffff_ff00) | ((color & 0xff) as f32 * by).round() as u32 }
        }
        other => other,
    }
}

/// A shade that dies away inside its rectangle, so that no edge of it shows.
pub(super) fn unboxed(prim: Prim) -> Prim {
    match prim {
        Prim::Rect { rect: r, paint: paint @ Paint::Radial { .. }, .. } => {
            Prim::Circle { center: (r.x + r.w / 2.0, r.y + r.h / 2.0), radius: r.w.min(r.h) / 2.0, paint }
        }
        other => other,
    }
}

fn scaled(prim: &Prim, k: f32) -> Prim {
    match prim {
        Prim::Text { origin, text, size, color } => Prim::Text { origin: (origin.0 * k, origin.1 * k), text: text.clone(), size: size * k, color: *color },
        other => other.clone(),
    }
}

/// What one scene draws with: the stage's colours, its scale and how long it has been open.
struct Paints<'a> {
    s: &'a State,
    setup: &'a Setup,
    c: LookColours,
    shown: Look,
    /// How strongly the stars show, 0 on a look without them.
    stars: f32,
    size: (f32, f32),
    k: f32,
    still: bool,
    age: f32,
}

impl Paints<'_> {
    fn u(&self, v: f32) -> f32 {
        v * self.k
    }

    fn fg(&self) -> Color {
        Color::srgb(self.c.text)
    }

    fn fg2(&self) -> Color {
        Color::srgba(self.c.muted)
    }

    /// The fill of a chosen segment: a faint light on a dark stage, near white on a light one.
    fn lit(&self) -> Color {
        let part = |shift: u32| ((self.c.text >> shift) & 0xff) as f32 / 255.0;
        let light = 0.2126 * part(16) + 0.7152 * part(8) + 0.0722 * part(0) < 0.5;
        Color::WHITE.alpha(if light { 0.9 } else { 0.14 })
    }

    fn rising(&self, el: El, since: f32, travel: f32) -> El {
        if self.still || since >= 1.1 {
            return el;
        }
        let since = since.max(0.0);
        el.opacity(quart(since / 0.9)).opacity_motion(Anim::INSTANT).offset(0.0, travel * (1.0 - quart(since / 1.1))).offset_motion(Anim::INSTANT)
    }

    /// `el` rising into place with the scene, `ix` steps after the first.
    fn rise(&self, el: El, ix: usize) -> El {
        self.rising(col().items_center().child(el), self.age - DELAYS[ix], 14.0)
    }

    fn words(&self, words: impl Into<String>, size: f32, weight: f32) -> El {
        let size = self.u(size);
        text(words.into()).font(TextStyle::new(size, weight).lh((size * LINE).round())).color(self.fg())
    }

    fn h1(&self, words: &str) -> El {
        text(words.to_owned()).font(TextStyle::new(self.u(54.0), 600.0).lh(self.u(54.0 * 1.04))).color(self.fg()).role("heading")
    }

    fn sub(&self, words: String) -> El {
        let style = TextStyle::new(self.u(17.0), 400.0).lh(self.u(17.0 * 1.5));
        text(words).font(style).color(self.fg2()).wrap().align(Align::Center).mt(self.u(14.0)).max_w(self.u(520.0))
    }

    /// `el` on the stage's glass, which its shadow shows through; what goes on it is added after.
    fn on_glass(&self, el: El, radius: f32, (fill, line): (Color, Color), shade: Shadow) -> El {
        let radius = self.u(radius);
        el.radius(radius).box_shadow(shade).child(whole().radius(radius).fill(fill).border(1.0, line).a11y_hidden())
    }

    fn glass(&self, el: El, radius: f32) -> El {
        let shade = shadow(self.u(20.0), self.u(40.0), self.u(-24.0), Color::BLACK.alpha(0.6));
        self.on_glass(el, radius, (Color::srgba(self.c.glass), Color::srgba(self.c.line)), shade)
    }

    fn over(&self, key: &str) -> bool {
        self.setup.tour.over.as_deref() == Some(key)
    }

    /// `el` lifted by `by` points while the pointer is over it.
    fn lifts(&self, el: El, key: &str, by: f32) -> El {
        let over = self.over(key);
        let length = if self.still { Duration::ZERO } else { [HOVER_OUT, HOVER_IN][usize::from(over)] };
        watched(el, key).offset(0.0, if over { -self.u(by) } else { 0.0 }).offset_motion(Curve::tween(length.as_secs_f32(), Easing::EASE_OUT))
    }

    fn cta(&self, label: &'static str, act: fn(&mut State, &mut Tx)) -> El {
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
            let segment = segment.px(self.u(16.0)).py(self.u(7.0)).radius(self.u(9.0)).on_press(move |s: &mut State| pick(s, value));
            let segment = if on { segment.fill(self.lit()) } else { segment };
            segment.child(self.words(words, 12.5, 500.0).color(if on { self.fg() } else { self.fg2() }))
        });
        let track = self.glass(row().role("radiogroup").label(label), 12.0).padding(self.u(3.0) + 1.0).gap(self.u(2.0));
        track.mt(self.u(22.0)).children(segments)
    }
}

fn watched(el: El, key: &str) -> El {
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

/// The brand, Skip and the progress dots over every scene but the first.
fn chrome(p: &Paints, scene: Scene, (lead, trail): (f32, f32)) -> El {
    let beside = lead > 0.0;
    let line = |words: &'static str| text(words).font(TextStyle::new(13.0, 600.0).lh(21.0)).color(p.fg());
    let brand = row().absolute(if beside { BESIDE_BUTTONS } else { 28.0 }, if beside { 16.0 } else { 24.0 }).gap(9.0).center_y();
    let brand = brand.a11y_hidden().child(mark(p.setup, 22.0)).child(line(WORDMARK));
    let skip = col().pin(None, Some(26.0), Some(28.0 + trail), None).child(p.ghost("setup-skip", SKIP.to_owned(), 12.0, State::setup_skip));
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

/// The opening, on the last frame of the intro, which lands on it.
fn hello(p: &Paints) -> El {
    let (w, h) = p.size;
    let palette = p.shown.glide_palette();
    let (rect, _) = glide::icon(w, h, 1.0);
    let (name, tagline) = (glide::name(w, h, 1.0), glide::tagline(w, h, 1.0));
    let playing = p.s.intro.is_some();
    let lake = (!playing).then(|| {
        let of = (w, h, p.shown);
        let mut kept = p.setup.tour.settled.borrow_mut();
        if kept.as_ref().is_none_or(|(key, _)| *key != of) {
            let prims = glide::frame_in(&palette, w, h, SETTLED).into_iter().skip(1).filter(|prim| matches!(prim, Prim::Text { .. } | Prim::Rect { .. }));
            *kept = Some((of, prims.map(|prim| unboxed(faded(prim, 0.24))).collect()));
        }
        let prims = kept.as_ref().map(|(_, prims)| prims.clone()).unwrap_or_default();
        whole().clip_rounded(0.0).a11y_hidden().children(crate::backdrop::paint(prims, [w, h], Color::TRANSPARENT))
    });
    let icon = p.rising(mark(p.setup, rect.w).absolute(rect.x, rect.y), p.age, 14.0);
    let style = TextStyle::new(name.size, 700.0).lh(name.size);
    let wide = |words: &str| rune::text::measure(words, &[], style, None).0;
    let left = name.centre_x - wide(WORDMARK) / 2.0;
    let letters = WORDMARK.char_indices().enumerate().map(|(ix, (at, ch))| {
        let ch = ch.to_string();
        let x = wide(&WORDMARK[..at + ch.len()]) - wide(&ch);
        let letter = text(ch).font(style).color(Color::srgba(palette.name)).absolute(left + x, name.top).a11y_hidden();
        p.rising(letter, p.age - 0.08 * ix as f32, 22.0)
    });
    let title = el().absolute(left, name.top).size(wide(WORDMARK), name.size).role("heading").label(WORDMARK);
    let centred = |top: f32| col().absolute(name.centre_x - w, top).w(2.0 * w).items_center();
    let says = text(Scene::Hello.body()).font(TextStyle::new(tagline.size, 400.0).lh(tagline.size)).color(Color::srgba(palette.tagline));
    let button = (!playing).then(|| {
        let later = Paints { k: name.size / glide::NAME_SIZE, c: p.c, age: p.setup.clear.elapsed().as_secs_f32(), ..*p };
        centred(tagline.top + tagline.size * 1.5).child(later.rise(later.cta(Scene::Hello.primary(), State::setup_primary), 0))
    });
    whole().children(lake).child(icon).child(title).children(letters).child(centred(tagline.top).child(p.rise(says, 3))).children(button)
}

fn bring(p: &Paints) -> El {
    let (s, setup) = (p.s, p.setup);
    let mut sources: Vec<Source> = Source::ALL.into_iter().filter(|x| *x != Source::Fresh && x.here()).collect();
    sources.sort_by_key(|source| setup.browser_icon(*source).is_none());
    sources.truncate(6);
    let (order, len) = (sources.clone(), sources.len());
    let tiles = sources.into_iter().enumerate().map(|(ix, source)| {
        let on = setup.flow.choices.source == Some(source);
        let key = format!("setup-source-{ix}");
        let order = order.clone();
        let tile = col().key(key.clone()).role("radio").label(source.label()).checked(on).focusable(true).size(p.u(112.0), p.u(120.0));
        let tile = arrows(tile, "setup-source", ix, len, move |s, to| s.setup_source(order[to])).on_press(move |s: &mut State| s.setup_source(source));
        let tile = if on {
            let ring = Shadow { spread: p.u(4.0), color: rgba(90, 168, 240, 0.15), ..Shadow::default() };
            p.on_glass(tile, 20.0, (rgba(120, 180, 255, 0.12), rgba(160, 205, 255, 0.6)), ring)
        } else {
            p.glass(tile, 20.0)
        };
        let label = p.words(source.label(), 12.5, 400.0).color(if on { p.fg() } else { p.fg2() });
        p.lifts(tile.center().gap(p.u(10.0)), &key, 3.0).child(source_tile(setup, source, p.u(56.0))).child(label)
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

fn error(p: &Paints, s: &State) -> Option<El> {
    let words = p.setup.error.clone()?;
    let words = p.words(words, 12.0, 400.0).color(s.palette(s.drawn_dark.get()).warning);
    Some(words.key("setup-error").role("status").wrap().align(Align::Center).mt(p.u(12.0)).max_w(p.u(520.0)))
}

/// A look as a window in small: its gradient, its lake, its sidebar and its search field.
fn preview(look: Look, lake: &[Prim], p: &Paints) -> El {
    let c = look.colours();
    let (w, h) = (p.u(PREVIEW.0), p.u(PREVIEW.1));
    let angle = |a: u32, b: u32| ShapeGradient::linear_angle(PI, [(0.0, Color::srgb(a)), (1.0, Color::srgb(b))]);
    let side = w * 0.22;
    let ink = Color::srgb(c.window_text);
    let over = (0..3).fold(
        Shape::new().rounded_rect([0.0, 0.0, side, h], 0.0, Color::srgb(c.side)).rounded_rect([side - 1.0, 0.0, 1.0, h], 0.0, ink.alpha(0.06)),
        |shape, ix| shape.rounded_rect([p.u(9.0 + 8.0 * ix as f32), p.u(9.0), p.u(5.0), p.u(5.0)], p.u(2.5), ink.alpha(0.35)),
    );
    let field = el().absolute(w * 0.34, h * 0.38).size(w * 0.54, p.u(18.0)).radius(p.u(6.0)).fill(Color::srgb(c.side)).border(1.0, rgba(128, 128, 128, 0.25));
    let ground = el().absolute(0.0, 0.0).size(w, h).shape(Shape::new().rounded_rect_gradient([0.0, 0.0, w, h], 0.0, angle(c.window[0], c.window[1])));
    let lake = crate::backdrop::paint(lake.iter().map(|prim| scaled(prim, p.k)).collect(), [w, h], Color::TRANSPARENT);
    let within = el().size(w, h).radius(p.u(16.0)).clip_rounded(p.u(16.0)).border(1.0, Color::srgba(c.line));
    within.child(ground).children(lake).child(el().absolute(0.0, 0.0).size(w, h).shape(over)).child(field)
}

fn looks(p: &Paints) -> El {
    let lakes = p.setup.tour.lakes.get_or_init(|| Look::ALL.map(|look| lake::preview(look, PREVIEW.0, PREVIEW.1, GLYPHS)));
    let previews = Look::ALL.into_iter().zip(lakes).enumerate().map(|(ix, (look, lake))| {
        let on = look == p.shown;
        let key = format!("setup-look-{ix}");
        let ring = |color: Color, spread: f32| Shadow { spread: p.u(spread), color, ..Shadow::default() };
        let window = el().radius(p.u(16.0)).child(preview(look, lake, p));
        let window = if on {
            window.box_shadow(ring(Color::WHITE.alpha(0.85), 2.0)).box_shadow(ring(rgba(90, 168, 240, 0.25), 6.0))
        } else {
            window.box_shadow(shadow(p.u(24.0), p.u(50.0), p.u(-26.0), Color::BLACK.alpha(0.7)))
        };
        let card = col().key(key.clone()).role("radio").label(look.label()).checked(on).focusable(true).w(p.u(PREVIEW.0)).radius(p.u(16.0)).items_center();
        let card = card.on_key(move |s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            let name = match ev.key {
                Key::Left => "left",
                Key::Right => "right",
                _ => return false,
            };
            match arrow_key(name, Scene::Look, TourFocus::Look(ix), ix).filter(|_| ev.mods == Mods::default()) {
                Some(ArrowKey::Look(to)) => {
                    s.setup_look(Look::ALL[to]);
                    tx.focus(format!("setup-look-{to}"), true);
                }
                Some(ArrowKey::Back) => s.setup_back(),
                None => return false,
            }
            true
        });
        let label = p.words(look.label(), 13.0, 500.0).color(if on { p.fg() } else { p.fg2() }).mt(p.u(12.0));
        watched(card, &key).on_press(move |s: &mut State| s.setup_look(look)).child(p.lifts(window, &key, 4.0)).child(label)
    });
    let previews = row().key("setup-looks").role("radiogroup").label("Look").mt(p.u(34.0)).gap(p.u(18.0)).children(previews);
    let tabs = p.setup.flow.offers_tabs().then(|| {
        let layouts = [Layout::Sidebar, Layout::TopTabs].map(|layout| (layout, tabs_label(placement(layout))));
        p.rise(p.segments("setup-layout", "Tabs", layouts.into(), p.s.layout, State::setup_layout), 4)
    });
    column()
        .child(p.rise(p.h1(Scene::Look.heading()), 1))
        .child(p.rise(p.sub(Scene::Look.body()), 2))
        .child(p.rise(previews, 3))
        .children(tabs)
        .children(error(p, p.s))
        .child(p.rise(p.cta(Scene::Look.primary(), State::setup_primary), 5))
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
    let shade = shadow(p.u(50.0), p.u(100.0), p.u(-40.0), Color::BLACK.alpha(0.8));
    let shade = el().absolute(p.u(PAGE_AT.0 + 10.0), p.u(PAGE_AT.1 + 14.0)).size(p.u(w * 0.96), p.u(h - 28.0)).radius(p.u(14.0)).box_shadow(shade);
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
    let stars = |look: Look| if look.stars() { 1.0 } else { 0.0 };
    let p = Paints {
        s,
        setup,
        c: mixed(from.colours(), to.colours(), t),
        shown,
        stars: stars(from) + (stars(to) - stars(from)) * t,
        size: (w, h),
        k: (w / STAGE.0).min(h / STAGE.1).min(1.0),
        still,
        age: setup.since.elapsed().as_secs_f32(),
    };
    let body = match scene {
        Scene::Hello => hello(&p),
        Scene::Bring => bring(&p),
        Scene::Look => looks(&p),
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
