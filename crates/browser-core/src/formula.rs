// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-FileCopyrightText: 2026 drewdi
// SPDX-FileCopyrightText: 2026 Stephen Zhang
// SPDX-License-Identifier: GPL-3.0-or-later AND MIT
//! Formulas in creature layers: a closed arithmetic language over numbers, read from untrusted
//! backdrop files into a postfix program and run by this interpreter under a node budget. No
//! assignment, loop, recursion, string or user function exists; every result is finite.

use std::f64::consts::{E, PI, TAU};

mod parse;

pub const MAX_BYTES: usize = 256;
pub const MAX_NODES: usize = 64;
pub const MAX_DEPTH: usize = 16;
pub const MAX_ARGS: usize = 8;
/// Every result is clamped to ±`LIMIT`, and NaN becomes 0.
pub const LIMIT: f64 = 1e9;

pub const CREATURE: [&str; 24] = [
    "t", "dt", "id", "roll", "flip", "variant", "depth", "span", "cell", "speed", "cruise", "heading", "travel", "turn", "phase", "gait", "mode", "mt",
    "mtime", "alarm", "strength", "hunger", "lift", "grip",
];
pub const SAMPLE: [&str; 5] = ["u", "v", "side", "lu", "lv"];
pub const STRAND: [&str; 4] = ["f", "i", "k", "side"];
pub const SPINE: [&str; 1] = ["s"];
/// What area parts add to a sample, by part type.
pub const PART: [&str; 7] = ["x", "y", "r", "a", "s", "d", "q"];
const CONSTANTS: [(&str, f64); 3] = [("pi", PI), ("tau", TAU), ("e", E)];
const KEYWORDS: [&str; 3] = ["and", "or", "not"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Context {
    /// Evaluated per creature and step or frame.
    Creature,
    /// Evaluated once on entering a mode or a startle; the only context that may draw `rand`.
    Entry,
    /// Evaluated per sample of an area part.
    Sample,
    /// Evaluated per point of a strand.
    Strand,
    /// Evaluated per spine node (`wave`).
    Spine,
}

/// The variables a formula may read. Slots are numbered in the order of [`Scope::names`].
#[derive(Clone, Copy, Debug)]
pub struct Scope<'a> {
    pub context: Context,
    pub own: &'a [&'a str],
    pub named: &'a [String],
}

impl<'a> Scope<'a> {
    pub fn names(&self) -> impl Iterator<Item = &'a str> + 'a {
        let builtin: &'static [&'static str] = match self.context {
            Context::Creature | Context::Entry => &[],
            Context::Sample => &SAMPLE,
            Context::Strand => &STRAND,
            Context::Spine => &SPINE,
        };
        CREATURE.iter().chain(builtin).chain(self.own).copied().chain(self.named.iter().map(String::as_str))
    }

    fn slot(&self, name: &str) -> Option<u16> {
        self.names().position(|n| n == name).and_then(|i| u16::try_from(i).ok())
    }
}

/// Whether `name` is taken by the language: a variable, function, constant or keyword.
pub fn reserved(name: &str) -> bool {
    [&CREATURE[..], &SAMPLE, &STRAND, &SPINE, &PART, &KEYWORDS].iter().any(|l| l.contains(&name))
        || CONSTANTS.iter().any(|(n, _)| *n == name)
        || FUNS.iter().any(|(n, ..)| *n == name)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    TooLong,
    Characters,
    Syntax,
    TooManyNodes,
    TooDeep,
    Arguments(&'static str),
    Unknown(String),
    NotHere(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::TooLong => write!(f, "the formula is longer than {MAX_BYTES} bytes"),
            Error::Characters => f.write_str("the formula has a character other than printable ASCII"),
            Error::Syntax => f.write_str("the formula is not well formed"),
            Error::TooManyNodes => write!(f, "the formula has more than {MAX_NODES} parts"),
            Error::TooDeep => write!(f, "the formula nests deeper than {MAX_DEPTH}"),
            Error::Arguments(name) => write!(f, "{name}() has the wrong number of arguments"),
            Error::Unknown(name) => write!(f, "\"{name}\" is not a name formulas know"),
            Error::NotHere(name) => write!(f, "\"{name}\" cannot be read here"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fun {
    Abs,
    Sign,
    Floor,
    Ceil,
    Round,
    Fract,
    Sqrt,
    Sin,
    Cos,
    Tan,
    Atan,
    Atan2,
    Exp,
    Ln,
    Pow,
    Min,
    Max,
    Clamp,
    Mix,
    Smoothstep,
    Step,
    Hypot,
    Adiff,
    Tri,
    If,
    Pick,
    Hash,
    Noise,
    Spots,
    Rand,
    Rexp,
}

/// Name, function and arity; `pick` takes 2 to `MAX_ARGS`.
const FUNS: [(&str, Fun, usize); 31] = [
    ("abs", Fun::Abs, 1),
    ("sign", Fun::Sign, 1),
    ("floor", Fun::Floor, 1),
    ("ceil", Fun::Ceil, 1),
    ("round", Fun::Round, 1),
    ("fract", Fun::Fract, 1),
    ("sqrt", Fun::Sqrt, 1),
    ("sin", Fun::Sin, 1),
    ("cos", Fun::Cos, 1),
    ("tan", Fun::Tan, 1),
    ("atan", Fun::Atan, 1),
    ("atan2", Fun::Atan2, 2),
    ("exp", Fun::Exp, 1),
    ("ln", Fun::Ln, 1),
    ("pow", Fun::Pow, 2),
    ("min", Fun::Min, 2),
    ("max", Fun::Max, 2),
    ("clamp", Fun::Clamp, 3),
    ("mix", Fun::Mix, 3),
    ("smoothstep", Fun::Smoothstep, 3),
    ("step", Fun::Step, 2),
    ("hypot", Fun::Hypot, 2),
    ("adiff", Fun::Adiff, 2),
    ("tri", Fun::Tri, 1),
    ("if", Fun::If, 3),
    ("pick", Fun::Pick, 0),
    ("hash", Fun::Hash, 2),
    ("noise", Fun::Noise, 2),
    ("spots", Fun::Spots, 4),
    ("rand", Fun::Rand, 2),
    ("rexp", Fun::Rexp, 1),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Bin {
    Or,
    And,
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Pow,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Op {
    Num(f64),
    Var(u16),
    Neg,
    Not,
    Bin(Bin),
    Call(Fun, u8),
    /// In a run program only: pops a condition and, when it is false, skips that many steps.
    Unless(u8),
    /// In a run program only: skips that many steps.
    Skip(u8),
}

impl Op {
    fn arity(self) -> usize {
        match self {
            Op::Num(_) | Op::Var(_) | Op::Unless(_) | Op::Skip(_) => 0,
            Op::Neg | Op::Not => 1,
            Op::Bin(_) => 2,
            Op::Call(_, n) => usize::from(n),
        }
    }
}

/// A parsed formula: a postfix program of at most `MAX_NODES` steps, and the same program as it
/// runs, where `if` evaluates only the branch it returns unless the formula draws.
#[derive(Clone, Debug, PartialEq)]
pub struct Formula {
    ops: Box<[Op]>,
    run: Box<[Op]>,
    draws: bool,
}

/// The steps that computed each step's arguments.
fn kids(ops: &[Op]) -> [[usize; MAX_ARGS]; MAX_NODES] {
    let mut kids = [[0usize; MAX_ARGS]; MAX_NODES];
    let (mut stack, mut top) = ([0usize; MAX_NODES], 0);
    for (i, op) in ops.iter().enumerate() {
        let n = op.arity();
        top -= n;
        kids[i][..n].copy_from_slice(&stack[top..top + n]);
        stack[top] = i;
        top += 1;
    }
    kids
}

fn lower(i: usize, ops: &[Op], kids: &[[usize; MAX_ARGS]], out: &mut Vec<Op>) {
    if let Op::Call(Fun::If, _) = ops[i] {
        let [c, a, b, ..] = kids[i];
        lower(c, ops, kids, out);
        let unless = out.len();
        out.push(Op::Unless(0));
        lower(a, ops, kids, out);
        let skip = out.len();
        out.push(Op::Skip(0));
        lower(b, ops, kids, out);
        out[unless] = Op::Unless((skip - unless) as u8);
        out[skip] = Op::Skip((out.len() - skip - 1) as u8);
    } else {
        for &k in &kids[i][..ops[i].arity()] {
            lower(k, ops, kids, out);
        }
        out.push(ops[i]);
    }
}

/// How many more formula nodes may run; a formula that does not fit is not run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    left: u64,
    short: bool,
}

impl Budget {
    pub fn new(nodes: u64) -> Budget {
        Budget { left: nodes, short: false }
    }

    pub fn left(&self) -> u64 {
        self.left
    }

    /// Whether some work could not be paid for.
    pub fn short(&self) -> bool {
        self.short
    }

    /// Pays `nodes` of work done outside a formula; false, and nothing left, when it cannot.
    pub fn spend(&mut self, nodes: u64) -> bool {
        let ok = self.left >= nodes;
        self.left = if ok { self.left - nodes } else { 0 };
        self.short |= !ok;
        ok
    }
}

/// The values of a scope's slots, the creature's `id` for `hash`, `noise` and `spots`, and the
/// layer's random draws in 0..1 for `rand` and `rexp` (0 without one).
pub struct Env<'a> {
    pub vars: &'a [f64],
    pub id: u32,
    pub draw: Option<&'a mut dyn FnMut() -> f64>,
}

impl Formula {
    pub fn constant(v: f64) -> Formula {
        Formula::new(vec![Op::Num(clean(v))], false)
    }

    fn new(ops: Vec<Op>, draws: bool) -> Formula {
        let mut run = Vec::with_capacity(ops.len() + 4);
        if draws || ops.is_empty() {
            run.clone_from(&ops);
        } else {
            lower(ops.len() - 1, &ops, &kids(&ops), &mut run);
        }
        Formula { ops: ops.into_boxed_slice(), run: run.into_boxed_slice(), draws }
    }

    pub fn parse(src: &str, scope: &Scope) -> Result<Formula, Error> {
        if src.len() > MAX_BYTES {
            return Err(Error::TooLong);
        }
        if !src.bytes().all(|b| (0x20..0x7f).contains(&b)) {
            return Err(Error::Characters);
        }
        let (ops, draws) = parse::program(src, scope)?;
        Ok(Formula::new(ops, draws))
    }

    /// Steps the program runs, after constant folding: what one evaluation costs.
    pub fn nodes(&self) -> usize {
        self.ops.len()
    }

    /// Its value when it reads nothing.
    pub fn value(&self) -> Option<f64> {
        match *self.ops {
            [Op::Num(v)] => Some(v),
            _ => None,
        }
    }

    /// Whether it draws `rand` or `rexp`.
    pub fn draws(&self) -> bool {
        self.draws
    }

    /// Whether it reads slot `slot`.
    pub fn reads(&self, slot: usize) -> bool {
        self.ops.iter().any(|op| matches!(op, Op::Var(s) if usize::from(*s) == slot))
    }

    /// The same formula with every slot `known` gives replaced by its value and whatever then
    /// reads nothing folded away, so per-sample formulas do their per-creature work once. It
    /// evaluates to the same value as the original for any values of the other slots, and one that
    /// draws keeps every branch, so it draws as often.
    pub fn bind(&self, known: impl Fn(usize) -> Option<f64>, id: u32) -> Formula {
        let mut env = Env { vars: &[], id, draw: None };
        let mut value = [None::<f64>; MAX_NODES];
        let mut alias = [usize::MAX; MAX_NODES];
        let kids = kids(&self.ops);
        for (i, &op) in self.ops.iter().enumerate() {
            let n = op.arity();
            let mut args = [0.; MAX_ARGS];
            let mut all = true;
            for (a, &k) in args.iter_mut().zip(&kids[i][..n]) {
                match value[k] {
                    Some(v) => *a = v,
                    None => all = false,
                }
            }
            let args = &args[..n];
            let first = n.checked_sub(1).and_then(|_| value[kids[i][0]]);
            value[i] = match op {
                Op::Num(v) => Some(v),
                Op::Var(s) => known(usize::from(s)).map(clean),
                Op::Call(Fun::Rand | Fun::Rexp, _) => None,
                Op::Neg if all => Some(clean(-args[0])),
                Op::Not if all => Some(truth(args[0] <= 0.)),
                Op::Bin(b) if all => Some(clean(binary(b, args[0], args[1]))),
                Op::Call(f, _) if all => Some(clean(call(f, args, &mut env))),
                Op::Bin(Bin::And) if !self.draws && kids[i][..2].iter().any(|&k| value[k].is_some_and(|v| v <= 0.)) => Some(0.),
                Op::Bin(Bin::Or) if !self.draws && kids[i][..2].iter().any(|&k| value[k].is_some_and(|v| v > 0.)) => Some(1.),
                _ => None,
            };
            if value[i].is_none()
                && !self.draws
                && let Some(c) = first
            {
                alias[i] = match op {
                    Op::Call(Fun::If, _) => kids[i][if c > 0. { 1 } else { 2 }],
                    Op::Call(Fun::Pick, _) => kids[i][1 + (c.floor().max(0.) as usize).min(n - 2)],
                    _ => usize::MAX,
                };
            }
        }
        fn emit(i: usize, ops: &[Op], value: &[Option<f64>], alias: &[usize], kids: &[[usize; MAX_ARGS]], out: &mut Vec<Op>) {
            if let Some(v) = value[i] {
                out.push(Op::Num(v));
            } else if alias[i] != usize::MAX {
                emit(alias[i], ops, value, alias, kids, out);
            } else {
                for &k in &kids[i][..ops[i].arity()] {
                    emit(k, ops, value, alias, kids, out);
                }
                out.push(ops[i]);
            }
        }
        let Some(root) = self.ops.len().checked_sub(1) else { return Formula::constant(0.) };
        let mut out = Vec::with_capacity(self.ops.len());
        emit(root, &self.ops, &value, &alias, &kids, &mut out);
        Formula::new(out, self.draws)
    }

    /// The result, or `None` when `budget` cannot pay for the whole program.
    pub fn eval(&self, env: &mut Env, budget: &mut Budget) -> Option<f64> {
        let cost = self.ops.len() as u64;
        if budget.left < cost {
            budget.left = 0;
            budget.short = true;
            return None;
        }
        budget.left -= cost;
        let mut stack = [0f64; MAX_NODES];
        let (mut top, mut pc) = (0, 0);
        while let Some(&op) = self.run.get(pc) {
            pc += 1;
            let (value, args) = match op {
                Op::Num(v) => (v, 0),
                Op::Var(s) => (env.vars.get(usize::from(s)).copied().unwrap_or(0.), 0),
                Op::Neg => (-stack[top - 1], 1),
                Op::Not => (truth(stack[top - 1] <= 0.), 1),
                Op::Bin(b) => (binary(b, stack[top - 2], stack[top - 1]), 2),
                Op::Call(f, n) => {
                    let n = usize::from(n);
                    (call(f, &stack[top - n..top], env), n)
                }
                Op::Unless(n) => {
                    top -= 1;
                    if stack[top] <= 0. {
                        pc += usize::from(n);
                    }
                    continue;
                }
                Op::Skip(n) => {
                    pc += usize::from(n);
                    continue;
                }
            };
            top -= args;
            stack[top] = clean(value);
            top += 1;
        }
        Some(stack[0])
    }
}

fn clean(v: f64) -> f64 {
    if v.is_nan() { 0. } else { v.clamp(-LIMIT, LIMIT) }
}

fn truth(b: bool) -> f64 {
    if b { 1. } else { 0. }
}

fn binary(b: Bin, x: f64, y: f64) -> f64 {
    match b {
        Bin::Or => truth(x > 0. || y > 0.),
        Bin::And => truth(x > 0. && y > 0.),
        Bin::Lt => truth(x < y),
        Bin::Le => truth(x <= y),
        Bin::Gt => truth(x > y),
        Bin::Ge => truth(x >= y),
        Bin::Eq => truth(x == y),
        Bin::Ne => truth(x != y),
        Bin::Add => x + y,
        Bin::Sub => x - y,
        Bin::Mul => x * y,
        Bin::Div if y == 0. => 0.,
        Bin::Div => x / y,
        Bin::Mod if y == 0. => 0.,
        Bin::Mod => x - y * (x / y).floor(),
        Bin::Pow if x < 0. && y.fract() != 0. => 0.,
        Bin::Pow => x.powf(y),
    }
}

fn smoothstep(e0: f64, e1: f64, x: f64) -> f64 {
    if e0 == e1 {
        return truth(x >= e0);
    }
    let k = ((x - e0) / (e1 - e0)).clamp(0., 1.);
    k * k * (3. - 2. * k)
}

fn pure(f: Fun, a: &[f64]) -> f64 {
    match f {
        Fun::Abs => a[0].abs(),
        Fun::Sign => truth(a[0] > 0.) - truth(a[0] < 0.),
        Fun::Floor => a[0].floor(),
        Fun::Ceil => a[0].ceil(),
        Fun::Round => (a[0] + 0.5).floor(),
        Fun::Fract => a[0] - a[0].floor(),
        Fun::Sqrt => a[0].max(0.).sqrt(),
        Fun::Sin => a[0].sin(),
        Fun::Cos => a[0].cos(),
        Fun::Tan => a[0].tan().clamp(-1e3, 1e3),
        Fun::Atan => a[0].atan(),
        Fun::Atan2 => a[0].atan2(a[1]),
        Fun::Exp => a[0].min(50.).exp(),
        Fun::Ln if a[0] <= 0. => 0.,
        Fun::Ln => a[0].ln(),
        Fun::Pow => binary(Bin::Pow, a[0], a[1]),
        Fun::Min => a[0].min(a[1]),
        Fun::Max => a[0].max(a[1]),
        Fun::Clamp if a[1] > a[2] => a[1],
        Fun::Clamp => a[0].clamp(a[1], a[2]),
        Fun::Mix => a[0] + (a[1] - a[0]) * a[2],
        Fun::Smoothstep => smoothstep(a[0], a[1], a[2]),
        Fun::Step => truth(a[1] >= a[0]),
        Fun::Hypot => a[0].hypot(a[1]),
        Fun::Adiff => {
            let d = (a[1] - a[0]).rem_euclid(TAU);
            if d > PI { d - TAU } else { d }
        }
        Fun::Tri => 1. - (2. * (a[0] - a[0].floor()) - 1.).abs(),
        Fun::If => {
            if a[0] > 0. {
                a[1]
            } else {
                a[2]
            }
        }
        Fun::Pick => a[1 + (a[0].floor().max(0.) as usize).min(a.len() - 2)],
        Fun::Hash | Fun::Noise | Fun::Spots | Fun::Rand | Fun::Rexp => 0.,
    }
}

fn draw(env: &mut Env) -> f64 {
    clean(env.draw.as_deref_mut().map_or(0., |d| d())).clamp(0., 1.)
}

fn call(f: Fun, a: &[f64], env: &mut Env) -> f64 {
    match f {
        Fun::Hash => hash(a[0], a[1], env.id),
        Fun::Noise => noise(a[0], a[1], env.id),
        Fun::Spots => spots(a[0], a[1], a[2], a[3], env.id),
        Fun::Rand => a[0] + (a[1] - a[0]) * draw(env),
        Fun::Rexp => -a[0] * (1. - draw(env)).max(1e-12).ln(),
        _ => pure(f, a),
    }
}

/// The original's integer hash in 0..1; each argument is truncated to 32 bits as JavaScript's `x | 0`.
pub fn hash3(x: f64, y: f64, z: f64) -> f64 {
    let int = |v: f64| v as i64 as i32;
    let mut h = int(x).wrapping_mul(374_761_393) ^ int(y).wrapping_mul(668_265_263) ^ int(z).wrapping_mul(1_442_695_041);
    h = (h ^ ((h as u32 >> 13) as i32)).wrapping_mul(1_274_126_177);
    h ^= (h as u32 >> 16) as i32;
    f64::from(h as u32) / 4_294_967_296.
}

fn hash(x: f64, y: f64, id: u32) -> f64 {
    hash3(x, y, f64::from(id))
}

fn noise(x: f64, y: f64, id: u32) -> f64 {
    let (x0, y0) = (x.floor(), y.floor());
    let ease = |k: f64| k * k * (3. - 2. * k);
    let (fx, fy) = (ease(x - x0), ease(y - y0));
    let at = |i: f64, j: f64| hash(x0 + i, y0 + j, id);
    let top = at(0., 0.) + (at(1., 0.) - at(0., 0.)) * fx;
    let bottom = at(0., 1.) + (at(1., 1.) - at(0., 1.)) * fx;
    (top + (bottom - top) * fy) * 2. - 1.
}

fn spots(x: f64, y: f64, cell: f64, radius: f64, id: u32) -> f64 {
    if cell <= 0. {
        return 0.;
    }
    let (gu, gv) = (x / cell, y / cell);
    let (cu, cv, seed) = (gu.floor(), gv.floor(), f64::from(id));
    let (jx, jy) = (0.25 + 0.5 * hash3(cu, cv, seed), 0.25 + 0.5 * hash3(cu, cv, seed + 11.));
    let r = radius / cell * (0.6 + 0.6 * hash3(cu, cv, seed + 23.));
    truth((gu - cu - jx).powi(2) + (gv - cv - jy).powi(2) < r * r)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAMED: [&str; 2] = ["open", "glide"];

    fn named() -> Vec<String> {
        NAMED.iter().map(|s| s.to_string()).collect()
    }

    fn scope(context: Context, named: &[String]) -> Scope<'_> {
        Scope { context, own: if context == Context::Sample { &["x", "y", "r", "a"] } else { &[] }, named }
    }

    fn parse(src: &str) -> Result<Formula, Error> {
        Formula::parse(src, &scope(Context::Creature, &named()))
    }

    fn eval_in(src: &str, context: Context, vars: &[(&str, f64)]) -> f64 {
        let named = named();
        let s = scope(context, &named);
        let f = Formula::parse(src, &s).unwrap_or_else(|e| panic!("{src}: {e}"));
        let mut values: Vec<f64> = s.names().map(|_| 0.).collect();
        for (name, v) in vars {
            values[s.names().position(|n| n == *name).unwrap()] = *v;
        }
        let mut n = 0.;
        let mut draw = || {
            n += 0.25;
            n
        };
        let mut env = Env { vars: &values, id: 7, draw: Some(&mut draw) };
        f.eval(&mut env, &mut Budget::new(1000)).unwrap()
    }

    fn eval(src: &str) -> f64 {
        eval_in(src, Context::Creature, &[])
    }

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn grammar_and_precedence() {
        for (src, want) in [
            ("1 + 2 * 3", 7.),
            ("(1 + 2) * 3", 9.),
            ("2 ^ 3 ^ 2", 512.),
            ("-2 ^ 2", -4.),
            ("2 ^ -1", 0.5),
            ("10 - 4 - 3", 3.),
            ("12 / 3 / 2", 2.),
            ("-1 % 4", 3.),
            ("7 % 0", 0.),
            ("1 / 0", 0.),
            ("1 < 2 and 3 >= 3", 1.),
            ("0 or 0", 0.),
            ("not 0", 1.),
            ("not 2 + 1", 1.),
            ("1 + 1 == 2", 1.),
            ("2 != 2", 0.),
            (".5 + 1.5e1 + 2E-1", 15.7),
            ("pi - tau / 2", 0.),
            ("e", E),
            ("  3  ", 3.),
            ("-1.45", -1.45),
            ("(-8) ^ 0.5", 0.),
            ("(-8) ^ 3", -512.),
            ("0 ^ -1", LIMIT),
        ] {
            assert!(near(eval(src), want), "{src} = {} not {want}", eval(src));
        }
        for bad in ["", "1 +", "(1", "1)", "1 2", "2pi", "2e", "a b", "min(1,)", "min(,1)", "1 ! 2", "1 = 2", "1 < 2 == 1", "and", "sin", "3 .", "1..2", "f(1)"]
        {
            assert!(parse(bad).is_err(), "{bad}");
        }
        assert_eq!(parse("Sin(1)"), Err(Error::Syntax), "names are lower case");
        assert_eq!(parse("foo + 1"), Err(Error::Unknown("foo".into())));
        assert_eq!(parse("foo(1)"), Err(Error::Unknown("foo".into())));
    }

    #[test]
    fn every_function() {
        for (src, want) in [
            ("abs(-2)", 2.),
            ("sign(-3) + sign(0) * 10 + sign(5) * 100", 99.),
            ("floor(-1.5)", -2.),
            ("ceil(1.2)", 2.),
            ("round(2.5) + round(-2.5)", 1.),
            ("fract(-1.25)", 0.75),
            ("sqrt(9) + sqrt(-4)", 3.),
            ("sin(pi / 2)", 1.),
            ("cos(0)", 1.),
            ("tan(pi / 2)", 1e3),
            ("atan(1)", PI / 4.),
            ("atan2(1, 0)", PI / 2.),
            ("exp(0) + (exp(1000) == exp(50))", 2.),
            ("ln(e) + ln(0) + ln(-1)", 1.),
            ("pow(2, 10)", 1024.),
            ("min(3, 4) + max(3, 4)", 7.),
            ("clamp(5, 0, 2) + clamp(-1, 0, 2) + clamp(1, 3, 2)", 5.),
            ("mix(2, 4, 0.5) + mix(0, 1, 2)", 5.),
            ("smoothstep(0, 1, 0.5) + smoothstep(0, 1, 2) + smoothstep(1, 1, 1) + smoothstep(1, 1, 0)", 2.5),
            ("step(1, 0.5) + step(1, 1)", 1.),
            ("hypot(3, 4)", 5.),
            ("adiff(0, pi)", PI),
            ("adiff(0, -pi)", PI),
            ("adiff(0.1, tau)", -0.1),
            ("adiff(3, -3)", 2. * PI - 6.),
            ("tri(0) + tri(0.5) * 10 + tri(0.25) * 100", 60.),
            ("if(1, 2, 3) + if(0, 2, 3) * 10 + if(-1, 0, 1) * 100", 132.),
            ("pick(1, 10, 20, 30)", 20.),
            ("pick(-5, 10, 20) + pick(99, 10, 20) + pick(1.9, 1, 2, 3, 4, 5, 6)", 32.),
        ] {
            assert!(near(eval(src), want), "{src} = {} not {want}", eval(src));
        }
        let h = eval("hash(3, 4)");
        assert!((0. ..=1.).contains(&h) && h == eval("hash(3.7, 4.2)") && h != eval("hash(4, 3)"));
        for x in 0..40 {
            let n = eval(&format!("noise({} * 0.37, 1.3)", x));
            assert!((-1. ..=1.).contains(&n));
            let s = eval(&format!("spots({} * 0.3, 0.7, 2, 0.4)", x));
            assert!(s == 0. || s == 1.);
        }
        assert!((0..60).any(|x| eval(&format!("spots({x} * 0.2, 0.5, 1, 0.3)")) == 1.), "some spots exist");
        assert_eq!(eval("spots(1, 1, 0, 1)"), 0.);
        assert!(near(eval_in("rand(10, 20) + rand(0, 4)", Context::Entry, &[]), 14.5));
        assert!(near(eval_in("rexp(2)", Context::Entry, &[]), -2. * 0.75f64.ln()));
        assert!(near(eval_in("if(1, rand(0, 1), rand(0, 1)) + rand(0, 1)", Context::Entry, &[]), 1.), "a drawing if draws both branches");
        assert!(near(eval("if(1, 2, 1 / 0) + if(0, sqrt(-1), 3)"), 5.));
        assert_eq!(FUNS.len(), 31);
        assert!(FUNS.iter().all(|(n, ..)| reserved(n)));
    }

    #[test]
    fn folding_keeps_meaning_and_cost_counts_steps() {
        let f = parse("2 * pi * 3 + sin(0)").unwrap();
        assert_eq!((f.nodes(), f.value()), (1, Some(6. * PI)));
        let f = parse("open * (1 + 1)").unwrap();
        assert_eq!(f.nodes(), 3);
        assert_eq!(f.value(), None);
        assert!(parse("hash(1, 2)").unwrap().value().is_none(), "hash depends on the creature");
        assert_eq!(Formula::constant(f64::NAN).value(), Some(0.));
        assert_eq!(Formula::constant(f64::NEG_INFINITY).value(), Some(-LIMIT));
    }

    #[test]
    fn binding_folds_what_is_known_and_keeps_the_value() {
        let named = named();
        let s = scope(Context::Sample, &named);
        let slot = |name: &str| s.names().position(|n| n == name).unwrap();
        let (x, open) = (slot("x"), slot("open"));
        let known = |i: usize| (i != x).then_some(if i == open { 0.5 } else { 2. });
        for (src, nodes) in [
            ("sin(open * 3 + t) * x", 3),
            ("if(open > 1, x * x * x, x + 1)", 3),
            ("open < 1 and x > 0", 5),
            ("open > 1 and x > 0", 1),
            ("open < 1 or x > 0", 1),
            ("pick(open * 4, x, x * 2, x * 3, 9)", 3),
            ("hash(x, id) + hash(t, id) + noise(open, t)", 7),
            ("x + 1 + 2", 5),
        ] {
            let f = Formula::parse(src, &s).unwrap();
            let bound = f.bind(known, 7);
            assert!(bound.nodes() == nodes && bound.nodes() <= f.nodes(), "{src}: {}", bound.nodes());
            for xv in [-3., 0., 0.25, 1.5, 1e12] {
                let mut vars: Vec<f64> = (0..s.names().count()).map(|i| known(i).unwrap_or(xv)).collect();
                vars[x] = xv;
                let run = |f: &Formula| f.eval(&mut Env { vars: &vars, id: 7, draw: None }, &mut Budget::new(100)).unwrap();
                assert_eq!(run(&f).to_bits(), run(&bound).to_bits(), "{src} at x = {xv}");
            }
        }
        let entry = Formula::parse("rand(0, 1) + speed", &scope(Context::Entry, &[])).unwrap();
        assert!(entry.bind(|_| Some(1.), 1).draws() && entry.bind(|_| Some(1.), 1).value().is_none(), "draws are never folded");
        for src in [
            "if(speed, rand(0, 1), rand(0, 1)) + rand(0, 1)",
            "pick(speed, rand(0, 1), 2) + rand(0, 1)",
            "(speed and rand(0, 1)) + (1 - speed or rand(0, 1)) + rand(0, 1)",
        ] {
            let f = Formula::parse(src, &scope(Context::Entry, &[])).unwrap();
            let draws = |f: &Formula| {
                let mut n = 0;
                let mut draw = || {
                    n += 1;
                    0.5
                };
                f.eval(&mut Env { vars: &[0.; 64], id: 1, draw: Some(&mut draw) }, &mut Budget::new(100)).unwrap();
                n
            };
            assert_eq!(draws(&f.bind(|_| Some(0.), 1)), draws(&f), "{src}");
        }
        assert_eq!(parse("t * 2").unwrap().bind(|_| Some(f64::NAN), 1).value(), Some(0.));
    }

    #[test]
    fn limits() {
        let long = format!("1{}", " ".repeat(MAX_BYTES));
        assert_eq!(parse(&long), Err(Error::TooLong));
        assert!(parse(&format!("1{}", " ".repeat(MAX_BYTES - 1))).is_ok());
        let sum = |n: usize| vec!["t"; n].join("+");
        assert!(parse(&sum(32)).is_ok(), "63 nodes");
        assert_eq!(parse(&sum(33)), Err(Error::TooManyNodes));
        assert_eq!(parse(&"-".repeat(80)), Err(Error::TooManyNodes));
        assert_eq!(parse(&format!("{}1", "-".repeat(63))).unwrap().value(), Some(-1.));
        assert_eq!(parse(&format!("{}1{}", "(".repeat(16), ")".repeat(16))).unwrap().value(), Some(1.));
        assert_eq!(parse(&format!("{}1{}", "(".repeat(17), ")".repeat(17))), Err(Error::TooDeep));
        assert_eq!(parse(&format!("{}1{}", "abs(".repeat(17), ")".repeat(17))), Err(Error::TooDeep));
        assert_eq!(parse(&"(".repeat(200)), Err(Error::TooDeep));
        assert_eq!(parse(&"2^".repeat(100)), Err(Error::TooManyNodes));
        assert!(parse("pick(1, 2, 3, 4, 5, 6, 7, 8)").is_ok());
        assert_eq!(parse("pick(1, 2, 3, 4, 5, 6, 7, 8, 9)"), Err(Error::Arguments("pick")));
        assert_eq!(parse("pick(1)"), Err(Error::Arguments("pick")));
        assert_eq!(parse("sin(1, 2)"), Err(Error::Arguments("sin")));
        assert_eq!(parse("clamp(1, 2)"), Err(Error::Arguments("clamp")));
        assert_eq!(parse("min()"), Err(Error::Arguments("min")));
    }

    #[test]
    fn contexts_limit_what_a_formula_reads() {
        let named = named();
        let reads = |context, src: &str| Formula::parse(src, &scope(context, &named));
        assert!(reads(Context::Creature, "phase + open + glide + grip").is_ok());
        assert_eq!(reads(Context::Creature, "u + 1"), Err(Error::NotHere("u".into())));
        assert_eq!(reads(Context::Creature, "rand(0, 1)"), Err(Error::NotHere("rand".into())));
        assert_eq!(reads(Context::Sample, "rexp(1)"), Err(Error::NotHere("rexp".into())));
        assert_eq!(reads(Context::Strand, "x"), Err(Error::NotHere("x".into())));
        assert_eq!(reads(Context::Spine, "f"), Err(Error::NotHere("f".into())));
        assert!(reads(Context::Sample, "u * v * side + lu + lv + x + y + r + a + t").is_ok());
        assert!(reads(Context::Strand, "f + i + k + side + open").is_ok());
        assert!(reads(Context::Spine, "s * phase").is_ok());
        let entry = reads(Context::Entry, "rand(0.5, 1.5) * speed").unwrap();
        assert!(entry.draws() && !reads(Context::Creature, "speed").unwrap().draws());
        let s = scope(Context::Sample, &named);
        let names: Vec<&str> = s.names().collect();
        assert_eq!(names.len(), 24 + 5 + 4 + 2);
        assert_eq!(&names[29..], ["x", "y", "r", "a", "open", "glide"]);
        let f = Formula::parse("x + glide", &s).unwrap();
        assert!(f.reads(29) && f.reads(34) && !f.reads(0));
        assert!(reserved("speed") && reserved("q") && reserved("pi") && reserved("not") && reserved("pick") && !reserved("open"));
        assert_eq!(eval_in("u + x * 10", Context::Sample, &[("u", 1.), ("x", 2.)]), 21.);
    }

    #[test]
    fn the_budget_stops_evaluation() {
        let f = parse("t + t + t").unwrap();
        let vars = [1.; 24];
        let mut env = Env { vars: &vars, id: 1, draw: None };
        let mut budget = Budget::new(12);
        assert_eq!(f.eval(&mut env, &mut budget), Some(3.));
        assert_eq!(f.eval(&mut env, &mut budget), Some(3.));
        assert_eq!(budget.left(), 2);
        assert_eq!(f.eval(&mut env, &mut budget), None);
        assert_eq!(budget.left(), 0, "a formula that does not fit spends the rest");
        assert_eq!(Formula::constant(1.).eval(&mut env, &mut budget), None);
        let mut env = Env { vars: &[], id: 1, draw: None };
        assert_eq!(f.eval(&mut env, &mut Budget::new(5)), Some(0.), "missing slots read 0");
        let r = Formula::parse("rand(2, 4)", &scope(Context::Entry, &[])).unwrap();
        assert_eq!(r.eval(&mut env, &mut Budget::new(5)), Some(2.), "no generator draws 0");
    }

    #[test]
    fn results_are_always_finite() {
        let hostile = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1e300, -1e300, f64::MIN_POSITIVE / 2., -0., 0.];
        let srcs = [
            "t * t * t",
            "t / speed",
            "t % speed",
            "t ^ speed",
            "exp(t) * ln(speed)",
            "tan(t) + atan2(t, speed)",
            "sqrt(t) - hypot(t, speed)",
            "noise(t, speed) + hash(t, speed) + spots(t, speed, t, speed)",
            "pick(t, t, speed) + adiff(t, speed) + tri(t) + fract(t)",
            "smoothstep(t, speed, t) + clamp(t, speed, t) + mix(t, speed, t)",
            "1e999 - 1e999",
            "99999999999999999999999999999999999999 * 1e308",
        ];
        for &a in &hostile {
            for &b in &hostile {
                for src in srcs {
                    let v = eval_in(src, Context::Creature, &[("t", a), ("speed", b)]);
                    assert!(v.is_finite() && v.abs() <= LIMIT, "{src} with {a}, {b} = {v}");
                }
            }
        }
    }

    #[test]
    fn hostile_text_is_refused_without_panicking() {
        for bad in ["1 + é", "1\u{0}", "t\n+1", "t\t", "\u{202e}1", "€", "1 # 2", "{1}", "[1]", "'1'", "\"1\"", "1;", "a.b", "--1)"] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
        assert_eq!(parse("1 + é"), Err(Error::Characters));
        assert!(parse(&"9".repeat(250)).unwrap().value() == Some(LIMIT));
        assert!(parse(&format!("0.{}1", "0".repeat(250))).is_ok());
        let mut seed = 0x1234_5678u32;
        let alphabet = b"0123456789.e+-*/%^(),<>=! andortsinpickmx_";
        for _ in 0..5000 {
            let len = (seed % 40) as usize;
            let src: String = (0..len)
                .map(|_| {
                    seed ^= seed << 13;
                    seed ^= seed >> 17;
                    seed ^= seed << 5;
                    alphabet[seed as usize % alphabet.len()] as char
                })
                .collect();
            if let Ok(f) = parse(&src) {
                assert!(f.nodes() <= MAX_NODES);
                let vars = [f64::NAN; 26];
                let v = f.eval(&mut Env { vars: &vars, id: 3, draw: None }, &mut Budget::new(64)).unwrap();
                assert!(v.is_finite(), "{src}");
            }
        }
    }
}
