// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The desktop tab deck, every open tab as a large card: how many go in a row, where the arrows
//! lead, and the blurred page behind them that its words stay readable on.

use std::ops::Range;

use crate::gesture::{DeckKey, deck_columns, deck_key};
use crate::theme::{contrast, over};

/// Between two cards of a row, and between two rows.
pub const GAP: (f32, f32) = (20., 18.);
/// The line with a tab's icon, title and cross under its card.
pub const LINE: f32 = 36.;
const LEAST: f32 = 270.;
/// Up to this many tabs, cards stay large on a wide window too.
const FEW: usize = 5;
/// How much taller a card of the first row is, where that row has fewer.
const TALLER: f32 = 1.28;
/// The least and the most of a card's width that it is high.
const SHAPE: (f32, f32) = (0.5, 0.9);

const WORDS: u32 = 0xffffffff;
const READABLE: f32 = 4.5;
const VEIL: u32 = 0x10182400;
const THINNEST: u32 = 0x59;

/// The parts a page's picture is averaged into, across and down.
pub const PARTS: (u32, u32) = (24, 15);

/// The cards' rows, the first with one card less where three or more fit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rows {
    count: usize,
    first: usize,
    other: usize,
}

impl Rows {
    pub fn of(count: usize, width: f32) -> Self {
        let fit = deck_columns(width, LEAST, GAP.0);
        let other = if count <= FEW { fit.min(3) } else { fit };
        Rows { count, first: if other > 2 { other - 1 } else { other }, other }
    }

    fn holds(self, row: usize) -> usize {
        if row == 0 { self.first } else { self.other }
    }

    /// The tabs of `row`; none past the last.
    fn tabs(self, row: usize) -> Range<usize> {
        let from = if row == 0 { 0 } else { self.first + (row - 1) * self.other };
        from.min(self.count)..(from + self.holds(row)).min(self.count)
    }

    pub fn iter(self) -> impl Iterator<Item = (usize, Range<usize>)> {
        (0..).map(move |row| (row, self.tabs(row))).take_while(|(_, tabs)| !tabs.is_empty())
    }

    /// A card's size in `row`, in an area that shows two rows at once.
    pub fn card(self, row: usize, (width, height): (f32, f32)) -> (f32, f32) {
        let wide = |n: usize| ((width - GAP.0 * (n - 1) as f32) / n as f32).max(1.);
        let share = if self.first < self.other { TALLER } else { 1. };
        let low = (height - 2. * LINE - GAP.1) / (1. + share);
        let w = wide(self.holds(row));
        (w, (if row == 0 { low * share } else { low }).clamp(w * SHAPE.0, w * SHAPE.1))
    }

    /// `gesture::deck_key` for these rows: up and down lead to the card nearest above or below.
    pub fn key(self, key: &str, held: bool, selected: usize) -> Option<DeckKey> {
        let at = selected.min(self.count.checked_sub(1)?);
        let row = if at < self.first { 0 } else { 1 + (at - self.first) / self.other };
        let to = match key {
            "up" => row.checked_sub(1),
            "down" => Some(row + 1),
            _ => return deck_key(key, held, at, self.count, 1),
        };
        let Some((to, tabs)) = to.map(|to| (to, self.tabs(to))).filter(|(_, tabs)| !tabs.is_empty()) else { return Some(DeckKey::Select(at)) };
        let across = (2 * (at - self.tabs(row).start) + 1) * self.holds(to) / (2 * self.holds(row));
        Some(DeckKey::Select((tabs.start + across).min(tabs.end - 1)))
    }
}

/// A page's RGBA picture as the mean colours of its `PARTS`, opaque; `None` for one too small.
pub fn soften((w, h): (u32, u32), rgba: &[u8]) -> Option<Vec<u8>> {
    let (across, down) = PARTS;
    if w < across || h < down || rgba.len() as u64 != u64::from(w) * u64::from(h) * 4 {
        return None;
    }
    let mut out = Vec::with_capacity((across * down * 4) as usize);
    for y in 0..down {
        for x in 0..across {
            let (left, right) = (x * w / across, (x + 1) * w / across);
            let mut sum = [0u64; 3];
            for line in y * h / down..(y + 1) * h / down {
                let at = |x: u32| (line as usize * w as usize + x as usize) * 4;
                for pixel in rgba[at(left)..at(right)].as_chunks::<4>().0 {
                    sum.iter_mut().zip(pixel).for_each(|(sum, part)| *sum += u64::from(*part));
                }
            }
            let n = u64::from((right - left) * ((y + 1) * h / down - y * h / down));
            out.extend(sum.map(|sum| (sum / n) as u8));
            out.push(0xff);
        }
    }
    Some(out)
}

/// What lies on the blurred page under white words, and the fill of a button there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Veil {
    pub ground: u32,
    pub button: u32,
}

/// The thinnest veil on which white words read over every one of the `parts` (`soften`).
pub fn veil(parts: &[u8]) -> Veil {
    let colours: Vec<u32> = parts.as_chunks::<4>().0.iter().map(|[r, g, b, _]| u32::from_be_bytes([*r, *g, *b, 0xff])).collect();
    let reads = |fill: u32| colours.iter().all(|c| contrast(WORDS, over(fill, *c)) >= READABLE);
    let ground = (THINNEST..0xff).map(|a| VEIL | a).find(|v| reads(*v)).unwrap_or(VEIL | 0xff);
    let light = 0xffffff33;
    let button = colours.iter().all(|c| contrast(WORDS, over(light, over(ground, *c))) >= READABLE);
    Veil { ground, button: if button { light } else { 0x00000033 } }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDTH: f32 = 973.;

    #[test]
    fn the_first_row_has_one_card_less_and_a_narrow_window_loses_columns() {
        let rows = |count, width| Rows::of(count, width).iter().map(|(_, r)| r.len()).collect::<Vec<_>>();
        assert_eq!(rows(5, WIDTH), [2, 3]);
        assert_eq!(rows(9, WIDTH), [2, 3, 3, 1]);
        assert_eq!(rows(5, 2000.), [2, 3], "a few stay large");
        assert_eq!(rows(9, 1200.), [3, 4, 2]);
        assert_eq!(rows(5, 600.), [2, 2, 1]);
        assert_eq!(rows(3, 300.), [1, 1, 1]);
        assert_eq!(rows(3, 0.), [1, 1, 1]);
        assert_eq!(rows(0, WIDTH), [0; 0]);
    }

    #[test]
    fn two_rows_fill_the_window_and_no_card_leaves_its_width() {
        let area = (WIDTH, 690.);
        let rows = Rows::of(5, area.0);
        let (large, small) = (rows.card(0, area), rows.card(1, area));
        assert!((2. * large.0 + GAP.0 - WIDTH).abs() < 0.01 && (3. * small.0 + 2. * GAP.0 - WIDTH).abs() < 0.01);
        assert!((large.1 + small.1 + 2. * LINE + GAP.1 - area.1).abs() < 0.01, "{large:?} {small:?}");
        assert!(large.1 > small.1);
        for area in [(0., 0.), (WIDTH, 100.), (300., 3000.)] {
            let (w, h) = Rows::of(5, area.0).card(1, area);
            assert!(w >= 1. && h >= w * SHAPE.0 && h <= w * SHAPE.1, "{area:?}: {w} {h}");
        }
    }

    #[test]
    fn arrows_lead_to_the_nearest_card_of_the_row_above_or_below() {
        let rows = Rows::of(5, WIDTH);
        let go = |rows: Rows, key: &str, at: usize| match rows.key(key, false, at) {
            Some(DeckKey::Select(to)) => to,
            other => panic!("{other:?}"),
        };
        assert_eq!([0, 1].map(|at| go(rows, "down", at)), [2, 4]);
        assert_eq!([2, 3, 4].map(|at| go(rows, "up", at)), [0, 1, 1]);
        assert_eq!((go(rows, "up", 1), go(rows, "down", 3)), (1, 3), "nothing there");
        assert_eq!(go(Rows::of(3, WIDTH), "down", 1), 2, "a short row's last card");
        assert_eq!((go(rows, "right", 1), go(rows, "left", 2), go(rows, "home", 4), go(rows, "end", 0)), (2, 1, 0, 4));
        assert_eq!(rows.key("enter", false, 9), Some(DeckKey::Open(4)));
        assert_eq!(rows.key("delete", false, 1), Some(DeckKey::Close(1)));
        assert_eq!(rows.key("delete", true, 1), None);
        assert_eq!(Rows::of(0, WIDTH).key("down", false, 0), None);
    }

    #[test]
    fn a_picture_is_averaged_into_its_parts() {
        let (w, h) = (PARTS.0 * 2, PARTS.1 * 2);
        let rgba: Vec<u8> = (0..w * h).flat_map(|i| if i % w < 2 { [100 * (i % 2) as u8, 0, 0, 0] } else { [9, 9, 9, 255] }).collect();
        let parts = soften((w, h), &rgba).unwrap();
        assert_eq!(parts.len() as u32, PARTS.0 * PARTS.1 * 4);
        assert_eq!((&parts[..4], &parts[4..8]), (&[50, 0, 0, 255][..], &[9, 9, 9, 255][..]));
        assert_eq!(soften((w, h), &rgba[4..]), None);
        assert_eq!(soften((4, 4), &[0; 64]), None);
    }

    #[test]
    fn white_words_read_over_every_page() {
        for page in [0x000000ffu32, 0x3d2b52ff, 0x808080ff, 0xffd090ff, 0xffffffff] {
            let v = veil(&page.to_be_bytes());
            let ground = over(v.ground, page);
            assert!(contrast(WORDS, ground) >= READABLE && contrast(WORDS, over(v.button, ground)) >= READABLE, "{page:08x} {v:x?}");
        }
        assert_eq!(veil(&0x000000ffu32.to_be_bytes()), Veil { ground: VEIL | THINNEST, button: 0xffffff33 });
        assert_eq!(veil(&[0, 0, 0, 255, 255, 255, 255, 255]).ground, veil(&[255; 4]).ground, "the brightest part decides");
    }
}
