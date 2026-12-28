// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The first launch as the desktop shell plays it: the glide's lake and range (`glide`) with a far
//! range, twinkling stars, a dawn behind the peak and mist on the shore. Two lights draw the mark,
//! a wave of light runs out over the range and the water, and the peak's own glyphs fly into the
//! icon. The icon and the words end where `glide` has them, and the water moves on after the end, so
//! a shell keeps drawing the same picture behind what comes next.

use std::sync::LazyLock;
use std::time::Duration;

use super::glide::{
    COLS, CW, H, ICON, Label, NAME_SIZE, NAME_TOP, Palette, REST, RH, ROWS, SCENE, TABLE_COLS, TABLE_LEFT, TABLE_ROWS, TAGLINE_SIZE, TAGLINE_TOP, W, bezier,
    drawn_part, ease_in_out, fit, from_mark, phase, to_mark, with_alpha,
};
use crate::backdrop::{CELL, Paint, Prim, Rect};
use crate::fog::{fbm, hash};

pub const DURATION: Duration = Duration::from_millis(9_100);
/// The progress from which the icon and the words show.
pub const LANDS: f32 = LAND / 9.1;

const LAKE: f32 = 48. * RH;
const GLIDE: f32 = 4.5;
const TILT: (f32, f32) = (2.9, 1.9);
const HORIZON: f32 = 230.;
const TRACE: f32 = 4.75;
const DRAWS: f32 = 1.3;
const WAVE: f32 = 5.55;
const PULSE: f32 = 6.05;
const FLY: f32 = 6.75;
const LAND: f32 = 7.75;
const TAGLINE_AT: f32 = 8.2;

const STARS: i32 = 90;
const SPARKS: i32 = 34;

/// The light the opening adds to the glide's colours, `0xRRGGBBAA` for the dawn and `0xRRGGBB` else.
struct Light {
    /// Behind the peak, close to it and on the water below.
    dawn: [u32; 3],
    far: u32,
    mist: u32,
    pulse: u32,
    beam: u32,
    glow: u32,
    core: u32,
    /// The peak's glyphs in flight: its snow and its rock.
    fly: [u32; 2],
}

const NIGHT: Light = Light {
    dawn: [0x3f93e057, 0x9fd6ff33, 0x5aa8f029],
    far: 0x3d6f9c,
    mist: 0xa9cdec,
    pulse: 0xe9f6ff,
    beam: 0xdff1ff,
    glow: 0x9fd6ff,
    core: 0xffffff,
    fly: [0xffffff, 0x8ed1f7],
};

const DAY: Light = Light {
    dawn: [0xffffffcc, 0xfff0dc99, 0xffffff80],
    far: 0xa3b8ce,
    mist: 0xffffff,
    pulse: 0x2f7fd6,
    beam: 0x2f7fd6,
    glow: 0x6db2f2,
    core: 0x5aa8f0,
    fly: [0x1f4a78, 0x3f7fc0],
};

const FAR_PEAKS: [(f32, f32, f32); 15] = [
    (0.2, 0.4, 1.1),
    (0.8, 0.37, 1.2),
    (-0.1, 0.38, 1.2),
    (1.1, 0.4, 1.1),
    (-0.5, 0.36, 1.1),
    (1.5, 0.38, 1.2),
    (-0.95, 0.4, 1.2),
    (1.95, 0.37, 1.1),
    (-1.4, 0.38, 1.1),
    (2.4, 0.4, 1.2),
    (-1.9, 0.36, 1.2),
    (2.9, 0.38, 1.1),
    (-2.4, 0.4, 1.1),
    (3.4, 0.37, 1.2),
    (-2.9, 0.38, 1.2),
];

/// A glyph of the peak that flies into the mark: where it starts and ends on the stage, its
/// character, whether it is snow and what sets it apart from the others.
struct Flake {
    from: (f32, f32),
    to: (f32, f32),
    ch: char,
    snow: bool,
    own: f32,
}

struct Depth {
    far: Vec<u8>,
    flakes: Vec<Flake>,
}

static DEPTH: LazyLock<Depth> = LazyLock::new(|| {
    let ridge: Vec<f32> = (0..TABLE_COLS)
        .map(|i| (TABLE_LEFT + i) as f32 / COLS as f32)
        .map(|x| FAR_PEAKS.iter().map(|(px, top, slope)| top + (x - px).abs() * slope).fold(9., f32::min) + (fbm(x * 30. + 9., 7.) - 0.5) * 0.06)
        .collect();
    let (mut far, mut flakes) = (Vec::with_capacity((TABLE_COLS * TABLE_ROWS) as usize), Vec::new());
    for r in 0..TABLE_ROWS {
        for (c, ridge) in (TABLE_LEFT..).zip(&ridge) {
            let depth = r as f32 - ridge * ROWS as f32;
            far.push(match depth {
                d if d < 0. => b' ',
                d if d < 1.2 => b'\'',
                _ if hash(c, r * 3) <= 0.35 => b' ',
                _ if fbm(c as f32 * 0.1, r as f32 * 0.3 + 40.) > 0.5 => b':',
                _ => b'.',
            });
            let (x, y) = (c as f32 * CW, r as f32 * RH);
            let middle = (x + CW / 2., y + RH / 2.);
            if let Some(cell) = SCENE.at(middle.0, middle.1).filter(|cell| cell.peak && cell.ch != b' ' && hash(c * 7, r * 5) > 0.55) {
                flakes.push(Flake { from: (x, y), to: from_mark(ICON, to_mark(middle)), ch: cell.ch.into(), snow: cell.tone == 2, own: hash(c, r * 9) });
            }
        }
    }
    Depth { far, flakes }
});

/// Builds the scene ahead of time, off the thread that draws it.
pub fn warm() {
    LazyLock::force(&DEPTH);
}

impl Depth {
    fn at(&self, x: f32, y: f32) -> Option<u8> {
        let (c, r) = ((x / CW).floor() as i32 - TABLE_LEFT, (y / RH).floor() as i32);
        let there = (0..TABLE_COLS).contains(&c) && (0..TABLE_ROWS).contains(&r);
        there.then(|| self.far[(r * TABLE_COLS + c) as usize]).filter(|ch| *ch != b' ')
    }
}

fn seconds(t: f32) -> f32 {
    t.max(0.) * DURATION.as_secs_f32()
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn settle(p: f32, power: i32) -> f32 {
    1. - (1. - p).powi(power)
}

/// How near a range is that starts at the scale `from`.
fn zoom(s: f32, from: f32) -> f32 {
    1. / (1. / from - ease_in_out(phase(s, 0., GLIDE)) * (1. / from - 1.))
}

fn horizon(s: f32) -> f32 {
    mix(HORIZON, LAKE, ease_in_out(phase(s, TILT.0, TILT.1)))
}

/// How far the scene has stepped back for the words.
fn calm(s: f32) -> f32 {
    ease_in_out(phase(s, FLY, 1.4))
}

fn shown(s: f32) -> f32 {
    ease_in_out(phase(s, 0., 1.4)) * (1. - 0.76 * calm(s))
}

fn dawn(s: f32) -> f32 {
    let p = phase(s, 2.2, 3.);
    p * p * (3. - 2. * p) * (1. - 0.7 * calm(s))
}

/// The mark's box on the stage: over the peak, then flying to the icon.
fn mark_box(s: f32) -> (f32, f32, f32) {
    let f = bezier(0.7, 0., 0.18, 1., phase(s, FLY, 1.05));
    (mix(REST.0, ICON.0, f), mix(REST.1, ICON.1, f), mix(REST.2, ICON.2, f))
}

/// A canvas over the window on which the stage's own points are used.
struct Canvas {
    k: f32,
    ox: f32,
    oy: f32,
    size: (f32, f32),
    prims: Vec<Prim>,
}

impl Canvas {
    fn at(&self, (x, y): (f32, f32)) -> (f32, f32) {
        (self.ox + x * self.k, self.oy + y * self.k)
    }

    fn glow(&mut self, centre: (f32, f32), radius: f32, colour: u32, a: f32) {
        if a <= 0.004 {
            return;
        }
        let center = self.at(centre);
        for (part, share) in [(1., 0.64), (0.6, 0.36)] {
            let paint = Paint::Radial { inner: with_alpha(colour, a * share), outer: colour << 8 };
            self.prims.push(Prim::Circle { center, radius: radius * part * self.k, paint });
        }
    }

    /// A flat glow, wider than it is high, as upright slices that thin out to its ends.
    fn flat_glow(&mut self, centre: (f32, f32), (rx, ry): (f32, f32), colour: u32, a: f32) {
        const SLICES: i32 = 24;
        let (x, y) = self.at(centre);
        let edge = |i: i32| (x + (i as f32 / SLICES as f32 * 2. - 1.) * rx * self.k).round();
        for i in 0..SLICES {
            let u = ((i as f32 + 0.5) / SLICES as f32 * 2. - 1.).abs();
            let tall = ry * self.k * (1. - u * u).sqrt();
            let (inner, outer) = (with_alpha(colour, a * (1. - u).powf(1.2)), colour << 8);
            let half = |y: f32, from: u32, to: u32| Prim::Rect {
                rect: Rect::new(edge(i), y, edge(i + 1) - edge(i), tall),
                radius: 0.,
                paint: Paint::Linear { angle: 180., from, to },
            };
            let halves = [half(y - tall, outer, inner), half(y, inner, outer)];
            self.prims.extend(halves);
        }
    }

    fn glyph(&mut self, at: (f32, f32), ch: char, color: u32) {
        let (origin, size) = (self.at(at), CW * self.k / CELL.0);
        if color & 0xff > 2 && (-size..self.size.1).contains(&origin.1) {
            self.prims.push(Prim::Text { origin, text: ch.into(), size, color });
        }
    }

    fn line(&mut self, pieces: &[[(f32, f32); 2]], place: impl Fn((f32, f32)) -> (f32, f32), width: f32, color: u32) {
        for piece in pieces {
            let [from, to] = piece.map(|p| self.at(place(p)));
            self.prims.push(Prim::Line { from, to, width: width * self.k, color });
        }
    }
}

fn stars(c: &mut Canvas, palette: &Palette, s: f32) {
    if !palette.stars {
        return;
    }
    let (near, far, hz, shows) = (zoom(s, 0.3), zoom(s, 0.42), horizon(s), shown(s));
    let (left, wide) = (-c.ox / c.k, c.size.0 / c.k);
    for i in 0..STARS {
        let (x, a, b) = (left + hash(i, 1) * wide, hash(i, 3), hash(i, 4));
        let y = hz - 30. - hash(i, 2).powf(1.3) * 520.;
        let behind = |scale: f32| (W / 2. + (x + 3. - W / 2.) / scale, LAKE + (y + 6. - hz) / scale);
        let ((nx, ny), (fx, fy)) = (behind(near), behind(far));
        if SCENE.at(nx, ny).is_some() || DEPTH.at(fx, fy).is_some() {
            continue;
        }
        let twinkle = 0.3 + 0.7 * (0.5 + 0.5 * (s * (1.2 + 2. * a) + b * 40.).sin()).powi(2);
        let ch = match a {
            a if a > 0.93 => '*',
            a if a > 0.72 => '+',
            _ => '.',
        };
        c.glyph((x, y), ch, with_alpha(palette.tones[if b > 0.5 { 2 } else { 3 }], shows * twinkle));
    }
    let fall = phase(s, 1.55, 0.75);
    if fall > 0. && fall < 1. {
        let (x, y) = (905. - 250. * fall, 40. + 96. * fall);
        for i in 0..12 {
            let u = i as f32 / 12.;
            let tail = |u: f32| (x + 92. * u, y - 35. * u);
            c.line(&[[tail(u), tail(u + 1. / 12.)]], |p| p, 1.6, with_alpha(palette.tones[2], (1. - u) * (fall * std::f32::consts::PI).sin()));
        }
    }
}

/// Sets a cell's character in one of the row's colours.
type Put<'a> = &'a mut dyn FnMut(usize, u8);

/// The ranges, their reflection and the water, in rows that ride the horizon.
fn water_and_range(c: &mut Canvas, palette: &Palette, light: &Light, s: f32) {
    const GROUPS: usize = 11;
    const FAR: usize = 8;
    const RING: usize = 9;
    const LANDING: usize = 10;
    let (near, far, hz, shows, dawn) = (zoom(s, 0.3), zoom(s, 0.42), horizon(s), shown(s), dawn(s));
    let travel = ease_in_out(phase(s, 0., GLIDE)) * 120. + (s - GLIDE).max(0.) / 0.9;
    let ring = |from: f32, len: f32, (start, reach): (f32, f32), power: f32| {
        let p = phase(s, from, len);
        (start + reach * settle(p, 3), if p > 0. { (1. - p).powf(power) } else { 0. }, p)
    };
    let (r1, a1, p1) = ring(PULSE, 1.15, (60., 860.), 1.3);
    let (r2, a2, _) = ring(LAND, 1.5, (30., 760.), 1.2);
    let stays = shows * (1. - phase(s, FLY, 0.45));
    let tones = palette.tones;
    let mut colors = [0; GROUPS];
    for (i, tone) in tones.into_iter().enumerate() {
        (colors[i], colors[4 + i]) = (with_alpha(tone, shows), with_alpha(tone, stays));
    }
    (colors[FAR], colors[RING], colors[LANDING]) =
        (with_alpha(light.far, shows * 0.62), with_alpha(light.pulse, 0.85 * a1), with_alpha(light.pulse, 0.55 * a2));
    let (k, size) = (c.k, CW * c.k / CELL.0);
    let (c0, c1) = ((-c.ox / k / CW).floor() as i32, ((c.size.0 - c.ox) / k / CW).ceil() as i32);
    let (top, foot) = (-c.oy / k - RH, (c.size.1 - c.oy) / k);
    let mut row = |y: f32, cells: &dyn Fn(i32, f32, Put)| {
        let mut rows = vec![Vec::new(); GROUPS];
        for col in c0..c1 {
            cells(col, col as f32 * CW + CW / 2., &mut |group, ch| {
                let row: &mut Vec<u8> = &mut rows[group];
                row.resize((col - c0) as usize, b' ');
                row.push(ch);
            });
        }
        let origin = c.at((c0 as f32 * CW, y));
        for (row, color) in rows.into_iter().zip(colors) {
            if color & 0xff > 1 && !row.is_empty() {
                c.prims.push(Prim::Text { origin, text: String::from_utf8(row).unwrap_or_default(), size, color });
            }
        }
    };
    for i in 0..((hz - top) / RH).floor() as i32 {
        let up = (i as f32 + 0.5) * RH;
        row(hz - (i + 1) as f32 * RH, &|_, x, put| {
            let behind = |scale: f32| (W / 2. + (x - W / 2.) / scale, LAKE - up / scale);
            let ((nx, ny), (fx, fy)) = (behind(near), behind(far));
            if let Some(cell) = SCENE.at(nx, ny) {
                put(if cell.peak { 4 } else { 0 } + cell.tone as usize, cell.ch);
                if a1 > 0.01 && ((x - W / 2.).hypot(up - 150.) - r1).abs() < 46. - 30. * p1 {
                    put(RING, cell.ch);
                }
            } else if let Some(ch) = DEPTH.at(fx, fy) {
                put(FAR, ch);
            }
        });
    }
    for r in 0..((foot - hz) / RH).ceil().max(0.) as i32 {
        let d = (r as f32 + 0.5) * RH;
        row(hz + r as f32 * RH, &|col, x, put| {
            let ripple = if (col as f32 * 0.3 + r as f32 * 1.1 - travel * 0.6).sin() > 0. { b'~' } else { b'-' };
            let glint = || hash(col, r + 3 + (s * 5. + hash(col, r) * 5.).floor() as i32) > 0.8 - 0.12 * dawn;
            let (group, ch) = match SCENE.at(W / 2. + (x - W / 2.) / near, LAKE - d / near) {
                Some(cell) if hash(col, r) > 0.1 + d / H * 2.4 => match cell.tone {
                    _ if cell.peak => (5, ripple),
                    2 => (3, ripple),
                    _ => (usize::from(d < 70.), ripple),
                },
                _ if (x - W / 2.).abs() < 16. + d * (0.22 + 0.2 * dawn) && glint() => (if hash(col, r + 7) > 0.6 { 2 } else { 3 }, b'-'),
                _ if hash(col, r + 5) > 0.5 => {
                    let u = 9000. / (d + 40.);
                    let wave = (u * 6. + (col as f32 * 0.21 + u).sin() * 0.8 + travel).sin();
                    let close = d > 260.;
                    if wave <= if close { 0.8 } else { 0.7 } {
                        return;
                    }
                    (if close { 3 } else { 1 }, if wave > 0.9 { b'~' } else { b'-' })
                }
                _ => return,
            };
            put(group, ch);
            let out = (x - W / 2.).hypot(d * 3.4);
            if a1 > 0.01 && (out - r1).abs() < 44. {
                put(RING, ch);
            }
            if a2 > 0.01 && (out - r2).abs() < 34. && hash(col, r) > 0.25 {
                put(LANDING, ch);
            }
        });
    }
}

/// The two lights that draw the mark, what falls off them, its reflection and its flight.
fn mark(c: &mut Canvas, light: &Light, s: f32) {
    if s < TRACE {
        return;
    }
    let drawn = |s: f32| bezier(0.5, 0., 0.3, 1., phase(s, TRACE, DRAWS));
    let (at, part, opacity) = (mark_box(s), drawn(s), 1. - phase(s, LAND, 0.7));
    let place = |p: (f32, f32)| from_mark(at, p);
    if s > FLY {
        for flake in &DEPTH.flakes {
            let u = bezier(0.6, 0., 0.2, 1., phase(s, FLY + flake.own * 0.3, 0.85));
            if u >= 1. {
                continue;
            }
            let arc = (u * std::f32::consts::PI).sin() * (flake.own - 0.5) * 60.;
            let to = (mix(flake.from.0, flake.to.0, u) + arc, mix(flake.from.1, flake.to.1, u) - arc.abs() * 0.3);
            c.glyph(to, flake.ch, with_alpha(light.fly[usize::from(!flake.snow)], (1. - u).powf(0.7) * 0.9));
        }
    }
    let lines = &SCENE.mark;
    let sides: Vec<_> = lines.sides.iter().map(|line| drawn_part(line, part)).collect();
    let wet = 0.2 * (1. - phase(s, FLY, 0.5));
    if wet > 0. {
        for side in &sides {
            let below = |p| {
                let (x, y) = place(p);
                let up = (LAKE - y).max(0.);
                (x + (up * 0.11 + s * 3.2).sin() * (1. + up * 0.02), LAKE + up * 0.92)
            };
            c.line(side, below, 2.4, with_alpha(light.glow, wet));
        }
    }
    if opacity > 0. {
        let wave = bezier(0.3, 0., 0.3, 1., phase(s, WAVE, 0.75));
        let waves: Vec<_> = lines.waves.iter().map(|line| drawn_part(line, wave)).collect();
        let core = (0.0039 * at.2).max(1.1);
        let p = phase(s, PULSE, 1.15);
        let pulse = 1. + if p > 0. { 1.4 * (1. - p).powf(1.3) } else { 0. };
        for (width, alpha) in [(core * 11., 0.05 * pulse), (core * 6., 0.09 * pulse), (core * 3., 0.2), (core, 1.)] {
            for pieces in sides.iter().chain(&waves) {
                c.line(pieces, place, width, with_alpha(light.beam, alpha * opacity));
            }
        }
    }
    let lit = 1. - phase(s, TRACE + DRAWS - 0.05, 0.3);
    for ((side, line), out) in sides.iter().zip(&lines.sides).zip([-1., 1.]) {
        if let Some([_, head]) = side.last().filter(|_| lit > 0.) {
            c.glow(place(*head), 46., light.glow, 0.75 * lit);
            c.glow(place(*head), 9., light.core, lit);
        }
        for i in 0..SPARKS {
            let born = TRACE + DRAWS * (i as f32 + 0.5) / SPARKS as f32;
            let age = (s - born) / (0.5 + 0.5 * hash(i, 21));
            let Some([_, from]) = drawn_part(line, drawn(born)).last().copied().filter(|_| (0. ..=1.).contains(&age)) else { continue };
            let (x, y) = place(from);
            let at = (x - 3. + out * age * (10. + 42. * hash(i, 8)), y - 6. + age * age * 44. - age * 16. * hash(i, 9));
            c.glyph(at, if hash(i, 5) > 0.6 { '*' } else { '.' }, with_alpha(light.beam, (1. - age).powf(1.5) * 0.9));
        }
    }
}

/// What a shell paints for the progress `t` in a `w` × `h` window, back to front: the sky and its
/// three lights first. Beyond 1 only the water, the stars and the mist move.
pub fn frame_in(palette: &Palette, w: f32, h: f32, t: f32) -> Vec<Prim> {
    let (s, light) = (seconds(t), if palette.stars { &NIGHT } else { &DAY });
    let (k, ox, oy) = fit(w, h);
    let sky = Prim::Rect { rect: Rect::new(0., 0., w, h), radius: 0., paint: Paint::Linear { angle: 180., from: palette.sky[0], to: palette.sky[1] } };
    let mut c = Canvas { k, ox, oy, size: (w, h), prims: vec![sky] };
    if k < 0.05 {
        return c.prims;
    }
    let (near, hz, shows, dawn, calm) = (zoom(s, 0.3), horizon(s), shown(s), dawn(s), calm(s));
    for ((x, y, radius), color) in [(190., 50., 400.), (900., 310., 330.), (650., 760., 420.)].into_iter().zip(palette.glows) {
        c.prims.push(Prim::Circle { center: c.at((x, y)), radius: radius * k, paint: Paint::Radial { inner: color, outer: color & 0xffff_ff00 } });
    }
    let lit = |at: usize| (light.dawn[at] >> 8, (light.dawn[at] & 0xff) as f32 / 255. * dawn);
    let [(wide, wa), (close, ca), (low, la)] = [lit(0), lit(1), lit(2)];
    c.glow((W / 2., hz - 150. * near), 440., wide, wa);
    c.glow((W / 2., hz - 60. * near), 235., close, ca);
    c.flat_glow((W / 2., hz + 20.), (420., 90.), low, la);
    stars(&mut c, palette, s);
    water_and_range(&mut c, palette, light, s);
    let mist = shows * (0.35 + 0.65 * phase(s, 1., 3.));
    for (x, wide, high, drift, a) in [(180., 420., 26., 9., 0.2), (640., 520., 20., -7., 0.17), (980., 380., 30., 6., 0.18), (420., 300., 16., 12., 0.14)] {
        c.flat_glow((x + drift * 9. * (s / 9.).sin() + (x - W / 2.) * (near - 1.) * 0.4, hz - 5.), (wide, high), light.mist, a * mist);
    }
    if calm > 0. {
        let (rgb, a) = palette.hush;
        c.prims.push(Prim::Circle { center: c.at((560., 378.)), radius: 350. * k, paint: Paint::Radial { inner: with_alpha(rgb, a * calm), outer: rgb << 8 } });
    }
    mark(&mut c, light, s);
    let lands = phase(s, LAND - 0.1, 1.3);
    if lands > 0. && lands < 1. {
        c.glow((560., 277.), 130. + 230. * settle(lands, 3), light.glow, 0.5 * (lands * std::f32::consts::PI).sin() * (1. - lands));
    }
    c.prims
}

/// The app icon's square in the window and its opacity: it settles where the mark lands.
pub fn icon(w: f32, h: f32, t: f32) -> (Rect, f32) {
    let (s, (k, ox, oy)) = (seconds(t), fit(w, h));
    let more = 0.05 * (1. - settle(phase(s, LAND, 1.), 4));
    let side = ICON.2 * (1. + more);
    let at = |v: f32| v - ICON.2 * more / 2.;
    (Rect::new(ox + at(ICON.0) * k, oy + at(ICON.1) * k, side * k, side * k), phase(s, LAND, 0.55))
}

fn label(w: f32, h: f32, t: f32, (top, size): (f32, f32), from: f32, rise: f32) -> Label {
    let (s, (k, _, oy)) = (seconds(t), fit(w, h));
    let away = 1. - settle(phase(s, from, 0.9), 4);
    Label { centre_x: w / 2., top: oy + (top + rise * away) * k, size: size * k, opacity: phase(s, from, 0.5) }
}

/// Letter `ix` of the name: the letters come up one after the other. `centre_x` is the whole name's.
pub fn letter(w: f32, h: f32, t: f32, ix: usize) -> Label {
    label(w, h, t, (NAME_TOP, NAME_SIZE), LAND + 0.05 + 0.075 * ix as f32, 30.)
}

pub fn tagline(w: f32, h: f32, t: f32) -> Label {
    label(w, h, t, (TAGLINE_TOP, TAGLINE_SIZE), TAGLINE_AT, 10.)
}

/// How strongly the skip hint shows: after the first second, gone before the mark settles.
pub fn hint(t: f32) -> f32 {
    let s = seconds(t);
    0.6 * phase(s, 1., 0.8) * (1. - phase(s, FLY, 0.6))
}

#[cfg(test)]
mod tests {
    use super::super::glide;
    use super::*;

    const WINDOWS: [(f32, f32); 4] = [(1120., 700.), (1440., 900.), (2560., 1000.), (390., 844.)];
    const PALETTES: [Palette; 2] = [glide::NIGHT, glide::DAY];

    fn at(s: f32) -> f32 {
        s / DURATION.as_secs_f32()
    }

    #[test]
    fn every_window_is_filled_and_nothing_leaves_it() {
        for (w, h) in WINDOWS {
            for s in [0.5, 1.9, 3.5, 5.2, 6.4, 7.1, 7.9, 9.] {
                let prims = frame_in(&glide::NIGHT, w, h, at(s));
                let texts: Vec<_> = prims.iter().filter_map(|p| if let Prim::Text { origin, .. } = p { Some(origin.1) } else { None }).collect();
                assert!(prims.len() < 4000, "{w}×{h} at {s}s: {} prims", prims.len());
                assert!(!texts.is_empty() && texts.iter().all(|y| *y > -20. && *y < h + 20.), "{w}×{h} at {s}s");
                let lowest = texts.iter().copied().fold(0., f32::max);
                assert!(lowest > h - 40., "{w}×{h} at {s}s: the water ends at {lowest}");
            }
        }
        assert!(frame_in(&glide::NIGHT, 0., 0., 0.5).iter().all(|p| !matches!(p, Prim::Text { .. })));
    }

    #[test]
    fn the_camera_only_comes_closer_and_rests_before_the_lights_draw() {
        let poses: Vec<_> = (0..=188).map(|i| i as f32 * 0.05).map(|s| (zoom(s, 0.3), zoom(s, 0.42), horizon(s))).collect();
        assert!(poses.windows(2).all(|p| p[1].0 >= p[0].0 && p[1].1 >= p[0].1 && p[1].2 >= p[0].2));
        assert_eq!((zoom(TRACE, 0.3), zoom(TRACE, 0.42)), (1., 1.));
        assert!((horizon(TRACE + 0.1) - LAKE).abs() < 0.1);
    }

    #[test]
    fn the_mark_is_drawn_on_the_peak_and_lands_on_the_icon() {
        let lines = |s: f32| frame_in(&glide::NIGHT, 1440., 900., at(s)).into_iter().filter(|p| matches!(p, Prim::Line { .. })).count();
        assert_eq!(lines(TRACE - 0.1), 0);
        assert!(lines(TRACE + 0.4) > 0 && lines(TRACE + 0.4) < lines(PULSE + 0.3));
        assert_eq!((mark_box(FLY), mark_box(LAND + 0.1)), (REST, ICON));
        assert_eq!(lines(LAND + 0.8), 0, "gone once the icon has faded in");
        assert!((40..400).contains(&DEPTH.flakes.len()), "{} glyphs fly", DEPTH.flakes.len());
    }

    #[test]
    fn it_ends_as_the_glide_does() {
        for (w, h) in WINDOWS {
            assert_eq!(icon(w, h, 1.), glide::icon(w, h, 1.));
            assert_eq!((letter(w, h, 1., 3), tagline(w, h, 1.)), (glide::name(w, h, 1.), glide::tagline(w, h, 1.)));
        }
        assert!(hint(at(2.)) > 0.5 && hint(at(LAND)) == 0.);
        assert_eq!(letter(1440., 900., at(LAND), 0).opacity, 0.);
        assert!(letter(1440., 900., at(LAND + 0.3), 0).opacity > letter(1440., 900., at(LAND + 0.3), 3).opacity);
    }

    #[test]
    fn stars_show_by_night_only_and_the_scene_steps_back_for_the_words() {
        let texts = |palette: &Palette, s: f32| {
            let prims = frame_in(palette, 1440., 900., at(s));
            prims.into_iter().filter_map(|p| if let Prim::Text { text, color, .. } = p { Some((text, color & 0xff)) } else { None }).collect::<Vec<_>>()
        };
        let stars = |palette| texts(palette, 1.4).iter().filter(|(text, _)| text.len() == 1).count();
        assert!(stars(&glide::NIGHT) > 30);
        assert_eq!(stars(&glide::DAY), 0);
        for palette in PALETTES {
            assert!(texts(&palette, DURATION.as_secs_f32()).iter().all(|(_, a)| *a <= 62));
        }
    }
}
