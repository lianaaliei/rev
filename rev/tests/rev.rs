use rev::ast::invert;
use rev::{interp, parse, Direction, Limits, Program, RunError, State};

fn prog(src: &str) -> Program {
    parse(src).unwrap_or_else(|e| panic!("parse failed: {e}\n{src}"))
}

fn go(p: &Program, st: &mut State, d: Direction) -> Result<(), RunError> {
    interp::run(p, st, d, Limits::default())
}

fn state(p: &Program, sets: &[(&str, &str)]) -> State {
    let mut st = State::new(p);
    for (k, v) in sets {
        st.set(p, k, v).unwrap();
    }
    st
}

const FIB: &str = include_str!("../examples/fib.rev");
const CIPHER: &str = include_str!("../examples/cipher.rev");
const REVERSE: &str = include_str!("../examples/reverse.rev");

#[test]
fn fib_forward_and_backward() {
    let p = prog(FIB);
    let mut fibs = vec![(1i64, 1i64)]; // (F(n+1), F(n+2)) for n = 0
    for n in 1..60 {
        let (a, b) = fibs[n - 1];
        fibs.push((b, a + b));
    }
    for (n, &(a, b)) in fibs.iter().enumerate() {
        let mut st = state(&p, &[("n", &n.to_string())]);
        go(&p, &mut st, Direction::Forward).unwrap();
        assert_eq!((st.get(&p, "n"), st.get(&p, "x1"), st.get(&p, "x2")), (Some(0), Some(a), Some(b)), "n={n}");
        // same program, backwards: recover n from the pair
        let mut st = state(&p, &[("x1", &a.to_string()), ("x2", &b.to_string())]);
        go(&p, &mut st, Direction::Backward).unwrap();
        assert_eq!((st.get(&p, "n"), st.get(&p, "x1"), st.get(&p, "x2")), (Some(n as i64), Some(0), Some(0)));
    }
}

#[test]
fn cipher_matches_native_implementation_and_decrypts_by_running_backwards() {
    fn native(mut l: u64, mut r: u64, key: u64) -> (u64, u64) {
        for i in 0..16u64 {
            let f = (r.wrapping_mul(2654435761).wrapping_add(key.wrapping_mul(i + 1)) ^ (r >> 7)) & 0xFFFF_FFFF;
            l ^= f;
            std::mem::swap(&mut l, &mut r);
        }
        (l, r)
    }
    let p = prog(CIPHER);
    let mut x = 0x1234_5678_9ABC_DEF1u64;
    for _ in 0..200 {
        x ^= x << 13; x ^= x >> 7; x ^= x << 17;
        let (l, r, key) = (x & 0xFFFF_FFFF, (x >> 32) & 0xFFFF_FFFF, x.rotate_left(17) & 0xFFFF_FFFF);
        let mut st = state(&p, &[("L", &l.to_string()), ("R", &r.to_string()), ("key", &key.to_string())]);
        go(&p, &mut st, Direction::Forward).unwrap();
        let (el, er) = native(l, r, key);
        assert_eq!((st.get(&p, "L"), st.get(&p, "R")), (Some(el as i64), Some(er as i64)));
        go(&p, &mut st, Direction::Backward).unwrap(); // decrypt
        assert_eq!((st.get(&p, "L"), st.get(&p, "R")), (Some(l as i64), Some(r as i64)));
        assert_eq!(st.get(&p, "i"), Some(0));
    }
}

#[test]
fn array_reverse_is_involutive() {
    let p = prog(REVERSE);
    let mut st = state(&p, &[("a", "1,2,3,4,5,6,7,8")]);
    go(&p, &mut st, Direction::Forward).unwrap();
    assert_eq!(st.arrays[0], [8, 7, 6, 5, 4, 3, 2, 1]);
    go(&p, &mut st, Direction::Forward).unwrap();
    assert_eq!(st.arrays[0], [1, 2, 3, 4, 5, 6, 7, 8]);
}

#[test]
fn irreversible_statements_are_rejected_at_parse_time() {
    for (src, needle) in [
        ("var x; main { x += x }", "not reversible"),
        ("var x; main { x ^= x + 1 }", "not reversible"),
        ("var x; array a[4]; main { a[a[0]] += 1 }", "not reversible"),
        ("var x; array a[4]; main { x <> a[x] }", "not reversible"),
        ("var x; array a[4]; main { a[0] += a[1] }", "not reversible"), // whole array counts as modified
    ] {
        let e = parse(src).expect_err(&format!("should be rejected: {src}"));
        assert!(e.msg.contains(needle), "{src}: {e}");
    }
    // these are fine
    for src in ["var x, y; main { x += y }", "var x; array a[4]; main { a[x] += 1 }", "var x,y; main { x <> y }", "var x; main { x <> x }"] {
        parse(src).unwrap();
    }
}

#[test]
fn syntax_and_name_errors_have_line_numbers() {
    let e = parse("var x;\nmain {\n  y += 1\n}").unwrap_err();
    assert_eq!(e.line, 3);
    assert!(e.msg.contains("unknown variable"));
    assert!(parse("var x; main { call nope }").unwrap_err().msg.contains("unknown procedure"));
    assert!(parse("var x; var x; main { }").is_err());
    assert!(parse("var x;").unwrap_err().msg.contains("main"));
    assert!(parse("var x; main { x += }").is_err());
    assert!(parse("var x; main { x += 99999999999999999999 }").is_err());
}

#[test]
fn runtime_reversibility_checks() {
    // exit assertion disagrees with the entry test
    let p = prog("var x; main { if x = 0 then skip else skip fi x = 1 }");
    assert!(matches!(go(&p, &mut State::new(&p), Direction::Forward), Err(RunError::Assertion(_))));
    // loop entry condition false
    let p = prog("var i; main { from i = 5 do skip loop i += 1 until i = 7 }");
    assert!(matches!(go(&p, &mut State::new(&p), Direction::Forward), Err(RunError::Assertion(_))));
    // loop condition true again after the first iteration (not deterministic backwards)
    let p = prog("var i; main { from i = 0 do skip loop skip until i = 7 }");
    assert!(matches!(go(&p, &mut State::new(&p), Direction::Forward), Err(RunError::Assertion(_))));
    // a valid but endless loop (i never reaches -1 in practice): the step limit must stop it
    let p = prog("var i; main { from i = 0 do skip loop i += 1 until i = 0 - 1 }");
    let lim = Limits { steps: 10_000, ..Limits::default() };
    assert_eq!(interp::run(&p, &mut State::new(&p), Direction::Forward, lim), Err(RunError::StepLimit));
}

#[test]
fn arithmetic_errors_and_bounds() {
    let p = prog("var x, y; main { x += 1 / y }");
    assert_eq!(go(&p, &mut State::new(&p), Direction::Forward), Err(RunError::DivisionByZero));
    let p = prog("var i; array a[3]; main { a[i] += 1 }");
    let mut st = state(&p, &[("i", "3")]);
    assert!(matches!(go(&p, &mut st, Direction::Forward), Err(RunError::OutOfBounds { index: 3, .. })));
    // wrapping arithmetic keeps every statement invertible even at the edges
    let p = prog("var x, y; main { x += y }");
    let mut st = state(&p, &[("x", &i64::MAX.to_string()), ("y", "5")]);
    go(&p, &mut st, Direction::Forward).unwrap();
    assert_eq!(st.get(&p, "x"), Some(i64::MAX.wrapping_add(5)));
    go(&p, &mut st, Direction::Backward).unwrap();
    assert_eq!(st.get(&p, "x"), Some(i64::MAX));
}

#[test]
fn recursion_depth_is_bounded_not_a_crash() {
    let p = prog("var n; proc f { n += 1; call f } main { call f }");
    let lim = Limits { depth: 5_000, ..Limits::default() };
    assert_eq!(interp::run(&p, &mut State::new(&p), Direction::Forward, lim), Err(RunError::DepthLimit));
}

#[test]
fn double_inversion_is_identity_and_source_roundtrips() {
    for src in [FIB, CIPHER, REVERSE] {
        let p = prog(src);
        assert_eq!(invert(&invert(&p.main)), p.main);
        let printed = p.inverted().to_source();
        let reparsed = parse(&printed).unwrap_or_else(|e| panic!("printed inverse does not parse: {e}\n{printed}"));
        assert_eq!(reparsed.main, p.inverted().main);
    }
}

// ---------- property test: random reversible programs ----------

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize { (self.next() % n as u64) as usize }
}

fn gen_expr(r: &mut Rng, avoid: usize, depth: u32) -> String {
    if depth == 0 || r.below(3) == 0 {
        // leaf: constant or a data variable other than the target
        let others: Vec<usize> = (0..4).filter(|&v| v != avoid).collect();
        return if r.below(3) == 0 { r.below(40).to_string() } else { format!("d{}", others[r.below(others.len())]) };
    }
    let (a, b) = (gen_expr(r, avoid, depth - 1), gen_expr(r, avoid, depth - 1));
    match r.below(10) {
        0 => format!("({a} + {b})"),
        1 => format!("({a} - {b})"),
        2 => format!("({a} * {b})"),
        3 => format!("({a} ^ {b})"),
        4 => format!("({a} & {b})"),
        5 => format!("({a} | {b})"),
        6 => format!("({a} << {b})"),
        7 => format!("({a} >> {b})"),
        8 => format!("({a} / ({b} | 1))"),
        _ => format!("({a} < {b})"),
    }
}

/// Generates a block that is guaranteed to satisfy every reversibility condition:
/// `if` tests only read a variable its branches cannot write, loops use private counters.
fn gen_block(r: &mut Rng, w: &[usize], counters: &[usize], depth: u32, out: &mut Vec<String>) {
    for _ in 0..1 + r.below(4) {
        match r.below(8) {
            0 | 1 | 2 => {
                let t = w[r.below(w.len())];
                let op = ["+=", "-=", "^="][r.below(3)];
                out.push(format!("d{t} {op} {}", gen_expr(r, t, 2)));
            }
            3 if w.len() >= 2 => {
                let a = w[r.below(w.len())];
                let b = *w.iter().find(|&&x| x != a).unwrap();
                out.push(format!("d{a} <> d{b}"));
            }
            4 | 5 if depth > 0 && w.len() >= 2 => {
                let a = w[r.below(w.len())];
                let rest: Vec<usize> = w.iter().copied().filter(|&x| x != a).collect();
                let test = format!("d{a} < {}", r.below(50));
                let (mut t, mut e) = (vec![], vec![]);
                gen_block(r, &rest, counters, depth - 1, &mut t);
                gen_block(r, &rest, counters, depth - 1, &mut e);
                out.push(format!("if {test} then {} else {} fi {test}", t.join("; "), e.join("; ")));
            }
            6 | 7 if depth > 0 && !counters.is_empty() => {
                let c = counters[0];
                let n = 1 + r.below(4);
                let (mut b, mut s) = (vec![], vec![]);
                gen_block(r, w, &counters[1..], depth - 1, &mut b);
                gen_block(r, w, &counters[1..], depth - 1, &mut s);
                s.push(format!("c{c} += 1"));
                out.push(format!("from c{c} = 0 do {} loop {} until c{c} = {n}", b.join("; "), s.join("; ")));
                out.push(format!("c{c} -= {n}"));
            }
            _ => out.push(format!("d{} += {}", w[0], 1 + r.below(9))),
        }
    }
}

#[test]
fn random_reversible_programs_roundtrip_in_both_directions() {
    let mut r = Rng(0x2545_F491_4F6C_DD1D);
    let mut with_if = 0;
    let mut with_loop = 0;
    for case in 0..400 {
        let mut stmts = vec![];
        gen_block(&mut r, &[0, 1, 2, 3], &[0, 1, 2], 3, &mut stmts);
        let src = format!("var d0, d1, d2, d3, c0, c1, c2;\nmain {{ {} }}", stmts.join(";\n"));
        with_if += src.contains("if ") as usize;
        with_loop += src.contains("from ") as usize;
        let p = prog(&src);
        let mut init = State::new(&p);
        for v in 0..4 {
            init.vars[v] = r.next() as i64;
        }
        // forward then backward
        let mut st = init.clone();
        go(&p, &mut st, Direction::Forward).unwrap_or_else(|e| panic!("case {case}: {e}\n{src}"));
        go(&p, &mut st, Direction::Backward).unwrap();
        assert_eq!(st, init, "forward;backward must be identity (case {case})\n{src}");
        // backward then forward (the inverse program is itself a valid reversible program)
        let mut st = init.clone();
        go(&p, &mut st, Direction::Backward).unwrap_or_else(|e| panic!("case {case} backward: {e}\n{src}"));
        go(&p, &mut st, Direction::Forward).unwrap();
        assert_eq!(st, init, "backward;forward must be identity (case {case})\n{src}");
        // the printed inverse program behaves like running backwards
        let inv = prog(&p.inverted().to_source());
        let (mut a, mut b) = (init.clone(), init.clone());
        go(&p, &mut a, Direction::Backward).unwrap();
        go(&inv, &mut b, Direction::Forward).unwrap();
        assert_eq!(a, b, "inverted source disagrees with backward execution (case {case})");
    }
    assert!(with_if > 100 && with_loop > 100, "generator too weak: {with_if} ifs, {with_loop} loops");
}
