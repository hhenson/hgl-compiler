//! Tests of how often calls and the callbacks given to them are read, and the
//! counters that the reads raise.

use std::cell::Cell;

thread_local! {
    pub(crate) static PHASE_PROBES: Cell<usize> = const { Cell::new(0) };
    pub(crate) static PHASE_ROOTS: Cell<usize> = const { Cell::new(0) };
    pub(crate) static ANONYMOUS_READS: Cell<usize> = const { Cell::new(0) };
}

use crate::tests::{check_with_phase_count, check_with_read_counts};

/// FN-4: phase probes can cross a computed spread without probing
/// the same three calls again during the selected call's reading.
#[test]
fn phased_pairs_share_reads_around_a_pack_comprehension() {
    let (diagnostics, roots, probes) = check_with_phase_count(
        "fn compose<...Inputs>(cb: fn(...{Inputs}) -> i64, value: i64) -> i64 {
                return value + scale(scale(scale(cb(...{for key in arg_keys(Inputs): 7}))))
            }\n",
    );
    assert!(diagnostics.as_slice().is_empty(), "{diagnostics:?}");
    // The computed spread is read in two analysis passes. Each
    // has its own memo, with one probe per written pair call.
    assert_eq!((roots, probes), (2, 6));
}

/// FN-4: the same inner pair does not need another phase read when
/// it does not read the parameter whose category changed.
#[test]
fn phased_pairs_share_reads_across_an_unused_formal_category_change() {
    let (diagnostics, roots, probes) = check_with_phase_count(
        "const fn quote(price: const fn(i64) -> i64, quantity: i64) -> i64 => price(quantity)
             fn quote(price: fn(i64) -> i64, quantity: i64) -> i64 => price(quantity)
             const fn surcharge(cost: const fn(i64) -> i64, units: i64) -> i64 => cost(units) * 2
             fn surcharge(cost: fn(i64) -> i64, units: i64) -> i64 => cost(units) * 3
             fn receipt(rate: i64) -> i64 =>
                 quote(fn(quantity) => quantity + surcharge(fn(fee) => fee + rate, 2), 2)",
    );
    assert!(diagnostics.as_slice().is_empty(), "{diagnostics:?}");
    assert_eq!((roots, probes), (1, 2));
}

/// FN-4: an inner pair that reads the enclosing formal must see its
/// actual category in the committed read.
#[test]
fn phased_pairs_read_a_changed_formal_when_it_is_used() {
    let (diagnostics, roots, probes) = check_with_phase_count(
        "const fn quote(price: const fn(i64) -> i64, quantity: i64) -> i64 => price(quantity)
             fn quote(price: fn(i64) -> i64, quantity: i64) -> i64 => price(quantity)
             const fn surcharge(cost: const fn(i64) -> i64, units: i64) -> i64 => cost(units) * 2
             fn surcharge(cost: fn(i64) -> i64, units: i64) -> i64 => cost(units) * 3
             fn receipt(rate: i64) -> i64 =>
                 quote(fn(quantity) => rate + surcharge(fn(fee) => fee + quantity, 2), 2)",
    );
    assert!(diagnostics.as_slice().is_empty(), "{diagnostics:?}");
    assert_eq!((roots, probes), (1, 3));
}

/// FN-4 and TST-5: an eval inside a pair's argument retains its
/// ordinary type diagnostic when the same phase probe is reused.
#[test]
fn phased_pairs_share_reads_around_an_eval_operand() {
    let (diagnostics, roots, probes) = check_with_phase_count(
        "fn probe(value: i64) -> i64 => value
            fn configured(const bias: i64, value: i64) -> i64 => bias + value
            test nested {
                eval configured(bias: scale(scale(scale(eval probe(value: [1])))), value: [1])
            }\n",
    );
    assert_eq!(diagnostics.as_slice().len(), 1, "{diagnostics:?}");
    assert_eq!(
        diagnostics.as_slice()[0].code,
        hgl_diagnostics::Code::Catalogued(crate::codes::TYPE_MISMATCH),
    );
    assert_eq!((roots, probes), (1, 3));
}

/// FN-4: deeply nested anonymous callbacks given to pairs are probed
/// and read a bounded number of times per level at depths 16 and 32,
/// including temporal calls, connection captures, pure callbacks,
/// mixed forms, and scalar-wrapped temporal callbacks.
#[test]
fn nested_pair_callbacks_keep_bounded_reads_at_depth_16_and_32() {
    let pair_header = concat!(
        "const fn ap(f: const fn(i64) -> i64, x: i64) -> i64 => f(x) * 2\n",
        "fn ap(f: fn(i64) -> i64, x: i64) -> i64 => f(x) * 3\n",
        "fn later(n: i64) -> i64 { when { return n + 10 } }\n",
    );
    for depth in [16usize, 32] {
        let later = (0..depth).fold("1".to_string(), |acc, i| {
            format!("ap(fn(n{i}) => later(n{i}) + {acc}, 1)")
        });
        let capture = (0..depth).fold("1".to_string(), |acc, i| {
            format!("ap(fn(n{i}) => n{i} + tick + {acc}, 1)")
        });
        let pure = (0..depth).fold("1".to_string(), |acc, i| {
            format!("ap(fn(n{i}) => n{i} + {acc}, 1)")
        });
        let mixed = (0..depth).fold("1".to_string(), |acc, i| match i % 3 {
            0 => format!("ap(fn(n{i}) => later(n{i}) + {acc}, 1)"),
            1 => format!("ap(fn(n{i}) => n{i} + tick + {acc}, 1)"),
            _ => format!("ap(fn(n{i}) => n{i} + {acc}, 1)"),
        });
        for (name, expr) in [
            ("later", later),
            ("capture", capture),
            ("pure", pure),
            ("mixed", mixed),
        ] {
            let body = format!("{pair_header}fn g(tick: i64) -> i64 => tick + {expr}\n");
            let (diagnostics, roots, probes, reads) = check_with_read_counts(&body);
            assert!(
                diagnostics.as_slice().is_empty(),
                "{name} d={depth}: {diagnostics:?}"
            );
            assert_eq!(roots, 1, "{name} d={depth}");
            assert_eq!(probes, depth, "{name} d={depth}: probes={probes}");
            assert_eq!(reads, 2 * depth, "{name} d={depth}: reads={reads}");
        }

        let wrapped = (1..depth).fold("ap(fn(n0) => later(n0), 1)".to_string(), |acc, i| {
            format!("ap(fn(n{i}) => n{i} + 1, {acc})")
        });
        let body = format!("{pair_header}fn g(tick: i64) -> i64 => tick + {wrapped}\n");
        let (diagnostics, roots, probes, reads) = check_with_read_counts(&body);
        assert!(
            diagnostics.as_slice().is_empty(),
            "wrapped d={depth}: {diagnostics:?}"
        );
        assert_eq!(roots, 1, "wrapped d={depth}");
        assert_eq!(probes, depth, "wrapped d={depth}: probes={probes}");
        assert_eq!(reads, 2 * depth, "wrapped d={depth}: reads={reads}");
    }
}

/// FN-4 and FN-14: nested pair callbacks across distinct lexical
/// environments (chained outer formals, all outer formals captured at
/// the leaf, top-down capture cascades, unread `let`/`var` bindings
/// from formals, runtime `if`/`switch` branches, and nullable guards)
/// keep bounded probe and body-read counts at depths 16 and 32.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow test")]
#[test]
fn nested_pair_callbacks_across_lexical_environments_keep_bounded_reads() {
    let pair_header = concat!(
        "const fn ap(f: const fn(i64) -> i64, x: i64) -> i64 => f(x) * 2\n",
        "fn ap(f: fn(i64) -> i64, x: i64) -> i64 => f(x) * 3\n",
        "fn later(n: i64) -> i64 { when { return n + 10 } }\n",
    );
    let null_header = concat!(
        "const fn ap(f: const fn(i64?) -> i64, x: i64?) -> i64 => f(x) * 2\n",
        "fn ap(f: fn(i64?) -> i64, x: i64?) -> i64 => f(x) * 3\n",
        "fn later(n: i64) -> i64 { when { return n + 10 } }\n",
    );
    for depth in [16usize, 32] {
        let formal_chain =
            (1..depth).fold("ap(fn(n0) => later(n0) + n1, 1)".to_string(), |acc, i| {
                if i == depth - 1 {
                    format!("ap(fn(n{i}) => {acc}, 1)")
                } else {
                    format!("ap(fn(n{i}) => n{} + {acc}, 1)", i + 1)
                }
            });
        let sum_all = (0..depth)
            .map(|i| format!("n{i}"))
            .collect::<Vec<_>>()
            .join(" + ");
        let all_at_leaf = (1..depth).fold(
            format!("ap(fn(n0) => {sum_all} + later(n0), 1)"),
            |acc, i| format!("ap(fn(n{i}) => {acc}, 1)"),
        );
        let top_down_inner = (1..depth - 1)
            .fold(format!("ap(fn(n0) => {sum_all}, 1)"), |acc, i| {
                format!("ap(fn(n{i}) => {acc}, 1)")
            });
        let top_down = format!("ap(fn(n{}) => {top_down_inner} + tick, 1)", depth - 1);
        let let_unused = (0..depth).fold("1".to_string(), |acc, i| {
            format!("ap(fn(n{i}) => {{ let v{i} = n{i} + 1\n later(v{i}) + {acc} }}, 1)")
        });
        let var_unused = (0..depth).fold("1".to_string(), |acc, i| {
            format!("ap(fn(n{i}) => {{ var v{i} = n{i} + 1\n later(v{i}) + {acc} }}, 1)")
        });
        let if_branch = (0..depth).fold("1".to_string(), |acc, i| {
            format!("ap(fn(n{i}) => if n{i} > 0 {{ later(n{i}) + {acc} }} else {{ 0 }}, 1)")
        });
        let switch_branch = (0..depth).fold("1".to_string(), |acc, i| {
            format!(
                "ap(fn(n{i}) => {{ switch n{i} {{\n case 0: return 0\n default: return later(n{i}) + {acc}\n }} }}, 1)"
            )
        });
        let nullable_guard = (0..depth).fold("1".to_string(), |acc, i| {
            format!("ap(fn(n{i}) => if n{i} != null {{ later(n{i}) + {acc} }} else {{ 0 }}, 1)")
        });

        for (name, header, expr, max_probes, max_reads) in [
            ("formal_chain", pair_header, formal_chain, depth, 2 * depth),
            ("all_at_leaf", pair_header, all_at_leaf, depth, 2 * depth),
            ("top_down", pair_header, top_down, 2 * depth, 3 * depth),
            ("let_unused", pair_header, let_unused, depth, 2 * depth),
            ("var_unused", pair_header, var_unused, depth, 2 * depth),
            ("if_branch", pair_header, if_branch, depth, 2 * depth),
            (
                "switch_branch",
                pair_header,
                switch_branch,
                depth,
                2 * depth,
            ),
            (
                "nullable_guard",
                null_header,
                nullable_guard,
                depth,
                2 * depth,
            ),
        ] {
            let body = format!("{header}fn g(tick: i64) -> i64 => tick + {expr}\n");
            let (diagnostics, roots, probes, reads) = check_with_read_counts(&body);
            assert!(
                diagnostics.as_slice().is_empty(),
                "{name} d={depth}: {diagnostics:?}"
            );
            assert_eq!(roots, 1, "{name} d={depth}");
            assert!(
                probes <= max_probes,
                "{name} d={depth}: probes={probes} > {max_probes}"
            );
            assert!(
                reads <= max_reads,
                "{name} d={depth}: reads={reads} > {max_reads}"
            );
        }
    }
}

/// A pair whose callback takes its parameter type from the call.
const PAIR_T: &str = concat!(
    "const fn ap<T>(f: const fn(T) -> T, x: T) -> T => f(x)\n",
    "fn ap<T>(f: fn(T) -> T, x: T) -> T => f(x)\n",
    "fn later(n: i64) -> i64 { when { return n + 10 } }\n",
);

/// Calls of `ap` nested `depth` deep, each in the pure callback of the
/// one around it.
fn pure_callbacks(depth: usize) -> String {
    let mut nested = "1".to_string();
    for i in 0..depth {
        nested = format!("ap(fn(n{i}) => n{i} + {nested}, 1)");
    }
    nested
}

/// FN-4 and FN-17: a small form of the nightly test below, for the
/// ordinary set. A read of each callback again for every level around it
/// passes this limit at depth 8 already (#4508).
#[test]
fn nested_generic_callbacks_keep_bounded_reads_at_depth_8() {
    let depth = 8;
    let expr = pure_callbacks(depth);
    let body = format!("{PAIR_T}fn g(tick: i64) -> i64 => tick + {expr}\n");
    let (diagnostics, _, probes, reads) = check_with_read_counts(&body);
    assert!(diagnostics.as_slice().is_empty(), "{diagnostics:?}");
    assert!(probes <= depth, "probes={probes} > {depth}");
    assert!(reads <= 3 * depth, "reads={reads} > {}", 3 * depth);
}

/// FN-4, GEN-5h: while the role of `ap` is probed, `Pair(first: n, second: 1)`
/// is still read as the `Pair<T, f64>` of a temporal candidate: the `T` is
/// the same in both, and the literal alone is widened. So the callback is
/// known to be temporal.
#[test]
fn a_probed_callback_widens_a_literal_beside_an_undecided_type() {
    let body = concat!(
        "struct Pair<A, B> {\n    first: A\n    second: B\n}\n",
        "operator op<U, B>(a: U, b: B) -> U\n",
        "impl fn op<U>(a: U, b: Pair<U, f64>) -> U => a\n",
        "const fn ap<T>(f: const fn(T) -> T, x: T) -> T => f(x)\n",
        "fn ap<T>(f: fn(T) -> T, x: T) -> T => f(x)\n",
        "fn g(tick: i64) -> i64 =>\n",
        "    tick + ap(fn(n) => op(n, Pair(first: n, second: 1)), 1)\n",
    );
    let (diagnostics, ..) = check_with_read_counts(body);
    assert!(!diagnostics.has_errors(), "{diagnostics:?}");
}

/// GEN-5, FN-17: `pick(n, "a")` is an `i64` alone and the type of `n` where
/// a `Box` of that is expected. So the callback selects the temporal
/// candidate of `op`, and `choose` its temporal definition, whether the type
/// of `n` is written or inferred (#4579). The result tells which was taken.
#[test]
fn a_probed_callback_selects_as_one_with_its_type_written() {
    let header = concat!(
        "struct Box<A> {\n    value: A\n}\n",
        "operator pick<X, P, R>(x: X, tag: P) -> R\n",
        "impl const fn pick<X>(x: X, tag: str) -> i64 => 0\n",
        "impl const fn pick<X>(x: X, tag: str?) -> X => x\n",
        "operator op<U, B>(a: U, b: B) -> i64\n",
        "impl const fn op<U>(a: U, b: any) -> i64 => 1\n",
        "impl fn op<U>(a: U, b: Box<U>) -> i64 => 2\n",
        "const fn choose<T>(f: const fn(T) -> i64, x: T) -> i64 => f(x)\n",
        "fn choose<T>(f: fn(T) -> i64, x: T) -> str => \"temporal\"\n",
    );
    // With an `f64`, no integer literal is widened (GEN-5h.1).
    for (input, given) in [
        ("n: f64", "2.5"),
        ("n", "2.5"),
        ("n: str", "\"s\""),
        ("n", "\"s\""),
    ] {
        let call = format!("choose(fn({input}) => op(n, Box(value: pick(n, \"a\"))), {given})");
        let body = format!(
            "{header}fn g(tick: i64) -> str {{\n    let role: str = {call}\n    return role\n}}\n"
        );
        let (diagnostics, ..) = check_with_read_counts(&body);
        assert!(
            !diagnostics.has_errors(),
            "{input}, {given}: {diagnostics:?}"
        );
    }
}

/// GEN-5h, GEN-5l: `Box(value: pick(n, 0, "a"))` is a `Box<i64>` alone, and
/// a `Box<f64>` where that is expected, with the `0` an `i64` in both. So
/// R3 counts no literal, and no place widens it at R5: an `any` does, and
/// what the other arguments prefer stands. Where they prefer neither the
/// call is ambiguous, as no other rule orders candidates (GEN-5). So it is
/// in a dictionary. A literal beside the call still counts (#4579).
#[test]
fn an_operator_call_in_a_constructor_is_no_widened_literal() {
    let header = concat!(
        "struct Box<A> {\n    value: A\n}\n",
        "struct Pair<A, B> {\n    first: A\n    second: B\n}\n",
        "operator pick<X, P, R>(x: X, step: i64, tag: P) -> R\n",
        "impl const fn pick<X>(x: X, step: i64, tag: str) -> i64 => step\n",
        "impl const fn pick<X>(x: X, step: i64, tag: str?) -> X => x\n",
        "operator side<B, C, D, R>(b: B, c: C, d: D) -> R\n",
    );
    let boxed = "Box(value: pick(n, 0, \"a\"))";
    let paired = "Pair(first: pick(n, 0, \"a\"), second: 1)";
    // Braces name a dictionary; brackets are a list below an `any` (GEN-5g).
    let keyed = "Box(value: {\"k\": pick(n, 0, \"a\")})";
    let literal = "Box(value: {\"k\": 1})";
    // Each argument, the types of the candidate that is selected and of the
    // other, and whether one is: neither is where the call is ambiguous.
    for (argument, [b, c, d], [other_b, other_c, other_d], told) in [
        (
            boxed,
            ["Box<f64>", "f64", "f64"],
            ["any", "f64", "f64"],
            true,
        ),
        (
            boxed,
            ["Box<f64>", "f64", "f64"],
            ["Box<i64>", "any", "f64"],
            true,
        ),
        (
            boxed,
            ["Box<i64>", "f64", "f64"],
            ["Box<f64>", "f64", "f64"],
            false,
        ),
        (
            boxed,
            ["Box<i64>", "any", "f64"],
            ["Box<f64>", "f64", "any"],
            false,
        ),
        (
            paired,
            ["Pair<f64, i64>", "f64", "f64"],
            ["any", "f64", "f64"],
            true,
        ),
        (
            paired,
            ["any", "f64", "f64"],
            ["Pair<f64, f64>", "f64", "f64"],
            true,
        ),
        (
            keyed,
            ["Box<dict<str, f64>>", "f64", "f64"],
            ["any", "f64", "f64"],
            true,
        ),
        (
            literal,
            ["any", "f64", "f64"],
            ["Box<dict<str, f64>>", "f64", "f64"],
            true,
        ),
    ] {
        let taken = format!("impl const fn side(b: {b}, c: {c}, d: {d}) -> str => \"taken\"\n");
        let other = format!(
            "impl const fn side(b: {other_b}, c: {other_c}, d: {other_d}) -> bool => false\n"
        );
        for candidates in [format!("{taken}{other}"), format!("{other}{taken}")] {
            let body = format!(
                "{header}{candidates}const fn g(n: f64) -> str {{\n    \
                     let held = side({argument}, n, n)\n    return held\n}}\n"
            );
            let (diagnostics, ..) = check_with_read_counts(&body);
            let ambiguous = diagnostics.as_slice().iter().any(|found| {
                found.code == hgl_diagnostics::Code::Catalogued(crate::codes::OPERATOR_AMBIGUOUS)
            });
            assert!(
                diagnostics.has_errors() != told && ambiguous != told,
                "{argument}, {candidates}: {diagnostics:?}"
            );
        }
    }
}

/// FN-4 and FN-17: generic pair and non-pair callbacks with inferred
/// parameter or result types keep bounded reads at depths 16 and 32.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow test")]
#[test]
fn nested_generic_callbacks_keep_bounded_reads() {
    let pair_r = concat!(
        "const fn ap<R>(f: const fn(i64) -> R, x: i64) -> R => f(x)\n",
        "fn ap<R>(f: fn(i64) -> R, x: i64) -> R => f(x)\n",
        "fn later(n: i64) -> i64 { when { return n + 10 } }\n",
    );
    let pair_tr = concat!(
        "const fn ap<T,R>(f: const fn(T) -> R, x: T) -> R => f(x)\n",
        "fn ap<T,R>(f: fn(T) -> R, x: T) -> R => f(x)\n",
        "fn later(n: i64) -> i64 { when { return n + 10 } }\n",
    );
    let nonpair_r = concat!(
        "fn ap<R>(f: fn(i64) -> R, x: i64) -> R => f(x)\n",
        "fn later(n: i64) -> i64 { when { return n + 10 } }\n",
    );
    for depth in [16usize, 32] {
        let later = (0..depth).fold("1".to_string(), |acc, i| {
            format!("ap(fn(n{i}) => later(n{i}) + {acc}, 1)")
        });
        let pure = pure_callbacks(depth);
        let blocked = (0..depth).fold("1".to_string(), |inner, i| {
            format!("ap(fn(n{i}) => later(n{i}) + {inner}, {{ 1 }})")
        });
        let blocked_first = (0..depth).fold("1".to_string(), |inner, i| {
            format!("ap(x: {{ 1 }}, f: fn(n{i}) => n{i} + {inner})")
        });
        for (name, header, expr, max_probes, max_reads) in [
            ("pair_r", pair_r, &later, depth, 2 * depth),
            ("pair_t", PAIR_T, &later, depth, 2 * depth),
            ("pure_pair_r", pair_r, &pure, depth, 3 * depth),
            ("pure_pair_t", PAIR_T, &pure, depth, 3 * depth),
            ("nonpair_r", nonpair_r, &later, 0, depth),
            ("later_block", pair_tr, &blocked, depth, 2 * depth),
            ("earlier_block", pair_tr, &blocked_first, depth, 3 * depth),
        ] {
            let body = format!("{header}fn g(tick: i64) -> i64 => tick + {expr}\n");
            let (diagnostics, _, probes, reads) = check_with_read_counts(&body);
            assert!(
                diagnostics.as_slice().is_empty(),
                "{name} d={depth}: {diagnostics:?}"
            );
            assert!(
                probes <= max_probes,
                "{name} d={depth}: probes={probes} > {max_probes}"
            );
            assert!(
                reads <= max_reads,
                "{name} d={depth}: reads={reads} > {max_reads}"
            );
        }
    }
}

/// FN-17, EXPR-5 (#821, #1039): an anonymous function given to an
/// operator is read under the call's template and again where the
/// call is committed. Its reading is kept by node, template and the
/// state it is read in, so each body nested that way is read once,
/// however deep: the work is linear in the nesting, not doubled at
/// each level. The same holds through a plain generic function. A
/// callback with no result is read at most twice for each level: to
/// learn that it has none, and then as a function with none.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow test")]
#[test]
fn nested_operator_callbacks_read_each_body_once() {
    let operator = concat!(
        "operator visit<R>(f: fn(i64) -> R, a: i64) -> R\n",
        "impl fn visit<R>(f: fn(i64) -> R, a: i64) -> R => f(a)\n",
    );
    let function = "fn visit<R>(f: fn(i64) -> R, a: i64) -> R => f(a)\n";
    let nested = |depth: usize, leaf: &str| {
        (1..=depth).rev().fold(leaf.to_string(), |inner, level| {
            let input = if level == 1 {
                "count".to_string()
            } else {
                format!("x{}", level - 1)
            };
            format!("visit(fn(x{level}) => {inner}, {input})")
        })
    };
    for depth in [1usize, 8, 19, 32] {
        for (name, header) in [("operator", operator), ("function", function)] {
            let valued = nested(depth, &format!("x{depth} + 1"));
            let body = format!("{header}fn d(count: i64) -> i64 => {valued}\n");
            let (diagnostics, _, _, reads) = check_with_read_counts(&body);
            assert!(
                diagnostics.as_slice().is_empty(),
                "{name} d={depth}: {diagnostics:?}"
            );
            assert_eq!(reads, depth, "{name} d={depth}");

            let resultless = nested(depth, &format!("record(x{depth})"));
            let body = format!(
                "{header}fn record(value: i64) {{}}\nfn d(count: i64) {{ {resultless} }}\n"
            );
            let (diagnostics, _, _, reads) = check_with_read_counts(&body);
            assert!(
                diagnostics.as_slice().is_empty(),
                "{name} none d={depth}: {diagnostics:?}"
            );
            assert!(reads <= 2 * depth, "{name} none d={depth}: reads={reads}");
        }
    }
}

/// GEN-34, EXPR-5 (#1466): the cost of leaving a `map` callback's input
/// types out, in readings of anonymous bodies. A candidate whose `requires`
/// the inferred types do not meet reads no body, so nested callbacks cost no
/// more than the same ones with their types written. At depths 1, 2, 4 and 8
/// that was 4, 11, 31 and 95 readings against 15, 36, 84 and 204. Both grow
/// with the square of the depth: twice the depth is at most four times the
/// readings, where a body read twice at each level would be 16 times. The
/// written counts are of #1466 as it was made, and hold the written form to
/// them. They are not those of the compiler before it, which did not accept
/// the inferred form. #821's nesting curve is a separate measurement.
#[test]
fn inferred_map_callbacks_read_no_more_than_the_written_ones() {
    let reads = |depth: usize, annotation: &str| {
        let nested = (2..=depth).rev().fold("1".to_string(), |inner, level| {
            format!("map(fn(x{level}{annotation}) => x{level} + {inner}, values)[0]")
        });
        let (diagnostics, _, _, reads) = check_with_read_counts(&format!(
            "fn d(values: list<i64, 2>) -> list<i64, 2> => \
             map(fn(x1{annotation}) => x1 + {nested}, values)\n"
        ));
        assert!(
            diagnostics.as_slice().is_empty(),
            "d={depth}{annotation}: {diagnostics:?}"
        );
        reads
    };
    let counts = [1usize, 2, 4, 8].map(|depth| (depth, reads(depth, ": i64"), reads(depth, "")));
    assert!(
        counts
            .iter()
            .all(|(_, written, inferred)| inferred <= written),
        "(depth, written, inferred): {counts:?}"
    );
    assert!(
        counts
            .iter()
            .zip([15, 36, 84, 204])
            .all(|((_, written, _), recorded)| *written <= recorded),
        "(depth, written, inferred): {counts:?}"
    );
    let [.., (_, _, half), (_, _, full)] = counts;
    assert!(full <= 4 * half, "(depth, written, inferred): {counts:?}");
}

/// FN-4: a non-callback block operand that discards a temporal pair call
/// and yields an ordinary tail value still selects the outer value overload.
#[test]
fn pair_operand_block_discarding_temporal_pair_stays_value() {
    let (diagnostics, _, _, _) = check_with_read_counts(concat!(
        "fn later(n: i64) -> i64 { when { return n + 10 } }\n",
        "const fn tag(x: i64) -> i64 => x + 10\n",
        "fn tag(x: i64) -> str => \"temporal\"\n",
        "const fn ap(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)\n",
        "fn ap(f: fn(i64) -> i64, x: i64) -> i64 => f(x)\n",
        "fn g(tick: i64) -> i64 {\n",
        "    let value: i64 = tag({ let unused = ap(fn(n) => later(n), 1)\n 5 })\n",
        "    return tick + value\n",
        "}\n",
    ));
    assert!(diagnostics.as_slice().is_empty(), "{diagnostics:?}");
}

/// FN-4 and FN-17: probing an outer pair callback that enters a value
/// callback calling an inner pair with a captured connection preserves the
/// connection capture so the outer pair selects its temporal overload.
#[test]
fn value_callback_pair_preserves_captured_connection() {
    let (diagnostics, _, _, _) = check_with_read_counts(concat!(
        "const fn doubled(x: i64) -> i64 => x * 2\n",
        "fn doubled(x: i64) -> i64 => x * 3\n",
        "const fn gdoubled<T>(x: T) -> T => x\n",
        "fn gdoubled<T>(x: T) -> T => x\n",
        "const fn pair_const_cb(f: const fn(i64) -> i64, x: i64) -> i64 => f(x) * 2\n",
        "fn pair_const_cb(f: const fn(i64) -> i64, x: i64) -> i64 => f(x) * 3\n",
        "const fn apply_value(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)\n",
        "const fn choose(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)\n",
        "fn choose(f: fn(i64) -> i64, x: i64) -> str => \"temporal\"\n",
        "fn g(tick: i64) -> str {\n",
        "    let a: str = choose(fn(n) => apply_value(fn(k) => doubled(tick), n), 1)\n",
        "    let b: str = choose(fn(n) => apply_value(fn(k) => gdoubled(tick), n), 1)\n",
        "    let c: str = choose(fn(n) => pair_const_cb(fn(k) => tick, n), 1)\n",
        "    return a\n",
        "}\n",
    ));
    assert!(diagnostics.as_slice().is_empty(), "{diagnostics:?}");
}

/// FN-4: a lexical local whose type changes between an outer callback's
/// probe and committed read still invalidates the inner pair's memo.
#[test]
fn phased_pairs_invalidate_when_lexical_local_type_changes() {
    let (diagnostics, roots, probes) = check_with_phase_count(
        "const fn pick(value: i64) -> i64 => value
             fn pick(value: i64) -> str => \"s\"
             const fn quote(price: const fn(i64) -> i64, quantity: i64) -> i64 => price(quantity)
             fn quote(price: fn(i64) -> i64, quantity: i64) -> i64 => price(quantity)
             const fn accept(x: i64) -> i64 => x
             fn accept(x: str) -> i64 => 1
             fn receipt(rate: i64) -> i64 =>
                 quote(fn(quantity) => { let v = pick(quantity)\n rate + accept(v) }, 2)",
    );
    assert!(diagnostics.as_slice().is_empty(), "{diagnostics:?}");
    // `pick(quantity)` and `accept(v)` each re-probe once when `quantity`
    // flips from `Value` (probe) to `Connection` (commit, changing `v: i64 -> str`).
    assert_eq!((roots, probes), (1, 5));
}
