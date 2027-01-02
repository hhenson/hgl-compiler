//! A graph's loop over a range of constant bounds (CTRL-16, EXPR-16): its
//! name is a constant in each pass, in the declaration, or in each instance
//! where a bound names a generic value parameter (GEN-7i, GEN-7j).

use crate::common;

use common::{Checked, as_annotated, body, check, module};
use hgl_analyser::hir::{ExprKind, Stmt, Value, walk_statements};

/// CTRL-16, EXPR-7, EXPR-17, GEN-7i, GEN-7j, GEN-8 (#1277): a tuple's index, a
/// generic argument, a `switch` label, a list's index and the condition of an
/// `if` read the name as a constant, and only a selected branch is checked.
#[test]
fn the_name_of_a_constant_range_is_a_constant_in_each_pass() {
    as_annotated(
        "range_passes.hgl",
        include_str!("fixtures/range_passes.hgl"),
    );
}

/// The integer literals a function's body reads, in order.
fn integers(checked: &Checked, name: &str) -> Vec<i64> {
    let mut found = Vec::new();
    walk_statements(&body(checked, name).statements, &mut |value| {
        if let ExprKind::Literal(Value::Int(value)) = value.kind {
            found.push(value);
        }
    });
    found
}

/// CTRL-15, CTRL-16: each pass composes the branch it selects. A body that
/// reads the name only as an ordinary value stays one loop.
#[test]
fn only_a_body_that_needs_its_passes_is_read_once_for_each() {
    let checked = module(concat!(
        "fn selected(x: i64) -> i64 {\n",
        "    var sum = x\n",
        "    for i in 3..<6 { if i == 4 { sum = sum + i } else { sum = sum + 10 } }\n",
        "    return sum\n",
        "}\n",
        "fn ordinary(x: i64) -> i64 {\n",
        "    var sum = x\n",
        "    for i in 3..<6 { sum = sum + i }\n",
        "    return sum\n",
        "}\n",
        "fn compared(x: i64) -> i64 {\n",
        "    var sum = x\n",
        "    for i in 3..<6 { if x == i { sum = sum + 1 } }\n",
        "    return sum\n",
        "}\n",
        "fn spread<...Ps, ...As, const key: str = \"key\">(\n",
        "    f: const fn(...{Ps}) -> i64, args: ...{As for f without key}) -> i64 {\n",
        "    var sum = 0\n",
        "    for i in 0..<2 {\n",
        "        sum = sum + f(...{for arg in arg_keys(Ps):\n",
        "            if arg == key { \"k\" } else if arg in arg_keys(As) { args[arg] }})\n",
        "    }\n",
        "    return sum\n",
        "}\n",
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(integers(&checked, "selected"), [10, 4, 10]);
    for one_loop in ["ordinary", "compared", "spread"] {
        assert!(
            matches!(
                body(&checked, one_loop).statements.as_slice(),
                [_, Stmt::For { .. }, _]
            ),
            "{one_loop}"
        );
    }
}

/// GEN-4a, CTRL-16: a comparison that a program adds is its own code, which
/// the compiler does not run, so both branches are checked.
#[test]
fn a_comparison_of_the_programs_own_selects_no_branch() {
    let checked = module(concat!(
        "impl const fn lt_(lhs: i64, rhs: i64) -> bool => true\n",
        "fn total(price: f64) -> f64 {\n",
        "    var sum = price\n",
        "    for i in 0..<1 {\n",
        "        if i < 1 { sum = sum + price } else { sum = sum + \"text\" }\n",
        "    }\n",
        "    return sum\n",
        "}\n",
    ));
    let codes: Vec<_> = checked.findings.iter().map(|f| f.code.as_str()).collect();
    assert_eq!(
        codes,
        ["operator/operator.no_candidate"],
        "{}",
        checked.report
    );
}

/// ERR-9: a fault that every pass has is reported once.
#[test]
fn a_fault_of_every_pass_is_reported_once() {
    let checked = module(concat!(
        "fn total(price: f64) -> f64 {\n",
        "    var sum = price\n",
        "    for i in 0..<3 {\n",
        "        if i == 0 { sum = sum + price }\n",
        "        sum = sum + \"text\"\n",
        "    }\n",
        "    return sum\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:6:19 operator/operator.no_candidate OPS-1"],
        "{}",
        checked.report
    );
}

/// Checks `program` with a core whose `+` of two `i64` is HGL code that gives 1.
/// A program's own beside core's would tie with it (GEN-5).
fn with_hgl_addition(program: &str) -> Checked {
    const NATIVE: &str = "native impl const fn add_(lhs: i64, rhs: i64) -> i64\n";
    let mut files: Vec<(&str, String)> = (hgl_analyser::CORE_FILES.iter())
        .map(|&(name, text)| (name, text.replace("\r\n", "\n")))
        .collect();
    let operators = (files.iter_mut())
        .find(|(name, _)| *name == "<core>/native/scalar_operators.hgl")
        .expect("core's scalar operators");
    assert!(operators.1.contains(NATIVE));
    operators.1 = (operators.1).replace(
        NATIVE,
        "impl const fn add_(lhs: i64, rhs: i64) -> i64 => 1\n",
    );
    files.push(("m.hgl", program.to_string()));
    let files: Vec<_> = (files.iter())
        .map(|(name, text)| (*name, text.as_str()))
        .collect();
    check(&files)
}

/// GEN-4a, GEN-8c, EXPR-16, EXPR-7: an operator that is HGL code decides what a
/// bound comes to, and is run: `1 + 1` is one pass here. An index is not judged
/// with the native `+` in its place.
#[test]
fn an_operator_that_is_hgl_code_gives_the_range_its_passes() {
    let program = concat!(
        "module m\n",
        "fn counted(x: f64) -> f64 {\n",
        "    var sum = x\n",
        "    for i in 0..<(1 + 1) { if i == 0 { sum = sum - x } }\n",
        "    return sum\n",
        "}\n",
        "fn indexed(xs: list<f64, 2>) -> f64 {\n",
        "    var last = xs[0]\n",
        "    for i in 0..<2 { last = xs[i + 2] }\n",
        "    return last\n",
        "}\n",
    );
    let checked = with_hgl_addition(program);
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert!(
        matches!(
            body(&checked, "counted").statements.as_slice(),
            [_, Stmt::Expr(_), _]
        ),
        "the one pass is composed, with the branch it selects"
    );
}

/// GEN-4a, CTRL-16, GEN-17: such a bound gives the one pass of its own operator
/// and not none, so what the loop's body applies is checked, in a graph and in value code (#3924).
#[test]
fn a_bound_that_is_hgl_code_leaves_out_no_struct() {
    let program = concat!(
        "module m\n",
        "const SECOND: i64 = 1\n",
        "struct Pick<...Ts> { value: Ts[SECOND] }\n",
        "fn graph(x: i64) -> i64 {\n",
        "    for i in 0..<(0 + 0) { let held: Pick<i64>? = null }\n",
        "    return x\n",
        "}\n",
        "const fn value() -> i64 {\n",
        "    for i in 0..<(0 + 0) { let held: Pick<i64>? = null }\n",
        "    return 0\n",
        "}\n",
    );
    let checked = with_hgl_addition(program);
    let reports = [
        "m.hgl:5:38 type/pack.name GEN-17",
        "m.hgl:9:38 type/pack.name GEN-17",
    ];
    assert_eq!(checked.summary(), reports, "{}", checked.report);
    let native = check(&[("m.hgl", program)]);
    assert!(native.findings.is_empty(), "{}", native.report);
}

/// CTRL-16, EXPR-7 (#4491): the ordinary reading keeps the guard and its
/// index together in one loop.
#[test]
fn a_guarded_index_past_the_limit_uses_an_ordinary_loop() {
    let checked = module(concat!(
        "fn prefix(xs: list<f64, 2>) -> f64 {\n",
        "    var sum = xs[0]\n",
        "    for i in 0..<4097 { if i < 2 { sum = sum + xs[i] } }\n",
        "    return sum\n",
        "}\n",
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert!(matches!(
        body(&checked, "prefix").statements.as_slice(),
        [_, Stmt::For { .. }, _]
    ));
}

/// CTRL-16, EXPR-7, EXPR-17 (#4491): a field guard protects only
/// its own arm, even when the struct is first bound inside the loop.
#[test]
fn a_field_guard_past_the_limit_keeps_the_index_in_its_arm() {
    for domain in ["q", "row"] {
        for tail in ["ys[0]", "xs[i]"] {
            let checked = module(&format!(
                r#"struct Q {{ bid: f64 }}
fn prefix(q: Q, xs: list<f64, 2>) -> f64 {{
    var sum = xs[0]
    for i in 0..<4097 {{
        let row = q
        let ys = [for name in {domain}: if i < 2 && name == "bid" {{ xs[i] }} else {{ xs[0] }}]
        sum = sum + {tail}
    }}
    return sum
}}
"#,
            ));
            let expected = if tail == "xs[i]" {
                vec!["type/list.index"]
            } else {
                Vec::new()
            };
            let codes: Vec<_> = checked.findings.iter().map(|f| f.code.as_str()).collect();
            assert_eq!(codes, expected, "{domain}, {tail}: {}", checked.report);
        }
    }
}

/// CTRL-16, EXPR-7, EXPR-17: i limits j, so the field guard on i
/// also protects xs[j]. The same index after the guard is still checked.
#[test]
fn a_field_guard_protects_an_index_bounded_by_the_guarded_range() {
    for (tail, expected) in [("ys[0]", None), ("xs[j]", Some("type/list.index"))] {
        let checked = module(&format!(
            r#"struct Q {{ bid: f64 }}
fn prefix(q: Q, xs: list<f64, 2>) -> f64 {{
    var sum = xs[0]
    for i in 0..<4097 {{
        let row = q
        for j in 0..<i {{
            let ys = [for name in row: if i <= 2 && name == "bid" {{ xs[j] }} else {{ xs[0] }}]
            sum = sum + {tail}
        }}
    }}
    return sum
}}
"#,
        ));
        let codes: Vec<_> = checked.findings.iter().map(|f| f.code.as_str()).collect();
        assert_eq!(codes, expected.as_slice(), "{tail}: {}", checked.report);
    }
}

/// CTRL-16, EXPR-7, EXPR-17: the guard on i reaches k through
/// j only when j actually bounds k. With 0..<3, k = 2 is reachable.
#[test]
fn a_field_guard_follows_only_bounds_that_determine_the_index() {
    for bound in ["j", "3"] {
        let checked = module(&format!(
            r#"struct Q {{ bid: f64 }}
fn prefix(q: Q, xs: list<f64, 2>) -> f64 {{
    var sum = xs[0]
    for i in 0..<4097 {{
        for j in 0..<i {{
            for k in 0..<{bound} {{
                let ys = [for name in q: if i <= 2 && name == "bid" {{ xs[k] }} else {{ xs[0] }}]
                sum = sum + ys[0]
            }}
        }}
    }}
    return sum
}}
"#,
        ));
        if bound == "j" {
            assert!(checked.findings.is_empty(), "{}", checked.report);
        } else {
            assert!(
                checked
                    .findings
                    .iter()
                    .any(|finding| finding.code == "type/list.index"),
                "{}",
                checked.report
            );
        }
    }
}

/// CTRL-16, EXPR-7: an ordinary reading that rejects reports the limit.
/// A loop needing only index checks still judges the index in every pass.
#[test]
fn a_loop_of_too_many_passes_tells_the_limit() {
    let checked = module(concat!(
        "fn total(price: f64) -> f64 {\n",
        "    var sum = price\n",
        "    for i in 0..<4097 {\n",
        "        if i < 4097 { sum = sum + price } else { sum = sum + \"text\" }\n",
        "    }\n",
        "    return sum\n",
        "}\n",
        // CTRL-16, EXPR-17: the list element cannot select an arm.
        // Requesting separate passes here would lose the index error.
        "fn last(xs: list<f64, 4096>, names: list<str, 1>) -> f64 {\n",
        "    var sum = xs[0]\n",
        "    for i in 0..<4097 {\n",
        "        let ys = [for n in names: if i == 0 && n == \"bid\" { xs[0] } else { xs[1] }]\n",
        "        let local_names = names\n",
        "        let zs = [for n in local_names: if i == 0 && n == \"bid\" { xs[0] } else { xs[1] }]\n",
        "        sum = sum + xs[i]\n",
        "    }\n",
        "    return sum\n",
        "}\n",
    ));
    let mut codes: Vec<_> = checked.findings.iter().map(|f| f.code.as_str()).collect();
    codes.sort_unstable();
    assert_eq!(
        codes,
        [
            "local:type/range.passes",
            "operator/operator.no_candidate",
            "type/list.index"
        ],
        "{}",
        checked.report
    );
}

/// EXPR-9, EXPR-17, TYPE-14: the entries of the passes are held to one type as
/// those of a list written out are.
#[test]
fn the_entries_of_the_passes_are_a_written_lists() {
    let checked = module(concat!(
        "fn kept(pair: tuple<f64, f64>) -> f64 {\n",
        "    let both = [for i in 0..<2: pair[i]]\n",
        "    return both[1]\n",
        "}\n",
        "fn differing(pair: tuple<f64, str>) {\n",
        "    let both = [for i in 0..<2: pair[i]]\n",
        "}\n",
        "fn nothing(pair: tuple<f64, f64>) {\n",
        "    let none = [for i in 0..<0: pair[i]]\n",
        "}\n",
    ));
    let codes: Vec<_> = checked.findings.iter().map(|f| f.code.as_str()).collect();
    assert_eq!(
        codes,
        ["type/type.mismatch", "type/sequence.context_type"],
        "{}",
        checked.report
    );
}

/// GEN-4a, EXPR-17: the size of a loop form's list is that operator's too.
#[test]
fn an_operator_that_is_hgl_code_gives_a_loop_form_its_size() {
    let checked = with_hgl_addition(concat!(
        "module m\n",
        "fn counted(x: f64) -> list<f64, 1> => [for i in 0..<(1 + 1): x]\n",
        "fn folded(x: f64) -> list<f64, 2> => [for i in 0..<(1 + 1): x]\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:3:38 type/type.mismatch EXPR-5"],
        "{}",
        checked.report
    );
}

/// GEN-8c, EXPR-16, EXPR-17, CTRL-16 (#2944): an operator of the program's own
/// on constants is a compile-time constant, whatever its body does. It gives
/// the list its size, and each pass its constant, as a sum of core's does.
#[test]
fn a_bound_of_the_programs_own_operator_counts_the_passes() {
    let own = concat!(
        "struct S { n: i64 }\n",
        "const A: S = S(n: 1)\n",
        "const B: S = S(n: 3)\n",
        "impl const fn add_(lhs: S, rhs: S) -> i64 {\n",
        "    var total = 0\n",
        "    for step in 0..<(lhs.n + rhs.n) { total += 1 }\n",
        "    return total\n",
        "}\n",
    );
    let core = "const A: i64 = 1\nconst B: i64 = 3\n";
    for declared in [own, core] {
        let checked = module(&format!(
            "{declared}{}",
            concat!(
                "fn shifted(offset: i64) -> list<i64, 4> => [for i in 0..<(A + B): offset + i]\n",
                "fn picked(row: tuple<i64, i64, i64, i64>) -> list<i64, 4> =>\n",
                "    [for i in 0..<(A + B): row[i]]\n",
                "fn first(x: i64, row: tuple<i64, str, str, str>) -> i64 {\n",
                "    var sum = x\n",
                "    for i in 0..<(A + B) { if i == 0 { sum = sum + row[i] } }\n",
                "    return sum\n",
                "}\n",
            )
        ));
        assert!(checked.findings.is_empty(), "{}", checked.report);
        assert!(
            !matches!(
                body(&checked, "first").statements.as_slice(),
                [_, Stmt::For { .. }, _]
            ),
            "each pass has its own branch"
        );
        let wrong = module(&format!(
            "{declared}fn shifted(offset: i64) -> list<i64, 3> => [for i in 0..<(A + B): offset + i]\n"
        ));
        let codes: Vec<_> = wrong.findings.iter().map(|f| f.code.as_str()).collect();
        assert_eq!(codes, ["type/type.mismatch"], "{}", wrong.report);
    }
}

/// GEN-8c, UNIT-13, EXPR-17: a call that runs a loop is a constant bound too,
/// written in the bound or held by a constant. One past the bounds of a read has
/// no value here, and gives a list with no size.
#[test]
fn a_bound_that_a_loop_computes_counts_the_passes() {
    let up_to = concat!(
        "const fn up_to(n: i64) -> i64 {\n",
        "    var total = 0\n",
        "    for i in 0..<n { total += i }\n",
        "    return total\n",
        "}\n",
        "const N: i64 = up_to(3)\n",
    );
    let checked = module(&format!(
        "{up_to}{}",
        concat!(
            "fn called(offset: i64) -> list<i64, 3> => [for i in 0..<up_to(3): offset + i]\n",
            "fn named(offset: i64) -> list<i64, 3> => [for i in 0..<N: offset + i]\n",
            "fn counted(offset: i64, const n: i64) -> list<i64> => [for i in 0..<up_to(n): offset + i]\n",
            "fn long(offset: i64) -> list<i64> => [for i in 0..<up_to(100_000): offset + i]\n",
        )
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

/// GEN-8c, EXPR-16, EXPR-17 (#2944): a closed constant bound rooted at `if`,
/// a field read, an index or a block still evaluates its own operator or loop
/// call. When an own operator exceeds the step budget, symbolic and named calls
/// both give an unsized `list<i64>` without `type/list.size`.
#[test]
fn a_compound_constant_bound_counts_the_passes_and_an_exhausted_operator_stays_unsized() {
    let checked = module(concat!(
        "struct S { n: i64 }\n",
        "struct Pair { n: i64 }\n",
        "const A: S = S(n: 1)\n",
        "const B: S = S(n: 3)\n",
        "impl const fn add_(lhs: S, rhs: S) -> i64 => lhs.n + rhs.n\n",
        "const fn make_pair() -> Pair => Pair(n: A + B)\n",
        "fn by_if(offset: i64) -> list<i64, 4> => [for i in 0..<(if true { A + B } else { 0 }): offset + i]\n",
        "fn by_field(offset: i64) -> list<i64, 4> => [for i in 0..<make_pair().n: offset + i]\n",
        "fn by_index(offset: i64) -> list<i64, 4> => [for i in 0..<[A + B][0]: offset + i]\n",
        "fn by_block(offset: i64) -> list<i64, 4> => [for i in 0..<{ A + B }: offset + i]\n",
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);

    let exhausted = module(concat!(
        "struct S { n: i64 }\n",
        "const A: S = S(n: 50_000)\n",
        "const B: S = S(n: 50_000)\n",
        "impl const fn add_(lhs: S, rhs: S) -> i64 {\n",
        "    var total = 0\n",
        "    for step in 0..<(lhs.n + rhs.n) { total += 1 }\n",
        "    return total\n",
        "}\n",
        "fn by_symbol(offset: i64) -> list<i64> => [for i in 0..<(A + B): offset + i]\n",
        "fn by_name(offset: i64) -> list<i64> => [for i in 0..<add_(A, B): offset + i]\n",
    ));
    assert!(exhausted.findings.is_empty(), "{}", exhausted.report);
}

/// CTRL-16, EXPR-7 (#2944): a range sized by an own operator or a loop call
/// keeps its evaluated passes for list-index bounds checking even when the
/// loop body is read once rather than unrolled per pass.
#[test]
fn a_list_index_in_an_evaluated_range_checks_each_pass() {
    let own = module(concat!(
        "struct S { n: i64 }\n",
        "const A: S = S(n: 1)\n",
        "const B: S = S(n: 3)\n",
        "impl const fn add_(lhs: S, rhs: S) -> i64 => lhs.n + rhs.n\n",
        "fn take(xs: list<i64, 2>) -> list<i64, 4> => [for i in 0..<(A + B): xs[i]]\n",
    ));
    let own_codes: Vec<_> = own.findings.iter().map(|f| f.code.as_str()).collect();
    assert_eq!(own_codes, ["type/list.index"], "{}", own.report);

    let looped = module(concat!(
        "const fn up_to(n: i64) -> i64 {\n",
        "    var total = 0\n",
        "    for i in 0..<n { total += i }\n",
        "    return total\n",
        "}\n",
        "fn take(xs: list<i64, 2>) -> list<i64, 3> => [for i in 0..<up_to(3): xs[i]]\n",
    ));
    let loop_codes: Vec<_> = looped.findings.iter().map(|f| f.code.as_str()).collect();
    assert_eq!(loop_codes, ["type/list.index"], "{}", looped.report);
}

/// LEX-12, EXPR-16, CTRL-16 (#2944): a bound that needs the offset the run's
/// provider finds is no compile-time constant. The graph's building counts the
/// passes, and the name is an ordinary value, so both branches are checked.
#[test]
fn a_bound_that_needs_an_offset_is_counted_when_the_graph_is_built() {
    let declared = "const N: i64 = @2026-09-03T09:30[Europe/London].hour\n";
    let checked = module(&format!(
        "{declared}fn shifted(offset: i64) -> list<i64> => [for i in 0..<N: offset + i]\n"
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    let wrong = module(&format!(
        "{declared}{}",
        concat!(
            "fn total(price: f64) -> f64 {\n",
            "    var sum = price\n",
            "    for i in 0..<N { if i < 99 { sum = sum + price } else { sum = sum + \"text\" } }\n",
            "    return sum\n",
            "}\n",
        )
    ));
    let codes: Vec<_> = wrong.findings.iter().map(|f| f.code.as_str()).collect();
    assert_eq!(
        codes,
        ["operator/operator.no_candidate"],
        "{}",
        wrong.report
    );
}

/// CTRL-10, CTRL-16, TYPE-14: the branch that a pass selects says whether an
/// entry is null, also inside a block.
#[test]
fn a_branch_that_no_pass_selects_makes_no_entry_nullable() {
    let checked = module(concat!(
        "fn first(x: f64) -> f64 {\n",
        "    let ys = [for i in 0..<1: { if i == 0 { x } else { null } }]\n",
        "    return ys[0]\n",
        "}\n",
        "fn both(x: f64) -> f64? {\n",
        "    let ys = [for i in 0..<2: { if i == 0 { x } else { null } }]\n",
        "    return ys[0]\n",
        "}\n",
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    for (name, ty) in [("first", "list<f64, 1>"), ("both", "list<f64?, 2>")] {
        let ys = body(&checked, name).locals.iter().find(|l| l.name == "ys");
        assert_eq!(ys.expect("ys").ty.to_string(), ty, "{name}");
    }
}

/// GEN-7c, TYPE-5: each pass applies the struct to its own value, and the type
/// written there stays open for the module.
#[test]
fn each_pass_keeps_its_own_application() {
    let checked = module(concat!(
        "struct Row<const N: i64> { value: f64 }\n",
        "fn rows(x: f64) -> f64 {\n",
        "    var sum = x\n",
        "    for i in 0..<2 { sum = sum + Row<i>(value: x).value }\n",
        "    return sum\n",
        "}\n",
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    let mut applied = Vec::new();
    walk_statements(&body(&checked, "rows").statements, &mut |value| {
        if matches!(value.kind, ExprKind::Construct { .. }) {
            applied.push(value.ty.to_string());
        }
    });
    assert_eq!(applied, ["Row<0>", "Row<1>"]);
    let module = checked.program.module("m").expect("module m");
    let shared = module.written.iter().map(|written| written.ty.to_string());
    assert!(
        shared
            .into_iter()
            .all(|ty| ty != "Row<0>" && ty != "Row<1>"),
        "no pass's type stands for the source"
    );
}

/// CTRL-16, TYPE-10: a struct that a pass applies is held to the sizes it gives,
/// where a construction writes the type and where an annotation alone does.
#[test]
fn a_type_written_in_a_pass_is_held_to_its_sizes() {
    let row = "struct Row<const N: i64> { values: list<f64, N>? }";
    for (written, range, code) in [
        ("var row: Row<i>", "0..<2", None),
        ("var row: Row<i>", "-1..<0", Some("type/list.size")),
        ("let row = Row<i>(values: null)", "0..<2", None),
        (
            "let row = Row<i>(values: null)",
            "-1..<0",
            Some("type/list.size"),
        ),
    ] {
        let graph = format!("fn plain() {{\n    for i in {range} {{ {written} }}\n}}\n");
        let (from, to) = range.split_once("..<").expect("a range");
        let generic = format!(
            "fn sized<const A: i64, const B: i64>() {{\n    for i in A..<B {{ {written} }}\n}}\n\
             fn called() {{ sized<{from}, {to}>() }}\n"
        );
        for body in [graph, generic] {
            let text = format!("module m\n{row}\n{body}");
            let checked = check(&[("m.hgl", &text)]);
            let mut codes: Vec<_> = checked.findings.iter().map(|f| f.code.as_str()).collect();
            codes.dedup();
            assert_eq!(codes, Vec::from_iter(code), "{text}{}", checked.report);
        }
    }
}

/// CTRL-16, EXPR-17: the else arm is invalid if checked.
fn field_pick(end: usize, condition: &str) -> String {
    format!(
        r#"struct Q {{ bid: f64 }}
fn pick(q: Q, x: f64) -> f64 {{
    var y = x
    for i in 0..<{end} {{
        let xs = [for name in q: if {condition} && name == "bid" {{ x }} else {{ x + "bad" }}]
        y = xs[0]
    }}
    return y
}}
"#,
    )
}

/// CTRL-16, EXPR-17: when the pass limit prevents selection by a
/// range and field guard, explain why the dead arm was checked.
#[test]
fn a_rejected_field_arm_reports_the_range_limit() {
    let checked = module(&field_pick(4097, "i < 4097"));
    let mut codes: Vec<_> = checked.findings.iter().map(|f| f.code.as_str()).collect();
    codes.sort_unstable();
    assert_eq!(
        codes,
        ["local:type/range.passes", "operator/operator.no_candidate"],
        "{}",
        checked.report
    );
}

/// CTRL-16, EXPR-17: a temporal input forces both arms to be read
/// even if the range is short enough to unroll.
#[test]
fn a_runtime_field_guard_does_not_report_the_range_limit() {
    for end in [1, 4097] {
        let checked = module(&field_pick(end, "x > 0.0 && i < 4097"));
        let codes: Vec<_> = checked.findings.iter().map(|f| f.code.as_str()).collect();
        assert_eq!(
            codes,
            ["operator/operator.no_candidate"],
            "{end}: {}",
            checked.report
        );
    }
}

/// CTRL-16, EXPR-17: the range index and field name are both constant
/// in the inner pass, so only the selected arm is checked.
#[test]
fn a_guard_can_combine_a_range_index_and_a_field_name() {
    let mut source = field_pick(1, "i == 0");
    source.push_str("test one { assert eval pick(q: [Q(bid: 1.0)], x: [5.0]) == [5.0] }\n");
    let checked = module(&source);
    assert_eq!(checked.summary(), [""; 0], "{}", checked.report);
}

/// CTRL-16, EXPR-17: an ordinary list element cannot select an arm,
/// even when the outer range index is constant.
#[test]
fn a_range_pass_does_not_make_a_list_element_constant() {
    let checked = module(
        r#"fn pick(names: list<str, 1>, x: f64) -> f64 {
    var y = x
    for i in 0..<1 {
        let xs = [for name in names: if i == 0 && name == "bid" { x } else { x + "bad" }]
        y = xs[0]
    }
    return y
}
"#,
    );
    let codes: Vec<_> = checked.findings.iter().map(|f| f.code.as_str()).collect();
    assert_eq!(
        codes,
        ["operator/operator.no_candidate"],
        "{}",
        checked.report
    );
}

/// CTRL-16, TYPE-10, TYPE-18 (#3961): each pass has a type of its own for a
/// written list that the name sizes, and a message prints the size of the pass.
#[test]
fn a_list_the_name_sizes_has_the_size_of_its_pass() {
    let checked = module(concat!(
        "fn rows(a: f64) {\n",
        "    for i in 1..<3 {\n",
        "        let row: list<f64, i> = if i == 1 { [a] } else { [a, a] }\n",
        "        debug_print(\"{}\", row)\n",
        "    }\n",
        "}\n",
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    let rows: Vec<_> = (body(&checked, "rows").locals.iter())
        .filter(|local| local.name == "row")
        .map(|local| local.ty.to_string())
        .collect();
    assert_eq!(rows, ["list<f64, 1>", "list<f64, 2>"]);

    let wrong = module(concat!(
        "fn rows(a: f64) {\n",
        "    for i in 1..<3 { let row: list<f64, i> = [a] }\n",
        "}\n",
    ));
    let message = "this has 1 entry, and a `list<f64, 2>` has 2";
    assert_eq!(wrong.findings.len(), 1, "{}", wrong.report);
    assert!(wrong.report.contains(message), "{}", wrong.report);
}

/// CTRL-16, TYPE-10, TYPE-11, ERR-9 (#3961): a size that reads the name is held
/// to the kinds of a size in its pass, and a wrong one is reported once. A
/// window's size that reads a connection too is accepted, as it is outside a loop.
#[test]
fn a_size_the_name_gives_has_the_kind_of_a_size() {
    let sized = |parameter: &str, ty: &str| {
        module(&format!(
            "fn rows({parameter}) {{\n    for i in 1..<3 {{ var row: {ty} }}\n}}\n"
        ))
    };
    for (parameter, ty, code, message) in [
        (
            "a: f64",
            "list<f64, (i > 0)>",
            "type/list.size",
            "a list's size is a count, and this is a bool",
        ),
        (
            "width: i64",
            "list<f64, (width + i)>",
            "type/list.size",
            "a list's size is a compile-time count, and this is a connection",
        ),
        (
            "a: f64",
            "rolling_window<f64, (i > 0)>",
            "type/rolling_window.size_kind",
            "a window's size is a tick count or a duration, and this is a bool",
        ),
    ] {
        let wrong = sized(parameter, ty);
        let found: Vec<_> = (wrong.findings.iter())
            .map(|finding| (finding.code.as_str(), finding.message.as_str()))
            .collect();
        assert_eq!(found, [(code, message)], "{ty}: {}", wrong.report);
    }
    let live = sized("width: i64", "rolling_window<f64, (width + i)>");
    assert!(live.findings.is_empty(), "{}", live.report);
}

/// CTRL-16, TYPE-10, TYPE-11, TST-12 (#5757): a fault that a pass gives a size
/// is reported at that size, as one of a written constant is, and not at the
/// start of the type. A minimum above its maximum is the minimum's fault.
#[test]
fn a_fault_of_a_pass_stands_at_the_size() {
    for (ty, code, at) in [
        ("list<f64, i - 2>", "type/list.size", "i - 2"),
        ("list<list<f64, i - 2>, 3>", "type/list.size", "i - 2"),
        (
            "rolling_window<f64, i - 1>",
            "type/rolling_window.size_bounds",
            "i - 1",
        ),
        (
            "rolling_window<f64, i - 1, 1>",
            "type/rolling_window.size_bounds",
            "i - 1",
        ),
        (
            "rolling_window<f64, 1, i>",
            "type/rolling_window.size_bounds",
            "i",
        ),
        (
            "rolling_window<f64, i, 2>",
            "type/rolling_window.size_bounds",
            "2",
        ),
    ] {
        let wrong = module(&format!(
            "fn rows(a: f64) {{\n    for i in 1..<3 {{ var row: {ty} }}\n}}\n"
        ));
        let found: Vec<_> = (wrong.findings.iter())
            .map(|finding| (finding.code.as_str(), finding.primary.as_str()))
            .collect();
        assert_eq!(found, [(code, at)], "{ty}: {}", wrong.report);
    }
}

/// Constants whose values the compiler does not work out.
const COMPUTED_SIZES: &str = "const fn length() -> duration {
    var total = 0us
    for i in 0..<100_000 { total = total + 1us }
    return total
}
const fn ticks() -> i64 {
    var total = 0
    for i in 0..<100_000 { total = total + 1 }
    return total
}
const LENGTH: duration = length()
const TICKS: i64 = ticks()
";

/// CTRL-16, TYPE-11, UNIT-13 (#5757): a window's other size has the kind of its
/// type where the compiler does not work its value out, here because the
/// function that computes it has a loop of more steps than a read may take.
#[test]
fn a_computed_size_beside_one_a_pass_gives_has_the_kind_of_its_type() {
    let computed = |body: &str| module(&format!("{COMPUTED_SIZES}{body}"));
    for (ty, minimum) in [
        ("rolling_window<f64, 3us, i>", "i"),
        ("rolling_window<f64, LENGTH, i>", "i"),
        ("rolling_window<f64, i, LENGTH>", "LENGTH"),
    ] {
        let graph = format!("fn rows(a: f64) {{\n    for i in 1..<3 {{ var row: {ty} }}\n}}\n");
        let wrong = computed(&graph);
        assert!(!wrong.findings.is_empty(), "{ty} is accepted");
        for finding in &wrong.findings {
            assert_eq!(
                (finding.code.as_str(), finding.primary.as_str()),
                ("type/rolling_window.size_kind", minimum),
                "{ty}: {}",
                wrong.report
            );
            assert_eq!(finding.related.len(), 1, "{ty}: {}", wrong.report);
        }
    }
    let alike = computed(concat!(
        "fn rows(a: f64) {\n",
        "    for i in 1..<3 { var row: rolling_window<f64, TICKS, i> }\n",
        "}\n",
    ));
    assert!(alike.findings.is_empty(), "{}", alike.report);

    // GEN-7: the instance holds a branch that only it selects.
    let selected = computed(concat!(
        "fn rows<T>(a: T) -> i64 {\n",
        "    if T is i64 {\n",
        "        for i in 1..<3 { var row: rolling_window<f64, LENGTH, i> }\n",
        "    }\n",
        "    return 1\n",
        "}\n",
        "fn of_count(a: i64) -> i64 => rows(a)\n",
    ));
    assert!(!selected.findings.is_empty(), "the instance is accepted");
    for finding in &selected.findings {
        let code = finding.code.as_str();
        assert_eq!(code, "type/rolling_window.size_kind", "{}", selected.report);
    }
}

/// TYPE-10, TST-3 (#5757): a test's own statements are value code, whose loop
/// has no constant passes. A size that reads the name has the code of a list's
/// size there too, as in a value function, and not that of a generic argument.
#[test]
fn a_size_the_name_gives_in_a_test_is_refused_as_a_size() {
    for head in ["test rows", "const fn rows()"] {
        let wrong = module(&format!(
            "{head} {{\n    for i in 1..<3 {{ let row: list<f64, i>? = null }}\n}}\n"
        ));
        let found: Vec<_> = (wrong.findings.iter())
            .map(|finding| (finding.code.as_str(), finding.primary.as_str()))
            .collect();
        assert_eq!(found, [("type/list.size", "i")], "{head}: {}", wrong.report);
    }
}

/// EXPR-16, GEN-8c, CTRL-16, ERR-9: a nested range bound that mixes an
/// enclosing range name with a non-constant call or an unknown name is no
/// constant range, so it emits no cascading `type/list.size` and does not
/// mark the inner loop's binding as a constant pass name.
#[test]
fn a_range_bound_mixing_a_range_name_with_non_constants_is_not_constant() {
    let runtime = module(concat!(
        "native const fn runtime_count() -> i64\n",
        "fn nested(x: i64) -> i64 {\n",
        "    for i in 0..<3 {\n",
        "        let _a = [for j in 0..<(i + runtime_count()): x]\n",
        "        for j in 0..<(i + runtime_count()) {\n",
        "            let _b = [for k in 0..<j: x]\n",
        "        }\n",
        "    }\n",
        "    return x\n",
        "}\n",
    ));
    assert!(runtime.findings.is_empty(), "{}", runtime.report);

    let live = module(concat!(
        "fn live() -> i64 => 1\n",
        "fn nested(x: i64) -> i64 {\n",
        "    for i in 0..<3 {\n",
        "        let _a = [for j in 0..<(i + live()): x]\n",
        "        for j in 0..<(i + live()) {\n",
        "            let _b = [for k in 0..<j: x]\n",
        "        }\n",
        "    }\n",
        "    return x\n",
        "}\n",
    ));
    let live_codes: Vec<_> = live.findings.iter().map(|f| f.code.as_str()).collect();
    assert_eq!(
        live_codes,
        [
            "phase/connection.as_constant",
            "phase/connection.as_constant"
        ],
        "{}",
        live.report
    );

    let unknown = module(concat!(
        "fn nested(x: i64) -> i64 {\n",
        "    for i in 0..<3 {\n",
        "        let _a = [for j in 0..<(i + unknown): x]\n",
        "    }\n",
        "    return x\n",
        "}\n",
    ));
    let codes: Vec<_> = unknown.findings.iter().map(|f| f.code.as_str()).collect();
    assert_eq!(codes, ["name/name.unknown"], "{}", unknown.report);
}
