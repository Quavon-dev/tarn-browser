// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-FileCopyrightText: 2026 drewdi
// SPDX-FileCopyrightText: 2026 Stephen Zhang
// SPDX-License-Identifier: GPL-3.0-or-later AND MIT
//! The `creature` backdrop layer: a flock of one species declared in the file. These are the
//! parsed, bounded values; `creature_file` reads them from untrusted CSS.

use crate::formula::{Budget, Context, Env, Formula, LIMIT, Scope};

pub const MAX_CREATURE_LAYERS: usize = 2;
pub const MAX_NAMED: usize = 24;
pub const MAX_PART_NAMED: usize = 8;
pub const MAX_MODES: usize = 4;
pub const MAX_PARTS: usize = 24;
pub const MAX_AREA_PARTS: usize = 16;
pub const MAX_ZONES: usize = 12;
pub const MAX_JOINTS: usize = 8;
pub const MAX_POINTS: usize = 12;
pub const MAX_GLYPHS: usize = 16;
pub const MAX_NAME: usize = 24;
/// Formula steps of one creature, all formulas together.
pub const MAX_CREATURE_NODES: usize = 4096;
/// Formula steps one sample may run, summed over the area parts.
pub const MAX_SAMPLE_NODES: usize = 1500;

/// A number property: a formula whose result is clamped to `lo..=hi`.
#[derive(Clone, Debug, PartialEq)]
pub struct Num {
    pub f: Formula,
    pub lo: f64,
    pub hi: f64,
}

impl Num {
    pub fn constant(v: f64, lo: f64, hi: f64) -> Num {
        Num { f: Formula::constant(v), lo, hi }
    }

    fn of(src: &str, context: Context, lo: f64, hi: f64) -> Num {
        let f = Formula::parse(src, &Scope { context, own: &[], named: &[] }).expect("a built-in default formula");
        Num { f, lo, hi }
    }

    pub fn eval(&self, env: &mut Env, budget: &mut Budget) -> Option<f64> {
        self.f.eval(env, budget).map(|v| v.clamp(self.lo, self.hi))
    }
}

pub type Point = (Num, Num);

pub fn point(u: f64, v: f64) -> Point {
    (Num::constant(u, -LIMIT, LIMIT), Num::constant(v, -LIMIT, LIMIT))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Direction {
    Degrees(f32),
    Corner,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Steer {
    Velocity,
    Heading,
    Still,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Facing {
    Velocity,
    Aim,
    Course,
    None,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Click {
    #[default]
    Startle,
    Food,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Impulse {
    #[default]
    Push,
    Ahead,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toward {
    Away,
    Ahead,
    Course,
}

/// What a startle does: the impulse, an optional mode (by index) with its aim, and a clock resync.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Startle {
    pub impulse: Impulse,
    pub mode: Option<(usize, Toward)>,
    pub resync: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Food {
    pub pellets: usize,
    pub spread: f32,
    pub life: f32,
}

/// Motion properties. On the creature every field is set; in a mode, `None` keeps the creature's.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Motion {
    pub steer: Option<Steer>,
    /// How hard `steer: velocity` pulls toward the aim.
    pub grip: Option<Num>,
    pub aim: Option<Num>,
    pub pace: Option<Num>,
    pub thrust: Option<Num>,
    pub drag: Option<Num>,
    pub jitter: Option<Num>,
    pub push: Option<Point>,
    pub face: Option<(Facing, f32)>,
    pub face_offset: Option<Num>,
    pub turn_rate: Option<Num>,
    pub phase_rate: Option<Num>,
    pub gait_rate: Option<Num>,
    pub yaw: Option<Num>,
    pub grow: Option<Num>,
    pub light: Option<Num>,
    pub tilt: Option<Num>,
}

impl Motion {
    pub fn creature() -> Motion {
        let any = |v| Some(Num::constant(v, -LIMIT, LIMIT));
        Motion {
            steer: Some(Steer::Velocity),
            grip: Some(Num::of("grip", Context::Creature, 0., 20.)),
            aim: any(0.),
            pace: Some(Num::constant(1., 0., 8.)),
            thrust: Some(Num::constant(0., -8., 8.)),
            drag: Some(Num::constant(0., 0., 10.)),
            jitter: Some(Num::constant(0., 0., 5.)),
            push: Some(point(0., 0.)),
            face: Some((Facing::Velocity, 7.)),
            face_offset: any(0.),
            turn_rate: Some(Num::of("0.9 * grip", Context::Creature, 0., 20.)),
            phase_rate: Some(Num::constant(0., -60., 60.)),
            gait_rate: Some(Num::constant(0., -60., 60.)),
            yaw: any(0.),
            grow: Some(Num::constant(1., 0.2, 3.)),
            light: Some(Num::constant(1., 0., 3.)),
            tilt: any(0.),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mode {
    pub name: String,
    pub duration: Num,
    /// Next modes by index with their weights; empty means back to the first mode.
    pub next: Vec<(usize, Num)>,
    pub ease: Option<f32>,
    /// Distance in spans and duration in seconds.
    pub hop: Option<(Num, Num)>,
    /// Radius in cells and amount.
    pub splash: Option<(f32, Num)>,
    pub motion: Motion,
}

impl Mode {
    pub fn new(name: String) -> Mode {
        let duration = Num::of("rand(0.5, 1.5)", Context::Entry, 0.05, 60.);
        Mode { name, duration, next: Vec::new(), ease: None, hop: None, splash: None, motion: Motion::default() }
    }
}

/// A colour without a formula: `0xRRGGBBAA`, the layer's palette entry (0-based) or the theme's
/// contrast colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Base {
    Rgba(u32),
    Palette(usize),
    Contrast,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Color {
    Base(Base),
    Mix(Base, Base, Num),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InkKind {
    Scale,
    Shimmer,
    Dark,
    Spot,
    Body,
    Glass,
    Lit,
    Glow,
    None,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Glyphs {
    Set(String),
    /// The line glyph nearest to this angle, in body radians, plus the drawn heading.
    Line(Formula),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ink {
    pub kind: InkKind,
    pub color: Color,
    pub glyphs: Option<Glyphs>,
    pub light: Option<Num>,
}

impl Default for Ink {
    fn default() -> Ink {
        Ink { kind: InkKind::Scale, color: Color::Base(Base::Palette(0)), glyphs: None, light: None }
    }
}

/// A zone paints a sample when its condition is true; `None` is `always`.
#[derive(Clone, Debug, PartialEq)]
pub struct Zone {
    pub when: Option<Formula>,
    pub ink: Ink,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Along,
    Across,
    Spine,
}

/// What every area part has besides its shape.
#[derive(Clone, Debug, PartialEq)]
pub struct Area {
    pub pivot: Point,
    pub turn: Num,
    pub squash: Num,
    pub stretch: Num,
    pub ink: Ink,
    pub zones: Vec<Zone>,
    /// Part-level named values, read by later ones and by the part's sample formulas.
    pub named: Vec<(String, Formula)>,
    /// How far the part fades into the background, instead of the creature's depth fade.
    pub fog: Option<Num>,
}

impl Default for Area {
    fn default() -> Area {
        Area {
            pivot: point(0., 0.),
            turn: Num::constant(0., -LIMIT, LIMIT),
            squash: Num::constant(1., 0.02, 4.),
            stretch: Num::constant(1., 0.02, 4.),
            ink: Ink::default(),
            zones: Vec::new(),
            named: Vec::new(),
            fog: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Ellipse { at: Point, size: (Num, Num), power: (Num, Num), edge: Num },
    Fan { root: Point, from: Num, to: Num, reach: Num, peak: Num, round: Num, scallop: (f32, usize) },
    Profile { axis: Axis, range: (Num, Num), width: Num, offset: Num, low: Option<Num>, high: Option<Num> },
    Chain { joints: Vec<[Num; 3]>, taper: Num },
    Polygon { points: Vec<Point> },
    Line { from: Point, to: Point, color: Color, glyph: Option<char>, tip: Option<(char, Option<Formula>)> },
    Strand { repeat: usize, segments: usize, path: Point, dots: bool, glyphs: Option<String>, glyph_index: Num, color: Color, fade: Num },
    Dot { at: Point, glyph: char, color: Color, fade: Num },
    Spot { at: Point, glyph: char, color: Color, fill: Color },
    Shed { at: Point, amount: Num },
}

impl Shape {
    pub const AREAS: [&str; 5] = ["ellipse", "fan", "profile", "chain", "polygon"];

    /// The part type named `name`, with its defaults.
    pub fn named(name: &str) -> Option<Shape> {
        let num = Num::constant;
        let any = |v| num(v, -LIMIT, LIMIT);
        let palette = Color::Base(Base::Palette(0));
        Some(match name {
            "ellipse" => Shape::Ellipse {
                at: point(0., 0.),
                size: (num(0.1, 0., 4.), num(0.1, 0., 4.)),
                power: (num(2., 0.5, 8.), num(2., 0.5, 8.)),
                edge: num(1., 0., 2.),
            },
            "fan" => Shape::Fan {
                root: point(0., 0.),
                from: any(-0.5),
                to: any(0.5),
                reach: num(0.3, 0., 4.),
                peak: num(0.5, 0.05, 0.95),
                round: num(1., 0.1, 4.),
                scallop: (0., 7),
            },
            "profile" => {
                Shape::Profile { axis: Axis::Along, range: (any(-0.5), any(0.5)), width: num(0.05, 0., 4.), offset: num(0., -4., 4.), low: None, high: None }
            }
            "chain" => Shape::Chain { joints: Vec::new(), taper: num(0., 0., 1.) },
            "polygon" => Shape::Polygon { points: Vec::new() },
            "line" => Shape::Line { from: point(0., 0.), to: point(0., 0.), color: palette, glyph: None, tip: None },
            "strand" => Shape::Strand {
                repeat: 1,
                segments: 8,
                path: point(0., 0.),
                dots: false,
                glyphs: None,
                glyph_index: num(0., 0., (MAX_GLYPHS - 1) as f64),
                color: palette,
                fade: num(0., 0., 1.),
            },
            "dot" => Shape::Dot { at: point(0., 0.), glyph: '.', color: palette, fade: num(0., 0., 1.) },
            "spot" => Shape::Spot { at: point(0., 0.), glyph: 'o', color: palette.clone(), fill: palette },
            "shed" => Shape::Shed { at: point(0., 0.), amount: num(0.1, 0., 2.) },
            _ => return None,
        })
    }

    /// What a sample of this area part may read besides the common sample variables.
    pub fn own(&self) -> &'static [&'static str] {
        match self {
            Shape::Ellipse { .. } => &["x", "y", "r", "a"],
            Shape::Fan { .. } => &["a", "r"],
            Shape::Profile { .. } => &["s", "d", "q"],
            Shape::Chain { .. } => &["s", "q"],
            _ => &[],
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub name: String,
    pub when: Option<Formula>,
    pub mirror: bool,
    /// Points are in spine coordinates (along 0–1, across × span) instead of body ones.
    pub on_spine: bool,
    /// Set for area parts, `None` for strokes.
    pub area: Option<Area>,
    pub shape: Shape,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Creature {
    pub seed: Option<u32>,
    pub area: f32,
    pub density: f32,
    pub max: usize,
    pub scale: f32,
    pub size: f32,
    pub farthest: f32,
    pub far_bias: f32,
    pub fog: f32,
    pub cruise: f32,
    pub direction: Direction,
    pub sway: f32,
    pub spread: f32,
    pub grip: f32,
    /// Push strength and its range in depth.
    pub separation: (f32, f32),
    pub max_speed: f32,
    pub exit_margin: f32,
    pub variants: usize,
    pub extent: f32,
    pub detail: f32,
    pub shimmer: f32,
    pub sparkle: f32,
    pub trail: f32,
    pub trail_fade: f32,
    pub trail_color: Base,
    /// The colour of the cell grid drawn behind the layer, as the original's background.
    pub grid: Option<u32>,
    pub click: Click,
    pub startle: Startle,
    pub startle_time: Num,
    pub food: Food,
    pub seek: f32,
    pub food_color: u32,
    pub motion: Motion,
    /// Nodes and joint limit in radians.
    pub spine: Option<(usize, f32)>,
    pub wave: Num,
    pub alarm_fade: f32,
    pub phase_random: bool,
    pub named: Vec<(String, Formula)>,
    pub modes: Vec<Mode>,
    pub parts: Vec<Part>,
    /// Formula steps one sample runs at most, over the area parts kept.
    pub sample_cost: usize,
}

impl Default for Creature {
    fn default() -> Creature {
        Creature {
            seed: None,
            area: 75_000.,
            density: 1.,
            max: 64,
            scale: 1.,
            size: 1.,
            farthest: 0.45,
            far_bias: 1.6,
            fog: 0.75,
            cruise: 60.,
            direction: Direction::Degrees(49.),
            sway: 0.04,
            spread: 0.06,
            grip: 2.,
            separation: (300., 0.42),
            max_speed: 2.2,
            exit_margin: 1.,
            variants: 1,
            extent: 0.75,
            detail: 1.3,
            shimmer: 0.3,
            sparkle: 0.12,
            trail: 1.,
            trail_fade: 1.3,
            trail_color: Base::Palette(0),
            grid: None,
            click: Click::Startle,
            startle: Startle::default(),
            startle_time: Num::of("rand(0.6, 1.2)", Context::Entry, 0.1, 5.),
            food: Food { pellets: 9, spread: 70., life: 14. },
            seek: 0.,
            food_color: 0xe8b268ff,
            motion: Motion::creature(),
            spine: None,
            wave: Num::constant(0., -0.5, 0.5),
            alarm_fade: 0.7,
            phase_random: true,
            named: Vec::new(),
            modes: Vec::new(),
            parts: Vec::new(),
            sample_cost: 0,
        }
    }
}

impl Creature {
    /// The names after the built-in variables in a creature scope: named values, then modes.
    /// Sample scopes add the part's own named values after these.
    pub fn names(&self) -> Vec<String> {
        self.named.iter().map(|(n, _)| n.clone()).chain(self.modes.iter().map(|m| m.name.clone())).collect()
    }

    /// Whether it draws anything: a part other than `shed`.
    pub fn draws(&self) -> bool {
        self.parts.iter().any(|p| !matches!(p.shape, Shape::Shed { .. }))
    }
}
