// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Reads an `@tarn-layer creature` block: declarations, `--name` values, `@mode` and `@part`
//! blocks. Untrusted input: every count and range is bounded here, formulas by `formula`.

use std::cell::Cell;

use cssparser::Token;

use crate::backdrop::{Kind, Layer};
use crate::backdrop_file::{common, count, numbers, pick, quoted, within, word, words};
use crate::creature::*;
use crate::formula::{self, Context, Formula, LIMIT, Scope};
use crate::theme::{self, Entry, Node};

const ANY: (f64, f64) = (-LIMIT, LIMIT);
const INKS: [(&str, InkKind); 9] = [
    ("scale", InkKind::Scale),
    ("shimmer", InkKind::Shimmer),
    ("dark", InkKind::Dark),
    ("spot", InkKind::Spot),
    ("body", InkKind::Body),
    ("glass", InkKind::Glass),
    ("lit", InkKind::Lit),
    ("glow", InkKind::Glow),
    ("none", InkKind::None),
];

enum Bad {
    Ignored,
    Value(Option<String>),
}

const NO: Bad = Bad::Value(None);

type Set = Result<(), Bad>;

fn ok<T>(o: Option<T>) -> Result<T, Bad> {
    o.ok_or(NO)
}

fn warn(warnings: &mut Vec<String>, at: &str, prop: &str, bad: Bad) {
    warnings.push(match bad {
        Bad::Ignored => format!("@tarn-layer creature{at}: \"{prop}\" was ignored."),
        Bad::Value(None) => format!("@tarn-layer creature{at}: \"{prop}\" has a value Tarn cannot use; the default was kept."),
        Bad::Value(Some(why)) => format!("@tarn-layer creature{at}: \"{prop}\" has a value Tarn cannot use ({why}); the default was kept."),
    });
}

fn fresh(name: &str, taken: &[String]) -> bool {
    let b = name.as_bytes();
    (1..=MAX_NAME).contains(&b.len())
        && b[0].is_ascii_lowercase()
        && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'_')
        && !formula::reserved(name)
        && !taken.iter().any(|t| t == name)
}

/// One to `MAX_GLYPHS` printable ASCII glyphs; a space leaves the cell without one, so a set needs
/// a visible glyph too.
fn glyph_set(s: &str) -> Option<String> {
    ((1..=MAX_GLYPHS).contains(&s.len()) && s.bytes().all(|b| (0x20..0x7f).contains(&b)) && s.bytes().any(|b| b != b' ')).then(|| s.to_owned())
}

fn glyph(node: &Node) -> Option<char> {
    quoted(std::slice::from_ref(node)).and_then(glyph_set).filter(|s| s.len() == 1).and_then(|s| s.chars().next())
}

fn base(node: &Node) -> Option<Base> {
    match node {
        Node::Tok(Token::Ident(i)) if i.eq_ignore_ascii_case("contrast") => Some(Base::Contrast),
        Node::Block(Token::Function(f), inner) if f.eq_ignore_ascii_case("palette") => match words(inner).as_slice() {
            [n] => theme::number(std::slice::from_ref(*n)).filter(|v| v.fract() == 0. && (1. ..=4.).contains(v)).map(|v| Base::Palette(v as usize - 1)),
            _ => None,
        },
        _ => theme::color(std::slice::from_ref(node)).map(Base::Rgba),
    }
}

/// The comma-separated items of a value, each split into its words.
fn items<'a, 'i>(value: &'a [Node<'i>]) -> Vec<Vec<&'a Node<'i>>> {
    theme::split(value, |t| matches!(t, Token::Comma)).into_iter().map(words).collect()
}

/// What formulas read here, and the creature's running count of formula steps. Only sample
/// formulas read the names after the first `shared`: the part's own values.
struct Cx<'a> {
    names: &'a [String],
    shared: usize,
    own: &'static [&'static str],
    nodes: &'a Cell<usize>,
}

impl Cx<'_> {
    fn formula(&self, node: &Node, context: Context) -> Result<Formula, Bad> {
        let f = match node {
            Node::Tok(Token::Number { value, .. }) if value.is_finite() => Formula::constant(f64::from(*value)),
            Node::Tok(Token::QuotedString(s)) => {
                let (own, named) = if context == Context::Sample { (self.own, self.names) } else { (&[][..], &self.names[..self.shared]) };
                Formula::parse(s, &Scope { context, own, named }).map_err(|e| Bad::Value(Some(e.to_string())))?
            }
            _ => return Err(NO),
        };
        let total = self.nodes.get() + f.nodes();
        if total > MAX_CREATURE_NODES {
            return Err(Bad::Value(Some(format!("the creature's formulas have more than {MAX_CREATURE_NODES} parts in all"))));
        }
        self.nodes.set(total);
        Ok(f)
    }

    fn num(&self, node: &Node, context: Context, (lo, hi): (f64, f64)) -> Result<Num, Bad> {
        if let Node::Tok(Token::Number { value, .. }) = node
            && !(lo..=hi).contains(&f64::from(*value))
        {
            return Err(NO);
        }
        Ok(Num { f: self.formula(node, context)?, lo, hi })
    }

    fn one(&self, value: &[Node], context: Context, range: (f64, f64)) -> Result<Num, Bad> {
        match words(value).as_slice() {
            [n] => self.num(n, context, range),
            _ => Err(NO),
        }
    }

    fn pair_of(&self, nodes: &[&Node], context: Context, a: (f64, f64), b: (f64, f64)) -> Result<(Num, Num), Bad> {
        match nodes {
            [x, y] => Ok((self.num(x, context, a)?, self.num(y, context, b)?)),
            _ => Err(NO),
        }
    }

    fn pair(&self, value: &[Node], context: Context, a: (f64, f64), b: (f64, f64)) -> Result<(Num, Num), Bad> {
        self.pair_of(&words(value), context, a, b)
    }

    fn point(&self, value: &[Node], context: Context) -> Result<Point, Bad> {
        self.pair(value, context, ANY, ANY)
    }

    fn color(&self, node: &Node, context: Context) -> Result<Color, Bad> {
        let Node::Block(Token::Function(f), inner) = node else { return ok(base(node)).map(Color::Base) };
        if !f.eq_ignore_ascii_case("mix") {
            return ok(base(node)).map(Color::Base);
        }
        let args = items(inner);
        match args.iter().map(Vec::as_slice).collect::<Vec<_>>().as_slice() {
            [[a], [b], [k]] => Ok(Color::Mix(ok(base(a))?, ok(base(b))?, self.num(k, context, (0., 1.))?)),
            _ => Err(NO),
        }
    }

    fn color_value(&self, value: &[Node], context: Context) -> Result<Color, Bad> {
        match words(value).as_slice() {
            [n] => self.color(n, context),
            _ => Err(NO),
        }
    }

    fn glyphs(&self, inner: &[Node]) -> Result<Glyphs, Bad> {
        match words(inner).as_slice() {
            [Node::Tok(Token::QuotedString(s))] => ok(glyph_set(s)).map(Glyphs::Set),
            [Node::Block(Token::Function(f), angle)] if f.eq_ignore_ascii_case("line") => match words(angle).as_slice() {
                [n @ Node::Tok(Token::QuotedString(_))] => Ok(Glyphs::Line(self.formula(n, Context::Sample)?)),
                _ => Err(NO),
            },
            _ => Err(NO),
        }
    }

    fn ink(&self, nodes: &[&Node]) -> Result<Ink, Bad> {
        let Some((Node::Tok(Token::Ident(kind)), rest)) = nodes.split_first() else { return Err(NO) };
        let kind = ok(INKS.iter().find(|(n, _)| kind.eq_ignore_ascii_case(n)).map(|(_, k)| *k))?;
        let (mut ink, mut colored) = (Ink { kind, ..Ink::default() }, false);
        for node in rest {
            match node {
                Node::Block(Token::Function(f), inner) if f.eq_ignore_ascii_case("glyphs") && ink.glyphs.is_none() => ink.glyphs = Some(self.glyphs(inner)?),
                Node::Block(Token::Function(f), inner) if f.eq_ignore_ascii_case("light") && ink.light.is_none() => {
                    ink.light = Some(self.one(inner, Context::Sample, (0., 3.))?)
                }
                _ if !colored => {
                    ink.color = self.color(node, Context::Sample)?;
                    colored = true;
                }
                _ => return Err(NO),
            }
        }
        Ok(ink)
    }

    fn zone(&self, value: &[Node]) -> Result<Zone, Bad> {
        let nodes = words(value);
        let when = match nodes.first() {
            Some(Node::Tok(Token::Ident(a))) if a.eq_ignore_ascii_case("always") => None,
            Some(n @ Node::Tok(Token::QuotedString(_))) => Some(self.formula(n, Context::Sample)?),
            _ => return Err(NO),
        };
        Ok(Zone { when, ink: self.ink(&nodes[1..])? })
    }

    /// Named values in order, each reading only those above it; a refused one is 0.
    fn named(&self, decls: &[(String, &[Node])], first: usize, context: Context, at: &str, warnings: &mut Vec<String>) -> Vec<(String, Formula)> {
        let mut visible = self.names.to_vec();
        decls
            .iter()
            .enumerate()
            .map(|(k, (name, value))| {
                visible[first + k..first + decls.len()].iter_mut().for_each(String::clear);
                visible[first..first + k].clone_from_slice(&self.names[first..first + k]);
                let cx = Cx { names: &visible, shared: visible.len(), ..*self };
                let f = match words(value).as_slice() {
                    [n] => cx.formula(n, context),
                    _ => Err(NO),
                };
                let f = f.unwrap_or_else(|bad| {
                    warn(warnings, at, &format!("--{name}"), bad);
                    Formula::constant(0.)
                });
                (name.clone(), f)
            })
            .collect()
    }
}

type Decls<'a, 'i> = Vec<(String, &'a [Node<'i>])>;
type Rules<'a, 'i> = Vec<(&'a [Node<'i>], &'a [Node<'i>])>;

/// Splits a block into its declarations and nested rules, warning about malformed ones.
fn split<'a, 'i>(body: &'a [Node<'i>], at: &str, warnings: &mut Vec<String>) -> (Decls<'a, 'i>, Rules<'a, 'i>) {
    let (mut decls, mut rules) = (Vec::new(), Vec::new());
    for entry in theme::entries(body) {
        match entry {
            Entry::Decl(Some(d)) => decls.push(d),
            Entry::Decl(None) => warnings.push(format!("@tarn-layer creature{at}: a malformed declaration was ignored.")),
            Entry::Rule(prelude, body) => rules.push((prelude, body)),
        }
    }
    (decls, rules)
}

/// The `--name` declarations that name a fresh value, at most `max`; the rest are warned about.
fn take_named<'a, 'i>(
    decls: &[(String, &'a [Node<'i>])],
    taken: &mut Vec<String>,
    max: usize,
    at: &str,
    warnings: &mut Vec<String>,
) -> Vec<(String, &'a [Node<'i>])> {
    let mut out = Vec::new();
    for (prop, value) in decls.iter().filter(|(p, _)| p.starts_with("--")) {
        let name = &prop[2..];
        if !fresh(name, taken) {
            warnings.push(format!("@tarn-layer creature{at}: \"{prop}\" is not a usable name or is used twice; it was ignored."));
        } else if out.len() == max {
            warnings.push(format!("@tarn-layer creature{at}: named values after the first {max} were left out."));
        } else {
            taken.push(name.to_owned());
            out.push((name.to_owned(), *value));
        }
    }
    out
}

/// Reads the creature layer's body into `layer`.
pub(crate) fn read(layer: &mut Layer, body: &[Node], warnings: &mut Vec<String>) {
    let mut c = Creature::default();
    let (decls, rules) = split(body, "", warnings);
    let mut taken = Vec::new();
    let named = take_named(&decls, &mut taken, MAX_NAMED, "", warnings);
    let (mut modes, mut parts) = (Vec::new(), Vec::new());
    for (prelude, body) in rules {
        match words(prelude).as_slice() {
            [Node::Tok(Token::AtKeyword(k)), Node::Tok(Token::Ident(name))] if k.eq_ignore_ascii_case("mode") => {
                if !fresh(name, &taken) {
                    warnings.push(format!("@tarn-layer creature: @mode {name} is not a usable name or is used twice; it was ignored."));
                } else if modes.len() == MAX_MODES {
                    warnings.push(format!("@tarn-layer creature: modes after the first {MAX_MODES} were left out."));
                } else {
                    taken.push(name.to_string());
                    modes.push((name.to_string(), body));
                }
            }
            [Node::Tok(Token::AtKeyword(k)), Node::Tok(Token::Ident(kind)), Node::Tok(Token::Ident(name))] if k.eq_ignore_ascii_case("part") => {
                parts.push((kind.to_ascii_lowercase(), name.to_string(), body));
            }
            _ => warnings.push("@tarn-layer creature: only @mode <name> and @part <type> <name> blocks are read; another block was ignored.".to_owned()),
        }
    }
    let mode_names: Vec<String> = modes.iter().map(|(n, _)| n.clone()).collect();
    let names: Vec<String> = named.iter().map(|(n, _)| n.clone()).chain(mode_names.iter().cloned()).collect();
    let nodes = Cell::new(0);
    let cx = Cx { names: &names, shared: names.len(), own: &[], nodes: &nodes };
    c.named = cx.named(&named, 0, Context::Creature, "", warnings);
    for (prop, value) in decls.iter().filter(|(p, _)| !p.starts_with("--")) {
        let set = match common(layer, prop, value) {
            Some(true) => Ok(()),
            Some(false) => Err(NO),
            None => creature_prop(&mut c, prop, value, &cx, &mode_names),
        };
        if let Err(bad) = set {
            warn(warnings, "", prop, bad);
        }
    }
    c.modes = modes.iter().map(|(name, body)| read_mode(name, body, &cx, &mode_names, warnings)).collect();
    let (mut kept, mut areas, mut cost, mut over) = (Vec::new(), 0, 0, false);
    for (kind, name, body) in parts {
        let Some((part, part_cost)) = read_part(&kind, &name, body, &cx, &mut taken, c.spine.is_some(), warnings) else { continue };
        let area = part.area.is_some();
        if kept.len() == MAX_PARTS || (area && areas == MAX_AREA_PARTS) {
            warnings
                .push(format!("@tarn-layer creature: @part {name} is over the limit of {MAX_PARTS} parts, {MAX_AREA_PARTS} of them areas; it was left out."));
            continue;
        }
        if area {
            over |= cost + part_cost > MAX_SAMPLE_NODES;
            if over {
                warnings.push(format!("@tarn-layer creature: @part {name} would make a sample cost more than {MAX_SAMPLE_NODES} steps; it was left out."));
                continue;
            }
            cost += part_cost;
            areas += 1;
        }
        kept.push(part);
    }
    c.parts = kept;
    c.sample_cost = cost;
    if !c.draws() {
        warnings.push("@tarn-layer creature: the creature has no part to draw and draws nothing.".to_owned());
    }
    layer.kind = Kind::Creature(Box::new(c));
}

fn creature_prop(c: &mut Creature, prop: &str, value: &[Node], cx: &Cx, modes: &[String]) -> Set {
    let w = |lo, hi| ok(within(value, lo, hi));
    match prop {
        "seed" => c.seed = Some(ok(count(value, 0, 65_535))? as u32),
        "area" => c.area = w(5_000., 400_000.)?,
        "density" => c.density = w(0.1, 4.)?,
        "max" => c.max = ok(count(value, 1, 64))?,
        "scale" => c.scale = w(0.3, 3.)?,
        "size" => c.size = w(0.3, 2.5)?,
        "farthest" => c.farthest = w(0.1, 1.)?,
        "far-bias" => c.far_bias = w(0.3, 3.)?,
        "fog" => c.fog = w(0., 1.)?,
        "cruise" => c.cruise = w(5., 400.)?,
        "direction" => c.direction = if word(value).as_deref() == Some("corner") { Direction::Corner } else { Direction::Degrees(w(0., 360.)?) },
        "sway" => c.sway = w(0., 0.6)?,
        "spread" => c.spread = w(0., 0.8)?,
        "grip" => c.grip = w(0.2, 10.)?,
        "separation" => {
            c.separation = match numbers(value).as_deref() {
                Some(&[a]) if (0. ..=1000.).contains(&a) => (a, 0.42),
                Some(&[a, b]) if (0. ..=1000.).contains(&a) && (0.1..=1.).contains(&b) => (a, b),
                _ => return Err(NO),
            }
        }
        "max-speed" => c.max_speed = w(1., 6.)?,
        "exit-margin" => c.exit_margin = w(0.5, 3.)?,
        "variants" => c.variants = ok(count(value, 1, 8))?,
        "extent" => c.extent = w(0.2, 1.5)?,
        "detail" => c.detail = w(0.5, 2.)?,
        "shimmer" => c.shimmer = w(0., 1.)?,
        "sparkle" => c.sparkle = w(0., 0.5)?,
        "trail" => c.trail = w(0., 4.)?,
        "trail-fade" => c.trail_fade = w(0.05, 6.)?,
        "trail-color" => {
            c.trail_color = match words(value).as_slice() {
                [n] => ok(base(n))?,
                _ => return Err(NO),
            }
        }
        "grid" => c.grid = Some(ok(theme::color(value))?),
        "click" => c.click = ok(pick(value, &[("startle", Click::Startle), ("food", Click::Food)]))?,
        "startle" => c.startle = ok(startle(value, modes))?,
        "startle-time" => c.startle_time = cx.one(value, Context::Entry, (0.1, 5.))?,
        "food" => {
            c.food = match numbers(value).as_deref() {
                Some(&[n, spread, life]) if (0. ..=200.).contains(&spread) && (1. ..=30.).contains(&life) => {
                    Food { pellets: (n.round().max(0.) as usize).clamp(1, 16), spread, life }
                }
                _ => return Err(NO),
            }
        }
        "seek" => c.seek = w(0., 500.)?,
        "food-color" => c.food_color = ok(theme::color(value))?,
        "spine" => {
            c.spine = match numbers(value).as_deref() {
                Some(&[n, limit]) if (0.05..=1.).contains(&limit) => Some(((n.round().max(0.) as usize).clamp(4, 24), limit)),
                _ => return Err(NO),
            }
        }
        "wave" => c.wave = cx.one(value, Context::Spine, (-0.5, 0.5))?,
        "alarm-fade" => c.alarm_fade = w(0., 10.)?,
        "phase-start" => c.phase_random = ok(pick(value, &[("random", true), ("zero", false)]))?,
        _ => return motion(&mut c.motion, prop, value, cx, Context::Creature),
    }
    Ok(())
}

fn startle(value: &[Node], modes: &[String]) -> Option<Startle> {
    let w: Vec<String> = words(value).iter().map(|n| word(std::slice::from_ref(*n))).collect::<Option<_>>()?;
    let impulse = match w.first()?.as_str() {
        "push" => Impulse::Push,
        "ahead" => Impulse::Ahead,
        "none" => Impulse::None,
        _ => return None,
    };
    let mut rest = &w[1..];
    let mut mode = None;
    if let [name, toward, more @ ..] = rest
        && name != "resync"
    {
        let toward = match toward.as_str() {
            "away" => Toward::Away,
            "ahead" => Toward::Ahead,
            "course" => Toward::Course,
            _ => return None,
        };
        mode = Some((modes.iter().position(|m| m.eq_ignore_ascii_case(name))?, toward));
        rest = more;
    }
    let resync = match rest {
        [] => false,
        [r] if r == "resync" => true,
        _ => return None,
    };
    Some(Startle { impulse, mode, resync })
}

fn motion(m: &mut Motion, prop: &str, value: &[Node], cx: &Cx, aim: Context) -> Set {
    let one = |range| cx.one(value, Context::Creature, range).map(Some);
    match prop {
        "steer" => {
            let kinds = [("velocity", Steer::Velocity), ("heading", Steer::Heading), ("still", Steer::Still)];
            match words(value).as_slice() {
                [k] => m.steer = Some(ok(pick(std::slice::from_ref(*k), &kinds))?),
                [k, grip] if ok(pick(std::slice::from_ref(*k), &kinds))? == Steer::Velocity => {
                    m.grip = Some(cx.num(grip, Context::Creature, (0., 20.))?);
                    m.steer = Some(Steer::Velocity);
                }
                _ => return Err(NO),
            }
        }
        "aim" => m.aim = Some(cx.one(value, aim, ANY)?),
        "pace" => m.pace = one((0., 8.))?,
        "thrust" => m.thrust = one((-8., 8.))?,
        "drag" => m.drag = one((0., 10.))?,
        "jitter" => m.jitter = one((0., 5.))?,
        "push" => m.push = Some(cx.point(value, Context::Creature)?),
        "face" => {
            let facing = |n: &Node| {
                pick(std::slice::from_ref(n), &[("velocity", Facing::Velocity), ("aim", Facing::Aim), ("course", Facing::Course), ("none", Facing::None)])
            };
            m.face = Some(ok(match words(value).as_slice() {
                [k] => facing(k).map(|f| (f, 7.)),
                [k, rate] => facing(k).zip(within(std::slice::from_ref(*rate), 0., 20.)),
                _ => None,
            })?)
        }
        "face-offset" => m.face_offset = one(ANY)?,
        "turn-rate" => m.turn_rate = one((0., 20.))?,
        "phase-rate" => m.phase_rate = one((-60., 60.))?,
        "gait-rate" => m.gait_rate = one((-60., 60.))?,
        "yaw" => m.yaw = one(ANY)?,
        "grow" => m.grow = one((0.2, 3.))?,
        "light" => m.light = one((0., 3.))?,
        "tilt" => m.tilt = one(ANY)?,
        _ => return Err(Bad::Ignored),
    }
    Ok(())
}

fn read_mode(name: &str, body: &[Node], cx: &Cx, modes: &[String], warnings: &mut Vec<String>) -> Mode {
    let at = format!(" @mode {name}");
    let (decls, rules) = split(body, &at, warnings);
    if !rules.is_empty() {
        warnings.push(format!("@tarn-layer creature{at}: a nested block was ignored."));
    }
    let mut m = Mode::new(name.to_owned());
    for (prop, value) in &decls {
        let set = match prop.as_str() {
            "duration" => cx.one(value, Context::Entry, (0.05, 60.)).map(|v| m.duration = v),
            "next" => next(value, cx, modes).map(|v| m.next = v),
            "ease" if word(value).as_deref() == Some("none") => {
                m.ease = None;
                Ok(())
            }
            "ease" => ok(within(value, 0., 30.)).map(|v| m.ease = Some(v)),
            "hop" => cx.pair(value, Context::Entry, (0., 16.), (0.05, 60.)).map(|v| m.hop = Some(v)),
            "splash" => match words(value).as_slice() {
                [r, amount] => ok(within(std::slice::from_ref(*r), 0., 6.))
                    .and_then(|r| cx.num(amount, Context::Creature, (0., 2.)).map(|a| (r, a)))
                    .map(|v| m.splash = Some(v)),
                _ => Err(NO),
            },
            _ => motion(&mut m.motion, prop, value, cx, Context::Entry),
        };
        if let Err(bad) = set {
            warn(warnings, &at, prop, bad);
        }
    }
    m
}

fn next(value: &[Node], cx: &Cx, modes: &[String]) -> Result<Vec<(usize, Num)>, Bad> {
    let list = items(value);
    if list.len() > MAX_MODES {
        return Err(NO);
    }
    list.iter()
        .map(|item| {
            let (name, weight) = match item.as_slice() {
                [Node::Tok(Token::Ident(n))] => (n, Num::constant(1., ANY.0, ANY.1)),
                [Node::Tok(Token::Ident(n)), w] => (n, cx.num(w, Context::Entry, ANY)?),
                _ => return Err(NO),
            };
            Ok((ok(modes.iter().position(|m| m == &**name))?, weight))
        })
        .collect()
}

fn read_part(kind: &str, name: &str, body: &[Node], cx: &Cx, taken: &mut Vec<String>, spine: bool, warnings: &mut Vec<String>) -> Option<(Part, usize)> {
    let Some(shape) = Shape::named(kind) else {
        warnings.push(format!("@tarn-layer creature: @part {kind}: not a part type; the part was ignored."));
        return None;
    };
    if !fresh(name, taken) {
        warnings.push(format!("@tarn-layer creature: @part {kind} {name} is not a usable name or is used twice; it was ignored."));
        return None;
    }
    taken.push(name.to_owned());
    let at = format!(" @part {name}");
    let (decls, rules) = split(body, &at, warnings);
    if !rules.is_empty() {
        warnings.push(format!("@tarn-layer creature{at}: a nested block was ignored."));
    }
    let start = cx.nodes.get();
    let area = Shape::AREAS.contains(&kind);
    let mut part = Part { name: name.to_owned(), when: None, mirror: true, on_spine: false, area: area.then(Area::default), shape };
    let mut own_taken = taken.clone();
    let named = if area { take_named(&decls, &mut own_taken, MAX_PART_NAMED, &at, warnings) } else { Vec::new() };
    let names: Vec<String> = cx.names.iter().cloned().chain(named.iter().map(|(n, _)| n.clone())).collect();
    let cx = Cx { names: &names, shared: cx.names.len(), own: part.shape.own(), nodes: cx.nodes };
    if let Some(a) = &mut part.area {
        a.named = cx.named(&named, cx.names.len() - named.len(), Context::Sample, &at, warnings);
    }
    for (prop, value) in decls.iter().filter(|(p, _)| !(area && p.starts_with("--"))) {
        if let Err(bad) = part_prop(&mut part, prop, value, &cx, spine) {
            warn(warnings, &at, prop, bad);
        }
    }
    let empty = match &part.shape {
        Shape::Chain { joints, .. } => joints.is_empty(),
        Shape::Polygon { points } => points.is_empty(),
        _ => false,
    };
    if empty {
        warnings.push(format!("@tarn-layer creature{at}: the part has no joints or points; it was ignored."));
        return None;
    }
    Some((part, cx.nodes.get() - start))
}

fn part_prop(p: &mut Part, prop: &str, value: &[Node], cx: &Cx, spine: bool) -> Set {
    match prop {
        "when" => {
            p.when = Some(match words(value).as_slice() {
                [n] => cx.formula(n, Context::Creature)?,
                _ => return Err(NO),
            })
        }
        "mirror" => p.mirror = ok(pick(value, &[("across", true), ("none", false)]))?,
        "frame" => {
            p.on_spine = match word(value).as_deref() {
                Some("body") => false,
                Some("spine") if spine => true,
                _ => return Err(NO),
            }
        }
        _ => {
            return match &mut p.area {
                Some(area) => area_prop(area, &mut p.shape, prop, value, cx, spine),
                None => stroke_prop(&mut p.shape, prop, value, cx),
            };
        }
    }
    Ok(())
}

fn area_prop(area: &mut Area, shape: &mut Shape, prop: &str, value: &[Node], cx: &Cx, spine: bool) -> Set {
    use Context::{Creature as C, Sample as S};
    match (prop, shape) {
        ("pivot", _) => area.pivot = cx.point(value, C)?,
        ("turn", _) => area.turn = cx.one(value, C, ANY)?,
        ("squash", _) => area.squash = cx.one(value, C, (0.02, 4.))?,
        ("stretch", _) => area.stretch = cx.one(value, C, (0.02, 4.))?,
        ("fog", _) => area.fog = Some(cx.one(value, C, (0., 1.))?),
        ("ink", _) => area.ink = cx.ink(&words(value))?,
        ("zone", _) if area.zones.len() == MAX_ZONES => return Err(Bad::Value(Some(format!("a part has at most {MAX_ZONES} zones")))),
        ("zone", _) => area.zones.push(cx.zone(value)?),
        ("at", Shape::Ellipse { at, .. }) => *at = cx.point(value, C)?,
        ("size", Shape::Ellipse { size, .. }) => *size = cx.pair(value, C, (0., 4.), (0., 4.))?,
        ("power", Shape::Ellipse { power, .. }) => {
            *power = match words(value).as_slice() {
                [n] => {
                    let p = cx.num(n, C, (0.5, 8.))?;
                    (p.clone(), p)
                }
                nodes => cx.pair_of(nodes, C, (0.5, 8.), (0.5, 8.))?,
            }
        }
        ("edge", Shape::Ellipse { edge, .. }) => *edge = cx.one(value, S, (0., 2.))?,
        ("root", Shape::Fan { root, .. }) => *root = cx.point(value, C)?,
        ("from", Shape::Fan { from, .. }) => *from = cx.one(value, C, ANY)?,
        ("to", Shape::Fan { to, .. }) => *to = cx.one(value, C, ANY)?,
        ("reach", Shape::Fan { reach, .. }) => *reach = cx.one(value, C, (0., 4.))?,
        ("peak", Shape::Fan { peak, .. }) => *peak = cx.one(value, C, (0.05, 0.95))?,
        ("round", Shape::Fan { round, .. }) => *round = cx.one(value, C, (0.1, 4.))?,
        ("scallop", Shape::Fan { scallop, .. }) => {
            *scallop = match numbers(value).as_deref() {
                Some(&[d]) if (0. ..=0.5).contains(&d) => (d, scallop.1),
                Some(&[d, n]) if (0. ..=0.5).contains(&d) => (d, (n.round().max(0.) as usize).clamp(1, 32)),
                _ => return Err(NO),
            }
        }
        ("axis", Shape::Profile { axis, .. }) => {
            *axis = match word(value).as_deref() {
                Some("along") => Axis::Along,
                Some("across") => Axis::Across,
                Some("spine") if spine => Axis::Spine,
                _ => return Err(NO),
            }
        }
        ("range", Shape::Profile { range, .. }) => *range = cx.pair(value, C, ANY, ANY)?,
        ("width", Shape::Profile { width, .. }) => *width = cx.one(value, S, (0., 4.))?,
        ("offset", Shape::Profile { offset, .. }) => *offset = cx.one(value, S, (-4., 4.))?,
        ("low", Shape::Profile { low, .. }) => *low = Some(cx.one(value, S, (-4., 4.))?),
        ("high", Shape::Profile { high, .. }) => *high = Some(cx.one(value, S, (-4., 4.))?),
        ("joints", Shape::Chain { joints, .. }) => {
            let list = items(value);
            if !(2..=MAX_JOINTS).contains(&list.len()) {
                return Err(NO);
            }
            *joints = list
                .iter()
                .map(|j| match j.as_slice() {
                    [u, v, r] => Ok([cx.num(u, C, ANY)?, cx.num(v, C, ANY)?, cx.num(r, C, (0., 2.))?]),
                    _ => Err(NO),
                })
                .collect::<Result<_, _>>()?;
        }
        ("taper", Shape::Chain { taper, .. }) => *taper = cx.one(value, C, (0., 1.))?,
        ("points", Shape::Polygon { points }) => {
            let list = items(value);
            if !(3..=MAX_POINTS).contains(&list.len()) {
                return Err(NO);
            }
            *points = list.iter().map(|p| cx.pair_of(p, C, ANY, ANY)).collect::<Result<_, _>>()?;
        }
        _ => return Err(Bad::Ignored),
    }
    Ok(())
}

fn stroke_prop(shape: &mut Shape, prop: &str, value: &[Node], cx: &Cx) -> Set {
    use Context::{Creature as C, Strand as T};
    let one_glyph = || match words(value).as_slice() {
        [n] => ok(glyph(n)),
        _ => Err(NO),
    };
    match (prop, shape) {
        ("from", Shape::Line { from, .. }) => *from = cx.point(value, C)?,
        ("to", Shape::Line { to, .. }) => *to = cx.point(value, C)?,
        ("glyph", Shape::Line { glyph, .. }) => *glyph = if word(value).as_deref() == Some("auto") { None } else { Some(one_glyph()?) },
        ("tip", Shape::Line { tip, .. }) => {
            *tip = Some(match words(value).as_slice() {
                [g] => (ok(glyph(g))?, None),
                [g, when] => (ok(glyph(g))?, Some(cx.formula(when, C)?)),
                _ => return Err(NO),
            })
        }
        ("color", Shape::Line { color, .. } | Shape::Strand { color, .. } | Shape::Dot { color, .. } | Shape::Spot { color, .. }) => {
            *color = cx.color_value(value, C)?
        }
        ("repeat", Shape::Strand { repeat, .. }) => *repeat = ok(count(value, 1, 16))?,
        ("segments", Shape::Strand { segments, .. }) => *segments = ok(count(value, 1, 32))?,
        ("path", Shape::Strand { path, .. }) => *path = cx.point(value, T)?,
        ("draw", Shape::Strand { dots, .. }) => *dots = ok(pick(value, &[("line", false), ("dots", true)]))?,
        ("glyphs", Shape::Strand { glyphs, .. }) => *glyphs = Some(ok(quoted(value).and_then(glyph_set))?),
        ("glyph-index", Shape::Strand { glyph_index, .. }) => *glyph_index = cx.one(value, T, (0., (MAX_GLYPHS - 1) as f64))?,
        ("fade", Shape::Strand { fade, .. }) => *fade = cx.one(value, T, (0., 1.))?,
        ("at", Shape::Dot { at, .. } | Shape::Spot { at, .. } | Shape::Shed { at, .. }) => *at = cx.point(value, C)?,
        ("glyph", Shape::Dot { glyph, .. } | Shape::Spot { glyph, .. }) => *glyph = one_glyph()?,
        ("fade", Shape::Dot { fade, .. }) => *fade = cx.one(value, C, (0., 1.))?,
        ("fill", Shape::Spot { fill, .. }) => *fill = cx.color_value(value, C)?,
        ("amount", Shape::Shed { amount, .. }) => *amount = cx.one(value, C, (0., 2.))?,
        _ => return Err(Bad::Ignored),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backdrop::{Input, Rect, frame};
    use crate::backdrop_file::parse;

    const BUTTERFLIES: &str = include_str!("../../../fuzz/seeds/backdrop_parse/creature-butterflies");
    const KOI: &str = include_str!("../../../fuzz/seeds/backdrop_parse/creature-koi");

    fn creature(body: &str) -> (Creature, Vec<String>) {
        let p = parse(&format!("@tarn-backdrop {{ name: A; }} @tarn-layer creature {{ {body} }}")).unwrap();
        let Kind::Creature(c) = &p.scene.layers[0].kind else { panic!("{:?}", p.scene) };
        ((**c).clone(), p.warnings)
    }

    fn has(warnings: &[String], expected: &str) -> bool {
        warnings.iter().any(|w| w.contains(expected))
    }

    fn value(n: &Num) -> Option<f64> {
        n.f.value()
    }

    #[test]
    fn the_draft_files_read_without_warnings() {
        let p = parse(BUTTERFLIES).unwrap();
        assert!(p.warnings.is_empty(), "{:?}", p.warnings);
        assert!(matches!(p.scene.layers[0].kind, Kind::Gradient { .. }), "a dark background behind the flock");
        let layer = &p.scene.layers[1];
        assert_eq!((layer.react, layer.reach, layer.strength), (crate::backdrop::React::Scatter, 30., 50.));
        let Kind::Creature(c) = &layer.kind else { panic!() };
        assert_eq!((c.seed, c.area, c.density, c.size, c.cruise, c.farthest, c.far_bias), (Some(1), 48_000., 1.05, 1.25, 94.5, 0.18, 1.7));
        assert_eq!((c.separation, c.trail, c.trail_fade, c.trail_color), ((700., 0.42), 1.55, 0.15, Base::Rgba(0x609cffff)));
        assert_eq!(c.names(), ["flutter", "beat", "open", "stroke", "flap", "glide"]);
        assert_eq!(c.startle, Startle { impulse: Impulse::Push, mode: Some((0, Toward::Course)), resync: false });
        let [flap, glide] = c.modes.as_slice() else { panic!() };
        assert!(flap.duration.f.draws() && flap.next.len() == 1 && flap.next[0].0 == 1);
        assert_eq!((glide.ease, glide.next.len(), value(&glide.next[0].1)), (Some(6.), 1, Some(1.)));
        let names: Vec<&str> = c.parts.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["body", "forewing", "hindwing", "feeler", "scales"]);
        let Some(fore) = &c.parts[1].area else { panic!() };
        assert_eq!(fore.zones.len(), 4);
        assert!(matches!(fore.ink, Ink { kind: InkKind::Shimmer, color: Color::Mix(Base::Rgba(0x3287ffff), Base::Rgba(0x78c3ffff), _), .. }));
        assert!(matches!(c.parts[3].shape, Shape::Line { tip: Some(('o', Some(_))), glyph: None, .. }));
        assert!(!c.parts[0].mirror && c.parts[1].mirror);
        assert!(c.sample_cost > 0 && c.sample_cost <= MAX_SAMPLE_NODES);
        assert_eq!(c.grid, Some(0xffffff0f));

        let p = parse(KOI).unwrap();
        assert!(p.warnings.is_empty(), "{:?}", p.warnings);
        let Kind::Creature(c) = &p.scene.layers[1].kind else { panic!() };
        assert_eq!(
            (c.spine, c.variants, c.click, c.food, c.seek, c.food_color),
            (Some((14, 0.22)), 5, Click::Food, Food { pellets: 9, spread: 70., life: 14. }, 200., 0xe8b268ff)
        );
        assert_eq!(c.motion.steer, Some(Steer::Heading));
        assert!(c.parts[0].on_spine && matches!(c.parts[0].shape, Shape::Spot { glyph: 'o', .. }));
        let body = &c.parts[1];
        assert!(matches!(body.shape, Shape::Profile { axis: Axis::Spine, .. }));
        let area = body.area.as_ref().unwrap();
        assert_eq!((area.zones.len(), area.named.len()), (11, 5));
        assert!(matches!(&area.zones[2].ink.glyphs, Some(Glyphs::Set(s)) if s == "/\\"));
        assert!(matches!(area.zones[1].ink.kind, InkKind::None));
        assert!(!c.parts[2].mirror && c.parts[2].on_spine);
        assert!(!frame(&p.scene, (800., 600.), Rect::new(200., 250., 400., 100.), 2., &Input::default()).is_empty());
    }

    #[test]
    fn values_tarn_cannot_use_keep_the_default() {
        let (c, w) = creature(
            r#"max: 999; seed: -4; area: 10; cruise: "speed"; direction: corner; separation: 50 2; spine: 99 0.5; variants: 0;
            pace: "u * 2"; thrust: "rand(0, 1)"; drag: "1 +"; jitter: 6; face: aim; face-offset: "-flip * pi / 2"; turn-rate: 30;
            wave: "f"; startle: push nowhere away; startle-time: "rand(0.1, 0.2)"; food: 40 10 2; trail-color: palette(2);
            food-color: palette(1); flying: yes; colors: #fff; opacity: 200;
            @part ellipse el { size: 0.2 "u"; edge: "x + u + lu"; ink: dark mix(#000, mix(#fff, #000, "0.5"), "0.5"); frame: spine; zone: "y" glow; }
            @part dot dot1 { at: 0 0; glyph: "ab"; fade: 2; }"#,
        );
        assert_eq!((c.max, c.seed, c.area, c.cruise, c.direction, c.separation), (64, Some(0), 75_000., 60., Direction::Corner, (300., 0.42)));
        assert_eq!((c.spine, c.variants, c.food.pellets, c.trail_color), (Some((24, 0.5)), 1, 16, Base::Palette(1)));
        assert_eq!(c.motion.face, Some((Facing::Aim, 7.)));
        assert_eq!(value(c.motion.pace.as_ref().unwrap()), Some(1.));
        assert!(c.startle_time.f.draws() && c.startle == Startle::default());
        let Shape::Ellipse { size, edge, .. } = &c.parts[0].shape else { panic!() };
        assert_eq!((value(&size.0), value(&size.1), edge.f.nodes()), (Some(0.1), Some(0.1), 5));
        let area = c.parts[0].area.as_ref().unwrap();
        assert_eq!((area.ink.kind, area.zones.len(), c.parts[0].on_spine), (InkKind::Scale, 1, true));
        assert!(matches!(c.parts[1].shape, Shape::Dot { glyph: '.', .. }));
        for expected in [
            "\"area\" has a value",
            "\"cruise\" has a value",
            "\"separation\"",
            "\"pace\" has a value Tarn cannot use (\"u\" cannot be read here)",
            "\"thrust\" has a value Tarn cannot use (\"rand\" cannot be read here)",
            "\"drag\" has a value Tarn cannot use (the formula is not well formed)",
            "\"jitter\" has a value",
            "\"turn-rate\" has a value",
            "\"wave\" has a value Tarn cannot use (\"f\" cannot be read here)",
            "\"startle\" has a value",
            "\"food-color\" has a value",
            "\"flying\" was ignored",
            "\"opacity\" has a value",
            "@part el: \"size\" has a value",
            "@part el: \"ink\" has a value",
            "@part dot1: \"glyph\" has a value",
            "@part dot1: \"fade\" has a value",
        ] {
            assert!(has(&w, expected), "{expected}: {w:#?}");
        }
        assert!(!has(&w, "\"max\"") && !has(&w, "\"variants\"") && !has(&w, "\"spine\""), "counts are clamped: {w:#?}");
    }

    #[test]
    fn every_species_file_reads_without_warnings_and_draws() {
        for src in [
            BUTTERFLIES,
            KOI,
            include_str!("../../../fuzz/seeds/backdrop_parse/creature-jellyfish"),
            include_str!("../../../fuzz/seeds/backdrop_parse/creature-dragonflies"),
            include_str!("../../../fuzz/seeds/backdrop_parse/creature-frogs"),
            include_str!("../../../fuzz/seeds/backdrop_parse/creature-cranes"),
            include_str!("../../../fuzz/seeds/backdrop_parse/creature-crabs"),
        ] {
            let p = parse(src).unwrap();
            assert!(p.warnings.is_empty(), "{:?}", p.warnings);
            let c = p.scene.layers.iter().find_map(|l| if let Kind::Creature(c) = &l.kind { Some(c) } else { None }).unwrap();
            assert!(c.draws() && c.sample_cost <= MAX_SAMPLE_NODES);
            assert!(!frame(&p.scene, (1440., 900.), Rect::default(), 1., &Input::default()).is_empty());
        }
    }

    #[test]
    fn steering_grip_part_fog_grid_and_blank_glyphs() {
        let (c, w) = creature(
            r#"steer: velocity "2 * grip"; grid: #ffffff0f;
            @mode dart { steer: velocity 15; }
            @mode hold { steer: heading 3; }
            @part ellipse blob { fog: "1 - depth"; ink: lit #fff glyphs(" ."); }
            @part ellipse other { fog: 2; ink: lit #fff glyphs("  "); }"#,
        );
        assert_eq!((c.motion.steer, c.grid), (Some(Steer::Velocity), Some(0xffffff0f)));
        assert!(c.motion.grip.as_ref().is_some_and(|g| g.f.value().is_none() && g.hi == 20.));
        let [dart, hold] = c.modes.as_slice() else { panic!() };
        assert_eq!((dart.motion.grip.as_ref().and_then(value), dart.motion.steer), (Some(15.), Some(Steer::Velocity)));
        assert_eq!((hold.motion.steer, hold.motion.grip.is_none()), (None, true));
        let (e, f) = (c.parts[0].area.as_ref().unwrap(), c.parts[1].area.as_ref().unwrap());
        assert!(e.fog.as_ref().is_some_and(|n| n.f.value().is_none()) && matches!(&e.ink.glyphs, Some(Glyphs::Set(s)) if s == " ."));
        assert_eq!((f.fog.is_none(), f.ink.glyphs.is_none()), (true, true));
        for expected in ["@mode hold: \"steer\" has a value", "@part other: \"ink\" has a value", "@part other: \"fog\" has a value"] {
            assert!(has(&w, expected), "{expected}: {w:#?}");
        }
        assert_eq!(Motion::creature().grip.and_then(|g| g.f.value()), None, "the default grip is the layer's");
    }

    #[test]
    fn names_follow_their_rules() {
        let (c, w) = creature(
            r#"--aa: 1; --bb: "aa + 1"; --cc: "dd"; --dd: 2; --speed: 1; --9x: 1; --aa: 3; --ee: "u"; --e: 1;
            @mode aa { } @mode m1 { next: m2 "rand(0, 1)", nowhere; duration: 0.01; ease: none; hop: 2 0.5; splash: 3 "alarm"; spine: 4 0.1; }
            @mode m2 { aim: "rand(0, tau)"; steer: still; next: m1, m2 0, m1 "speed"; }
            @mode m1 { } @mode m3 { } @mode m4 { } @mode m5 { }
            @part line m2 { } @part line l { } @part dot l { } @part blob x { } @part line Big { }
            @part ellipse el { --aa: 1; --w: "x + m1"; --vv: "w * 2"; when: "w"; edge: "vv + w"; }
            @part dot fr { frame: spine; }"#,
        );
        assert_eq!(c.named.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["aa", "bb", "cc", "dd", "ee"]);
        assert_eq!(c.named[2].1.value(), Some(0.), "a value may read only those above it");
        assert_eq!(c.named[4].1.value(), Some(0.));
        assert_eq!(c.modes.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["m1", "m2", "m3", "m4"]);
        let m1 = &c.modes[0];
        assert_eq!((m1.next.len(), m1.ease, value(&m1.duration)), (0, None, None));
        assert!(m1.hop.is_some() && m1.splash.as_ref().is_some_and(|s| s.0 == 3.));
        let m2 = &c.modes[1];
        assert!(m2.motion.aim.as_ref().is_some_and(|a| a.f.draws()) && m2.motion.steer == Some(Steer::Still) && m2.motion.pace.is_none());
        assert_eq!(m2.next.iter().map(|(i, _)| *i).collect::<Vec<_>>(), [0, 1, 0]);
        assert_eq!(c.parts.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["l", "el", "fr"]);
        let area = c.parts[1].area.as_ref().unwrap();
        assert_eq!(area.named.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["w", "vv"]);
        assert!(c.parts[1].when.is_none(), "when is a creature formula and cannot read part values");
        for expected in [
            "\"--speed\" is not a usable name",
            "\"--9x\" is not a usable name",
            "\"--aa\" is not a usable name or is used twice",
            "\"--e\" is not a usable name",
            "@part el: \"--aa\" is not a usable name",
            "\"--cc\" has a value Tarn cannot use (\"dd\" is not a name formulas know)",
            "\"--ee\" has a value Tarn cannot use (\"u\" cannot be read here)",
            "@mode aa is not a usable name",
            "@mode m1 is not a usable name",
            "modes after the first 4",
            "@mode m1: \"next\" has a value",
            "@mode m1: \"duration\" has a value",
            "@mode m1: \"spine\" was ignored",
            "@part line m2 is not a usable name",
            "@part dot l is not a usable name",
            "@part blob: not a part type",
            "@part line Big is not a usable name",
            "@part el: \"when\" has a value",
            "@part fr: \"frame\" has a value",
        ] {
            assert!(has(&w, expected), "{expected}: {w:#?}");
        }
    }

    #[test]
    fn limits_hold() {
        let many = |n: usize, item: &str| (0..n).map(|i| item.replace('#', &i.to_string())).collect::<String>();
        let (c, w) = creature(&many(MAX_NAMED + 2, "--n#: #; "));
        assert_eq!(c.named.len(), MAX_NAMED);
        assert!(has(&w, "named values after the first 24") && has(&w, "no part to draw"));
        let (c, w) = creature(&many(MAX_PARTS + 2, "@part line p# { } "));
        assert_eq!(c.parts.len(), MAX_PARTS);
        assert!(has(&w, "@part p24 is over the limit"));
        let (c, w) = creature(&format!("{}@part dot last {{ }}", many(MAX_AREA_PARTS + 2, "@part ellipse p# { } ")));
        assert_eq!((c.parts.iter().filter(|p| p.area.is_some()).count(), c.parts.len()), (MAX_AREA_PARTS, MAX_AREA_PARTS + 1));
        assert!(has(&w, "@part p16 is over the limit"));
        let (c, w) = creature(&format!("@part ellipse el {{ {} }}", many(MAX_ZONES + 1, "zone: always dark; ")));
        assert_eq!(c.parts[0].area.as_ref().unwrap().zones.len(), MAX_ZONES);
        assert!(has(&w, "at most 12 zones"));
        let (c, w) = creature(&format!("@part ellipse el {{ {} }}", many(MAX_PART_NAMED + 1, "--v#: 1; ")));
        assert_eq!(c.parts[0].area.as_ref().unwrap().named.len(), MAX_PART_NAMED);
        assert!(has(&w, "named values after the first 8"));
        let (c, w) = creature("@part chain c { joints: 0 0 0.1; } @part polygon p { points: 0 0, 1 0; } @part chain cd { joints: 0 0 3, 1 1 0.1; }");
        assert!(c.parts.is_empty() && has(&w, "@part c: \"joints\" has a value") && has(&w, "@part p: the part has no joints or points"));
        let (c, _) =
            creature(&format!("@part chain c {{ joints: {}; }} @part polygon p {{ points: {}; }}", ["0 0 0.1"; 8].join(","), ["0 \"t\""; 12].join(",")));
        assert!(matches!(&c.parts[0].shape, Shape::Chain { joints, .. } if joints.len() == MAX_JOINTS));
        assert!(matches!(&c.parts[1].shape, Shape::Polygon { points } if points.len() == MAX_POINTS));

        let big = format!("\"{}\"", vec!["t"; 32].join("+"));
        let zones = many(MAX_ZONES, &format!("zone: {big} dark; "));
        let (c, w) = creature(&many(3, &format!("@part ellipse p# {{ {zones} }} ")));
        assert_eq!(c.parts.len(), 1, "{w:?}");
        assert!(c.sample_cost <= MAX_SAMPLE_NODES && has(&w, "@part p1 would make a sample cost more than 1500"));
        let (c, w) = creature(&many(MAX_PARTS, &format!("@part dot q# {{ at: {big} {big}; fade: {big}; }} ")));
        let fades: Vec<Option<f64>> = c.parts.iter().map(|p| if let Shape::Dot { fade, .. } = &p.shape { value(fade) } else { panic!() }).collect();
        assert_eq!((fades[0], fades[MAX_PARTS - 1]), (None, Some(0.)), "the first formulas fit, the last do not");
        assert!(has(&w, "more than 4096 parts in all"));
    }

    #[test]
    fn only_two_creature_layers_are_kept() {
        let css = format!("@tarn-backdrop {{ name: A; }} {}", "@tarn-layer creature { @part dot dd { } } ".repeat(3));
        let p = parse(&css).unwrap();
        assert_eq!(p.scene.layers.len(), MAX_CREATURE_LAYERS);
        assert!(has(&p.warnings, "Only 2 creature layers"));
        let five = format!("@tarn-backdrop {{ name: A; }} {}", "@tarn-layer creature { } ".repeat(5));
        assert!(parse(&five).is_err(), "they still count as layers");
        let theme =
            theme::parse(&format!("@tarn-theme {{ name: T; }} {}", "@tarn-layer creature { @part dot dd { } } ".repeat(3)), theme::Source::Yours).unwrap();
        assert_eq!(theme.backdrop.unwrap().layers.len(), MAX_CREATURE_LAYERS);
        let p = parse("@tarn-backdrop { name: A; } @tarn-layer sprite { @part dot dd { } frame: \"x\"; } @tarn-layer creature { @tarn-layer x { } @part dot dd { @mode m { } } }").unwrap();
        for expected in ["sprite: a malformed declaration", "another block was ignored", "@part dd: a nested block was ignored"] {
            assert!(has(&p.warnings, expected), "{expected}: {:?}", p.warnings);
        }
    }

    #[test]
    fn generated_input_never_panics() {
        let bits = [
            "@part ",
            "@mode ",
            "ellipse ",
            "fan ",
            "profile ",
            "chain ",
            "polygon ",
            "line ",
            "strand ",
            "dot ",
            "spot ",
            "shed ",
            "a ",
            "b ",
            "{ ",
            "} ",
            "; ",
            ": ",
            ", ",
            "--a",
            "--b",
            "zone",
            "ink",
            "when",
            "points",
            "joints",
            "next",
            "startle",
            "size",
            "\"t + a\" ",
            "\"rand(0,1)\" ",
            "\"(((\" ",
            "1 ",
            "-3 ",
            "999999 ",
            "always ",
            "mix(#fff, #000, \"u\") ",
            "glyphs(\"ab\") ",
            "glyphs(line(\"a\")) ",
            "palette(2) ",
            "none ",
            "spine ",
            "frame ",
            "axis",
        ];
        let mut seed = 0x9e37_79b9u32;
        for _ in 0..3000 {
            let mut body = String::new();
            for _ in 0..seed % 60 {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                body.push_str(bits[seed as usize % bits.len()]);
            }
            if let Ok(p) = parse(&format!("@tarn-backdrop {{ name: A; }} @tarn-layer creature {{ {body} }}")) {
                for layer in &p.scene.layers {
                    if let Kind::Creature(c) = &layer.kind {
                        assert!(c.parts.len() <= MAX_PARTS && c.modes.len() <= MAX_MODES && c.named.len() <= MAX_NAMED);
                        assert!(c.sample_cost <= MAX_SAMPLE_NODES);
                    }
                }
            }
        }
    }
}
