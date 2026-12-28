// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The first-launch glide, the same on every client: the view glides low over a lake towards an
//! ASCII mountain range, tilts up and stops; a line of light traces the middle peak, which is the
//! Tarn mark, flies up and shrinks onto the app icon, and the name follows. A shell paints
//! `frame`'s prims for the progress `t` from 0 to 1, then the icon and the two labels at the places
//! `icon`, `name` and `tagline` give.

use std::sync::LazyLock;
use std::time::Duration;

use crate::backdrop::{CELL, Paint, Prim, Rect};
use crate::fog::{RAMP, fbm, hash};

pub const DURATION: Duration = Duration::from_millis(10_800);
pub const NAME: &str = "Tarn";
pub const TAGLINE: &str = "The calm, private browser.";
/// The size of the name and the tagline at a scale of 1, in points.
pub const NAME_SIZE: f32 = 72.;
pub const TAGLINE_SIZE: f32 = 17.;

/// The scene is laid out on a stage of this size and scaled to the window by `fit`.
pub(super) const W: f32 = 1120.;
pub(super) const H: f32 = 700.;
pub(super) const COLS: i32 = 176;
pub(super) const CW: f32 = W / COLS as f32;
pub(super) const RH: f32 = CW * 1.83;
pub(super) const ROWS: i32 = 61;
/// Where the lake meets the mountains at rest.
const LAKE: f32 = 560.;
/// The mark's 100 × 100 box over the middle peak at rest, and over the icon at the end.
pub(super) const REST: (f32, f32, f32) = (336., 200.4, 448.);
pub(super) const ICON: (f32, f32, f32) = (480., 197.5, 160.);
pub(super) const NAME_TOP: f32 = 391.5;
pub(super) const TAGLINE_TOP: f32 = 477.5;
/// The mark inside its box as the brand mark places it, `scale(1.25) translate(-10 -9) translate(50 49)
/// scale(.98) translate(-50 -47)`, written as `u = k·x + dx`, `v = k·y + dy`: (k, dx, dy).
const INSET: (f32, f32, f32) = (1.225, -11.25, -7.575);

/// The table of the range at rest reaches this far left and right, in stage widths, so the far
/// view still has mountains on both sides.
pub(super) const TABLE_LEFT: i32 = -3 * COLS;
pub(super) const TABLE_COLS: i32 = 7 * COLS;
pub(super) const TABLE_ROWS: i32 = 49;

/// Seconds: the glide, the tilt, the outline, its flight to the icon, the labels and the fade.
const GLIDE: f32 = 4.8;
const FAR: f32 = 0.3;
const TILT: (f32, f32) = (3.4, 5.4);
const HORIZON: (f32, f32) = (230., LAKE);
const TRACE: f32 = 5.6;
const FLY: f32 = 7.4;
const FLIGHT: f32 = 1.15;
const SETTLE: f32 = 8.25;
const TAGLINE_AT: f32 = 8.85;
const FADE: (f32, f32) = (10.2, 10.8);

/// The glide's colours: `0xRRGGBBAA` where a field has an alpha, `0xRRGGBB` otherwise.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    /// The sky from top to bottom (RRGGBBAA); a shell fills its overlay with the lower one until
    /// the first frame is painted.
    pub sky: [u32; 2],
    /// The three lights behind the range (RRGGBBAA).
    pub(super) glows: [u32; 3],
    pub(super) tones: [u32; 4],
    lit: u32,
    pub(super) line: u32,
    /// The shade behind the name and its strongest opacity.
    pub(super) hush: (u32, f32),
    pub name: u32,
    pub tagline: u32,
    pub hint: u32,
    pub(super) stars: bool,
}

/// The glide on a dark system.
pub const NIGHT: Palette = Palette {
    sky: [0x0b1a2eff, 0x050b16ff],
    glows: [0x2f7fd659, 0x5aa8f029, 0x0e3a6e73],
    tones: [0x2a5478, 0x4f8bb8, 0xe3f3fd, 0x8ed1f7],
    lit: 0xd6ecff,
    line: 0xd6ecff,
    hush: (0x050b16, 0.72),
    name: 0xf3f7fcff,
    tagline: 0xe1ecfa9e,
    hint: 0xe1ecfaff,
    stars: true,
};

/// The glide on a light system.
pub const DAY: Palette = Palette {
    sky: [0xf4f6f9ff, 0xe6ecf3ff],
    glows: [0x9cc4ee49, 0xc9ddf321, 0xb9d3ef5e],
    tones: [0xb7c8d9, 0x7e9fc0, 0x1f4a78, 0x3f7fc0],
    lit: 0x2f7fd6,
    line: 0x2f7fd6,
    hush: (0xf6f8fb, 0.85),
    name: 0x14233aff,
    tagline: 0x14233a99,
    hint: 0x14233aff,
    stars: false,
};

impl Palette {
    pub fn of(light: bool) -> Palette {
        if light { DAY } else { NIGHT }
    }
}

const SHAPE_RIGHT: [[(f32, f32); 4]; 5] = [
    [(50., 21.), (53.4, 21.), (55.6, 23.2), (57.6, 26.4)],
    [(57.6, 26.4), (57.6, 26.4), (79., 63.2), (79., 63.2)],
    [(79., 63.2), (81.4, 67.), (78.5, 71.8), (74., 71.8)],
    [(74., 71.8), (68., 71.8), (68., 67.6), (62., 67.6)],
    [(62., 67.6), (56., 67.6), (56., 71.8), (50., 71.8)],
];
const WAVE_RIGHT: [[(f32, f32); 4]; 4] = [
    [(50., 61.8), (56., 61.8), (56., 57.6), (62., 57.6)],
    [(62., 57.6), (68., 57.6), (68., 61.8), (74., 61.8)],
    [(74., 61.8), (80., 61.8), (80., 57.6), (86., 57.6)],
    [(86., 57.6), (92., 57.6), (92., 61.8), (98., 61.8)],
];

fn clamp(v: f32) -> f32 {
    v.clamp(0., 1.)
}

pub(super) fn phase(s: f32, from: f32, len: f32) -> f32 {
    clamp((s - from) / len)
}

pub(super) fn ease_in_out(p: f32) -> f32 {
    if p < 0.5 { 4. * p * p * p } else { 1. - (-2. * p + 2.).powi(3) / 2. }
}

/// CSS `cubic-bezier(x1, y1, x2, y2)` at `p`.
pub(super) fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, p: f32) -> f32 {
    let at = |a: f32, b: f32, u: f32| 3. * a * u * (1. - u).powi(2) + 3. * b * u * u * (1. - u) + u.powi(3);
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..24 {
        let mid = (lo + hi) / 2.;
        if at(x1, x2, mid) < p { lo = mid } else { hi = mid }
    }
    at(y1, y2, (lo + hi) / 2.)
}

fn mirror(segments: &[[(f32, f32); 4]]) -> Vec<[(f32, f32); 4]> {
    segments.iter().map(|s| s.map(|(x, y)| (100. - x, y))).collect()
}

fn flatten(segments: &[[(f32, f32); 4]]) -> Vec<(f32, f32)> {
    let mut points = vec![segments[0][0]];
    for &[a, b, c, d] in segments {
        for i in 1..=16 {
            let u = i as f32 / 16.;
            let v = 1. - u;
            let k = [v * v * v, 3. * u * v * v, 3. * u * u * v, u * u * u];
            points.push((k[0] * a.0 + k[1] * b.0 + k[2] * c.0 + k[3] * d.0, k[0] * a.1 + k[1] * b.1 + k[2] * c.1 + k[3] * d.1));
        }
    }
    points
}

/// The mark's outline and its wave, in the mark's own units (0 to 100).
pub(super) struct Mark {
    /// The closed outline, clockwise from the summit.
    shape: Vec<(f32, f32)>,
    /// Each side from the summit down to the middle of the bottom.
    pub(super) sides: [Vec<(f32, f32)>; 2],
    /// The wave from the middle outwards, cut where it leaves the shape.
    pub(super) waves: [Vec<(f32, f32)>; 2],
    /// The whole wave from left to right, for the water's edge.
    wave: Vec<(f32, f32)>,
}

impl Mark {
    fn new() -> Mark {
        let right = flatten(&SHAPE_RIGHT);
        let left = flatten(&mirror(&SHAPE_RIGHT));
        let mut shape = right.clone();
        shape.extend(left.iter().rev().skip(1));
        let mut wave: Vec<(f32, f32)> = flatten(&mirror(&WAVE_RIGHT)).into_iter().rev().collect();
        wave.extend(flatten(&WAVE_RIGHT).into_iter().skip(1));
        let mut mark = Mark { shape, sides: [left, right], waves: [Vec::new(), Vec::new()], wave };
        mark.waves = [flatten(&mirror(&WAVE_RIGHT)), flatten(&WAVE_RIGHT)].map(|w| mark.clip(&w));
        mark
    }

    fn inside(&self, (x, y): (f32, f32)) -> bool {
        let mut inside = false;
        for (a, b) in self.shape.iter().zip(self.shape.iter().cycle().skip(1)) {
            if (a.1 > y) != (b.1 > y) && x < a.0 + (y - a.1) / (b.1 - a.1) * (b.0 - a.0) {
                inside = !inside;
            }
        }
        inside
    }

    fn distance(&self, (x, y): (f32, f32)) -> f32 {
        self.shape
            .iter()
            .zip(self.shape.iter().cycle().skip(1))
            .map(|(a, b)| {
                let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                let u = clamp(((x - a.0) * dx + (y - a.1) * dy) / (dx * dx + dy * dy).max(1e-6));
                ((x - a.0 - u * dx).powi(2) + (y - a.1 - u * dy).powi(2)).sqrt()
            })
            .fold(f32::MAX, f32::min)
    }

    fn below_wave(&self, (x, y): (f32, f32)) -> bool {
        let at = self.wave.windows(2).find(|w| w[0].0 <= x && x <= w[1].0).map(|w| {
            let u = (x - w[0].0) / (w[1].0 - w[0].0).max(1e-6);
            w[0].1 + u * (w[1].1 - w[0].1)
        });
        at.is_some_and(|wy| y > wy)
    }

    fn clip(&self, line: &[(f32, f32)]) -> Vec<(f32, f32)> {
        let mut kept = vec![line[0]];
        for w in line.windows(2) {
            if self.inside(w[1]) {
                kept.push(w[1]);
                continue;
            }
            let (mut lo, mut hi) = (0., 1.);
            for _ in 0..20 {
                let mid = (lo + hi) / 2.;
                let p = (w[0].0 + mid * (w[1].0 - w[0].0), w[0].1 + mid * (w[1].1 - w[0].1));
                if self.inside(p) { lo = mid } else { hi = mid }
            }
            kept.push((w[0].0 + lo * (w[1].0 - w[0].0), w[0].1 + lo * (w[1].1 - w[0].1)));
            break;
        }
        kept
    }
}

/// A cell of the range at rest: its character, its tone (index into `TONES`) and whether it belongs
/// to the middle peak, which lights up and fades as the outline takes over.
#[derive(Clone, Copy)]
pub(super) struct Cell {
    pub(super) ch: u8,
    pub(super) tone: u8,
    pub(super) peak: bool,
}

pub(super) struct Scene {
    pub(super) mark: Mark,
    table: Vec<Option<Cell>>,
}

pub(super) static SCENE: LazyLock<Scene> = LazyLock::new(Scene::new);

/// Builds the scene ahead of time, off the thread that draws it.
pub fn warm() {
    LazyLock::force(&SCENE);
}

/// The mark's units at stage point (x, y) when its box is at rest.
pub(super) fn to_mark((x, y): (f32, f32)) -> (f32, f32) {
    let (u, v) = ((x - REST.0) / REST.2 * 100., (y - REST.1) / REST.2 * 100.);
    ((u - INSET.1) / INSET.0, (v - INSET.2) / INSET.0)
}

/// The stage point of the mark's units (x, y) when its box is at `at`.
pub(super) fn from_mark(at: (f32, f32, f32), (x, y): (f32, f32)) -> (f32, f32) {
    let (u, v) = (INSET.0 * x + INSET.1, INSET.0 * y + INSET.2);
    (at.0 + u / 100. * at.2, at.1 + v / 100. * at.2)
}

const PEAKS: [(f32, f32, f32); 18] = [
    (0.9, 0.4, 1.9),
    (0.71, 0.53, 1.6),
    (0.1, 0.44, 1.8),
    (0.29, 0.55, 1.6),
    (-0.28, 0.5, 1.7),
    (-0.62, 0.43, 1.9),
    (-1.05, 0.52, 1.6),
    (-1.45, 0.46, 1.8),
    (-1.85, 0.51, 1.6),
    (-2.3, 0.44, 1.9),
    (-2.75, 0.5, 1.7),
    (1.3, 0.47, 1.8),
    (1.66, 0.52, 1.6),
    (2.05, 0.45, 1.9),
    (2.45, 0.5, 1.7),
    (2.85, 0.44, 1.8),
    (3.3, 0.52, 1.6),
    (3.75, 0.46, 1.9),
];

/// The side ranges: snow on the ridges, shaded flanks below.
fn mount(c: i32, r: i32, jitter: f32) -> Option<Cell> {
    let (x, y) = (c as f32 / COLS as f32, r as f32 / ROWS as f32);
    let (ridge, left) =
        PEAKS.iter().map(|&(px, top, slope)| (top + (x - px).abs() * slope + jitter, x < px)).fold((9., false), |a, b| if b.0 < a.0 { b } else { a });
    if y < ridge {
        return None;
    }
    let depth = (y - ridge) * ROWS as f32;
    if depth < (3.2 - (y - 0.14) * 14.).max(1.2) - fbm(c as f32 * 0.3, r as f32 * 0.5 + 2.) * 1.4 {
        let ch = if hash(c, r) > 0.5 {
            b'^'
        } else if left {
            b'/'
        } else {
            b')'
        };
        return Some(Cell { ch, tone: 2, peak: false });
    }
    let v = 0.2 + fbm(c as f32 * 0.12 + 2., r as f32 * 0.22) * 0.7;
    Some(Cell { ch: RAMP[((v * 9.) as usize).clamp(1, 10)], tone: if left { 3 } else { 1 }, peak: false })
}

impl Scene {
    fn new() -> Scene {
        let mark = Mark::new();
        let jitter: Vec<f32> = (0..TABLE_COLS).map(|i| (fbm((TABLE_LEFT + i) as f32 / COLS as f32 * 38. + 2., 2.) - 0.5) * 0.05).collect();
        let mut table = Vec::with_capacity((TABLE_COLS * TABLE_ROWS) as usize);
        for r in 0..TABLE_ROWS {
            for (i, jitter) in jitter.iter().enumerate() {
                let c = TABLE_LEFT + i as i32;
                let m = to_mark((c as f32 * CW + CW / 2., r as f32 * RH + RH / 2.));
                let cell = if mark.inside(m) {
                    Some(if mark.below_wave(m) {
                        Cell { ch: if (c as f32 * 0.5 + r as f32 * 1.3).sin() > 0. { b'~' } else { b'-' }, tone: 3, peak: true }
                    } else if mark.distance(m) <= 1.3 {
                        Cell {
                            ch: if m.1 < 27. {
                                b'^'
                            } else if m.0 < 50. {
                                b'/'
                            } else {
                                b'\\'
                            },
                            tone: 2,
                            peak: true,
                        }
                    } else {
                        let f = fbm(c as f32 * 0.14 + 5., r as f32 * 0.24);
                        Cell { ch: RAMP[(((0.25 + f * 0.75) * 9.) as usize).clamp(1, 10)], tone: if m.0 < 50. { 3 } else { 1 }, peak: true }
                    })
                } else if mark.distance(m) > 1.7 {
                    mount(c, r, *jitter)
                } else {
                    None
                };
                table.push(cell);
            }
        }
        Scene { mark, table }
    }

    pub(super) fn at(&self, x: f32, y: f32) -> Option<Cell> {
        let (c, r) = ((x / CW).floor() as i32 - TABLE_LEFT, (y / RH).floor() as i32);
        if !(0..TABLE_COLS).contains(&c) || !(0..TABLE_ROWS).contains(&r) {
            return None;
        }
        self.table[(r * TABLE_COLS + c) as usize]
    }
}

/// How the stage maps onto a `w` × `h` window: its scale and the window point of its top-left.
/// The whole stage shows, and the scene runs on past its edges; a tall window crops the sides
/// rather than shrink the scene below 62% of its height.
pub(super) fn fit(w: f32, h: f32) -> (f32, f32, f32) {
    let k = (w / W).min(h / H).max(0.62 * h / H);
    (k, (w - W * k) / 2., (h - H * k) / 2.)
}

fn seconds(t: f32) -> f32 {
    clamp(t) * DURATION.as_secs_f32()
}

/// The camera at `s` seconds: how far it has come (the range's scale) and where the horizon sits.
fn camera(s: f32) -> (f32, f32) {
    let q = ease_in_out(phase(s, 0., GLIDE));
    let scale = 1. / (1. / FAR - q * (1. / FAR - 1.));
    let tilt = ease_in_out(phase(s, TILT.0, TILT.1 - TILT.0));
    (scale, HORIZON.0 + (HORIZON.1 - HORIZON.0) * tilt)
}

pub(super) fn with_alpha(rgb: u32, a: f32) -> u32 {
    rgb << 8 | (clamp(a) * 255.).round() as u32
}

/// The mark's box on the stage: at rest over the peak, then flying to the icon.
fn mark_box(s: f32) -> (f32, f32, f32) {
    let f = bezier(0.7, 0., 0.18, 1., phase(s, FLY, FLIGHT));
    let mix = |a: f32, b: f32| a + (b - a) * f;
    (mix(REST.0, ICON.0), mix(REST.1, ICON.1), mix(REST.2, ICON.2))
}

fn ascii(palette: &Palette, s: f32, w: f32, h: f32, prims: &mut Vec<Prim>) {
    let scene = &*SCENE;
    let (k, ox, oy) = fit(w, h);
    if k < 0.05 {
        return;
    }
    let (scale, horizon) = camera(s);
    let travel = ease_in_out(phase(s, 0., GLIDE)) * 120. + (s - GLIDE).max(0.) / 0.9;
    let star_shift = ((horizon - LAKE) / RH).round() as i32;
    let shown = ease_in_out(phase(s, 0., 1.4)) * (1. - 0.76 * ease_in_out(phase(s, FLY, 1.4)));
    let peak = 1. - phase(s, FLY, 0.6);
    let lit = phase(s, 6.5, 0.6) * peak;
    let (c0, c1) = ((-ox / k / CW).floor() as i32, ((w - ox) / k / CW).ceil() as i32);
    let (r0, r1) = ((-oy / k / RH).floor() as i32, ((h - oy) / k / RH).ceil() as i32);
    let n = (c1 - c0).max(0) as usize;
    let tones = palette.tones;
    let colors: [u32; 9] = [
        with_alpha(tones[0], shown),
        with_alpha(tones[1], shown),
        with_alpha(tones[2], shown),
        with_alpha(tones[3], shown),
        with_alpha(tones[0], shown * peak),
        with_alpha(tones[1], shown * peak),
        with_alpha(tones[2], shown * peak),
        with_alpha(tones[3], shown * peak),
        with_alpha(palette.lit, shown * lit * 0.55),
    ];
    let size = CW * k / CELL.0;
    for r in r0..r1 {
        let mut rows = vec![vec![b' '; n]; 9];
        let sy = r as f32 * RH + RH / 2.;
        for c in c0..c1 {
            let ix = (c - c0) as usize;
            let sx = c as f32 * CW + CW / 2.;
            let mut put = |group: usize, ch: u8| rows[group][ix] = ch;
            let back = |x: f32, y: f32| scene.at(W / 2. + (x - W / 2.) / scale, LAKE + y / scale);
            if sy < horizon {
                match back(sx, sy - horizon) {
                    Some(cell) if cell.peak => {
                        put(4 + cell.tone as usize, cell.ch);
                        put(8, cell.ch);
                    }
                    Some(cell) => put(cell.tone as usize, cell.ch),
                    None if palette.stars && hash(c * 3 + 1, (r - star_shift) * 13 + 5) > 0.9965 => put(2, b'*'),
                    None => {}
                }
                continue;
            }
            let d = sy - horizon;
            let rip = if (c as f32 * 0.3 + r as f32 * 1.1 - travel * 0.6).sin() > 0. { b'~' } else { b'-' };
            match back(sx, -d) {
                Some(cell) if hash(c, r) > 0.1 + d / H * 2.4 => {
                    if cell.peak {
                        put(5, rip);
                    } else {
                        put(
                            if cell.tone == 2 {
                                3
                            } else if d < 70. {
                                1
                            } else {
                                0
                            },
                            rip,
                        );
                    }
                    continue;
                }
                _ => {}
            }
            if (sx - W / 2.).abs() < 16. + d * 0.22 && hash(c, r + 3) > 0.78 {
                put(if hash(c, r + 7) > 0.6 { 2 } else { 3 }, b'-');
            } else if hash(c, r + 5) > 0.5 {
                let u = 9000. / (d + 40.);
                let wave = (u * 6. + (c as f32 * 0.21 + u).sin() * 0.8 + travel).sin();
                let near = d > 260.;
                if wave > if near { 0.8 } else { 0.7 } {
                    put(if near { 3 } else { 1 }, if wave > 0.9 { b'~' } else { b'-' });
                }
            }
        }
        let origin = (ox + c0 as f32 * CW * k, oy + r as f32 * RH * k);
        for (row, &color) in rows.into_iter().zip(&colors) {
            if color & 0xff != 0 && row.iter().any(|b| *b != b' ') {
                prims.push(Prim::Text { origin, text: String::from_utf8(row).unwrap_or_default(), size, color });
            }
        }
    }
}

/// The pieces of `line` up to the share `part` of its length.
pub(super) fn drawn_part(line: &[(f32, f32)], part: f32) -> Vec<[(f32, f32); 2]> {
    let segments: Vec<f32> = line.windows(2).map(|p| ((p[1].0 - p[0].0).powi(2) + (p[1].1 - p[0].1).powi(2)).sqrt()).collect();
    let mut left = segments.iter().sum::<f32>() * part;
    let mut pieces = Vec::new();
    for (p, len) in line.windows(2).zip(&segments) {
        if left <= 0. {
            break;
        }
        let u = (left / len).min(1.);
        pieces.push([p[0], (p[0].0 + u * (p[1].0 - p[0].0), p[0].1 + u * (p[1].1 - p[0].1))]);
        left -= len;
    }
    pieces
}

fn outline(colour: u32, s: f32, w: f32, h: f32, prims: &mut Vec<Prim>) {
    let opacity = 1. - phase(s, SETTLE, 0.9);
    if s < TRACE || opacity <= 0. {
        return;
    }
    let mark = &SCENE.mark;
    let (k, ox, oy) = fit(w, h);
    let (bx, by, side) = mark_box(s);
    let place = |p: (f32, f32)| {
        let (x, y) = from_mark((bx, by, side), p);
        (ox + x * k, oy + y * k)
    };
    let core = 0.32 * INSET.0 * side / 100. * k;
    let drawn = bezier(0.55, 0., 0.35, 1., phase(s, TRACE, 1.3));
    let wave = bezier(0.3, 0., 0.3, 1., phase(s, TRACE + 1., 0.8));
    let lines: Vec<(&Vec<(f32, f32)>, f32)> = mark.sides.iter().map(|l| (l, drawn)).chain(mark.waves.iter().map(|l| (l, wave))).collect();
    for (width, alpha) in [(core * 7., 0.08), (core * 3.5, 0.18), (core, 1.)] {
        for (line, part) in &lines {
            for [from, to] in drawn_part(line, *part) {
                prims.push(Prim::Line { from: place(from), to: place(to), width, color: with_alpha(colour, alpha * opacity) });
            }
        }
    }
}

/// What a shell paints for the progress `t` in a `w` × `h` window, back to front: the sky, the
/// range and the lake, the shade behind the name, and the outline of the mark.
pub fn frame_in(palette: &Palette, w: f32, h: f32, t: f32) -> Vec<Prim> {
    let s = seconds(t);
    let (k, ox, oy) = fit(w, h);
    let stage = |x: f32, y: f32| (ox + x * k, oy + y * k);
    let sky = palette.sky;
    let mut prims = vec![Prim::Rect { rect: Rect::new(0., 0., w, h), radius: 0., paint: Paint::Linear { angle: 180., from: sky[0], to: sky[1] } }];
    for ((x, y, radius), color) in [(190., 50., 400.), (900., 310., 330.), (650., 760., 420.)].into_iter().zip(palette.glows) {
        prims.push(Prim::Circle { center: stage(x, y), radius: radius * k, paint: Paint::Radial { inner: color, outer: color & 0xffffff00 } });
    }
    ascii(palette, s, w, h, &mut prims);
    let hush = ease_in_out(phase(s, FLY, 1.4));
    if hush > 0. {
        let (x, y) = stage(180., 58.);
        prims.push(Prim::Rect {
            rect: Rect::new(x, y, 760. * k, 640. * k),
            radius: 0.,
            paint: Paint::Radial { inner: with_alpha(palette.hush.0, palette.hush.1 * hush), outer: palette.hush.0 << 8 },
        });
    }
    outline(palette.line, s, w, h, &mut prims);
    prims
}

/// The app icon's square in the window and its opacity: it fades in where the outline lands.
pub fn icon(w: f32, h: f32, t: f32) -> (Rect, f32) {
    let (k, ox, oy) = fit(w, h);
    (Rect::new(ox + ICON.0 * k, oy + ICON.1 * k, ICON.2 * k, ICON.2 * k), phase(seconds(t), SETTLE, 0.9))
}

/// A line of text centred on `centre_x`, its top at `top`, `size` points high.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Label {
    pub centre_x: f32,
    pub top: f32,
    pub size: f32,
    pub opacity: f32,
}

fn label(w: f32, h: f32, t: f32, top: f32, size: f32, from: f32, rise: f32) -> Label {
    let (k, _, oy) = fit(w, h);
    let p = phase(seconds(t), from, 1.1);
    let settled = 1. - (1. - p).powi(4);
    Label { centre_x: w / 2., top: oy + (top + rise * (1. - settled)) * k, size: size * k, opacity: phase(seconds(t), from, 0.9) }
}

pub fn name(w: f32, h: f32, t: f32) -> Label {
    label(w, h, t, NAME_TOP, NAME_SIZE, SETTLE, 22.)
}

pub fn tagline(w: f32, h: f32, t: f32) -> Label {
    label(w, h, t, TAGLINE_TOP, TAGLINE_SIZE, TAGLINE_AT, 10.)
}

/// How strongly the skip hint shows: after the first second, gone before the mark settles.
pub fn hint(t: f32) -> f32 {
    let s = seconds(t);
    0.6 * phase(s, 1., 0.8) * (1. - phase(s, FLY, 0.6))
}

/// The whole intro's opacity over setup: it fades out at the end.
pub fn veil(t: f32) -> f32 {
    let s = seconds(t);
    1. - ease_in_out(phase(s, FADE.0, FADE.1 - FADE.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOWS: [(f32, f32); 4] = [(1120., 700.), (1440., 900.), (2560., 1000.), (390., 844.)];

    fn at(s: f32) -> f32 {
        s / DURATION.as_secs_f32()
    }

    #[test]
    fn the_mark_is_the_brand_mark() {
        let svg = include_str!("../../../ui/brand/mark.svg");
        let path = "M50 21C53.4 21 55.6 23.2 57.6 26.4L79 63.2C81.4 67 78.5 71.8 74 71.8C68 71.8 68 67.6 62 67.6S56 71.8 50 71.8S44 67.6 38 67.6S32 71.8 26 71.8C21.5 71.8 18.6 67 21 63.2L42.4 26.4C44.4 23.2 46.6 21 50 21Z";
        assert!(svg.contains(path), "the outline follows the mark's shape");
        assert!(svg.contains("scale(1.25) translate(-10 -9) translate(50 49) scale(.98) translate(-50 -47)"), "and sits in its box as the mark does");
        let (k, dx, dy) = INSET;
        assert!(((k * 50. + dx) - 50.).abs() < 1e-3 && ((k * 47. + dy) - 50.).abs() < 1e-3, "the mark's centre lands where the transform puts it");
        let mark = Mark::new();
        assert!(mark.inside((50., 40.)) && !mark.inside((20., 30.)) && !mark.inside((50., 75.)));
        assert_eq!(mark.sides[0].last(), mark.sides[1].last(), "both sides meet at the bottom");
        for side in &mark.waves {
            assert!(side.iter().all(|p| mark.distance(*p) < 0.05 || mark.inside(*p)), "the wave stays inside the shape");
            assert!(side.last().is_some_and(|p| mark.distance(*p) < 0.05), "and runs to its edge");
        }
    }

    #[test]
    fn the_camera_glides_in_tilts_up_and_stops_before_the_outline() {
        let poses: Vec<(f32, f32)> = (0..=200).map(|i| camera(i as f32 * 0.05)).collect();
        assert!(poses.windows(2).all(|p| p[1].0 >= p[0].0 && p[1].1 >= p[0].1), "it only comes closer and only tilts up");
        assert!((poses[0].0 - FAR).abs() < 1e-4 && poses[0].1 == HORIZON.0);
        assert_eq!(camera(TRACE), (1., LAKE), "at rest by the time the outline starts");
        assert!(camera(TILT.0 - 0.1).1 == HORIZON.0 && camera(TILT.1 - 0.5).1 > HORIZON.0 + 100.);
    }

    #[test]
    fn at_rest_the_range_is_the_table_and_the_peak_is_under_the_outline() {
        let scene = &*SCENE;
        let summit = REST.1 + (INSET.0 * 21. + INSET.2) / 100. * REST.2;
        assert!(scene.at(W / 2., summit + 2. * RH).is_some_and(|c| c.peak), "the peak's top is under the outline's summit");
        assert!(scene.at(W / 2., summit - 2. * RH).is_none_or(|c| !c.peak));
        let water = REST.1 + (INSET.0 * 66. + INSET.2) / 100. * REST.2;
        assert!(scene.at(W / 2., water).is_some_and(|c| c.peak && (c.ch == b'~' || c.ch == b'-')), "the mark's water is water");
        assert!(scene.at(W * 0.1, LAKE - RH).is_some(), "side ranges reach the lake");
    }

    #[test]
    fn the_outline_draws_from_the_summit_then_flies_onto_the_icon() {
        let lines = |s: f32| frame_in(&NIGHT, 1440., 900., at(s)).into_iter().filter(|p| matches!(p, Prim::Line { .. })).count();
        assert_eq!(lines(TRACE - 0.1), 0);
        assert!(lines(TRACE + 0.5) > 0 && lines(TRACE + 0.5) < lines(FLY));
        assert_eq!(mark_box(FLY), REST);
        assert_eq!(mark_box(FLY + FLIGHT), ICON);
        assert_eq!(lines(SETTLE + 1.), 0, "gone once the icon has faded in");
        let (rect, opacity) = icon(1440., 900., at(SETTLE + 1.));
        let (k, ox, oy) = fit(1440., 900.);
        assert_eq!(opacity, 1.);
        assert_eq!(rect, Rect::new(ox + ICON.0 * k, oy + ICON.1 * k, ICON.2 * k, ICON.2 * k));
        assert_eq!(icon(1440., 900., at(FLY)).1, 0.);
    }

    #[test]
    fn opens_on_the_lake_and_ends_on_setup() {
        assert_eq!(veil(0.), 1.);
        assert_eq!(veil(1.), 0.);
        assert_eq!(name(1440., 900., 0.).opacity, 0.);
        assert_eq!(name(1440., 900., at(TAGLINE_AT + 1.)).opacity, 1.);
        assert!(tagline(1440., 900., at(SETTLE + 0.3)).opacity == 0. && tagline(1440., 900., at(FADE.0)).opacity == 1.);
        assert!(hint(at(2.)) > 0.5 && hint(at(SETTLE)) == 0.);
    }

    #[test]
    fn every_window_is_filled_and_nothing_leaves_it() {
        for (w, h) in WINDOWS {
            for s in [0.5, 2., 4., 6., 8., 10.] {
                let prims = frame_in(&NIGHT, w, h, at(s));
                assert!(prims.len() < 4000, "{w}×{h} at {s}s: {} prims", prims.len());
                let texts: Vec<_> = prims.iter().filter_map(|p| if let Prim::Text { origin, .. } = p { Some(origin.1) } else { None }).collect();
                assert!(!texts.is_empty() && texts.iter().all(|y| *y > -20. && *y < h + 20.), "{w}×{h} at {s}s");
            }
            let (rect, _) = icon(w, h, 1.);
            assert!(rect.x >= 0. && rect.x + rect.w <= w && rect.y >= 0. && rect.y + rect.h <= h, "the icon fits {w}×{h}");
        }
    }

    #[test]
    fn a_light_system_glides_by_day_without_stars() {
        assert_eq!(Palette::of(false), NIGHT);
        let stars = |palette: &Palette| {
            (0..=10).any(|s| {
                frame_in(palette, 1440., 900., at(s as f32))
                    .iter()
                    .any(|p| matches!(p, Prim::Text { text, color, .. } if color >> 8 == palette.tones[2] && text.contains('*')))
            })
        };
        assert!(stars(&NIGHT) && !stars(&DAY));
        let day = frame_in(&DAY, 1440., 900., at(9.));
        assert!(matches!(day[0], Prim::Rect { paint: Paint::Linear { from: 0xf4f6f9ff, to: 0xe6ecf3ff, .. }, .. }));
        let tones: Vec<u32> = DAY.tones.iter().chain([&DAY.lit]).copied().collect();
        assert!(day.iter().all(|p| match p {
            Prim::Text { color, .. } => tones.contains(&(color >> 8)),
            Prim::Line { color, .. } => color >> 8 == 0x2f7fd6,
            _ => true,
        }));
    }

    #[test]
    fn an_empty_window_draws_nothing() {
        for (w, h) in [(800., 0.), (800., 1.), (0., 600.), (0., 0.)] {
            assert!(frame_in(&NIGHT, w, h, at(4.)).iter().all(|p| !matches!(p, Prim::Text { .. })), "{w}×{h}");
        }
    }

    #[test]
    fn easing_runs_from_start_to_end() {
        assert!(bezier(0.7, 0., 0.18, 1., 0.).abs() < 1e-3 && (bezier(0.7, 0., 0.18, 1., 1.) - 1.).abs() < 1e-3);
        assert!(bezier(0.7, 0., 0.18, 1., 0.3) < 0.3, "the flight starts slowly");
    }
}
