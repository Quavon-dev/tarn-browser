// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-FileCopyrightText: 2026 drewdi
// SPDX-FileCopyrightText: 2026 Stephen Zhang
// SPDX-License-Identifier: GPL-3.0-or-later AND MIT
//! The flock of a `creature` layer: a seeded simulation stepped at a fixed rate, after the shared
//! world of ascii-animals' `flock.ts`. `backdrop::Stage` keeps it; `creature_paint` draws it.

use std::f64::consts::{PI, TAU};
use std::sync::OnceLock;

use crate::backdrop::{CELL, React};
use crate::creature::{Click, Creature, Facing, Impulse, Mode, Motion, Num, Point, Shape, Steer, Toward};
use crate::formula::{Budget, CREATURE, Env, hash3};

pub const STEP: f64 = 1. / 60.;
pub const MAX_STEPS: usize = 4;
pub const MAX_CELLS: usize = 60_000;
/// Formula steps one layer may run per simulation step; past it the rest keep their state.
pub const STEP_NODES: u64 = 200_000;
const MAX_PELLETS: usize = 60;
const REFERENCE: f64 = 160.;
const TRAIL_CAP: f32 = 1.6;

#[derive(Clone, Debug)]
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }

    fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.next()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Hop {
    from: (f64, f64),
    to: (f64, f64),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Body {
    pub id: u32,
    pub roll: f64,
    pub flip: f64,
    pub variant: f64,
    bias: f64,
    pub depth: f64,
    pub span: f64,
    pub x: f64,
    pub y: f64,
    pub vx: f64,
    pub vy: f64,
    pub heading: f64,
    turn: f64,
    pub phase: f64,
    pub gait: f64,
    pub mode: usize,
    since: f64,
    until: f64,
    weights: [f64; 4],
    aim: Option<f64>,
    hop: Option<Hop>,
    jitter: (f64, f64),
    startled_until: f64,
    alarm: f64,
    strength: f64,
    hunger: f64,
    cost: u64,
    pub spine: Vec<(f64, f64)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pellet {
    id: u32,
    pub x: f64,
    pub y: f64,
    vx: f64,
    vy: f64,
    pub born: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    pub cw: f64,
    pub ch: f64,
    pub cols: usize,
    pub rows: usize,
}

impl Grid {
    pub fn new((w, h): (f64, f64), detail: f32) -> Grid {
        let fit = |cw: f64| ((w / cw).ceil().max(1.), (h / (cw / f64::from(CELL.0) * f64::from(CELL.1))).ceil().max(1.));
        let mut cw = round(w / 124. / f64::from(detail)).clamp(5., 24.);
        let (c, r) = fit(cw);
        if c * r > MAX_CELLS as f64 {
            cw = cw.max((w * h * f64::from(CELL.0) / f64::from(CELL.1) / MAX_CELLS as f64).sqrt().ceil());
        }
        while fit(cw).0 * fit(cw).1 > MAX_CELLS as f64 {
            cw += 1.;
        }
        let (cols, rows) = fit(cw);
        Grid { cw, ch: cw / f64::from(CELL.0) * f64::from(CELL.1), cols: cols as usize, rows: rows as usize }
    }

    pub fn index(&self, x: f64, y: f64) -> Option<usize> {
        let (c, r) = ((x / self.cw).floor(), (y / self.ch).floor());
        (c >= 0. && r >= 0. && c < self.cols as f64 && r < self.rows as f64).then(|| r as usize * self.cols + c as usize)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Poke {
    pub react: React,
    pub reach: f64,
    pub strength: f64,
    pub pointer: Option<(f64, f64)>,
}

/// JavaScript's `Math.round`.
pub(crate) fn round(v: f64) -> f64 {
    (v + 0.5).floor()
}

pub(crate) fn angle_diff(a: f64, b: f64) -> f64 {
    let d = (b - a) % TAU;
    if d > PI {
        d - TAU
    } else if d < -PI {
        d + TAU
    } else {
        d
    }
}

pub(crate) fn value(n: &Num, vars: &[f64], id: u32, budget: &mut Budget) -> f64 {
    n.eval(&mut Env { vars, id, draw: None }, budget).unwrap_or_else(|| 0f64.clamp(n.lo, n.hi))
}

fn drawn_value(n: &Num, vars: &[f64], id: u32, rng: &mut Rng, budget: &mut Budget) -> f64 {
    let mut draw = || rng.next();
    n.eval(&mut Env { vars, id, draw: Some(&mut draw) }, budget).unwrap_or_else(|| 0f64.clamp(n.lo, n.hi))
}

/// The motion properties in force: the mode's where it sets one, else the creature's.
pub(crate) struct Moves<'a> {
    pub steer: Steer,
    pub aim: &'a Num,
    pub pace: &'a Num,
    pub thrust: &'a Num,
    pub drag: &'a Num,
    pub jitter: &'a Num,
    pub push: &'a Point,
    pub face: (Facing, f32),
    pub face_offset: &'a Num,
    pub turn_rate: &'a Num,
    pub phase_rate: &'a Num,
    pub gait_rate: &'a Num,
    pub yaw: &'a Num,
    pub grow: &'a Num,
    pub light: &'a Num,
    pub tilt: &'a Num,
    pub grip: &'a Num,
}

impl<'a> Moves<'a> {
    pub fn of(c: &'a Creature, mode: usize) -> Moves<'a> {
        static DEFAULT: OnceLock<Motion> = OnceLock::new();
        let d = DEFAULT.get_or_init(Motion::creature);
        let m = c.modes.get(mode).map(|m| &m.motion);
        fn pick<'a, T>(m: Option<&'a Motion>, c: &'a Motion, d: &'a Motion, f: impl Fn(&'a Motion) -> Option<&'a T>) -> &'a T {
            m.and_then(&f).or_else(|| f(c)).or_else(|| f(d)).expect("the default motion sets every property")
        }
        let (c, m) = (&c.motion, m);
        Moves {
            steer: *pick(m, c, d, |m| m.steer.as_ref()),
            aim: pick(m, c, d, |m| m.aim.as_ref()),
            pace: pick(m, c, d, |m| m.pace.as_ref()),
            thrust: pick(m, c, d, |m| m.thrust.as_ref()),
            drag: pick(m, c, d, |m| m.drag.as_ref()),
            jitter: pick(m, c, d, |m| m.jitter.as_ref()),
            push: pick(m, c, d, |m| m.push.as_ref()),
            face: *pick(m, c, d, |m| m.face.as_ref()),
            face_offset: pick(m, c, d, |m| m.face_offset.as_ref()),
            turn_rate: pick(m, c, d, |m| m.turn_rate.as_ref()),
            phase_rate: pick(m, c, d, |m| m.phase_rate.as_ref()),
            gait_rate: pick(m, c, d, |m| m.gait_rate.as_ref()),
            yaw: pick(m, c, d, |m| m.yaw.as_ref()),
            grow: pick(m, c, d, |m| m.grow.as_ref()),
            light: pick(m, c, d, |m| m.light.as_ref()),
            tilt: pick(m, c, d, |m| m.tilt.as_ref()),
            grip: pick(m, c, d, |m| m.grip.as_ref()),
        }
    }
}

pub(crate) fn cruise_of(c: &Creature, b: &Body) -> f64 {
    f64::from(c.cruise) * (0.55 + 0.45 * b.depth)
}

/// The creature-context variables of `b`: the built-ins, then named values, then mode weights.
pub(crate) fn fill_vars(c: &Creature, b: &Body, time: f64, dt: f64, cw: f64, vars: &mut Vec<f64>, budget: &mut Budget) {
    vars.clear();
    let (mt, mtime) = if c.modes.is_empty() { (0., 0.) } else { (((time - b.since) / (b.until - b.since).max(1e-9)).clamp(0., 1.), time - b.since) };
    let lift = if b.hop.is_some() { 4. * mt * (1. - mt) } else { 0. };
    let span = b.span.max(1e-6);
    vars.extend([
        time,
        dt,
        f64::from(b.id),
        b.roll,
        b.flip,
        b.variant,
        b.depth,
        b.span,
        cw / span,
        b.vx.hypot(b.vy),
        cruise_of(c, b),
        b.heading,
        b.vy.atan2(b.vx),
        b.turn,
        b.phase,
        b.gait,
        b.mode as f64,
        mt,
        mtime,
        b.alarm,
        b.strength,
        b.hunger,
        lift,
        f64::from(c.grip),
    ]);
    debug_assert_eq!(vars.len(), CREATURE.len());
    vars.extend(std::iter::repeat_n(0., c.named.len()));
    vars.extend(b.weights.iter().take(c.modes.len()));
    for (k, (_, f)) in c.named.iter().enumerate() {
        let v = f.eval(&mut Env { vars, id: b.id, draw: None }, budget).unwrap_or(0.);
        vars[CREATURE.len() + k] = v;
    }
}

pub(crate) struct Drawn {
    pub x: f64,
    pub y: f64,
    pub heading: f64,
    pub span: f64,
    pub spine: Vec<(f64, f64)>,
    pub arc: Vec<f64>,
}

impl Drawn {
    pub fn new(c: &Creature, b: &Body, m: &Moves, vars: &[f64], budget: &mut Budget) -> Drawn {
        let heading = b.heading + value(m.yaw, vars, b.id, budget);
        let span = b.span * value(m.grow, vars, b.id, budget);
        let n = b.spine.len();
        let (mut spine, mut arc) = (Vec::with_capacity(n), Vec::with_capacity(n));
        if n >= 2 {
            let mut wave_vars: Vec<f64> = vars[..CREATURE.len()].to_vec();
            wave_vars.push(0.);
            wave_vars.extend(&vars[CREATURE.len()..]);
            for i in 0..n {
                let s = i as f64 / (n - 1) as f64;
                let (a, z) = (b.spine[i.saturating_sub(1)], b.spine[(i + 1).min(n - 1)]);
                let (tx, ty) = (a.0 - z.0, a.1 - z.1);
                let tl = tx.hypot(ty);
                let (tx, ty) = if tl > 0. { (tx / tl, ty / tl) } else { (0., 0.) };
                wave_vars[CREATURE.len()] = s;
                let off = value(&c.wave, &wave_vars, b.id, budget) * span;
                let p = (b.spine[i].0 - ty * off, b.spine[i].1 + tx * off);
                let step = spine.last().map_or(0., |q: &(f64, f64)| (p.0 - q.0).hypot(p.1 - q.1));
                arc.push(arc.last().copied().unwrap_or(0.) + step);
                spine.push(p);
            }
        }
        let (x, y) = if n >= 2 { spine[n / 2] } else { (b.x, b.y) };
        Drawn { x, y, heading, span, spine, arc }
    }

    /// A point in body coordinates, or in spine coordinates (along 0–1, across × span), in px.
    pub fn point(&self, on_spine: bool, u: f64, v: f64) -> (f64, f64) {
        if on_spine && self.spine.len() >= 2 {
            let n = self.spine.len();
            let total = self.arc[n - 1].max(1e-9);
            let along = u.clamp(0., 1.) * total;
            let mut i = 0;
            while i < n - 2 && self.arc[i + 1] < along {
                i += 1;
            }
            let sl = (self.arc[i + 1] - self.arc[i]).max(1e-9);
            let (a, b) = (self.spine[i], self.spine[i + 1]);
            let (dx, dy) = ((b.0 - a.0) / sl, (b.1 - a.1) / sl);
            let q = along - self.arc[i];
            let across = v * self.span;
            return (a.0 + dx * q - dy * across, a.1 + dy * q + dx * across);
        }
        let (cos, sin) = (self.heading.cos(), self.heading.sin());
        (self.x + (u * cos - v * sin) * self.span, self.y + (u * sin + v * cos) * self.span)
    }
}

#[derive(Clone, Debug)]
pub struct Flock {
    rng: Rng,
    pub time: f64,
    next_id: u32,
    next_pellet: u32,
    pub bodies: Vec<Body>,
    pub pellets: Vec<Pellet>,
    pub trail: Vec<f32>,
    tmp: Vec<f32>,
    pub grid: Grid,
    pub size: (f64, f64),
    base: f64,
}

struct Work {
    budget: Budget,
    vars: Vec<f64>,
}

struct World {
    time: f64,
    dt: f64,
    course: f64,
    stream: f64,
}

impl Flock {
    pub fn new(c: &Creature, seed: u64, size: (f64, f64), time: f64) -> Flock {
        let grid = Grid::new(size, c.detail);
        let cells = grid.cols * grid.rows;
        let mut f = Flock {
            rng: Rng(seed),
            time,
            next_id: 1,
            next_pellet: 0,
            bodies: Vec::new(),
            pellets: Vec::new(),
            trail: vec![0.; cells],
            tmp: vec![0.; cells],
            grid,
            size,
            base: base(size, c.scale),
        };
        f.populate(c, true, &mut Budget::new(STEP_NODES));
        f
    }

    /// Keeps the creatures where they are; the trail starts over when the grid changes.
    pub fn resize(&mut self, c: &Creature, size: (f64, f64)) {
        if size == self.size {
            return;
        }
        self.size = size;
        self.base = base(size, c.scale);
        let grid = Grid::new(size, c.detail);
        if (grid.cols, grid.rows) != (self.grid.cols, self.grid.rows) {
            self.trail = vec![0.; grid.cols * grid.rows];
            self.tmp = self.trail.clone();
        }
        self.grid = grid;
    }

    fn course(&self, c: &Creature) -> f64 {
        match c.direction {
            crate::creature::Direction::Corner => (-self.size.1).atan2(self.size.0),
            crate::creature::Direction::Degrees(d) => -f64::from(d) * PI / 180.,
        }
    }

    fn world(&self, c: &Creature, dt: f64) -> World {
        let (t, course) = (self.time, self.course(c));
        World { time: t, dt, course, stream: course + f64::from(c.sway) * ((t * 0.13).sin() + 0.5 * (t * 0.31 + 1.7).sin()) }
    }

    fn target(&self, c: &Creature) -> usize {
        let shrink = (self.base / f64::from(c.scale) / REFERENCE).powi(2);
        let n = round(self.size.0 * self.size.1 / (f64::from(c.area) * shrink) * f64::from(c.density));
        n.clamp(1., c.max as f64) as usize
    }

    fn depth_of(c: &Creature, roll: f64) -> f64 {
        let far = f64::from(c.farthest);
        far + (1. - far) * roll.powf(f64::from(c.far_bias))
    }

    fn populate(&mut self, c: &Creature, scatter: bool, budget: &mut Budget) {
        let target = self.target(c);
        while self.bodies.len() > target {
            let i = ((self.rng.next() * self.bodies.len() as f64) as usize).min(self.bodies.len() - 1);
            self.bodies.remove(i);
        }
        while self.bodies.len() < target {
            let mut b = self.spawn(c, budget);
            if scatter || self.rng.next() < 0.5 {
                b.x = self.rng.range(0., self.size.0);
                b.y = self.rng.range(0., self.size.1);
                self.enter(c, &mut b, budget);
            }
            let at = self.bodies.iter().position(|o| o.roll > b.roll).unwrap_or(self.bodies.len());
            self.bodies.insert(at, b);
        }
    }

    fn spawn(&mut self, c: &Creature, budget: &mut Budget) -> Body {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        let roll = self.rng.next();
        let depth = Flock::depth_of(c, roll);
        let flip = if self.rng.next() < 0.5 { -1. } else { 1. };
        let clock = |rng: &mut Rng| if c.phase_random { rng.range(0., TAU) } else { 0. };
        let (phase, gait) = (clock(&mut self.rng), clock(&mut self.rng));
        let variant = (hash3(f64::from(id), 7., 3.) * c.variants as f64).floor().min(c.variants as f64 - 1.);
        let mut b = Body { id, roll, flip, variant, depth, span: self.base * depth * f64::from(c.size), phase, gait, ..Body::default() };
        self.reenter(c, &mut b, budget);
        b
    }

    fn reenter(&mut self, c: &Creature, b: &mut Body, budget: &mut Budget) {
        let (w, h, course) = (self.size.0, self.size.1, self.course(c));
        let m = b.span * 0.6;
        let (cos, sin) = (course.cos(), course.sin());
        let (sideways, vertical) = (h * cos.abs(), w * sin.abs());
        if self.rng.next() * (sideways + vertical) < sideways {
            b.x = if cos >= 0. { -m } else { w + m };
            b.y = self.rng.range(0., h);
        } else {
            b.x = self.rng.range(0., w);
            b.y = if sin <= 0. { h + m } else { -m };
        }
        let cruise = cruise_of(c, b);
        b.heading = course;
        (b.vx, b.vy) = (cos * cruise, sin * cruise);
        b.bias = self.rng.range(-1., 1.);
        self.enter(c, b, budget);
    }

    fn enter(&mut self, c: &Creature, b: &mut Body, budget: &mut Budget) {
        b.jitter = (0., 0.);
        b.hop = None;
        b.aim = None;
        if let Some((n, _)) = c.spine {
            let seg = b.span / (n - 1) as f64;
            b.spine = (0..n).map(|k| (b.x - b.heading.cos() * seg * k as f64, b.y - b.heading.sin() * seg * k as f64)).collect();
        }
        if !c.modes.is_empty() {
            b.weights = [0.; 4];
            b.weights[0] = 1.;
            let w = self.world(c, 0.);
            self.enter_mode(c, b, 0, None, &w, budget);
        }
    }

    fn enter_mode(&mut self, c: &Creature, b: &mut Body, m: usize, aim: Option<f64>, w: &World, budget: &mut Budget) {
        let Some(mode) = c.modes.get(m) else { return };
        b.mode = m;
        b.since = w.time;
        b.until = w.time;
        b.aim = aim;
        b.hop = None;
        let mut vars = Vec::new();
        fill_vars(c, b, w.time, w.dt, self.grid.cw, &mut vars, budget);
        let mut duration = drawn_value(&mode.duration, &vars, b.id, &mut self.rng, budget);
        let own = |rng: &mut Rng, budget: &mut Budget, b: &Body| {
            let m = Moves::of(c, b.mode);
            w.stream + b.bias * f64::from(c.spread) + drawn_value(m.aim, &vars, b.id, rng, budget)
        };
        if b.aim.is_none() && mode.motion.aim.as_ref().is_some_and(|a| a.f.draws()) {
            b.aim = Some(own(&mut self.rng, budget, b));
        }
        if let Some((distance, time)) = &mode.hop {
            let distance = drawn_value(distance, &vars, b.id, &mut self.rng, budget) * b.span;
            duration = drawn_value(time, &vars, b.id, &mut self.rng, budget);
            let dir = b.aim.unwrap_or_else(|| own(&mut self.rng, budget, b));
            b.hop = Some(Hop { from: (b.x, b.y), to: (b.x + dir.cos() * distance, b.y + dir.sin() * distance) });
        }
        b.until = w.time + duration.max(STEP);
    }

    fn next_mode(&mut self, c: &Creature, b: &mut Body, w: &World, budget: &mut Budget) {
        let mode: &Mode = &c.modes[b.mode];
        let mut vars = Vec::new();
        fill_vars(c, b, w.time, w.dt, self.grid.cw, &mut vars, budget);
        if let Some(hop) = b.hop {
            (b.x, b.y) = hop.to;
        }
        if let Some((radius, amount)) = &mode.splash {
            let amount = value(amount, &vars, b.id, budget);
            self.stamp(b.x, b.y, f64::from(*radius), amount);
        }
        let next = if mode.next.is_empty() {
            0
        } else {
            let weights: Vec<(usize, f64)> = mode.next.iter().map(|(m, wt)| (*m, drawn_value(wt, &vars, b.id, &mut self.rng, budget).max(0.))).collect();
            let total: f64 = weights.iter().map(|(_, wt)| wt).sum();
            if total <= 0. {
                b.mode
            } else {
                let mut r = self.rng.next() * total;
                weights
                    .iter()
                    .find(|(_, wt)| {
                        r -= wt;
                        r < 0. && *wt > 0.
                    })
                    .or_else(|| weights.iter().rev().find(|(_, wt)| *wt > 0.))
                    .map_or(b.mode, |(m, _)| *m)
            }
        };
        self.enter_mode(c, b, next, None, w, budget);
    }

    fn passed(&self, c: &Creature, b: &Body) -> bool {
        let (w, h, course) = (self.size.0, self.size.1, self.course(c));
        let margin = b.span * f64::from(c.exit_margin);
        let (cos, sin) = (course.cos(), course.sin());
        let out = (cos > 0.05 && b.x > w + margin) || (cos < -0.05 && b.x < -margin) || (sin < -0.05 && b.y < -margin) || (sin > 0.05 && b.y > h + margin);
        out || b.x < -3. * margin || b.x > w + 3. * margin || b.y < -3. * margin || b.y > h + 3. * margin
    }

    fn separate(&self, c: &Creature, i: usize, b: &Body) -> (f64, f64) {
        let (strength, range) = (f64::from(c.separation.0), f64::from(c.separation.1));
        if strength <= 0. {
            return (0., 0.);
        }
        let mut acc = (0., 0.);
        for (j, o) in self.bodies.iter().enumerate() {
            if j == i || (o.depth - b.depth).abs() > 0.18 {
                continue;
            }
            let (ox, oy) = (b.x - o.x, b.y - o.y);
            let d = ox.hypot(oy);
            let r = (b.span + o.span) * range;
            if d < r && d > 1e-3 {
                let k = (1. - d / r) * strength;
                acc.0 += ox / d * k;
                acc.1 += oy / d * k;
            }
        }
        acc
    }

    fn reaction(poke: &Poke, b: &Body, cruise: f64) -> (f64, f64) {
        let Some((px, py)) = poke.pointer else { return (0., 0.) };
        let (dx, dy) = (b.x - px, b.y - py);
        let d = dx.hypot(dy);
        if d >= poke.reach || d < 1e-3 {
            return (0., 0.);
        }
        match poke.react {
            React::Avoid => {
                let k = (1. - d / poke.reach).powi(2) * poke.strength * 600.;
                (dx / d * k, dy / d * k)
            }
            React::Follow if d > 0.3 * b.span => {
                let grip = 2. * poke.strength;
                ((-dx / d * cruise - b.vx) * grip, (-dy / d * cruise - b.vy) * grip)
            }
            _ => (0., 0.),
        }
    }

    fn nearest(&self, c: &Creature, b: &Body) -> Option<(usize, f64)> {
        let seek = f64::from(c.seek);
        if seek <= 0. {
            return None;
        }
        let mut best = None;
        let mut best_d = seek;
        for (i, p) in self.pellets.iter().enumerate() {
            let d = (p.x - b.x).hypot(p.y - b.y);
            if d < best_d {
                best_d = d;
                best = Some(i);
            }
        }
        best.map(|i| (i, 1. - best_d / seek))
    }

    pub fn step(&mut self, c: &Creature, dt: f64, poke: &Poke) {
        self.step_within(c, dt, poke, &mut Budget::new(STEP_NODES));
    }

    /// One step paid from `budget`. A creature whose last update cost more than is left keeps its
    /// state and the cheaper ones after it still move; one whose update runs out midway keeps its
    /// state and waits for a step with more left than it had.
    pub fn step_within(&mut self, c: &Creature, dt: f64, poke: &Poke, budget: &mut Budget) {
        self.time += dt;
        self.populate(c, false, budget);
        for b in &mut self.bodies {
            b.depth = Flock::depth_of(c, b.roll);
            b.span = self.base * b.depth * f64::from(c.size);
        }
        let (drift, t) = ((-dt * 0.8).exp(), self.time);
        for p in &mut self.pellets {
            (p.vx, p.vy) = (p.vx * drift, p.vy * drift);
            (p.x, p.y) = (p.x + p.vx * dt, p.y + p.vy * dt);
        }
        self.pellets.retain(|p| t - p.born <= f64::from(c.food.life));
        let w = self.world(c, dt);
        let mut work = Work { budget: *budget, vars: Vec::new() };
        for i in 0..self.bodies.len() {
            let left = work.budget.left();
            if left < self.bodies[i].cost.max(1) {
                continue;
            }
            let mut b = std::mem::take(&mut self.bodies[i]);
            let kept = b.clone();
            work.budget = Budget::new(left);
            self.update(c, &mut b, i, &w, poke, &mut work);
            self.bodies[i] = if work.budget.short() { Body { cost: left + 1, ..kept } } else { Body { cost: left - work.budget.left(), ..b } };
        }
        *budget = work.budget;
        self.diffuse(c, dt);
    }

    fn update(&mut self, c: &Creature, b: &mut Body, i: usize, w: &World, poke: &Poke, work: &mut Work) {
        let Work { budget, vars } = work;
        let dt = w.dt;
        let meal = self.nearest(c, b);
        b.hunger = meal.map_or(0., |(_, pull)| 0.25 + 0.75 * pull);
        fill_vars(c, b, w.time, dt, self.grid.cw, vars, budget);
        let m = Moves::of(c, b.mode);
        let id = b.id;
        let val = |n: &Num, budget: &mut Budget| value(n, vars, id, budget);
        let cruise = cruise_of(c, b);
        let pace = val(m.pace, budget);
        let dir = match (meal, b.aim) {
            (Some((p, _)), _) => (self.pellets[p].y - b.y).atan2(self.pellets[p].x - b.x),
            (None, Some(a)) => a,
            (None, None) => w.stream + b.bias * f64::from(c.spread) + val(m.aim, budget),
        };
        let before = b.heading;
        let sep = self.separate(c, i, b);
        let poked = Flock::reaction(poke, b, cruise);
        let (hx, hy) = (b.heading.cos(), b.heading.sin());
        let startled = w.time < b.startled_until;
        if let Some(hop) = b.hop {
            let span = (b.until - b.since).max(1e-9);
            let k = ((w.time - b.since) / span).clamp(0., 1.);
            (b.x, b.y) = (hop.from.0 + (hop.to.0 - hop.from.0) * k, hop.from.1 + (hop.to.1 - hop.from.1) * k);
            (b.vx, b.vy) = ((hop.to.0 - hop.from.0) / span, (hop.to.1 - hop.from.1) / span);
        } else if m.steer == Steer::Heading {
            let (ax, ay) = (sep.0 + poked.0, sep.1 + poked.1);
            let want = if ax != 0. || ay != 0. { (dir.sin() * cruise + ay * 0.3).atan2(dir.cos() * cruise + ax * 0.3) } else { dir };
            let turn = val(m.turn_rate, budget) * dt;
            b.heading += angle_diff(b.heading, want).clamp(-turn, turn);
            let speed = cruise * pace;
            (b.vx, b.vy) = (b.heading.cos() * speed, b.heading.sin() * speed);
            (b.x, b.y) = (b.x + b.vx * dt, b.y + b.vy * dt);
        } else {
            let mut acc = (sep.0 + poked.0, sep.1 + poked.1);
            if m.steer == Steer::Velocity {
                let grip = val(m.grip, budget);
                acc.0 += (dir.cos() * cruise * pace - b.vx) * grip;
                acc.1 += (dir.sin() * cruise * pace - b.vy) * grip;
            }
            let kick = dt.sqrt() * 520. * val(m.jitter, budget);
            if kick > 0. {
                b.jitter.0 += -b.jitter.0 * 3. * dt + self.rng.range(-1., 1.) * kick;
                b.jitter.1 += -b.jitter.1 * 3. * dt + self.rng.range(-1., 1.) * kick;
            }
            let thrust = val(m.thrust, budget) * cruise;
            let drag = val(m.drag, budget).max(if m.steer == Steer::Still { 4. } else { 0. });
            let (fwd, right) = (val(&m.push.0, budget), val(&m.push.1, budget));
            acc.0 += b.jitter.0 + hx * (thrust + fwd) - hy * right - drag * b.vx;
            acc.1 += b.jitter.1 + hy * (thrust + fwd) + hx * right - drag * b.vy;
            (b.vx, b.vy) = (b.vx + acc.0 * dt, b.vy + acc.1 * dt);
            let speed = b.vx.hypot(b.vy);
            let cap = cruise * f64::from(c.max_speed) + if startled { 300. } else { 0. };
            if speed > cap {
                (b.vx, b.vy) = (b.vx * cap / speed, b.vy * cap / speed);
            }
            (b.x, b.y) = (b.x + b.vx * dt, b.y + b.vy * dt);
        }
        if m.steer != Steer::Heading {
            let (facing, rate) = m.face;
            let offset = val(m.face_offset, budget);
            let target = match facing {
                Facing::Velocity if b.vx.hypot(b.vy) > 12. => Some(b.vy.atan2(b.vx)),
                Facing::Aim => Some(dir),
                Facing::Course => Some(w.course),
                _ => None,
            };
            if let Some(a) = target {
                let turn = f64::from(rate) * dt;
                b.heading += angle_diff(b.heading, a + offset).clamp(-turn, turn);
            }
        }
        if dt > 0. {
            b.turn += (angle_diff(before, b.heading) / dt - b.turn) * (3. * dt).min(1.);
        }
        if self.passed(c, b) {
            self.reenter(c, b, budget);
        }
        fill_vars(c, b, w.time, dt, self.grid.cw, vars, budget);
        let m = Moves::of(c, b.mode);
        b.phase += value(m.phase_rate, vars, b.id, budget) * dt;
        b.gait += value(m.gait_rate, vars, b.id, budget) * dt;
        b.alarm = (b.alarm - f64::from(c.alarm_fade) * dt).max(0.);
        for (k, mode) in c.modes.iter().enumerate() {
            let target = if k == b.mode { 1. } else { 0. };
            b.weights[k] = match mode.ease {
                Some(ease) => b.weights[k] + (target - b.weights[k]) * (dt * f64::from(ease)).min(1.),
                None => target,
            };
        }
        if !c.modes.is_empty() && w.time >= b.until {
            self.next_mode(c, b, w, budget);
        }
        if let Some((_, limit)) = c.spine {
            follow(b, f64::from(limit));
        }
        self.shed(c, b, vars, budget);
        if let Some((p, _)) = meal
            && let Some(pellet) = self.pellets.get(p).copied()
            && (pellet.x - b.x).hypot(pellet.y - b.y) < b.span * 0.1 + 6.
        {
            self.pellets.retain(|q| q.id != pellet.id);
            self.stamp(pellet.x, pellet.y, 1., 0.7);
        }
    }

    fn shed(&mut self, c: &Creature, b: &Body, vars: &[f64], budget: &mut Budget) {
        if !c.parts.iter().any(|p| matches!(p.shape, Shape::Shed { .. })) {
            return;
        }
        let m = Moves::of(c, b.mode);
        let drawn = Drawn::new(c, b, &m, vars, budget);
        for part in &c.parts {
            let Shape::Shed { at, amount } = &part.shape else { continue };
            if part.when.as_ref().is_some_and(|f| f.eval(&mut Env { vars, id: b.id, draw: None }, budget).unwrap_or(0.) <= 0.) {
                continue;
            }
            let (u, v, amount) = (value(&at.0, vars, b.id, budget), value(&at.1, vars, b.id, budget), value(amount, vars, b.id, budget));
            let sides: &[f64] = if part.mirror { &[-1., 1.] } else { &[1.] };
            for side in sides {
                let (x, y) = drawn.point(part.on_spine, u, v * side);
                self.add(x, y, amount * f64::from(c.trail));
            }
        }
    }

    fn add(&mut self, x: f64, y: f64, amount: f64) {
        if let Some(i) = self.grid.index(x, y) {
            self.trail[i] = (self.trail[i] + amount as f32).min(TRAIL_CAP);
        }
    }

    fn stamp(&mut self, x: f64, y: f64, radius: f64, amount: f64) {
        let g = self.grid;
        let (c0, r0) = ((x / g.cw).floor(), (y / g.ch).floor());
        let (radius, aspect) = (radius.round(), g.ch / g.cw);
        if !(c0.is_finite() && r0.is_finite()) {
            return;
        }
        let mut r = r0 - radius;
        while r <= r0 + radius {
            let mut col = c0 - radius;
            while col <= c0 + radius {
                let d = (col - c0).hypot((r - r0) * aspect);
                if col >= 0. && r >= 0. && col < g.cols as f64 && r < g.rows as f64 && d <= radius + 0.5 {
                    let i = r as usize * g.cols + col as usize;
                    self.trail[i] = (self.trail[i] + (amount * (1. - d / (radius + 1.))) as f32).min(TRAIL_CAP);
                }
                col += 1.;
            }
            r += 1.;
        }
    }

    fn diffuse(&mut self, c: &Creature, dt: f64) {
        let (cols, rows) = (self.grid.cols, self.grid.rows);
        let decay = (-dt * f64::from(c.trail_fade)).exp() as f32;
        let e = &self.trail;
        for r in 0..rows {
            for col in 0..cols {
                let i = r * cols + col;
                let l = if col > 0 { e[i - 1] } else { e[i] };
                let rt = if col + 1 < cols { e[i + 1] } else { e[i] };
                let u = if r > 0 { e[i - cols] } else { e[i] };
                let d = if r + 1 < rows { e[i + cols] } else { e[i] };
                self.tmp[i] = (e[i] * 4. + l + rt + u + d) * 0.125 * decay;
            }
        }
        std::mem::swap(&mut self.trail, &mut self.tmp);
    }

    pub fn click(&mut self, c: &Creature, poke: &Poke, at: (f64, f64)) {
        if c.click == Click::Food {
            for _ in 0..c.food.pellets {
                let a = self.rng.range(0., TAU);
                let r = f64::from(c.food.spread) * self.rng.next().sqrt();
                let (s1, s2) = (self.rng.range(4., 14.), self.rng.range(4., 14.));
                let p = Pellet { id: self.next_pellet, x: at.0 + a.cos() * r, y: at.1 + a.sin() * r, vx: a.cos() * s1, vy: a.sin() * s2, born: self.time };
                self.next_pellet = self.next_pellet.wrapping_add(1);
                self.pellets.push(p);
                self.stamp(p.x, p.y, 1., 0.5);
            }
            let over = self.pellets.len().saturating_sub(MAX_PELLETS);
            self.pellets.drain(..over);
            return;
        }
        if poke.react == React::None {
            return;
        }
        self.stamp(at.0, at.1, 6., 1.4);
        if poke.react != React::Scatter {
            return;
        }
        let w = self.world(c, 0.);
        let mut work = Work { budget: Budget::new(STEP_NODES), vars: Vec::new() };
        for i in 0..self.bodies.len() {
            let mut b = std::mem::take(&mut self.bodies[i]);
            self.startle(c, &mut b, (poke, at), &w, &mut work);
            self.bodies[i] = b;
        }
    }

    fn startle(&mut self, c: &Creature, b: &mut Body, (poke, at): (&Poke, (f64, f64)), w: &World, work: &mut Work) {
        let Work { budget, vars } = work;
        let (dx, dy) = (b.x - at.0, b.y - at.1);
        let d = dx.hypot(dy);
        let d = if d > 0. { d } else { 1. };
        if d > poke.reach {
            return;
        }
        let strength = 1. - d / poke.reach;
        let k = strength * b.depth * poke.strength / 0.5;
        match c.startle.impulse {
            Impulse::Push => (b.vx, b.vy) = (b.vx + dx / d * k * 420., b.vy + dy / d * k * 420.),
            Impulse::Ahead => (b.vx, b.vy) = (b.vx + b.heading.cos() * k * 260., b.vy + b.heading.sin() * k * 260.),
            Impulse::None => {}
        }
        (b.alarm, b.strength) = (1., strength);
        fill_vars(c, b, w.time, 0., self.grid.cw, vars, budget);
        b.startled_until = w.time + drawn_value(&c.startle_time, vars, b.id, &mut self.rng, budget);
        if c.startle.resync {
            b.phase = (b.phase / TAU).floor() * TAU + TAU;
        }
        if let Some((mode, toward)) = c.startle.mode {
            let aim = match toward {
                Toward::Away => dy.atan2(dx),
                Toward::Ahead => b.heading,
                Toward::Course => w.stream + b.bias * f64::from(c.spread),
            };
            self.enter_mode(c, b, mode, Some(aim), w, budget);
        }
    }
}

fn base(size: (f64, f64), scale: f32) -> f64 {
    (size.0.min(size.1) * 0.2).clamp(80., 190.) * f64::from(scale)
}

fn follow(b: &mut Body, limit: f64) {
    let n = b.spine.len();
    if n < 2 {
        return;
    }
    let seg = b.span / (n - 1) as f64;
    b.spine[0] = (b.x, b.y);
    let mut prev = b.heading + PI;
    for i in 1..n {
        let (p, q) = (b.spine[i - 1], b.spine[i]);
        let a = prev + angle_diff(prev, (q.1 - p.1).atan2(q.0 - p.0)).clamp(-limit, limit);
        b.spine[i] = (p.0 + a.cos() * seg, p.1 + a.sin() * seg);
        prev = a;
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::backdrop::Kind;
    use crate::backdrop_file::parse;

    pub(crate) fn creature(src: &str) -> Creature {
        match &parse(src).unwrap().scene.layers.last().unwrap().kind {
            Kind::Creature(c) => (**c).clone(),
            k => panic!("{k:?}"),
        }
    }

    const BUTTERFLIES: &str = include_str!("../../../fuzz/seeds/backdrop_parse/creature-butterflies");
    const KOI: &str = include_str!("../../../fuzz/seeds/backdrop_parse/creature-koi");
    const SIZE: (f64, f64) = (1440., 900.);

    fn run(c: &Creature, seed: u64, steps: usize) -> Flock {
        let mut f = Flock::new(c, seed, SIZE, 0.);
        for _ in 0..steps {
            f.step(c, STEP, &Poke::default());
        }
        f
    }

    pub(crate) fn heavy_layer() -> String {
        let heavy = (1..=16).map(|k| format!("t * {k}")).collect::<Vec<_>>().join(" + ");
        let named: String = (b'a'..b'y').map(|i| format!("--v{}: \"{heavy}\"; ", i as char)).collect();
        format!("@tarn-layer creature {{ max: 64; area: 5000; density: 4; {named} @part ellipse b {{ size: 0.4 0.4; }} }}")
    }

    #[test]
    fn a_creature_the_budget_cannot_pay_keeps_its_state() {
        let src = format!("@tarn-backdrop {{ name: A; }} {}", heavy_layer());
        assert!(parse(&src).unwrap().warnings.is_empty());
        let c = creature(&src);
        let mut f = Flock::new(&c, 1, SIZE, 0.);
        f.step_within(&c, STEP, &Poke::default(), &mut Budget::new(u64::MAX));
        let first = f.bodies[0].cost;
        assert!(first > 1000 && f.bodies.len() > 8, "{first}");
        let before = f.bodies.clone();
        f.bodies[1].cost = 0;
        f.step_within(&c, STEP, &Poke::default(), &mut Budget::new(first + first / 2));
        let place = |b: &Body| (b.x, b.y, b.heading, b.phase);
        assert_ne!(place(&f.bodies[0]), place(&before[0]));
        assert!(f.bodies[1..].iter().zip(&before[1..]).all(|(a, b)| place(a) == place(b)), "the creature that ran out and those after it stay put");
        assert!(f.bodies[1].cost > 1, "the one that ran out waits for a step with more left");
        f.step_within(&c, STEP, &Poke::default(), &mut Budget::new(first * 3));
        assert_ne!(place(&f.bodies[2]), place(&before[2]), "the next step moves those after it again");
    }

    #[test]
    fn entering_creatures_pay_from_the_step_budget() {
        let c = creature(BUTTERFLIES);
        let mut f = Flock::new(&c, 1, SIZE, 0.);
        let n = f.bodies.len();
        f.resize(&c, (SIZE.0 * 2., SIZE.1 * 2.));
        let mut budget = Budget::new(STEP_NODES);
        f.populate(&c, false, &mut budget);
        assert!(f.bodies.len() > n && budget.left() < STEP_NODES);
    }

    #[test]
    fn the_population_follows_the_screen_and_stays_far_to_near() {
        let c = creature(BUTTERFLIES);
        let f = run(&c, 1, 30);
        assert_eq!(f.bodies.len(), f.target(&c));
        assert!(f.bodies.len() > 10 && f.bodies.len() <= 64, "{}", f.bodies.len());
        assert!(f.bodies.windows(2).all(|w| w[0].roll <= w[1].roll), "far first");
        let mut small = f.clone();
        small.resize(&c, (400., 300.));
        small.step(&c, STEP, &Poke::default());
        assert!(small.bodies.len() < f.bodies.len());
        let huge = Grid::new((1e7, 1e7), 1.);
        assert!(huge.cols * huge.rows <= MAX_CELLS);
    }

    #[test]
    fn runs_repeat_and_seeds_differ() {
        for src in [BUTTERFLIES, KOI] {
            let c = creature(src);
            assert_eq!(run(&c, 7, 120).bodies, run(&c, 7, 120).bodies);
            assert_ne!(run(&c, 7, 120).bodies, run(&c, 8, 120).bodies);
        }
    }

    #[test]
    fn creatures_travel_the_course_and_come_back_upstream() {
        let c = creature(BUTTERFLIES);
        let mut f = run(&c, 3, 1);
        let before: Vec<(u32, f64, f64)> = f.bodies.iter().map(|b| (b.id, b.x, b.y)).collect();
        for _ in 0..120 {
            f.step(&c, STEP, &Poke::default());
        }
        let moved = before.iter().filter(|(id, x, y)| f.bodies.iter().any(|b| b.id == *id && b.x > *x && b.y < *y)).count();
        assert!(moved * 2 > before.len(), "most head up and right at 49°: {moved} of {}", before.len());
        let mut f = run(&c, 3, 1);
        f.bodies[0].x = SIZE.0 + 3. * f.bodies[0].span;
        f.step(&c, STEP, &Poke::default());
        let b = &f.bodies[0];
        assert!(b.x < 0. || b.y > SIZE.1, "re-entered upstream at ({}, {})", b.x, b.y);
    }

    #[test]
    fn a_startle_pushes_away_and_fades() {
        let c = creature(BUTTERFLIES);
        let mut f = run(&c, 5, 10);
        let poke = Poke { react: React::Scatter, reach: 240., strength: 0.5, pointer: None };
        let (i, b) = f.bodies.iter().enumerate().max_by(|a, b| a.1.depth.total_cmp(&b.1.depth)).unwrap();
        let at = (b.x - 30., b.y);
        let vx = b.vx;
        f.click(&c, &poke, at);
        assert!(f.bodies[i].vx > vx + 100., "pushed away from the click");
        assert_eq!((f.bodies[i].alarm, f.bodies[i].mode), (1., 0), "the glide ends");
        for _ in 0..240 {
            f.step(&c, STEP, &Poke::default());
        }
        assert!(f.bodies.iter().all(|b| b.alarm == 0.));
        assert!(f.trail.iter().any(|e| *e > 0.), "the click and the wings left a trail");
    }

    #[test]
    fn koi_follow_their_spine_and_eat_the_food() {
        let c = creature(KOI);
        let mut f = run(&c, 2, 10);
        let b = &f.bodies[0];
        let seg = b.span / 13.;
        assert!(b.spine.windows(2).all(|w| ((w[0].0 - w[1].0).hypot(w[0].1 - w[1].1) - seg).abs() < 1e-6));
        let head = (f.bodies[0].x + f.bodies[0].vx * 0.3, f.bodies[0].y + f.bodies[0].vy * 0.3);
        f.click(&c, &Poke::default(), head);
        assert_eq!(f.pellets.len(), 9);
        for _ in 0..600 {
            f.step(&c, STEP, &Poke::default());
        }
        assert!(f.pellets.len() < 9, "some were eaten");
        for _ in 0..14 * 60 {
            f.step(&c, STEP, &Poke::default());
        }
        assert!(f.pellets.is_empty(), "the rest dissolve");
    }

    #[test]
    fn modes_switch_and_hops_land_exactly() {
        let src = r#"@tarn-backdrop { name: A; } @tarn-layer creature { steer: still; max: 3;
            @mode sit { duration: 0.2; next: leap; }
            @mode leap { hop: 2 0.3; next: sit; }
            @part ellipse b { size: 0.2 0.1; } }"#;
        let c = creature(src);
        let mut f = Flock::new(&c, 4, SIZE, 0.);
        let mut seen = [false; 2];
        let mut landed = 0;
        for _ in 0..200 {
            let before = f.bodies[0].clone();
            f.step(&c, STEP, &Poke::default());
            let b = &f.bodies[0];
            seen[b.mode] = true;
            if before.mode == 1 && b.mode == 0 && b.id == before.id {
                let hop = before.hop.unwrap();
                let d = (hop.to.0 - hop.from.0).hypot(hop.to.1 - hop.from.1);
                assert!((d - 2. * b.span).abs() < 1e-6);
                landed += 1;
            }
        }
        assert!(seen == [true, true] && landed > 0);
    }

    #[test]
    fn pointer_reactions_reach_only_nearby_creatures() {
        let c = creature(BUTTERFLIES);
        let f = run(&c, 6, 30);
        let near = (f.bodies[f.bodies.len() - 1].x + 20., f.bodies[f.bodies.len() - 1].y);
        let poke = Poke { react: React::Avoid, reach: 200., strength: 1., pointer: Some(near) };
        let (mut a, mut b) = (f.clone(), f.clone());
        for _ in 0..20 {
            a.step(&c, STEP, &Poke::default());
            b.step(&c, STEP, &poke);
        }
        let mut changed = 0;
        for (x, y) in a.bodies.iter().zip(&b.bodies) {
            let d0 = (f.bodies.iter().find(|o| o.id == x.id).map_or(1e9, |o| (o.x - near.0).hypot(o.y - near.1))).min(1e9);
            if (x.x - y.x).abs() > 1e-6 {
                changed += 1;
                assert!(d0 < 200. + 60., "only within reach: {d0}");
            }
        }
        assert!(changed > 0);
    }
}
