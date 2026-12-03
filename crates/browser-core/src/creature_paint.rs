// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-FileCopyrightText: 2026 drewdi
// SPDX-FileCopyrightText: 2026 Stephen Zhang
// SPDX-License-Identifier: GPL-3.0-or-later AND MIT
//! Draws a creature layer: each creature's parts sampled into one cell grid with supersampled
//! edges, inks and glyphs after ascii-animals' `renderer.ts`, then emitted as merged row
//! runs of `Rect` and `Text` prims keyed by depth, so the frame budget drops the farthest first.

use std::f64::consts::{PI, TAU};

use crate::backdrop::{CELL, Paint, Prim, Rect};
use crate::creature::{Axis, Base, Color, Creature, Glyphs, Ink, InkKind, Num, Part, Point, Shape};
use crate::creature_flock::{Body, Drawn, Flock, Grid, Moves, fill_vars, round, value};
use crate::formula::{Budget, CREATURE, Env, Formula, SAMPLE, hash3};

/// Formula steps one layer may run per frame; past it the rest of the frame is not drawn.
pub const RENDER_NODES: u64 = 3_000_000;
const MAX_BOX_CELLS: usize = 12_000;
const MAX_STROKE_POINTS: usize = 1024;
/// Trail runs are the first the frame budget drops.
pub const TRAIL_KEY: usize = 4;

const SCALE_RAMP: &[u8] = b".:;+=*%#";
const DARK_GLYPHS: &[u8] = b"#%@";
const SPOT_GLYPHS: &[u8] = b"o*";
const BODY_GLYPHS: &[u8] = b"8#@";
const GLOW_RAMP: &[u8] = b".:+*";
const LIT_GLYPHS: &[u8] = b".:*";
const EDGE_HEAVY: &[u8] = b":;";
const EDGE_LIGHT: &[u8] = b".',`";
const SPARKLES: [[f64; 3]; 3] = [[255., 255., 255.], [228., 246., 255.], [200., 244., 255.]];
const SUBSAMPLES: [(f64, f64); 4] = [(0.25, 0.3), (0.75, 0.3), (0.25, 0.72), (0.75, 0.72)];
const TRAIL_LEVELS: usize = 6;
const TRAIL_ALPHA: f64 = 0.85;
const GAP: usize = 3;

const NONE: u8 = 0;
const SOLID: u8 = 1;
const SOFT: u8 = 2;

#[derive(Clone, Copy, Debug, Default)]
struct Cell {
    flag: u8,
    fill: u32,
    color: u32,
    glyph: u8,
    bucket: u8,
}

fn line_glyph(angle: f64) -> u8 {
    let a = angle.rem_euclid(PI);
    if !(PI / 8. ..7. * PI / 8.).contains(&a) {
        b'-'
    } else if a < 3. * PI / 8. {
        b'\\'
    } else if a < 5. * PI / 8. {
        b'|'
    } else {
        b'/'
    }
}

fn rgba(rgb: [f64; 3], alpha: f64) -> u32 {
    let ch = |v: f64| round(v).clamp(0., 255.) as u32;
    (ch(rgb[0]) << 24) | (ch(rgb[1]) << 16) | (ch(rgb[2]) << 8) | ch(alpha * 255.)
}

fn channels(c: u32) -> ([f64; 3], f64) {
    let ch = |s: u32| f64::from((c >> s) & 0xff);
    ([ch(24), ch(16), ch(8)], ch(0) / 255.)
}

/// Five bits a channel and sixteen alpha levels, so neighbouring cells merge into one run.
fn quantise(c: u32) -> u32 {
    let ch = |s: u32| {
        let v = (c >> s) & 0xff;
        ((v & 0xf8) | (v >> 5)) << s
    };
    let a = ((c & 0xff) as f32 / 255. * 15.).round() as u32 * 17;
    ch(24) | ch(16) | ch(8) | a
}

#[derive(Clone, Copy)]
struct Look<'a> {
    palette: &'a [u32],
    contrast: u32,
    opacity: f64,
}

impl Look<'_> {
    fn base(&self, b: Base) -> u32 {
        match b {
            Base::Rgba(c) => c,
            Base::Palette(i) if !self.palette.is_empty() => self.palette[i % self.palette.len()],
            Base::Palette(_) | Base::Contrast => self.contrast,
        }
    }

    fn color(&self, c: &Color, vars: &[f64], id: u32, budget: &mut Budget) -> ([f64; 3], f64) {
        match c {
            Color::Base(b) => channels(self.base(*b)),
            Color::Mix(a, b, k) => {
                let k = value(k, vars, id, budget);
                let ((x, xa), (y, ya)) = (channels(self.base(*a)), channels(self.base(*b)));
                ([0, 1, 2].map(|i| x[i] + (y[i] - x[i]) * k), xa + (ya - xa) * k)
            }
        }
    }

    /// The colour faded by `fog` (0 itself, 1 gone), as the original blends toward its background.
    fn fade(&self, rgb: [f64; 3], alpha: f64, fog: f64) -> u32 {
        rgba(rgb, alpha * (1. - fog.clamp(0., 1.)) * self.opacity)
    }
}

enum Geo {
    Ellipse { at: (f64, f64), a: f64, b: f64, p: (f64, f64) },
    Fan { root: (f64, f64), from: f64, to: f64, reach: f64, peak: f64, round: f64, scallop: (f64, f64) },
    Profile { axis: Axis, from: f64, to: f64 },
    Chain { joints: Vec<(f64, f64, f64)>, taper: f64 },
    Polygon { points: Vec<(f64, f64)> },
}

/// An ink with its sample formulas bound to one creature.
struct Brush<'a> {
    ink: &'a Ink,
    mix: Option<Num>,
    light: Option<Num>,
    line: Option<Formula>,
}

struct Prepared<'a> {
    part: &'a Part,
    pivot: (f64, f64),
    turn: (f64, f64),
    squash: f64,
    stretch: f64,
    geo: Geo,
    vars: Vec<f64>,
    own: usize,
    named: usize,
    /// Part-level named values still to run per sample; `None` once binding made one constant.
    values: Vec<Option<Formula>>,
    /// Which of them the outline's own formulas need, so the rest wait until a sample is inside.
    early: Vec<bool>,
    edge: Option<Num>,
    width: Option<Num>,
    offset: Option<Num>,
    low: Option<Num>,
    high: Option<Num>,
    /// Zones left after binding, `None` for one that always paints, then the part's own ink
    /// unless such a zone ends the list.
    zones: Vec<(Option<Formula>, Brush<'a>)>,
    ink: Option<Brush<'a>>,
    fog: Option<f64>,
}

enum Pick<'a> {
    Set(&'a [u8]),
    One(u8),
}

struct Hit<'a> {
    rgb: [f64; 3],
    alpha: f64,
    kind: InkKind,
    glyphs: Option<Pick<'a>>,
    au: f64,
    av: f64,
    fog: Option<f64>,
}

struct Draw<'a> {
    b: &'a Body,
    drawn: Drawn,
    vars: Vec<f64>,
    fog: f64,
    light: f64,
    tilt: f64,
    bucket: u8,
}

fn body_point(d: &Drawn, on_spine: bool, u: f64, v: f64) -> (f64, f64) {
    if !on_spine {
        return (u, v);
    }
    let (x, y) = d.point(true, u, v);
    let (dx, dy, (cos, sin)) = (x - d.x, y - d.y, (d.heading.cos(), d.heading.sin()));
    let span = d.span.max(1e-9);
    ((dx * cos + dy * sin) / span, (dy * cos - dx * sin) / span)
}

impl<'a> Draw<'a> {
    fn val(&self, n: &Num, budget: &mut Budget) -> f64 {
        value(n, &self.vars, self.b.id, budget)
    }

    fn when(&self, f: &Option<Formula>, budget: &mut Budget) -> bool {
        f.as_ref().is_none_or(|f| f.eval(&mut Env { vars: &self.vars, id: self.b.id, draw: None }, budget).unwrap_or(0.) > 0.)
    }

    fn prepare(&self, part: &'a Part, budget: &mut Budget) -> Option<Prepared<'a>> {
        let area = part.area.as_ref()?;
        if !self.when(&part.when, budget) {
            return None;
        }
        let point = |p: &Point, budget: &mut Budget| body_point(&self.drawn, part.on_spine, self.val(&p.0, budget), self.val(&p.1, budget));
        let num = |n: &Num, budget: &mut Budget| self.val(n, budget);
        let geo = match &part.shape {
            Shape::Ellipse { at, size, power, .. } => {
                Geo::Ellipse { at: point(at, budget), a: num(&size.0, budget), b: num(&size.1, budget), p: (num(&power.0, budget), num(&power.1, budget)) }
            }
            Shape::Fan { root, from, to, reach, peak, round, scallop } => Geo::Fan {
                root: point(root, budget),
                from: num(from, budget),
                to: num(to, budget),
                reach: num(reach, budget),
                peak: num(peak, budget),
                round: num(round, budget),
                scallop: (f64::from(scallop.0), scallop.1 as f64),
            },
            Shape::Profile { axis, range, .. } => Geo::Profile { axis: *axis, from: num(&range.0, budget), to: num(&range.1, budget) },
            Shape::Chain { joints, taper } => {
                let joints = joints
                    .iter()
                    .map(|[u, v, r]| {
                        let (u, v) = body_point(&self.drawn, part.on_spine, num(u, budget), num(v, budget));
                        (u, v, num(r, budget))
                    })
                    .collect();
                Geo::Chain { joints, taper: num(taper, budget) }
            }
            Shape::Polygon { points } => Geo::Polygon { points: points.iter().map(|p| point(p, budget)).collect() },
            _ => return None,
        };
        let turn = num(&area.turn, budget);
        let n_own = part.shape.own().len();
        let own = CREATURE.len() + SAMPLE.len();
        let named = own + n_own + self.vars.len() - CREATURE.len();
        let mut vars = self.vars[..CREATURE.len()].to_vec();
        vars.extend(std::iter::repeat_n(0., SAMPLE.len() + n_own));
        vars.extend(&self.vars[CREATURE.len()..]);
        vars.extend(std::iter::repeat_n(0., area.named.len()));
        let id = self.b.id;
        let mut fixed = vec![false; area.named.len()];
        let mut values = Vec::with_capacity(area.named.len());
        for (k, (_, f)) in area.named.iter().enumerate() {
            budget.spend(f.nodes() as u64);
            let bound = f.bind(|i| known(&vars, &fixed, CREATURE.len()..own + n_own, named, i), id);
            match bound.value() {
                Some(v) => {
                    vars[named + k] = v;
                    fixed[k] = true;
                    values.push(None);
                }
                None => values.push(Some(bound)),
            }
        }
        let bind_f = |f: &Formula, budget: &mut Budget| {
            budget.spend(f.nodes() as u64);
            f.bind(|i| known(&vars, &fixed, CREATURE.len()..own + n_own, named, i), id)
        };
        let bind = |n: &Num, budget: &mut Budget| Num { f: bind_f(&n.f, budget), lo: n.lo, hi: n.hi };
        let brush = |ink: &'a Ink, budget: &mut Budget| Brush {
            ink,
            mix: match &ink.color {
                Color::Mix(_, _, k) => Some(bind(k, budget)),
                Color::Base(_) => None,
            },
            light: ink.light.as_ref().map(|l| bind(l, budget)),
            line: match &ink.glyphs {
                Some(Glyphs::Line(f)) => Some(bind_f(f, budget)),
                _ => None,
            },
        };
        let (mut edge, mut width, mut offset, mut low, mut high) = (None, None, None, None, None);
        match &part.shape {
            Shape::Ellipse { edge: e, .. } => edge = Some(bind(e, budget)),
            Shape::Profile { width: w, offset: o, low: l, high: h, .. } => match (l, h) {
                (Some(l), Some(h)) => (low, high) = (Some(bind(l, budget)), Some(bind(h, budget))),
                _ => (width, offset) = (Some(bind(w, budget)), Some(bind(o, budget))),
            },
            _ => {}
        }
        let mut zones = Vec::new();
        let mut ink = None;
        for z in &area.zones {
            let when = z.when.as_ref().map(|f| bind_f(f, budget));
            match when.as_ref().map(|f| f.value()) {
                Some(Some(v)) if v <= 0. => continue,
                Some(Some(_)) | None => {
                    zones.push((None, brush(&z.ink, budget)));
                    break;
                }
                Some(None) => zones.push((when, brush(&z.ink, budget))),
            }
        }
        if zones.last().is_none_or(|(when, _)| when.is_some()) {
            ink = Some(brush(&area.ink, budget));
        }
        let outline: Vec<&Formula> = [&edge, &width, &offset, &low, &high].into_iter().flatten().map(|n| &n.f).collect();
        let painted = zones
            .iter()
            .map(|(when, b)| (when.as_ref(), b))
            .chain(ink.iter().map(|b| (None, b)))
            .flat_map(|(when, b)| when.into_iter().chain(b.mix.iter().map(|n| &n.f)).chain(b.light.iter().map(|n| &n.f)).chain(b.line.iter()));
        let readers: Vec<&Formula> = outline.iter().copied().chain(painted).collect();
        let mut needed: Vec<bool> = (0..values.len()).map(|k| readers.iter().any(|f| f.reads(named + k))).collect();
        for k in (0..needed.len()).rev() {
            if let (true, Some(f)) = (needed[k], &values[k]) {
                for (j, n) in needed.iter_mut().enumerate().take(k) {
                    *n |= f.reads(named + j);
                }
            }
        }
        for (v, n) in values.iter_mut().zip(&needed) {
            if !n {
                *v = None;
            }
        }
        let mut early: Vec<bool> = values.iter().enumerate().map(|(k, f)| f.is_some() && outline.iter().any(|o| o.reads(named + k))).collect();
        for k in (0..early.len()).rev() {
            if let (true, Some(f)) = (early[k], &values[k]) {
                for (j, e) in early.iter_mut().enumerate().take(k) {
                    *e |= values[j].is_some() && f.reads(named + j);
                }
            }
        }
        Some(Prepared {
            part,
            pivot: point(&area.pivot, budget),
            turn: (turn.cos(), turn.sin()),
            squash: num(&area.squash, budget),
            stretch: num(&area.stretch, budget),
            geo,
            vars,
            own,
            named,
            values,
            early,
            edge,
            width,
            offset,
            low,
            high,
            zones,
            ink,
            fog: area.fog.as_ref().map(|f| num(f, budget)),
        })
    }
}

/// The value of slot `i` when it is the same for every sample of a part: built-in and creature
/// values, and part-level named values that binding already made constant.
fn known(vars: &[f64], fixed: &[bool], sample: std::ops::Range<usize>, named: usize, i: usize) -> Option<f64> {
    let varies = sample.contains(&i) || (i >= named && !fixed.get(i - named).copied().unwrap_or(false));
    (!varies).then(|| vars.get(i).copied().unwrap_or(0.))
}

/// The nearest point on the drawn spine: arc fraction, signed distance × span, and whether it
/// lies past the tail tip.
fn project(d: &Drawn, px: f64, py: f64) -> (f64, f64, bool) {
    let n = d.spine.len();
    let total = d.arc[n - 1].max(1e-9);
    let (mut best, mut s, mut a, mut past) = (f64::INFINITY, 0., 0., false);
    for i in 0..n - 1 {
        let (p, q) = (d.spine[i], d.spine[i + 1]);
        let (sx, sy) = (q.0 - p.0, q.1 - p.1);
        let len2 = match sx * sx + sy * sy {
            l if l > 0. => l,
            _ => 1.,
        };
        let raw = ((px - p.0) * sx + (py - p.1) * sy) / len2;
        let k = raw.clamp(0., 1.);
        let sl = len2.sqrt();
        let cross = sx * (py - p.1) - sy * (px - p.0);
        let sign = if cross >= 0. { 1. } else { -1. };
        if i == n - 2 && raw > 1. {
            let across = cross.abs() / sl;
            if across * across < best {
                (best, s, a, past) = (across * across, 1., across / d.span * sign, true);
            }
            continue;
        }
        let d2 = (px - p.0 - sx * k).powi(2) + (py - p.1 - sy * k).powi(2);
        if d2 < best {
            (best, s, a, past) = (d2, (d.arc[i] + k * sl) / total, d2.sqrt() / d.span * sign, false);
        }
    }
    (s, a, past)
}

fn inside_polygon(points: &[(f64, f64)], u: f64, v: f64) -> bool {
    if points.is_empty() {
        return false;
    }
    let mut inside = false;
    let mut j = points.len() - 1;
    for (i, &(ui, vi)) in points.iter().enumerate() {
        let (uj, vj) = points[j];
        if (vi > v) != (vj > v) && u < (uj - ui) * (v - vi) / (vj - vi) + ui {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Where a sample falls in a part's outline before its sample formulas: the shape's own
/// variables, `None` outside.
fn outline(p: &Prepared, d: &Drawn, (lu, lv): (f64, f64), (px, py): (f64, f64), budget: &mut Budget) -> Option<[f64; 4]> {
    match &p.geo {
        Geo::Ellipse { at, a, b, .. } => {
            if *a <= 0. || *b <= 0. {
                return None;
            }
            let (x, y) = ((lu - at.0) / a, (lv - at.1) / b);
            Some([x, y, x.hypot(y), y.atan2(x).rem_euclid(TAU) / TAU])
        }
        Geo::Fan { root, from, to, reach, peak, round, scallop } => {
            let (du, dv) = (lu - root.0, lv - root.1);
            let a = (du.atan2(dv) - from) / (to - from);
            if !(a > 0. && a < 1.) {
                return None;
            }
            let s = if a < *peak { a / peak * 0.5 } else { 0.5 + (a - peak) / (1. - peak) * 0.5 };
            let mut r = reach * (PI * s).sin().max(0.).powf(*round);
            if scallop.0 > 0. {
                r *= 1. - scallop.0 * (0.5 + 0.5 * (TAU * scallop.1 * a).cos());
            }
            let dist = du.hypot(dv);
            (dist <= r && r > 0.).then(|| [a, dist / r, 0., 0.])
        }
        Geo::Profile { axis, from, to } => {
            let (along, across, past) = match axis {
                Axis::Along => (lu, lv, false),
                Axis::Across => (lv, lu, false),
                Axis::Spine if d.spine.len() >= 2 => {
                    if !budget.spend(d.spine.len() as u64 - 1) {
                        return None;
                    }
                    let (s, a, past) = project(d, px, py);
                    (s, if p.part.mirror { a.abs() } else { a }, past)
                }
                Axis::Spine => return None,
            };
            let s = (along - from) / (to - from);
            (!past && (0. ..=1.).contains(&s)).then_some([s, across, 0., 0.])
        }
        Geo::Chain { joints, taper } => {
            let n = joints.len();
            let mut best: Option<(f64, f64)> = None;
            for i in 0..n.saturating_sub(1) {
                let ((au, av, ar), (bu, bv, br)) = (joints[i], joints[i + 1]);
                let (su, sv) = (bu - au, bv - av);
                let len2 = su * su + sv * sv;
                let t = if len2 > 0. { (((lu - au) * su + (lv - av) * sv) / len2).clamp(0., 1.) } else { 0. };
                let dist = (lu - au - su * t).hypot(lv - av - sv * t);
                let s = (i as f64 + t) / (n - 1) as f64;
                let radius = (ar + (br - ar) * t) * (1. - taper * s);
                if dist <= radius && best.is_none_or(|(_, q)| dist / radius < q.abs()) {
                    let sign = if su * (lv - av) - sv * (lu - au) >= 0. { 1. } else { -1. };
                    best = Some((s, dist / radius.max(1e-9) * sign));
                }
            }
            best.map(|(s, q)| [s, q, 0., 0.])
        }
        Geo::Polygon { points } => inside_polygon(points, lu, lv).then_some([0.; 4]),
    }
}

impl<'a> Draw<'a> {
    fn ink(&self, brush: &Brush<'a>, p: &Prepared, look: &Look, budget: &mut Budget, d: &Drawn) -> Option<Hit<'a>> {
        let ink = brush.ink;
        if ink.kind == InkKind::None {
            return None;
        }
        let id = self.b.id;
        let (rgb, alpha) = match (&ink.color, &brush.mix) {
            (Color::Mix(a, b, _), Some(k)) => {
                let k = value(k, &p.vars, id, budget);
                let ((x, xa), (y, ya)) = (channels(look.base(*a)), channels(look.base(*b)));
                ([0, 1, 2].map(|i| x[i] + (y[i] - x[i]) * k), xa + (ya - xa) * k)
            }
            (color, _) => look.color(color, &p.vars, id, budget),
        };
        let light = brush.light.as_ref().map_or(1., |l| value(l, &p.vars, id, budget));
        let glyphs = match (&ink.glyphs, &brush.line) {
            (Some(Glyphs::Set(s)), _) => Some(Pick::Set(s.as_bytes())),
            (Some(Glyphs::Line(_)), Some(f)) => {
                let angle = f.eval(&mut Env { vars: &p.vars, id, draw: None }, budget).unwrap_or(0.);
                Some(Pick::One(line_glyph(angle + d.heading)))
            }
            _ => None,
        };
        Some(Hit { rgb: rgb.map(|c| c * light), alpha, kind: ink.kind, glyphs, au: 0., av: 0., fog: p.fog })
    }

    fn probe(&self, parts: &mut [Prepared<'a>], look: &Look, at: (f64, f64), budget: &mut Budget) -> Option<Hit<'a>> {
        let d = &self.drawn;
        let (cos, sin) = (d.heading.cos(), d.heading.sin());
        let (dx, dy) = (at.0 - d.x, at.1 - d.y);
        let span = d.span.max(1e-9);
        let (u, v) = ((dx * cos + dy * sin) / span, (dy * cos - dx * sin) / span);
        for p in parts.iter_mut() {
            let mirror = p.part.mirror;
            let (vv, side) = if mirror { (v.abs(), if v < 0. { -1. } else { 1. }) } else { (v, 1.) };
            let (du, dv) = (u - p.pivot.0, vv - p.pivot.1);
            let (tc, ts) = p.turn;
            let (lu, lv) = ((du * tc + dv * ts) / p.stretch + p.pivot.0, (dv * tc - du * ts) / p.squash + p.pivot.1);
            let Some(own) = outline(p, d, (lu, lv), at, budget) else {
                if budget.left() == 0 {
                    return None;
                }
                continue;
            };
            let base = CREATURE.len();
            p.vars[base..base + SAMPLE.len()].copy_from_slice(&[u, vv, side, lu, lv]);
            let (o, n_own, id) = (p.own, p.part.shape.own().len(), self.b.id);
            p.vars[o..o + n_own].copy_from_slice(&own[..n_own]);
            let named = |p: &mut Prepared, early: bool, budget: &mut Budget| {
                for k in 0..p.values.len() {
                    if let (Some(f), true) = (&p.values[k], p.early[k] == early) {
                        p.vars[p.named + k] = f.eval(&mut Env { vars: &p.vars, id, draw: None }, budget).unwrap_or(0.);
                    }
                }
            };
            named(p, true, budget);
            let (au, av) = if matches!(p.geo, Geo::Profile { axis: Axis::Spine, .. }) { (own[0], own[1]) } else { (u, v) };
            if !self.inside(p, &own, budget) {
                continue;
            }
            named(p, false, budget);
            let brush = p
                .zones
                .iter()
                .find(|(when, _)| when.as_ref().is_none_or(|f| f.eval(&mut Env { vars: &p.vars, id, draw: None }, budget).unwrap_or(0.) > 0.))
                .map(|(_, b)| b)
                .or(p.ink.as_ref())?;
            return self.ink(brush, p, look, budget, d).map(|h| Hit { au, av, ..h });
        }
        None
    }

    /// Whether the sample lies inside once the part's sample formulas are known; sets `q`.
    fn inside(&self, p: &mut Prepared, own: &[f64; 4], budget: &mut Budget) -> bool {
        let id = self.b.id;
        let eval = |n: &Option<Num>, vars: &[f64], budget: &mut Budget| n.as_ref().map_or(0., |n| value(n, vars, id, budget));
        match &p.geo {
            Geo::Ellipse { p: (p1, p2), .. } => {
                let edge = eval(&p.edge, &p.vars, budget);
                own[0].abs().powf(*p1) + own[1].abs().powf(*p2) <= edge
            }
            Geo::Profile { .. } => {
                let across = own[1];
                let q_at = p.own + 2;
                if p.low.is_some() {
                    let (lo, hi) = (eval(&p.low, &p.vars, budget), eval(&p.high, &p.vars, budget));
                    let inside = (lo..=hi).contains(&across);
                    p.vars[q_at] = if hi > lo { (across - lo) / (hi - lo) } else { 0. };
                    p.vars[q_at - 1] = across - (lo + hi) / 2.;
                    inside
                } else {
                    let (w, off) = (eval(&p.width, &p.vars, budget), eval(&p.offset, &p.vars, budget));
                    p.vars[q_at - 1] = across - off;
                    p.vars[q_at] = if w > 0. { (across - off) / w } else { 0. };
                    (across - off).abs() <= w && w > 0.
                }
            }
            _ => true,
        }
    }
}

struct Canvas<'a> {
    grid: Grid,
    cells: Vec<Cell>,
    look: Look<'a>,
    t: f64,
    shimmer: f64,
    sparkle: f64,
}

impl Canvas<'_> {
    fn soft(&mut self, x: f64, y: f64, glyph: u8, color: u32, bucket: u8) -> Option<usize> {
        let i = self.grid.index(x, y)?;
        if self.cells[i].flag == SOLID {
            return None;
        }
        self.cells[i] = Cell { flag: SOFT, fill: 0, color, glyph, bucket };
        Some(i)
    }

    fn line(&mut self, from: (f64, f64), to: (f64, f64), glyph: Option<u8>, color: u32, bucket: u8, budget: &mut Budget) -> Option<usize> {
        let glyph = glyph.unwrap_or_else(|| line_glyph((to.1 - from.1).atan2(to.0 - from.0)));
        let len = (to.0 - from.0).hypot(to.1 - from.1);
        let steps = (len / (self.grid.cw * 0.5)).ceil().clamp(1., 2. * (self.grid.cols + self.grid.rows) as f64) as usize;
        if !budget.spend(steps as u64) {
            return None;
        }
        let mut last = None;
        for s in 1..=steps {
            let k = s as f64 / steps as f64;
            last = self.soft(from.0 + (to.0 - from.0) * k, from.1 + (to.1 - from.1) * k, glyph, color, bucket).or(last);
        }
        last
    }

    fn spot(&mut self, at: (f64, f64), glyph: u8, color: u32, fill: u32, bucket: u8) {
        if let Some(i) = self.grid.index(at.0, at.1) {
            self.cells[i] = Cell { flag: SOLID, fill, color, glyph, bucket };
        }
    }

    fn cell(&mut self, (col, row): (usize, usize), centre: Option<&Hit>, first: &Hit, coverage: f64, d: &Draw, (u0, v0): (f64, f64)) {
        let i = row * self.grid.cols + col;
        let solid = centre.is_some() && coverage >= 0.6;
        if !solid && self.cells[i].flag == SOLID {
            return;
        }
        let (kind, glyphs, au, av) = centre.map_or((first.kind, None, u0, v0), |h| (h.kind, h.glyphs.as_ref(), h.au, h.av));
        let t = self.t;
        let mut k = d.light * (1. + (hash3(col as f64, row as f64, (t * 6.).floor()) - 0.5) * 0.06);
        if solid && kind == InkKind::Shimmer {
            k *= 1. - 0.4 * self.shimmer + self.shimmer * (t * 2.2 + au * 9. + av * 6. + d.tilt + d.drawn.heading * 2.).sin();
        }
        let rgb = first.rgb.map(|c| c * k);
        let alpha = first.alpha;
        let (span, cw) = (d.drawn.span, self.grid.cw);
        let key = (hash3(round(au * span / (cw * 0.9)), round(av * span / (cw * 0.9)), f64::from(d.b.id)) * 4_294_967_295.) as u32;
        let pick = |set: &[u8]| set[(key >> 8) as usize % set.len()];
        let look = self.look;
        let fog = first.fog.unwrap_or(d.fog);
        let bucket = d.bucket;
        if !solid {
            let set = if coverage >= 0.5 { EDGE_HEAVY } else { EDGE_LIGHT };
            let color = look.fade(rgb, alpha, (fog + 0.55 - 0.45 * coverage).min(1.));
            self.cells[i] = Cell { flag: SOFT, fill: 0, color, glyph: pick(set), bucket };
            return;
        }
        let lum = |c: [f64; 3]| ((0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]) / 255.).clamp(0., 1.);
        let given = |g: Option<&Pick>, default: &[u8]| match g {
            Some(Pick::One(c)) => *c,
            Some(Pick::Set(s)) => pick(s),
            None => pick(default),
        };
        if kind == InkKind::Glow {
            let glyph = match glyphs {
                Some(g) => given(Some(g), GLOW_RAMP),
                None => GLOW_RAMP[((lum(rgb) * GLOW_RAMP.len() as f64).floor() as usize).min(GLOW_RAMP.len() - 1)],
            };
            self.cells[i] = Cell { flag: SOFT, fill: 0, color: look.fade(rgb, alpha, fog), glyph, bucket };
            return;
        }
        let roll = hash3(f64::from(key), (t * 2.4 + f64::from(key % 997) / 97.).floor(), 7.);
        let sparkle = || look.fade(SPARKLES[key as usize % SPARKLES.len()], 1., 0.);
        let (fill, color, glyph) = match kind {
            InkKind::Glass => {
                let color = if roll < self.sparkle { sparkle() } else { look.fade(rgb, alpha, fog) };
                (look.fade(rgb, alpha, (0.62 + fog * 0.38).min(1.)), color, given(glyphs, SCALE_RAMP))
            }
            InkKind::Lit => {
                let bright = rgb.map(|c| (c * 1.05 + 50.).min(255.));
                let color = if roll < self.sparkle { sparkle() } else { look.fade(bright, alpha, fog) };
                (look.fade(rgb.map(|c| c * 0.58), alpha, fog), color, given(glyphs, LIT_GLYPHS))
            }
            _ => {
                let (set, mul, add): (&[u8], f64, [f64; 3]) = match kind {
                    InkKind::Body => (BODY_GLYPHS, 1.6, [44., 40., 36.]),
                    InkKind::Dark => (DARK_GLYPHS, 1.7, [34., 30., 30.]),
                    InkKind::Spot => (SPOT_GLYPHS, 0.4, [0.; 3]),
                    _ => (SCALE_RAMP, 0.42, [0.; 3]),
                };
                let glyph = if glyphs.is_some() || !matches!(kind, InkKind::Scale | InkKind::Shimmer) {
                    given(glyphs, set)
                } else {
                    let shade = lum(rgb.map(|c| c * (1. - fog)));
                    let jitter = ((key >> 4) % 3) as f64 - 1.;
                    set[(((1. - shade) * (set.len() as f64 - 0.01)).floor() + jitter).clamp(0., set.len() as f64 - 1.) as usize]
                };
                let glints = match kind {
                    InkKind::Shimmer => self.sparkle,
                    InkKind::Scale => self.sparkle / 3.,
                    _ => 0.,
                };
                let color = if roll < glints { sparkle() } else { look.fade([0, 1, 2].map(|i| rgb[i] * mul + add[i]), alpha, fog) };
                (look.fade(rgb, alpha, fog), color, glyph)
            }
        };
        self.cells[i] = Cell { flag: SOLID, fill, color, glyph, bucket };
    }
}

impl<'a> Draw<'a> {
    fn strokes(&self, cv: &mut Canvas, parts: impl Iterator<Item = &'a Part>, budget: &mut Budget, points: &mut usize) {
        let id = self.b.id;
        for part in parts {
            if !self.when(&part.when, budget) {
                continue;
            }
            let sides: &[f64] = if part.mirror { &[-1., 1.] } else { &[1.] };
            let at = |p: &Point, side: f64, budget: &mut Budget| self.drawn.point(part.on_spine, self.val(&p.0, budget), self.val(&p.1, budget) * side);
            let look = cv.look;
            let color = |c: &Color, budget: &mut Budget| look.color(c, &self.vars, id, budget);
            match &part.shape {
                Shape::Line { from, to, color: c, glyph, tip } => {
                    let (rgb, a) = color(c, budget);
                    let tip = tip.as_ref().filter(|(_, when)| self.when(when, budget)).map(|(g, _)| *g as u8);
                    for &side in sides {
                        *points += 1;
                        let (p, q) = (at(from, side, budget), at(to, side, budget));
                        let col = cv.look.fade(rgb, a, self.fog);
                        if let (Some(last), Some(tip)) = (cv.line(p, q, glyph.map(|g| g as u8), col, self.bucket, budget), tip) {
                            cv.cells[last].glyph = tip;
                        }
                    }
                }
                Shape::Dot { at: p, glyph, color: c, fade } => {
                    let (rgb, a) = color(c, budget);
                    let fog = self.fog + (1. - self.fog) * self.val(fade, budget);
                    for &side in sides {
                        *points += 1;
                        let (x, y) = at(p, side, budget);
                        cv.soft(x, y, *glyph as u8, cv.look.fade(rgb, a, fog), self.bucket);
                    }
                }
                Shape::Strand { repeat, segments, path, dots, glyphs, glyph_index, color: c, fade } => {
                    let (rgb, a) = color(c, budget);
                    let mut vars = self.vars[..CREATURE.len()].to_vec();
                    vars.extend([0.; 4]);
                    vars.extend(&self.vars[CREATURE.len()..]);
                    let set = glyphs.as_deref().map_or(&b"."[..], str::as_bytes);
                    for k in 0..*repeat {
                        for &side in sides {
                            let mut prev = None;
                            for i in 0..=*segments {
                                *points += 1;
                                if *points > MAX_STROKE_POINTS || budget.left() == 0 {
                                    return;
                                }
                                vars[CREATURE.len()..CREATURE.len() + 4].copy_from_slice(&[i as f64 / *segments as f64, i as f64, k as f64, side]);
                                let (u, v) = (value(&path.0, &vars, id, budget), value(&path.1, &vars, id, budget));
                                let p = self.drawn.point(part.on_spine, u, v);
                                let fog = self.fog + (1. - self.fog) * value(fade, &vars, id, budget);
                                let col = cv.look.fade(rgb, a, fog);
                                if *dots {
                                    let g = set[(value(glyph_index, &vars, id, budget) as usize).min(set.len() - 1)];
                                    cv.soft(p.0, p.1, g, col, self.bucket);
                                } else if let Some(q) = prev {
                                    cv.line(q, p, None, col, self.bucket, budget);
                                }
                                prev = Some(p);
                            }
                        }
                    }
                }
                Shape::Spot { at: p, glyph, color: c, fill } => {
                    let ((rgb, a), (frgb, fa)) = (color(c, budget), color(fill, budget));
                    for &side in sides {
                        *points += 1;
                        let x = at(p, side, budget);
                        let (col, fill) = (cv.look.fade(rgb, a, self.fog), cv.look.fade(frgb, fa, self.fog));
                        cv.spot(x, *glyph as u8, col, fill, self.bucket);
                    }
                }
                _ => {}
            }
            if *points > MAX_STROKE_POINTS || budget.left() == 0 {
                return;
            }
        }
    }

    fn sample(&self, cv: &mut Canvas, parts: &mut [Prepared<'a>], extent: f64, budget: &mut Budget) {
        if parts.is_empty() {
            return;
        }
        let g = cv.grid;
        let r = extent * self.drawn.span;
        let (x, y) = (self.drawn.x, self.drawn.y);
        let Some((c0, c1, r0, r1)) = box_of(g, x, y, r) else { return };
        let (cols, rows) = (c1 - c0 + 1, r1 - r0 + 1);
        let full = cols * rows <= MAX_BOX_CELLS;
        let (cos, sin) = (self.drawn.heading.cos(), self.drawn.heading.sin());
        let span = self.drawn.span.max(1e-9);
        let mut centres = Vec::with_capacity(cols * rows);
        for row in r0..=r1 {
            for col in c0..=c1 {
                if budget.left() == 0 {
                    return;
                }
                centres.push(self.probe(parts, &cv.look, (col as f64 * g.cw + g.cw / 2., row as f64 * g.ch + g.ch / 2.), budget));
            }
        }
        let near = |i: usize, j: usize| {
            (i.saturating_sub(1)..(i + 2).min(rows)).any(|a| (j.saturating_sub(1)..(j + 2).min(cols)).any(|b| centres[a * cols + b].is_some()))
        };
        let near: Vec<bool> = (0..rows * cols).map(|k| full && near(k / cols, k % cols)).collect();
        for (k, centre) in centres.iter().enumerate() {
            if budget.left() == 0 {
                return;
            }
            let (row, col) = (r0 + k / cols, c0 + k % cols);
            let (cx, cy) = (col as f64 * g.cw, row as f64 * g.ch);
            let mut hits = usize::from(centre.is_some());
            let mut first = None;
            if near[k] {
                for (sx, sy) in SUBSAMPLES {
                    if let Some(h) = self.probe(parts, &cv.look, (cx + sx * g.cw, cy + sy * g.ch), budget) {
                        if hits == 0 {
                            first = Some(h);
                        }
                        hits += 1;
                    }
                }
            }
            if hits == 0 {
                continue;
            }
            let coverage = if full { hits as f64 / 5. } else { 1. };
            let (dx, dy) = (cx + g.cw / 2. - x, cy + g.ch / 2. - y);
            let uv = ((dx * cos + dy * sin) / span, (dy * cos - dx * sin) / span);
            match (centre, &first) {
                (Some(h), _) => cv.cell((col, row), Some(h), h, coverage, self, uv),
                (None, Some(h)) => cv.cell((col, row), None, h, coverage, self, uv),
                (None, None) => {}
            }
        }
    }
}

fn box_of(g: Grid, x: f64, y: f64, r: f64) -> Option<(usize, usize, usize, usize)> {
    let c0 = ((x - r) / g.cw).floor().max(0.);
    let c1 = ((x + r) / g.cw).floor().min(g.cols as f64 - 1.);
    let r0 = ((y - r) / g.ch).floor().max(0.);
    let r1 = ((y + r) / g.ch).floor().min(g.rows as f64 - 1.);
    (c0 <= c1 && r0 <= r1 && c1 >= 0. && r1 >= 0.).then_some((c0 as usize, c1 as usize, r0 as usize, r1 as usize))
}

/// The prims of creature layer `c` drawn from `f`, keyed by depth (3 far … 0 near, trail 4), and
/// the formula steps the frame ran.
pub fn draw(c: &Creature, f: &Flock, palette: &[u32], opacity: f32, out: &mut Vec<(Prim, usize)>) -> u64 {
    let g = f.grid;
    let look = Look { palette, contrast: palette.first().copied().unwrap_or(0xffffffff), opacity: f64::from(opacity.clamp(0., 1.)) };
    let mut cv =
        Canvas { grid: g, cells: vec![Cell::default(); g.cols * g.rows], look, t: f.time, shimmer: f64::from(c.shimmer), sparkle: f64::from(c.sparkle) };
    let mut budget = Budget::new(RENDER_NODES);
    for p in &f.pellets {
        let age = (f.time - p.born) / f64::from(c.food.life);
        let fog = ((age - 0.5).max(0.) * 1.6).min(0.9);
        let (rgb, a) = channels(c.food_color);
        let color = cv.look.fade(rgb, a, fog);
        cv.soft(p.x, p.y, if age < 0.7 { b'o' } else { b'.' }, color, 3);
    }
    let draws: Vec<Draw> = f
        .bodies
        .iter()
        .map(|b| {
            let mut vars = Vec::new();
            fill_vars(c, b, f.time, 0., g.cw, &mut vars, &mut budget);
            let m = Moves::of(c, b.mode);
            let drawn = Drawn::new(c, b, &m, &vars, &mut budget);
            let light = value(m.light, &vars, b.id, &mut budget);
            let tilt = value(m.tilt, &vars, b.id, &mut budget);
            let fog = (1. - b.depth) * f64::from(c.fog);
            Draw { b, drawn, vars, fog, light, tilt, bucket: ((b.depth * 4.) as u8).min(3) }
        })
        .collect();
    let spine = c.parts.iter().any(|p| matches!(p.shape, Shape::Profile { axis: Axis::Spine, .. }));
    let per_sample = c.sample_cost as u64 + if spine { c.spine.map_or(0, |(n, _)| n as u64) } else { 0 };
    let mut left = budget.left();
    let mut drawn = vec![false; draws.len()];
    for (i, d) in draws.iter().enumerate().rev() {
        let r = f64::from(c.extent) * d.drawn.span;
        let cells = box_of(g, d.drawn.x, d.drawn.y, r).map_or(0, |(c0, c1, r0, r1)| (c1 - c0 + 1) * (r1 - r0 + 1));
        let cost = cells as u64 * per_sample.max(1);
        if cost <= left || !drawn.contains(&true) {
            left = left.saturating_sub(cost);
            drawn[i] = true;
        }
    }
    let first_area = c.parts.iter().position(|p| p.area.is_some()).unwrap_or(c.parts.len());
    for (d, _) in draws.iter().zip(&drawn).filter(|(_, on)| **on) {
        if budget.left() == 0 {
            break;
        }
        let mut points = 0;
        let not_spot = |p: &&Part| !matches!(p.shape, Shape::Spot { .. });
        d.strokes(&mut cv, c.parts[..first_area].iter().filter(not_spot), &mut budget, &mut points);
        let mut parts: Vec<Prepared> = c.parts.iter().filter_map(|p| d.prepare(p, &mut budget)).collect();
        d.sample(&mut cv, &mut parts, f64::from(c.extent), &mut budget);
        d.strokes(&mut cv, c.parts[first_area..].iter().filter(not_spot), &mut budget, &mut points);
        d.strokes(&mut cv, c.parts.iter().filter(|p| matches!(p.shape, Shape::Spot { .. })), &mut budget, &mut points);
    }
    if let Some(color) = c.grid {
        let (rgb, a) = channels(color);
        let color = cv.look.fade(rgb, a, 0.);
        let (w, h) = ((g.cols as f64 * g.cw) as f32, (g.rows as f64 * g.ch) as f32);
        let line = |from, to| (Prim::Line { from, to, width: 1., color }, TRAIL_KEY);
        out.extend((0..=g.cols).map(|col| (col as f64 * g.cw) as f32).map(|x| line((x, 0.), (x, h))));
        out.extend((0..=g.rows).map(|row| (row as f64 * g.ch) as f32).map(|y| line((0., y), (w, y))));
    }
    let trail = channels(cv.look.base(c.trail_color));
    emit_trail(&cv, f, trail, out);
    emit(&cv, out);
    RENDER_NODES - budget.left()
}

fn text(g: Grid, col: usize, row: usize, s: String, color: u32) -> Prim {
    let size = (g.cw / f64::from(CELL.0)) as f32;
    Prim::Text { origin: ((col as f64 * g.cw) as f32, (row as f64 * g.ch) as f32), text: s, size, color }
}

/// Runs of glyphs per row: equal keys merge, with up to `GAP` blank cells inside a run as spaces.
fn runs(n: usize, glyph: impl Fn(usize) -> Option<(u8, u32, usize)>, mut emit: impl FnMut(usize, String, u32, usize)) {
    let mut c = 0;
    while c < n {
        let Some((g, color, key)) = glyph(c) else {
            c += 1;
            continue;
        };
        let (start, mut s, mut j) = (c, String::from(g as char), c + 1);
        loop {
            let mut k = j;
            while k < n && k - j < GAP && glyph(k).is_none() {
                k += 1;
            }
            match (k < n).then(|| glyph(k)).flatten() {
                Some((g2, c2, k2)) if c2 == color && k2 == key => {
                    s.extend(std::iter::repeat_n(' ', k - j));
                    s.push(g2 as char);
                    j = k + 1;
                }
                _ => break,
            }
        }
        emit(start, s, color, key);
        c = j;
    }
}

fn emit_trail(cv: &Canvas, f: &Flock, (rgb, alpha): ([f64; 3], f64), out: &mut Vec<(Prim, usize)>) {
    let g = cv.grid;
    let colors: Vec<u32> = (0..TRAIL_LEVELS).map(|l| quantise(cv.look.fade(rgb, alpha * TRAIL_ALPHA * (l + 1) as f64 / TRAIL_LEVELS as f64, 0.))).collect();
    let t = f.time;
    for row in 0..g.rows {
        let glyph = |col: usize| {
            let i = row * g.cols + col;
            let e = f64::from(*f.trail.get(i)?);
            if e < 0.12 || cv.cells[i].flag != NONE {
                return None;
            }
            let twinkle = 0.75 + 0.25 * (t * 5. + hash3(col as f64, row as f64, 3.) * 40.).sin();
            let level = ((e * twinkle * 4. * TRAIL_LEVELS as f64).floor() - 1.).clamp(0., TRAIL_LEVELS as f64 - 1.) as usize;
            Some((if e > 0.6 { b':' } else { b'.' }, colors[level], TRAIL_KEY))
        };
        runs(g.cols, glyph, |col, s, color, key| out.push((text(g, col, row, s, color), key)));
    }
}

fn emit(cv: &Canvas, out: &mut Vec<(Prim, usize)>) {
    let g = cv.grid;
    let key = |b: u8| 3 - usize::from(b);
    let mut texts = Vec::new();
    for row in 0..g.rows {
        let cell = |col: usize| cv.cells[row * g.cols + col];
        let mut c = 0;
        while c < g.cols {
            let first = cell(c);
            if first.flag != SOLID || first.fill & 0xff == 0 {
                c += 1;
                continue;
            }
            let fill = quantise(first.fill);
            let mut end = c + 1;
            while end < g.cols && cell(end).flag == SOLID && quantise(cell(end).fill) == fill && cell(end).bucket == first.bucket {
                end += 1;
            }
            let rect = Rect::new((c as f64 * g.cw + 1.) as f32, (row as f64 * g.ch + 1.) as f32, ((end - c) as f64 * g.cw - 1.) as f32, (g.ch - 1.) as f32);
            out.push((Prim::Rect { rect, radius: 0., paint: Paint::Solid(fill) }, key(first.bucket)));
            c = end;
        }
        let glyph = |col: usize| {
            let k = cell(col);
            (k.flag != NONE && k.glyph != b' ' && k.color & 0xff != 0).then(|| (k.glyph, quantise(k.color), key(k.bucket)))
        };
        runs(g.cols, glyph, |col, s, color, key| texts.push((text(g, col, row, s, color), key)));
    }
    out.extend(texts);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backdrop::Kind;
    use crate::creature_flock::{Poke, STEP};

    fn creature(src: &str) -> Creature {
        match &crate::backdrop_file::parse(src).unwrap().scene.layers.last().unwrap().kind {
            Kind::Creature(c) => (**c).clone(),
            k => panic!("{k:?}"),
        }
    }

    fn drawn(c: &Creature, size: (f64, f64), steps: usize) -> (Vec<(Prim, usize)>, u64, Flock) {
        let mut f = Flock::new(c, 1, size, 0.);
        for _ in 0..steps {
            f.step(c, STEP, &Poke::default());
        }
        let mut out = Vec::new();
        let used = draw(c, &f, &[0xffffffff], 1., &mut out);
        (out, used, f)
    }

    #[test]
    fn the_counter_holds_for_honest_and_hostile_files() {
        for src in [include_str!("../../../fuzz/seeds/backdrop_parse/creature-butterflies"), include_str!("../../../fuzz/seeds/backdrop_parse/creature-koi")] {
            let c = creature(src);
            let (out, used, f) = drawn(&c, (2560., 1440.), 60);
            assert!(out.iter().any(|(p, _)| matches!(p, Prim::Rect { .. })) && out.iter().any(|(p, _)| matches!(p, Prim::Text { .. })));
            assert!(used > 0 && used < RENDER_NODES, "{used}");
            let g = f.grid;
            assert!(out.iter().all(|(p, key)| {
                let b = crate::backdrop::bounds(p);
                *key <= TRAIL_KEY
                    && b.x >= -1.
                    && b.y >= -1.
                    && b.x + b.w <= (g.cols as f64 * g.cw) as f32 + 1.
                    && b.y + b.h <= (g.rows as f64 * g.ch) as f32 + 1.
            }));
        }
        let heavy: String = (1..=15).map(|k| format!("u * {k}")).collect::<Vec<_>>().join(" + ");
        let parts: String = (0..16)
            .map(|i| format!("@part ellipse p{i} {{ size: 3 3; edge: 2; zone: \"{heavy} > 1e9\" dark #fff; zone: \"{heavy} > 2e9\" spot #fff; }}"))
            .collect();
        let c = creature(&format!("@tarn-backdrop {{ name: A; }} @tarn-layer creature {{ density: 4; scale: 3; size: 2.5; extent: 1.5; detail: 2; {parts} }}"));
        let (out, used, _) = drawn(&c, (2560., 1440.), 2);
        assert!(used <= RENDER_NODES && !out.is_empty(), "{used}");
    }

    #[test]
    fn crossing_strokes_pay_for_every_cell_they_cross() {
        let layer = "@tarn-layer creature { max: 64; area: 5000; density: 4; @part strand hair { repeat: 16; segments: 32; path: \"if(i % 2 < 1, -1000, 1000)\" \"if(i % 4 < 2, -1000, 1000)\"; } }";
        let c = creature(&format!("@tarn-backdrop {{ name: A; }} {layer} {layer}"));
        let (_, used, f) = drawn(&c, (2560., 1440.), 2);
        assert!(f.bodies.len() > 8, "{}", f.bodies.len());
        assert_eq!(used, RENDER_NODES, "the strokes stop once the frame's budget is spent");
    }

    #[test]
    fn the_grid_part_fog_and_blank_glyphs_draw_as_declared() {
        let src = |fog: &str, glyphs: &str| {
            format!(
                "@tarn-backdrop {{ name: A; }} @tarn-layer creature {{ grid: #ffffff0f; density: 4; @part ellipse blob {{ size: 0.4 0.4; {fog} ink: lit #ff0000 glyphs(\"{glyphs}\"); }} }}"
            )
        };
        let (out, _, f) = drawn(&creature(&src("", ".")), (800., 600.), 30);
        let g = f.grid;
        let lines: Vec<_> = out.iter().filter(|(p, _)| matches!(p, Prim::Line { .. })).collect();
        assert_eq!(lines.len(), g.cols + g.rows + 2);
        assert!(lines.iter().all(|(p, key)| *key == TRAIL_KEY && matches!(p, Prim::Line { color: 0xffffff0f, .. })));
        let alpha =
            |out: &[(Prim, usize)]| out.iter().filter_map(|(p, _)| if let Prim::Rect { paint: Paint::Solid(c), .. } = p { Some(c & 0xff) } else { None }).max();
        let (faded, _, _) = drawn(&creature(&src("fog: 0.8;", ".")), (800., 600.), 30);
        assert!(alpha(&faded).unwrap() < alpha(&out).unwrap() / 2, "a part's fog replaces the depth fade");
        let (blank, _, _) = drawn(&creature(&src("", " ")), (800., 600.), 30);
        assert!(blank.iter().any(|(p, _)| matches!(p, Prim::Rect { .. })), "{blank:?}");
        let (blank, _, _) = drawn(&creature(&src("", "  .")), (800., 600.), 30);
        assert!(blank.iter().all(|(p, _)| !matches!(p, Prim::Text { text, .. } if text.trim().is_empty())), "a blank glyph is never emitted alone");
    }

    #[test]
    fn glyph_runs_merge_and_keep_short_gaps() {
        let cells = [Some(b'a'), Some(b'b'), None, None, Some(b'c'), None, None, None, None, Some(b'd')];
        let mut got = Vec::new();
        runs(cells.len(), |i| cells[i].map(|g| (g, 1, 0)), |c, s, _, _| got.push((c, s)));
        assert_eq!(got, [(0, "ab  c".to_owned()), (9, "d".to_owned())]);
        let mixed = [(b'a', 1), (b'b', 2)];
        let mut got = Vec::new();
        runs(2, |i| Some((mixed[i].0, mixed[i].1, 0)), |c, s, _, _| got.push((c, s)));
        assert_eq!(got, [(0, "a".to_owned()), (1, "b".to_owned())], "another colour starts a new run");
    }

    #[test]
    fn line_glyphs_follow_the_angle() {
        assert_eq!([0., PI / 4., PI / 2., 3. * PI / 4., PI, -PI / 4.].map(line_glyph), [b'-', b'\\', b'|', b'/', b'-', b'/']);
        assert_eq!(quantise(0x123456ff) & 0xff, 0xff);
        assert_eq!(quantise(0x10203040), quantise(0x11213141));
    }
}
