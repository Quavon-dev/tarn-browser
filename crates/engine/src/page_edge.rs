// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The colours with which the shell goes on beside a page, read from pictures of its edges.

use std::collections::HashMap;
use std::ops::Range;
use std::time::{Duration, Instant};

/// A pixel, its channels in the order the picture has them.
pub type Pixel = [u8; 4];

/// The most frequent colour of a row at the page's edge, the first of several.
pub fn usual<T: PartialEq>(row: &[T]) -> Option<&T> {
    let mut most = (None, 0);
    for colour in row {
        let times = row.iter().filter(|c| *c == colour).count();
        if times > most.1 {
            most = (Some(colour), times);
        }
        if times * 2 >= row.len() {
            break;
        }
    }
    most.0
}

/// The colour of each row of a page's left edge, from a picture `stride` bytes a row whose first
/// `width` pixels are looked at. Text and thin lines leave no mark, and a photograph stays as it is.
pub fn down_the_left(picture: &[u8], stride: usize, width: usize) -> Vec<Pixel> {
    /// Rows on each side a colour has to outnumber to stay.
    const AROUND: usize = 48;
    if width == 0 || stride < width * 4 {
        return Vec::new();
    }
    let rows: Vec<Pixel> = picture.chunks_exact(stride).filter_map(|row| usual(row[..width * 4].as_chunks().0).copied()).collect();
    let mut known = HashMap::new();
    let colours: Vec<usize> = rows
        .iter()
        .map(|colour| {
            let next = known.len();
            *known.entry(*colour).or_insert(next)
        })
        .collect();
    // How many of the rows around have each colour, and how many colours there are with each such number.
    let (mut times, mut with) = (vec![0; known.len()], [0; 2 * AROUND + 2]);
    with[0] = known.len();
    let mut move_by = |times: &mut [usize], colour: usize, more: bool| {
        with[times[colour]] -= 1;
        times[colour] = if more { times[colour] + 1 } else { times[colour] - 1 };
        with[times[colour]] += 1;
        with.iter().rposition(|colours| *colours > 0).unwrap_or(0)
    };
    let mut most = 0;
    colours.iter().take(AROUND).for_each(|colour| most = move_by(&mut times, *colour, true));
    let keep = |n: usize| {
        if let Some(gone) = n.checked_sub(AROUND + 1) {
            most = move_by(&mut times, colours[gone], false);
        }
        if let Some(next) = colours.get(n + AROUND) {
            most = move_by(&mut times, *next, true);
        }
        let mut near = n.saturating_sub(AROUND)..(n + AROUND + 1).min(rows.len());
        let kept = if times[colours[n]] == most { None } else { near.find(|row| times[colours[*row]] == most) };
        rows[kept.unwrap_or(n)]
    };
    (0..rows.len()).map(keep).collect()
}

/// Whether the shell has to hear that the edge changed from the colour `a` to `b`: it does not for
/// one the eye cannot tell apart, nor for a small one while the page still `moves`.
pub fn differs(a: u32, b: u32, moves: bool) -> bool {
    let least = if moves { 16 } else { 4 };
    [24, 16, 8].iter().any(|n| (a >> n & 0xff).abs_diff(b >> n & 0xff) >= least)
}

/// The points from the page's top that lie beside the address field in the sidebar.
pub const BESIDE_FIELD: Range<u32> = 20..80;
/// Between two times the shell hears the edge's colour, which it blends; four times as long while the
/// page moves.
pub const TOLD: Duration = Duration::from_millis(250);

/// The colour beside the address field of a page drawn offscreen, whose every frame can be read, and
/// when the shell hears it.
#[derive(Default)]
pub struct Beside {
    told: Option<(u32, Instant)>,
    seen: Option<(u32, Instant)>,
}

impl Beside {
    /// Reads a frame of `width` pixels a row, `scale` of them a point. The first `wide` points of it are
    /// what shows, mirrored, through the field: its premultiplied pixels over the white the shell fills
    /// the page with. All of them transparent, the page has drawn nothing yet and has no colour.
    pub fn look(&mut self, rgba: &[u8], width: usize, wide: f32, scale: f32, now: Instant) {
        let across = (0..((wide * scale) as usize).clamp(1, width.max(1))).step_by((8. * scale) as usize);
        let at = |y: u32, x: usize| rgba.get(((y as f32 * scale) as usize * width + x) * 4..)?.first_chunk::<4>();
        let seen = BESIDE_FIELD.step_by(8).flat_map(|y| across.clone().filter_map(move |x| at(y, x)));
        let (sum, count, drawn) = seen.fold(([0; 3], 0, false), |(sum, count, drawn), p| {
            ([0, 1, 2].map(|n| sum[n] + u32::from(p[n]) + u32::from(255 - p[3])), count + 1, drawn || p[3] > 0)
        });
        if drawn {
            let [red, green, blue] = sum.map(|part| (part + count / 2) / count);
            self.seen = Some((red << 24 | green << 16 | blue << 8 | 0xff, now));
        }
    }

    /// The colour the shell has to hear now.
    pub fn tell(&mut self, now: Instant) -> Option<u32> {
        let (seen, at) = self.seen?;
        let moves = now.duration_since(at) < TOLD;
        let due = self.told.is_none_or(|(told, at)| differs(told, seen, moves) && now.duration_since(at) >= if moves { TOLD * 4 } else { TOLD });
        due.then(|| self.told = Some((seen, now)))?;
        Some(seen)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_colour_beside_the_field_is_that_of_all_that_shows_through_it() {
        let picture: Vec<u8> = (0..100 * 40).flat_map(|n| if n % 40 < 16 { [200, 0, 0, 255] } else { [0, 100, 0, 255] }).collect();
        let (mut edge, now) = (Beside::default(), Instant::now());
        edge.look(&picture, 40, 32., 1., now);
        assert_eq!(edge.tell(now), Some(0x643200ff));
        edge.look(&picture, 40, 0., 1., now);
        assert_eq!(edge.seen.map(|(seen, _)| seen), Some(0xc80000ff), "no part of the page is under it");
    }

    #[test]
    fn a_page_lies_over_white_and_has_no_colour_before_it_draws() {
        let heard = |pixel: fn(usize, usize) -> Pixel| {
            let picture: Vec<u8> = (0..100 * 40).flat_map(|n| pixel(n % 40, n / 40)).collect();
            let (mut edge, now) = (Beside::default(), Instant::now());
            edge.look(&picture, 40, 32., 1., now);
            edge.tell(now)
        };
        assert_eq!(heard(|_, _| [0; 4]), None);
        assert_eq!(heard(|x, y| if x < 16 && y == 28 { BLACK } else { [0; 4] }), Some(0xefefefff), "text without a background");
        assert_eq!(heard(|_, _| [128, 0, 0, 128]), Some(0xff7f7fff), "half transparent red");
        assert_eq!(heard(|x, _| if x < 16 { [0; 4] } else { GREEN }), Some(0xa8daadff));
        assert_eq!(heard(|_, _| BLACK), Some(0x000000ff));
    }

    #[test]
    fn the_shell_hears_the_colour_beside_the_field_seldom_while_the_page_moves_and_once_it_rests() {
        let frame = |colour: u8| (0..100).flat_map(|y| if (20..80).contains(&y) { [colour, 0, 0, 255] } else { [9; 4] }).collect::<Vec<u8>>();
        let (mut edge, start) = (Beside::default(), Instant::now());
        let at = |ms| start + Duration::from_millis(ms);
        assert_eq!(edge.tell(start), None, "nothing was drawn yet");
        edge.look(&frame(100), 1, 0., 1., start);
        assert_eq!(edge.tell(start), Some(0x640000ff));
        assert_eq!(edge.tell(at(5000)), None, "at rest");
        let heard: Vec<u64> = (0..200)
            .filter(|n| {
                edge.look(&frame(*n as u8), 1, 0., 1., at(6000 + n * 10));
                edge.tell(at(6000 + n * 10)).is_some()
            })
            .collect();
        assert_eq!(heard, [0, 100]);
        assert_eq!(edge.tell(at(8000)), Some(0xc70000ff));
        edge.look(&frame(207), 1, 0., 1., at(9900));
        assert_eq!(edge.tell(at(10000)), None, "a small change, and it may go on");
        assert_eq!(edge.tell(at(10200)), Some(0xcf0000ff));
        edge.look(&frame(209), 1, 0., 1., at(11000));
        assert_eq!(edge.tell(at(15000)), None, "the eye cannot tell the two apart");
    }

    const WHITE: Pixel = [255; 4];
    const GREEN: Pixel = [80, 180, 90, 255];
    const BLACK: Pixel = [0, 0, 0, 255];

    #[test]
    fn a_header_keeps_its_height_and_text_and_lines_leave_no_mark() {
        let picture: Vec<u8> = (0..400)
            .flat_map(|y| {
                (0..12).map(move |x| {
                    if x < 2 || y > 200 && y % 100 < 40 {
                        BLACK
                    } else if y < 100 {
                        GREEN
                    } else {
                        WHITE
                    }
                })
            })
            .flatten()
            .collect();
        let edge = down_the_left(&picture, 48, 12);
        assert_eq!(edge.len(), 400);
        assert!(edge[..100].iter().all(|c| *c == GREEN) && edge[100..].iter().all(|c| *c == WHITE));
        let photograph: Vec<u8> = (0..400).flat_map(|y: u32| [y.to_le_bytes(); 12]).flatten().collect();
        assert!(down_the_left(&photograph, 48, 12).iter().zip(0u32..).all(|(c, y)| *c == y.to_le_bytes()));
        assert!(down_the_left(&picture, 0, 0).is_empty() && down_the_left(&[], 48, 12).is_empty());
    }

    #[test]
    fn every_row_takes_the_usual_colour_of_the_rows_around_it_if_its_own_is_rarer() {
        let mut seed = 7u32;
        for colours in [1, 2, 3, 9, 200] {
            let rows: Vec<Pixel> = (0..700)
                .map(|_| {
                    seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                    [(seed >> 16) as u8 % colours, 0, 0, 255]
                })
                .collect();
            for (n, colour) in down_the_left(rows.as_flattened(), 4, 1).iter().enumerate() {
                let near = &rows[n.saturating_sub(48)..(n + 49).min(rows.len())];
                let often = |colour: &Pixel| near.iter().filter(|c| *c == colour).count();
                let usual = usual(near).unwrap();
                assert_eq!(colour, if often(usual) > often(&rows[n]) { usual } else { &rows[n] }, "row {n} of {colours} colours");
            }
        }
    }

    #[test]
    fn only_a_change_the_eye_can_see_is_told() {
        assert!(!differs(0x102030ff, 0x102030ff, false) && !differs(0x102030ff, 0x13232dff, false));
        assert!(differs(0x102030ff, 0x102034ff, false) && !differs(0x102030ff, 0x102034ff, true) && differs(0xffffffff, 0x000000ff, true));
    }

    #[test]
    fn the_usual_colour_of_a_row_is_its_most_frequent() {
        assert_eq!(usual(&[WHITE, GREEN, BLACK, GREEN]), Some(&GREEN));
        assert_eq!(usual(&[WHITE, GREEN]), Some(&WHITE));
        assert_eq!(usual::<Pixel>(&[]), None);
    }
}
