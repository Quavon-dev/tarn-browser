// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

use browser_core::backdrop::{CELL, Input, Paint, Prim, Rect, Stage};
use browser_core::effects;
use gpui::{
    App, Background, Bounds, BoxShadow, Context, Corners, DispatchPhase, FontId, GlyphId, IntoElement, MouseButton, MouseDownEvent, MouseExitEvent,
    MouseMoveEvent, Pixels, Point, Rgba, Styled, TextRun, Window, canvas, linear_color_stop, linear_gradient, point, px, rgba, size,
};
use ui::theme::{MONO_FONT, Theme};

use super::Motion;

type Reaction = (Option<(f32, f32)>, Option<((f32, f32), Instant)>);
type Frame = Option<(((f32, f32), Rect, f32, u32, Input), Vec<Prim>)>;

const ASCII: std::ops::Range<u8> = 0x20..0x7f;
/// The least a scrim's shadow covers inside its edge, 3.5 sigma in: GPUI's four-sample blur never
/// reaches 1, so the alpha is raised by this much and the guard is never dimmed less than asked.
const SCRIM_EDGE_COVERAGE: f32 = 0.998;

/// The printable ASCII glyphs of the mono font at one size, shaped once a frame, so glyph runs that
/// change every frame are painted glyph by glyph instead of shaped again.
pub(crate) struct Alphabet {
    size: f32,
    glyphs: [Option<(FontId, GlyphId)>; ASCII.end as usize - ASCII.start as usize],
    baseline: Pixels,
}

impl Alphabet {
    fn new(size: f32, window: &mut Window) -> Alphabet {
        let text: String = ASCII.map(char::from).collect();
        let line = window.text_system().shape_line(text.into(), px(size), &[run(ASCII.len(), 0)], Some(px(size * CELL.0)));
        let mut glyphs = [None; ASCII.end as usize - ASCII.start as usize];
        for run in &line.runs {
            for g in &run.glyphs {
                if let Some(slot) = glyphs.get_mut(g.index) {
                    *slot = Some((run.font_id, g.id));
                }
            }
        }
        Alphabet { size, glyphs, baseline: (px(size * CELL.1) - line.ascent - line.descent) / 2. + line.ascent }
    }
}

fn run(len: usize, color: u32) -> TextRun {
    TextRun { len, font: gpui::font(MONO_FONT), color: rgba(color).into(), background_color: None, underline: None, strikethrough: None }
}

/// The backdrop behind the start card (`browser_core::backdrop`): the theme's fog unless the user
/// picked another. Its own view, so windows that observe the `Browser` are not notified. One still
/// frame while motion is reduced; paused unless its window is the active one of the active app, so
/// a frame redraws one window only, and held after `effects::IDLE` without input. The pointer over
/// it is kept in memory only, and only while the backdrop reacts to it.
pub struct StartBackdrop {
    pub(crate) reduce: bool,
    pub(crate) card: Rc<Cell<Bounds<Pixels>>>,
    motion: Motion,
    input: Rc<Cell<Reaction>>,
    frame: Rc<RefCell<Frame>>,
    stage: Rc<RefCell<Option<(u32, Stage)>>>,
}

impl StartBackdrop {
    pub(super) fn new(motion: Motion) -> Self {
        StartBackdrop { reduce: false, card: Default::default(), motion, input: Default::default(), frame: Default::default(), stage: Default::default() }
    }
}

impl gpui::Render for StartBackdrop {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scene = Theme::scene();
        let strength = scene.strength();
        let reacts = scene.takes_input(self.reduce);
        let run = !self.reduce && scene.moves();
        let elapsed = self.motion.elapsed(run, scene.period(), window, cx);
        let t = if run { elapsed.as_secs_f32() } else { effects::STILL };
        if !reacts {
            self.input.set(Default::default());
        }
        let (card, input, cache, stage, view) = (self.card.clone(), self.input.clone(), self.frame.clone(), self.stage.clone(), cx.entity_id());
        canvas(
            move |bounds, window, _| reacts.then(|| window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal)),
            move |bounds, hitbox, window, cx| {
                let local = move |p: Point<Pixels>| (f32::from(p.x - bounds.origin.x), f32::from(p.y - bounds.origin.y));
                if let Some(hitbox) = hitbox {
                    listen(&hitbox, &input, local, view, window);
                }
                let c = card.get();
                let card = if c.size.width > px(0.) && c.size.height > px(0.) {
                    let (x, y) = local(c.origin);
                    Rect::new(x, y, c.size.width.into(), c.size.height.into())
                } else {
                    Rect::default()
                };
                let (pointer, click) = input.get();
                let input = Input { pointer, click: click.map(|(at, when)| (at, when.elapsed().as_secs_f32())) };
                let area = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                let generation = Theme::generation();
                let key = (area, card, t, generation, input);
                let mut cache = cache.borrow_mut();
                if cache.as_ref().is_none_or(|(k, _)| *k != key) {
                    let mut stage = stage.borrow_mut();
                    match stage.as_mut() {
                        Some((g, kept)) if *g == generation || kept.scene() == &*scene => *g = generation,
                        _ => *stage = Some((generation, Stage::new((*scene).clone()))),
                    }
                    if let Some((_, stage)) = stage.as_mut() {
                        let prims = if run { stage.frame(area, card, t, &input) } else { stage.still(area, card) };
                        *cache = Some((key, prims));
                    }
                }
                // The glass over it keeps its own text readable, so nothing behind it needs dimming.
                let bare = crate::themes::floating_start();
                let prims = cache.iter().flat_map(|(_, prims)| prims).filter(|p| !(bare && matches!(p, Prim::Scrim { .. })));
                let mut alphabet = None;
                let draw = |window: &mut Window| {
                    window
                        .with_content_mask(Some(gpui::ContentMask { bounds }), |window| prims.for_each(|p| paint(p, bounds.origin, &mut alphabet, window, cx)))
                };
                if bare && Theme::liquid().is_some() { window.paint_beneath(draw) } else { draw(window) }
            },
        )
        .absolute()
        .size_full()
        .opacity(strength)
    }
}

fn listen(
    hitbox: &gpui::Hitbox,
    input: &Rc<Cell<Reaction>>,
    local: impl Fn(Point<Pixels>) -> (f32, f32) + Copy + 'static,
    view: gpui::EntityId,
    window: &mut Window,
) {
    let set = {
        let input = input.clone();
        move |reaction: Reaction, cx: &mut App| {
            if input.replace(reaction) != reaction {
                cx.notify(view);
            }
        }
    };
    let (over, moved, exited) = (hitbox.clone(), set.clone(), set.clone());
    let (at_move, at_click, at_exit) = (input.clone(), input.clone(), input.clone());
    window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
        if phase == DispatchPhase::Capture {
            moved((over.is_hovered(window).then(|| local(e.position)), at_move.get().1), cx);
        }
    });
    let over = hitbox.clone();
    window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
        if phase == DispatchPhase::Capture && e.button == MouseButton::Left && over.is_hovered(window) {
            set((at_click.get().0, Some((local(e.position), Instant::now()))), cx);
        }
    });
    window.on_mouse_event(move |_: &MouseExitEvent, phase, _, cx| {
        if phase == DispatchPhase::Capture {
            exited((None, at_exit.get().1), cx);
        }
    });
}

pub(crate) fn paint(prim: &Prim, origin: Point<Pixels>, alphabet: &mut Option<Alphabet>, window: &mut Window, cx: &mut App) {
    let at = |(x, y): (f32, f32)| origin + point(px(x), px(y));
    let area = |r: Rect| Bounds::new(at((r.x, r.y)), size(px(r.w), px(r.h)));
    match prim {
        Prim::Rect { rect, radius, paint } => fill(area(*rect), *radius, *paint, window),
        Prim::Circle { center, radius, paint } => {
            fill(area(Rect::new(center.0 - radius, center.1 - radius, 2. * radius, 2. * radius)), *radius, *paint, window)
        }
        Prim::Line { from, to, width, color } => {
            let mut path = gpui::PathBuilder::stroke(px(*width));
            path.move_to(at(*from));
            path.line_to(at(*to));
            if let Ok(path) = path.build() {
                window.paint_path(path, rgba(*color));
            }
        }
        Prim::Text { origin, text, size, color } if text.bytes().all(|b| ASCII.contains(&b)) => {
            if alphabet.as_ref().is_none_or(|a| a.size != *size) {
                *alphabet = Some(Alphabet::new(*size, window));
            }
            let Some(a) = alphabet.as_ref() else { return };
            for (col, b) in text.bytes().enumerate().filter(|(_, b)| *b != b' ') {
                if let Some((font, glyph)) = a.glyphs[usize::from(b - ASCII.start)] {
                    let at = at(*origin) + point(px(col as f32 * size * CELL.0), a.baseline);
                    let _ = window.paint_glyph(at, font, glyph, px(*size), rgba(*color).into());
                }
            }
        }
        Prim::Text { origin, text, size, color } => {
            let line = window.text_system().shape_line(text.clone().into(), px(*size), &[run(text.len(), *color)], Some(px(size * CELL.0)));
            let _ = line.paint(at(*origin), px(size * CELL.1), window, cx);
        }
        Prim::Scrim { rect, radius, alpha, feather } => window.paint_shadows(
            area(*rect),
            px(*radius).into(),
            &[gpui::BoxShadow {
                color: Rgba { a: (alpha / SCRIM_EDGE_COVERAGE).min(1.), ..Theme::page() }.into(),
                offset: point(px(0.), px(0.)),
                blur_radius: px(feather / 7.),
                spread_radius: px(feather / 2.),
            }],
        ),
    }
}

/// GPUI has no radial gradient: one is drawn as a blurred core over its outer colour, fading out
/// at the shape's edge as the search effect's glows do.
fn fill(bounds: Bounds<Pixels>, radius: f32, paint: Paint, window: &mut Window) {
    let quad = |background: Background, window: &mut Window| window.paint_quad(gpui::fill(bounds, background).corner_radii(px(radius)));
    match paint {
        Paint::Solid(c) => quad(rgba(c).into(), window),
        Paint::Linear { angle, from, to } => quad(linear_gradient(angle, linear_color_stop(rgba(from), 0.), linear_color_stop(rgba(to), 1.)), window),
        Paint::Radial { inner, outer } => {
            if outer & 0xff != 0 {
                quad(rgba(outer).into(), window);
            }
            let half = bounds.size.width.min(bounds.size.height) / 2.;
            let k = effects::GLOW_CORE / effects::HALO;
            let core = Bounds::centered_at(bounds.center(), size(bounds.size.width * k, bounds.size.height * k));
            let glow = BoxShadow {
                color: rgba(inner).into(),
                offset: point(px(0.), px(0.)),
                blur_radius: half * (effects::GLOW_SIGMA / effects::HALO),
                spread_radius: px(0.),
            };
            window.paint_shadows(core, Corners::all(half * k), &[glow]);
        }
    }
}
