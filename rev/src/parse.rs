use crate::ast::*;
use std::collections::BTreeMap;
use std::fmt;

#[derive(Debug, Clone, PartialEq)]
pub struct ParseError {
    pub line: usize,
    pub msg: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.msg)
    }
}
impl std::error::Error for ParseError {}

#[derive(Clone, Debug, PartialEq)]
enum T {
    Num(i64),
    Id(String),
    Sym(&'static str),
    Eof,
}

const SYMS2: [&str; 11] = ["+=", "-=", "^=", "<>", "<=", ">=", "<<", ">>", "!=", "&&", "||"];
const SYMS1: [&str; 18] = ["+", "-", "*", "/", "%", "&", "|", "^", "=", "<", ">", "!", "(", ")", "{", "}", "[", "]"];
const KEYWORDS: [&str; 13] =
    ["var", "array", "proc", "main", "call", "uncall", "if", "then", "else", "fi", "from", "do", "loop"];

fn lex(src: &str) -> Result<Vec<(T, usize)>, ParseError> {
    let c: Vec<char> = src.chars().collect();
    let (mut i, mut line, mut out) = (0, 1, Vec::new());
    let err = |line, msg: &str| ParseError { line, msg: msg.to_string() };
    while i < c.len() {
        let ch = c[i];
        if ch == '\n' {
            line += 1;
            i += 1;
        } else if ch.is_whitespace() {
            i += 1;
        } else if ch == '/' && c.get(i + 1) == Some(&'/') {
            while i < c.len() && c[i] != '\n' {
                i += 1;
            }
        } else if ch.is_ascii_digit() {
            let st = i;
            let hex = ch == '0' && matches!(c.get(i + 1), Some('x') | Some('X'));
            i += if hex { 2 } else { 0 };
            while i < c.len() && c[i].is_ascii_alphanumeric() {
                i += 1;
            }
            let txt: String = c[st..i].iter().collect();
            let v = if hex { u64::from_str_radix(&txt[2..], 16).map(|v| v as i64).ok() } else { txt.parse::<i64>().ok() };
            out.push((T::Num(v.ok_or_else(|| err(line, &format!("bad number '{txt}'")))?), line));
        } else if ch.is_alphabetic() || ch == '_' {
            let st = i;
            while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_') {
                i += 1;
            }
            out.push((T::Id(c[st..i].iter().collect()), line));
        } else {
            let two: String = c[i..(i + 2).min(c.len())].iter().collect();
            if let Some(s) = SYMS2.iter().find(|s| **s == two) {
                out.push((T::Sym(*s), line));
                i += 2;
            } else if let Some(s) = SYMS1.iter().chain([";", ","].iter()).find(|s| s.chars().next() == Some(ch)) {
                out.push((T::Sym(*s), line));
                i += 1;
            } else {
                return Err(err(line, &format!("unexpected character '{ch}'")));
            }
        }
    }
    out.push((T::Eof, line));
    Ok(out)
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Loc {
    Var(usize),
    Arr(usize),
}

fn reads(e: &Expr, out: &mut Vec<Loc>) {
    match e {
        Expr::Num(_) => {}
        Expr::Var(v) => out.push(Loc::Var(*v)),
        Expr::Index(a, i) => {
            out.push(Loc::Arr(*a));
            reads(i, out);
        }
        Expr::Un(_, x) => reads(x, out),
        Expr::Bin(_, a, b) => {
            reads(a, out);
            reads(b, out);
        }
    }
}

fn lv_loc(l: &Lv) -> Loc {
    match l {
        Lv::Var(v) => Loc::Var(*v),
        Lv::Index(a, _) => Loc::Arr(*a),
    }
}

fn lv_reads(l: &Lv, out: &mut Vec<Loc>) {
    if let Lv::Index(_, i) = l {
        reads(i, out);
    }
}

struct Parser {
    toks: Vec<(T, usize)>,
    pos: usize,
    syms: Symbols,
    called: Vec<(String, usize)>,
}

type R<T> = Result<T, ParseError>;

pub fn parse(src: &str) -> R<Program> {
    let mut p = Parser { toks: lex(src)?, pos: 0, syms: Symbols::default(), called: Vec::new() };
    let mut procs = BTreeMap::new();
    let mut order = Vec::new();
    let mut main = None;
    loop {
        match p.peek().clone() {
            T::Eof => break,
            T::Id(k) if k == "var" => {
                p.pos += 1;
                loop {
                    let name = p.ident()?;
                    p.declare(&name)?;
                    p.syms.vars.push(name);
                    if !p.eat(",") {
                        break;
                    }
                }
                p.expect(";")?;
            }
            T::Id(k) if k == "array" => {
                p.pos += 1;
                let name = p.ident()?;
                p.declare(&name)?;
                p.expect("[")?;
                let len = match p.next() {
                    T::Num(n) if (1..=1 << 24).contains(&n) => n as usize,
                    _ => return Err(p.err("array length must be a number between 1 and 16777216")),
                };
                p.expect("]")?;
                p.expect(";")?;
                p.syms.arrays.push((name, len));
            }
            T::Id(k) if k == "proc" => {
                p.pos += 1;
                let name = p.ident()?;
                if procs.contains_key(&name) {
                    return Err(p.err(&format!("procedure '{name}' defined twice")));
                }
                p.expect("{")?;
                let body = p.stmts()?;
                p.expect("}")?;
                order.push(name.clone());
                procs.insert(name, body);
            }
            T::Id(k) if k == "main" => {
                p.pos += 1;
                if main.is_some() {
                    return Err(p.err("main defined twice"));
                }
                p.expect("{")?;
                main = Some(p.stmts()?);
                p.expect("}")?;
            }
            _ => return Err(p.err("expected 'var', 'array', 'proc' or 'main'")),
        }
    }
    for (name, line) in &p.called {
        if !procs.contains_key(name) {
            return Err(ParseError { line: *line, msg: format!("unknown procedure '{name}'") });
        }
    }
    let main = main.ok_or(ParseError { line: 0, msg: "program has no 'main' block".into() })?;
    Ok(Program { syms: p.syms, procs, order, main })
}

impl Parser {
    fn peek(&self) -> &T {
        &self.toks[self.pos].0
    }
    fn line(&self) -> usize {
        self.toks[self.pos].1
    }
    fn err(&self, msg: &str) -> ParseError {
        ParseError { line: self.line(), msg: msg.to_string() }
    }
    fn next(&mut self) -> T {
        let t = self.toks[self.pos].0.clone();
        if self.pos + 1 < self.toks.len() {
            self.pos += 1;
        }
        t
    }
    fn eat(&mut self, s: &str) -> bool {
        if matches!(self.peek(), T::Sym(x) if *x == s) {
            self.pos += 1;
            true
        } else {
            false
        }
    }
    fn expect(&mut self, s: &str) -> R<()> {
        if self.eat(s) { Ok(()) } else { Err(self.err(&format!("expected '{s}'"))) }
    }
    fn is_kw(&self, k: &str) -> bool {
        matches!(self.peek(), T::Id(x) if x == k)
    }
    fn eat_kw(&mut self, k: &str) -> bool {
        let hit = self.is_kw(k);
        if hit {
            self.pos += 1;
        }
        hit
    }
    fn expect_kw(&mut self, k: &str) -> R<()> {
        if self.eat_kw(k) { Ok(()) } else { Err(self.err(&format!("expected '{k}'"))) }
    }
    fn ident(&mut self) -> R<String> {
        match self.next() {
            T::Id(s) if !KEYWORDS.contains(&s.as_str()) && s != "until" && s != "skip" => Ok(s),
            _ => Err(self.err("expected an identifier")),
        }
    }
    fn declare(&self, name: &str) -> R<()> {
        if KEYWORDS.contains(&name) || self.syms.vars.iter().any(|v| v == name) || self.syms.arrays.iter().any(|(a, _)| a == name) {
            return Err(self.err(&format!("'{name}' is already declared or reserved")));
        }
        Ok(())
    }

    fn at_block_end(&self) -> bool {
        matches!(self.peek(), T::Eof | T::Sym("}"))
            || ["else", "fi", "loop", "until"].iter().any(|k| self.is_kw(k))
    }

    fn stmts(&mut self) -> R<Vec<Stmt>> {
        let mut v = Vec::new();
        while !self.at_block_end() {
            v.push(self.stmt()?);
            if !self.eat(";") {
                break;
            }
        }
        Ok(v)
    }

    fn stmt(&mut self) -> R<Stmt> {
        if self.eat_kw("skip") {
            return Ok(Stmt::Skip);
        }
        if self.is_kw("call") || self.is_kw("uncall") {
            let un = self.is_kw("uncall");
            self.pos += 1;
            let line = self.line();
            let name = self.ident()?;
            self.called.push((name.clone(), line));
            return Ok(if un { Stmt::Uncall(name) } else { Stmt::Call(name) });
        }
        if self.eat_kw("if") {
            let test = self.expr()?;
            self.expect_kw("then")?;
            let then = self.stmts()?;
            let els = if self.eat_kw("else") { self.stmts()? } else { Vec::new() };
            self.expect_kw("fi")?;
            return Ok(Stmt::If { test, then, els, assert: self.expr()? });
        }
        if self.eat_kw("from") {
            let from = self.expr()?;
            self.expect_kw("do")?;
            let body = self.stmts()?;
            let step = if self.eat_kw("loop") { self.stmts()? } else { Vec::new() };
            self.expect_kw("until")?;
            return Ok(Stmt::Loop { from, body, step, until: self.expr()? });
        }
        let target = self.lvalue()?;
        let line = self.line();
        let op = match self.next() {
            T::Sym(s @ ("+=" | "-=" | "^=" | "<>")) => s,
            _ => return Err(ParseError { line, msg: "expected '+=', '-=', '^=' or '<>'".into() }),
        };
        let (mut written, mut read) = (vec![lv_loc(&target)], Vec::new());
        lv_reads(&target, &mut read);
        let stmt = if op == "<>" {
            let other = self.lvalue()?;
            written.push(lv_loc(&other));
            lv_reads(&other, &mut read);
            Stmt::Swap(target, other)
        } else {
            let e = self.expr()?;
            reads(&e, &mut read);
            match op {
                "+=" => Stmt::Add(target, e),
                "-=" => Stmt::Sub(target, e),
                _ => Stmt::Xor(target, e),
            }
        };
        // The heart of reversibility: the right-hand side must not depend on what is being modified.
        if let Some(l) = read.iter().find(|l| written.contains(l)) {
            let what = match l {
                Loc::Var(v) => self.syms.vars[*v].clone(),
                Loc::Arr(a) => self.syms.arrays[*a].0.clone(),
            };
            return Err(ParseError { line, msg: format!("not reversible: '{what}' is modified and also read by the same statement") });
        }
        Ok(stmt)
    }

    fn lvalue(&mut self) -> R<Lv> {
        let name = self.ident()?;
        if self.eat("[") {
            let a = self.array_id(&name)?;
            let i = self.expr()?;
            self.expect("]")?;
            return Ok(Lv::Index(a, i));
        }
        Ok(Lv::Var(self.var_id(&name)?))
    }

    fn var_id(&self, n: &str) -> R<usize> {
        self.syms.vars.iter().position(|v| v == n).ok_or_else(|| self.err(&format!("unknown variable '{n}'")))
    }
    fn array_id(&self, n: &str) -> R<usize> {
        self.syms.arrays.iter().position(|(a, _)| a == n).ok_or_else(|| self.err(&format!("unknown array '{n}'")))
    }

    // precedence climbing, lowest to highest
    fn expr(&mut self) -> R<Expr> {
        self.binary(0)
    }

    fn binary(&mut self, level: usize) -> R<Expr> {
        const LEVELS: [&[(&str, BinOp)]; 9] = [
            &[("||", BinOp::LOr)],
            &[("&&", BinOp::LAnd)],
            &[("|", BinOp::Or)],
            &[("^", BinOp::Xor)],
            &[("&", BinOp::And)],
            &[("=", BinOp::Eq), ("!=", BinOp::Ne)],
            &[("<=", BinOp::Le), (">=", BinOp::Ge), ("<", BinOp::Lt), (">", BinOp::Gt)],
            &[("<<", BinOp::Shl), (">>", BinOp::Shr)],
            &[("+", BinOp::Add), ("-", BinOp::Sub)],
        ];
        const TOP: [(&str, BinOp); 3] = [("*", BinOp::Mul), ("/", BinOp::Div), ("%", BinOp::Rem)];
        let ops: &[(&str, BinOp)] = if level < LEVELS.len() { LEVELS[level] } else { &TOP };
        let sub = |p: &mut Parser| if level < LEVELS.len() { p.binary(level + 1) } else { p.unary() };
        let mut lhs = if level < LEVELS.len() { self.binary(level + 1)? } else { self.unary()? };
        'outer: loop {
            for (s, op) in ops {
                if self.eat(s) {
                    let rhs = sub(self)?;
                    lhs = Expr::Bin(*op, Box::new(lhs), Box::new(rhs));
                    continue 'outer;
                }
            }
            return Ok(lhs);
        }
    }

    fn unary(&mut self) -> R<Expr> {
        if self.eat("-") {
            return Ok(Expr::Un(UnOp::Neg, Box::new(self.unary()?)));
        }
        if self.eat("!") {
            return Ok(Expr::Un(UnOp::Not, Box::new(self.unary()?)));
        }
        if self.eat("(") {
            let e = self.expr()?;
            self.expect(")")?;
            return Ok(e);
        }
        if let T::Num(n) = self.peek().clone() {
            self.pos += 1;
            return Ok(Expr::Num(n));
        }
        let name = self.ident()?;
        if self.eat("[") {
            let a = self.array_id(&name)?;
            let i = self.expr()?;
            self.expect("]")?;
            return Ok(Expr::Index(a, Box::new(i)));
        }
        Ok(Expr::Var(self.var_id(&name)?))
    }
}
