//! What moves behind the start page's search field and around it: the theme's or the user's
//! backdrop and search bar effect (`browser_core::backdrop`, `effects`). The core decides every
//! frame; this file paints it. Both hold still while motion is reduced, while the window is not in
//! front and after a while without input. The pointer over a backdrop that reacts to it is kept in
//! memory only.

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use browser_core::backdrop::{CELL, Input, Paint, Prim, Rect, Scene, Stage, feather_steps};
use browser_core::effects::{self, Clock, Effect, Style};
use rune::{Color, El, Shape, ShapeGradient as Gradient, TextStyle, Tx, el, text};

use crate::design::{Palette, radius};
use crate::state::State;

/// The height of the search row, which flames and aurora rise from.
const SEARCH_ROW: f32 = 48.0;
/// A glyph's width in the system's monospace font, per point of its size.
const ADVANCE: f32 = if cfg!(target_os = "macos") { 0.618 } else { 0.6 };

/// Where the pointer is, and the last click with when it came.
type Pointer = (Option<(f32, f32)>, Option<((f32, f32), Instant)>);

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
    /// The backdrop and the search field, in window points.
    area: Cell<[f32; 4]>,
    card: Cell<[f32; 4]>,
    pub focused: Cell<bool>,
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
    TextStyle { tracking: px * (CELL.0 - ADVANCE), features: "'trak' 0", ..TextStyle::new(px, 400.0).lh(px * CELL.1).mono() }
}

/// The prims in order: vector shapes together, each line of text as an element of its own.
fn paint(prims: Vec<Prim>, size: [f32; 2], ground: Color) -> Vec<El> {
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
                out.push(text(line).font(cell(px)).color(Color::srgba(color)).absolute(origin.0, origin.1));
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
        self.prefs.reduce_motion || engine::reduce_motion()
    }

    /// The backdrop while the start page is what shows.
    fn scene(&self) -> Option<Scene> {
        let bare = self.library.shelf.is_some() || self.setup.is_some() || !self.on_start_page();
        Some(self.shown_theme(self.drawn_dark.get()).scene.clone()).filter(|s| !bare && !s.layers.is_empty())
    }

    /// Where the search field lies, which the backdrop dims around.
    pub fn place_search(&mut self, r: [f32; 4]) {
        self.backdrop.card.set(r);
    }

    pub fn has_backdrop(&self) -> bool {
        self.scene().is_some()
    }

    fn search_style(&self) -> Option<Style> {
        let shown = self.command.is_some() || (self.on_start_page() && self.library.shelf.is_none() && self.setup.is_none());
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
        let period = [self.scene().filter(Scene::moves).map(|s| s.period()), self.search_style().map(|e| Duration::from_secs_f32(1.0 / e.kind.fps()))];
        let Some(period) = period.into_iter().flatten().min().filter(|_| awake && !self.still()) else {
            self.backdrop.clock.tick(now, false);
            self.backdrop.drawn = None;
            return false;
        };
        tx.wake_after(period);
        if self.backdrop.drawn.is_some_and(|at| now.duration_since(at) < period) {
            return false;
        }
        self.backdrop.drawn = Some(now);
        self.backdrop.elapsed = self.backdrop.clock.tick(now, true).unwrap_or(self.backdrop.elapsed);
        true
    }
}

/// The backdrop, to lie behind the start page's other children.
pub fn view(s: &State, p: &Palette) -> Option<El> {
    let scene = s.scene()?;
    let b = &s.backdrop;
    let [x, y, w, h] = b.area.get();
    let (still, strength, reacts) = (s.still(), scene.strength(), scene.takes_input(s.still()));
    let [cx, cy, cw, ch] = b.card.get();
    let card = if cw > 0.0 { Rect::new(cx - x, cy - y, cw, ch) } else { Rect::default() };
    let mut kept = b.stage.borrow_mut();
    if kept.as_ref().is_none_or(|stage| *stage.scene() != scene) {
        *kept = Some(Stage::new(scene.clone()));
    }
    let prims = match kept.as_mut() {
        Some(stage) if still || !scene.moves() => stage.still((w, h), card),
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
        .child(whole().opacity(strength).children(paint(prims, [w, h], p.card)));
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

/// The search field with the search bar effect around it; the field alone without one.
pub fn around(s: &State, p: &Palette, card: El) -> El {
    let Some(style) = s.search_style() else { return card };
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
        let frame = effects::frame(&style, w, h, radius::FLOAT, t);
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
        out = out.child(el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).radius(radius::FLOAT).shadow(0.0, 2.0 * effects::GLOW_BLUR, ring));
    }
    // An opaque copy of the ground keeps the effect from showing through behind the text.
    out.child(el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).radius(radius::FLOAT).fill(p.card)).child(card)
}
