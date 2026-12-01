//! rev: a reversible programming language (in the tradition of Janus).
//!
//! Every statement has an exact inverse, and the inverse of a program is obtained
//! purely syntactically. So one program does two jobs: run it forwards to encrypt,
//! run it backwards to decrypt; run `fib` forwards to compute, backwards to find `n`.
pub mod ast;
pub mod interp;
pub mod parse;

pub use ast::Program;
pub use interp::{Direction, Limits, RunError, State};
pub use parse::{parse, ParseError};
