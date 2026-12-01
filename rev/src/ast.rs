use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UnOp {
    Neg,
    Not,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BinOp {
    Add, Sub, Mul, Div, Rem, And, Or, Xor, Shl, Shr, Eq, Ne, Lt, Le, Gt, Ge, LAnd, LOr,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Num(i64),
    Var(usize),
    Index(usize, Box<Expr>),
    Un(UnOp, Box<Expr>),
    Bin(BinOp, Box<Expr>, Box<Expr>),
}

/// Assignable location: a scalar or an array element.
#[derive(Clone, Debug, PartialEq)]
pub enum Lv {
    Var(usize),
    Index(usize, Expr),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Stmt {
    Add(Lv, Expr),
    Sub(Lv, Expr),
    Xor(Lv, Expr),
    Swap(Lv, Lv),
    Skip,
    Call(String),
    Uncall(String),
    /// `if test then .. else .. fi assert` : `assert` must be true exactly when `test` was.
    If { test: Expr, then: Vec<Stmt>, els: Vec<Stmt>, assert: Expr },
    /// `from a do s1 loop s2 until b` : `a` is true only on entry, `b` ends the loop.
    Loop { from: Expr, body: Vec<Stmt>, step: Vec<Stmt>, until: Expr },
}

#[derive(Default, Clone, Debug)]
pub struct Symbols {
    pub vars: Vec<String>,
    pub arrays: Vec<(String, usize)>,
}

#[derive(Clone, Debug)]
pub struct Program {
    pub syms: Symbols,
    pub procs: BTreeMap<String, Vec<Stmt>>,
    pub order: Vec<String>,
    pub main: Vec<Stmt>,
}

/// The exact inverse of a statement sequence: reverse the order, invert each statement.
pub fn invert(stmts: &[Stmt]) -> Vec<Stmt> {
    stmts.iter().rev().map(invert_stmt).collect()
}

fn invert_stmt(s: &Stmt) -> Stmt {
    match s {
        Stmt::Add(l, e) => Stmt::Sub(l.clone(), e.clone()),
        Stmt::Sub(l, e) => Stmt::Add(l.clone(), e.clone()),
        Stmt::Xor(..) | Stmt::Swap(..) | Stmt::Skip => s.clone(),
        Stmt::Call(p) => Stmt::Uncall(p.clone()),
        Stmt::Uncall(p) => Stmt::Call(p.clone()),
        // The exit assertion becomes the entry test, and vice versa.
        Stmt::If { test, then, els, assert } => {
            Stmt::If { test: assert.clone(), then: invert(then), els: invert(els), assert: test.clone() }
        }
        // S1 (S2 S1)^k  reversed is  inv(S1) (inv(S2) inv(S1))^k, entered where the loop ended.
        Stmt::Loop { from, body, step, until } => {
            Stmt::Loop { from: until.clone(), body: invert(body), step: invert(step), until: from.clone() }
        }
    }
}

impl Program {
    /// Program whose `main` is the inverse of this one's (procedures stay: `call` <-> `uncall`).
    pub fn inverted(&self) -> Program {
        Program { main: invert(&self.main), ..self.clone() }
    }

    pub fn to_source(&self) -> String {
        let mut o = String::new();
        if !self.syms.vars.is_empty() {
            o += &format!("var {};\n", self.syms.vars.join(", "));
        }
        for (n, len) in &self.syms.arrays {
            o += &format!("array {n}[{len}];\n");
        }
        for name in &self.order {
            o += &format!("\nproc {name} {{\n");
            block(&self.procs[name], &self.syms, 1, &mut o);
            o += "}\n";
        }
        o += "\nmain {\n";
        block(&self.main, &self.syms, 1, &mut o);
        o += "}\n";
        o
    }
}

pub fn expr_str(e: &Expr, y: &Symbols) -> String {
    let op = |o: &BinOp| match o {
        BinOp::Add => "+", BinOp::Sub => "-", BinOp::Mul => "*", BinOp::Div => "/", BinOp::Rem => "%",
        BinOp::And => "&", BinOp::Or => "|", BinOp::Xor => "^", BinOp::Shl => "<<", BinOp::Shr => ">>",
        BinOp::Eq => "=", BinOp::Ne => "!=", BinOp::Lt => "<", BinOp::Le => "<=", BinOp::Gt => ">",
        BinOp::Ge => ">=", BinOp::LAnd => "&&", BinOp::LOr => "||",
    };
    match e {
        Expr::Num(n) => n.to_string(),
        Expr::Var(v) => y.vars[*v].clone(),
        Expr::Index(a, i) => format!("{}[{}]", y.arrays[*a].0, expr_str(i, y)),
        Expr::Un(UnOp::Neg, x) => format!("-({})", expr_str(x, y)),
        Expr::Un(UnOp::Not, x) => format!("!({})", expr_str(x, y)),
        Expr::Bin(o, a, b) => format!("({} {} {})", expr_str(a, y), op(o), expr_str(b, y)),
    }
}

fn lv_str(l: &Lv, y: &Symbols) -> String {
    match l {
        Lv::Var(v) => y.vars[*v].clone(),
        Lv::Index(a, i) => format!("{}[{}]", y.arrays[*a].0, expr_str(i, y)),
    }
}

/// One-line rendering of a simple statement (used by the tracer).
pub fn simple_str(s: &Stmt, y: &Symbols) -> String {
    match s {
        Stmt::Add(l, e) => format!("{} += {}", lv_str(l, y), expr_str(e, y)),
        Stmt::Sub(l, e) => format!("{} -= {}", lv_str(l, y), expr_str(e, y)),
        Stmt::Xor(l, e) => format!("{} ^= {}", lv_str(l, y), expr_str(e, y)),
        Stmt::Swap(a, b) => format!("{} <> {}", lv_str(a, y), lv_str(b, y)),
        Stmt::Skip => "skip".into(),
        Stmt::Call(p) => format!("call {p}"),
        Stmt::Uncall(p) => format!("uncall {p}"),
        _ => "<compound>".into(),
    }
}

fn block(stmts: &[Stmt], y: &Symbols, ind: usize, o: &mut String) {
    let pad = "  ".repeat(ind);
    for s in stmts {
        match s {
            Stmt::If { test, then, els, assert } => {
                o.push_str(&format!("{pad}if {} then\n", expr_str(test, y)));
                block(then, y, ind + 1, o);
                o.push_str(&format!("{pad}else\n"));
                block(els, y, ind + 1, o);
                o.push_str(&format!("{pad}fi {};\n", expr_str(assert, y)));
            }
            Stmt::Loop { from, body, step, until } => {
                o.push_str(&format!("{pad}from {} do\n", expr_str(from, y)));
                block(body, y, ind + 1, o);
                o.push_str(&format!("{pad}loop\n"));
                block(step, y, ind + 1, o);
                o.push_str(&format!("{pad}until {};\n", expr_str(until, y)));
            }
            s => o.push_str(&format!("{pad}{};\n", simple_str(s, y))),
        }
    }
}
