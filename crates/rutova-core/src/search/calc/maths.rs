//! Sums:

use super::lexer::{lex, Tok};
use super::{plain_number, split_target, with_commas, Precision, Reply};

const MAX_DEPTH: usize = 64;
const EXACT: f64 = 9_007_199_254_740_992.0;

pub(super) fn answer(text: &str) -> Option<Reply> {
    if looks_like_date(text) {
        return None;
    }
    let words: Vec<&str> = text.split(' ').collect();
    if let Some((left, [base])) = split_target(&words) {
        let base = match *base {
            "hex" | "hexadecimal" => 16,
            "binary" | "bin" => 2,
            "octal" | "oct" => 8,
            "decimal" | "dec" => 10,
            _ => 0,
        };
        if base != 0 {
            return in_base(&left.join(" "), base);
        }
    }
    let sum = Sum::of(text)?;
    if !sum.asked && !sum.other_base {
        return None;
    }
    let mut reply = number_reply(sum.value)?;
    if sum.assumed_degrees {
        reply.note = " (degrees)";
    }
    Some(reply)
}

/// The value of a sum or of a lone number, for the units.
pub(super) fn value(text: &str) -> Option<f64> {
    Sum::of(text).map(|sum| sum.value)
}

fn number_reply(value: f64) -> Option<Reply> {
    let copy = plain_number(value, Precision::Sum)?;
    Some(Reply::new(with_commas(&copy), copy))
}

fn in_base(text: &str, base: u32) -> Option<Reply> {
    let sum = Sum::of(text)?;
    if sum.value.fract() != 0.0 || sum.value.abs() > EXACT {
        return None;
    }
    let sign = if sum.value < 0.0 { "-" } else { "" };
    let whole = sum.value.abs() as u64;
    match base {
        16 => Some(Reply::plain(format!("{sign}0x{whole:X}"))),
        2 => Some(Reply::plain(format!("{sign}0b{whole:b}"))),
        8 => Some(Reply::plain(format!("{sign}0o{whole:o}"))),
        _ if sum.other_base => number_reply(sum.value),
        _ => None,
    }
}

/// "2026-12-27" and "27/12/2026" are dates, not sums.
fn looks_like_date(text: &str) -> bool {
    ['-', '/', '.'].iter().any(|&mark| {
        let parts: Vec<&str> = text.split(mark).collect();
        let short = |part: &str| (1..=2).contains(&part.len());
        parts.len() == 3
            && parts
                .iter()
                .all(|part| part.bytes().all(|b| b.is_ascii_digit()))
            && ((parts[0].len() == 4 && short(parts[1]) && short(parts[2]))
                || (parts[2].len() == 4 && short(parts[0]) && short(parts[1])))
    })
}

struct Sum {
    value: f64,
    asked: bool,
    other_base: bool,
    assumed_degrees: bool,
}

impl Sum {
    fn of(text: &str) -> Option<Sum> {
        let tokens = lex(text)?;
        let other_base = tokens.iter().any(|token| matches!(token, Tok::BaseNum(_)));
        let mut parser = Parser {
            tokens,
            at: 0,
            depth: 0,
            asked: false,
            trig: 0,
            assumed_degrees: false,
        };
        let result = parser.sum()?;
        if parser.at != parser.tokens.len() {
            return None;
        }
        Some(Sum {
            value: result.v,
            asked: parser.asked,
            other_base,
            assumed_degrees: parser.assumed_degrees,
        })
    }
}

#[derive(Clone, Copy)]
struct Value {
    v: f64,
    percent: bool,
}

fn finite(v: f64) -> Option<Value> {
    v.is_finite().then_some(Value { v, percent: false })
}

/// Adds, and turns the tiny rest that 0.1+0.2-0.3 leaves into 0.
fn add(a: f64, b: f64) -> f64 {
    let sum = a + b;
    let broken = a.fract() != 0.0 || b.fract() != 0.0;
    if broken && sum.abs() <= 4.5e-16 * a.abs().max(b.abs()) {
        0.0
    } else {
        sum
    }
}

/// Takes 7.999999999999999 as the 8 it stands for.
fn settle(v: f64) -> f64 {
    let whole = v.round();
    if (v - whole).abs() <= (1e-14 * v.abs().max(1.0)).min(1e-9) {
        whole
    } else {
        v
    }
}

/// A result of 0 from numbers that are not 0 is only too small to hold.
fn not_lost(result: f64, may_be_zero: bool) -> Option<Value> {
    if result == 0.0 && !may_be_zero {
        return None;
    }
    finite(result)
}

struct Parser {
    tokens: Vec<Tok>,
    at: usize,
    depth: usize,
    asked: bool,
    trig: usize,
    assumed_degrees: bool,
}

impl Parser {
    fn peek(&self) -> Option<Tok> {
        self.tokens.get(self.at).copied()
    }

    fn take(&mut self, token: Tok) -> bool {
        let found = self.peek() == Some(token);
        if found {
            self.at += 1;
        }
        found
    }

    fn sum(&mut self) -> Option<Value> {
        let mut left = self.product()?;
        loop {
            let sign = match self.peek() {
                Some(Tok::Op('+')) => 1.0,
                Some(Tok::Op('-')) => -1.0,
                _ => return Some(left),
            };
            self.at += 1;
            self.asked = true;
            let right = self.product()?;
            left = if right.percent && !left.percent {
                finite(left.v * add(1.0, sign * right.v))?
            } else {
                finite(add(left.v, sign * right.v))?
            };
        }
    }

    fn product(&mut self) -> Option<Value> {
        let mut left = self.signed()?;
        let mut divided = false;
        loop {
            let op = match self.peek() {
                Some(Tok::Op(op @ ('*' | '/' | 'm'))) => {
                    self.at += 1;
                    op
                }
                Some(Tok::Percent { even: true }) if self.starts_value(self.at + 1) => {
                    self.at += 1;
                    'm'
                }
                Some(Tok::Open | Tok::Func(_) | Tok::Pi) if !left.percent => {
                    if divided {
                        return None;
                    }
                    '*'
                }
                _ => return Some(left),
            };
            self.asked = true;
            let right = self.signed()?;
            left = match op {
                '*' => not_lost(left.v * right.v, left.v == 0.0 || right.v == 0.0)?,
                '/' if right.v != 0.0 => not_lost(left.v / right.v, left.v == 0.0)?,
                'm' => finite(remainder(left.v, right.v)?)?,
                _ => return None,
            };
            divided = op == '/';
        }
    }

    fn starts_value(&self, at: usize) -> bool {
        matches!(
            self.tokens.get(at),
            Some(Tok::Num(_) | Tok::BaseNum(_) | Tok::Open | Tok::Func(_) | Tok::Pi | Tok::E)
        )
    }

    /// Every way down goes through here, so the depth is counted here.
    fn signed(&mut self) -> Option<Value> {
        self.depth += 1;
        if self.depth > MAX_DEPTH + 1 {
            return None;
        }
        let result = if self.take(Tok::Op('-')) {
            self.signed().map(|inner| Value {
                v: -inner.v,
                ..inner
            })
        } else {
            self.take(Tok::Op('+'));
            self.power()
        };
        self.depth -= 1;
        result
    }

    fn power(&mut self) -> Option<Value> {
        let base = self.after_value()?;
        if !self.take(Tok::Op('^')) {
            return Some(base);
        }
        self.asked = true;
        let power = self.signed()?;
        raise(base.v, power.v)
    }

    fn after_value(&mut self) -> Option<Value> {
        let mut value = self.atom()?;
        loop {
            match self.peek() {
                Some(Tok::Raised(power)) => {
                    self.at += 1;
                    self.asked = true;
                    value = raise(value.v, f64::from(power))?;
                }
                Some(Tok::Degrees | Tok::Radians) if self.trig > 0 => self.at += 1,
                Some(Tok::Percent { even }) if !(even && self.starts_value(self.at + 1)) => {
                    self.at += 1;
                    return self.percent(value.v / 100.0);
                }
                _ => return Some(value),
            }
        }
    }

    /// "52% of 900", "20% off 80", "15% tip on 80", or only "52%".
    fn percent(&mut self, part: f64) -> Option<Value> {
        let kind = match self.peek() {
            Some(kind @ (Tok::Of | Tok::Off | Tok::TipOn)) => kind,
            _ => {
                return Some(Value {
                    v: part,
                    percent: true,
                })
            }
        };
        self.at += 1;
        self.asked = true;
        let whole = self.signed()?.v;
        match kind {
            Tok::Of => finite(part * whole),
            Tok::Off if part <= 1.0 => finite(whole * (1.0 - part)),
            Tok::TipOn => finite(whole * (1.0 + part)),
            _ => None,
        }
    }

    fn atom(&mut self) -> Option<Value> {
        let token = self.peek()?;
        self.at += 1;
        match token {
            Tok::Num(v) | Tok::BaseNum(v) => finite(v),
            Tok::Pi => finite(std::f64::consts::PI),
            Tok::E => finite(std::f64::consts::E),
            Tok::Open => {
                let inner = self.sum()?;
                self.take(Tok::Close).then_some(inner)
            }
            Tok::Func(name) => self.function(name),
            _ => None,
        }
    }

    fn function(&mut self, name: &'static str) -> Option<Value> {
        self.asked = true;
        self.take(Tok::Of);
        let trig = matches!(name, "sin" | "cos" | "tan");
        self.trig += usize::from(trig);
        let start = self.at;
        let mut inputs = Vec::new();
        if self.take(Tok::Open) {
            loop {
                inputs.push(self.sum()?.v);
                if !self.take(Tok::Comma) {
                    break;
                }
            }
            if !self.take(Tok::Close) {
                return None;
            }
            if trig && matches!(self.peek(), Some(Tok::Degrees | Tok::Radians)) {
                self.at += 1;
            }
        } else {
            inputs.push(self.signed()?.v);
        }
        self.trig -= usize::from(trig);
        if trig {
            let degrees = self.in_degrees(start)?;
            return match inputs[..] {
                [x] => trigonometry(name, x, degrees),
                _ => None,
            };
        }
        call(name, &inputs)
    }

    /// People type "sin 30" and "sin(pi/2)":
    fn in_degrees(&mut self, start: usize) -> Option<bool> {
        let used = &self.tokens[start..self.at];
        let degrees = used.contains(&Tok::Degrees);
        let radians = used.contains(&Tok::Radians);
        if degrees && radians {
            return None;
        }
        let assumed = !degrees && !radians && !used.contains(&Tok::Pi);
        self.assumed_degrees |= assumed;
        Some(degrees || assumed)
    }
}

fn raise(base: f64, power: f64) -> Option<Value> {
    if base == 0.0 && power <= 0.0 {
        return None;
    }
    not_lost(base.powf(power), base == 0.0)
}

fn remainder(a: f64, b: f64) -> Option<f64> {
    if b <= 0.0 || (a / b).abs() > EXACT {
        return None;
    }
    Some(add(a, -b * settle(a / b).floor()))
}

fn trigonometry(name: &str, x: f64, degrees: bool) -> Option<Value> {
    let angle = if degrees { (x % 360.0).to_radians() } else { x };
    let (sin, cos) = angle.sin_cos();
    let clean = |v: f64| if v.abs() < 1e-15 { 0.0 } else { v };
    match name {
        "sin" => finite(clean(sin)),
        "cos" => finite(clean(cos)),
        _ if clean(cos) == 0.0 => None,
        _ => finite(clean(sin / cos)),
    }
}

fn call(name: &str, inputs: &[f64]) -> Option<Value> {
    let result = match (name, inputs) {
        ("min", [first, _, ..]) => inputs.iter().copied().fold(*first, f64::min),
        ("max", [first, _, ..]) => inputs.iter().copied().fold(*first, f64::max),
        ("sqrt", [x]) if *x >= 0.0 => x.sqrt(),
        ("cbrt", [x]) => x.cbrt(),
        ("log", [x]) if *x > 0.0 => x.log10(),
        ("ln", [x]) if *x > 0.0 => x.ln(),
        ("abs", [x]) => x.abs(),
        ("floor", [x]) => settle(*x).floor(),
        ("ceil", [x]) => settle(*x).ceil(),
        ("round", [x]) => round(*x),
        ("round", [x, places]) if places.fract() == 0.0 && (0.0..=12.0).contains(places) => {
            let scale = 10f64.powf(*places);
            round(x * scale) / scale
        }
        _ => return None,
    };
    finite(result)
}

/// Halves go up.
fn round(v: f64) -> f64 {
    (settle(v * 2.0) / 2.0).round()
}
