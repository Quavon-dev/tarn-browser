// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Reads a formula's source into the postfix program `Formula` runs.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Tok<'s> {
    Num(f64),
    Name(&'s str),
    Sym(&'static str),
}

const SYMS: [&str; 15] = ["<=", ">=", "==", "!=", "<", ">", "+", "-", "*", "/", "%", "^", "(", ")", ","];

fn tokens(src: &str) -> Result<Vec<Tok<'_>>, Error> {
    let b = src.as_bytes();
    let (mut out, mut i) = (Vec::new(), 0);
    let digits = |mut i: usize| {
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        i
    };
    while i < b.len() {
        let c = b[i];
        if c == b' ' {
            i += 1;
        } else if c.is_ascii_digit() || (c == b'.' && b.get(i + 1).is_some_and(u8::is_ascii_digit)) {
            let start = i;
            i = digits(i);
            if b.get(i) == Some(&b'.') {
                i = digits(i + 1);
            }
            if matches!(b.get(i), Some(b'e' | b'E')) {
                let sign = usize::from(matches!(b.get(i + 1), Some(b'+' | b'-')));
                if b.get(i + 1 + sign).is_some_and(u8::is_ascii_digit) {
                    i = digits(i + 1 + sign);
                }
            }
            out.push(Tok::Num(src[start..i].parse::<f64>().map_err(|_| Error::Syntax)?));
        } else if c == b'_' || c.is_ascii_lowercase() {
            let start = i;
            while i < b.len() && (b[i] == b'_' || b[i].is_ascii_lowercase() || b[i].is_ascii_digit()) {
                i += 1;
            }
            out.push(Tok::Name(&src[start..i]));
        } else {
            let sym = SYMS.iter().find(|s| src[i..].starts_with(**s)).ok_or(Error::Syntax)?;
            out.push(Tok::Sym(sym));
            i += sym.len();
        }
    }
    Ok(out)
}

/// The postfix program of `src` and whether it draws.
pub(super) fn program(src: &str, scope: &Scope) -> Result<(Vec<Op>, bool), Error> {
    let mut p = Parser { toks: tokens(src)?, at: 0, ops: Vec::new(), written: 0, pending: 0, depth: 0, scope, draws: false };
    p.or()?;
    if p.at != p.toks.len() {
        return Err(Error::Syntax);
    }
    Ok((p.ops, p.draws))
}

struct Parser<'s, 'a> {
    toks: Vec<Tok<'s>>,
    at: usize,
    ops: Vec<Op>,
    written: usize,
    pending: usize,
    depth: usize,
    scope: &'a Scope<'a>,
    draws: bool,
}

impl<'s> Parser<'s, '_> {
    fn peek(&self) -> Option<Tok<'s>> {
        self.toks.get(self.at).copied()
    }

    fn eat(&mut self, want: Tok) -> bool {
        let hit = self.peek() == Some(want);
        self.at += usize::from(hit);
        hit
    }

    fn emit(&mut self, op: Op) -> Result<(), Error> {
        self.written += 1;
        if self.written > MAX_NODES {
            return Err(Error::TooManyNodes);
        }
        let args = match op {
            Op::Num(_) | Op::Var(_) | Op::Unless(_) | Op::Skip(_) => {
                self.ops.push(op);
                return Ok(());
            }
            Op::Neg | Op::Not => 1,
            Op::Bin(_) => 2,
            Op::Call(f, n) => {
                if matches!(f, Fun::Hash | Fun::Noise | Fun::Spots | Fun::Rand | Fun::Rexp) {
                    usize::MAX
                } else {
                    usize::from(n)
                }
            }
        };
        let start = self.ops.len().saturating_sub(args);
        if args != usize::MAX && args <= self.ops.len() && self.ops[start..].iter().all(|o| matches!(o, Op::Num(_))) {
            let a: Vec<f64> = self.ops[start..].iter().map(|o| if let Op::Num(v) = o { *v } else { 0. }).collect();
            let v = match op {
                Op::Neg => -a[0],
                Op::Not => truth(a[0] <= 0.),
                Op::Bin(b) => binary(b, a[0], a[1]),
                Op::Call(f, _) => pure(f, &a),
                Op::Num(_) | Op::Var(_) | Op::Unless(_) | Op::Skip(_) => a[0],
            };
            self.ops.truncate(start);
            self.ops.push(Op::Num(clean(v)));
        } else {
            self.ops.push(op);
        }
        Ok(())
    }

    fn nest(&mut self) -> Result<(), Error> {
        self.depth += 1;
        if self.depth > MAX_DEPTH { Err(Error::TooDeep) } else { Ok(()) }
    }

    fn hold(&mut self) -> Result<(), Error> {
        self.pending += 1;
        if self.written + self.pending > MAX_NODES { Err(Error::TooManyNodes) } else { Ok(()) }
    }

    fn or(&mut self) -> Result<(), Error> {
        self.and()?;
        while self.eat(Tok::Name("or")) {
            self.and()?;
            self.emit(Op::Bin(Bin::Or))?;
        }
        Ok(())
    }

    fn and(&mut self) -> Result<(), Error> {
        self.cmp()?;
        while self.eat(Tok::Name("and")) {
            self.cmp()?;
            self.emit(Op::Bin(Bin::And))?;
        }
        Ok(())
    }

    fn cmp(&mut self) -> Result<(), Error> {
        self.sum()?;
        let ops = [("<", Bin::Lt), ("<=", Bin::Le), (">", Bin::Gt), (">=", Bin::Ge), ("==", Bin::Eq), ("!=", Bin::Ne)];
        if let Some((_, b)) = ops.iter().find(|(s, _)| self.peek() == Some(Tok::Sym(s))) {
            self.at += 1;
            self.sum()?;
            self.emit(Op::Bin(*b))?;
        }
        Ok(())
    }

    fn sum(&mut self) -> Result<(), Error> {
        self.prod()?;
        loop {
            let b = if self.eat(Tok::Sym("+")) {
                Bin::Add
            } else if self.eat(Tok::Sym("-")) {
                Bin::Sub
            } else {
                return Ok(());
            };
            self.prod()?;
            self.emit(Op::Bin(b))?;
        }
    }

    fn prod(&mut self) -> Result<(), Error> {
        self.unary()?;
        loop {
            let b = if self.eat(Tok::Sym("*")) {
                Bin::Mul
            } else if self.eat(Tok::Sym("/")) {
                Bin::Div
            } else if self.eat(Tok::Sym("%")) {
                Bin::Mod
            } else {
                return Ok(());
            };
            self.unary()?;
            self.emit(Op::Bin(b))?;
        }
    }

    fn unary(&mut self) -> Result<(), Error> {
        let op = if self.eat(Tok::Sym("-")) {
            Op::Neg
        } else if self.eat(Tok::Name("not")) {
            Op::Not
        } else {
            return self.power();
        };
        self.hold()?;
        self.unary()?;
        self.pending -= 1;
        self.emit(op)
    }

    fn power(&mut self) -> Result<(), Error> {
        self.atom()?;
        if self.eat(Tok::Sym("^")) {
            self.hold()?;
            self.unary()?;
            self.pending -= 1;
            self.emit(Op::Bin(Bin::Pow))?;
        }
        Ok(())
    }

    fn atom(&mut self) -> Result<(), Error> {
        let tok = self.peek().ok_or(Error::Syntax)?;
        self.at += 1;
        match tok {
            Tok::Num(v) => self.emit(Op::Num(clean(v))),
            Tok::Sym("(") => {
                self.nest()?;
                self.or()?;
                self.depth -= 1;
                if self.eat(Tok::Sym(")")) { Ok(()) } else { Err(Error::Syntax) }
            }
            Tok::Name(name) if self.eat(Tok::Sym("(")) => self.call(name),
            Tok::Name(name) => {
                if let Some((_, v)) = CONSTANTS.iter().find(|(n, _)| *n == name) {
                    self.emit(Op::Num(*v))
                } else if let Some(slot) = self.scope.slot(name) {
                    self.emit(Op::Var(slot))
                } else if reserved(name) && !KEYWORDS.contains(&name) && !FUNS.iter().any(|(n, ..)| *n == name) {
                    Err(Error::NotHere(name.to_owned()))
                } else {
                    Err(if reserved(name) { Error::Syntax } else { Error::Unknown(name.to_owned()) })
                }
            }
            Tok::Sym(_) => Err(Error::Syntax),
        }
    }

    fn call(&mut self, name: &str) -> Result<(), Error> {
        let &(name, f, arity) = FUNS.iter().find(|(n, ..)| *n == name).ok_or_else(|| Error::Unknown(name.to_owned()))?;
        if matches!(f, Fun::Rand | Fun::Rexp) {
            if self.scope.context != Context::Entry {
                return Err(Error::NotHere(name.to_owned()));
            }
            self.draws = true;
        }
        self.nest()?;
        let mut n = 0;
        if !self.eat(Tok::Sym(")")) {
            loop {
                n += 1;
                if n > MAX_ARGS {
                    return Err(Error::Arguments(name));
                }
                self.or()?;
                if self.eat(Tok::Sym(")")) {
                    break;
                }
                if !self.eat(Tok::Sym(",")) {
                    return Err(Error::Syntax);
                }
            }
        }
        self.depth -= 1;
        let fits = if arity == 0 { n >= 2 } else { n == arity };
        if !fits {
            return Err(Error::Arguments(name));
        }
        self.emit(Op::Call(f, n as u8))
    }
}
