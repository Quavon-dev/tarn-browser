// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The Shield card as Settings shows it: it leans away under the pointer, its engraved mark rises,
//! and a click turns it over.

use std::f32::consts::PI;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use browser_core::shield_card::{Card, H, W, back_svg, engraving_svg, front_svg};
use browser_core::tilt::TILT;
use rune::{El, Pixels, SurfaceFit, el};

use super::shield_image::raster;
use crate::design::{motion, radius};
use crate::state::State;

/// How far the mark rises off the card, in points.
const LIFT: f32 = 11.0;

pub const SIZE: (f32, f32) = (W as f32, H as f32);

/// The front without its mark, the mark and the back.
type Sides = [Pixels; 3];

#[derive(Default)]
pub struct Face {
    drawn: Option<(Card, Sides)>,
    /// The card being drawn, or without an answer to wait for, the one that could not be.
    drawing: Option<(Card, Option<Receiver<Option<Sides>>>)>,
    /// Where the pointer is over the card, each axis from -1 to 1.
    aim: Option<(f32, f32)>,
    flipped: bool,
}

fn sides(card: &Card) -> Option<Sides> {
    let side = |svg: String| raster(&svg, 2).map(|(w, h, rgba)| Pixels::from_rgba(w, h, rgba));
    Some([side(front_svg(card, false))?, side(engraving_svg(card))?, side(back_svg(card))?])
}

impl State {
    pub fn flip_shield_card(&mut self) {
        self.tools.face.get_mut().flipped ^= true;
    }

    /// Where the pointer is over the card, each axis from -1 to 1.
    pub fn shield_card_aim(&self) -> Option<(f32, f32)> {
        self.tools.face.borrow().aim
    }

    pub fn shield_card_turned(&self) -> bool {
        self.tools.face.borrow().flipped
    }

    /// Gives the shown profile's card another look.
    pub fn change_shield_design(&mut self) {
        if let Some((private, id)) = self.model.profile() {
            self.core.store(private).new_shield_design(id).ok();
        }
    }

    /// Has `card` drawn off the main thread, one at a time; the one before it shows until then.
    fn draw_face(&self, card: &Card) {
        let mut face = self.tools.face.borrow_mut();
        if face.drawn.as_ref().is_some_and(|(c, _)| c == card) || face.drawing.as_ref().is_some_and(|(c, waiting)| c == card || waiting.is_some()) {
            return;
        }
        let (send, answer) = channel();
        let (wake, of) = (self.engine.waker.clone(), card.clone());
        std::thread::spawn(move || {
            send.send(sides(&of)).ok();
            if let Some(wake) = wake {
                wake();
            }
        });
        face.drawing = Some((card.clone(), Some(answer)));
    }

    /// True once a card is drawn.
    pub fn poll_shield_face(&mut self) -> bool {
        let face = self.tools.face.get_mut();
        let Some((card, waiting)) = &mut face.drawing else { return false };
        let made = match waiting.as_ref().map(Receiver::try_recv) {
            Some(Ok(made)) => made,
            Some(Err(TryRecvError::Disconnected)) => None,
            Some(Err(TryRecvError::Empty)) | None => return false,
        };
        *waiting = None;
        let Some(made) = made else { return false };
        face.drawn = Some((card.clone(), made));
        face.drawing = None;
        true
    }
}

pub fn view(s: &State, card: &Card) -> El {
    s.draw_face(card);
    let face = s.tools.face.borrow();
    let (w, h) = SIZE;
    let reduce = s.prefs.reduce_motion;
    let (across, down) = face.aim.filter(|_| !reduce).unwrap_or_default();
    let curve = if reduce { motion::INSTANT } else { motion::PANEL };
    let turned = if face.flipped { PI } else { 0.0 };
    let side = |key: &'static str, from: f32, pixels: &Pixels| {
        el().key(key)
            .absolute(0.0, 0.0)
            .size(w, h)
            .radius(radius::card())
            .clip_rounded(radius::card())
            .rotate_y(across * TILT + turned - from)
            .rotate_y_motion(curve)
            .rotate_x(-down * TILT)
            .rotate_x_motion(curve)
            .child(el().absolute(0.0, 0.0).size(w, h).pixels_fit(pixels, SurfaceFit::Stretch))
    };
    let shown = if face.flipped { "back" } else { "front" };
    let mut out = el()
        .key("shield-face")
        .role("button")
        .label(format!("Shield card of {}, {shown}. Turn over", card.name))
        .focusable(true)
        .size(w, h)
        .on_press(|s: &mut State| s.flip_shield_card())
        .on_pointer_move_local(|s: &mut State, at, _| {
            let axis = |v: f32, size: f32| (v / size * 2.0 - 1.0).clamp(-1.0, 1.0);
            s.tools.face.get_mut().aim = Some((axis(at.x, at.w), axis(at.y, at.h)));
        })
        .on_hover_change(|s: &mut State, over, _| {
            if !over {
                s.tools.face.get_mut().aim = None;
            }
        });
    if !reduce {
        out = out.press_scale(0.965);
    }
    if let Some((_, [front, mark, back])) = &face.drawn {
        let rise = ((across * TILT).sin() * LIFT, (down * TILT).sin() * LIFT);
        let mark = el().absolute(rise.0, rise.1).size(w, h).pixels_fit(mark, SurfaceFit::Stretch);
        out = out.child(side("shield-front", 0.0, front).child(mark)).child(side("shield-back", PI, back));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::fresh;

    fn drawn(s: &mut State) -> Card {
        let card = s.shield_card().unwrap();
        s.draw_face(&card);
        for _ in 0..600 {
            if s.poll_shield_face() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(s.tools.face.get_mut().drawn.as_ref().is_some_and(|(c, _)| *c == card), "drawn off the main thread");
        card
    }

    #[test]
    fn the_card_turns_over_and_takes_another_design() {
        let mut s = fresh();
        let before = drawn(&mut s);
        s.section = crate::state::Section::General;
        let mut rt = rune::Runtime::new(s, crate::settings::view, (900.0, 4000.0), rune::Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        for side in ["front", "back"] {
            let name = format!("Shield card of {}, {side}. Turn over", before.name);
            let card = rt.find_by_role("button", &name).unwrap().rect;
            assert_eq!((card[2], card[3]), (W as f32, H as f32));
            let at = (card[0] + card[2] / 2.0, card[1] + card[3] / 2.0);
            rt.pointer_down(at.0, at.1);
            rt.pointer_up(at.0, at.1);
            rt.invalidate();
            rt.frame(1.0 / 60.0);
        }
        assert!(!rt.state.tools.face.borrow().flipped, "a second click turns it back");
        rt.state.change_shield_design();
        assert_ne!(drawn(&mut rt.state).seed, before.seed);
    }
}
