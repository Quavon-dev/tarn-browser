// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The small ASCII lake in each preview of the tour's Look scene: a range of peaks over still
//! water that mirrors it, with stars in the looks that have them.

use super::tour::Look;
use crate::backdrop::Prim;
use crate::fog::{RAMP, fbm, hash};

/// Where the water starts, as a share of the height.
const WATER: f32 = 0.66;
/// Each peak: its centre, its top and how steeply it falls, in shares of the preview.
const PEAKS: [(f32, f32, f32); 4] = [(0.8, 0.22, 1.9), (0.62, 0.42, 1.7), (0.16, 0.34, 1.8), (0.36, 0.5, 1.6)];
/// A row is this much taller than a column is wide.
const ROW: f32 = 1.83;

/// The glyph at column `c`, row `r` of the range and its tone, 1 (far) to 4 (near), if any.
fn mount(c: i32, r: i32, cols: i32, rows: i32) -> Option<(u8, usize)> {
    let (x, y) = (c as f32 / cols as f32, r as f32 / rows as f32);
    let (mut best, mut left) = (9., false);
    for (px, top, slope) in PEAKS {
        let h = top + (x - px).abs() * slope + (fbm(x * 38. + 2., 2.) - 0.5) * 0.05;
        if h < best {
            (best, left) = (h, x < px);
        }
    }
    if y < best {
        return None;
    }
    let depth = (y - best) * rows as f32;
    if depth < (3.2 - (y - 0.14) * 14.).max(1.2) - fbm(c as f32 * 0.3, r as f32 * 0.5 + 2.) * 1.4 {
        return Some((
            if hash(c, r) > 0.5 {
                b'^'
            } else if left {
                b'/'
            } else {
                b'\\'
            },
            3,
        ));
    }
    let v = 0.2 + fbm(c as f32 * 0.12 + 2., r as f32 * 0.22) * 0.7;
    Some((RAMP[((v * 9.) as usize).clamp(1, 10)], if left { 4 } else { 2 }))
}

/// The lake of `look` on a `w` × `h` preview, `cols` glyphs across, as one line of text per row
/// and tone; the shell paints the window's gradient under it.
pub fn preview(look: Look, w: f32, h: f32, cols: i32) -> Vec<Prim> {
    let palette = look.colours().lake;
    let cw = w / cols as f32;
    let rows = (h / (cw * ROW)).ceil() as i32;
    let mut prims = Vec::new();
    for r in 0..rows {
        let y = r as f32 / rows as f32;
        let mut lines = [const { Vec::<u8>::new() }; 4];
        for c in 0..cols {
            let cell = if y < WATER {
                mount(c, r, cols, rows).or_else(|| (look.stars() && hash(c * 3 + 1, r * 13 + 5) > 0.993).then_some((b'*', 3)))
            } else {
                let mirrored = ((2. * WATER - y) * rows as f32).round() as i32;
                let ripple = (c as f32 * 0.3 + r as f32 * 1.1).sin();
                match mount(c, mirrored, cols, rows) {
                    Some((_, tone)) if hash(c, r) > 0.12 + (y - WATER) * 2.2 => Some((
                        if ripple > 0. { b'~' } else { b'-' },
                        if tone == 3 {
                            4
                        } else if y - WATER < 0.1 {
                            2
                        } else {
                            1
                        },
                    )),
                    _ if ripple > 0.85 && hash(c, r + 5) > 0.55 => Some((b'~', 1)),
                    _ => None,
                }
            };
            for (tone, line) in lines.iter_mut().enumerate() {
                line.push(cell.filter(|(_, t)| *t == tone + 1).map_or(b' ', |(ch, _)| ch));
            }
        }
        for (tone, line) in lines.into_iter().enumerate() {
            if line.iter().any(|ch| *ch != b' ') {
                let text = String::from_utf8(line).unwrap_or_default().trim_end().to_owned();
                prims.push(Prim::Text { origin: (0., r as f32 * cw * ROW), text, size: cw * 1.65, color: palette[tone] << 8 | 0xcc });
            }
        }
    }
    prims
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_look_draws_its_lake_in_its_own_colours() {
        for look in Look::ALL {
            let prims = preview(look, 280., 176., 70);
            assert!(!prims.is_empty());
            let lake = look.colours().lake;
            assert!(prims.iter().all(|p| matches!(p, Prim::Text { color, .. } if lake.contains(&(color >> 8)))));
        }
        let stars = |look: Look| {
            let star = look.colours().lake[2] << 8 | 0xcc;
            preview(look, 280., 176., 70).iter().any(|p| matches!(p, Prim::Text { text, color, .. } if *color == star && text.contains('*')))
        };
        assert!(stars(Look::Night) && !stars(Look::Daylight));
    }
}
