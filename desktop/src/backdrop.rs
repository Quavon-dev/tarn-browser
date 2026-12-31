// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What moves behind the start page's search field and around it: the theme's or the user's
//! backdrop and search bar effect (`browser_core::backdrop`, `effects`). The core decides every
//! frame; this file paints it. Both hold still while motion is reduced, while the window is not in
//! front and after a while without input. The pointer over a backdrop that reacts to it is kept in
//! memory only.

use std::cell::{Cell, RefCell};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use browser_core::backdrop::{CELL, Input, Paint, Prim, Rect, Scene, Stage, feather_steps};
use browser_core::effects::{self, Clock, Effect, Style};
use browser_core::floating;
use browser_core::pages::{self, Ground};
use browser_core::theme::Tokens;
use rune::{Color, El, Pixels, Shape, ShapeGradient as Gradient, Spring, TextStyle, Tx, el, text};

use crate::design::{Palette, radius, size};
use crate::library::Shelf;
use crate::state::State;

/// The height of the search row, which flames and aurora rise from.
const SEARCH_ROW: f32 = size::SEARCH;
/// Longest side of the lake drawn at once, before the sharp one is there.
const SKETCH: u32 = 320;
/// A glyph's width in the system's monospace font, per point of its size. Which font that is
/// differs between Windows and Linux systems.
static ADVANCE: std::sync::LazyLock<f32> = std::sync::LazyLock::new(|| {
    if cfg!(target_os = "macos") { 0.618 } else { rune::text::measure("0", &[], TextStyle::new(100.0, 400.0).mono(), None).0 / 100.0 }
});

/// Where the pointer is, and the last click with when it came.
type Pointer = (Option<(f32, f32)>, Option<((f32, f32), Instant)>);

/// How the user's backdrop shows: as on the start page, or quietly behind the words of a page.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shows {
    Full,
    Quiet,
}

/// What a picture was made from: its SVG and its longest side in pixels.
type PictureKey = (String, u32);

/// A picture as drawn, and the one being drawn on a thread of its own.
#[derive(Default)]
struct Drawing {
    drawn: Option<(PictureKey, Pixels)>,
    next: Option<(PictureKey, Receiver<Option<Pixels>>)>,
}

impl Drawing {
    /// Takes in what was drawn, and has `svg` drawn next; true once there is something new to show.
    fn poll(&mut self, svg: Option<(String, u32)>, waker: Option<rune::Waker>) -> bool {
        let mut came = false;
        if let Some((key, answer)) = self.next.take() {
            let Ok(pixels) = answer.try_recv() else {
                self.next = Some((key, answer));
                return false;
            };
            // One that failed is not drawn again; the sketch stays.
            let sketch = self.drawn.take().map(|(_, p)| p);
            self.drawn = pixels.or(sketch).map(|p| (key, p));
            came = true;
        }
        let Some(key) = svg.filter(|key| self.drawn.as_ref().is_none_or(|(drawn, _)| drawn != key)) else { return came };
        let first = self.drawn.is_none();
        if first {
            self.drawn = raster(&key.0, SKETCH).map(|p| ((String::new(), 0), p));
        }
        let (send, answer) = channel();
        let (svg, side) = key.clone();
        std::thread::spawn(move || {
            send.send(raster(&svg, side)).ok();
            if let Some(wake) = waker {
                wake();
            }
        });
        self.next = Some((key, answer));
        first || came
    }
}

pub(crate) fn raster(svg: &str, side: u32) -> Option<Pixels> {
    let (w, h, rgba) = rune::image::svg_rgba(svg.as_bytes(), side).ok()?;
    Some(Pixels::from_rgba(w, h, rgba))
}

#[derive(Default)]
pub struct Backdrop {
    stage: RefCell<Option<Stage>>,
    clock: Clock,
    /// How long the animation has run, and when it was last drawn.
    elapsed: Duration,
    drawn: Option<Instant>,
    /// When the user last did something here.
    woke: Option<Instant>,
    held: (usize, bool),
    input: Pointer,
    /// The backdrop, in window points.
    area: Cell<[f32; 4]>,
    pub page: Cell<[f32; 4]>,
    lake: Drawing,
    /// The ground of the page that shows in place of a web page, and which one it is.
    ground: (Option<Ground>, Drawing),
    pub focused: Cell<bool>,
    pub system_still: Cell<bool>,
}

/// A filled rectangle; a radial gradient runs to a circle's edge or a rectangle's corner.
fn painted(shape: Shape, r: Rect, corner: f32, paint: Paint) -> Shape {
    let c = Color::srgba;
    let rect = [r.x, r.y, r.w, r.h];
    match paint {
        Paint::Solid(colour) => shape.rounded_rect(rect, corner, c(colour)),
        Paint::Linear { angle, from, to } => {
            shape.rounded_rect_gradient(rect, corner, Gradient::linear_angle(angle.to_radians(), [(0.0, c(from)), (1.0, c(to))]))
        }
        Paint::Radial { inner, outer } => {
            let reach = if corner * 2.0 >= r.w.min(r.h) { corner } else { r.w.hypot(r.h) / 2.0 };
            let centre = [r.x + r.w / 2.0, r.y + r.h / 2.0];
            shape.rounded_rect_gradient(rect, corner, Gradient::radial(centre, reach, [(0.0, c(inner)), (1.0, c(outer))]))
        }
    }
}

/// The monospace font at `px`, spaced to the core's own cell so a line of glyphs keeps its columns.
fn cell(px: f32) -> TextStyle {
    TextStyle { tracking: px * (CELL.0 - *ADVANCE), features: "'trak' 0", ..TextStyle::new(px, 400.0).lh(px * CELL.1).mono() }
}

/// The prims in order: vector shapes together, each line of text as an element of its own.
pub(crate) fn paint(prims: Vec<Prim>, size: [f32; 2], ground: Color) -> Vec<El> {
    let layer = |shape: Shape| el().absolute(0.0, 0.0).size(size[0], size[1]).shape(shape);
    let mut out = Vec::new();
    let mut shape = Shape::new();
    for prim in prims {
        shape = match prim {
            Prim::Rect { rect, radius, paint } => painted(shape, rect, radius, paint),
            Prim::Circle { center: (x, y), radius, paint } => painted(shape, Rect::new(x - radius, y - radius, 2.0 * radius, 2.0 * radius), radius, paint),
            Prim::Line { from, to, width, color } => shape.line([from.0, from.1], [to.0, to.1], width, rune::LineCap::Butt, Color::srgba(color)),
            Prim::Scrim { rect, radius, alpha, feather } => feather_steps(rect, radius, alpha, feather)
                .fold(shape, |shape, (r, corner, a)| shape.rounded_rect([r.x, r.y, r.w, r.h], corner, ground.alpha(a))),
            Prim::Text { origin, text: line, size: px, color } => {
                if !shape.is_empty() {
                    out.push(layer(std::mem::take(&mut shape)));
                }
                // A frame may have more lines than the last: one must not take on its neighbour's colour.
                out.push(text(line).font(cell(px)).color(Color::srgba(color)).absolute(origin.0, origin.1).motion(Spring::NONE));
                shape
            }
        };
    }
    if !shape.is_empty() {
        out.push(layer(shape));
    }
    out
}

impl State {
    /// Whether nothing may move: the user's choice here or in the system.
    pub fn still(&self) -> bool {
        self.prefs.reduce_motion || self.backdrop.system_still.get()
    }

    fn start_page_alone(&self) -> bool {
        self.library.shelf.is_none() && self.tools.deck.is_none() && self.setup_shown().is_none() && self.on_start_page()
    }

    fn backdrop_shows(&self) -> Option<Shows> {
        if self.start_page_alone() {
            return Some(Shows::Full);
        }
        let shelf = self.library.shelf.filter(|_| !self.shows_pane());
        let failed = shelf.is_none() && crate::views::error_alone(self);
        if self.ground().is_some() || shelf.is_none() && !self.shows_pane() && !failed {
            return None;
        }
        let quiet = shelf != Some(Shelf::Import) || self.shows_empty_shelf();
        let plain = self.shown_theme(self.drawn_dark.get()).active.parsed.tokens.outlined();
        if quiet { (!plain).then_some(Shows::Quiet) } else { Some(Shows::Full) }
    }

    /// The backdrop while one shows.
    fn scene(&self) -> Option<Scene> {
        Some(self.shown_theme(self.drawn_dark.get()).scene.clone()).filter(|s| !s.layers.is_empty() && self.backdrop_shows().is_some())
    }

    /// Whether `scene` moves where it shows: not behind a list.
    fn animates(&self, scene: &Scene) -> bool {
        !self.still() && scene.moves() && (self.backdrop_shows() == Some(Shows::Full) || self.shows_empty_shelf())
    }

    pub fn shows_lake(&self) -> bool {
        self.backdrop_shows() == Some(Shows::Full) && self.shown_theme(self.drawn_dark.get()).lake
    }

    fn shows_empty_shelf(&self) -> bool {
        !self.shows_pane()
            && match self.library.shelf {
                None => false,
                Some(Shelf::Notes) if self.shows_notebook() => false,
                Some(Shelf::History) => self.shelf_is_bare(),
                _ => matches!(&self.library.rows[..], [crate::library::Row::Note(_)]),
            }
    }

    /// The ground under what shows in place of a web page, where that is not the backdrop.
    pub fn ground(&self) -> Option<Ground> {
        if self.shows_pane() || self.shows_empty_shelf() {
            return None;
        }
        if let Some(shelf) = self.library.shelf {
            return shelf.ground();
        }
        if self.setup_shown().is_some() {
            return None;
        }
        self.reading().then_some(Ground::Page)
    }

    /// Draws the lake, or the ground of the page shown, for the window's size and theme; true once a
    /// new one is there to show.
    pub fn poll_lake(&mut self, scale: f32) -> bool {
        let (dark, size) = (self.drawn_dark.get(), self.size());
        let shown = self.shown_theme(dark);
        let t = &shown.active.parsed.tokens;
        let of = |draw: &dyn Fn(f32, f32) -> Option<String>| size.and_then(|[w, h]| Some((draw(w, h)?, (w.max(h) * scale).round() as u32)));
        let lake = (shown.lake && self.backdrop_shows().is_some()).then(|| of(&|w, h| floating::lake(t, !dark, w, h, h * floating::NAMES))).flatten();
        let kind = self.ground();
        let ground = kind.and_then(|kind| of(&|w, h| pages::ground(kind, t, !dark, shown.plain, w, h)));
        let (b, waker) = (&mut self.backdrop, &self.engine.waker);
        if b.ground.0 != kind || ground.is_none() {
            b.ground = (kind, Drawing::default());
        }
        b.lake.poll(lake, waker.clone()) | b.ground.1.poll(ground, waker.clone())
    }

    #[cfg(test)]
    pub fn lake_is_due(&self) -> bool {
        self.backdrop.lake.next.is_some()
    }

    pub fn has_backdrop(&self) -> bool {
        self.backdrop_shows() == Some(Shows::Full) && self.scene().is_some()
    }

    fn search_style(&self) -> Option<Style> {
        let shown = self.command.is_some() || self.start_page_alone();
        Some(self.shown_theme(self.drawn_dark.get()).effect).filter(|e| shown && e.kind != Effect::None)
    }

    /// Room above the search field for an effect that rises from it, so it stays clear of the title.
    pub fn search_rise(&self) -> f32 {
        self.search_style().filter(|e| !e.kind.around_card()).map_or(0.0, |e| effects::reach(e.kind, SEARCH_ROW).1 / 2.0)
    }

    /// Whether the next frame of what moves is due; asks to be woken for the one after.
    pub fn poll_backdrop(&mut self, tx: &mut Tx) -> bool {
        let now = Instant::now();
        let held = (self.start.text.len() + self.command.as_ref().map_or(0, |c| c.text.len() + 1), self.on_start_page());
        let b = &mut self.backdrop;
        if b.held != held || b.woke.is_none() {
            (b.held, b.woke) = (held, Some(now));
        }
        let awake = b.focused.get() && b.woke.is_some_and(|at| effects::awake(now.duration_since(at)));
        let period = [self.scene().filter(|s| self.animates(s)).map(|s| s.period()), self.search_style().map(|e| Duration::from_secs_f32(1.0 / e.kind.fps()))];
        let Some(period) = period.into_iter().flatten().min().filter(|_| awake && !self.still()) else {
            self.backdrop.clock.tick(now, false);
            self.backdrop.drawn = None;
            return false;
        };
        tx.wake_after_key(crate::Wake::Backdrop.key(), period);
        if self.backdrop.drawn.is_some_and(|at| now.duration_since(at) < period) {
            return false;
        }
        self.backdrop.drawn = Some(now);
        self.backdrop.elapsed = self.backdrop.clock.tick(now, true).unwrap_or(self.backdrop.elapsed);
        true
    }
}

/// The lake over the whole window, under the sidebar's glass too.
pub fn lake(s: &State) -> Option<El> {
    let dark = s.drawn_dark.get();
    s.backdrop_shows().filter(|_| s.shown_theme(dark).lake)?;
    let (_, pixels) = s.backdrop.lake.drawn.as_ref()?;
    let lake = el().key("lake").a11y_hidden().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).pixels_fit(pixels, rune::SurfaceFit::Stretch);
    Some(lake.children(veil(s, |t| floating::lake_colours(t, !dark))))
}

/// The page's own colour over a backdrop in `colours`, so that words read on it.
fn veil(s: &State, colours: impl Fn(&Tokens) -> Vec<u32>) -> Option<El> {
    s.backdrop_shows().filter(|shows| *shows == Shows::Quiet)?;
    let dark = s.drawn_dark.get();
    let shown = s.shown_theme(dark);
    let t = &shown.active.parsed.tokens;
    let [top, foot] = pages::behind_words(t, !dark, &colours(t)).map(|shows| Color::srgba(t.page | 0xff).alpha(1.0 - shows));
    Some(el().key("veil").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).gradient(top, foot))
}

/// What lies under the whole window: the ground of the page shown, from its top colour to its bottom
/// one, or a picture of it. A start page's backdrop stands on the theme's own.
pub fn ground(s: &State, p: &Palette) -> ([Color; 2], Option<El>) {
    let dark = s.drawn_dark.get();
    let shown = s.shown_theme(dark);
    let Some(kind) = s.ground() else {
        let behind = shown.active.parsed.tokens.backdrop;
        let own = [behind.from, behind.to].map(|c| Color::srgba(c | 0xff));
        return (if s.has_backdrop() { own } else { [p.card; 2] }, None);
    };
    let pixels = s.backdrop.ground.1.drawn.as_ref().filter(|_| s.backdrop.ground.0 == Some(kind));
    let picture =
        pixels.map(|(_, px)| el().key("page-scenery").a11y_hidden().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).pixels_fit(px, rune::SurfaceFit::Stretch));
    let paper = s.paper().map(crate::reader::Paper::fill);
    ([Color::srgba(paper.unwrap_or_else(|| kind.stops(&shown.active.parsed.tokens, !dark, shown.plain)[0].1)); 2], picture)
}

/// How far down the start page its search field, `tall` with what it lists, begins: just below the
/// lake's shore, or higher where the list would not fit.
pub fn search_top(s: &State, tall: f32) -> f32 {
    let [_, y, _, h] = s.backdrop.page.get();
    let window = y + h;
    (window * floating::SHORE + size::SEARCH / 2.0).min(window - tall - radius::float()).max(y + radius::float()) - y
}

/// The backdrop, over the whole `window` and under the sidebar's glass too, or in the page
/// alone: a picture standing in the middle would be cut at the sidebar.
pub fn view(s: &State, window: bool) -> Option<El> {
    let scene = s.scene().filter(|scene| scene.stands() != window)?;
    let b = &s.backdrop;
    let [_, _, w, h] = b.area.get();
    let still = !s.animates(&scene);
    let reacts = scene.takes_input(still);
    // The field is glass or solid, so nothing around it is dimmed.
    let card = Rect::default();
    let mut kept = b.stage.borrow_mut();
    if kept.as_ref().is_none_or(|stage| *stage.scene() != scene) {
        *kept = Some(Stage::new(scene.clone()));
    }
    let prims = match kept.as_mut() {
        Some(stage) if still => stage.still((w, h), card),
        Some(stage) => {
            let (pointer, click) = b.input;
            let input = Input { pointer, click: click.map(|(at, when)| (at, when.elapsed().as_secs_f32())) };
            stage.frame((w, h), card, b.elapsed.as_secs_f32(), &input)
        }
        None => Vec::new(),
    };
    let whole = || el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
    let mut ground = whole()
        .key("backdrop")
        .a11y_hidden()
        .clip_rounded(0.0)
        .on_layout(|s: &mut State, r: [f32; 4]| s.backdrop.area.set(r))
        .on_pointer_move_local(move |s: &mut State, e: rune::PointerEvent, tx: &mut Tx| {
            s.backdrop.woke = Some(Instant::now());
            if reacts {
                s.backdrop.input.0 = Some((e.x, e.y));
            }
            // The next frame is drawn when it is due, not for every move.
            tx.live_only();
        })
        .child(whole().children(paint(prims, [w, h], Color::TRANSPARENT)))
        .children(veil(s, |t| scene.colours(t)));
    if reacts {
        ground = ground
            .on_hover_change(|s: &mut State, inside: bool, _: &mut Tx| {
                if !inside {
                    s.backdrop.input.0 = None;
                }
            })
            .on_any_press(|s: &mut State, _, e: rune::PointerEvent, _: &mut Tx| {
                if e.x >= 0.0 && e.y >= 0.0 && e.x <= e.w && e.y <= e.h {
                    s.backdrop.woke = Some(Instant::now());
                    s.backdrop.input.1 = Some(((e.x, e.y), Instant::now()));
                }
            });
    }
    Some(ground)
}

/// The search field with the search bar effect around it; the field alone without one, and in the
/// same place without the effect while it does not `show`.
pub fn around(s: &State, p: &Palette, card: El, show: bool) -> El {
    let Some(style) = s.search_style() else { return card };
    if !show {
        return rune::col().key("search-around").child(card);
    }
    let t = if s.still() { effects::STILL } else { style.clock(s.backdrop.elapsed) };
    let (side, rise) = effects::reach(style.kind, SEARCH_ROW);
    let accent = crate::design::packed(p.accent);
    let part = |c: u32| [c >> 24, c >> 16, c >> 8].map(|v| (v & 0xff) as f32 / 255.0);
    let ink = |(r, g, b): (f32, f32, f32), a: f32| {
        let [r, g, b] = [r, g, b].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
        Color::srgba_u8(r, g, b, (a.clamp(0.0, 1.0) * 255.0).round() as u8)
    };
    let dots = el().key("search-effect").a11y_hidden().pin(Some(-side), Some(-rise), Some(-side), Some(-side)).shape_with(move |[w, h], _| {
        let (w, h) = (w - 2.0 * side, if style.kind.around_card() { h - rise - side } else { SEARCH_ROW });
        let frame = effects::frame(&style, w, h, radius::SEARCH, t);
        frame.iter().enumerate().filter(|(_, d)| d.alpha > 0.01).fold(Shape::new(), |shape, (i, d)| {
            let [r, g, b] = part(style.color(i).unwrap_or(accent));
            let ((glow, a), glint) = effects::shade(d, (r, g, b));
            let (centre, reach) = ([side + d.x, rise + d.y], d.radius * effects::HALO);
            let stops = effects::GLOW_STOPS.map(|(at, k)| (at, ink(glow, a * k)));
            let shape =
                shape.rounded_rect_gradient([centre[0] - reach, centre[1] - reach, 2.0 * reach, 2.0 * reach], reach, Gradient::radial(centre, reach, stops));
            match glint {
                Some((colour, a)) => {
                    let r = d.radius * effects::GLINT;
                    shape.rounded_rect([centre[0] - r, centre[1] - r, 2.0 * r, 2.0 * r], r, ink(colour, a))
                }
                None => shape,
            }
        })
    });
    let mut out = rune::col().key("search-around").child(dots);
    if style.kind == Effect::Glow {
        let ring = Color::srgba(style.color(0).unwrap_or(accent)).alpha(0.55 * style.pulse(t));
        out = out.child(el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).radius(radius::SEARCH).shadow(0.0, 2.0 * effects::GLOW_BLUR, ring));
    }
    // An opaque copy of the ground keeps the effect from showing through behind the text.
    out.child(el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).radius(radius::SEARCH).fill(p.card)).child(card)
}
