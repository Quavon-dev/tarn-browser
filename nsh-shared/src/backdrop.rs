// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, RefCell};
use std::f32::consts::TAU;
use std::rc::Rc;
use std::time::{Duration, Instant};

use browser_core::backdrop::{Input, Paint, Prim, Rect, Scene, Stage, feather_steps};
use browser_core::gesture::Tap;
use nsh_core::canvas::{CanvasGradient, CanvasTextBaseline};
use nsh_core::element::CanvasPaint;
use nsh_core::prelude::*;
use nsh_core::{PointerType, TouchEvent, TouchPhase};

use crate::theme::{Theme, themed};

#[cfg(target_os = "ios")]
const FONT: &str = "Menlo";
#[cfg(not(target_os = "ios"))]
const FONT: &str = "monospace";

pub fn rect(b: &Bounds<Points>) -> Rect {
    Rect::new(b.origin.x.0, b.origin.y.0, b.size.width.0, b.size.height.0)
}

/// The pointer and the last tap a backdrop reacts to, in its own coordinates.
#[derive(Clone, Copy)]
pub struct Touches {
    pointer: Signal<Option<(f32, f32)>>,
    click: Signal<Option<((f32, f32), Instant)>>,
}

impl Touches {
    pub fn new() -> Self {
        Touches { pointer: signal(None), click: signal(None) }
    }
}

impl Default for Touches {
    fn default() -> Self {
        Self::new()
    }
}

pub fn takes_input() -> bool {
    Theme::scene().takes_input(crate::motion::reduced())
}

/// The theme's backdrop over the whole parent, with the start card at `card` in the same coordinates.
pub fn backdrop(card: impl Fn() -> Rect + Copy + 'static) -> View {
    let touches = Touches::new();
    behind(card, touches).child(themed(move || takes_input().then(|| catcher(touches))))
}

/// `backdrop` where other views cover it: `catcher`, laid over them, passes it its touches.
pub fn behind(card: impl Fn() -> Rect + Copy + 'static, touches: Touches) -> View {
    let kept = Rc::new(RefCell::new(None::<Rc<RefCell<Stage>>>));
    view().absolute().inset_0().pointer_events(PointerEvents::BoxNone).child(themed(move || {
        let scene = Theme::scene();
        (!scene.layers.is_empty()).then(|| layer(scene, touches, card, &kept))
    }))
}

fn layer(scene: Scene, Touches { pointer, click }: Touches, card: impl Fn() -> Rect + 'static, kept: &RefCell<Option<Rc<RefCell<Stage>>>>) -> View {
    let size = signal((0f32, 0f32));
    let elapsed = signal(Duration::ZERO);
    let moving = scene.moves();
    let strength = scene.strength();
    crate::motion::while_active(scene.period(), move || moving, move |held| elapsed.set(held));
    let stage = match &*kept.borrow() {
        Some(stage) if stage.borrow().scene() == &scene => stage.clone(),
        _ => Rc::new(RefCell::new(Stage::new(scene))),
    };
    *kept.borrow_mut() = Some(stage.clone());
    let painter = move || {
        let (size, card) = (size.get(), card());
        let mut stage = stage.borrow_mut();
        let prims = if crate::motion::reduced() {
            stage.still(size, card)
        } else {
            let input = Input { pointer: pointer.get(), click: click.get().map(|(at, when)| (at, when.elapsed().as_secs_f32())) };
            stage.frame(size, card, elapsed.get().as_secs_f32(), &input)
        };
        let ground = rgba(stage.scene().ground(&Theme::tokens()));
        prims.iter().fold(Painter::new().text_baseline(CanvasTextBaseline::Top), |p, prim| paint(p, prim, ground))
    };
    view()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .opacity(strength)
        .pointer_events(PointerEvents::None)
        .accessibility_elements_hidden(true)
        .on_layout(move |b: &Bounds<Points>| {
            let next = (b.size.width.0, b.size.height.0);
            if size.get_untracked() != next {
                size.set(next);
            }
        })
        .child(canvas(painter).size_full())
}

pub fn catcher(Touches { pointer, click }: Touches) -> View {
    let tap = Cell::new(Tap::default());
    cleanup(move || {
        pointer.try_set(None);
    });
    view()
        .absolute()
        .inset_0()
        .accessibility_elements_hidden(true)
        .on_mouse_move(move |e: &MouseEvent| pointer.set(Some((e.position.x.0, e.position.y.0))))
        .on_mouse_leave(move |_: &MouseEvent| pointer.set(None))
        .on_touch(move |e: &TouchEvent| {
            let Some(p) = e.points.iter().find(|p| p.changed) else { return };
            if p.pointer_type == PointerType::Mouse {
                if e.phase == TouchPhase::Start {
                    click.set(Some(((p.location.x.0, p.location.y.0), Instant::now())));
                }
                return;
            }
            let mut t = tap.get();
            for p in e.points.iter().filter(|p| p.changed) {
                let at = (p.location.x.0, p.location.y.0);
                match e.phase {
                    TouchPhase::Start => t.down(p.id, at, e.timestamp, e.points.len()),
                    TouchPhase::Move => {
                        t.moved(p.id, at);
                        pointer.set(Some(at));
                    }
                    TouchPhase::End => {
                        if let Some(from) = t.up(p.id, at, e.timestamp) {
                            click.set(Some((from, Instant::now())));
                        }
                        pointer.set(e.points.iter().find(|q| !q.changed).map(|q| (q.location.x.0, q.location.y.0)));
                    }
                    TouchPhase::Cancel => {
                        t.cancel();
                        pointer.set(None);
                    }
                }
            }
            tap.set(t);
        })
}

fn at((x, y): (f32, f32)) -> Point<Points> {
    Point::new(Points(x), Points(y))
}

fn bounds(r: Rect) -> Bounds<Points> {
    Bounds::new(at((r.x, r.y)), size(Points(r.w), Points(r.h)))
}

/// The CSS gradient line of `angle` degrees across `r`.
fn gradient_line(angle: f32, r: Rect) -> ((f32, f32), (f32, f32)) {
    let (sin, cos) = angle.to_radians().sin_cos();
    let half = (r.w * sin.abs() + r.h * cos.abs()) / 2.;
    let (cx, cy) = (r.x + r.w / 2., r.y + r.h / 2.);
    ((cx - sin * half, cy + cos * half), (cx + sin * half, cy - cos * half))
}

fn fill(paint: Paint, r: Rect, reach: f32) -> CanvasPaint {
    let stops = |g: CanvasGradient, from: u32, to: u32| g.add_color_stop(Percentage(0.), rgba(from)).add_color_stop(Percentage(1.), rgba(to)).into();
    match paint {
        Paint::Solid(c) => rgba(c).into(),
        Paint::Linear { angle, from, to } => {
            let (start, end) = gradient_line(angle, r);
            stops(CanvasGradient::linear(at(start), at(end)), from, to)
        }
        Paint::Radial { inner, outer } => {
            let centre = at((r.x + r.w / 2., r.y + r.h / 2.));
            stops(CanvasGradient::radial(centre, Points(0.), centre, Points(reach)), inner, outer)
        }
    }
}

pub(crate) fn paint(p: Painter, prim: &Prim, ground: Rgba) -> Painter {
    match *prim {
        Prim::Rect { rect, radius, paint } => {
            p.fill_style(fill(paint, rect, rect.w.hypot(rect.h) / 2.)).begin_path().round_rect(bounds(rect), Points(radius)).fill()
        }
        Prim::Circle { center, radius, paint } => {
            let square = Rect::new(center.0 - radius, center.1 - radius, 2. * radius, 2. * radius);
            p.fill_style(fill(paint, square, radius)).begin_path().arc(center.0, center.1, radius, 0., TAU).fill()
        }
        Prim::Line { from, to, width, color } => {
            p.stroke_style(rgba(color)).line_width(width).begin_path().move_to(from.0, from.1).line_to(to.0, to.1).stroke()
        }
        Prim::Text { origin, ref text, size, color } => p.font(&format!("{size}px {FONT}")).fill_style(rgba(color)).fill_text(text, origin.0, origin.1),
        Prim::Scrim { rect, radius, alpha, feather } => feather_steps(rect, radius, alpha, feather)
            .fold(p, |p, (rect, radius, alpha)| p.fill_style(Rgba { a: alpha, ..ground }).begin_path().round_rect(bounds(rect), Points(radius)).fill()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gradients_run_the_way_css_angles_point() {
        let r = Rect::new(0., 0., 100., 40.);
        let near =
            |(a, b): ((f32, f32), (f32, f32)), (c, d): ((f32, f32), (f32, f32))| [a.0 - c.0, a.1 - c.1, b.0 - d.0, b.1 - d.1].iter().all(|v| v.abs() < 1e-3);
        assert!(near(gradient_line(180., r), ((50., 0.), (50., 40.))), "180° runs top to bottom");
        assert!(near(gradient_line(90., r), ((0., 20.), (100., 20.))), "90° runs left to right");
    }
}
