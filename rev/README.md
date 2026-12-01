# rev

A **reversible programming language** with its interpreter, written in Rust with zero dependencies.

In `rev` every statement has an exact inverse, and the inverse of a whole program is computed
purely syntactically. So one program does two jobs:

| program | run forwards | run backwards |
|---|---|---|
| `examples/cipher.rev` (16-round Feistel) | encrypts | **decrypts** (there is no decrypt code) |
| `examples/fib.rev` | `n` -> Fibonacci pair | Fibonacci pair -> **`n`** (no search code) |
| `examples/reverse.rev` | reverses an array | reverses it back |

The design follows Janus (Lutz 1986; Yokoyama & Gluck 2007), the classic reversible language from the
research literature.

## Language

    var x, y;                 // integer variables (64-bit, wrapping)
    array a[8];               // integer arrays

    proc name { ... }         // recursive procedures
    main { ... }

    x += e;  x -= e;  x ^= e;     // the only assignments; e must not read what is modified
    x <> y;                       // swap (also array elements)
    skip;
    call p;  uncall p;            // uncall runs the inverse of p

    if test then S1 else S2 fi assertion
        // `assertion` must be true exactly when the then-branch ran

    from entry do S1 loop S2 until exit
        // `entry` is true only on entry; `exit` ends the loop (S1 (S2 S1)* )

Expressions: `+ - * / % & | ^ << >> = != < <= > >= && || ! -`, decimal and `0x` literals, `a[i]`.

## How reversibility is enforced

* **Statically**: `x += x`, `a[a[0]] += 1` or `x <> a[x]` are rejected at parse time, because the
  right-hand side depends on what the statement modifies.
* **At runtime**: an `if` whose exit assertion disagrees with its test, or a loop whose entry
  condition is wrong, stops the program with a *reversibility violation* instead of silently producing
  a program that cannot be undone.
* **Inversion** reverses statement order and swaps `+=`/`-=`, `call`/`uncall`; an `if` exchanges
  its test and assertion; a loop exchanges its entry and exit conditions.

## Usage

    cargo build --release
    rev run FILE [--set VAR=VAL]... [--trace]    # run main forwards
    rev back FILE [--set VAR=VAL]...             # run main BACKWARDS
    rev invert FILE                              # print the inverse program
    rev roundtrip FILE [--set ...]               # forward then backward, verify the start state returns

    $ rev run  examples/cipher.rev --set L=305419896 --set R=2596069104 --set key=3735928559
    $ rev back examples/cipher.rev --set L=<ciphertext L> --set R=<ciphertext R> --set key=3735928559

    $ rev back examples/fib.rev --set x1=89 --set x2=144      # => n = 10

`--trace` prints every executed statement with the full state after it.

## Tests

    cargo test --release

Besides unit-style tests (the cipher is checked against an independent native implementation), a
property test generates 400 random reversible programs (nested `if`s, loops, recursion-free) and checks that
`forward; backward` and `backward; forward` are both the identity, and that the printed inverse program behaves exactly like backward execution.
