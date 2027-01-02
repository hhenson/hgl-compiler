//! The law of a body's own function parameter, in the body's instances
//! (GEN-18b, GEN-7b).

use super::{
    Argument, Body, Callee, Checked, ConstantValue, Expr, ExprKind, body, called, common,
    instance_called_by, module, walk_statements,
};

/// GEN-18b: a law the body does not state of its own function parameter
/// neither holds nor fails there, so a candidate that asks it, or its
/// absence, is not admitted, in the body and in each instance whatever
/// function it is given (#2365, #2274). A stated law admits it, and so
/// does a condition that another term settles.
#[test]
fn an_instance_selects_by_the_laws_its_body_states() {
    let checked = module(concat!(
        "operator red<T>(f: const fn(T, T) -> T, a: T) -> str\n",
        "impl const fn red<T>(f: const fn(T, T) -> T, a: T) -> str => \"any\"\n",
        "impl const fn red(f: const fn(i64, i64) -> i64, a: i64) -> str requires associative(f) => \"law\"\n",
        "operator tie<A, B>(f: const fn(i64, i64) -> i64, a: A, b: B) -> i64\n",
        "impl const fn tie<A, B>(f: const fn(i64, i64) -> i64, a: A, b: B) -> i64 => 1\n",
        "impl const fn tie<B>(f: const fn(i64, i64) -> i64, a: i64, b: B) -> i64 requires !associative(f) => 2\n",
        "impl const fn tie<A>(f: const fn(i64, i64) -> i64, a: A, b: i64) -> i64 => 3\n",
        "operator turn<U>(f: const fn(i64, i64) -> i64, a: U) -> i64\n",
        "impl const fn turn<U>(f: const fn(i64, i64) -> i64, a: U) -> i64 => 1\n",
        "impl const fn turn<U>(f: const fn(i64, i64) -> i64, a: list<U>) -> i64 requires associative(f) || !commutative(f) || U == i64 => 2\n",
        "operator each_of<...Ts>(f: const fn(i64, i64) -> i64, xs: ...Ts) -> i64\n",
        "impl const fn each_of<...Ts>(f: const fn(i64, i64) -> i64, xs: ...Ts) -> i64 => 1\n",
        "impl const fn each_of<...Us>(f: const fn(i64, i64) -> i64, xs: ...Us) -> i64 requires associative(f) && each U in types(Us) { U == i64 } => 2\n",
        "const fn sub(a: i64, b: i64) -> i64 => a - b\n",
        "const fn turned<U>(f: const fn(i64, i64) -> i64, a: list<U>) -> i64 => turn(f, a)\n",
        "const fn quantified<T>(f: const fn(i64, i64) -> i64, a: T) -> i64 => each_of(f, a, 2)\n",
        "const fn from_turned() -> i64 => turned(add_, [1])\n",
        "const fn from_other() -> i64 => turned(add_, [\"a\"])\n",
        "const fn from_quantified() -> i64 => quantified(add_, 1)\n",
        "const fn generic<T>(f: const fn(T, T) -> T, a: T) -> str => red(f, a)\n",
        "const fn stated<T>(f: const fn(T, T) -> T, a: T) -> str requires associative(f) => red(f, a)\n",
        "const fn plain(f: const fn(i64, i64) -> i64, a: i64) -> str => red(f, a)\n",
        "const fn tied<A, B>(f: const fn(i64, i64) -> i64, a: A, b: B) -> i64 => tie(f, a, b)\n",
        "const fn from_generic() -> str => generic(add_, 1)\n",
        "const fn from_stated() -> str => stated(add_, 1)\n",
        "const fn from_tied() -> i64 => tied(sub, 1, 1)\n",
    ));
    let rejected: Vec<_> = checked
        .summary()
        .into_iter()
        .filter(|finding| !finding.contains("candidates_tie"))
        .collect();
    assert_eq!(rejected, [""; 0], "{}", checked.report);
    for (caller, selected) in [
        ("from_generic", "red(const fn(T, T) -> T, T) <i64>"),
        ("from_stated", "red(const fn(i64, i64) -> i64, i64)"),
        ("from_tied", "tie(const fn(i64, i64) -> i64, A, i64) <i64>"),
        (
            "from_turned",
            "turn(const fn(i64, i64) -> i64, list<U>) <i64>",
        ),
        (
            "from_other",
            "turn(const fn(i64, i64) -> i64, U) <list<str>>",
        ),
        (
            "from_quantified",
            "each_of(const fn(i64, i64) -> i64, Ts) <_>",
        ),
    ] {
        let instance = instance_called_by(&checked, body(&checked, caller));
        assert_eq!(called(&checked, &instance), [selected], "{caller}");
    }
    assert_eq!(
        called(&checked, body(&checked, "plain")),
        ["red(const fn(T, T) -> T, T) <i64>"]
    );
}

/// GEN-8, GEN-18b condition 5: an unstated law gives no value to a
/// parameter that the `requires` equates with it, and takes none back from
/// it. The call rejects for both, with the ways out of the law, whether its
/// place is known, waits or a spread is still computed (#3051).
#[test]
fn an_unstated_law_equated_with_an_unresolved_parameter_leaves_both() {
    let plain = "op: const fn(i64, i64) -> i64, a: i64";
    let pack = "<T, ...Ts>(op: const fn(T, T) -> T, a: T, xs: ...{Ts})";
    let spread = "f(op, a, ...{for key in arg_keys(Ts): xs[key]})";
    for condition in ["law == k", "k == law"] {
        let declared = format!(
            "const fn tell<U>(a: U, b: U) -> i64 => 1\n\
             const fn f<T, const k: bool, const law: bool = associative(op), ...Ts>(op: const fn(T, T) -> T, a: T, xs: ...{{Ts}}) -> T requires {condition} => a\n"
        );
        for (head, result, call) in [
            (format!("({plain})"), "i64", "f(op, a)"),
            (format!("({plain})"), "i64", "tell(f(op, a), 1)"),
            (pack.to_string(), "T", spread),
        ] {
            let source = format!("{declared}const fn outer{head} -> {result} => {call}\n");
            check_unresolved_law_and_dependent(&source, "`k`, `law`");
            // What gives either of the two a value settles both.
            let mut source = declared.clone();
            for (index, (written, requires)) in [
                ("f{k: true}(", ""),
                ("f{law: false}(", ""),
                ("f(", " requires associative(op)"),
                ("f(", " requires !associative(op)"),
            ]
            .into_iter()
            .enumerate()
            {
                let call = call.replacen("f(", written, 1);
                source += &format!("const fn outer{index}{head} -> {result}{requires} => {call}\n");
            }
            let checked = module(&source);
            assert!(checked.findings.is_empty(), "{source}: {}", checked.report);
        }
    }
}

/// GEN-8, GEN-18b condition 5: a list or tuple does not give an
/// unstated law a value, even if an equality reads it back out (#3128).
#[test]
fn an_unstated_law_leaves_a_compound_argument_unresolved() {
    let plain = "(op: const fn(i64, i64) -> i64)";
    let pack = "<...Ps>(op: const fn(i64, i64) -> i64, xs: ...{Ps})";
    for (ty, value, entry) in [
        ("list<bool>", "[law]", "k[0]"),
        ("tuple<list<bool>, i64>", "([law], 1)", "k[0][0]"),
    ] {
        let reads_back = format!(" && law == {entry}");
        for tail in ["", reads_back.as_str()] {
            let declared = format!(
                "const fn tell<U>(a: U, b: U) -> i64 => 1\n\
                 const fn f<const law: bool = associative(op), const k: {ty}, ...Ts>(op: const fn(i64, i64) -> i64, xs: ...{{Ts}}) -> i64 requires k == {value}{tail} => 1\n"
            );
            for (head, call) in [
                (plain, "f(op)"),
                (plain, "tell(f(op), 1)"),
                (pack, "f(op, ...{for key in arg_keys(Ps): xs[key]})"),
            ] {
                let source = format!("{declared}const fn outer{head} -> i64 => {call}\n");
                check_unresolved_law_and_dependent(&source, "`law`, `k`");
            }
            let call = "const fn outer(op: const fn(i64, i64) -> i64) -> i64 => f{law: true}(op)\n";
            let checked = module(&format!("{declared}{call}"));
            assert!(checked.findings.is_empty(), "{}", checked.report);
        }
    }
    let source = "const fn f<const law: bool = associative(op), const k: list<bool> = [law]>(op: const fn(i64, i64) -> i64) -> i64 => 1\n\
                  const fn outer(op: const fn(i64, i64) -> i64) -> i64 => f(op)\n";
    check_unresolved_law_and_dependent(source, "`law`, `k`");
}

/// GEN-8, GEN-10b, GEN-18b condition 5: reflecting a callback supplies
/// `m` on the late read, but gives neither `law` nor `k` a value (#3128).
#[test]
fn a_callback_pack_leaves_an_unstated_law_and_its_dependent_unresolved() {
    for tail in ["", " && law == [k][m]"] {
        let source = format!(
            "struct Box<const m: i64> {{ x: i64 }}\n\
             const fn tell<U>(a: U, b: U) -> i64 => 1\n\
             const fn h(x: Box<0>) -> i64 => 1\n\
             const fn f<const m: i64, const law: bool = associative(op), const k: bool, ...Ts>(op: const fn(i64, i64) -> i64, g: const fn(...{{Ts}}) -> i64) -> i64 requires any T in types(Ts) {{ T == Box<m> }} && k == [law][m]{tail} => 1\n\
             const fn outer(op: const fn(i64, i64) -> i64) -> i64 => tell(f(op, h), 1)\n"
        );
        check_unresolved_law_and_dependent(&source, "`law`, `k`");
    }
}

/// GEN-3c, GEN-10b: a stated law and the `m` that the callback's pack
/// supplies give `k` its value, whichever conjunct is written first and
/// whether or not the call's place is known (#3891).
#[test]
fn a_callback_pack_and_a_stated_law_supply_a_dependent_value() {
    let any = "any T in types(Ts) { T == Box<m> }";
    for (value, expected) in [
        ("[law][m]", true),
        ("[!law, law][m]", false),
        ("([!law, law])[m - 1]", true),
        ("(1, !law)[m + 1]", false),
        ("[[!law], [law]][m][0]", false),
    ] {
        for requires in [
            format!("{any} && k == {value}"),
            format!("{value} == k && {any}"),
        ] {
            let source = format!(
                "struct Box<const m: i64> {{ x: i64 }}\n\
                 const fn tell<U>(a: U, b: U) -> i64 => 1\n\
                 const fn h(x: Box<0>) -> i64 => 1\n\
                 const fn f<const m: i64, const law: bool = associative(op), const k: bool, ...Ts>(op: const fn(i64, i64) -> i64, g: const fn(...{{Ts}}) -> i64) -> i64 requires {requires} => 1\n\
                 const fn known(op: const fn(i64, i64) -> i64) -> i64 => f{{law: true}}(op, h)\n\
                 const fn late(op: const fn(i64, i64) -> i64) -> i64 => tell(f{{law: true}}(op, h), 1)\n"
            );
            let checked = module(&source);
            assert!(checked.findings.is_empty(), "{source}: {}", checked.report);
            for caller in ["known", "late"] {
                assert_eq!(
                    flags(&checked, body(&checked, caller), "f"),
                    [true, expected],
                    "{caller}: {source}"
                );
            }
        }
    }
}

/// GEN-3, GEN-3c, EXPR-7: an entry of a list or a tuple written in a
/// `requires` binds and tests with no callback too. One outside the list
/// offers nothing (#3891).
#[test]
fn an_entry_of_a_written_list_binds_and_tests() {
    let source = "const fn f<const m: i64, const k: i64>() -> i64 requires k == [7, 9][m] => k\n\
         const fn g<const k: i64>() -> i64 requires k == (true, 5)[1] => k\n\
         const fn bound() -> i64 => f<0>() + f<1>() + f<-1>() + g()\n\
         const fn given() -> i64 => f<1, 9>() + g<5>()\n";
    let checked = module(source);
    assert!(checked.findings.is_empty(), "{}", checked.report);
    for (call, code) in [
        ("f<1, 7>()", "constraint/requires.unmet"),
        ("g<1>()", "constraint/requires.unmet"),
        ("f<2>()", "type/generic.unresolved"),
    ] {
        let checked = module(&format!("{source}const fn refused() -> i64 => {call}\n"));
        let codes: Vec<_> = (checked.findings.iter())
            .map(|finding| finding.code.as_str())
            .collect();
        assert_eq!(codes, [code], "{call}: {}", checked.report);
    }
}

/// GEN-3c.1, EXPR-7: an argument the call has resolved is a known position of
/// a tuple, and selects the element's type. One outside the tuple is rejected
/// at the call, and where it is written if it names no parameter (#3891).
#[test]
fn a_known_index_of_a_written_tuple_selects_its_entry() {
    let pick =
        "const fn pick<const m: i64, const k: i64>() -> i64 requires k == (true, 5)[m] => k\n";
    let flag =
        "const fn flag<const m: i64, const k: bool>() -> bool requires k == (true, 5)[m] => k\n";
    let fixed = "const fn fixed<const k: i64>() -> i64 requires k == (true, 5)[2] => k\n";
    let inner = "const fn inner<const m: i64, const k: i64>() -> i64 requires k == ((4, 5), true)[0][m] => k\n";
    for (source, codes) in [
        (
            format!("{pick}const fn a() -> i64 => pick<1>() + pick<-1>() + pick<1, 5>()\n"),
            vec![],
        ),
        (format!("{flag}const fn a() -> bool => flag<0>()\n"), vec![]),
        (
            format!("{pick}const fn a() -> i64 => pick<1, 6>()\n"),
            vec!["constraint/requires.unmet"],
        ),
        (
            format!("{pick}const fn a() -> i64 => pick<2>()\n"),
            vec!["type/tuple.index"],
        ),
        (
            format!("{pick}const fn a() -> i64 => pick<-3, 5>()\n"),
            vec!["type/tuple.index"],
        ),
        (
            format!("{inner}const fn a() -> i64 => inner<1>() + inner<-2, 4>()\n"),
            vec![],
        ),
        (
            format!("{inner}const fn a() -> i64 => inner<2>()\n"),
            vec!["type/tuple.index"],
        ),
        (fixed.to_string(), vec!["type/tuple.index"]),
        (
            format!("{fixed}const fn a() -> i64 => fixed() + fixed<5>()\n"),
            vec!["type/tuple.index"],
        ),
    ] {
        let checked = module(&source);
        let found: Vec<_> = (checked.findings.iter())
            .map(|finding| finding.code.as_str())
            .collect();
        assert_eq!(found, codes, "{source}: {}", checked.report);
    }
}

/// EXPR-7, GEN-3, GEN-10d: an application of a struct reports an index that
/// its arguments put outside a tuple as a call does, once, with no pack, with
/// one on either side of the index's parameter, and with two that are bound
/// separately (#3891).
#[test]
fn a_struct_application_reports_an_index_outside_a_written_tuple() {
    let declared = "struct Box<const m: i64> { x: i64 }\n\
        struct Plain<const m: i64> requires (true, 5)[m] == 5 { v: i64 }\n\
        struct One<const m: i64, ...Ps> requires (true, 5)[m] == 5 { mark: Box<m>\n p: tuple<...Ps> }\n\
        struct Last<...Ps, const m: i64> requires (true, 5)[m] == 5 { v: i64 }\n\
        struct Two<const m: i64, ...As, ...Bs> requires (true, 5)[m] == 5 { mark: Box<m>\n a: tuple<...As>\n b: tuple<...Bs> }\n";
    for (index, expected) in [("1", vec![]), ("2", vec!["type/tuple.index"])] {
        for made in [
            format!("Plain<{index}>(v: 1)"),
            "One(mark: mark, p: (1, true))".to_string(),
            "One(mark: mark, p: ())".to_string(),
            format!("Last<i64, bool, {index}>(v: 1)"),
            format!("Last<{index}>(v: 1)"),
            "Two(mark: mark, a: (1,), b: (\"s\", true))".to_string(),
            "Two(mark: mark, a: (1, true), b: ())".to_string(),
        ] {
            let source = format!(
                "{declared}const fn e(mark: Box<{index}>) -> bool {{ let s = {made}\n return true\n}}\n"
            );
            let checked = module(&source);
            let found: Vec<_> = (checked.findings.iter())
                .map(|finding| finding.code.as_str())
                .collect();
            assert_eq!(found, expected, "{source}: {}", checked.report);
        }
    }
}

/// EXPR-7, GEN-3, ERR-9: applications in one annotation share its place. An
/// index outside a tuple is reported for each that has one, once for a repeat,
/// and hides no other application's unmet `requires` (#3891).
#[test]
fn each_application_in_an_annotation_reports_its_own_index() {
    let declared = "struct Indexed<const m: i64> requires (true, 5)[m] == 5 { v: i64 }\n\
        struct Other<const m: i64> requires (5, true, 5)[m] == 5 { v: i64 }\n\
        struct Pick<const row: i64, const i: i64> requires ((4,), (5, 6))[row][i] == 5 { v: i64 }\n\
        struct Flag<const b: bool> requires b == true { v: i64 }\n";
    let (index, unmet) = ("type/tuple.index", "constraint/requires.unmet");
    for (annotation, expected) in [
        ("tuple<Indexed<1>, Flag<true>>", vec![]),
        ("tuple<Indexed<2>, Flag<false>>", vec![unmet, index]),
        ("tuple<Flag<false>, Indexed<2>>", vec![unmet, index]),
        ("tuple<Indexed<2>, Indexed<3>>", vec![index, index]),
        ("tuple<Indexed<3>, Other<3>>", vec![index, index]),
        ("tuple<Indexed<2>, Indexed<2>>", vec![index]),
    ] {
        let checked = module(&format!(
            "{declared}const fn e(x: {annotation}) -> i64 => 1\n"
        ));
        let mut found: Vec<_> = (checked.findings.iter())
            .map(|finding| finding.code.as_str())
            .collect();
        found.sort_unstable();
        assert_eq!(found, expected, "{annotation}: {}", checked.report);
    }
    // One index with one value, in two tuples of different lengths.
    let checked = module(&format!(
        "{declared}const fn e(x: tuple<Pick<0, 2>, Pick<1, 2>, Pick<1, 2>>) -> i64 => 1\n"
    ));
    let codes: Vec<_> = (checked.findings.iter())
        .map(|finding| finding.code.as_str())
        .collect();
    assert_eq!(codes, [index, index], "{}", checked.report);
    for bounds in ["one of -1 to 0", "one of -2 to 1"] {
        let found = checked.report.matches(bounds).count();
        assert_eq!(found, 1, "{bounds}: {}", checked.report);
    }
}

/// The codes that checking `source` reports, in order, and the report.
fn reported(source: &str) -> (Vec<String>, String) {
    let checked = module(source);
    let codes = checked.findings.iter().map(|finding| finding.code.clone());
    (codes.collect(), checked.report)
}

/// EXPR-7, GEN-3: a tuple's index selects a type also in an operand that
/// evaluation skips. An application of a struct, with a pack or without,
/// reports it as a call does, whatever the condition comes to (#5578).
#[test]
fn a_skipped_operand_still_reports_an_index_outside_its_tuple() {
    let index = "type/tuple.index";
    for condition in ["m == 2 || (4, 5)[m] == 5", "m != 2 && (4, 5)[m] == 5"] {
        let declared = format!(
            "struct Plain<const m: i64> requires {condition} {{ v: i64 }}\n\
             struct Packed<const m: i64, ...Ps> requires {condition} {{ p: tuple<...Ps> }}\n\
             struct Flag<const b: bool> requires b == true {{ v: i64 }}\n\
             const fn called<const m: i64>() -> i64 requires {condition} => 1\n"
        );
        for (used, expected) in [
            ("const fn e(x: Plain<1>) -> i64 => x.v", vec![]),
            ("const fn e(x: Plain<2>) -> i64 => x.v", vec![index]),
            ("const fn e(x: Packed<1, i64, bool>) -> i64 => 1", vec![]),
            (
                "const fn e(x: Packed<2, i64, bool>) -> i64 => 1",
                vec![index],
            ),
            ("const fn e() -> i64 => called<2>()", vec![index]),
            (
                "const fn e(x: tuple<Flag<false>, Plain<2>>) -> i64 => 1",
                vec!["constraint/requires.unmet", index],
            ),
        ] {
            let source = format!("{declared}{used}\n");
            let (mut codes, report) = reported(&source);
            codes.sort_unstable();
            assert_eq!(codes, expected, "{source}: {report}");
        }
    }
}

/// GEN-10b, GEN-17, EXPR-7: the key of a positional pack entry is an `i64`,
/// so it reads an entry of a list or a tuple in an equality (#5578).
#[test]
fn a_positional_pack_key_reads_an_entry_of_a_written_literal() {
    for (literal, arguments, expected) in [
        ("[7, 9]", "42", vec![]),
        ("(7, 9)", "42", vec![]),
        ("[9, 7]", "42, 43", vec![]),
        ("[9, 7]", "42", vec!["constraint/requires.unmet"]),
    ] {
        let source = format!(
            "const fn f<...Ts>(xs: ...Ts) -> i64 requires any p in arg_keys(Ts) {{ {literal}[p] == 7 }} => 1\n\
             const fn e() -> i64 => f({arguments})\n"
        );
        let (codes, report) = reported(&source);
        assert_eq!(codes, expected, "{source}: {report}");
    }
}

/// EXPR-7, GEN-10a, GEN-17a: each key that a quantifier binds is held to the
/// tuple it indexes, also where `||` passes the read over or an earlier key
/// settles the quantifier. Inside the tuple the condition decides (#5777).
#[test]
fn a_pack_key_outside_a_written_tuple_is_reported() {
    let (index, unmet) = ("type/tuple.index", "constraint/requires.unmet");
    for (condition, by_count) in [
        (
            "any p in arg_keys(Ts) { p == 2 || (7, 9)[p] == 8 }",
            [Some(unmet), Some(unmet), Some(index)],
        ),
        (
            "any p in arg_keys(Ts) { (7, 9)[p] == 7 }",
            [None, None, Some(index)],
        ),
        (
            "any p in arg_keys(Ts) { p == 2 || (7, 9, 5)[p] == 8 }",
            [Some(unmet), Some(unmet), None],
        ),
        (
            "each p in arg_keys(Ts) { p == 2 || (7, 9)[p] != 8 }",
            [None, None, Some(index)],
        ),
        (
            "each p in arg_keys(Ts) { (7, 9)[p] == 7 }",
            [None, Some(unmet), Some(index)],
        ),
        (
            "any p in arg_keys(Ts) { each q in arg_keys(Ts) { p == q || (7, 9)[q] != 8 } }",
            [None, None, Some(index)],
        ),
    ] {
        for (arguments, expected) in ["1", "1, 2", "1, 2, 3"].into_iter().zip(by_count) {
            let source = format!(
                "const fn f<...Ts>(xs: ...Ts) -> i64 requires {condition} => 1\n\
                 const fn e() -> i64 => f({arguments})\n"
            );
            let (codes, report) = reported(&source);
            assert_eq!(codes, Vec::from_iter(expected), "{source}: {report}");
            if expected == Some(index) {
                for part in ["one of -2 to 1", "the index is 2 with"] {
                    assert!(report.contains(part), "{source}: {report}");
                }
            }
        }
    }
}

/// EXPR-7, GEN-10a: a read is tried with the keys it names alone. Six
/// quantifiers over 20 keys have 64 million passes, which a check of each
/// would not finish. A read behind them is still judged (#5777).
#[test]
fn a_tuple_read_is_tried_with_the_keys_it_names_alone() {
    let numbers = |count: usize| vec!["1"; count].join(", ");
    for (inside, arguments, expected) in [
        ("p0 == p0".to_string(), 20, vec![]),
        (
            format!("p0 == p0 || ({})[p5] == 8", numbers(20)),
            20,
            vec![],
        ),
        (
            format!("p0 == p0 || ({})[p5] == 8", numbers(20)),
            21,
            vec!["type/tuple.index"],
        ),
        (
            format!("p0 == p0 || (({0}), ({0}))[p1][p4] == 8", numbers(20)),
            2,
            vec![],
        ),
        (
            format!("p0 == p0 || (({0}), ({0}))[p1][p4] == 8", numbers(20)),
            3,
            vec!["type/tuple.index"],
        ),
    ] {
        let nested = (0..6).rev().fold(inside, |body, depth| {
            format!("any p{depth} in arg_keys(Ts) {{ {body} }}")
        });
        let source = format!(
            "const fn f<...Ts>(xs: ...Ts) -> i64 requires {nested} => 1\n\
             const fn e() -> i64 => f({})\n",
            numbers(arguments)
        );
        let (codes, report) = reported(&source);
        assert_eq!(codes, expected, "{source}: {report}");
    }
}

/// EXPR-7, GEN-10a: a key that only an element of the tuple names changes no
/// index, and independent reads inside elements are judged separately, so eight
/// of them over 20 keys are not tried in each of their 25 billion choices,
/// including two-step reads whose elements each index a tuple of pairs. The
/// keys in an index still are (#5981).
#[test]
fn a_tuple_read_is_not_tried_with_each_key_of_its_elements() {
    let elements = "(p0, p1, p2, p3, p4, p5, p6, p7)";
    let element_reads = "((0, 1)[p0 - p0], (0, 1)[p1 - p1], (0, 1)[p2 - p2], (0, 1)[p3 - p3], \
                         (0, 1)[p4 - p4], (0, 1)[p5 - p5], (0, 1)[p6 - p6], (0, 1)[p7 - p7])";
    let bad_element = "((0, 1)[p0], (0, 1)[p1 - p1], (0, 1)[p2 - p2], (0, 1)[p3 - p3], \
                       (0, 1)[p4 - p4], (0, 1)[p5 - p5], (0, 1)[p6 - p6], (0, 1)[p7 - p7])";
    let pair_reads = "(((0, 1), (2, 3))[p0 - p0], ((0, 1), (2, 3))[p1 - p1], \
                      ((0, 1), (2, 3))[p2 - p2], ((0, 1), (2, 3))[p3 - p3], \
                      ((0, 1), (2, 3))[p4 - p4], ((0, 1), (2, 3))[p5 - p5], \
                      ((0, 1), (2, 3))[p6 - p6], ((0, 1), (2, 3))[p7 - p7])";
    let pairs = "((p0, p1), (p2, p3), (p4, p5))";
    for (read, arguments, expected) in [
        (format!("{elements}[0]"), 20, vec![]),
        (format!("{elements}[p7]"), 8, vec![]),
        (format!("{elements}[p7]"), 9, vec!["type/tuple.index"]),
        (format!("{element_reads}[0]"), 20, vec![]),
        (format!("{element_reads}[p7]"), 8, vec![]),
        (format!("{element_reads}[p7]"), 9, vec!["type/tuple.index"]),
        (format!("{bad_element}[0]"), 20, vec!["type/tuple.index"]),
        (format!("{pair_reads}[0][0]"), 20, vec![]),
        (format!("{pair_reads}[0][2]"), 20, vec!["type/tuple.index"]),
        (format!("{pair_reads}[p7][0]"), 8, vec![]),
        (format!("{pair_reads}[p7][0]"), 9, vec!["type/tuple.index"]),
        (format!("{pairs}[p6][p7]"), 2, vec![]),
        (format!("{pairs}[p6][p7]"), 3, vec!["type/tuple.index"]),
    ] {
        let nested = (0..8)
            .rev()
            .fold(format!("p0 == p0 || {read} == 0"), |body, depth| {
                format!("any p{depth} in arg_keys(Ts) {{ {body} }}")
            });
        let source = format!(
            "const fn f<...Ts>(xs: ...Ts) -> i64 requires {nested} => 1\n\
             const fn e() -> i64 => f({})\n",
            vec!["1"; arguments].join(", ")
        );
        // A search of every choice would not end, so it is given a time.
        let (send, receive) = std::sync::mpsc::channel();
        let text = source.clone();
        std::thread::spawn(move || send.send(reported(&text)));
        let (codes, report) = receive
            .recv_timeout(std::time::Duration::from_secs(60))
            .unwrap_or_else(|stopped| panic!("{stopped}: {source}"));
        assert_eq!(codes, expected, "{source}: {report}");
    }
}

/// EXPR-7, GEN-10a: a nested literal read inside a tuple index selects its
/// element without enumerating unused quantifier keys from unselected elements,
/// while still reporting `type/tuple.index` for a reachable out-of-range
/// combination (#6077, #6088).
#[test]
fn a_nested_tuple_index_does_not_enumerate_unused_keys() {
    for (read, arguments, expected) in [
        (
            "(7, 9)[(0, p0, p1, p2, p3, p4, p5, p6, p7)[0]] == 7",
            20,
            vec![],
        ),
        (
            "(7, 9)[(2, p0, p1, p2, p3, p4, p5, p6, p7)[0]] == 7",
            20,
            vec!["type/tuple.index"],
        ),
        (
            "(7, 9)[(0, 2, p1, p2, p3, p4, p5, p6, p7)[p0]] == 7",
            20,
            vec!["type/tuple.index"],
        ),
        ("(7, 9)[((0, p0, p1), (1, p2, p3))[0][0]] == 7", 20, vec![]),
        (
            "(7, 9)[(0, p0, p1, p2, p3)[0] + (0, p4, p5, p6, p7)[0]] == 7",
            20,
            vec![],
        ),
        (
            "(7, 9)[[0, p0, p1, p2, p3, p4, p5, p6, p7][0]] == 7",
            20,
            vec![],
        ),
        (
            "(7, 9)[[2, p0, p1, p2, p3, p4, p5, p6, p7][0]] == 7",
            20,
            vec!["type/tuple.index"],
        ),
        ("(7, 9)[[2, -1.5, p0][0]] == 7", 20, vec![]),
        ("(7, 9)[[2, 1 // 0, p0][0]] == 7", 20, vec![]),
        ("(7, 9)[[[2], [\"a\"], [p0]][0][0]] == 7", 20, vec![]),
        ("(7, 9)[(1s, p0)[0] // 1s] == 7", 20, vec![]),
        (
            "(7, 9)[(2s, p0)[0] // 1s] == 7",
            20,
            vec!["type/tuple.index"],
        ),
        (
            "(7, 9)[((1s, p0)[0] + 1s) // 1s] == 7",
            20,
            vec!["type/tuple.index"],
        ),
        (
            "(7, 9)[(-(2s, p0)[0]) // -1s] == 7",
            20,
            vec!["type/tuple.index"],
        ),
        (
            "((7, 9), (8, 10))[((0, 0), (0, 0))[p0 - p0][0]][p0] == 7",
            3,
            vec!["type/tuple.index"],
        ),
    ] {
        let nested = (0..8)
            .rev()
            .fold(format!("p0 == p0 || {read}"), |body, depth| {
                format!("any p{depth} in arg_keys(Ts) {{ {body} }}")
            });
        let source = format!(
            "const fn f<...Ts>(xs: ...Ts) -> i64 requires {nested} => 1\n\
             const fn e() -> i64 => f({})\n",
            vec!["1"; arguments].join(", ")
        );
        let (send, receive) = std::sync::mpsc::channel();
        let text = source.clone();
        std::thread::spawn(move || send.send(reported(&text)));
        let (codes, report) = receive
            .recv_timeout(std::time::Duration::from_secs(60))
            .unwrap_or_else(|stopped| panic!("{stopped}: {source}"));
        assert_eq!(codes, expected, "{source}: {report}");
    }

    // EXPR-7: a multi-step read through a symbolic generic value parameter
    // still projects its tuple type and reports `type/tuple.index` (#6088).
    let symbolic_base = "const fn f<const pair: tuple<tuple<i64, i64>, i64>, ...Ts>(xs: ...Ts) -> i64 \
         requires each p in arg_keys(Ts) { p == p || (pair, pair)[0][0][p] == 0 } => 1\n";
    for (arguments, expected) in [("1, 2", vec![]), ("1, 2, 3", vec!["type/tuple.index"])] {
        let source = format!(
            "{symbolic_base}\
             const fn g<const pair: tuple<tuple<i64, i64>, i64>>() -> i64 => f<pair>({arguments})\n"
        );
        let (codes, report) = reported(&source);
        assert_eq!(codes, expected, "{source}: {report}");
    }
}

/// EXPR-7, GEN-10a, GEN-13: a computed tuple index naming many quantifier keys
/// bounds its combination search and reports `type/generic.instance_limit`
/// when exhausted, finishes cleanly when within the limit or unvisited, and
/// still reports `type/tuple.index` for a reachable bad combination (#5998,
/// #6088).
#[test]
fn a_computed_tuple_index_bounds_its_key_combinations() {
    for (read, depth_count, arguments, expected) in [
        (
            "(1, 2)[(p0 + p1 + p2 + p3 + p4 + p5 + p6 + p7) * 0] == 1",
            8,
            20,
            vec!["type/generic.instance_limit"],
        ),
        (
            "(1, 2)[(p0 + p1 + p2 + p3 + p4 + p5 + p6 + p7) * 0] == 1",
            8,
            2,
            vec![],
        ),
        (
            "(1, 2)[p0 + p1 + p2 + p3 + p4 + p5 + p6 + p7] == 1",
            8,
            20,
            vec!["type/tuple.index"],
        ),
        ("(1, 2)[p0 + p1] == 1", 2, 2, vec!["type/tuple.index"]),
    ] {
        let nested = (0..depth_count)
            .rev()
            .fold(format!("p0 == p0 || {read}"), |body, depth| {
                format!("any p{depth} in arg_keys(Ts) {{ {body} }}")
            });
        let source = format!(
            "const fn f<...Ts>(xs: ...Ts) -> i64 requires {nested} => 1\n\
             const fn e() -> i64 => f({})\n",
            vec!["1"; arguments].join(", ")
        );
        let (send, receive) = std::sync::mpsc::channel();
        let text = source.clone();
        std::thread::spawn(move || send.send(reported(&text)));
        let (codes, report) = receive
            .recv_timeout(std::time::Duration::from_secs(60))
            .unwrap_or_else(|stopped| panic!("{stopped}: {source}"));
        assert_eq!(codes, expected, "{source}: {report}");
    }

    // Inside an empty quantifier the read is unvisited, so it reports neither
    // `type/tuple.index` nor `type/generic.instance_limit`.
    let inner = (0..8).rev().fold(
        "p0 == p0 || (1, 2)[(p0 + p1 + p2 + p3 + p4 + p5 + p6 + p7) * 0] == 1".to_string(),
        |body, depth| format!("any p{depth} in arg_keys(Ts) {{ {body} }}"),
    );
    let source = format!(
        "const fn f<...As, ...Ts>(a: tuple<...As>, xs: ...Ts) -> i64 \
         requires each q in arg_keys(As) {{ {inner} }} => 1\n\
         const fn e() -> i64 => f((), {})\n",
        vec!["1"; 20].join(", ")
    );
    let (codes, report) = reported(&source);
    assert!(codes.is_empty(), "{source}: {report}");
}

/// EXPR-7, GEN-7p, GEN-10d: a construction whose index waits for the instance
/// reports it there, with two packs that are bound separately too, as one with
/// the index known does (#5981).
#[test]
fn a_construction_in_an_instance_reports_a_pack_keys_index() {
    let declared = "struct Box<const m: i64> { x: i64 }\n\
        struct Two<const m: i64, ...As, ...Bs> requires each p in arg_keys(Bs) { p == p || ((4, 5), (7, 9))[p][m] == 5 } { mark: Box<m>\n a: tuple<...As>\n b: tuple<...Bs> }\n\
        const fn inner<const n: i64>(mark: Box<n>) -> bool { let s = Two(mark: mark, a: (1,), b: (\"s\", true))\n return true\n}\n";
    for (index, expected) in [("1", vec![]), ("2", vec!["type/tuple.index"])] {
        let (codes, report) = reported(&format!(
            "{declared}const fn e(mark: Box<{index}>) -> bool => inner(mark)\n"
        ));
        assert_eq!(codes, expected, "{index}: {report}");
    }
}

/// EXPR-7, GEN-2, ERR-9: an index that the fields put outside a tuple is why a
/// construction rejects, and not the parameter that it leaves unresolved, as at
/// a call (#5981).
#[test]
fn a_construction_reports_an_index_before_an_unresolved_parameter() {
    let condition = "each p in arg_keys(Ts) { p == p || (7, 9)[p] == 7 }";
    let declared = format!(
        "struct Row<const k: i64, ...Ts> requires {condition} {{ cells: tuple<...Ts> }}\n\
         const fn row<const k: i64, ...Ts>(cells: tuple<...Ts>) -> i64 requires {condition} => 1\n"
    );
    for (cells, expected) in [
        ("(1, 2)", "type/generic.unresolved"),
        ("(1, 2, 3)", "type/tuple.index"),
    ] {
        for made in [format!("Row(cells: {cells})"), format!("row({cells})")] {
            let (codes, report) = reported(&format!(
                "{declared}const fn e() -> i64 {{ let r = {made}\n return 1\n}}\n"
            ));
            assert_eq!(codes, [expected], "{made}: {report}");
        }
    }
}

/// EXPR-7, GEN-10a: a read in the body of a quantifier that visits nothing is
/// in no pass, so a key of an outer one puts no index outside there. With one
/// pass it does (#5777).
#[test]
fn a_tuple_read_in_no_pass_is_not_reported() {
    let read = "(7, 9)[p] == 7";
    for (inner, none, one) in [
        (
            format!("each q in arg_keys(Bs) {{ {read} }}"),
            "(), 1",
            "(1,), 1",
        ),
        (
            format!("each T in types(Bs) {{ {read} }}"),
            "(), 1",
            "(1,), 1",
        ),
        (
            format!("p == p || any F in field_types(S) {{ {read} }}"),
            "(), 1",
            "(), Row(v: 1)",
        ),
        (
            format!("p == p || any T in types(Bs) {{ any F in field_types(T) {{ {read} }} }}"),
            "(1,), 1",
            "(Row(v: 1),), 1",
        ),
    ] {
        for (arguments, expected) in [(none, vec![]), (one, vec!["type/tuple.index"])] {
            let source = format!(
                "struct Row {{ v: i64 }}\n\
                 const fn f<S, ...As, ...Bs>(a: tuple<...As>, b: tuple<...Bs>, s: S) -> i64 \
                 requires each p in arg_keys(As) {{ {inner} }} => 1\n\
                 const fn e() -> i64 => f((1, 2, 3), {arguments})\n"
            );
            let (codes, report) = reported(&source);
            assert_eq!(codes, expected, "{source}: {report}");
        }
    }
}

/// EXPR-7, GEN-10f: each struct of a chain has two fields of the next, so 20
/// nested quantifiers over their fields have a million passes, all alike. A
/// read behind them needs to know only that there is one (#5777).
#[test]
fn a_tuple_read_behind_repeated_field_types_is_judged_once() {
    let structs: String = (0..20)
        .map(|link| format!("struct S{link} {{ a: S{0}\n b: S{0} }}\n", link + 1))
        .collect();
    let nested = (0..20)
        .rev()
        .fold("(7, 9)[p] == 7".to_string(), |body, depth| {
            let subject = match depth {
                0 => "S0".to_string(),
                _ => format!("F{}", depth - 1),
            };
            format!("any F{depth} in field_types({subject}) {{ {body} }}")
        });
    for (arguments, expected) in [("1, 2", vec![]), ("1, 2, 3", vec!["type/tuple.index"])] {
        let (codes, report) = reported(&format!(
            "{structs}struct S20 {{ v: i64 }}\n\
             const fn f<...Ts>(xs: ...Ts) -> i64 requires each p in arg_keys(Ts) {{ p == p || {nested} }} => 1\n\
             const fn e() -> i64 => f({arguments})\n"
        ));
        assert_eq!(codes, expected, "{arguments}: {report}");
    }
}

/// `Wide` with `fields`, and the structs that they name.
fn wide_structs(fields: &[String]) -> String {
    let fields: String = (fields.iter().enumerate())
        .map(|(at, ty)| format!("    f{at}: {ty}\n"))
        .collect();
    format!(
        "struct Row {{ v: i64 }}\n\
         struct Tag<const n: i64> {{ v: i64 }}\n\
         struct Mark<const n: i64> {{ v: i64 }}\n\
         struct Deep {{ row: Row }}\n\
         struct Wide {{\n{fields}}}\n"
    )
}

/// A condition on the keys of `pack` that reads a pair behind three quantifiers:
/// over the fields of `Wide`, over theirs and over those of theirs.
fn wide_condition(pack: &str) -> String {
    format!(
        "each p in arg_keys({pack}) {{ p == p || any T in field_types(Wide) {{ any F in field_types(T) {{ any G in field_types(F) {{ (7, 9)[p] == 7 }} }} }} }}"
    )
}

/// Checks a call with two and with three arguments of a function whose
/// `requires` is [`wide_condition`]. `Wide` has `fields`, and the call with
/// three arguments reports `outside`.
fn check_wide(fields: &[String], outside: &[&str]) {
    let (structs, condition) = (wide_structs(fields), wide_condition("Ts"));
    let accepted: &[&str] = &[];
    for (arguments, expected) in [("1, 2", accepted), ("1, 2, 3", outside)] {
        let (codes, report) = reported(&format!(
            "{structs}const fn f<...Ts>(xs: ...Ts) -> i64 requires {condition} => 1\n\
             const fn e() -> i64 => f({arguments})\n"
        ));
        assert_eq!(codes, expected, "{arguments}: {report}");
    }
}

/// EXPR-7, GEN-10f: the fields of a struct are all visited, however many they
/// are, so a read that only the type of the last one leads to is judged as
/// where that field is the first (#5777).
#[test]
fn a_tuple_read_behind_many_field_types_is_judged_in_any_order() {
    let mut fields: Vec<_> = (1..=hgl_analyser::INSTANCES)
        .map(|size| format!("list<i64, {size}>"))
        .collect();
    fields.push("Deep".to_string());
    check_wide(&fields, &["type/tuple.index"]);
    fields.rotate_right(1);
    check_wide(&fields, &["type/tuple.index"]);
}

/// GEN-13, EXPR-7: past the limit on the instances of one struct, whether a
/// read is in a pass is reported as not told, and not taken for none. A call
/// that puts no index outside its tuple does not ask (#5777).
#[test]
fn a_tuple_read_behind_too_many_instances_of_one_struct_reports_the_limit() {
    let tags = |count: usize| (0..count).map(|n| format!("Tag<{n}>"));
    let deep = || std::iter::once("Deep".to_string());
    let at_limit: Vec<_> = tags(hgl_analyser::INSTANCES).chain(deep()).collect();
    check_wide(&at_limit, &["type/tuple.index"]);
    let past_limit: Vec<_> = tags(hgl_analyser::INSTANCES + 1).chain(deep()).collect();
    check_wide(&past_limit, &["type/generic.instance_limit"]);
}

/// GEN-13d, GEN-10a, EXPR-7: the instances of two structs do not count
/// together. None of these has a field with fields, so the read is in no pass,
/// and the search ends with that answer (#5777).
#[test]
fn a_tuple_read_behind_instances_of_two_structs_meets_no_limit() {
    let each = hgl_analyser::INSTANCES / 2 + 1;
    let fields: Vec<_> = (0..each)
        .flat_map(|n| [format!("Tag<{n}>"), format!("Mark<{n}>")])
        .collect();
    check_wide(&fields, &[]);
}

/// EXPR-7, GEN-10b, GEN-10d, GEN-17a: the same where the equality binds a
/// generic parameter, for a struct's pack, and for the positions that a
/// callback's own pack has in a named pack (#5777).
#[test]
fn each_kind_of_pack_reports_a_key_outside_a_written_tuple() {
    let declared = "const fn bind<const k: i64, ...Ts>(xs: ...Ts) -> i64 requires any p in arg_keys(Ts) { k == (7, 9)[p] } => k\n\
        struct Row<...Ps> requires any p in arg_keys(Ps) { p == 2 || (7, 9)[p] == 9 } { cells: tuple<...Ps> }\n\
        const fn total(scale: f64, values: ...f64) -> f64 => scale\n\
        const fn named<R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> i64 requires each p in arg_keys(Ps) { p == \"scale\" || p == 2 || (7, 9)[p] != 8 } => 1\n";
    for (inside, outside) in [
        (
            "const fn e() -> i64 => bind(1, 2)",
            "const fn e() -> i64 => bind(1, 2, 3)",
        ),
        (
            "const fn e(x: Row<i64, bool>) -> i64 => 1",
            "const fn e(x: Row<i64, bool, str>) -> i64 => 1",
        ),
        (
            "const fn e() -> i64 => named(total, 1.0, 2.0, 3.0)",
            "const fn e() -> i64 => named(total, 1.0, 2.0, 3.0, 4.0)",
        ),
    ] {
        let (codes, report) = reported(&format!("{declared}{inside}\n"));
        assert!(codes.is_empty(), "{inside}: {report}");
        let (codes, report) = reported(&format!("{declared}{outside}\n"));
        assert_eq!(codes, ["type/tuple.index"], "{outside}: {report}");
    }
}

/// EXPR-7, GEN-7p: a struct that a field applies with its own struct's
/// parameter reports an index outside the tuple, with the tuple's bounds, at
/// the application that gives it, also behind a true alternative (#5578).
#[test]
fn a_nested_application_reports_an_index_outside_a_written_tuple() {
    for condition in ["(4, 5)[m] == 5", "m == 2 || (4, 5)[m] == 5"] {
        let declared = format!(
            "struct Indexed<const m: i64> requires {condition} {{ v: i64 }}\n\
             struct Outer<const n: i64> {{ held: Indexed<n>? }}\n"
        );
        let (codes, report) = reported(&format!("{declared}const fn e(x: Outer<1>) -> i64 => 1\n"));
        assert!(codes.is_empty(), "{condition}: {report}");
        let (codes, report) = reported(&format!("{declared}const fn e(x: Outer<2>) -> i64 => 1\n"));
        assert_eq!(codes, ["type/tuple.index"], "{condition}: {report}");
        for part in ["one of -2 to 1", "the index is 2 with"] {
            assert!(report.contains(part), "{condition}: {report}");
        }
    }
}

/// EXPR-7, GEN-7p, ERR-9: two applications in one field, given indices with
/// different values, are two faults of the outer application, and one where
/// the values are the same (#5578).
#[test]
fn nested_applications_in_one_field_each_report_their_own_index() {
    let declared = "struct Indexed<const m: i64> requires (4, 5)[m] == 5 { v: i64 }\n\
        struct Outer<const n: i64, const m: i64> { held: tuple<Indexed<n>, Indexed<m>>? }\n";
    for (given, values) in [("2, 3", vec![2, 3]), ("1, 3", vec![3]), ("2, 2", vec![2])] {
        let (codes, report) = reported(&format!(
            "{declared}const fn e(x: Outer<{given}>) -> i64 => 1\n"
        ));
        assert_eq!(
            codes,
            vec!["type/tuple.index"; values.len()],
            "{given}: {report}"
        );
        for value in values {
            let part = format!("the index is {value} with");
            assert_eq!(report.matches(&part).count(), 1, "{given}: {report}");
        }
    }
}

/// EXPR-7, ERR-9: an index that names no parameter is reported where it is
/// written. An application whose condition does not hold adds nothing (#5578).
#[test]
fn an_application_adds_nothing_to_an_index_rejected_where_it_is_written() {
    let declared = "struct Fixed<const m: i64> requires m != 2 && (4, 5)[2] == 5 { v: i64 }\n\
        struct Outer<const n: i64> { held: Fixed<n>? }\n";
    for used in ["Fixed<2>", "Outer<2>"] {
        let (codes, report) = reported(&format!("{declared}const fn e(x: {used}) -> i64 => 1\n"));
        assert_eq!(codes, ["type/tuple.index"], "{used}: {report}");
    }
}

/// A struct that refuses 2, which the declarations below apply in a field.
const REFUSES_TWO: &str = "struct Inner<const m: i64> requires m != 2 { x: i64 }\n";

/// A function that calls the one it is given.
const CALLS_GIVEN: &str = "const fn via(f: const fn() -> i64) -> i64 => f()\n";

/// GEN-13, ERR-9: an application that the limit on a search rejects adds no
/// error of its fields either (#5981).
#[test]
fn an_application_past_a_limit_leaves_no_field_to_check() {
    let fields: Vec<_> = (0..=hgl_analyser::INSTANCES)
        .map(|n| format!("Tag<{n}>"))
        .chain(["Deep".to_string()])
        .collect();
    let (structs, condition) = (wide_structs(&fields), wide_condition("Ps"));
    let (codes, report) = reported(&format!(
        "{structs}{REFUSES_TWO}\
         struct Packed<const m: i64, ...Ps> requires {condition} {{ bad: Inner<m>?\n p: tuple<...Ps> }}\n\
         const fn e(x: Packed<2, i64, bool, str>) -> i64 => 1\n"
    ));
    assert_eq!(codes, ["type/generic.instance_limit"], "{report}");
}

/// Checks that each use of a declaration that requires `condition`, whose
/// index is outside its tuple, adds no error of a field or a body, and is
/// recorded as rejected by the error in the declaration (#5814).
fn nothing_follows_from_the_written_index(condition: &str) {
    let declared = format!(
        "{REFUSES_TWO}{CALLS_GIVEN}\
         struct Fixed<const m: i64> requires {condition} {{ bad: Inner<m>? }}\n\
         struct Packed<const m: i64, ...Ps> requires {condition} {{\n\
         bad: Inner<m>?\n\
         p: tuple<...Ps>\n\
         }}\n\
         struct Flag<const b: bool> requires b == true {{ v: i64 }}\n\
         const fn called<const m: i64>() -> i64 requires {condition} => (7, 8)[m]\n\
         const fn plain() -> i64 requires {} => 1\n",
        condition.replace('m', "2")
    );
    let flag = "the `requires` of `Flag` does not hold for this application";
    for (used, rejected, beside) in [
        ("const fn e(x: Fixed<2>) -> i64 => 1", vec!["Fixed"], vec![]),
        (
            "const fn e(x: Packed<2, i64, bool>) -> i64 => 1",
            vec!["Packed"],
            vec![],
        ),
        // The index leaves this call unread, before its `requires` is judged.
        ("const fn e() -> i64 => called<2>()", vec![], vec![]),
        (
            "const fn e() -> i64 => via(called<2>)",
            vec!["called"],
            vec![],
        ),
        ("const fn e() -> i64 => plain()", vec!["plain"], vec![]),
        (
            "const fn e(x: tuple<Flag<false>, Fixed<2>>) -> i64 => 1",
            vec!["Fixed"],
            vec![flag],
        ),
        (
            "const fn e(x: tuple<Flag<false>, Packed<2, i64>>) -> i64 => 1",
            vec!["Packed"],
            vec![flag],
        ),
    ] {
        let source = format!("{declared}{used}\n");
        let checked = module(&source);
        let (index, others): (Vec<_>, Vec<_>) =
            (checked.findings.iter()).partition(|finding| finding.code == "type/tuple.index");
        // One where each declaration writes it, and none where it is used.
        // `module` puts a line before the source.
        let written: Vec<_> = (source.lines().enumerate())
            .filter(|(_, line)| line.contains("(4, 5)[2]"))
            .map(|(line, _)| (line + 2).to_string())
            .collect();
        assert_eq!(written.len(), 4, "{source}");
        let lines: Vec<_> = (index.iter())
            .filter_map(|finding| finding.at.split(':').nth(1))
            .collect();
        assert_eq!(lines, written, "{source}: {}", checked.report);
        let messages: Vec<_> = (others.iter())
            .map(|finding| finding.message.as_str())
            .collect();
        assert_eq!(messages, beside, "{source}: {}", checked.report);
        let program = &checked.program;
        let mut recorded: Vec<_> = (program.rejected_instances().iter())
            .filter(|instance| instance.reported_in_callee)
            .map(|instance| {
                let (module, declaration) = instance.callee;
                program.modules[module].declarations[declaration]
                    .name
                    .clone()
            })
            .collect();
        recorded.dedup();
        assert_eq!(recorded, rejected, "{source}: {}", checked.report);
    }
}

/// EXPR-7, GEN-3, ERR-9: an index that names no parameter is reported where it
/// is written and rejects each use whose condition is false, so the fields or
/// the body are not checked with what it gives (#5814).
#[test]
fn a_written_index_and_a_false_condition_leave_nothing_to_check() {
    nothing_follows_from_the_written_index("m != 2 && (4, 5)[2] == 5");
}

/// EXPR-7, GEN-3, ERR-9: the same where only the index keeps the condition from
/// being told (#5814).
#[test]
fn a_written_index_and_an_untold_condition_leave_nothing_to_check() {
    nothing_follows_from_the_written_index("m != 3 && (4, 5)[2] == 5");
}

/// GEN-3, GEN-7p: the field is checked where nothing rejects the application
/// (#5814).
#[test]
fn a_field_is_checked_where_its_struct_is_not_rejected() {
    let (codes, report) = reported(&format!(
        "{REFUSES_TWO}struct Open<const m: i64> {{ bad: Inner<m>? }}\n\
         const fn e(x: Open<2>) -> i64 => 1\n"
    ));
    assert_eq!(codes, ["constraint/requires.unmet"], "{report}");
}

/// GEN-7p, FN-17: the body of a function given as an argument is checked where
/// nothing rejects the reference (#5814).
#[test]
fn a_body_is_checked_where_its_reference_is_not_rejected() {
    let (codes, report) = reported(&format!(
        "{CALLS_GIVEN}const fn called<const m: i64>() -> i64 => (7, 8)[m]\n\
         const fn e() -> i64 => via(called<2>)\n"
    ));
    assert_eq!(codes, ["type/tuple.index"], "{report}");
}

/// EXPR-7, GEN-8a.3, GEN-15, ERR-9: an `instantiate` request of a function
/// gives the errors that a call of the same instance gives, once each, also
/// for an index in an operand that evaluation skips, and one of an operator
/// reports the same for the operator's `requires` (calls of an operator await
/// #5949). Only a request without one makes an instance (#5928, #6003).
#[test]
fn a_request_reports_an_index_outside_a_written_tuple_as_a_call_does() {
    let index = "type/tuple.index";
    let unmet = "constraint/requires.unmet";
    let none = "operator/operator.no_candidate";
    let skipped = "m == 2 || (4, 5)[m] == 5";
    let refuted = "m != 2 && (4, 5)[m] == 5";
    let untold = "(4, 5)[m] == 5";
    // This index names no parameter: its error is in the declaration.
    let written = "m != 2 && (4, 5)[2] == 5";
    let check_request = |declared: &str, given: &str, expected: &[&str], made: usize| {
        let request = format!("{declared}instantiate f<{given}>\n");
        let checked = module(&request);
        let codes: Vec<_> = (checked.findings.iter())
            .map(|finding| finding.code.as_str())
            .collect();
        assert_eq!(codes, expected, "{request}: {}", checked.report);
        let requests = checked.modules()[0].instantiation_requests.len();
        let made = if expected.is_empty() { made } else { 0 };
        assert_eq!(requests, made, "{request}");
    };
    for (condition, given, expected) in [
        (skipped, "2", vec![index]),
        (skipped, "1", vec![]),
        (skipped, "0", vec![unmet]),
        (refuted, "2", vec![index]),
        (refuted, "1", vec![]),
        (untold, "2", vec![index]),
        (written, "2", vec![index]),
    ] {
        let declared = format!("const fn f<const m: i64>() -> i64 requires {condition} => 1\n");
        let call = format!("{declared}const fn e() -> i64 => f<{given}>()\n");
        let (codes, report) = reported(&call);
        assert_eq!(codes, expected, "{call}: {report}");
        check_request(&declared, given, &expected, 1);

        let operator_expected: Vec<_> = expected
            .iter()
            .map(|&code| if code == unmet { none } else { code })
            .collect();
        for (generics, made) in [("", 0), ("<const m: i64>", 1)] {
            let declared = format!(
                "operator f<const m: i64>() -> i64 requires {condition}\n\
                 impl const fn f{generics}() -> i64 => 1\n"
            );
            check_request(&declared, given, &operator_expected, made);
        }
    }
    for (given, expected) in [("2, str", vec![index]), ("1, str", vec![])] {
        let declared =
            format!("const fn f<const m: i64, ...Ps>() -> i64 requires {skipped} => 1\n");
        let call = format!("{declared}const fn e() -> i64 => f<{given}>()\n");
        let (codes, report) = reported(&call);
        assert_eq!(codes, expected, "{call}: {report}");
        check_request(&declared, given, &expected, 1);
    }
}

/// GEN-8a.3, EXPR-7: a request that leaves a generic argument out—whether
/// filled by a default or inferred from `requires`—is not judged, and makes
/// no instance where that argument gives an index outside the tuple (#5928,
/// #6003).
#[test]
fn a_request_with_a_default_index_outside_a_tuple_makes_no_instance() {
    for (value, made) in [(2, 0), (1, 1)] {
        for source in [
            format!(
                "const fn f<const k: i64, const m: i64 = {value}>() -> i64 \
                 requires m == 2 || (4, 5)[m] == 5 => 1\n\
                 instantiate f<0>\n"
            ),
            format!(
                "operator f<const k: i64, const m: i64 = {value}>() -> i64 \
                 requires m == 2 || (4, 5)[m] == 5\n\
                 impl const fn f<const k: i64, const m: i64>() -> i64 => 1\n\
                 instantiate f<0>\n"
            ),
            format!(
                "operator f<const k: i64, const m: i64>() -> i64 \
                 requires m == k && (m == 2 || (4, 5)[m] == 5)\n\
                 impl const fn f<const k: i64, const m: i64>() -> i64 => 1\n\
                 instantiate f<{value}>\n"
            ),
        ] {
            let checked = module(&source);
            assert!(checked.findings.is_empty(), "{source}: {}", checked.report);
            let requests = &checked.modules()[0].instantiation_requests;
            assert_eq!(requests.len(), made, "{source}: {}", checked.report);
        }
    }
}

/// EXPR-7, GEN-8a.3, UNIT-1: a request in an imported module is reported once,
/// in that module (#5928).
#[test]
fn an_imported_request_reports_its_index_once() {
    for (given, expected) in [(2, 1), (1, 0)] {
        let bound = format!(
            "module bound\n\
             export const fn f<const m: i64>() -> i64 requires m == 2 || (4, 5)[m] == 5 => 1\n\
             instantiate f<{given}>\n"
        );
        let user = "module user\nuse bound as b\nconst fn e() -> i64 => b::f<1>()\n";
        let checked = common::check(&[("bound.hgl", &bound), ("user.hgl", user)]);
        assert_eq!(checked.findings.len(), expected, "{}", checked.report);
        for finding in &checked.findings {
            assert_eq!(finding.code, "type/tuple.index", "{}", checked.report);
            assert!(finding.at.starts_with("bound.hgl:3:"), "{}", finding.at);
        }
    }
}

/// ERR-9: an index whose evaluation fails is no position outside the tuple.
/// The read fails as one of a list does (#3891).
#[test]
fn a_failed_index_of_a_written_tuple_fails_as_one_of_a_list() {
    let codes = |literal: &str| {
        let checked = module(&format!(
            "struct Failed<const m: i64> requires {literal}[1 // m] == 5 {{ v: i64 }}\n\
             const fn e(x: Failed<0>) -> i64 => 1\n"
        ));
        let codes = checked.findings.iter().map(|finding| finding.code.clone());
        codes.collect::<Vec<_>>()
    };
    let list = codes("[5, 5]");
    assert!(!list.is_empty());
    assert_eq!(codes("(5, 5)"), list);
}

/// GEN-3c, GEN-10b, EXPR-7: the cheat sheet's rows and the sized-batches
/// example, read from their sources, give the entries they show. The example
/// refuses a batch that its table has no entry for (#3891).
#[test]
fn the_documented_table_reads_select_their_entries() {
    let sheet = include_str!("../../../../../docs/cheat-sheet/language.hgl");
    let example = include_str!("../../../../../examples/sized-batches/sized_batches.hgl");
    // The declaration named, up to the blank line or the next declaration.
    let declaration = |source: &'static str, name: &str| {
        let start = source
            .find(&format!("const fn {name}<"))
            .expect("the documented declaration");
        let rest = &source[start..];
        let end = rest[1..].find("\nconst fn ").map(|end| end + 1);
        let blank = rest.find("\n\n");
        &rest[..end.into_iter().chain(blank).min().unwrap_or(rest.len())]
    };
    let declared = [
        declaration(sheet, "chosen_entry"),
        declaration(sheet, "tuple_entry"),
        declaration(example, "smoothing_span"),
    ]
    .join("\n");
    let checked = module(&format!(
        "{declared}\n\
         const fn entries() -> i64 => chosen_entry<1>() + tuple_entry()\n\
         const fn pair(batch: list<f64, 2>) -> i64 => smoothing_span(\"morning\", batch)\n\
         const fn trio(batch: list<f64, 3>) -> i64 => smoothing_span(\"evening\", batch)\n"
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    for (caller, name, expected) in [
        ("entries", "chosen_entry", vec![1, 9]),
        ("entries", "tuple_entry", vec![5]),
        ("pair", "smoothing_span", vec![2, 5]),
        ("trio", "smoothing_span", vec![3, 20]),
    ] {
        let values: Vec<_> = constant_arguments(&checked, body(&checked, caller), name)
            .into_iter()
            .map(|value| match value {
                ConstantValue::Int(value) => value,
                other => panic!("{name} in {caller}: {other:?}"),
            })
            .collect();
        assert_eq!(values, expected, "{name} in {caller}");
    }
    for width in [0, 4] {
        let checked = module(&format!(
            "{declared}\nconst fn refused(batch: list<f64, {width}>) -> i64 => smoothing_span(\"late\", batch)\n"
        ));
        assert_eq!(checked.findings.len(), 1, "{width}: {}", checked.report);
    }
}

/// Checks the unresolved names in declaration order and the note for the law default.
fn check_unresolved_law_and_dependent(source: &str, names: &str) {
    let checked = module(source);
    let codes: Vec<_> = checked
        .findings
        .iter()
        .map(|finding| finding.code.as_str())
        .collect();
    assert_eq!(
        codes,
        ["type/generic.unresolved"],
        "{source}: {}",
        checked.report
    );
    let unresolved = format!("leaves {names} unresolved");
    for part in [
        unresolved.as_str(),
        "`law` is left to its default, `associative(op)`",
    ] {
        assert!(
            checked.report.contains(part),
            "{source}: {}",
            checked.report
        );
    }
}

/// GEN-3, GEN-8, GEN-18b condition 5: the same through a chain, a negation
/// or another default. What the place may still settle is waited for, with
/// what follows it, and is not rejected (#3051).
#[test]
fn what_follows_an_unstated_law_waits_only_where_the_law_does() {
    let declared = "struct Box<const b: bool> { x: i64 }\n\
        const fn tell<U>(a: U, b: U) -> i64 => 1\n";
    let law = "const law: bool = associative(op)";
    let rest = "op: const fn(i64, i64) -> i64";
    let outer = |generics: &str, requires: &str, (result, value, placed): (&str, &str, &str)| {
        format!(
            "{declared}const fn f<{generics}>({rest}) -> {result}{requires} => {value}\n\
             const fn outer({rest}) -> i64 => tell(f(op), {placed})\n"
        )
    };
    let chain = format!("const k: bool, const j: bool, {law}");
    let negated = format!("const k: bool, {law}");
    let default = format!("{law}, const k: bool = law");
    let chained = " requires law == j && j == k";
    for (generics, requires, names) in [
        (&chain, chained, "`k`, `j`, `law`"),
        (&negated, " requires k == !law", "`k`, `law`"),
        (&default, "", "`law`, `k`"),
        (&default, " requires law == k", "`law`, `k`"),
    ] {
        let source = outer(generics, requires, ("i64", "1", "1"));
        let checked = module(&source);
        let codes: Vec<_> = checked
            .findings
            .iter()
            .map(|finding| finding.code.as_str())
            .collect();
        assert_eq!(
            codes,
            ["type/generic.unresolved"],
            "{source}: {}",
            checked.report
        );
        assert!(
            checked
                .report
                .contains(&format!("leaves {names} unresolved")),
            "{source}: {}",
            checked.report
        );
    }
    let placed = ("Box<law>", "Box<law>(x: 1)", "Box<true>(x: 1)");
    for (generics, requires) in [(&chain, chained), (&negated, " requires k == !law")] {
        let source = outer(generics, requires, placed);
        let checked = module(&source);
        assert!(checked.findings.is_empty(), "{source}: {}", checked.report);
    }
}

/// The head of the programs of the tests below. `wrap(x)` has a type in each
/// instance alone.
const WAITING: &str = "struct Box<const b: bool> { x: i64 }\n\
    const fn tell<U>(a: U, b: U) -> i64 => 1\n\
    operator wrap<T, R>(x: T) -> R\n\
    impl const fn wrap(x: i64) -> Box<true> => Box<true>(x: 1)\n\
    impl const fn wrap(x: str) -> Box<false> => Box<false>(x: 2)\n";

/// GEN-2d, GEN-8d, GEN-18b condition 5: a default is last of all, so one that
/// reads an unstated law waits with the law for what may still settle it: the
/// place, or an argument that an instance types (#3126).
#[test]
fn a_default_that_reads_an_unstated_law_waits_with_it() {
    let law = "const law: bool = associative(op)";
    let rest = "op: const fn(i64, i64) -> i64";
    let mut source = WAITING.to_string();
    for (index, (generics, requires)) in [
        (format!("{law}, const k: bool = law"), ""),
        (format!("const k: bool = law, {law}"), ""),
        (format!("{law}, const k: bool = law"), " requires law == k"),
        (format!("{law}, const k: bool = !law"), ""),
        (
            format!("{law}, const k: bool = law, const j: bool = !k"),
            "",
        ),
        (
            format!("{law}, const k: bool = law, const j: bool"),
            " requires j == k",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        source += &format!(
            "const fn f{index}<{generics}>({rest}) -> Box<law>{requires} => Box<law>(x: 1)\n\
             const fn placed{index}({rest}) -> i64 => tell(f{index}(op), Box<true>(x: 1))\n\
             const fn g{index}<{generics}>({rest}, b: Box<law>) -> bool{requires} => k\n\
             const fn given{index}<T>({rest}, x: T) -> bool requires T in {{i64, str}} => g{index}(op, wrap(x))\n"
        );
    }
    source += "const fn sub(a: i64, b: i64) -> i64 => a - b\n\
        const fn from_int() -> bool => given3(sub, 1)\n\
        const fn from_text() -> bool => given3(sub, \"a\")\n";
    let checked = module(&source);
    assert!(checked.findings.is_empty(), "{source}: {}", checked.report);
    // The default takes the value that the place or the instance gives the law.
    for (index, expected) in [[true, true], [true, true], [true, true], [true, false]]
        .iter()
        .enumerate()
    {
        let placed = body(&checked, &format!("placed{index}"));
        assert_eq!(flags(&checked, placed, &format!("f{index}")), expected);
    }
    for (caller, expected) in [("from_int", [true, false]), ("from_text", [false, true])] {
        let instance = instance_called_by(&checked, body(&checked, caller));
        assert_eq!(flags(&checked, &instance, "g3"), expected, "{caller}");
    }
}

/// GEN-8: inspect Boolean arguments even beside a type or a pack.
fn flags(checked: &Checked, body: &Body, name: &str) -> Vec<bool> {
    constant_arguments(checked, body, name)
        .into_iter()
        .filter_map(|value| match value {
            ConstantValue::Bool(flag) => Some(flag),
            _ => None,
        })
        .collect()
}

/// The constant arguments passed to the named function.
fn constant_arguments(checked: &Checked, body: &Body, name: &str) -> Vec<ConstantValue> {
    let mut found = Vec::new();
    walk_statements(&body.statements, &mut |value: &Expr| {
        if let ExprKind::Call { callee, .. } = &value.kind
            && let Callee::Function {
                module,
                declaration,
                generics,
                ..
            } = callee
            && checked.program.modules[*module].declarations[*declaration].name == name
        {
            found.extend(generics.iter().filter_map(|argument| match argument {
                Argument::Constant(constant) => Some(constant.value.clone()),
                _ => None,
            }));
        }
    });
    found
}

/// GEN-8, GEN-18b condition 5: nothing still to be known names the law in
/// these, so it is left to its default, and the call rejects (#3126).
#[test]
fn a_default_that_reads_an_unstated_law_settles_nothing_of_it() {
    let law = "const law: bool = associative(op)";
    let rest = "op: const fn(i64, i64) -> i64";
    for (generics, result, value, placed, names) in [
        // GEN-8d: the place can settle m but k still needs the law (#3187).
        (
            format!("const m: bool, {law}, const k: bool = if m {{ law }} else {{ !law }}"),
            "Box<m>",
            "Box<m>(x: 1)",
            "Box<true>(x: 1)",
            "`law`, `k`",
        ),
        // The place waits, and does not name the law.
        (
            format!("K, {law}, const k: bool = !law"),
            "list<K>",
            "[]",
            "[1]",
            "`law`, `k`",
        ),
        (
            format!("{law}, const k: bool = law, const j: bool = k"),
            "i64",
            "1",
            "1",
            "`law`, `k`, `j`",
        ),
        // It settles what reads the law, which says nothing of the law.
        (
            format!("{law}, const k: bool = law"),
            "Box<k>",
            "Box<k>(x: 1)",
            "Box<true>(x: 1)",
            "`law`",
        ),
    ] {
        let source = format!(
            "{WAITING}const fn f<{generics}>({rest}) -> {result} => {value}\n\
             const fn outer({rest}) -> i64 => tell(f(op), {placed})\n"
        );
        let checked = module(&source);
        let codes: Vec<_> = checked
            .findings
            .iter()
            .map(|finding| finding.code.as_str())
            .collect();
        assert_eq!(
            codes,
            ["type/generic.unresolved"],
            "{source}: {}",
            checked.report
        );
        for part in [
            &format!("leaves {names} unresolved"),
            "`law` is left to its default, `associative(op)`",
        ] {
            assert!(
                checked.report.contains(part),
                "{source}: {}",
                checked.report
            );
        }
    }
}

/// GEN-7a, GEN-18b condition 5: a later type for `wrap(x)` may give `k`,
/// but nothing gives `other` in the uncalled body (#3187).
#[test]
fn a_law_cannot_wait_for_an_equality_with_an_unbound_operand() {
    let source = format!(
        "{WAITING}const fn g<const law: bool = associative(op), const k: bool, const other: bool>(\
            op: const fn(i64, i64) -> i64, b: Box<k>) -> bool requires law == (k && other) => k\n\
         const fn outer<T>(op: const fn(i64, i64) -> i64, x: T) -> bool \
            requires T in {{i64, str}} => g(op, wrap(x))\n"
    );
    let checked = module(&source);
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "type/generic.unresolved");
    assert!(
        checked.report.contains("leaves `law` unresolved"),
        "{}",
        checked.report
    );

    // GEN-8d: with the other operand supplied, the equality can bind the law.
    let given = module(&source.replace("g(op,", "g{other: true}(op,"));
    assert!(given.findings.is_empty(), "{}", given.report);
}

/// GEN-8d: check the declaration and both choices of the deferred call.
fn check_instances(source: &str) -> Checked {
    check_callers(source, "const ")
}

/// GEN-8d: exercise the calls in the same phase as the wrapper.
fn check_callers(source: &str, phase: &str) -> Checked {
    let checked = module(&format!(
        "{source}const fn sub(a: i64, b: i64) -> i64 => a - b\n\
         {phase}fn from_int() -> bool => outer(sub, 1)\n\
         {phase}fn from_text() -> bool => outer(sub, \"a\")\n"
    ));
    assert!(checked.findings.is_empty(), "{source}: {}", checked.report);
    checked
}

/// GEN-3c: after the argument gives k, the condition can bind other,
/// then the equality supplies law before defaults.
fn check_other(declared: &str, condition: &str, argument: &str) {
    check_instances(&format!(
        "{declared}const fn g<S, const law: bool = associative(op), const k: bool, const other: bool>(\
            op: const fn(i64, i64) -> i64, b: Box<k>, y: S) -> bool \
            requires law == (k && other) && {condition} => law\n\
         const fn outer<T>(op: const fn(i64, i64) -> i64, x: T) -> bool \
            requires T in {{i64, str}} => g(op, wrap(x), {argument})\n"
    ));
}

/// GEN-3c, GEN-8d: the instance gives both k and S, and matching S
/// against Box<other> then gives the last operand of the equality (#3187).
#[test]
fn a_law_can_wait_for_a_binding_inside_a_type_pattern() {
    for equality in ["S == Box<other>", "Box<other> == S"] {
        check_other(WAITING, equality, "wrap(x)");
    }
}

/// GEN-3c, GEN-10b/f, GEN-8d: the positive any gets a witness only
/// when the instance supplies S. Both field types can then bind other.
#[test]
fn a_law_can_wait_for_a_witness_from_a_deferred_field_view() {
    let declared = "struct Flag<const b: bool> { x: i64 }\n\
        struct Box<const b: bool> { tag: Flag<b> }\n\
        operator wrap<T, R>(x: T) -> R\n\
        impl const fn wrap(x: i64) -> Box<true> => Box<true>(tag: Flag<true>(x: x))\n\
        impl const fn wrap(x: str) -> Box<false> => Box<false>(tag: Flag<false>(x: 0))\n";
    for witness in ["U == Flag<other>", "Flag<other> == U", "U in {Flag<other>}"] {
        check_other(
            declared,
            &format!("any U in field_types(S) {{ {witness} }}"),
            "wrap(x)",
        );
    }
}

/// GEN-3c, GEN-10b/f, GEN-8d: the fields are known, but only k
/// decides which of the two witnesses can supply other.
#[test]
fn a_fixed_field_view_can_wait_for_a_body_input() {
    let declared = format!(
        "{WAITING}struct Row {{ a: tuple<Box<true>, Box<true>>\nb: tuple<Box<false>, Box<false>> }}\n\
         const fn row() -> Row => Row(a: (wrap(1), wrap(1)), b: (wrap(\"\"), wrap(\"\")))\n"
    );
    for condition in [
        "any U in field_types(Row) { U == tuple<Box<k>, Box<other>> }",
        "any U in field_types(S) { tuple<Box<k>, Box<other>> == U }",
        "any U in field_types(Row) { U in {tuple<Box<k>, Box<other>>} }",
    ] {
        check_other(&declared, condition, "row()");
    }
}

/// GEN-10b/f, GEN-17b, GEN-8d: a tuple capture and an argument pack both
/// have fixed witnesses before the instance supplies k.
#[test]
fn a_fixed_pack_can_wait_for_a_body_input() {
    let entries = "(wrap(1), wrap(1)), (wrap(\"\"), wrap(\"\"))";
    for (parameter, arguments) in [
        ("tuple<...Ts>", format!("({entries})")),
        ("...Ts", entries.to_string()),
    ] {
        for (domain, operand) in [("U in types(Ts)", "U"), ("key in arg_keys(Ts)", "Ts[key]")] {
            check_instances(&format!(
                "{WAITING}const fn g<const law: bool = associative(op), const k: bool, const other: bool, ...Ts>(\
                    op: const fn(i64, i64) -> i64, b: Box<k>, xs: {parameter}) -> bool \
                    requires law == (k && other) && any {domain} {{ {operand} == tuple<Box<k>, Box<other>> }} => law\n\
                 const fn outer<T>(op: const fn(i64, i64) -> i64, x: T) -> bool \
                    requires T in {{i64, str}} => g(op, wrap(x), {arguments})\n"
            ));
        }
    }
}

/// GEN-3c, GEN-18b.5: only the unstated law is unresolved at declaration.
fn check_unresolved_law(source: &str) {
    let checked = module(source);
    assert_eq!(checked.findings.len(), 1, "{source}: {}", checked.report);
    assert_eq!(
        checked.findings[0].code, "type/generic.unresolved",
        "{source}: {}",
        checked.report
    );
    assert!(
        checked.report.contains("leaves `law` unresolved"),
        "{source}: {}",
        checked.report
    );
}

/// GEN-10b.1, GEN-15a: equality can bind a value in a nonempty
/// view. Only a membership of types can offer a binding (GEN-10b.2).
#[test]
fn an_any_can_bind_a_value_by_equality_but_not_by_membership() {
    let source = |condition: &str| {
        format!(
            "{WAITING}struct Row {{ a: i64 }}\n\
             const fn g<S, const law: bool = associative(op), const k: bool>(\
                op: const fn(i64, i64) -> i64, b: Box<k>, y: S) -> bool requires {condition} => law\n\
             const fn outer<T>(op: const fn(i64, i64) -> i64, x: T) -> bool \
                requires T in {{i64, str}} => g(op, wrap(x), wrap(x))\n"
        )
    };
    for condition in [
        "any U in field_types(Row) { law == k }",
        "any U in field_types(S) { law == k }",
        "any U in field_types(S) { k == law }",
        "any U in field_types(S) { (law) == k }",
    ] {
        let checked = check_instances(&source(condition));
        for (caller, flag) in [("from_int", true), ("from_text", false)] {
            let instance = instance_called_by(&checked, body(&checked, caller));
            assert_eq!(
                flags(&checked, &instance, "g"),
                [flag, flag],
                "{condition} in {caller}"
            );
        }
    }
    check_unresolved_law(&source("any U in field_types(Row) { k in {law} }"));
}

/// GEN-10b.1, GEN-17b: the first positional key supplies n. GEN-3c
/// then uses that value to resolve a law before defaults.
#[test]
fn an_equality_can_take_its_value_from_the_quantifier_key() {
    let checked = module(
        "const fn first<const n: i64, ...Ts>(xs: ...Ts) -> i64 requires any p in arg_keys(Ts) { n == p } => n\n\
         const fn key() -> i64 => first(7)\n\
         const fn g<const law: bool = associative(op), const n: i64, ...Ts>(\
            op: const fn(i64, i64) -> i64, xs: ...Ts) -> bool \
            requires law == (n == 0) && any p in arg_keys(Ts) { p == n } => law\n\
         const fn outer(op: const fn(i64, i64) -> i64) -> bool => g(op, 7, 8)\n",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert!(matches!(
        constant_arguments(&checked, body(&checked, "key"), "first").as_slice(),
        [ConstantValue::Int(0)]
    ));
    assert!(matches!(
        constant_arguments(&checked, body(&checked, "outer"), "g").as_slice(),
        [ConstantValue::Bool(true), ConstantValue::Int(0)]
    ));
}

/// GEN-3c.3, GEN-10b.1: key zero can supply n, but only key one
/// satisfies the whole condition, including with a default (GEN-2d).
#[test]
fn a_key_must_satisfy_the_other_conjuncts_before_it_binds() {
    let offer = "any p in arg_keys(Ts) { n == p }";
    for (extra, condition) in [
        ("", format!("{offer} && !(n == 0)")),
        ("", format!("!(n == 0) && {offer}")),
        ("const m: i64, ", format!("{offer} && m == n && !(m == 0)")),
        // GEN-2d.3: read the default with each trial's n.
        ("const m: i64 = n, ", format!("{offer} && !(m == 0)")),
        (
            "const m: i64 = 1, ",
            format!("{offer} && !(n == 0 && m == 1)"),
        ),
        // GEN-3c.2: a disjunction tests m but cannot supply it.
        (
            "const m: i64 = 1, ",
            format!("{offer} && any q in arg_keys(Ts) {{ n != 0 || m != 1 }}"),
        ),
    ] {
        let source = [" = 1", " = 0", ""]
            .iter()
            .enumerate()
            .map(|(i, default)| {
                format!(
                    "const fn first{i}<const n: i64{default}, {extra}...Ts>(xs: ...Ts) -> i64 \
                 requires {condition} => n\n\
                 const fn key{i}() -> i64 => first{i}(7, 8)\n"
                )
            })
            .collect::<String>();
        check_key_calls(&source, 3, if extra.is_empty() { &[1] } else { &[1, 1] });
    }
}

/// GEN-2d.2, GEN-10b.1: a matching default does not outrank key zero.
/// A sibling can still rule out that first key.
#[test]
fn a_key_binds_before_a_satisfying_default() {
    let checked = module(
        "const fn first<const n: i64 = 1, ...Ts>(xs: ...Ts) -> i64 \
         requires any p in arg_keys(Ts) { n == p } => n\n\
         const fn later<const n: i64 = 1, ...Ts>(xs: ...Ts) -> i64 \
         requires any p in arg_keys(Ts) { n == p } && n != 0 => n\n\
         const fn key() -> i64 => first(7, 8) + later(7, 8)\n",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    let caller = body(&checked, "key");
    for (name, expected) in [("first", 0), ("later", 1)] {
        let values = constant_arguments(&checked, caller, name);
        assert!(
            matches!(values.as_slice(), [ConstantValue::Int(n)] if *n == expected),
            "{name}: {values:?}"
        );
    }
}

/// GEN-2d, GEN-3c.3, GEN-10b.1,5: neither key is decided in isolation.
/// The same pair wins with matching, conflicting or absent defaults.
#[test]
fn two_key_witnesses_satisfy_the_whole_condition_in_either_order() {
    let n = "any p in arg_keys(Ts) { n == p }";
    let m = "any q in arg_keys(Ts) { m == q }";
    for (first, second) in [(n, m), (m, n)] {
        let cases = [(" = 1", " = 0"), (" = 0", " = 1"), (" = 0", ""), ("", "")];
        let source = cases
            .into_iter()
            .enumerate()
            .map(|(i, (a, b))| {
                format!(
                    "const fn first{i}<const n: i64{a}, const m: i64{b}, ...Ts>(xs: ...Ts) -> i64 \
                     requires {first} && {second} && !(n == 0 && m == 0) && !(m == 1) => n\n\
                     const fn key{i}() -> i64 => first{i}(7, 8)\n"
                )
            })
            .collect::<String>();
        check_key_calls(&source, cases.len(), &[1, 0]);
    }
}

/// GEN-3c.3: inspect the selected arguments, then remove the only
/// satisfying key and check that each call rejects.
fn check_key_calls(source: &str, calls: usize, expected: &[i64]) {
    let checked = module(source);
    assert!(checked.findings.is_empty(), "{source}: {}", checked.report);
    for i in 0..calls {
        let caller = body(&checked, &format!("key{i}"));
        let values = constant_arguments(&checked, caller, &format!("first{i}"));
        assert_eq!(values.len(), expected.len(), "{source}: {values:?}");
        for (value, &wanted) in values.iter().zip(expected) {
            assert!(
                matches!(value, ConstantValue::Int(n) if *n == wanted),
                "{source}: {values:?}"
            );
        }
    }
    let rejected = module(&source.replace("7, 8", "7"));
    assert_eq!(rejected.findings.len(), calls, "{}", rejected.report);
    for finding in &rejected.findings {
        assert_eq!(
            finding.code, "constraint/requires.unmet",
            "{source}: {}",
            rejected.report
        );
    }
}

/// GEN-8d, GEN-10b: the argument pack has one entry whose type is
/// unknown until wrap is selected in each instance.
#[test]
fn a_pack_entry_can_wait_for_a_deferred_operator() {
    check_instances(&format!(
        "{WAITING}const fn g<const law: bool = associative(op), const k: bool, ...Ts>(\
            op: const fn(i64, i64) -> i64, b: Box<k>, xs: ...Ts) -> bool \
            requires any U in types(Ts) {{ U == Box<law> }} => law\n\
         const fn outer<T>(op: const fn(i64, i64) -> i64, x: T) -> bool \
            requires T in {{i64, str}} => g(op, wrap(x), wrap(x))\n"
    ));
}

/// GEN-17a, GEN-10b.1: the positional key is already an integer
/// while the entry's type still waits for wrap.
#[test]
fn a_deferred_pack_entry_still_has_a_known_key_type() {
    let source = format!(
        "{WAITING}const fn g<const law: bool = associative(op), const k: bool, const n: str, ...Ts>(\
            op: const fn(i64, i64) -> i64, b: Box<k>, xs: ...Ts) -> bool \
            requires law == (n == \"x\") && any p in arg_keys(Ts) {{ n == p }} => law\n\
         const fn outer<T>(op: const fn(i64, i64) -> i64, x: T) -> bool \
            requires T in {{i64, str}} => g(op, wrap(x), wrap(x))\n"
    );
    let graph = source
        .replace("const fn g<", "fn g<")
        .replace("const fn outer<", "fn outer<");
    for (program, phase) in [(&source, "const "), (&graph, "")] {
        check_unresolved_law(program);
        check_unresolved_law(&program.replace("n == p", "p == (n)"));
        let supplied = program.replace("n: str", "n: i64").replace("\"x\"", "0");
        check_callers(&supplied, phase);
    }
}

/// GEN-13a, GEN-17a: the declared type of n decides whether the
/// positional key can bind it, even though only n occurs in requires.
#[test]
fn a_graph_key_must_fit_every_admitted_value_type() {
    let source = format!(
        "{WAITING}fn g<S, const law: bool = associative(op), const k: bool, const n: S, ...Ts>(\
            op: const fn(i64, i64) -> i64, b: Box<k>, y: S, xs: ...Ts) -> bool \
            requires law == (n == 0) && any p in arg_keys(Ts) {{ n == p }} => law\n\
         fn outer<T, A>(op: const fn(i64, i64) -> i64, x: T, z: A) -> bool \
            requires T in {{i64, str}} && A in {{i64, str}} => g(op, wrap(x), z, wrap(x))\n"
    );
    // GEN-7c.2: without a membership, A still admits str.
    check_unresolved_law(&source.replace(" && A in {i64, str}", ""));
    check_unresolved_law(&source);
    check_unresolved_law(&source.replace("A in {i64, str}", "A in {str}"));
    let supplied = module(&source.replace("A in {i64, str}", "A in {i64}"));
    assert!(supplied.findings.is_empty(), "{}", supplied.report);

    // GEN-8d: S may still be supplied by a call resolved in the instance.
    let pending = source
        .replace("outer<T, A>", "outer<T>")
        .replace("x: T, z: A", "x: T")
        .replace(" && A in {i64, str}", "")
        .replace(", z, wrap(x)", ", number(x), wrap(x)");
    check_callers(
        &format!(
            "operator number<T, R>(x: T) -> R\n\
         impl const fn number(x: i64) -> i64 => x\n\
         impl const fn number(x: str) -> i64 => 1\n{pending}"
        ),
        "",
    );
}

/// GEN-10f.5: the shape of S is known even while k is pending.
#[test]
fn a_field_witness_depends_on_the_equated_shape() {
    let source = format!(
        "{WAITING}const fn g<S, const law: bool = associative(op), const k: bool>(\
            op: const fn(i64, i64) -> i64, b: Box<k>) -> bool \
            requires S == tuple<Box<k>, i64> && any U in field_types(S) {{ law == k }} => law\n\
         const fn outer<T>(op: const fn(i64, i64) -> i64, x: T) -> bool \
            requires T in {{i64, str}} => g(op, wrap(x))\n"
    );
    check_unresolved_law(&source);
    check_unresolved_law(&source.replace("S == tuple<Box<k>, i64>", "tuple<Box<k>, i64> == S"));
    check_instances(&source.replace("tuple<Box<k>, i64>", "Box<k>"));
    // GEN-3c: the order of aliases in a chain does not change its shape.
    let chain = source
        .replace("g<S,", "g<S, R,")
        .replace("S == tuple", "S == R && R == tuple");
    check_unresolved_law(&chain);
    check_instances(&chain.replace("tuple<Box<k>, i64>", "Box<k>"));
    let reversed = chain.replace(
        "S == R && R == tuple<Box<k>, i64>",
        "tuple<Box<k>, i64> == R && R == S",
    );
    check_unresolved_law(&reversed);
    check_instances(&reversed.replace("tuple<Box<k>, i64>", "Box<k>"));
}

/// GEN-3c, GEN-18b.5: a second equality must match the shape
/// already forced by the first, even while k waits.
#[test]
fn a_type_pattern_must_match_the_equated_shape() {
    for (parameters, condition) in [
        ("S", "S == tuple<Box<k>, i64> && S == Box<law>"),
        ("S", "S == tuple<Box<k>, i64> && Box<law> == S"),
        (
            "S, R",
            "S == tuple<R, i64> && R == tuple<Box<k>, i64> && S == tuple<Box<law>, i64>",
        ),
    ] {
        let source = format!(
            "{WAITING}const fn g<{parameters}, const law: bool = associative(op), const k: bool>(\
                op: const fn(i64, i64) -> i64, b: Box<k>) -> bool \
                requires {condition} => law\n\
             const fn outer<T>(op: const fn(i64, i64) -> i64, x: T) -> bool \
                requires T in {{i64, str}} => g(op, wrap(x))\n"
        );
        check_unresolved_law(&source);
        check_instances(&source.replace("tuple<Box<k>, i64>", "Box<k>"));
    }
}

/// GEN-10b.2: every alternative has to name the offered generic.
#[test]
fn a_membership_with_a_plain_alternative_cannot_bind_law() {
    let source = format!(
        "{WAITING}struct Row {{ a: i64\nb: tuple<Box<true>, Box<true>> }}\n\
         const fn g<const law: bool = associative(op), const k: bool>(\
            op: const fn(i64, i64) -> i64, b: Box<k>) -> bool \
            requires any U in field_types(Row) {{ U in {{i64, tuple<Box<k>, Box<law>>}} }} => law\n\
         const fn outer<T>(op: const fn(i64, i64) -> i64, x: T) -> bool \
            requires T in {{i64, str}} => g(op, wrap(x))\n"
    );
    check_unresolved_law(&source);
    // The same rule holds in concrete inference even when the first
    // field could match the generic alternative before the plain one.
    let fixed = source
        .replace("wrap(x))", "wrap(1))")
        .replace("a: i64\nb:", "a:");
    check_unresolved_law(&fixed);
}

/// Two pending arguments keep the equality from giving either wrap
/// call a result type before inference.
fn two_pending(condition: &str) -> String {
    format!(
        "{WAITING}struct Row {{ a: i64 }}\n\
         const fn g<const law: bool = associative(op), const k: bool, const m: bool>(\
            op: const fn(i64, i64) -> i64, b: Box<k>, c: Box<m>) -> bool requires {condition} => k\n\
         const fn outer<T>(op: const fn(i64, i64) -> i64, x: T) -> bool \
            requires T in {{i64, str}} => g(op, wrap(x), wrap(x))\n"
    )
}

/// GEN-10b.2: a membership subject must admit the alternative.
#[test]
fn a_membership_cannot_bind_through_a_contradictory_subject() {
    check_unresolved_law(&two_pending(
        "any U in field_types(Row) { tuple<Box<m>, Box<k>, Box<k>> in {tuple<Box<law>, Box<true>, Box<false>>} }",
    ));
}

/// GEN-7c, GEN-18b.5: repeated slots on both sides must agree.
#[test]
fn a_repeated_law_must_match_one_value_beside_pending_inputs() {
    for condition in [
        "tuple<Box<law>, Box<law>, Box<k>, Box<m>> == tuple<Box<k>, Box<m>, Box<true>, Box<false>>",
        "tuple<Box<k>, Box<m>, Box<true>, Box<false>> == tuple<Box<law>, Box<law>, Box<k>, Box<m>>",
        "tuple<Box<law>, Box<k>, Box<m>, Box<false>> == tuple<Box<m>, Box<true>, Box<k>, Box<m>>",
        "tuple<Box<m>, Box<true>, Box<k>, Box<m>> == tuple<Box<law>, Box<k>, Box<m>, Box<false>>",
        "tuple<Box<law>, Box<k>, Box<false>> == tuple<Box<m>, Box<true>, Box<k>>",
        "tuple<Box<law>, Box<true>, Box<false>> == tuple<Box<m>, Box<k>, Box<k>>",
        "tuple<Box<m>, Box<k>, Box<k>> == tuple<Box<law>, Box<true>, Box<false>>",
        "tuple<Box<law>, Box<law>, Box<true>, Box<true>> == tuple<Box<true>, Box<false>, Box<k>, Box<m>>",
        "tuple<Box<true>, Box<false>, Box<k>, Box<m>> == tuple<Box<law>, Box<law>, Box<true>, Box<true>>",
        "tuple<Box<law>, Box<law>, Box<k>, Box<m>> == tuple<Box<true>, Box<false>, Box<true>, Box<true>>",
        "tuple<Box<law>, Box<law>, Box<law>, Box<true>> == tuple<Box<k>, Box<true>, Box<false>, Box<m>>",
    ] {
        check_unresolved_law(&two_pending(condition));
    }
    check_instances(&two_pending(
        "tuple<Box<law>, Box<law>> == tuple<Box<k>, Box<m>>",
    ));
}

/// GEN-7c: a forwarded value inside S cannot hide contradictory
/// evidence for the same law in the remaining positions.
#[test]
fn a_symbolic_first_occurrence_cannot_hide_a_repeated_law_conflict() {
    let source = |condition: &str, domain: &str| {
        format!(
            "{WAITING}const fn g<S, const law: bool = associative(op), const k: bool, const m: bool>(\
            op: const fn(i64, i64) -> i64, b: Box<k>, c: Box<m>, y: S) -> bool \
            requires {condition} => k\n\
         const fn outer<T, const t: bool>(op: const fn(i64, i64) -> i64, x: T, z: Box<t>) -> bool \
            requires T in {{i64, str}}{domain} => g(op, wrap(x), wrap(x), z)\n"
        )
    };
    check_unresolved_law(&source(
        "tuple<Box<law>, Box<law>, Box<law>, Box<true>, Box<true>> == \
         tuple<S, Box<true>, Box<false>, Box<k>, Box<m>>",
        "",
    ));
    // GEN-7c.2: both values of t are admitted unless a condition rules one out.
    for condition in [
        "tuple<Box<law>, Box<law>, Box<k>> == tuple<S, Box<true>, Box<m>>",
        "tuple<S, Box<true>, Box<m>> == tuple<Box<law>, Box<law>, Box<k>>",
    ] {
        check_unresolved_law(&source(condition, ""));
        check_unresolved_law(&source(condition, " && t in {true, false}"));
        let admitted = module(&source(condition, " && t in {true}"));
        assert!(admitted.findings.is_empty(), "{}", admitted.report);
    }
}

/// GEN-7a, GEN-8d: forwarding T alone does not defer the call.
#[test]
fn a_forwarded_type_alone_cannot_defer_an_unstated_law() {
    check_unresolved_law(&format!(
        "{WAITING}const fn g<S, const law: bool = associative(op)>(\
            op: const fn(i64, i64) -> i64, y: S) -> bool requires S == Box<law> => law\n\
         const fn outer<T>(op: const fn(i64, i64) -> i64, x: T) -> bool \
            requires T in {{Box<true>, Box<false>}} => g(op, x)\n"
    ));
}

/// GEN-7c.2, GEN-8d: neither a tuple nor either admitted T can
/// be a Box or give a field that binds the law.
#[test]
fn a_deferred_law_still_checks_the_shape_of_a_forwarded_type() {
    for condition in ["S == Box<law>", "any U in field_types(S) { U == Box<law> }"] {
        for argument in ["(x, 1)", "x"] {
            check_unresolved_law(&format!(
                "{WAITING}const fn g<S, const law: bool = associative(op), const k: bool>(\
                op: const fn(i64, i64) -> i64, b: Box<k>, y: S) -> bool requires {condition} => law\n\
             const fn outer<T>(op: const fn(i64, i64) -> i64, x: T) -> bool \
                requires T in {{i64, str}} => g(op, wrap(x), {argument})\n"
            ));
        }
    }
}

/// GEN-7a, GEN-7c.2: an unrelated wait does not prove that every
/// admitted A will provide a Box for the law.
#[test]
fn an_unrestricted_forwarded_type_cannot_promise_a_box() {
    // GEN-3d: stripping null leaves the same range of non-null types.
    for subject in ["S", "strip_null(S)"] {
        let source = format!(
            "{WAITING}const fn g<S, const law: bool = associative(op), const k: bool>(\
            op: const fn(i64, i64) -> i64, b: Box<k>, y: S) -> bool requires {subject} == Box<law> => law\n\
         const fn outer<T, A>(op: const fn(i64, i64) -> i64, x: T, z: A) -> bool \
            requires T in {{i64, str}} => g(op, wrap(x), z)\n"
        );
        check_unresolved_law(&source);
        let admitted = source.replace("} => g(op,", "} && A in {Box<true>, Box<false>} => g(op,");
        let checked = module(&format!(
            "{admitted}const fn sub(a: i64, b: i64) -> i64 => a - b\n\
         const fn one() -> bool => outer(sub, 1, wrap(1))\n\
         const fn two() -> bool => outer(sub, \"a\", wrap(\"a\"))\n"
        ));
        assert!(checked.findings.is_empty(), "{}", checked.report);
    }
}

/// GEN-7c.2: unrelated forwarded parameters do not enlarge the
/// finite domain needed for the law.
#[test]
fn unrelated_choices_cannot_hide_an_impossible_law() {
    let names: Vec<_> = (0..12).map(|i| format!("A{i}")).collect();
    let types = names.join(", ");
    let choices = names
        .iter()
        .map(|name| format!("{name} in {{i64, str}}"))
        .collect::<Vec<_>>()
        .join(" && ");
    let source = format!(
        "{WAITING}const fn g<S, V, const law: bool = associative(op), const k: bool>(\
            op: const fn(i64, i64) -> i64, b: Box<k>, y: S, z: V) -> bool requires S == Box<law> => law\n\
         const fn outer<T, {types}>(op: const fn(i64, i64) -> i64, x: T, z: tuple<{types}>) -> bool \
            requires T in {{i64, str}} && {choices} => g(op, wrap(x), x, z)\n"
    );
    check_unresolved_law(&source);
    check_unresolved_law(&source.replace("Box<law> =>", "Box<law> && V == V =>"));

    // GEN-7c.2: report exhaustion if the law itself needs the full product.
    let required = source.replace(
        "S == Box<law>",
        &format!(
            "tuple<S, V> == tuple<Box<law>, tuple<{}>>",
            vec!["i64"; names.len()].join(", ")
        ),
    );
    // GEN-17c.3 requires a bound name as the key. A key guard keeps
    // declaration-time admission, unlike a type test (GEN-7j.2).
    let guarded = required
        .replace("const fn outer", "const Key: str = \"a\"\nconst fn outer")
        .replace(
            &format!("outer<T, {types}>"),
            &format!("outer<T, {types}, ...Ps>"),
        )
        .replace(
            &format!("z: tuple<{types}>)"),
            &format!("z: tuple<{types}>, args: ...{{Ps}})"),
        )
        .replace(
            "=> g(op, wrap(x), x, z)",
            "{\nif Key in arg_keys(Ps) { return g(op, wrap(x), x, z) }\nreturn false\n}",
        );
    for program in [&required, &guarded] {
        let checked = module(program);
        assert_eq!(checked.findings.len(), 1, "{program}: {}", checked.report);
        assert_eq!(checked.findings[0].code, "constraint/requires.unmet");
        assert!(
            checked
                .report
                .contains("limit on combinations of stated requirements"),
            "{}",
            checked.report
        );
    }
    let selected = module(&guarded.replace("Key in arg_keys(Ps)", "T is i64"));
    assert!(selected.findings.is_empty(), "{}", selected.report);
}

/// GEN-3c/d, GEN-8d, GEN-10b: when wrap waits for an instance, the
/// argument passed straight through as T also becomes concrete there.
fn check_forwarded_law(
    (generic, parameter): (&str, &str),
    condition: &str,
    cases: [(&str, &str); 2],
) -> String {
    let [(first, a), (second, b)] = cases;
    let source = format!(
        "struct Box<const b: bool> {{ x: i64 }}\n\
         struct RowA {{ tag: Box<true> }}\n\
         struct RowB {{ tag: Box<false> }}\n\
         operator wrap<T, R>(x: T) -> R\n\
         impl const fn wrap(x: {first}) -> Box<true> => Box<true>(x: 1)\n\
         impl const fn wrap(x: {second}) -> Box<false> => Box<false>(x: 2)\n\
         const fn g<const law: bool = associative(op), const k: bool, {generic}>(\
            op: const fn(i64, i64) -> i64, b: Box<k>, y: {parameter}) -> bool requires {condition} => law\n\
         const fn outer<T>(op: const fn(i64, i64) -> i64, x: T) -> bool \
            requires T in {{{first}, {second}}} => g(op, wrap(x), x)\n\
         const fn sub(a: i64, b: i64) -> i64 => a - b\n\
         const fn one() -> bool => outer<{first}>(sub, {a})\n\
         const fn two() -> bool => outer<{second}>(sub, {b})\n"
    );
    let checked = module(&source);
    assert!(checked.findings.is_empty(), "{source}: {}", checked.report);
    source
}

/// GEN-3d: strip_null reads the forwarded type in each instance.
#[test]
fn a_deferred_law_can_wait_for_a_forwarded_strip() {
    check_forwarded_law(
        ("S", "S"),
        "tuple<Box<law>, strip_null(S)> == tuple<Box<true>, i64>",
        [("i64", "1"), ("i64?", "null")],
    );
}

/// GEN-3c: match the forwarded type after the instance resolves it.
#[test]
fn a_deferred_law_can_wait_for_a_forwarded_type() {
    let source = check_forwarded_law(
        ("S", "S"),
        "S == Box<law>",
        [
            ("Box<true>", "Box<true>(x: 1)"),
            ("Box<false>", "Box<false>(x: 2)"),
        ],
    );
    // GEN-7c.2: the third type cannot supply a Box, but is excluded.
    let excluded = source
        .replace(
            "const fn g<",
            "impl const fn wrap(x: i64) -> Box<true> => Box<true>(x: 3)\nconst fn g<",
        )
        .replace("} => g(op,", ", i64} && !(T == i64) => g(op,");
    let checked = module(&excluded);
    assert!(
        checked.findings.is_empty(),
        "{excluded}: {}",
        checked.report
    );

    // GEN-7c.2: an input read only by the caller's condition can
    // still exclude a trial. Both choices of W rule out T == i64.
    let dependent = excluded
        .replace("outer<T>", "outer<T, W>")
        .replace("x: T) -> bool", "x: T, w: W) -> bool")
        .replace(
            "!(T == i64)",
            "W in {str, bool} && (!(T == i64) || W == i64)",
        )
        .replace(
            "outer<Box<true>>(sub, Box<true>(x: 1))",
            "outer<Box<true>, str>(sub, Box<true>(x: 1), \"a\")",
        )
        .replace(
            "outer<Box<false>>(sub, Box<false>(x: 2))",
            "outer<Box<false>, bool>(sub, Box<false>(x: 2), true)",
        );
    let checked = module(&dependent);
    assert!(
        checked.findings.is_empty(),
        "{dependent}: {}",
        checked.report
    );
    // When W can be i64, the previously excluded trial must be checked.
    let uncalled = dependent.split_once("const fn sub").unwrap().0;
    check_unresolved_law(&uncalled.replace("W in {str, bool}", "W in {str, bool, i64}"));
}

/// GEN-8d, GEN-10b: a fixed length does not settle the type of the
/// forwarded entry, whether read by type or by key.
#[test]
fn a_deferred_law_can_wait_for_a_forwarded_pack_entry() {
    for condition in [
        "any U in types(Ts) { U == Box<law> }",
        "any key in arg_keys(Ts) { Ts[key] == Box<law> }",
    ] {
        check_forwarded_law(
            ("...Ts", "...Ts"),
            condition,
            [
                ("Box<true>", "Box<true>(x: 1)"),
                ("Box<false>", "Box<false>(x: 2)"),
            ],
        );
    }
}

/// GEN-10b: the forwarded type supplies the view in each instance.
#[test]
fn a_deferred_law_can_wait_for_forwarded_fields() {
    check_forwarded_law(
        ("S", "S"),
        "any U in field_types(S) { U == Box<law> }",
        [
            ("RowA", "RowA(tag: Box<true>(x: 1))"),
            ("RowB", "RowB(tag: Box<false>(x: 2))"),
        ],
    );
}

/// GEN-3c/d, GEN-8d: strip_null cannot bind S. Once the instance
/// supplies S, both wrap results strip to i64 and law binds to true.
#[test]
fn a_law_can_wait_for_a_strip_in_the_same_pattern() {
    check_instances(
        "struct Box<const b: bool> { x: i64 }\n\
         operator wrap<T, R>(x: T) -> R\n\
         impl const fn wrap(x: i64) -> i64 => x\n\
         impl const fn wrap(x: str) -> i64? => null\n\
         const fn g<S, const law: bool = associative(op)>(\
            op: const fn(i64, i64) -> i64, b: S) -> bool \
            requires tuple<Box<law>, strip_null(S)> == tuple<Box<true>, i64> => law\n\
         const fn outer<T>(op: const fn(i64, i64) -> i64, x: T) -> bool \
            requires T in {i64, str} => g(op, wrap(x))\n",
    );
}

/// GEN-3c, GEN-7c, GEN-18b.5: an unrelated wait for k cannot change
/// the known i64 into a Box, or give it a field that supplies the law.
#[test]
fn a_fixed_incompatible_type_cannot_supply_an_unstated_law() {
    for condition in [
        "S == Box<law>",
        "Box<law> == S",
        "S == tuple<Box<law>, Box<k>>",
        "tuple<Box<law>, S> == tuple<Box<k>, str>",
        "tuple<Box<k>, str> == tuple<Box<law>, S>",
        "tuple<Box<law>, strip_null(S)> == tuple<Box<k>, str>",
        "any U in field_types(Row) { U == tuple<Box<law>, Box<k>> }",
        "any U in field_types(S) { U == Box<law> }",
        "any U in field_types(S) { law == k }",
    ] {
        let source = format!(
            "{WAITING}struct Row {{ a: tuple<Box<true>, str> }}\n\
             const fn g<S, const law: bool = associative(op), const k: bool>(\
                op: const fn(i64, i64) -> i64, b: Box<k>, y: S) -> bool requires {condition} => k\n\
             const fn outer<T>(op: const fn(i64, i64) -> i64, x: T) -> bool \
                requires T in {{i64, str}} => g(op, wrap(x), 1)\n"
        );
        check_unresolved_law(&source);
    }
}

/// GEN-7a, GEN-8, GEN-18b condition 5: what a later argument cannot
/// settle in an uncalled generic body is reported there (#3187).
fn waiting_default(default: &str, requires: &str, argument: &str) -> String {
    format!(
        "{WAITING}const fn f<const m: bool, const law: bool = associative(op), \
            const k: bool = {default}>(op: const fn(i64, i64) -> i64, b: Box<{argument}>) \
            -> i64{requires} => 1\n\
         const fn outer<T>(op: const fn(i64, i64) -> i64, x: T) -> i64 \
            requires T in {{i64, str}} => f(op, wrap(x))\n"
    )
}

/// GEN-2d.2, GEN-8d, GEN-18b.5: an independent default for k is taken
/// together with law's default. Only an earlier binding can supply law.
#[test]
fn an_equality_cannot_replace_a_law_with_a_sibling_default() {
    let default = "if m { true } else { false }";
    let source = waiting_default(default, " requires law == k", "m");
    let checked = module(&source);
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "type/generic.unresolved");
    assert!(
        checked.report.contains("leaves `law` unresolved"),
        "{}",
        checked.report
    );

    // Giving k directly or through the argument binds law before defaults.
    for (given, from_text) in [
        (
            source.replace("f(op,", "f{k: true}(op,"),
            [false, true, true],
        ),
        (
            waiting_default(default, " requires law == k", "k").replace("f(op,", "f{m: true}(op,"),
            [true, false, false],
        ),
    ] {
        let checked = module(&format!(
            "{given}const fn sub(a: i64, b: i64) -> i64 => a - b\n\
             const fn from_int() -> i64 => outer(sub, 1)\n\
             const fn from_text() -> i64 => outer(sub, \"a\")\n"
        ));
        assert!(checked.findings.is_empty(), "{given}: {}", checked.report);
        for (caller, expected) in [("from_int", [true; 3]), ("from_text", from_text)] {
            let instance = instance_called_by(&checked, body(&checked, caller));
            assert_eq!(flags(&checked, &instance, "f"), expected, "{given}");
        }
    }
}

/// GEN-2d.2: a pending input can supply a value, while an empty list
/// needs its place to supply the size.
#[test]
fn pending_value_inference_preserves_contextual_defaults() {
    let checked = module(concat!(
        "struct Box<const flag: bool> { x: i64 }\n",
        "operator wrap<T, R>(x: T) -> R\n",
        "impl const fn wrap(x: i64) -> Box<true> => Box<true>(x: x)\n",
        "impl const fn wrap(x: str) -> Box<false> => Box<false>(x: 2)\n",
        "const fn flag<const b: bool = true>(x: Box<b>) -> bool => b\n",
        "const fn pending<T>(x: T) -> bool requires T in {i64, str} => flag(wrap(x))\n",
        "fn size<const n: i64 = 0>(xs: list<i64, n>) -> i64 => n\n",
        "fn contextual<T>(x: T) -> i64 => size([])\n",
        "const fn from_integer() -> bool => pending(1)\n",
        "const fn from_string() -> bool => pending(\"value\")\n",
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    for (caller, expected) in [("from_integer", true), ("from_string", false)] {
        let instance = instance_called_by(&checked, body(&checked, caller));
        assert_eq!(flags(&checked, &instance, "flag"), [expected], "{caller}");
    }
}

/// GEN-2d.3, GEN-8, GEN-18b.5: knowing m cannot break either cycle.
/// A blocked default that reads law also lacks a value before it is taken.
#[test]
fn a_law_and_a_cyclic_or_blocked_default_are_both_unresolved() {
    for (default, requires) in [
        ("if m { law } else { !law }", " requires law == k"),
        ("if m { k } else { !k }", " requires law == k"),
        ("(m == law)", ""),
    ] {
        let source = waiting_default(default, requires, "m");
        let checked = module(&source);
        assert_eq!(checked.findings.len(), 1, "{source}: {}", checked.report);
        assert_eq!(checked.findings[0].code, "type/generic.unresolved");
        assert!(
            checked.report.contains("leaves `law`, `k` unresolved"),
            "{source}: {}",
            checked.report
        );
    }
}

/// GEN-2d.2, GEN-3c.2: membership, negation and a self-comparison
/// only read m. Its default rules out the first key for n.
#[test]
fn a_filter_only_reads_the_sibling_default() {
    let offer = "any p in arg_keys(Ts) { n == p } && !(n == 0 && m == 1)";
    for test in ["m in {q}", "!(q == m)", "m == m"] {
        let filter = format!("any q in arg_keys(Ts) {{ {test} }}");
        for condition in [
            format!("{offer} && {filter}"),
            format!("{filter} && {offer}"),
        ] {
            let source = format!(
                "const fn first0<const n: i64, const m: i64 = 1, ...Ts>(xs: ...Ts) -> i64 \
                 requires {condition} => n\n\
                 const fn key0() -> i64 => first0(7, 8)\n"
            );
            check_key_calls(&source, 1, &[1, 1]);
            let explicit = module(&source.replace("first0(7", "first0<1>(7"));
            assert!(explicit.findings.is_empty(), "{}", explicit.report);
        }
    }
}

/// GEN-3c.3: the only key is refuted, even with an independent
/// positive category test that offers no binding.
#[test]
fn an_independent_category_does_not_hide_a_refuted_key() {
    let checked = module(
        "struct Tag { v: i64 }\n\
         const fn first<const n: i64, ...Ts>(xs: ...Ts) -> i64 \
         requires any p in arg_keys(Ts) { n == p } && !(n == 0) \
               && any T in types(Ts) { T in struct } => n\n\
         const fn key(tag: Tag) -> i64 => first(tag)\n",
    );
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "constraint/requires.unmet");
}

/// GEN-3c.3: a membership with a plain alternative only tests A.
/// It cannot turn a refuted witness into an unresolved generic.
#[test]
fn a_plain_alternative_preserves_a_complete_refutation() {
    for test in [
        "any Y in types(Ts) { Y in {i64, A} }",
        "any Y in types(Ts) { Y in {i64, list<strip_null(A)>} }",
    ] {
        let bind = "any X in types(Ts) { X == A }";
        for (a, b) in [(test, bind), (bind, test)] {
            let checked = module(&format!(
                "const fn pick<A, ...Ts>(xs: ...Ts) -> i64 requires {a} && {b} && !(A == i64) => 1\n\
                 const fn key() -> i64 => pick(7)\n"
            ));
            assert_eq!(checked.findings.len(), 1, "{}", checked.report);
            assert_eq!(checked.findings[0].code, "constraint/requires.unmet");
        }
    }
}

/// GEN-3c.3: an aggregate equality waits for the reference inside it.
#[test]
fn aggregate_witnesses_wait_for_their_elements() {
    for (ty, value, expected) in [
        (
            "list<i64>",
            "[n]",
            ConstantValue::List(vec![ConstantValue::Int(1)]),
        ),
        (
            "tuple<i64, i64>",
            "(n, 1)",
            ConstantValue::Tuple(vec![ConstantValue::Int(1); 2]),
        ),
    ] {
        let aggregate = format!("xs == {value}");
        for (a, b) in [
            (aggregate.as_str(), "n == 1"),
            ("n == 1", aggregate.as_str()),
        ] {
            let checked = module(&format!(
                "const fn pick<const xs: {ty}, const n: i64>() -> i64 \
                 requires {a} && {b} => 1\n\
                 const fn key() -> i64 => pick()\n"
            ));
            assert!(checked.findings.is_empty(), "{}", checked.report);
            let values = constant_arguments(&checked, body(&checked, "key"), "pick");
            assert!(
                matches!(values.as_slice(),
                [xs, ConstantValue::Int(1)] if xs.same(&expected) == Some(true)),
                "{values:?}"
            );
        }
    }
}

/// GEN-3c.3, GEN-10b.1: a partial key offer must leave the earlier
/// key available when a plain equality can settle its condition.
#[test]
fn a_partial_key_leaves_the_zero_equality_available() {
    let tuple = "any T in types(Ts) { T == tuple<A, Scaled<f>> }";
    let key = "any p in arg_keys(Ts) { accepted == (p == 0 && flag) }";
    for (a, b) in [(tuple, key), (key, tuple)] {
        let checked = module(&format!(
            "struct Scaled<const k: f64> {{ value: f64 }}\n\
             const fn pick<A, const f: f64, const flag: bool, const accepted: bool, ...Ts>(xs: ...Ts) -> f64 \
             requires f == 0.0 && flag == (f == 0.0) && {a} && {b} && accepted => f\n\
             const fn key(y: tuple<i64, Scaled<0.0>>, z: i64) -> f64 => pick(y, z)\n"
        ));
        assert!(checked.findings.is_empty(), "{}", checked.report);
        let values = constant_arguments(&checked, body(&checked, "key"), "pick");
        assert!(
            matches!(
                values.as_slice(),
                [
                    ConstantValue::Float(0.0),
                    ConstantValue::Bool(true),
                    ConstantValue::Bool(true)
                ]
            ),
            "{values:?}"
        );
    }
}

/// GEN-3c.3, GEN-10b.1,5: the first tuple wins both rankings even
/// when the list offers a different size before f is settled.
#[test]
fn a_partial_membership_keeps_the_first_tuple() {
    let tuple = "any T in types(Ts) { T == tuple<Size<n>, Scaled<f>> }";
    let member = "any U in types(Ts) { U in {list<Size<n>>, tuple<Size<n>, Scaled<f>>} }";
    for (a, b) in [(tuple, member), (member, tuple)] {
        let checked = module(&format!(
            "struct Size<const n: i64> {{ v: i64 }}\n\
             struct Scaled<const k: f64> {{ value: f64 }}\n\
             const fn pick<const n: i64, const f: f64, ...Ts>(xs: ...Ts) -> i64 \
             requires {a} && {b} && f == 0.0 => n\n\
             const fn both(y: tuple<Size<1>, Scaled<0.0>>, z: list<Size<2>>, w: tuple<Size<2>, Scaled<0.0>>) -> i64 => pick(y, z, w)\n\
             const fn only(y: tuple<Size<1>, Scaled<0.0>>, z: list<Size<2>>) -> i64 => pick(y, z)\n"
        ));
        for name in ["both", "only"] {
            let values = constant_arguments(&checked, body(&checked, name), "pick");
            assert!(
                matches!(
                    values.as_slice(),
                    [ConstantValue::Int(1), ConstantValue::Float(0.0)]
                ),
                "{values:?}"
            );
        }
        assert!(checked.findings.is_empty(), "{}", checked.report);
    }
}

/// GEN-3c.2–3: a short-circuit read of flag cannot bind it or hide
/// the complete refutation of the only flag offered by q.
#[test]
fn a_quantified_value_read_preserves_a_complete_refutation() {
    let bind = "any q in arg_keys(Ts) { flag == (q == 2) }";
    let mut failures = Vec::new();
    for key in [0, 2] {
        let read = format!("any p in arg_keys(Ts) {{ accepted == (p == {key} || flag) }}");
        for fixed in ["accepted == true && ", "accepted == false && ", ""] {
            for (a, b) in [(read.as_str(), bind), (bind, read.as_str())] {
                let checked = module(&format!(
                    "const fn pick<const accepted: bool, const flag: bool, ...Ts>(xs: ...Ts) -> i64 \
                     requires {fixed}{a} && {b} && !(flag == false) => 1\n\
                     const fn key() -> i64 => pick(7, 8)\n"
                ));
                if checked.findings.len() != 1
                    || checked.findings[0].code != "constraint/requires.unmet"
                {
                    failures.push(format!("{fixed}{a} && {b}: {}", checked.report));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// GEN-3c.4, UNIT-13: the value predicate accepts both zeros. The
/// selected type witness keeps the sign of the first constant.
#[test]
fn equal_zeros_keep_the_first_type_witness() {
    let mut source = String::from("struct Scaled<const k: f64> { value: f64 }\n");
    let mut cases = Vec::new();
    let bind = "any T in types(Ts) { T == Scaled<f> }";
    let literals = ["f == 0.0", "f == -0.0"];
    let quantified = literals
        .into_iter()
        .chain(["f == f + 0.0"])
        .map(|test| format!("any p in arg_keys(Ts) {{ {test} }}"));
    for test in literals.map(String::from).into_iter().chain(quantified) {
        for (a, b) in [(bind, test.as_str()), (test.as_str(), bind)] {
            let pick = format!("pick{}", cases.len());
            source.push_str(&format!(
                "const fn {pick}<const f: f64, ...Ts>(xs: ...Ts) -> i64 requires {a} && {b} => 1\n"
            ));
            for (args, expected) in [("x, y", -0.0_f64), ("x", -0.0), ("y, x", 0.0), ("y", 0.0)] {
                let caller = format!("key{}", cases.len());
                source.push_str(&format!(
                    "const fn {caller}(x: Scaled<-0.0>, y: Scaled<0.0>) -> i64 => {pick}({args})\n"
                ));
                cases.push((caller, pick.clone(), expected));
            }
        }
    }
    // GEN-2d.2, GEN-3c.3: the tuple needs one of its two slots
    // before it can bind the other. A default must not choose the sign.
    let pair = "any T in types(Ts) { T == tuple<A, Scaled<f>> }";
    let zero = "f == 0.0";
    for (a, b) in [(pair, zero), (zero, pair)] {
        for (default, extra, args, sibling, expected) in [
            ("", "", "y", "", 0.0),
            (" = -0.0", ", x: tuple<str, Scaled<-0.0>>", "y, x", "", 0.0),
            // If another witness supplies A, the tuple can bind f directly.
            (
                "",
                ", x: tuple<str, Scaled<-0.0>>, z: list<str>",
                "y, x, z",
                " && any U in types(Ts) { U == list<A> }",
                -0.0,
            ),
        ] {
            let pick = format!("pick{}", cases.len());
            let caller = format!("key{}", cases.len());
            source.push_str(&format!(
                "const fn {pick}<A, const f: f64{default}, ...Ts>(xs: ...Ts) -> f64 \
                 requires {a} && {b}{sibling} => f\n\
                 const fn {caller}(y: tuple<i64, Scaled<0.0>>{extra}) -> f64 => {pick}({args})\n"
            ));
            cases.push((caller, pick, expected));
        }
    }
    let checked = module(&source);
    assert!(checked.findings.is_empty(), "{}", checked.report);
    for (caller, pick, expected) in cases {
        let values = constant_arguments(&checked, body(&checked, &caller), &pick);
        assert!(
            matches!(values.as_slice(), [ConstantValue::Float(f)] if f.to_bits() == expected.to_bits()),
            "{caller} expected {expected:?}, got {values:?}"
        );
    }
}

/// GEN-2d.2, GEN-3c.3, GEN-10b.1–3: a computed extent reads m.
/// Only a matching string list in the membership can supply it.
#[test]
fn a_computed_extent_does_not_reserve_a_default() {
    let keys = "any p in arg_keys(Ts) { n == p } && !(n == 0 && m == 1)";
    let equality = "any T in types(Ts) { T == list<i64, m + 1> }";
    let member = "any T in types(Ts) { T in {list<i64, m + 1>, list<str, m>} }";
    for test in [equality, member] {
        for (a, b) in [(keys, test), (test, keys)] {
            let mut source = format!(
                "const fn first<const n: i64, const m: i64 = 1, ...Ts>(xs: ...Ts) -> i64 \
                 requires {a} && {b} => n\n\
                 const fn key(xs: list<i64, 2>) -> i64 => first(xs, 8)\n"
            );
            let mut cases = vec![("key", 1, 1)];
            if test == member {
                source.push_str(
                    "const fn bound(xs: list<i64, 2>, ys: list<str, 3>) -> i64 => first(xs, ys)\n",
                );
                cases.push(("bound", 0, 3));
            }
            let checked = module(&source);
            assert!(checked.findings.is_empty(), "{source}: {}", checked.report);
            for (name, n, m) in cases {
                let values = constant_arguments(&checked, body(&checked, name), "first");
                assert!(
                    matches!(
                        values.as_slice(),
                        [ConstantValue::Int(x), ConstantValue::Int(y)] if (*x, *y) == (n, m)
                    ),
                    "{source}: {name}: {values:?}"
                );
            }
        }
    }
}

/// GEN-3c.3–4, GEN-10b.1, UNIT-13: settling g first lets the first
/// tuple supply negative zero for f. Both equality orders must try it.
#[test]
fn either_zero_equality_can_unlock_the_first_tuple() {
    for zeros in ["f == 0.0 && g == 0.0", "g == 0.0 && f == 0.0"] {
        let checked = module(&format!(
            "struct Scaled<const k: f64> {{ value: f64 }}\n\
             const fn pick<const f: f64, const g: f64, ...Ts>(xs: ...Ts) -> f64 \
             requires any T in types(Ts) {{ T == tuple<Scaled<f>, Scaled<g>> }} \
                   && {zeros} => f\n\
             const fn key(x: tuple<Scaled<-0.0>, Scaled<0.0>>, \
                          y: tuple<Scaled<0.0>, Scaled<0.0>>) -> f64 => pick(x, y)\n"
        ));
        assert!(checked.findings.is_empty(), "{}", checked.report);
        let values = constant_arguments(&checked, body(&checked, "key"), "pick");
        assert!(
            matches!(
                values.as_slice(),
                [ConstantValue::Float(f), ConstantValue::Float(g)]
                    if f.to_bits() == (-0.0_f64).to_bits() && g.to_bits() == 0.0_f64.to_bits()
            ),
            "{zeros}: {values:?}"
        );
    }
}

/// GEN-2d.2, GEN-3c.3, GEN-10b.1–3: once a defaults, Pair can
/// supply m only from a matching entry. Otherwise m defaults and rules out n = 0.
#[test]
fn membership_uses_sibling_defaults_when_ranking_witnesses() {
    let checked = module(
        "struct Pair<const A: i64, const M: i64> { x: i64 }
const fn first<const n: i64, const a: i64 = 9, const m: i64 = 1, ...Ts>(xs: ...Ts) -> i64
    requires any p in arg_keys(Ts) { n == p }
          && !(n == 0 && m == 1)
          && any T in types(Ts) { T in {list<i64, m + 1>, Pair<a, m>} }
    => n
const fn key(xs: list<i64, 2>) -> i64 => first(xs, 8)
",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    let values = constant_arguments(&checked, body(&checked, "key"), "first");
    assert!(
        matches!(
            values.as_slice(),
            [
                ConstantValue::Int(1),
                ConstantValue::Int(9),
                ConstantValue::Int(1)
            ]
        ),
        "{values:?}"
    );
}
