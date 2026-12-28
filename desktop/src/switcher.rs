// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The tab switcher: hold ⌃ and press Tab to step through the space's tabs in the sidebar's order,
//! each a card with its page; letting go shows the one picked. It starts on the tab used before this one, so a
//! quick press and release goes back and forth between two tabs without anything appearing.

use std::time::{Duration, Instant};

use browser_core::sidebar;
use browser_core::switcher::{SHOW_DELAY, Switcher};
use browser_core::tabs::TabKey;
use rune::{Color, Curve, Easing, El, LoopSpec, Pixels, Spring, SpringPair, Transition, Tx, WheelEvent, el, row, text};

use crate::design::{motion, radius, size, space, text as type_};
use crate::state::State;
use crate::swipe::page_picture;
use crate::views::{favicon, key_id};

/// The narrowest and widest card, and how many are in sight at once.
const CARD: (f32, f32) = (140.0, 220.0);
const IN_SIGHT: usize = 5;
/// The height of a page's picture, of its width.
const SHAPE: f32 = 0.63;
const GAP: f32 = 16.0;
/// How wide the next card shows at an end that has more.
const SLIVER: f32 = 44.0;
/// How far a trackpad scrolls for the row to move by a card.
const NOTCH: f32 = 40.0;
/// The room beside the row.
const SIDE: f32 = 32.0;
const LINE: f32 = 30.0;
/// The icon of a card without a picture, as wide as a sliver has room for.
const ICON: f32 = SLIVER - 2.0 * space::S4;
const BADGE: f32 = 28.0;
const BADGE_CORNER: f32 = 8.0;
/// How long each card waits for the one nearer the middle.
const STEP: f32 = 0.017;
/// How long the picked card stays once the others go.
const LINGER: f32 = 0.18;
/// How often the held keys are looked at.
const WATCH: Duration = Duration::from_millis(16);

/// The switcher, and what this shell knows of it.
pub type Open = (Switcher, Cards);

pub struct Cards {
    /// When the keys were first pressed.
    since: Instant,
    /// The pictures the cards have so far.
    pub pictures: Vec<(TabKey, Pixels)>,
    asked: Vec<TabKey>,
    /// The first whole card: the keys and scrolling move the row, pointing at a card never does.
    first: usize,
    /// Whether the row moved since it opened.
    moved: bool,
    /// How far the row was scrolled since it last moved.
    pull: f32,
    /// The card under the pointer.
    over: Option<TabKey>,
}

impl State {
    pub fn press_switcher(&mut self, forward: bool) {
        match &mut self.switcher {
            Some((open, _)) => open.step(forward),
            None => {
                let (model, order) = (&self.model, sidebar::deck(&self.model));
                let mut open = Switcher::open(order, None, false).filter(|open| open.order.iter().any(|k| Some(*k) != model.active));
                if let Some(open) = &mut open {
                    if forward && let Some(last) = model.recent(true) {
                        open.pick(last);
                    } else {
                        open.select(open.order.iter().position(|k| Some(*k) == model.active).unwrap_or(0));
                        open.step(forward);
                    }
                }
                let cards = || Cards { since: Instant::now(), pictures: Vec::new(), asked: Vec::new(), first: 0, moved: false, pull: 0.0, over: None };
                self.switcher = open.map(|open| (open, cards()));
            }
        }
        let Some((open, cards)) = &mut self.switcher else { return };
        let (fits, first) = (Row::of(self.bar.page[2], open.order.len()).fits, cards.first);
        cards.first = open.index.saturating_sub(fits / 2).min(open.order.len() - fits);
        cards.moved |= open.shown && cards.first != first;
        self.picture_cards();
    }

    /// Asks for the pictures of the cards in sight and the next ones, no larger than the cards are,
    /// so that no picture holds up their motion. A quick switch shows no cards and asks for none.
    fn picture_cards(&mut self) {
        let Some((open, cards)) = self.switcher.as_mut().filter(|(open, _)| open.shown) else { return };
        let fits = Row::of(self.bar.page[2], open.order.len()).fits;
        let near = open.order.iter().skip(cards.first.saturating_sub(2)).take(fits + 4);
        let new: Vec<_> = near.filter(|k| !cards.asked.contains(k)).copied().collect();
        cards.asked.extend(&new);
        for key in new {
            self.ask_picture(key, CARD.1);
        }
    }

    fn scroll_switcher(&mut self, w: &WheelEvent) {
        let Some((open, cards)) = &mut self.switcher else { return };
        let fits = Row::of(self.bar.page[2], open.order.len()).fits;
        let by = if w.dx.abs() > w.dy.abs() { w.dx } else { w.dy };
        cards.pull = if w.precise { cards.pull + by } else { NOTCH.copysign(by) };
        let steps = (cards.pull / NOTCH).trunc();
        cards.pull -= steps * NOTCH;
        cards.first = cards.first.saturating_add_signed(-steps as isize).min(open.order.len() - fits);
        cards.moved |= steps != 0.0;
        open.select(open.index.clamp(cards.first, cards.first + fits - 1));
        self.picture_cards();
    }

    /// Shows the cards once the keys have been held a moment, and the picked tab once they are let
    /// go (`held` false); true when something changed, and how long until the next look.
    pub fn poll_switcher(&mut self, held: bool) -> (bool, Option<Duration>) {
        let Some((switcher, cards)) = &mut self.switcher else { return (false, None) };
        if !held {
            let key = switcher.selected();
            self.switcher = None;
            self.select_key(key);
            return (true, None);
        }
        let appears = !switcher.shown && cards.since.elapsed() >= SHOW_DELAY;
        switcher.shown |= appears;
        if appears {
            self.picture_cards();
        }
        (appears, Some(WATCH))
    }

    pub fn switcher_shown(&self) -> bool {
        self.switcher.as_ref().is_some_and(|(open, ..)| open.shown)
    }
}

/// How many whole cards the page has room for, how wide they are, and whether there are more.
struct Row {
    fits: usize,
    wide: f32,
    more: bool,
}

impl Row {
    fn of(page: f32, count: usize) -> Row {
        let fit = |room: f32| (((room + GAP) / (CARD.0 + GAP)) as usize).clamp(1, IN_SIGHT);
        let room = page - 2.0 * SIDE;
        let more = fit(room) < count;
        let room = if more { room - 2.0 * (SLIVER + GAP) } else { room };
        let fits = fit(room).min(count);
        Row { fits, wide: ((room + GAP) / fits as f32 - GAP).clamp(CARD.0, CARD.1).round(), more }
    }
}

fn filling() -> El {
    el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
}

/// A streak of light that crosses a card once as the pointer comes over it.
fn sheen() -> El {
    let light = |a: f32| Color::WHITE.alpha(a);
    filling()
        .key("sheen")
        .inert()
        .a11y_hidden()
        .linear_gradient(1.9, [(0.3, light(0.0)), (0.5, light(0.3)), (0.7, light(0.0))])
        .looping(LoopSpec::slide(0.5, [-1.0, 0.0], [1.0, 0.0]).easing(Easing::LINEAR))
        .loop_times(1)
}

pub fn view(s: &State, dark: bool) -> El {
    let [x, y, w, h] = s.bar.page;
    // Always there, so that what leaves it can fade.
    let place = el().key("switcher").absolute(x, y).size(w, h);
    let Some((switcher, cards)) = s.switcher.as_ref().filter(|(sw, _)| sw.shown) else { return place };
    let count = switcher.order.len();
    let Row { fits, wide, more } = Row::of(w, count);
    let face_h = ((wide - 2.0 * space::S4) * SHAPE).round();
    let tall = space::S4 + face_h + LINE;
    let first = cards.first.min(count - fits);
    // Room for a sliver at both ends as soon as there is one, so that the row stays in its place.
    let end = if more { SLIVER + GAP } else { 0.0 };
    let left = ((w - 2.0 * end - fits as f32 * (wide + GAP) + GAP) / 2.0).round();
    let top = ((h - tall) / 2.0).round();
    let at = |i: usize| left + end + (i - first) as f32 * (wide + GAP);
    let middle = first as f32 + (fits - 1) as f32 / 2.0;

    let corner = radius::float();
    let round = radius::inside(corner, space::S4);
    let p = &s.sheet_palette(tall, dark);
    let glide = if s.prefs.reduce_motion { motion::INSTANT } else { motion::POP_IN };
    let springs = SpringPair::new(Spring::new(0.32, 0.0), motion::EXIT);
    let fades = |el: El| el.transition_opacity_motion(Curve::tween(0.1, Easing::EASE_OUT), Curve::tween(0.15, Easing::EASE_OUT));

    let place = place.role("listbox").label("Tabs");
    let scrolls = |s: &mut State, w: WheelEvent, _: &mut Tx| {
        s.scroll_switcher(&w);
        true
    };
    let mut place = if more { place.on_wheel(scrolls) } else { place };
    let picture = |key: TabKey| cards.pictures.iter().find(|(k, _)| *k == key).map(|(_, pixels)| page_picture(pixels, (wide - 2.0 * space::S4, face_h)));
    let glass = |id: String, el: El, inside: El| {
        let sheet = filling();
        // Its own shadow, as a sheet clips the one it has.
        fades(s.sheet_shadow(el, corner, dark)).child(s.glass(Some(&id), sheet, tall, corner, dark).child(inside))
    };
    let option = |key: TabKey, title: &str, on: bool| {
        let el = el().key(format!("recent-{}", key_id(key))).role("option").a11y_selected(on).label(title.to_owned());
        el.on_press(move |s: &mut State| {
            s.switcher = None;
            s.select_key(key);
        })
    };
    let at_ends = [(first.checked_sub(1), left), (Some(first + fits), at(first + fits))];
    for (n, (i, x)) in at_ends.into_iter().enumerate() {
        let Some(t) = i.and_then(|i| s.tab(*switcher.order.get(i)?)) else { continue };
        let face = el().absolute(space::S4, space::S4).size(ICON, face_h).radius(round).clip_rounded(round);
        let face = match picture(t.key) {
            Some(picture) => face.child(picture),
            None => face.fill(p.tile).center().child(favicon(t, ICON, p, dark)),
        };
        let inside = option(t.key, &t.title, false).pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).child(face);
        let sliver = el().key(format!("more-{n}")).absolute(x, top).size(SLIVER, tall).transition(Transition::opacity());
        place = place.child(glass(format!("switcher-more-{n}"), sliver, inside.transition(Transition::opacity())));
    }
    for (i, t) in switcher.order.iter().enumerate().skip(first).take(fits).filter_map(|(i, k)| Some((i, s.tab(*k)?))) {
        let (key, on, away) = (t.key, i == switcher.index, i as f32 - middle);
        let face = el().absolute(space::S4, space::S4).size(wide - 2.0 * space::S4, face_h).radius(round).clip_rounded(round);
        let face = match picture(key) {
            Some(picture) => {
                let badge = row().absolute(space::S3, face_h - BADGE - space::S3).size(BADGE, BADGE).radius(BADGE_CORNER).center();
                face.child(picture).child(badge.fill(s.palette(dark).float.alpha(1.0)).child(favicon(t, size::FAVICON, p, dark)))
            }
            None => face.fill(p.tile).center().child(favicon(t, 36.0, p, dark)),
        };
        let face = face.children((cards.over == Some(key)).then(sheen));
        let words = text(t.title.clone()).font(if on { type_::STRONG } else { type_::BODY }).color(if on { p.ink } else { p.ink_muted }).truncate_fade();
        let title = row().absolute(space::S5, tall - LINE).size(wide - 2.0 * space::S5, LINE).center_y().child(words.grow(1.0).flex_basis(0.0).min_w(0.0));
        // A card slides and fades but never changes its size: the system lays a sheet of glass out
        // anew for each size, which holds the frame up.
        let beyond = match i {
            i if more && i == first => -end,
            i if more && i + 1 == first + fits => end,
            _ => 0.0,
        };
        let from = if cards.moved { beyond } else { -away * 0.11 * (wide + GAP) };
        let slides = |x: f32| Transition::offset(x, 0.0).combined(Transition::opacity());
        let card = option(key, &t.title, on)
            .absolute(at(i), top)
            .size(wide, tall)
            .motion(glide)
            .transition(Transition::asymmetric(slides(from), slides(beyond)).springs(springs))
            .enter_delay(if cards.moved { 0.0 } else { away.abs() * STEP })
            .exit_delay(if on { LINGER } else { 0.0 })
            .on_pointer_move_local(move |s: &mut State, _, _: &mut Tx| {
                if let Some((open, _)) = &mut s.switcher {
                    open.select(i);
                }
            })
            .on_hover_change(move |s: &mut State, inside: bool, _: &mut Tx| {
                if let Some((_, cards)) = s.switcher.as_mut().filter(|(_, cards)| inside || cards.over == Some(key)) {
                    cards.over = inside.then_some(key);
                }
            });
        place = place.child(glass(format!("switcher-{}", key_id(key)), card, filling().child(face).child(title)));
    }
    let ring = el().key("switcher-pick").absolute(at(switcher.index), top).size(wide, tall).radius(corner).border(2.0, p.accent);
    let ring = ring.inert().a11y_hidden().motion(glide).transition(Transition::opacity()).enter_delay(0.09).exit_delay(LINGER);
    place.child(fades(ring))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_cards_that_show_ask_the_pages_for_their_pictures() {
        let mut s = crate::state::tests::fresh();
        s.demo_sidebar();
        s.press_switcher(true);
        let asked = |s: &State| s.switcher.as_ref().unwrap().1.asked.len();
        assert_eq!((s.poll_switcher(true).0, asked(&s)), (false, 0));
        let since = &mut s.switcher.as_mut().unwrap().1.since;
        *since = since.checked_sub(SHOW_DELAY).unwrap();
        assert!(s.poll_switcher(true).0 && asked(&s) > 1);
    }
}
