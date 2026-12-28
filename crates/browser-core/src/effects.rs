// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::f32::consts::TAU;

pub const STILL: f32 = 0.4;

/// Frames per second the shells request while an effect is on screen in the active window.
pub const FPS: f32 = 24.;
pub const IDLE: std::time::Duration = std::time::Duration::from_secs(15);

pub fn awake(since_input: std::time::Duration) -> bool {
    since_input < IDLE
}

const APPKIT_RESTING_POINTER_JITTER: f32 = 4.;

pub fn moved(from: (f32, f32), to: (f32, f32)) -> bool {
    (from.0 - to.0).abs() + (from.1 - to.1).abs() >= APPKIT_RESTING_POINTER_JITTER
}
#[derive(Default)]
pub struct Clock {
    held: std::time::Duration,
    last: Option<std::time::Instant>,
}

impl Clock {
    pub fn tick(&mut self, now: std::time::Instant, awake: bool) -> Option<std::time::Duration> {
        if !awake {
            self.last = None;
            return None;
        }
        self.held += self.last.replace(now).map_or(std::time::Duration::ZERO, |last| now.saturating_duration_since(last));
        Some(self.held)
    }

    pub fn held(&self) -> std::time::Duration {
        self.held
    }
}
const MAX_PARTICLES: usize = 480;
/// Circles stacked in one flame tongue, base to tip.
const TONGUE: usize = 7;
const AURORA_BANDS: usize = 3;
const GLOW_SPEED: f32 = 260.;
const GLOW_TAIL_LENGTH: f32 = 150.;
const GLOW_TAIL: usize = 36;
const GLOW_OUT: f32 = 2.;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Effect {
    #[default]
    None,
    Glow,
    Flames,
    Aurora,
    Sparkle,
}

impl Effect {
    pub const ALL: [Effect; 5] = [Effect::None, Effect::Glow, Effect::Flames, Effect::Aurora, Effect::Sparkle];

    pub fn name(self) -> &'static str {
        match self {
            Effect::None => "none",
            Effect::Glow => "glow",
            Effect::Flames => "flames",
            Effect::Aurora => "aurora",
            Effect::Sparkle => "sparkle",
        }
    }

    pub fn parse(s: &str) -> Option<Effect> {
        Effect::ALL.into_iter().find(|e| e.name().eq_ignore_ascii_case(s))
    }

    /// How it is named in Settings.
    pub fn label(self) -> &'static str {
        match self {
            Effect::None => "None",
            Effect::Glow => "Glow",
            Effect::Flames => "Flames",
            Effect::Aurora => "Aurora",
            Effect::Sparkle => "Sparkle",
        }
    }

    pub fn fps(self) -> f32 {
        match self {
            Effect::None => 0.,
            _ => FPS,
        }
    }

    pub fn around_card(self) -> bool {
        matches!(self, Effect::Glow | Effect::Sparkle)
    }
}

pub const MAX_COLORS: usize = 3;

/// The effects Settings once offered by name, as their official catalog files byte for byte, so a
/// choice of one becomes its official copy without a download.
pub const RETIRED: [(&str, &str); 4] = [
    ("glow", include_str!("../effects/glow.css")),
    ("flames", include_str!("../effects/flames.css")),
    ("aurora", include_str!("../effects/aurora.css")),
    ("sparkle", include_str!("../effects/sparkle.css")),
];

/// What the shells draw: an effect, its colours (`0xRRGGBBAA`, used in turn by successive
/// particles), and its intensity and speed in 0..1. Intensity 1 and speed 0.5 are the original look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    pub kind: Effect,
    pub(crate) colors: [u32; MAX_COLORS],
    pub(crate) count: usize,
    pub intensity: f32,
    pub speed: f32,
}

impl From<Effect> for Style {
    fn from(kind: Effect) -> Style {
        Style::new(kind, &[], 100, 50)
    }
}

impl Style {
    /// `intensity` and `speed` are percentages; colours past `MAX_COLORS` are left out.
    pub fn new(kind: Effect, colors: &[u32], intensity: u8, speed: u8) -> Style {
        let mut own = [0; MAX_COLORS];
        let count = colors.len().min(MAX_COLORS);
        own[..count].copy_from_slice(&colors[..count]);
        Style { kind, colors: own, count, intensity: f32::from(intensity.min(100)) / 100., speed: f32::from(speed.min(100)) / 100. }
    }

    /// The theme's own effect, in the theme's effect colours.
    pub fn from_theme(tokens: &crate::theme::Tokens) -> Style {
        let colors: Vec<u32> = std::iter::once(tokens.search_color()).chain(tokens.search_colors.iter().flatten().copied()).collect();
        Style::new(tokens.search_effect, &colors, tokens.search_intensity, tokens.search_speed)
    }

    pub fn colors(&self) -> &[u32] {
        &self.colors[..self.count]
    }

    /// The colour of the `i`th particle of a frame.
    pub fn color(&self, i: usize) -> Option<u32> {
        self.colors().get(i % self.count.max(1)).copied()
    }

    /// This style, in `fallback`'s colours when it has none of its own.
    pub fn or_colors(self, fallback: &Style) -> Style {
        if self.count > 0 { self } else { Style { colors: fallback.colors, count: fallback.count, ..self } }
    }

    /// The time `frame` and `pulse` take after `elapsed` of animation: the still frame first, then
    /// running at this style's speed, wrapped so `f32` keeps sub-frame precision on long uptimes.
    pub fn clock(&self, elapsed: std::time::Duration) -> f32 {
        STILL + ((elapsed.as_secs_f64() * f64::from(0.25 + 1.5 * self.speed)) % 600.) as f32
    }

    /// The glow ring's strength at `t`.
    pub fn pulse(&self, t: f32) -> f32 {
        pulse(t) * self.intensity
    }
}

/// The colour of a particle of `heat` for an effect colour `(r, g, b)` in 0..1: warm colours burn
/// towards gold, cool ones (blue fire, sparkle on a blue accent) towards white.
pub fn tint((r, g, b): (f32, f32, f32), heat: f32) -> (f32, f32, f32) {
    let hot = if r > b { (1., 0.82, 0.32) } else { (0.94, 0.98, 1.) };
    let mix = |a: f32, b: f32| a + (b - a) * heat.clamp(0., 1.);
    (mix(r, hot.0), mix(g, hot.1), mix(b, hot.2))
}

pub type Paint = ((f32, f32, f32), f32);

pub fn shade(p: &Particle, color: (f32, f32, f32)) -> (Paint, Option<Paint>) {
    let glow = tint(color, p.heat);
    let glint = (p.glint > 0.05).then(|| (tint(glow, 0.7), p.alpha * p.glint));
    ((glow, (p.alpha * 1.25).min(1.)), glint)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Particle {
    pub x: f32,
    pub y: f32,
    pub radius: f32,
    pub alpha: f32,
    pub heat: f32,
    pub glint: f32,
}

/// How far particles may reach outside the field, so the shell can size the layer behind it.
pub fn reach(effect: Effect, height: f32) -> (f32, f32) {
    let (side, rise) = span(effect, height);
    let halo = match effect {
        Effect::None => 0.,
        Effect::Glow => GLOW_BLUR + GLOW_SPREAD,
        Effect::Flames => 16. * HALO,
        Effect::Aurora => height * 0.4 * HALO,
        Effect::Sparkle => 6.5 * HALO,
    };
    ((side + halo).min(MAX_SIDE), rise + halo)
}

/// The most an effect reaches sideways past the field: the shells' padding around the search card.
pub const MAX_SIDE: f32 = 16.;

/// The glow ring's blur and spread, in points; together they stay within `MAX_SIDE`.
pub const GLOW_BLUR: f32 = 12.;
pub const GLOW_SPREAD: f32 = 2.;

pub const HALO: f32 = 1.8;
pub const GLOW_CORE: f32 = 0.75;
pub const GLINT: f32 = 0.3;
pub const GLOW_SIGMA: f32 = (HALO - GLOW_CORE) / 3.;
pub const GLOW_STOPS: [(f32, f32); 4] = [(0., 0.9), (0.42, 0.45), (0.67, 0.1), (1., 0.)];

/// How far particle centres travel outside the field.
fn span(effect: Effect, height: f32) -> (f32, f32) {
    match effect {
        Effect::None | Effect::Glow | Effect::Sparkle => (0., 0.),
        Effect::Flames => (6., height * 1.1),
        Effect::Aurora => (0., height * 0.6),
    }
}

/// The glow ring's strength at `t`, between 0.35 and 1.
pub fn pulse(t: f32) -> f32 {
    0.675 + 0.325 * (t * std::f32::consts::TAU / 2.4).sin()
}

struct Edge {
    width: f32,
    height: f32,
    corner: f32,
    out: f32,
    length: f32,
}

impl Edge {
    fn new(width: f32, height: f32, corner: f32, out: f32) -> Edge {
        let corner = corner.clamp(0., width.min(height) / 2.);
        let length = 2. * (width + height - 4. * corner) + TAU * (corner + out);
        Edge { width, height, corner, out, length }
    }

    fn at(&self, along: f32) -> (f32, f32) {
        let (w, h, r, o) = (self.width, self.height, self.corner, self.out);
        let arc = TAU / 4. * (r + o);
        let mut d = along.rem_euclid(self.length);
        let legs = [
            (w - 2. * r, (r, -o), (1., 0.), (w - r, r)),
            (h - 2. * r, (w + o, r), (0., 1.), (w - r, h - r)),
            (w - 2. * r, (w - r, h + o), (-1., 0.), (r, h - r)),
            (h - 2. * r, (-o, h - r), (0., -1.), (r, r)),
        ];
        for ((len, (sx, sy), (dx, dy), (cx, cy)), turn) in legs.into_iter().zip([-0.25, 0., 0.25, 0.5_f32]) {
            if d <= len {
                return (sx + dx * d, sy + dy * d);
            }
            d -= len;
            if d <= arc {
                let angle = (turn + d / arc / 4.) * TAU;
                return (cx + (r + o) * angle.cos(), cy + (r + o) * angle.sin());
            }
            d -= arc;
        }
        (r, -o)
    }
}

/// A stable pseudo-random value in 0..1 for particle `i` and salt `k`.
fn hash(i: u32, k: u32) -> f32 {
    let mut h = i.wrapping_mul(0x9e37_79b9) ^ k.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    (h & 0xffff) as f32 / 65_535.
}

/// The particles of `style` at `t` seconds; `STILL` is the one frame drawn with Reduce Motion.
pub fn frame(style: &Style, width: f32, height: f32, corner: f32, t: f32) -> Vec<Particle> {
    let mut particles = particles(style.kind, width, height, corner, t);
    for p in &mut particles {
        p.alpha *= style.intensity;
    }
    particles
}

fn particles(effect: Effect, width: f32, height: f32, corner: f32, t: f32) -> Vec<Particle> {
    if !(width.is_finite() && height.is_finite() && t.is_finite()) || width <= 0. || height <= 0. {
        return Vec::new();
    }
    let count = ((width / 10.) as usize).clamp(8, MAX_PARTICLES);
    let (_, rise) = span(effect, height);
    let particles: Vec<Particle> = match effect {
        Effect::None => Vec::new(),
        Effect::Glow if t == STILL => Vec::new(),
        Effect::Glow => {
            let edge = Edge::new(width, height, corner, GLOW_OUT);
            let head = t * GLOW_SPEED;
            (0..GLOW_TAIL)
                .map(|k| {
                    let f = k as f32 / GLOW_TAIL as f32;
                    let (x, y) = edge.at(head - f * GLOW_TAIL_LENGTH.min(edge.length / 2.));
                    let fade = (1. - f).powf(1.6);
                    Particle { x, y, radius: 1.8 + 4.2 * fade, alpha: fade.sqrt(), heat: fade, glint: fade * fade }
                })
                .collect()
        }
        Effect::Flames => {
            let tongues = ((width / 12.) as usize).clamp(4, MAX_PARTICLES / (TONGUE + 1));
            let mut out = Vec::with_capacity(tongues * TONGUE + tongues);
            for i in 0..tongues as u32 {
                let phase = hash(i, 5) * TAU;
                let slow = (t * (3.5 + hash(i, 4) * 3.) + phase).sin();
                let fast = (t * (9. + hash(i, 9) * 6.) + phase * 1.7).sin();
                let flicker = 0.7 + 0.2 * slow + 0.1 * fast;
                let tall = rise * (0.45 + 0.55 * hash(i, 6)) * flicker;
                let base = (i as f32 + 0.5) / tongues as f32 * width + (t * 0.8 + phase).sin() * 2.;
                for k in 0..TONGUE {
                    let f = k as f32 / (TONGUE - 1) as f32;
                    let wave = (t * 6. + i as f32 * 1.3 - f * 2.4).sin() * 0.7 + (t * 11. + i as f32 * 0.7 - f * 3.2).sin() * 0.3;
                    out.push(Particle {
                        x: base + wave * f.powf(1.3) * 6.,
                        y: height * 0.12 - f * tall,
                        radius: (11. + hash(i, 7) * 5.) * (1. - f * 0.75),
                        alpha: (1. - f * 0.5) * (0.75 + 0.25 * flicker),
                        heat: (1. - f).powf(1.5),
                        glint: 0.35 * (1. - f).powi(4),
                    });
                }
            }
            for i in 0..tongues as u32 {
                let life = 1.1 + hash(i, 1) * 0.9;
                let p = ((t + hash(i, 2) * life) % life) / life;
                let twinkle = 0.65 + 0.35 * (t * (14. + hash(i, 10) * 8.) + i as f32).sin();
                out.push(Particle {
                    x: (hash(i, 3) * width + (t * 2.2 + i as f32).sin() * 10. * p).clamp(0., width),
                    y: -p * rise,
                    radius: (1.8 + hash(i, 8) * 2.) * (1. - 0.4 * p),
                    alpha: (1. - p) * 0.95 * twinkle,
                    heat: 0.85 * (1. - p),
                    glint: 0.7 * (1. - p) * twinkle,
                });
            }
            out
        }
        Effect::Aurora => {
            let n = ((width / 14.) as usize).clamp(12, 96);
            (0..AURORA_BANDS)
                .flat_map(|band| {
                    let b = band as f32;
                    (0..n).map(move |j| {
                        let along = (j as f32 + 0.5) / n as f32;
                        let wave = (along * TAU * (1.1 + 0.35 * b) + t * (0.45 + 0.15 * b) + b * 2.1).sin();
                        let ray = 0.7 + 0.3 * (along * 23. - t * (1.1 + 0.3 * b) + b).sin();
                        let ends = (along * std::f32::consts::PI).sin().sqrt();
                        Particle {
                            x: along * width,
                            y: -rise * (0.12 + 0.2 * b + 0.1 * wave),
                            radius: height * (0.3 + 0.08 * ray),
                            alpha: (0.06 + 0.16 * ray) * ends * (1. - 0.25 * b),
                            heat: 0.1 * b + 0.1 * ray,
                            glint: 0.,
                        }
                    })
                })
                .collect()
        }
        Effect::Sparkle => {
            let edge = Edge::new(width, height, corner, 0.);
            (0..count as u32)
                .map(|i| {
                    let (x, y) = edge.at((hash(i, 1) + t * 0.015 * (0.5 + hash(i, 4))) * edge.length);
                    let beat = (t * (0.5 + hash(i, 2) * 0.8) + hash(i, 3)).fract();
                    let flash = if beat < 0.12 { beat / 0.12 } else { (1. - (beat - 0.12) / 0.88).powi(3) };
                    Particle { x, y, radius: 1.8 + flash * 4.6, alpha: flash, heat: flash, glint: flash }
                })
                .collect()
        }
    };
    let (side, _) = reach(effect, height);
    particles
        .into_iter()
        .map(|p| {
            let edge = p.radius * HALO - side;
            Particle { x: p.x.clamp(edge.min(width / 2.), (width - edge).max(width / 2.)), ..p }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_heat_by_warmth() {
        assert_eq!(tint((1., 0.4, 0.), 1.), (1., 0.82, 0.32), "warm burns gold");
        assert_eq!(tint((0.1, 0.4, 0.8), 1.), (0.94, 0.98, 1.), "cool burns white");
        assert_eq!(tint((0.2, 0.3, 0.4), 0.), (0.2, 0.3, 0.4));
        assert!(Style::from(Effect::Glow).clock(std::time::Duration::from_secs(3 * 86_400)) < 600. + STILL);
        assert_eq!((Effect::None.fps(), Effect::Glow.fps(), Effect::Flames.fps()), (0., FPS, FPS));
    }

    #[test]
    fn animations_hold_after_15_seconds_without_input() {
        assert!(awake(std::time::Duration::ZERO));
        assert!(awake(IDLE - std::time::Duration::from_millis(1)));
        assert!(!awake(IDLE));
        assert!(!awake(std::time::Duration::from_secs(3600)));
        assert!(!moved((10., 10.), (11., 10.)));
        assert!(moved((10., 10.), (14., 10.)));
        assert!(moved((10., 10.), (8., 8.)));
    }

    #[test]
    fn the_clock_adds_time_only_between_awake_ticks() {
        use std::time::{Duration, Instant};
        let (mut clock, t0) = (Clock::default(), Instant::now());
        let at = |s| t0 + Duration::from_secs(s);
        assert_eq!(clock.tick(at(0), true), Some(Duration::ZERO));
        assert_eq!(clock.tick(at(1), true), Some(Duration::from_secs(1)));
        assert_eq!(clock.tick(at(100), false), None);
        assert_eq!(clock.held(), Duration::from_secs(1));
        assert_eq!(clock.tick(at(200), true), Some(Duration::from_secs(1)), "the first tick after a pause adds nothing");
        assert_eq!(clock.tick(at(201), true), Some(Duration::from_secs(2)));
    }

    #[test]
    fn names_round_trip_and_none_draws_nothing() {
        for e in Effect::ALL {
            assert_eq!(Effect::parse(e.name()), Some(e));
        }
        assert_eq!(Effect::parse("FLAMES"), Some(Effect::Flames));
        assert_eq!(Effect::parse("fire"), None);
        assert!(particles(Effect::None, 500., 40., 16., 1.).is_empty());
        assert!((0..100).all(|i| (0.35..=1.).contains(&pulse(i as f32 * 0.1))));
    }

    #[test]
    fn the_glow_fits_where_the_shells_clip() {
        let (side, rise) = reach(Effect::Glow, 54.);
        assert!((GLOW_BLUR + GLOW_SPREAD..=MAX_SIDE).contains(&side) && GLOW_BLUR + GLOW_SPREAD <= rise);
        for effect in Effect::ALL {
            assert!(reach(effect, 54.).0 <= MAX_SIDE, "{effect:?}");
        }
    }

    #[test]
    fn particles_stay_in_reach_bounded_and_deterministic() {
        for effect in [Effect::Glow, Effect::Flames, Effect::Aurora, Effect::Sparkle] {
            for (w, h) in [(40., 30.), (560., 48.), (4000., 60.)] {
                let (side, rise) = reach(effect, h);
                for step in 0..200 {
                    let t = step as f32 / FPS;
                    let frame = particles(effect, w, h, 16., t);
                    assert!(!frame.is_empty() && frame.len() <= MAX_PARTICLES, "{effect:?}");
                    for p in &frame {
                        let halo = p.radius * HALO;
                        assert!(p.x - halo >= -side && p.x + halo <= w + side, "{effect:?} x {} r {}", p.x, p.radius);
                        assert!(p.y - halo >= -rise && p.y + halo <= h + side, "{effect:?} y {} r {}", p.y, p.radius);
                        assert!([p.alpha, p.heat, p.glint].iter().all(|v| (0. ..=1.).contains(v)) && p.radius >= 0., "{effect:?} {p:?}");
                    }
                }
                assert_eq!(particles(effect, w, h, 16., 1.25), particles(effect, w, h, 16., 1.25));
            }
        }
        assert!(particles(Effect::Flames, f32::NAN, 40., 16., 1.).is_empty());
        assert!(particles(Effect::Flames, 400., 0., 16., 1.).is_empty());
    }

    #[test]
    fn flames_flicker_and_their_embers_rise() {
        let (a, b) = (particles(Effect::Flames, 400., 40., 16., 0.), particles(Effect::Flames, 400., 40., 16., 0.05));
        assert_eq!(a.len(), b.len());
        assert!(a.iter().zip(&b).filter(|(a, b)| a != b).count() > a.len() * 3 / 4, "most of the fire moves between frames");
        let embers = (400. / 12.) as usize;
        let rising = a[a.len() - embers..].iter().zip(&b[b.len() - embers..]).filter(|(a, b)| b.y < a.y).count();
        assert!(rising > embers / 2, "embers rise: {rising} of {embers}");
        assert!(a.iter().any(|p| p.heat > 0.9 && p.radius > 8.), "a hot, wide base");
    }

    #[test]
    fn the_glow_light_runs_around_the_edge_with_its_tail_behind() {
        let (w, h, r) = (400., 50., 16.);
        let outside = |p: &Particle| {
            let (qx, qy) = ((p.x - w / 2.).abs() - (w / 2. - r), (p.y - h / 2.).abs() - (h / 2. - r));
            qx.max(0.).hypot(qy.max(0.)) + qx.max(qy).min(0.) - r
        };
        let at = |t: f32| particles(Effect::Glow, w, h, r, t);
        let head = |t: f32| at(t)[0];
        for step in 0..60 {
            assert!(at(step as f32 * 0.1).iter().all(|p| (outside(p) - GLOW_OUT).abs() < 0.01), "hugs the rounded outline");
        }
        assert!(head(0.5).x > head(0.).x, "runs clockwise along the top");
        assert!(particles(Effect::Glow, w, h, r, STILL).is_empty(), "a still glow is only its ring");
        assert!(at(0.5).windows(2).all(|p| p[0].alpha >= p[1].alpha), "brightest at the head");
        let lap = Edge::new(w, h, r, GLOW_OUT).length / GLOW_SPEED;
        let (a, b) = (head(0.3), head(0.3 + lap));
        assert!((a.x - b.x).abs() < 0.05 && (a.y - b.y).abs() < 0.05, "one lap comes back round");
    }

    #[test]
    fn aurora_waves_in_bands_that_fade_at_the_ends() {
        let a = particles(Effect::Aurora, 600., 50., 16., 2.);
        assert_eq!(a.len() % AURORA_BANDS, 0);
        let band = &a[..a.len() / AURORA_BANDS];
        let brightest = band.iter().map(|p| p.alpha).fold(0., f32::max);
        assert!(a.iter().all(|p| p.heat < 0.35), "the curtains keep the effect's colour");
        assert!(band[0].alpha < brightest * 0.3 && band[band.len() - 1].alpha < brightest * 0.3, "ends fade");
        let b = particles(Effect::Aurora, 600., 50., 16., 3.);
        assert!(a.iter().zip(&b).filter(|(a, b)| (a.y - b.y).abs() > 0.5).count() > a.len() / 2, "the curtains wave");
    }

    #[test]
    fn sparkle_flashes_and_glides() {
        let frames: Vec<Vec<Particle>> = (0..48).map(|i| particles(Effect::Sparkle, 400., 50., 16., i as f32 / FPS)).collect();
        assert!(frames.iter().flatten().any(|p| p.alpha > 0.95) && frames.iter().flatten().any(|p| p.alpha < 0.05), "flashes on and off");
        assert!(frames[0].iter().zip(&frames[47]).filter(|(a, b)| a.x != b.x || a.y != b.y).count() > frames[0].len() / 2, "glides");
    }

    #[test]
    fn the_gradient_stops_follow_the_blurred_disc() {
        let half = |d: f32| 0.5 * (1. + erf(d / (GLOW_SIGMA * std::f32::consts::SQRT_2)));
        for (at, share) in GLOW_STOPS {
            let r = at * HALO;
            let blurred = half(GLOW_CORE - r) - half(-GLOW_CORE - r);
            assert!((blurred - share).abs() < 0.08, "at {at}: disc {blurred}, stop {share}");
        }
    }

    fn erf(x: f32) -> f32 {
        let t = 1. / (1. + 0.327_591_1 * x.abs());
        let y = 1. - (((((1.061_405_4 * t - 1.453_152_1) * t) + 1.421_413_8) * t - 0.284_496_74) * t + 0.254_829_6) * t * (-x * x).exp();
        y.copysign(x)
    }

    #[test]
    fn shading_caps_the_glow_and_drops_faint_glints() {
        let p = Particle { x: 0., y: 0., radius: 4., alpha: 1., heat: 1., glint: 0.04 };
        let ((_, glow), glint) = shade(&p, (0.1, 0.4, 0.8));
        assert_eq!((glow, glint), (1., None));
        let ((_, glow), glint) = shade(&Particle { alpha: 0.4, glint: 0.5, ..p }, (0.1, 0.4, 0.8));
        assert_eq!((glow, glint.map(|g| g.1)), (0.5, Some(0.2)));
    }

    #[test]
    fn the_original_style_draws_the_original_frames() {
        for kind in Effect::ALL {
            let style = Style::new(kind, &[0x1f75b0ff], 100, 50);
            assert_eq!(style, Style::from(kind).or_colors(&style));
            for step in 0..120 {
                let t = step as f32 / FPS;
                assert_eq!(frame(&style, 480., 48., 16., t), particles(kind, 480., 48., 16., t), "{kind:?} at {t}");
                assert_eq!(style.pulse(t), pulse(t));
            }
            assert_eq!(frame(&style, 480., 48., 16., STILL), particles(kind, 480., 48., 16., STILL));
        }
    }

    #[test]
    fn speed_scales_time_and_intensity_scales_alpha() {
        let fast = Style::new(Effect::Flames, &[], 100, 100);
        let faint = Style::new(Effect::Flames, &[], 40, 50);
        let normal = Style::new(Effect::Flames, &[], 100, 50);
        for step in 1..60u32 {
            let elapsed = std::time::Duration::from_secs_f32(step as f32 / FPS);
            assert!((fast.clock(elapsed) - STILL - (normal.clock(elapsed) - STILL) * 1.75).abs() < 1e-4, "speed 100 runs 1.75 times as fast");
            let t = normal.clock(elapsed);
            assert_eq!(frame(&normal, 400., 40., 16., t), particles(Effect::Flames, 400., 40., 16., t), "speed 50 and intensity 100 are today's look");
            let (a, b) = (frame(&faint, 400., 40., 16., t), particles(Effect::Flames, 400., 40., 16., t));
            assert!(a.iter().zip(&b).all(|(a, b)| (a.alpha - b.alpha * 0.4).abs() < 1e-6 && a.x == b.x && a.glint == b.glint));
        }
        let slow = Style::new(Effect::Aurora, &[], 100, 0);
        assert!((slow.clock(std::time::Duration::from_secs(4)) - STILL - 1.).abs() < 1e-4, "speed 0 runs at a quarter");
        for speed in [0, 50, 100] {
            let style = Style::new(Effect::Glow, &[], 100, speed);
            assert_eq!(style.clock(std::time::Duration::ZERO), STILL, "every speed starts on the still frame");
            assert_eq!(style.pulse(STILL), pulse(STILL), "the still frame does not depend on the speed");
        }
        assert!(frame(&Style::new(Effect::Sparkle, &[], 0, 50), 400., 40., 16., 1.).iter().all(|p| p.alpha == 0.));
        assert_eq!(Style::new(Effect::Glow, &[], 50, 50).pulse(1.), pulse(1.) * 0.5);
        assert_eq!(Style::new(Effect::Glow, &[], 250, 250), Style::new(Effect::Glow, &[], 100, 100), "percentages cap at 100");
    }

    #[test]
    fn colours_cycle_over_the_particles() {
        let style = Style::new(Effect::Sparkle, &[1, 2, 3, 4], 100, 50);
        assert_eq!(style.colors(), [1, 2, 3], "at most three");
        assert_eq!((0..7).map(|i| style.color(i).unwrap()).collect::<Vec<_>>(), [1, 2, 3, 1, 2, 3, 1]);
        let one = Style::new(Effect::Sparkle, &[9], 100, 50);
        assert!((0..5).all(|i| one.color(i) == Some(9)));
        assert_eq!(Style::from(Effect::Glow).color(0), None);
        assert_eq!(Style::from(Effect::Glow).or_colors(&style).colors(), [1, 2, 3]);
        assert_eq!(one.or_colors(&style).colors(), [9], "its own colours win");
    }

    #[test]
    fn a_frame_is_cheap() {
        let start = std::time::Instant::now();
        let style = Style::from(Effect::Flames);
        for step in 0..1_000 {
            frame(&style, 1200., 48., 16., step as f32 / FPS);
        }
        if !cfg!(debug_assertions) {
            assert!(start.elapsed().as_millis() < 20, "{:?} for 1 000 frames", start.elapsed());
        }
    }
}
