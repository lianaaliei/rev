use crate::ast::*;
use std::collections::HashMap;
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Direction {
    Forward,
    Backward,
}

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub steps: u64,
    pub depth: usize,
    pub trace: bool,
}

impl Default for Limits {
    fn default() -> Self {
        Limits { steps: 200_000_000, depth: 100_000, trace: false }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum RunError {
    /// A reversibility condition was violated at runtime; the program is not a valid reversible program.
    Assertion(String),
    DivisionByZero,
    OutOfBounds { array: String, index: i64 },
    StepLimit,
    DepthLimit,
}

impl fmt::Display for RunError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RunError::Assertion(m) => write!(f, "reversibility violation: {m}"),
            RunError::DivisionByZero => write!(f, "division by zero"),
            RunError::OutOfBounds { array, index } => write!(f, "index {index} out of bounds for array '{array}'"),
            RunError::StepLimit => write!(f, "step limit exceeded"),
            RunError::DepthLimit => write!(f, "call depth limit exceeded"),
        }
    }
}
impl std::error::Error for RunError {}

#[derive(Clone, Debug, PartialEq)]
pub struct State {
    pub vars: Vec<i64>,
    pub arrays: Vec<Vec<i64>>,
}

impl State {
    pub fn new(p: &Program) -> State {
        State { vars: vec![0; p.syms.vars.len()], arrays: p.syms.arrays.iter().map(|(_, n)| vec![0; *n]).collect() }
    }

    /// `name=5` for a scalar, `name=1,2,3` to fill the start of an array.
    pub fn set(&mut self, p: &Program, name: &str, value: &str) -> Result<(), String> {
        let num = |s: &str| -> Result<i64, String> {
            let s = s.trim();
            match s.strip_prefix("0x") {
                Some(h) => u64::from_str_radix(h, 16).map(|v| v as i64).map_err(|e| format!("bad number '{s}': {e}")),
                None => s.parse().map_err(|e| format!("bad number '{s}': {e}")),
            }
        };
        if let Some(i) = p.syms.vars.iter().position(|v| v == name) {
            self.vars[i] = num(value)?;
        } else if let Some(i) = p.syms.arrays.iter().position(|(a, _)| a == name) {
            let vals = value.split(',').map(num).collect::<Result<Vec<_>, _>>()?;
            if vals.len() > self.arrays[i].len() {
                return Err(format!("too many values for array '{name}'"));
            }
            self.arrays[i][..vals.len()].copy_from_slice(&vals);
        } else {
            return Err(format!("unknown variable '{name}'"));
        }
        Ok(())
    }

    pub fn describe(&self, p: &Program) -> String {
        let mut parts: Vec<String> = p.syms.vars.iter().zip(&self.vars).map(|(n, v)| format!("{n} = {v}")).collect();
        for ((n, _), a) in p.syms.arrays.iter().zip(&self.arrays) {
            parts.push(format!("{n} = {a:?}"));
        }
        parts.join("\n")
    }

    pub fn get(&self, p: &Program, name: &str) -> Option<i64> {
        p.syms.vars.iter().position(|v| v == name).map(|i| self.vars[i])
    }
}

/// Runs `main` of the program in the given direction on `st`.
/// Backward execution runs the syntactic inverse, so it undoes a forward run exactly.
pub fn run(p: &Program, st: &mut State, dir: Direction, lim: Limits) -> Result<(), RunError> {
    let inv: HashMap<String, Vec<Stmt>> = p.procs.iter().map(|(n, b)| (n.clone(), invert(b))).collect();
    let main = match dir {
        Direction::Forward => p.main.clone(),
        Direction::Backward => invert(&p.main),
    };
    // Deep recursion (e.g. recursive procedures) needs more stack than a default thread has.
    std::thread::scope(|sc| {
        std::thread::Builder::new()
            .stack_size(1 << 30)
            .spawn_scoped(sc, || {
                let mut m = M { p, inv: &inv, st, steps: 0, depth: 0, lim };
                m.block(&main)
            })
            .expect("failed to spawn interpreter thread")
            .join()
            .unwrap_or_else(|_| Err(RunError::DepthLimit))
    })
}

struct M<'a> {
    p: &'a Program,
    inv: &'a HashMap<String, Vec<Stmt>>,
    st: &'a mut State,
    steps: u64,
    depth: usize,
    lim: Limits,
}

impl<'a> M<'a> {
    fn block(&mut self, b: &[Stmt]) -> Result<(), RunError> {
        for s in b {
            self.exec(s)?;
        }
        Ok(())
    }

    fn index(&self, a: usize, e: &Expr) -> Result<usize, RunError> {
        let i = self.eval(e)?;
        if i < 0 || i as usize >= self.st.arrays[a].len() {
            return Err(RunError::OutOfBounds { array: self.p.syms.arrays[a].0.clone(), index: i });
        }
        Ok(i as usize)
    }

    fn get(&self, l: &Lv) -> Result<i64, RunError> {
        Ok(match l {
            Lv::Var(v) => self.st.vars[*v],
            Lv::Index(a, e) => self.st.arrays[*a][self.index(*a, e)?],
        })
    }

    fn set(&mut self, l: &Lv, v: i64) -> Result<(), RunError> {
        match l {
            Lv::Var(x) => self.st.vars[*x] = v,
            Lv::Index(a, e) => {
                let i = self.index(*a, e)?;
                self.st.arrays[*a][i] = v;
            }
        }
        Ok(())
    }

    fn eval(&self, e: &Expr) -> Result<i64, RunError> {
        Ok(match e {
            Expr::Num(n) => *n,
            Expr::Var(v) => self.st.vars[*v],
            Expr::Index(a, i) => self.st.arrays[*a][self.index(*a, i)?],
            Expr::Un(UnOp::Neg, x) => self.eval(x)?.wrapping_neg(),
            Expr::Un(UnOp::Not, x) => (self.eval(x)? == 0) as i64,
            Expr::Bin(BinOp::LAnd, a, b) => (self.eval(a)? != 0 && self.eval(b)? != 0) as i64,
            Expr::Bin(BinOp::LOr, a, b) => (self.eval(a)? != 0 || self.eval(b)? != 0) as i64,
            Expr::Bin(op, a, b) => {
                let (x, y) = (self.eval(a)?, self.eval(b)?);
                match op {
                    BinOp::Add => x.wrapping_add(y),
                    BinOp::Sub => x.wrapping_sub(y),
                    BinOp::Mul => x.wrapping_mul(y),
                    BinOp::Div => if y == 0 { return Err(RunError::DivisionByZero) } else { x.wrapping_div(y) },
                    BinOp::Rem => if y == 0 { return Err(RunError::DivisionByZero) } else { x.wrapping_rem(y) },
                    BinOp::And => x & y,
                    BinOp::Or => x | y,
                    BinOp::Xor => x ^ y,
                    BinOp::Shl => x.wrapping_shl((y & 63) as u32),
                    BinOp::Shr => x.wrapping_shr((y & 63) as u32),
                    BinOp::Eq => (x == y) as i64,
                    BinOp::Ne => (x != y) as i64,
                    BinOp::Lt => (x < y) as i64,
                    BinOp::Le => (x <= y) as i64,
                    BinOp::Gt => (x > y) as i64,
                    BinOp::Ge => (x >= y) as i64,
                    BinOp::LAnd | BinOp::LOr => unreachable!(),
                }
            }
        })
    }

    fn truth(&self, e: &Expr) -> Result<bool, RunError> {
        Ok(self.eval(e)? != 0)
    }

    fn exec(&mut self, s: &Stmt) -> Result<(), RunError> {
        self.steps += 1;
        if self.steps > self.lim.steps {
            return Err(RunError::StepLimit);
        }
        let (p, inv) = (self.p, self.inv); // shared refs copied out: no borrow of `self`
        match s {
            Stmt::Add(l, e) => { let v = self.eval(e)?; let c = self.get(l)?; self.set(l, c.wrapping_add(v))?; }
            Stmt::Sub(l, e) => { let v = self.eval(e)?; let c = self.get(l)?; self.set(l, c.wrapping_sub(v))?; }
            Stmt::Xor(l, e) => { let v = self.eval(e)?; let c = self.get(l)?; self.set(l, c ^ v)?; }
            Stmt::Swap(a, b) => {
                let (x, y) = (self.get(a)?, self.get(b)?);
                self.set(a, y)?;
                self.set(b, x)?;
            }
            Stmt::Skip => {}
            Stmt::Call(n) | Stmt::Uncall(n) => {
                self.depth += 1;
                if self.depth > self.lim.depth {
                    return Err(RunError::DepthLimit);
                }
                let body = if matches!(s, Stmt::Call(_)) { &p.procs[n] } else { &inv[n] };
                self.block(body)?;
                self.depth -= 1;
            }
            Stmt::If { test, then, els, assert } => {
                let t = self.truth(test)?;
                self.block(if t { then } else { els })?;
                let a = self.truth(assert)?;
                if a != t {
                    let y = &p.syms;
                    return Err(RunError::Assertion(format!(
                        "after the {} branch the exit assertion `{}` is {}, but it must be {}",
                        if t { "then" } else { "else" },
                        expr_str(assert, y),
                        a,
                        t
                    )));
                }
            }
            Stmt::Loop { from, body, step, until } => {
                if !self.truth(from)? {
                    return Err(RunError::Assertion(format!("loop entry condition `{}` must be true", expr_str(from, &p.syms))));
                }
                loop {
                    self.block(body)?;
                    if self.truth(until)? {
                        break;
                    }
                    self.block(step)?;
                    if self.truth(from)? {
                        return Err(RunError::Assertion(format!(
                            "loop condition `{}` must be false after the first iteration",
                            expr_str(from, &p.syms)
                        )));
                    }
                    self.steps += 1;
                    if self.steps > self.lim.steps {
                        return Err(RunError::StepLimit);
                    }
                }
            }
        }
        if self.lim.trace && !matches!(s, Stmt::If { .. } | Stmt::Loop { .. } | Stmt::Call(_) | Stmt::Uncall(_)) {
            println!("{:<34}| {}", simple_str(s, &p.syms), self.st.describe(p).replace('\n', "  "));
        }
        Ok(())
    }
}
