use rev::{interp, parse, Direction, Limits, State};
use std::process::exit;

const USAGE: &str = "rev: a reversible programming language

usage:
  rev run FILE [--set VAR=VAL]... [--trace]     run main forwards
  rev back FILE [--set VAR=VAL]... [--trace]    run main BACKWARDS (undo / decrypt / invert)
  rev invert FILE                               print the inverse program
  rev roundtrip FILE [--set VAR=VAL]...         run forwards then backwards and verify the start state returns

  --set VAR=5   or   --set ARR=1,2,3";

fn die(msg: impl std::fmt::Display) -> ! {
    eprintln!("error: {msg}");
    exit(1)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(cmd), Some(file)) = (args.first(), args.get(1)) else {
        eprintln!("{USAGE}");
        exit(2)
    };
    let src = std::fs::read_to_string(file).unwrap_or_else(|e| die(format!("{file}: {e}")));
    let prog = parse(&src).unwrap_or_else(|e| die(format!("{file}: {e}")));
    let mut st = State::new(&prog);
    let mut lim = Limits::default();
    let mut it = args[2..].iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--trace" => lim.trace = true,
            "--set" => {
                let kv = it.next().unwrap_or_else(|| die("--set needs VAR=VALUE"));
                let (k, v) = kv.split_once('=').unwrap_or_else(|| die("--set needs VAR=VALUE"));
                st.set(&prog, k, v).unwrap_or_else(|e| die(e));
            }
            other => die(format!("unknown option '{other}'")),
        }
    }
    let go = |st: &mut State, d| interp::run(&prog, st, d, lim).unwrap_or_else(|e| die(e));
    match cmd.as_str() {
        "run" => {
            go(&mut st, Direction::Forward);
            println!("{}", st.describe(&prog));
        }
        "back" => {
            go(&mut st, Direction::Backward);
            println!("{}", st.describe(&prog));
        }
        "invert" => print!("{}", prog.inverted().to_source()),
        "roundtrip" => {
            let start = st.clone();
            go(&mut st, Direction::Forward);
            println!("after forward run:\n{}\n", st.describe(&prog));
            go(&mut st, Direction::Backward);
            if st == start {
                println!("after backward run: initial state restored exactly. OK");
            } else {
                die(format!("state differs after roundtrip:\n{}", st.describe(&prog)));
            }
        }
        _ => {
            eprintln!("{USAGE}");
            exit(2)
        }
    }
}
