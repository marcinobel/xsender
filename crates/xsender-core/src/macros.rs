//! Macro text expansion, close to gSender's macro language:
//!
//! - `[expr]` is replaced by the value of a small math expression, for example
//!   `G0 X[xmax + 5]`. Names: machine values (`posx`, `mposz`, `xmin`, …),
//!   text values (`modal.units`, `modal.wcs`, …) and saved globals.
//! - `%name = expr` saves a value in the session globals (also `%global.name`).
//! - `%wait` waits until the machine has finished every move so far.
//! - `%if expr` / `%else` / `%endif` keep or skip lines (no loops).
//!
//! There is no JavaScript: the language is deliberately small.

use anyhow::{anyhow, bail, Result};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Send(String),
    Wait,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Val {
    Num(f64),
    Text(String),
}

impl Val {
    fn num(&self) -> Result<f64> {
        match self {
            Val::Num(n) => Ok(*n),
            Val::Text(t) => t.parse().map_err(|_| anyhow!("`{t}` is not a number")),
        }
    }
    fn show(&self) -> String {
        match self {
            Val::Num(n) => xsender_gcode::fmt_num(*n),
            Val::Text(t) => t.clone(),
        }
    }
}

/// Expands a macro into lines to send and waits. `globals` keeps values set
/// with `%name = …` between macro runs.
pub fn expand(text: &str, vars: &BTreeMap<String, Val>, globals: &mut BTreeMap<String, f64>) -> Result<Vec<Step>> {
    let mut out = vec![];
    // Stack of (this block is active, a branch was taken).
    let mut stack: Vec<(bool, bool)> = vec![];
    for (i, raw) in text.lines().enumerate() {
        let n = i + 1;
        let line = raw.trim();
        let active = stack.iter().all(|s| s.0);
        if let Some(rest) = line.strip_prefix('%') {
            let rest = rest.trim();
            let low = rest.to_ascii_lowercase();
            if low == "wait" {
                if active {
                    out.push(Step::Wait);
                }
            } else if let Some(cond) = low.strip_prefix("if ").map(|_| &rest[3..]) {
                let v = if active { eval(cond, vars, globals).map_err(|e| anyhow!("line {n}: {e}"))?.num()? != 0.0 } else { false };
                stack.push((v, v));
            } else if low == "else" {
                let top = stack.last_mut().ok_or_else(|| anyhow!("line {n}: %else without %if"))?;
                top.0 = !top.1;
                top.1 = true;
            } else if low == "endif" {
                stack.pop().ok_or_else(|| anyhow!("line {n}: %endif without %if"))?;
            } else if let Some((k, e)) = rest.split_once('=') {
                if active {
                    let k = k.trim().trim_start_matches("global.").to_string();
                    if k.is_empty() || !k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                        bail!("line {n}: `{k}` is not a valid name");
                    }
                    let v = eval(e, vars, globals).map_err(|e| anyhow!("line {n}: {e}"))?.num()?;
                    globals.insert(k, v);
                }
            } else {
                bail!("line {n}: unknown macro command `%{rest}`");
            }
            continue;
        }
        if !active {
            continue;
        }
        // Replace every [expr] (a G-code comment in parentheses stays as it is).
        let mut s = String::new();
        let mut rest = raw;
        while let Some(a) = rest.find('[') {
            let b = rest[a..].find(']').ok_or_else(|| anyhow!("line {n}: missing `]`"))? + a;
            s.push_str(&rest[..a]);
            let v = eval(&rest[a + 1..b], vars, globals).map_err(|e| anyhow!("line {n}: {e}"))?;
            s.push_str(&v.show());
            rest = &rest[b + 1..];
        }
        s.push_str(rest);
        let c = xsender_gcode::clean_line(&s);
        if !c.is_empty() {
            out.push(Step::Send(c));
        }
    }
    if !stack.is_empty() {
        bail!("%if without %endif");
    }
    Ok(out)
}

/// Evaluates a small expression: numbers, names, + - * / %, comparisons,
/// && ||, !, parentheses and abs/min/max/round/floor/ceil/sqrt.
pub fn eval(src: &str, vars: &BTreeMap<String, Val>, globals: &BTreeMap<String, f64>) -> Result<Val> {
    let toks = lex(src)?;
    let mut p = Parser { t: &toks, i: 0, vars, globals };
    let v = p.or()?;
    if p.i != toks.len() {
        bail!("cannot read `{}`", src.trim());
    }
    Ok(v)
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(f64),
    Name(String),
    Str(String),
    Op(&'static str),
}

fn lex(s: &str) -> Result<Vec<Tok>> {
    let c: Vec<char> = s.chars().collect();
    let mut i = 0;
    let mut out = vec![];
    const OPS: [&str; 18] = ["&&", "||", "==", "!=", ">=", "<=", "+", "-", "*", "/", "%", "(", ")", ",", ">", "<", "!", "?"];
    while i < c.len() {
        let ch = c[i];
        if ch.is_whitespace() {
            i += 1;
        } else if ch == '"' || ch == '\'' {
            let end = c[i + 1..].iter().position(|x| *x == ch).ok_or_else(|| anyhow!("text not closed"))? + i + 1;
            out.push(Tok::Str(c[i + 1..end].iter().collect()));
            i = end + 1;
        } else if ch.is_ascii_digit() || (ch == '.' && c.get(i + 1).is_some_and(|d| d.is_ascii_digit())) {
            let st = i;
            while i < c.len() && (c[i].is_ascii_digit() || c[i] == '.') {
                i += 1;
            }
            out.push(Tok::Num(c[st..i].iter().collect::<String>().parse()?));
        } else if ch.is_ascii_alphabetic() || ch == '_' {
            let st = i;
            while i < c.len() && (c[i].is_ascii_alphanumeric() || c[i] == '_' || c[i] == '.') {
                i += 1;
            }
            out.push(Tok::Name(c[st..i].iter().collect()));
        } else {
            let two: String = c[i..(i + 2).min(c.len())].iter().collect();
            if let Some(op) = OPS.iter().find(|o| o.len() == 2 && **o == two) {
                out.push(Tok::Op(op));
                i += 2;
            } else if let Some(op) = OPS.iter().find(|o| o.len() == 1 && o.starts_with(ch)) {
                out.push(Tok::Op(op));
                i += 1;
            } else {
                bail!("unexpected `{ch}`");
            }
        }
    }
    Ok(out)
}

struct Parser<'a> {
    t: &'a [Tok],
    i: usize,
    vars: &'a BTreeMap<String, Val>,
    globals: &'a BTreeMap<String, f64>,
}

fn b(v: bool) -> Val {
    Val::Num(if v { 1.0 } else { 0.0 })
}

impl Parser<'_> {
    fn eat(&mut self, op: &str) -> bool {
        if matches!(self.t.get(self.i), Some(Tok::Op(o)) if *o == op) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn or(&mut self) -> Result<Val> {
        let mut l = self.and()?;
        while self.eat("||") {
            let r = self.and()?;
            l = b(l.num()? != 0.0 || r.num()? != 0.0);
        }
        Ok(l)
    }
    fn and(&mut self) -> Result<Val> {
        let mut l = self.cmp()?;
        while self.eat("&&") {
            let r = self.cmp()?;
            l = b(l.num()? != 0.0 && r.num()? != 0.0);
        }
        Ok(l)
    }
    fn cmp(&mut self) -> Result<Val> {
        let l = self.add()?;
        for op in ["==", "!=", ">=", "<=", ">", "<"] {
            if self.eat(op) {
                let r = self.add()?;
                return Ok(match (&l, &r, op) {
                    (Val::Text(a), _, "==") => b(*a == r.show()),
                    (Val::Text(a), _, "!=") => b(*a != r.show()),
                    (_, Val::Text(c), "==") => b(l.show() == *c),
                    (_, Val::Text(c), "!=") => b(l.show() != *c),
                    _ => {
                        let (x, y) = (l.num()?, r.num()?);
                        b(match op {
                            "==" => (x - y).abs() < 1e-9,
                            "!=" => (x - y).abs() >= 1e-9,
                            ">=" => x >= y,
                            "<=" => x <= y,
                            ">" => x > y,
                            _ => x < y,
                        })
                    }
                });
            }
        }
        Ok(l)
    }
    fn add(&mut self) -> Result<Val> {
        let mut l = self.mul()?;
        loop {
            if self.eat("+") {
                l = Val::Num(l.num()? + self.mul()?.num()?);
            } else if self.eat("-") {
                l = Val::Num(l.num()? - self.mul()?.num()?);
            } else {
                return Ok(l);
            }
        }
    }
    fn mul(&mut self) -> Result<Val> {
        let mut l = self.unary()?;
        loop {
            if self.eat("*") {
                l = Val::Num(l.num()? * self.unary()?.num()?);
            } else if self.eat("/") {
                let r = self.unary()?.num()?;
                if r == 0.0 {
                    bail!("division by zero");
                }
                l = Val::Num(l.num()? / r);
            } else if self.eat("%") {
                l = Val::Num(l.num()? % self.unary()?.num()?);
            } else {
                return Ok(l);
            }
        }
    }
    fn unary(&mut self) -> Result<Val> {
        if self.eat("-") {
            return Ok(Val::Num(-self.unary()?.num()?));
        }
        if self.eat("!") {
            return Ok(b(self.unary()?.num()? == 0.0));
        }
        self.atom()
    }
    fn atom(&mut self) -> Result<Val> {
        let t = self.t.get(self.i).cloned().ok_or_else(|| anyhow!("expression ends too early"))?;
        self.i += 1;
        match t {
            Tok::Num(n) => Ok(Val::Num(n)),
            Tok::Str(t) => Ok(Val::Text(t)),
            Tok::Op("(") => {
                let v = self.or()?;
                if !self.eat(")") {
                    bail!("missing `)`");
                }
                Ok(v)
            }
            Tok::Name(n) if self.eat("(") => {
                let mut args = vec![self.or()?.num()?];
                while self.eat(",") {
                    args.push(self.or()?.num()?);
                }
                if !self.eat(")") {
                    bail!("missing `)` after {n}(");
                }
                let a = args[0];
                Ok(Val::Num(match n.as_str() {
                    "abs" => a.abs(),
                    "round" => a.round(),
                    "floor" => a.floor(),
                    "ceil" => a.ceil(),
                    "sqrt" => a.sqrt(),
                    "min" => args.iter().copied().fold(f64::INFINITY, f64::min),
                    "max" => args.iter().copied().fold(f64::NEG_INFINITY, f64::max),
                    _ => bail!("unknown function `{n}`"),
                }))
            }
            Tok::Name(n) => {
                let key = n.trim_start_matches("global.");
                if let Some(v) = self.globals.get(key) {
                    return Ok(Val::Num(*v));
                }
                self.vars.get(&n).cloned().ok_or_else(|| anyhow!("unknown name `{n}`"))
            }
            Tok::Op(o) => bail!("unexpected `{o}`"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars() -> BTreeMap<String, Val> {
        let mut v = BTreeMap::new();
        v.insert("posx".into(), Val::Num(12.5));
        v.insert("xmax".into(), Val::Num(100.0));
        v.insert("modal.units".into(), Val::Text("G21".into()));
        v
    }

    #[test]
    fn expressions_globals_conditions_and_waits() {
        let mut g = BTreeMap::new();
        let text = "%safe = 5 * 2\nG0 Z[safe]\nG0 X[xmax + 5] Y[-posx / 2]\n%wait\n%if modal.units == \"G21\"\n(metric)\nG0 X[round(posx)]\n%else\nG0 X1\n%endif\n%if posx > 100\nG0 Y99\n%endif";
        let s = expand(text, &vars(), &mut g).unwrap();
        assert_eq!(s, vec![Step::Send("G0 Z10".into()), Step::Send("G0 X105 Y-6.25".into()), Step::Wait, Step::Send("G0 X13".into())]);
        assert_eq!(g.get("safe"), Some(&10.0));
        // Globals stay for the next macro.
        let s = expand("G0 Z[global.safe + 1]", &vars(), &mut g).unwrap();
        assert_eq!(s, vec![Step::Send("G0 Z11".into())]);
    }

    #[test]
    fn mistakes_are_reported_with_the_line() {
        let mut g = BTreeMap::new();
        assert!(expand("G0 X[nope]", &vars(), &mut g).unwrap_err().to_string().contains("line 1: unknown name `nope`"));
        assert!(expand("G0\nG0 X[1/0]", &vars(), &mut g).unwrap_err().to_string().contains("line 2: division by zero"));
        assert!(expand("%if 1\nG0", &vars(), &mut g).is_err());
        assert!(expand("%frobnicate", &vars(), &mut g).is_err());
        assert_eq!(eval("min(3, 1, 2) + max(1, 4)", &vars(), &g).unwrap(), Val::Num(5.0));
        assert_eq!(eval("!(1 > 2) && 1", &vars(), &g).unwrap(), Val::Num(1.0));
    }
}
