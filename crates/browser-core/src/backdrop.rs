// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Backdrops: up to four declarative layers drawn behind the start card, rendered here into a few
//! primitives every shell can paint. Pure and deterministic; untrusted files are read by
//! `backdrop_file`. Rules and limits: `docs/themes.md`, threat model S29.

use std::f32::consts::TAU;

use crate::creature::{Click, Creature};
use crate::creature_flock::{Flock, MAX_STEPS, Poke, STEP, STEP_NODES};
use crate::effects::STILL;
use crate::fog;
use crate::formula::Budget;
use crate::theme::{Fog, Tokens};

pub const MAX_LAYERS: usize = 4;
pub const MAX_PRIMS: usize = 6000;
pub const MAX_COLORS: usize = 4;
pub const CARD_PAD: f32 = 24.;
pub const CARD_DIM: f32 = 0.3;
pub const SCRIM: f32 = 0.5;
pub const FOG_STRENGTH: f32 = 0.5;
pub const SCRIM_FEATHER: f32 = 40.;
const FEATHER_STEPS: usize = 20;
/// Advance and line height of the monospace text prims, per pixel of font size.
pub const CELL: (f32, f32) = (0.602, 1.1);
pub const FOG_SIZE: f32 = 10.;
const SCATTER: f32 = 1.5;
const WARM_STEPS: usize = 240;
const WARM_NODES: u64 = 10 * STEP_NODES;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }

    fn pad(self, by: f32) -> Rect {
        Rect { x: self.x - by, y: self.y - by, w: self.w + 2. * by, h: self.h + 2. * by }
    }

    fn is_empty(self) -> bool {
        !(self.w > 0. && self.h > 0.)
    }

    fn intersects(self, o: Rect) -> bool {
        self.x < o.x + o.w && o.x < self.x + self.w && self.y < o.y + o.h && o.y < self.y + self.h
    }

    fn contains(self, o: Rect) -> bool {
        self.x <= o.x && self.y <= o.y && self.x + self.w >= o.x + o.w && self.y + self.h >= o.y + o.h
    }
}

/// Colours are `0xRRGGBBAA`. `Linear` runs at `angle` degrees as CSS does; `Radial` runs from the
/// prim's centre to its edge (a rect's half diagonal).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Paint {
    Solid(u32),
    Linear { angle: f32, from: u32, to: u32 },
    Radial { inner: u32, outer: u32 },
}

/// What the shells paint, in order. `Text` is one line of monospace text at `size` pixels with its
/// top-left at `origin`; `Scrim` is filled with the shell's page colour at `alpha` and fades out over
/// `feather` past its edge.
#[derive(Clone, Debug, PartialEq)]
pub enum Prim {
    Rect { rect: Rect, radius: f32, paint: Paint },
    Circle { center: (f32, f32), radius: f32, paint: Paint },
    Line { from: (f32, f32), to: (f32, f32), width: f32, color: u32 },
    Text { origin: (f32, f32), text: String, size: f32, color: u32 },
    Scrim { rect: Rect, radius: f32, alpha: f32, feather: f32 },
}

/// The pointer over the start page backdrop, in memory only.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Input {
    pub pointer: Option<(f32, f32)>,
    /// Where the latest click or tap was, and how many seconds ago.
    pub click: Option<((f32, f32), f32)>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum React {
    #[default]
    None,
    Avoid,
    Follow,
    Scatter,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GradientKind {
    #[default]
    Linear,
    Radial,
    Conic,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shape {
    #[default]
    Dot,
    Star,
    Square,
    Line,
    Glyph,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Flow {
    Fall,
    Rise,
    #[default]
    Drift,
    Twinkle,
    Orbit,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GridKind {
    #[default]
    Flat,
    Perspective,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SpriteStyle {
    #[default]
    Ascii,
    Tiles,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Motion {
    Walk,
    #[default]
    Float,
    Bounce,
    Orbit,
    Flutter,
    Still,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Gradient { kind: GradientKind, angle: f32 },
    Particles { shape: Shape, glyph: char, count: usize, size: (f32, f32), flow: Flow, angle: Option<f32> },
    Waves { count: usize, amplitude: f32, thickness: f32 },
    Blobs { count: usize, softness: f32, size: f32 },
    Grid { kind: GridKind, spacing: f32 },
    Glyphs { chars: String, density: f32 },
    Sprite(Sprite),
    Creature(Box<Creature>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sprite {
    pub frames: Vec<Vec<String>>,
    pub style: SpriteStyle,
    pub tile: f32,
    pub frame_rate: f32,
    pub motion: Motion,
    /// Where a still sprite sits, as fractions of the width and height.
    pub position: (f32, f32),
    pub count: usize,
    pub depth: usize,
    pub scale: f32,
}

impl Default for Sprite {
    fn default() -> Sprite {
        Sprite {
            frames: Vec::new(),
            style: SpriteStyle::Ascii,
            tile: 6.,
            frame_rate: 6.,
            motion: Motion::Float,
            position: (0.5, 0.5),
            count: 1,
            depth: 1,
            scale: 1.,
        }
    }
}

impl Kind {
    pub const NAMES: [&str; 8] = ["gradient", "particles", "waves", "blobs", "grid", "glyphs", "sprite", "creature"];

    /// The layer type named `name`, with its defaults.
    pub fn named(name: &str) -> Option<Kind> {
        Some(match name.to_ascii_lowercase().as_str() {
            "gradient" => Kind::Gradient { kind: GradientKind::Linear, angle: 180. },
            "particles" => Kind::Particles { shape: Shape::Dot, glyph: '*', count: 80, size: (1., 3.), flow: Flow::Drift, angle: None },
            "waves" => Kind::Waves { count: 3, amplitude: 50., thickness: 2. },
            "blobs" => Kind::Blobs { count: 4, softness: 60., size: 50. },
            "grid" => Kind::Grid { kind: GridKind::Flat, spacing: 24. },
            "glyphs" => Kind::Glyphs { chars: String::from_utf8_lossy(fog::RAMP).into_owned(), density: 50. },
            "sprite" => Kind::Sprite(Sprite::default()),
            "creature" => Kind::Creature(Box::default()),
            _ => return None,
        })
    }
}

/// One layer. Percentages are kept as written (0–100); `colors` empty means the theme's fog colours.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub kind: Kind,
    pub opacity: f32,
    pub speed: f32,
    pub colors: Vec<u32>,
    pub react: React,
    pub reach: f32,
    pub strength: f32,
    /// Whether the start card dims it; only today's fog, which thins around the card itself, is not.
    pub dims: bool,
}

impl Layer {
    pub fn new(kind: Kind) -> Layer {
        Layer { kind, opacity: 100., speed: 50., colors: Vec::new(), react: React::None, reach: 30., strength: 50., dims: true }
    }

    /// Whether it takes the pointer or clicks: a reaction, or a creature layer that takes clicks as food.
    pub fn reacts(&self) -> bool {
        self.react != React::None || matches!(&self.kind, Kind::Creature(c) if c.click == Click::Food)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    pub layers: Vec<Layer>,
}

impl Scene {
    /// Today's fog from a theme's fog colours and mode.
    pub fn fog(tokens: &Tokens) -> Scene {
        let speed = match tokens.fog_mode {
            Fog::Off => return Scene::default(),
            Fog::On => 50.,
            Fog::Still => 0.,
        };
        let mut layer = Layer::new(Kind::named("glyphs").expect("a layer type"));
        layer.speed = speed;
        layer.colors = tokens.fog.to_vec();
        layer.dims = false;
        Scene { layers: vec![layer] }
    }

    /// This scene with the theme's fog colours in every layer that names none.
    pub fn with_theme(mut self, tokens: &Tokens) -> Scene {
        for layer in self.layers.iter_mut().filter(|l| l.colors.is_empty()) {
            layer.colors = tokens.fog.to_vec();
        }
        self
    }

    /// The colour most of it shows: its gradients over the page. The other layers are sparse.
    pub fn ground(&self, tokens: &Tokens) -> u32 {
        let gradients = self.layers.iter().filter(|l| matches!(l.kind, Kind::Gradient { .. }));
        gradients.fold(tokens.page | 0xff, |ground, layer| {
            let colors = if layer.colors.is_empty() { &tokens.fog[..] } else { &layer.colors[..] };
            let n = colors.len() as u32;
            let mean = (0..4).fold(0, |out, i| out | (colors.iter().map(|c| c >> (i * 8) & 0xff).sum::<u32>() / n) << (i * 8));
            crate::theme::over(fade(mean, layer.opacity / 100.), ground)
        })
    }

    /// What names standing on it are written in: the theme's text while that reads on every colour
    /// of its gradients, else the ink that reads best where it reads worst.
    pub fn ink(&self, tokens: &Tokens) -> u32 {
        self.ink_over(tokens, vec![tokens.page | 0xff])
    }

    /// `ink` where a phone lays the accent beneath the scene.
    pub fn ink_on_wash(&self, tokens: &Tokens) -> u32 {
        self.ink_over(tokens, tokens.washed())
    }

    fn ink_over(&self, tokens: &Tokens, beneath: Vec<u32>) -> u32 {
        let grounds = self.layers.iter().filter(|l| matches!(l.kind, Kind::Gradient { .. })).fold(beneath, |below, layer| {
            let colors = if layer.colors.is_empty() { &tokens.fog[..] } else { &layer.colors[..] };
            colors.iter().flat_map(|c| below.iter().map(|b| crate::theme::over(fade(*c, layer.opacity / 100.), *b))).collect()
        });
        let worst = |c: u32| grounds.iter().map(|g| crate::theme::contrast(c, *g)).fold(f32::MAX, f32::min);
        let own = tokens.text;
        if worst(own) >= 4.5 {
            own
        } else {
            [own, Tokens::DARK.text, Tokens::LIGHT.text].into_iter().max_by(|a, b| worst(*a).total_cmp(&worst(*b))).unwrap_or(own)
        }
    }

    /// Every colour drawn in it; what shows lies between these and the page.
    pub fn colours(&self, tokens: &Tokens) -> Vec<u32> {
        self.layers.iter().flat_map(|l| if l.colors.is_empty() { &tokens.fog[..] } else { &l.colors[..] }).copied().collect()
    }

    pub fn reacts(&self) -> bool {
        self.layers.iter().any(Layer::reacts)
    }

    /// Whether shells give it the pointer and taps: it reacts, and motion is not reduced, which draws one still frame.
    pub fn takes_input(&self, reduce: bool) -> bool {
        !reduce && self.reacts()
    }

    pub fn strength(&self) -> f32 {
        let todays_fog = !self.layers.is_empty() && self.layers.iter().all(|l| !l.dims);
        if todays_fog { FOG_STRENGTH } else { 1. }
    }

    /// Whether frames change over time, so shells keep redrawing.
    pub fn moves(&self) -> bool {
        self.reacts() || self.layers.iter().any(|l| l.speed > 0.)
    }

    /// Whether it is a picture of its own size standing in one place, for the room the page leaves
    /// free; any other scene fills what it is given.
    pub fn stands(&self) -> bool {
        self.layers.iter().all(|l| matches!(&l.kind, Kind::Sprite(s) if s.motion == Motion::Still))
    }

    /// How often shells redraw a moving scene: glyphs keep today's fog frame rate.
    pub fn period(&self) -> std::time::Duration {
        let glyphs_only = self.layers.iter().all(|l| matches!(l.kind, Kind::Glyphs { .. }));
        std::time::Duration::from_secs_f32(if glyphs_only { fog::FRAME } else { 1. / crate::effects::FPS })
    }
}

/// A stable pseudo-random value in 0..1 for item `i` and salt `k`.
fn hash(i: u32, k: u32) -> f32 {
    let mut h = i.wrapping_mul(0x9e37_79b9) ^ k.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    (h & 0xffff) as f32 / 65_535.
}

fn alpha_of(c: u32) -> f32 {
    (c & 0xff) as f32 / 255.
}

fn fade(c: u32, k: f32) -> u32 {
    (c & !0xff) | ((alpha_of(c) * k.clamp(0., 1.) * 255.).round() as u32)
}

fn mix(a: u32, b: u32, k: f32) -> u32 {
    let k = k.clamp(0., 1.);
    (0..4).fold(0, |out, i| {
        let (x, y) = (((a >> (i * 8)) & 0xff) as f32, ((b >> (i * 8)) & 0xff) as f32);
        out | (((x + (y - x) * k).round() as u32) << (i * 8))
    })
}

/// The palette's colour at `phase`, blending through its colours in a loop.
fn cycle(palette: &[u32], phase: f32) -> u32 {
    let n = palette.len();
    let at = phase.rem_euclid(1.) * n as f32;
    let i = at as usize % n;
    mix(palette[i], palette[(i + 1) % n], at.fract())
}

fn fade_paint(paint: Paint, k: f32) -> Paint {
    match paint {
        Paint::Solid(c) => Paint::Solid(fade(c, k)),
        Paint::Linear { angle, from, to } => Paint::Linear { angle, from: fade(from, k), to: fade(to, k) },
        Paint::Radial { inner, outer } => Paint::Radial { inner: fade(inner, k), outer: fade(outer, k) },
    }
}

pub fn dim(prim: Prim, k: f32) -> Prim {
    match prim {
        Prim::Rect { rect, radius, paint } => Prim::Rect { rect, radius, paint: fade_paint(paint, k) },
        Prim::Circle { center, radius, paint } => Prim::Circle { center, radius, paint: fade_paint(paint, k) },
        Prim::Line { from, to, width, color } => Prim::Line { from, to, width, color: fade(color, k) },
        Prim::Text { origin, text, size, color } => Prim::Text { origin, text, size, color: fade(color, k) },
        scrim @ Prim::Scrim { .. } => scrim,
    }
}

/// `out` with what overlaps `guard` dimmed, before the budget so its splits are counted.
fn guarded(out: Vec<(Prim, usize)>, dims: bool, card: Rect, guard: Rect, covered: &mut bool) -> Vec<(Prim, usize)> {
    if !dims || card.is_empty() {
        return out;
    }
    let mut kept = Vec::with_capacity(out.len());
    for (p, key) in out {
        let b = bounds(&p);
        if !b.intersects(guard) || b.contains(guard) {
            *covered |= b.intersects(guard);
            kept.push((p, key));
            continue;
        }
        *covered = true;
        match p {
            Prim::Line { from, to, width, color } if from.0 == to.0 || from.1 == to.1 => {
                kept.extend(split_line(from, to, width, color, guard).into_iter().map(|p| (p, key)));
            }
            p => kept.push((dim(p, CARD_DIM), key)),
        }
    }
    kept
}

/// An axis-aligned line crossing `guard`, dimmed only where it runs through it.
fn split_line(from: (f32, f32), to: (f32, f32), width: f32, color: u32, guard: Rect) -> Vec<Prim> {
    let vertical = from.0 == to.0;
    let (a, b) = if vertical { (from.1.min(to.1), from.1.max(to.1)) } else { (from.0.min(to.0), from.0.max(to.0)) };
    let (lo, hi) = if vertical { (guard.y, guard.y + guard.h) } else { (guard.x, guard.x + guard.w) };
    let (lo, hi) = (lo - width / 2., hi + width / 2.);
    let at = |v: f32| if vertical { (from.0, v) } else { (v, from.1) };
    let piece = |s: f32, e: f32, color: u32| Prim::Line { from: at(s), to: at(e), width, color };
    let (s, e) = (a.max(lo), b.min(hi));
    [(a < lo).then(|| piece(a, lo.min(b), color)), (s < e).then(|| piece(s, e, fade(color, CARD_DIM))), (b > hi).then(|| piece(hi.max(a), b, color))]
        .into_iter()
        .flatten()
        .collect()
}

/// The box a prim may paint in.
pub fn bounds(prim: &Prim) -> Rect {
    match prim {
        Prim::Rect { rect, .. } => *rect,
        Prim::Scrim { rect, feather, .. } => rect.pad(*feather),
        Prim::Circle { center, radius, .. } => Rect::new(center.0 - radius, center.1 - radius, 2. * radius, 2. * radius),
        Prim::Line { from, to, width, .. } => {
            let (x, y) = (from.0.min(to.0) - width / 2., from.1.min(to.1) - width / 2.);
            Rect::new(x, y, (from.0 - to.0).abs() + width, (from.1 - to.1).abs() + width)
        }
        Prim::Text { origin, text, size, .. } => Rect::new(origin.0, origin.1, text.len() as f32 * size * CELL.0, size * CELL.1),
    }
}

/// The strongest alpha a prim paints with, 0..1.
pub fn alpha(prim: &Prim) -> f32 {
    let paint = |p: &Paint| match *p {
        Paint::Solid(c) => alpha_of(c),
        Paint::Linear { from, to, .. } => alpha_of(from).max(alpha_of(to)),
        Paint::Radial { inner, outer } => alpha_of(inner).max(alpha_of(outer)),
    };
    match prim {
        Prim::Rect { paint: p, .. } | Prim::Circle { paint: p, .. } => paint(p),
        Prim::Line { color, .. } | Prim::Text { color, .. } => alpha_of(*color),
        Prim::Scrim { alpha, .. } => *alpha,
    }
}

/// A feathered scrim as nested fills, outermost first, for a shell that cannot blur: where each
/// one is laid over the next, together they dim `rect` by at least `alpha` and fade out over
/// `feather`. The innermost fill is sized as if the canvas truncated every alpha to 8 bits, so
/// `rect` is never dimmed less than `alpha`.
pub fn feather_steps(rect: Rect, radius: f32, alpha: f32, feather: f32) -> impl Iterator<Item = (Rect, f32, f32)> {
    let strength = |j: usize| {
        let t = 1. - j as f32 / (FEATHER_STEPS + 1) as f32;
        alpha * t * t * (3. - 2. * t)
    };
    let outer: Vec<(Rect, f32, f32)> = (1..=FEATHER_STEPS)
        .rev()
        .map(|j| {
            let pad = feather * j as f32 / FEATHER_STEPS as f32;
            let beyond = if j == FEATHER_STEPS { 0. } else { strength(j + 1) };
            (rect.pad(pad), radius + pad, 1. - (1. - strength(j)) / (1. - beyond))
        })
        .collect();
    let kept: f32 = outer.iter().map(|(.., a)| 1. - (a * 255.).floor() / 255.).product();
    let inner = ((1. - (1. - alpha) / kept) * 255.).ceil() / 255.;
    outer.into_iter().chain(std::iter::once((rect, radius, inner.clamp(0., 1.))))
}

fn distance(a: (f32, f32), b: (f32, f32)) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

fn push(p: (f32, f32), from: (f32, f32), reach: f32, strength: f32) -> (f32, f32) {
    let d = distance(p, from);
    if d >= reach {
        return p;
    }
    let (dx, dy) = if d < 1e-3 { (1., 0.) } else { ((p.0 - from.0) / d, (p.1 - from.1) / d) };
    let by = (1. - d / reach).powi(2) * reach * strength;
    (p.0 + dx * by, p.1 + dy * by)
}

/// Where a point at `p` is drawn once the layer reacts to `input`; `reach` in pixels.
pub fn displace(p: (f32, f32), react: React, reach: f32, strength: f32, input: &Input) -> (f32, f32) {
    match (react, input.pointer, input.click) {
        (React::Avoid, Some(q), _) => push(p, q, reach, strength),
        (React::Follow, Some(q), _) if distance(p, q) < reach => {
            let k = 0.9 * strength * (1. - distance(p, q) / reach);
            (p.0 + (q.0 - p.0) * k, p.1 + (q.1 - p.1) * k)
        }
        (React::Scatter, _, Some((q, since))) if (0. ..SCATTER).contains(&since) => push(p, q, reach, strength * (1. - since / SCATTER).powi(2)),
        _ => p,
    }
}

struct Ctx<'a> {
    w: f32,
    h: f32,
    t: f32,
    palette: &'a [u32],
    opacity: f32,
    react: React,
    reach: f32,
    strength: f32,
    input: &'a Input,
}

impl Ctx<'_> {
    fn color(&self, i: usize) -> u32 {
        fade(self.palette[i % self.palette.len()], self.opacity)
    }

    fn moved(&self, p: (f32, f32)) -> (f32, f32) {
        displace(p, self.react, self.reach, self.strength, self.input)
    }
}

/// Frame of `scene` for a `size` area at `t` seconds, with the start card at `card`. With Reduce
/// Motion the shells draw `still` instead. A scene with creatures is drawn by a `Stage` kept from
/// frame to frame; here each call starts a new one.
pub fn frame(scene: &Scene, size: (f32, f32), card: Rect, t: f32, input: &Input) -> Vec<Prim> {
    Stage::new(scene.clone()).frame(size, card, t, input)
}

type Creatures<'a> = dyn FnMut(usize, &Creature, &Ctx, &mut Vec<(Prim, usize)>) + 'a;

fn valid((w, h): (f32, f32)) -> bool {
    w.is_finite() && h.is_finite() && w > 0. && h > 0.
}

fn compose(scene: &Scene, size: (f32, f32), card: Rect, t: f32, input: &Input, creatures: &mut Creatures) -> Vec<Prim> {
    let (w, h) = size;
    if !valid(size) {
        return Vec::new();
    }
    let t = if t.is_finite() { t } else { STILL };
    let mut layers: Vec<(Vec<(Prim, usize)>, bool)> = Vec::new();
    let guard = card.pad(CARD_PAD);
    let mut covered = false;
    for (i, layer) in scene.layers.iter().take(MAX_LAYERS).enumerate() {
        let palette: &[u32] = if layer.colors.is_empty() { &Tokens::DARK.fog } else { &layer.colors[..layer.colors.len().min(MAX_COLORS)] };
        let ctx = Ctx {
            w,
            h,
            t: t * layer.speed.clamp(0., 100.) / 50.,
            palette,
            opacity: layer.opacity.clamp(0., 100.) / 100.,
            react: layer.react,
            reach: layer.reach.clamp(0., 100.) / 100. * w.min(h),
            strength: layer.strength.clamp(0., 100.) / 100.,
            input,
        };
        let mut out = Vec::new();
        match &layer.kind {
            Kind::Creature(c) => {
                creatures(i, c, &ctx, &mut out);
                out.retain(|(p, _)| finite(p));
            }
            kind => layer_prims(kind, &ctx, card, &mut out),
        }
        out.truncate(MAX_PRIMS);
        let out = guarded(out, layer.dims, card, guard, &mut covered);
        layers.push((out, layer.dims));
    }
    let counts: Vec<usize> = layers.iter().map(|(out, _)| out.len()).collect();
    for ((out, _), keep) in layers.iter_mut().zip(quotas(&counts, MAX_PRIMS)) {
        trim(out, keep);
    }
    let mut prims: Vec<Prim> = layers.into_iter().flat_map(|(out, _)| out.into_iter().map(|(p, _)| p)).collect();
    if covered {
        prims.push(Prim::Scrim { rect: guard, radius: CARD_PAD, alpha: SCRIM, feather: SCRIM_FEATHER });
    }
    prims
}

fn finite(p: &Prim) -> bool {
    let b = bounds(p);
    [b.x, b.y, b.w, b.h].iter().all(|v| v.is_finite())
}

/// A scene with the state its creature layers keep between frames: the shells keep one per view
/// and make a new one when the scene changes. The flocks step at a fixed rate on the frame times
/// they are given, so the same calls give the same frames.
pub struct Stage {
    scene: Scene,
    flocks: Vec<Option<Flock>>,
    clock: Option<f32>,
    pending: f64,
    click: Option<((f32, f32), f32)>,
    still: Option<((f32, f32), Rect, Vec<Prim>)>,
}

impl Stage {
    pub fn new(scene: Scene) -> Stage {
        Stage { scene, flocks: Vec::new(), clock: None, pending: 0., click: None, still: None }
    }

    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    fn seed(c: &Creature, i: usize) -> u64 {
        u64::from(c.seed.unwrap_or(i as u32 + 1))
    }

    fn poke(layer: &Layer, size: (f32, f32), pointer: Option<(f32, f32)>) -> Poke {
        Poke {
            react: layer.react,
            reach: f64::from(layer.reach.clamp(0., 100.) / 100. * size.0.min(size.1)),
            strength: f64::from(layer.strength.clamp(0., 100.) / 100.),
            pointer: pointer.map(|(x, y)| (f64::from(x), f64::from(y))),
        }
    }

    pub fn frame(&mut self, size: (f32, f32), card: Rect, t: f32, input: &Input) -> Vec<Prim> {
        if !valid(size) {
            return Vec::new();
        }
        let t = if t.is_finite() { t } else { STILL };
        let steps = match self.clock.replace(t) {
            Some(last) if t > last => {
                self.pending += f64::from(t - last).min(0.1);
                let n = ((self.pending / STEP) as usize).min(MAX_STEPS);
                self.pending = if n == MAX_STEPS { 0. } else { self.pending - n as f64 * STEP };
                n
            }
            _ => 0,
        };
        let click = input.click.filter(|&(at, since)| (0. ..SCATTER).contains(&since) && self.click.is_none_or(|(last, before)| last != at || since < before));
        self.click = input.click;
        let sized = (f64::from(size.0), f64::from(size.1));
        self.flocks.resize(self.scene.layers.len().min(MAX_LAYERS), None);
        for (i, layer) in self.scene.layers.iter().take(MAX_LAYERS).enumerate() {
            let Kind::Creature(c) = &layer.kind else { continue };
            let rate = f64::from(layer.speed.clamp(0., 100.) / 50.);
            let flock = self.flocks[i].get_or_insert_with(|| Flock::new(c, Stage::seed(c, i), sized, f64::from(t) * rate));
            flock.resize(c, sized);
            let poke = Stage::poke(layer, size, input.pointer);
            if let Some((at, _)) = click {
                flock.click(c, &poke, (f64::from(at.0), f64::from(at.1)));
            }
            if rate > 0. {
                for _ in 0..steps {
                    flock.step(c, STEP * rate, &poke);
                }
            }
        }
        let flocks = &self.flocks;
        compose(&self.scene, size, card, t, input, &mut |i, c, ctx, out| {
            if let Some(Some(f)) = flocks.get(i) {
                crate::creature_paint::draw(c, f, ctx.palette, ctx.opacity, out);
            }
        })
    }

    /// The one frame drawn with Reduce Motion: no animation and no reactions. Creatures are a new
    /// flock after four seconds, or fewer when that would cost more than `WARM_NODES` for every
    /// layer together, so the frame is the same every time for a size; today's fog keeps
    /// its first frame, as it always did.
    pub fn still(&mut self, size: (f32, f32), card: Rect) -> Vec<Prim> {
        if let Some((s, c, prims)) = &self.still
            && (*s, *c) == (size, card)
        {
            return prims.clone();
        }
        if !valid(size) {
            return Vec::new();
        }
        let flocks = self.warmed((f64::from(size.0), f64::from(size.1)));
        let layers = self.scene.layers.iter().map(|l| Layer { speed: if l.dims { l.speed } else { 0. }, ..l.clone() }).collect();
        let prims = compose(&Scene { layers }, size, card, STILL, &Input::default(), &mut |i, c, ctx, out| {
            if let Some(Some(f)) = flocks.get(i) {
                crate::creature_paint::draw(c, f, ctx.palette, ctx.opacity, out);
            }
        });
        self.still = Some((size, card, prims.clone()));
        prims
    }

    fn warmed(&self, sized: (f64, f64)) -> Vec<Option<Flock>> {
        let mut budget = Budget::new(WARM_NODES);
        self.scene
            .layers
            .iter()
            .take(MAX_LAYERS)
            .enumerate()
            .map(|(i, layer)| {
                let Kind::Creature(c) = &layer.kind else { return None };
                let mut f = Flock::new(c, Stage::seed(c, i), sized, 0.);
                for _ in 0..WARM_STEPS {
                    if budget.left() == 0 {
                        break;
                    }
                    f.step_within(c, STEP, &Poke::default(), &mut budget);
                }
                Some(f)
            })
            .collect()
    }
}

/// How many prims each layer keeps within `budget`: layers under an even share keep all of theirs,
/// the heaviest give up the rest.
fn quotas(counts: &[usize], budget: usize) -> Vec<usize> {
    let mut order: Vec<usize> = (0..counts.len()).collect();
    order.sort_by_key(|&i| counts[i]);
    let (mut left, mut out) = (budget, vec![0; counts.len()]);
    for (n, &i) in order.iter().enumerate() {
        out[i] = counts[i].min(left / (counts.len() - n));
        left -= out[i];
    }
    out
}

/// Keeps `keep` of a layer's prims, dropping the deepest and then the last drawn first.
fn trim(out: &mut Vec<(Prim, usize)>, keep: usize) {
    if out.len() <= keep {
        return;
    }
    let mut order: Vec<usize> = (0..out.len()).collect();
    order.sort_by_key(|&i| (std::cmp::Reverse(out[i].1), std::cmp::Reverse(i)));
    let mut gone = vec![false; out.len()];
    for &i in &order[..out.len() - keep] {
        gone[i] = true;
    }
    let mut i = 0;
    out.retain(|_| {
        i += 1;
        !gone[i - 1]
    });
}

#[cfg(test)]
fn still(scene: &Scene, size: (f32, f32), card: Rect) -> Vec<Prim> {
    Stage::new(scene.clone()).still(size, card)
}

fn layer_prims(kind: &Kind, c: &Ctx, card: Rect, out: &mut Vec<(Prim, usize)>) {
    match kind {
        Kind::Gradient { kind, angle } => gradient(*kind, *angle, c, out),
        Kind::Particles { .. } => particles(kind, c, out),
        Kind::Waves { count, amplitude, thickness } => waves(*count, *amplitude, *thickness, c, out),
        Kind::Blobs { count, softness, size } => blobs(*count, *softness, *size, c, out),
        Kind::Grid { kind, spacing } => grid(*kind, *spacing, c, out),
        Kind::Glyphs { chars, density } => glyphs(chars.as_bytes(), *density, c, card, out),
        Kind::Sprite(s) => sprite(s, c, out),
        Kind::Creature(_) => {}
    }
}

fn gradient(kind: GradientKind, angle: f32, c: &Ctx, out: &mut Vec<(Prim, usize)>) {
    let phase = c.t * 0.01;
    let (from, to) = (fade(cycle(c.palette, phase), c.opacity), fade(cycle(c.palette, phase + 0.5), c.opacity));
    let paint = match kind {
        GradientKind::Linear => Paint::Linear { angle: (angle + 10. * (c.t * 0.05).sin()).rem_euclid(360.), from, to },
        GradientKind::Conic => Paint::Linear { angle: (angle + c.t * 6.).rem_euclid(360.), from, to },
        GradientKind::Radial => Paint::Radial { inner: from, outer: to },
    };
    out.push((Prim::Rect { rect: Rect::new(0., 0., c.w, c.h), radius: 0., paint }, 0));
}

fn wrap(v: f32, span: f32, margin: f32) -> f32 {
    (v + margin).rem_euclid(span + 2. * margin) - margin
}

fn particles(kind: &Kind, c: &Ctx, out: &mut Vec<(Prim, usize)>) {
    let &Kind::Particles { shape, glyph, count, size, flow, angle } = kind else { return };
    let angle = angle.unwrap_or(match flow {
        Flow::Fall => 90.,
        Flow::Rise => 270.,
        _ => 0.,
    });
    let dir = (angle.to_radians().cos(), angle.to_radians().sin());
    for i in 0..count as u32 {
        let r = size.0 + (size.1 - size.0) * hash(i, 1);
        let (x0, y0) = (hash(i, 2) * c.w, hash(i, 3) * c.h);
        let v = (30. + 90. * hash(i, 4)) * c.t;
        let mut alpha = 0.55 + 0.45 * hash(i, 5);
        let p = match flow {
            Flow::Fall | Flow::Rise => (x0 + dir.0 * v, y0 + dir.1 * v),
            Flow::Drift => {
                let wobble = (c.t * (0.5 + hash(i, 6)) + hash(i, 7) * TAU).sin() * 12.;
                (x0 + dir.0 * v * 0.2 - dir.1 * wobble, y0 + dir.1 * v * 0.2 + dir.0 * wobble)
            }
            Flow::Twinkle => {
                alpha *= 0.5 + 0.5 * (c.t * (1. + 2. * hash(i, 6)) + hash(i, 7) * TAU).sin();
                (x0, y0)
            }
            Flow::Orbit => {
                let (radius, a) = (c.w.min(c.h) * (0.1 + 0.4 * hash(i, 6)), hash(i, 7) * TAU + c.t * (0.1 + 0.3 * hash(i, 8)));
                (c.w / 2. + radius * a.cos(), c.h / 2. + radius * a.sin())
            }
        };
        let margin = 4. * size.1;
        let at = c.moved((wrap(p.0, c.w, margin), wrap(p.1, c.h, margin)));
        let color = fade(c.color(i as usize), alpha);
        match shape {
            Shape::Dot => out.push((Prim::Circle { center: at, radius: r, paint: Paint::Solid(color) }, 0)),
            Shape::Square => out.push((Prim::Rect { rect: Rect::new(at.0 - r, at.1 - r, 2. * r, 2. * r), radius: 0., paint: Paint::Solid(color) }, 0)),
            Shape::Line => {
                let len = r * 6.;
                out.push((Prim::Line { from: at, to: (at.0 - dir.0 * len, at.1 - dir.1 * len), width: (r / 2.).max(1.), color }, 0));
            }
            Shape::Star => {
                let arm = r * 2.;
                out.push((Prim::Line { from: (at.0 - arm, at.1), to: (at.0 + arm, at.1), width: 1., color }, 0));
                out.push((Prim::Line { from: (at.0, at.1 - arm), to: (at.0, at.1 + arm), width: 1., color }, 0));
            }
            Shape::Glyph => {
                let size = (r * 4.).max(6.);
                let origin = (at.0 - size * CELL.0 / 2., at.1 - size * CELL.1 / 2.);
                out.push((Prim::Text { origin, text: glyph.to_string(), size, color }, 0));
            }
        }
    }
}

fn waves(count: usize, amplitude: f32, thickness: f32, c: &Ctx, out: &mut Vec<(Prim, usize)>) {
    const STEPS: usize = 64;
    let amp = c.h * 0.15 * amplitude / 100.;
    for k in 0..count {
        let kf = k as f32;
        let y0 = c.h * (0.3 + 0.5 * (kf + 0.5) / count as f32);
        let at = |s: usize| {
            let x = s as f32 / STEPS as f32 * c.w;
            (x, y0 + amp * (x / c.w * TAU * (1. + 0.5 * kf) + c.t * (0.6 + 0.2 * kf) + kf).sin())
        };
        for s in 0..STEPS {
            out.push((Prim::Line { from: at(s), to: at(s + 1), width: thickness, color: c.color(k) }, 0));
        }
    }
}

fn blobs(count: usize, softness: f32, size: f32, c: &Ctx, out: &mut Vec<(Prim, usize)>) {
    let base = c.w.min(c.h) * (0.1 + 0.3 * size / 100.);
    for i in 0..count as u32 {
        let (a, b) = (hash(i, 1) * TAU, hash(i, 2) * TAU);
        let x = c.w * (0.5 + 0.38 * (c.t * (0.05 + 0.05 * hash(i, 3)) + a).sin());
        let y = c.h * (0.5 + 0.38 * (c.t * (0.04 + 0.05 * hash(i, 4)) + b).cos());
        let radius = base * (0.7 + 0.6 * hash(i, 5)) * (1. + softness / 100.);
        let color = c.color(i as usize);
        let paint = if softness > 0. { Paint::Radial { inner: color, outer: color & !0xff } } else { Paint::Solid(color) };
        out.push((Prim::Circle { center: c.moved((x, y)), radius, paint }, 0));
    }
}

fn grid(kind: GridKind, spacing: f32, c: &Ctx, out: &mut Vec<(Prim, usize)>) {
    let s = spacing.max(4.);
    let color = c.color(0);
    let line = |from, to| (Prim::Line { from, to, width: 1., color }, 0);
    match kind {
        GridKind::Flat => {
            let off = (c.t * 8.).rem_euclid(s);
            let mut x = off - s;
            while x <= c.w {
                out.push(line((x, 0.), (x, c.h)));
                x += s;
            }
            let mut y = off - s;
            while y <= c.h {
                out.push(line((0., y), (c.w, y)));
                y += s;
            }
        }
        GridKind::Perspective => {
            let horizon = c.h * 0.45;
            let rows = ((c.h - horizon) / s).ceil().max(1.) as usize;
            let run = (c.t * 0.5).rem_euclid(1.);
            for i in 0..rows {
                let z = (i as f32 + run) / rows as f32;
                let y = horizon + (c.h - horizon) * z * z;
                out.push(line((0., y), (c.w, y)));
            }
            let spread = (c.w / s * 2.).ceil() as i32;
            for j in -spread..=spread {
                let x = c.w / 2. + j as f32 * s * 4.;
                out.push(line((c.w / 2. + j as f32 * s * 0.25, horizon), (x, c.h)));
            }
        }
    }
}

fn glyphs(chars: &[u8], density: f32, c: &Ctx, card: Rect, out: &mut Vec<(Prim, usize)>) {
    if chars.len() < 2 {
        return;
    }
    let (cw, lh) = (FOG_SIZE * CELL.0, FOG_SIZE * CELL.1);
    let (cols, rows) = ((c.w / cw) as usize, (c.h / lh) as usize);
    let (x0, y0) = ((c.w - cols as f32 * cw) / 2., (c.h - rows as f32 * lh) / 2.);
    let step = (c.t / fog::FRAME) as u32;
    let t = step as f32 * fog::FRAME;
    let guard = card.pad(CARD_PAD);
    let split = |x: f32| (((x - x0) / cw).floor().max(0.) as usize).min(cols);
    let (left, right) = if card.is_empty() { (cols, cols) } else { (split(guard.x), split(guard.x + guard.w + cw)) };
    for r in 0..rows {
        let y = y0 + r as f32 * lh;
        let mut lines: Vec<(u8, Vec<u8>)> = Vec::new();
        for col in 0..cols {
            let mut v = fog::intensity(col, r, cols, rows, t);
            if density != 50. {
                v = (v * density / 50.).min(1.);
            }
            let s = fog::shade(v);
            if s == 0 {
                continue;
            }
            let ch = chars[((v * chars.len() as f32) as usize).clamp(1, chars.len() - 1)];
            let at = lines.iter().position(|(x, _)| *x == s).unwrap_or_else(|| {
                lines.push((s, vec![b' '; cols]));
                lines.len() - 1
            });
            lines[at].1[col] = ch;
        }
        let crosses = !card.is_empty() && y < guard.y + guard.h && y + lh > guard.y;
        for (s, bytes) in lines {
            let color = c.color(usize::from(s) - 1);
            let cuts: &[(usize, usize)] = if crosses { &[(0, left), (left, right), (right, cols)] } else { &[(0, cols)] };
            for &(from, to) in cuts {
                let part = &bytes[from..to];
                let Some(start) = part.iter().position(|b| *b != b' ') else { continue };
                let end = part.iter().rposition(|b| *b != b' ').map_or(start, |e| e + 1);
                let text = String::from_utf8_lossy(&part[start..end]).into_owned();
                out.push((Prim::Text { origin: (x0 + (from + start) as f32 * cw, y), text, size: FOG_SIZE, color }, 0));
            }
        }
    }
}

fn motion(m: Motion, i: u32, c: &Ctx, t: f32, (sw, sh): (f32, f32), position: (f32, f32), count: usize) -> (f32, f32) {
    let (a, b, d, e) = (hash(i, 11), hash(i, 12), hash(i, 13), hash(i, 14));
    let tri = |u: f32| 1. - (2. * u.rem_euclid(1.) - 1.).abs();
    let across = |speed: f32| (a + t * speed).rem_euclid(1.) * (c.w + sw) - sw;
    match m {
        Motion::Walk => (across(0.03 + 0.03 * b), c.h * (0.7 + 0.2 * d) - sh + (t * 6. + a * TAU).sin().abs() * -3.),
        Motion::Float => (across(0.01 * (1. + b)), c.h * (0.1 + 0.75 * d) + (t * 0.8 + a * TAU).sin() * c.h * 0.04),
        Motion::Bounce => (tri(a + t * 0.05 * (1. + b)) * (c.w - sw).max(0.), tri(d + t * 0.04 * (1. + e)) * (c.h - sh).max(0.)),
        Motion::Orbit => {
            let angle = a * TAU + t * 0.3 * (0.5 + b);
            let radius = c.w.min(c.h) * (0.2 + 0.25 * d);
            (c.w / 2. + radius * angle.cos() - sw / 2., c.h / 2. + radius * 0.6 * angle.sin() - sh / 2.)
        }
        Motion::Flutter => {
            let x = (a + t * 0.02 * (0.5 + b) + 0.12 * (t * 0.21 * (1. + b) + d * TAU).sin() + 0.05 * (t * 0.53 + e * TAU).sin()).rem_euclid(1.);
            let y = 0.1 + 0.7 * tri(d + t * 0.015 * (0.5 + e) + 0.08 * (t * 0.37 + a * TAU).sin());
            (x * (c.w + sw) - sw, y * c.h + (t * 3. + b * TAU).sin() * 4.)
        }
        Motion::Still => {
            let gap = sw * 0.25;
            let row = count as f32 * sw + (count as f32 - 1.) * gap;
            let x = position.0 * (c.w - row).max(0.) + i as f32 * (sw + gap);
            (x, position.1 * (c.h - sh).max(0.))
        }
    }
}

fn sprite(s: &Sprite, c: &Ctx, out: &mut Vec<(Prim, usize)>) {
    if s.frames.is_empty() {
        return;
    }
    let cols = s.frames.iter().flatten().map(String::len).max().unwrap_or(0) as f32;
    let rows = s.frames.iter().map(Vec::len).max().unwrap_or(0) as f32;
    let depth = s.depth.clamp(1, 3);
    let mut copies: Vec<(u32, usize)> = (0..s.count.max(1) as u32).map(|i| (i, 1 + i as usize % depth)).collect();
    copies.sort_by_key(|&(i, d)| (d, i));
    let (mut drawn, mut total) = (Vec::new(), 0);
    for (i, d) in copies {
        let mut one = Vec::new();
        let far = (d - 1) as f32;
        let (scale, light, pace) = (s.scale * (1. - 0.25 * far), 1. - 0.3 * far, 1. - 0.3 * far);
        let t = c.t * pace;
        let (cw, lh) = match s.style {
            SpriteStyle::Tiles => (s.tile * scale, s.tile * scale),
            SpriteStyle::Ascii => (FOG_SIZE * scale * CELL.0, FOG_SIZE * scale * CELL.1),
        };
        let (sw, sh) = (cols * cw, rows * lh);
        let still = s.motion == Motion::Still;
        let (x, y) = motion(s.motion, i, c, t, (sw, sh), s.position, s.count);
        let centre = c.moved((x + sw / 2., y + sh / 2.));
        let (x, y) = (centre.0 - sw / 2., centre.1 - sh / 2.);
        let phase = if still { 0 } else { (hash(i, 15) * s.frames.len() as f32) as usize };
        let frame = &s.frames[((t * s.frame_rate) as usize + phase) % s.frames.len()];
        let color = fade(c.color(i as usize), light);
        let shades = c.palette.iter().map(|p| fade(*p, c.opacity * light)).collect::<Vec<_>>();
        let depth_key = d - 1;
        match s.style {
            SpriteStyle::Ascii => {
                for (r, row) in frame.iter().enumerate() {
                    let start = row.len() - row.trim_start().len();
                    let text = row.trim();
                    if !text.is_empty() {
                        let origin = (x + start as f32 * cw, y + r as f32 * lh);
                        one.push((Prim::Text { origin, text: text.to_owned(), size: FOG_SIZE * scale, color }, depth_key));
                    }
                }
            }
            SpriteStyle::Tiles => {
                for (r, row) in frame.iter().enumerate() {
                    for (k, b) in row.bytes().enumerate() {
                        let rect = Rect::new(x + k as f32 * cw, y + r as f32 * lh, cw, lh);
                        one.extend(tile(b, rect, &shades).into_iter().map(|p| (p, depth_key)));
                    }
                }
            }
        }
        if total > 0 && total + one.len() > MAX_PRIMS {
            break;
        }
        total += one.len();
        drawn.push(one);
    }
    out.extend(drawn.into_iter().rev().flatten());
}

/// The prims of one tile: `1`–`4` a tile in that shade of the palette (of one colour's brightness
/// when the palette has one), `.` and space nothing, any other character a glyph on a faint tile.
pub fn tile(b: u8, rect: Rect, palette: &[u32]) -> Vec<Prim> {
    let color = |i: usize| match palette {
        [] => 0,
        [one] => [mix(*one, 0x000000ff | (one & 0xff), 0.45), mix(*one, 0x000000ff | (one & 0xff), 0.2), *one, mix(*one, 0xffffff00 | (one & 0xff), 0.45)][i],
        many => many[i % many.len()],
    };
    match b {
        b'.' | b' ' => Vec::new(),
        b'1'..=b'4' => vec![Prim::Rect { rect, radius: 0., paint: Paint::Solid(color(usize::from(b - b'1'))) }],
        _ => {
            let size = rect.h / CELL.1;
            vec![
                Prim::Rect { rect, radius: 0., paint: Paint::Solid(fade(color(0), 0.25)) },
                Prim::Text { origin: (rect.x + (rect.w - size * CELL.0) / 2., rect.y), text: (b as char).to_string(), size, color: color(3) },
            ]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (f32, f32) = (1000., 600.);
    const BUTTERFLIES: &str = include_str!("../../../fuzz/seeds/backdrop_parse/creature-butterflies");
    const KOI: &str = include_str!("../../../fuzz/seeds/backdrop_parse/creature-koi");

    fn creatures(src: &str) -> Scene {
        crate::backdrop_file::parse(src).unwrap().scene
    }
    const CARD: Rect = Rect { x: 300., y: 220., w: 400., h: 120. };

    fn layer(kind: &str, edit: impl FnOnce(&mut Layer)) -> Layer {
        let mut l = Layer::new(Kind::named(kind).unwrap());
        edit(&mut l);
        l
    }

    fn sprite(style: SpriteStyle, motion: Motion, rows: &[&str], count: usize) -> Layer {
        let s = Sprite { frames: vec![rows.iter().map(|r| r.to_string()).collect()], style, motion, count, ..Sprite::default() };
        Layer::new(Kind::Sprite(s))
    }

    fn every_kind() -> Scene {
        let mut s = sprite(SpriteStyle::Tiles, Motion::Flutter, &["..33..33..", ".3443x3443"], 4);
        s.colors = vec![0x8ab4ffff];
        Scene { layers: vec![layer("gradient", |_| {}), layer("blobs", |_| {}), layer("particles", |l| l.colors = vec![0xffffff80]), s] }
    }

    fn centres(prims: &[Prim]) -> Vec<(f32, f32)> {
        prims
            .iter()
            .filter_map(|p| match p {
                Prim::Circle { center, .. } => Some(*center),
                Prim::Rect { rect, .. } if rect.w < 100. => Some((rect.x, rect.y)),
                _ => None,
            })
            .collect()
    }

    const FOG_GRID: (usize, usize) = (120, 40);

    fn fog_size() -> (f32, f32) {
        (FOG_GRID.0 as f32 * FOG_SIZE * CELL.0 + 1., FOG_GRID.1 as f32 * FOG_SIZE * CELL.1 + 1.)
    }

    fn fog_grid(prims: &[Prim]) -> Vec<Vec<(char, u8)>> {
        let (cols, rows) = FOG_GRID;
        let (cw, lh) = (FOG_SIZE * CELL.0, FOG_SIZE * CELL.1);
        let mut g = vec![vec![(' ', 0u8); cols]; rows];
        for p in prims {
            let Prim::Text { origin, text, size: 10., color } = p else { panic!("{p:?}") };
            let shade = Tokens::DARK.fog.iter().position(|c| c == color).unwrap() as u8 + 1;
            let (r, c) = (((origin.1 - 0.5) / lh).round() as usize, ((origin.0 - 0.5) / cw).round() as usize);
            for (k, ch) in text.chars().enumerate().filter(|(_, ch)| *ch != ' ') {
                assert_eq!(g[r][c + k], (' ', 0), "one glyph per cell");
                g[r][c + k] = (ch, shade);
            }
        }
        g
    }

    fn todays_fog(step: u32) -> Vec<Vec<(char, u8)>> {
        let (cols, rows) = FOG_GRID;
        let cell = |c, r| {
            let v = fog::intensity(c, r, cols, rows, step as f32 * fog::FRAME);
            match fog::shade(v) {
                0 => (' ', 0),
                s => (fog::RAMP[((v * fog::RAMP.len() as f32) as usize).clamp(1, fog::RAMP.len() - 1)] as char, s),
            }
        };
        (0..rows).map(|r| (0..cols).map(|c| cell(c, r)).collect()).collect()
    }

    #[test]
    fn the_fog_scene_draws_todays_fog() {
        let tokens = Tokens::DARK;
        let scene = Scene::fog(&tokens);
        let (size, grid, today) = (fog_size(), fog_grid, todays_fog);
        for step in [0, 8, 75] {
            let prims = frame(&scene, size, Rect::default(), (step as f32 + 0.5) * fog::FRAME, &Input::default());
            assert_eq!(grid(&prims), today(step), "step {step}");
        }
        let still = Scene::fog(&Tokens { fog_mode: Fog::Still, ..tokens });
        assert_eq!(grid(&frame(&still, size, Rect::default(), 40., &Input::default())), today(0));
        assert!(Scene::fog(&Tokens { fog_mode: Fog::Off, ..tokens }).layers.is_empty());
        assert!(frame(&Scene::default(), size, CARD, 1., &Input::default()).is_empty());
    }

    #[test]
    fn the_fog_is_not_dimmed_at_the_card_and_holds_its_first_frame_with_reduce_motion() {
        let card = Rect::new(250., 150., 220., 100.);
        let scene = Scene::fog(&Tokens::DARK);
        for step in [0, 8, 75] {
            let prims = frame(&scene, fog_size(), card, (step as f32 + 0.5) * fog::FRAME, &Input::default());
            assert_eq!(fog_grid(&prims), todays_fog(step), "step {step}: no dimming and no scrim");
        }
        assert_eq!(fog_grid(&still(&scene, fog_size(), card)), todays_fog(0));
        assert_eq!(fog_grid(&still(&scene, fog_size(), Rect::default())), todays_fog(0));
        let file = Scene { layers: vec![Layer::new(Kind::named("glyphs").unwrap())] }.with_theme(&Tokens::DARK);
        let drawn = frame(&file, fog_size(), card, 1., &Input::default());
        assert!(drawn.iter().any(|p| matches!(p, Prim::Scrim { .. })), "a file's glyphs are dimmed like every other layer");
        assert_ne!(still(&file, fog_size(), card), frame(&file, fog_size(), card, 0., &Input::default()));
    }

    #[test]
    fn frames_are_stable_and_move_over_time() {
        let scene = every_kind();
        for kind in Kind::NAMES {
            let scene = match kind {
                "sprite" => Scene { layers: vec![sprite(SpriteStyle::Ascii, Motion::Walk, &["<o>"], 3)] },
                "creature" => creatures(BUTTERFLIES),
                _ => Scene { layers: vec![layer(kind, |l| l.colors = vec![0xff0000ff])] },
            };
            let at = |t| frame(&scene, SIZE, CARD, t, &Input::default());
            assert!(!at(1.).is_empty(), "{kind}");
            assert_eq!(at(1.), at(1.), "{kind}");
            assert_ne!(at(1.), at(3.3), "{kind} moves");
        }
        assert_ne!(frame(&scene, SIZE, CARD, 1., &Input::default()), frame(&scene, SIZE, CARD, 2., &Input::default()));
        assert!(frame(&scene, (f32::NAN, 10.), CARD, 1., &Input::default()).is_empty());
        assert!(frame(&scene, (0., 10.), CARD, 1., &Input::default()).is_empty());
        let frozen = Scene { layers: vec![layer("waves", |l| l.speed = 0.)] };
        assert_eq!(frame(&frozen, SIZE, CARD, 1., &Input::default()), frame(&frozen, SIZE, CARD, 9., &Input::default()), "speed 0 holds");
    }

    #[test]
    fn the_budget_drops_the_deepest_first() {
        let rows: Vec<String> = (0..60).map(|_| "1".repeat(120)).collect();
        let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
        let mut big = sprite(SpriteStyle::Tiles, Motion::Bounce, &rows, 12);
        if let Kind::Sprite(s) = &mut big.kind {
            s.depth = 3;
        }
        let dots =
            layer("particles", |l| l.kind = Kind::Particles { shape: Shape::Dot, glyph: '*', count: 400, size: (1., 2.), flow: Flow::Drift, angle: None });
        let prims = frame(&Scene { layers: vec![big, dots] }, SIZE, Rect::default(), 2., &Input::default());
        assert!(prims.len() <= MAX_PRIMS, "{}", prims.len());
        assert_eq!(prims.iter().filter(|p| matches!(p, Prim::Circle { .. })).count(), 400, "the front layer is kept whole");
    }

    #[test]
    fn the_budget_keeps_the_nearest_sprites_and_light_layers() {
        let rows: Vec<String> = (0..50).map(|_| "1".repeat(60)).collect();
        let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
        let mut big = sprite(SpriteStyle::Tiles, Motion::Bounce, &rows, 3);
        if let Kind::Sprite(s) = &mut big.kind {
            s.depth = 3;
        }
        let prims = frame(&Scene { layers: vec![layer("gradient", |_| {}), big] }, SIZE, Rect::default(), 2., &Input::default());
        assert_eq!(prims.len(), MAX_PRIMS);
        assert!(matches!(prims[0], Prim::Rect { rect, .. } if rect.w == SIZE.0), "the back layer's one gradient stays");
        let tiles = |w: f32| prims.iter().filter(|p| matches!(p, Prim::Rect { rect, .. } if rect.w == w)).count();
        assert_eq!((tiles(6.), tiles(3.)), (3000, 0), "the nearest copy is kept whole and the farthest goes first");
        assert_eq!(quotas(&[1, 9000, 10], 6000), [1, 5989, 10]);
        assert_eq!(quotas(&[4000, 4000], 6000), [3000, 3000]);
    }

    #[test]
    fn todays_fog_is_drawn_at_half_strength_and_a_backdrop_file_in_full() {
        assert_eq!(Scene::fog(&Tokens::DARK).strength(), FOG_STRENGTH);
        assert_eq!(Scene { layers: vec![Layer::new(Kind::named("glyphs").unwrap())] }.strength(), 1.);
        assert_eq!(Scene { layers: vec![Layer::new(Kind::named("creature").unwrap())] }.strength(), 1.);
        assert_eq!(Scene::default().strength(), 1.);
    }

    #[test]
    fn glyphs_keep_the_fog_frame_rate_and_still_scenes_stop() {
        use std::time::Duration;
        assert_eq!(Scene::fog(&Tokens::DARK).period(), Duration::from_secs_f32(fog::FRAME));
        let rain = Scene { layers: vec![Layer::new(Kind::named("particles").unwrap())] };
        assert_eq!(rain.period(), Duration::from_secs_f32(1. / crate::effects::FPS));
        assert!(rain.moves() && Scene::fog(&Tokens::DARK).moves());
        let still = Scene { layers: vec![layer("waves", |l| l.speed = 0.)] };
        assert!(!still.moves() && !Scene::fog(&Tokens { fog_mode: Fog::Still, ..Tokens::DARK }).moves());
        assert!(Scene { layers: vec![layer("waves", |l| (l.speed, l.react) = (0., React::Avoid))] }.moves(), "a reacting scene follows the pointer");
    }

    #[test]
    fn grid_lines_dim_only_where_they_cross_the_card() {
        let scene = Scene { layers: vec![layer("grid", |_| {})] };
        let prims = frame(&scene, SIZE, CARD, 3., &Input::default());
        let guard = CARD.pad(CARD_PAD);
        let lines: Vec<&Prim> = prims.iter().filter(|p| matches!(p, Prim::Line { .. })).collect();
        let full = lines.iter().map(|p| alpha(p)).fold(0., f32::max);
        for p in &lines {
            let near = bounds(p).intersects(guard);
            assert!(if near { alpha(p) <= CARD_DIM * full + 0.01 } else { (alpha(p) - full).abs() < 0.01 }, "{p:?}");
        }
        let beside = |p: &&Prim| matches!(p, Prim::Line { from, to, .. } if from.1 == to.1 && from.1 > guard.y && from.1 < guard.y + guard.h && from.0.max(to.0) <= guard.x);
        assert!(lines.iter().any(|p| beside(p) && (alpha(p) - full).abs() < 0.01), "a line at the card's height is full beside it");
    }

    #[test]
    fn split_lines_count_against_their_own_layer() {
        let rows: Vec<String> = (0..50).map(|_| "1".repeat(60)).collect();
        let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
        let dot = layer("particles", |l| {
            l.kind = Kind::Particles { shape: Shape::Dot, glyph: '*', count: 1, size: (4., 4.), flow: Flow::Drift, angle: None };
            l.colors = vec![0xff0000ff];
        });
        let scene = Scene { layers: vec![layer("grid", |_| {}), sprite(SpriteStyle::Tiles, Motion::Bounce, &rows, 3), dot] };
        let prims = frame(&scene, SIZE, CARD, 3., &Input::default());
        assert!(prims.len() <= MAX_PRIMS + 1, "{}", prims.len());
        assert!(prims.iter().any(|p| matches!(p, Prim::Circle { paint: Paint::Solid(c), .. } if c >> 8 == 0xff0000)), "the last, light layer survives");
    }

    #[test]
    fn feather_steps_dim_the_rect_by_alpha_and_fade_out() {
        let rect = CARD.pad(CARD_PAD);
        let steps: Vec<(Rect, f32, f32)> = feather_steps(rect, CARD_PAD, SCRIM, SCRIM_FEATHER).collect();
        assert_eq!(steps.last().map(|(r, radius, _)| (*r, *radius)), Some((rect, CARD_PAD)));
        assert_eq!(steps[0].0, rect.pad(SCRIM_FEATHER));
        let dim = |x: f32, alpha: &dyn Fn(f32) -> f32| 1. - steps.iter().filter(|(r, ..)| r.x <= x).fold(1., |kept, (.., a)| kept * (1. - alpha(*a)));
        let at = |x: f32| dim(x, &|a| a);
        let inside = rect.x + 1.;
        assert!((SCRIM..SCRIM + 0.03).contains(&at(inside)), "{}", at(inside));
        assert!(dim(inside, &|a| (a * 255.).floor() / 255.) >= SCRIM, "a canvas that truncates alpha still dims the card fully");
        let fade: Vec<f32> = (0..=SCRIM_FEATHER as usize).map(|d| at(rect.x - d as f32 - 0.5)).collect();
        assert!(fade.windows(2).all(|w| w[1] <= w[0] && w[0] - w[1] < 0.06), "{fade:?}");
        assert_eq!(at(rect.x - SCRIM_FEATHER - 1.), 0.);
        assert!(steps.iter().all(|(.., a)| (0. ..1.).contains(a)));
    }

    #[test]
    fn the_card_stays_readable() {
        for scene in [every_kind(), Scene { layers: vec![layer("glyphs", |_| {})] }, Scene { layers: vec![layer("grid", |_| {}), layer("waves", |_| {})] }] {
            for t in [0.5, 3., 20.] {
                let prims = frame(&scene, SIZE, CARD, t, &Input::default());
                let guard = CARD.pad(CARD_PAD);
                let mut touched = false;
                for p in &prims[..prims.len() - 1] {
                    let b = bounds(p);
                    if b.intersects(guard) && !b.contains(guard) {
                        touched = true;
                        assert!(alpha(p) <= CARD_DIM + 0.01, "{p:?}");
                    }
                }
                assert!(touched);
                assert_eq!(prims.last(), Some(&Prim::Scrim { rect: guard, radius: CARD_PAD, alpha: SCRIM, feather: SCRIM_FEATHER }), "a scrim behind the card");
            }
        }
        let far = Rect::new(-500., -500., 10., 10.);
        let scene = Scene { layers: vec![layer("particles", |l| l.kind = Kind::named("particles").unwrap())] };
        assert!(frame(&scene, SIZE, far, 1., &Input::default()).iter().all(|p| !matches!(p, Prim::Scrim { .. })));
    }

    #[test]
    fn reactions_move_what_is_near_the_pointer_only() {
        let near = (530., 300.);
        let dist = |p: (f32, f32)| distance(p, near);
        for react in [React::Avoid, React::Follow, React::Scatter] {
            let twinkle = Kind::Particles { shape: Shape::Dot, glyph: '*', count: 300, size: (2., 2.), flow: Flow::Twinkle, angle: None };
            let dots = layer("particles", |l| {
                l.kind = twinkle;
                l.react = react;
                l.reach = 40.;
                l.strength = 80.;
            });
            let mut boxed = sprite(SpriteStyle::Tiles, Motion::Still, &["11", "11"], 1);
            boxed.react = react;
            boxed.reach = 40.;
            boxed.strength = 80.;
            let scene = Scene { layers: vec![dots, boxed] };
            let input = match react {
                React::Scatter => Input { pointer: None, click: Some((near, 0.2)) },
                _ => Input { pointer: Some(near), click: None },
            };
            let rest = centres(&frame(&scene, SIZE, Rect::default(), 2., &Input::default()));
            let moved = centres(&frame(&scene, SIZE, Rect::default(), 2., &input));
            let changed: Vec<_> = rest.iter().zip(&moved).filter(|(a, b)| a != b).collect();
            assert!(changed.len() > 5, "{react:?}");
            for (a, b) in &changed {
                assert!(dist(**a) < 240. + 1., "{react:?}: only within reach");
                match react {
                    React::Follow => assert!(dist(**b) < dist(**a), "{react:?} pulls closer"),
                    _ => assert!(dist(**b) > dist(**a), "{react:?} pushes away"),
                }
            }
            assert!(rest.iter().zip(&moved).any(|(a, b)| a != b && (a.0 - 494.).abs() < 1. && (a.1 - 294.).abs() < 1.), "{react:?} moves the sprite");
            let none = Scene { layers: scene.layers.iter().cloned().map(|l| Layer { react: React::None, ..l }).collect() };
            assert_eq!(centres(&frame(&none, SIZE, Rect::default(), 2., &input)), rest, "no reaction, no change");
        }
        assert_eq!(
            displace((10., 10.), React::Scatter, 100., 1., &Input { pointer: Some((10., 10.)), click: Some(((12., 10.), 2.)) }),
            (10., 10.),
            "a scatter fades out"
        );
        assert_eq!(displace((10., 10.), React::Avoid, 100., 1., &Input { pointer: None, click: Some(((12., 10.), 0.)) }), (10., 10.));
    }

    #[test]
    fn reduce_motion_is_one_still_frame_without_reactions() {
        let mut scene = every_kind();
        scene.layers[2].react = React::Avoid;
        let still_frame = still(&scene, SIZE, CARD);
        assert_eq!(still_frame, frame(&scene, SIZE, CARD, STILL, &Input::default()));
        assert_eq!(still_frame, still(&scene, SIZE, CARD));
        assert!(scene.takes_input(false) && !scene.takes_input(true), "reduced motion takes no pointer or taps");
    }

    #[test]
    fn tiles_map_digits_to_shades_and_other_characters_to_glyphs() {
        let rect = Rect::new(0., 0., 8., 8.);
        let palette = [1, 2, 3, 4];
        for (b, c) in [(b'1', 1), (b'2', 2), (b'3', 3), (b'4', 4)] {
            assert_eq!(tile(b, rect, &palette), [Prim::Rect { rect, radius: 0., paint: Paint::Solid(c) }]);
        }
        assert!(tile(b'.', rect, &palette).is_empty() && tile(b' ', rect, &palette).is_empty());
        let accent = tile(b'x', rect, &[0xffffffff]);
        assert!(matches!(&accent[..], [Prim::Rect { paint: Paint::Solid(c), .. }, Prim::Text { text, .. }] if alpha_of(*c) < 0.3 && text == "x"));
        let brightness = |b| match tile(b, rect, &[0x808080ff])[0] {
            Prim::Rect { paint: Paint::Solid(c), .. } => c >> 24,
            _ => unreachable!(),
        };
        assert!(
            brightness(b'1') < brightness(b'2') && brightness(b'2') < brightness(b'3') && brightness(b'3') < brightness(b'4'),
            "one colour gives four shades"
        );
    }

    #[test]
    fn the_theme_fills_in_missing_colours() {
        let scene = Scene { layers: vec![layer("waves", |_| {}), layer("blobs", |l| l.colors = vec![7])] }.with_theme(&Tokens::LIGHT);
        assert_eq!((scene.layers[0].colors.as_slice(), scene.layers[1].colors.as_slice()), (&Tokens::LIGHT.fog[..], &[7][..]));
        assert!(!scene.reacts());
    }

    #[test]
    fn a_frame_is_cheap() {
        let scene = every_kind();
        let start = std::time::Instant::now();
        for step in 0..100 {
            frame(&scene, (2560., 1440.), CARD, step as f32 / 24., &Input { pointer: Some((500., 300.)), click: None });
        }
        if !cfg!(debug_assertions) {
            assert!(start.elapsed().as_millis() < 200, "{:?} for 100 frames", start.elapsed());
        }
    }

    fn run(stage: &mut Stage, size: (f32, f32), frames: usize, input: &Input) -> Vec<Vec<Prim>> {
        (0..frames).map(|k| stage.frame(size, CARD, 1. + k as f32 / 24., input)).collect()
    }

    #[test]
    fn creature_stages_repeat_hold_still_and_start_over() {
        for src in [BUTTERFLIES, KOI] {
            let scene = creatures(src);
            let click = Input { pointer: Some((400., 300.)), click: Some(((420., 310.), 0.1)) };
            let (mut a, mut b) = (Stage::new(scene.clone()), Stage::new(scene.clone()));
            let first = run(&mut a, SIZE, 30, &click);
            assert_eq!(first, run(&mut b, SIZE, 30, &click), "the same calls give the same frames");
            assert!(first.iter().all(|p| !p.is_empty()));
            assert_ne!(first[0], first[29], "creatures move over time");
            let t = 1. + 29. / 24.;
            assert_eq!(a.frame(SIZE, CARD, t, &click), a.frame(SIZE, CARD, t, &click), "a repeated frame runs no step");
            assert_eq!(Stage::new(scene.clone()).frame(SIZE, CARD, 1., &click), first[0], "a new stage starts over");
            let still = a.still(SIZE, CARD);
            assert!(!still.is_empty());
            assert_eq!(still, a.still(SIZE, CARD));
            assert_eq!(still, Stage::new(scene.clone()).still(SIZE, CARD), "the still frame does not depend on what ran before");
            let wide = a.frame((1600., 900.), CARD, 3., &Input::default());
            assert!(!wide.is_empty() && wide.iter().all(|p| bounds(p).x < 1600.));
            assert!(a.frame((f32::NAN, 9.), CARD, 3., &Input::default()).is_empty());
        }
    }

    #[test]
    fn creature_frames_keep_the_budget_and_the_card_readable() {
        let mut scene = creatures(KOI);
        scene.layers.extend(creatures(BUTTERFLIES).layers);
        let mut stage = Stage::new(scene);
        for prims in run(&mut stage, (2560., 1440.), 12, &Input::default()) {
            assert!(prims.len() <= MAX_PRIMS + 1, "{}", prims.len());
            let guard = CARD.pad(CARD_PAD);
            assert_eq!(prims.last(), Some(&Prim::Scrim { rect: guard, radius: CARD_PAD, alpha: SCRIM, feather: SCRIM_FEATHER }));
            for p in &prims[..prims.len() - 1] {
                let b = bounds(p);
                assert!([b.x, b.y, b.w, b.h].iter().all(|v| v.is_finite()));
                if b.intersects(guard) && !b.contains(guard) {
                    assert!(alpha(p) <= CARD_DIM + 0.01, "{p:?}");
                }
            }
        }
        assert!(creatures(KOI).reacts(), "koi take clicks as food");
    }

    #[test]
    fn the_still_warm_up_shares_one_budget() {
        let steps = |scene: Scene| -> Vec<f64> { Stage::new(scene).warmed((1440., 900.)).iter().flatten().map(|f| (f.time / STEP).round()).collect() };
        assert_eq!(steps(creatures(KOI)), [WARM_STEPS as f64]);
        let heavy = crate::creature_flock::tests::heavy_layer();
        let heavy = steps(creatures(&format!("@tarn-backdrop {{ name: A; }} {heavy} {heavy}")));
        assert_eq!(heavy.len(), 2);
        assert!(heavy.iter().sum::<f64>() < 2. * WARM_STEPS as f64 && heavy[1] < WARM_STEPS as f64, "the first layer leaves the second less: {heavy:?}");
    }

    #[test]
    fn creatures_react_to_the_pointer_near_it_only() {
        let mut scene = creatures(BUTTERFLIES);
        scene.layers[1].react = React::Avoid;
        let (mut calm, mut poked) = (Stage::new(scene.clone()), Stage::new(scene));
        let far = Input { pointer: Some((-5000., -5000.)), click: None };
        let near = Input { pointer: Some((500., 300.)), click: None };
        assert_eq!(
            run(&mut calm, SIZE, 24, &Input::default()),
            run(&mut Stage::new(calm.scene().clone()), SIZE, 24, &far),
            "a pointer out of reach changes nothing"
        );
        assert_ne!(run(&mut Stage::new(calm.scene().clone()), SIZE, 24, &Input::default()), run(&mut poked, SIZE, 24, &near));
    }

    #[test]
    fn names_read_on_a_backdrop_of_the_other_scheme() {
        let gradient = |colors: &[u32]| {
            let mut layer = Layer::new(Kind::named("gradient").unwrap());
            layer.colors = colors.to_vec();
            Scene { layers: vec![layer] }
        };
        let night = gradient(&[0x06070cff, 0x06070cff]);
        assert_eq!((night.ground(&Tokens::LIGHT), night.ink(&Tokens::LIGHT)), (0x06070cff, Tokens::DARK.text));
        assert_eq!(gradient(&[0xffffffff]).ink(&Tokens::DARK), Tokens::LIGHT.text);
        assert_eq!(gradient(&[0x000000ff, 0x767676ff]).ink(&Tokens::LIGHT), Tokens::DARK.text, "on its lightest part too");
        assert_eq!(Scene::default().ink(&Tokens::LIGHT), Tokens::LIGHT.text, "over the page the theme's own text stays");
        let grey = Tokens { text: 0x808080ff, ..Tokens::LIGHT };
        assert_eq!(gradient(&[0x000000ff, 0xffffffff]).ink(&grey), grey.text, "no colour reads well, and the theme's own reads best");
    }

    #[test]
    fn names_read_on_the_accent_beneath_a_backdrop() {
        use crate::theme::{BUILT_IN, RETIRED, Source, parse};
        for (id, css) in BUILT_IN.iter().chain(&RETIRED) {
            let tokens = parse(css, Source::BuiltIn).unwrap().tokens;
            for accent in std::iter::once(tokens.accent).chain(crate::prefs::ACCENTS.map(|(_, c)| c << 8 | 0xff)) {
                assert_eq!(Scene::default().ink_on_wash(&Tokens { accent, ..tokens }), tokens.text, "{id}: {accent:08x}");
            }
        }
        let grey = Tokens { text: 0x6b7178ff, ..Tokens::LIGHT };
        assert_eq!(Scene::default().ink_on_wash(&grey), Tokens::LIGHT.text);
        let mut veil = Layer::new(Kind::named("gradient").unwrap());
        let mut veil = |alpha: u32| {
            veil.colors = vec![0xffffff00 | alpha];
            Scene { layers: vec![veil.clone()] }
        };
        let grey = Tokens { text: 0x5f656cff, accent: 0x000000ff, ..Tokens::LIGHT };
        assert_eq!((veil(0x40).ink(&grey), veil(0x40).ink_on_wash(&grey)), (grey.text, Tokens::LIGHT.text), "the accent shines through");
        assert_eq!(veil(0xff).ink_on_wash(&grey), grey.text, "an opaque one hides it");
    }

    #[test]
    fn a_creature_frame_is_cheap() {
        for src in [BUTTERFLIES, KOI] {
            let mut stage = Stage::new(creatures(src));
            let start = std::time::Instant::now();
            for step in 0..100 {
                let click = (step == 10).then_some(((1280., 720.), 0.));
                stage.frame((2560., 1440.), CARD, step as f32 / 24., &Input { pointer: Some((500., 300.)), click });
            }
            if !cfg!(debug_assertions) {
                assert!(start.elapsed().as_millis() < 600, "{:?} for 100 frames", start.elapsed());
            }
        }
    }
}
