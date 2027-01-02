//! The analyser against the Boolean symbols as calls of their operators,
//! their configuration, and the reads `x.name` and `x[k]` that no
//! candidate of a program replaces. Each test cites the rule.
//!
//! A finding is written `file:line:column category/code rule`.

use crate::common;

use common::module;

/// No lines.
const NONE: [&str; 0] = [];

/// Checks one source and compares its summary. A candidate that ties with
/// core's ties in core's own bodies too, which is left out here.
#[track_caller]
fn reports(source: &str, expected: &[&str]) {
    let checked = module(source);
    let found: Vec<String> = checked
        .summary()
        .iter()
        .filter(|line| !line.starts_with("<core>"))
        .map(ToString::to_string)
        .collect();
    assert_eq!(found, expected, "{}", checked.report);
}

/// The findings of one source without their places and rules.
fn codes(source: &str) -> Vec<String> {
    module(source)
        .summary()
        .iter()
        .map(|line| line.split(' ').nth(1).expect("a code").to_string())
        .collect()
}

/// EXPR-6: "`!x`, `a && b` and `a || b` are calls of `not_`, `and_` and
/// `or_`". GEN-5: a program's candidate as good as core's makes the symbol
/// ambiguous in a value function, a handler and a constant, as it does the
/// named call (#1279).
#[test]
fn a_boolean_symbol_reports_the_tie_of_its_candidates() {
    reports(
        concat!(
            "impl const fn and_(lhs: bool, rhs: bool) -> bool => false\n",
            "impl const fn or_(lhs: bool, rhs: bool) -> bool => false\n",
            "impl const fn not_(value: bool) -> bool => false\n",
            "const fn both(a: bool, b: bool) -> bool => a && b\n",
            "const fn either(a: bool, b: bool) -> bool => a || b\n",
            "const fn negated(a: bool) -> bool => !a\n",
            "const fn named(a: bool, b: bool) -> bool => and_(a, b)\n",
            "fn body(a: bool, b: bool) -> bool { when modified(a) && valid(b) { return a && b } }\n",
            "const FIXED: bool = true && false\n",
        ),
        &[
            "m.hgl:2:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:3:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:4:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:5:46 operator/operator.ambiguous GEN-5",
            "m.hgl:6:48 operator/operator.ambiguous GEN-5",
            "m.hgl:7:38 operator/operator.ambiguous GEN-5",
            "m.hgl:8:45 operator/operator.ambiguous GEN-5",
            "m.hgl:9:77 operator/operator.ambiguous GEN-5",
            "m.hgl:10:26 operator/operator.ambiguous GEN-5",
        ],
    );
}

/// EXPR-20: "three or more operands joined by `&&` alone" are one call of
/// `all_`, and by `||` of `any_`: a tie of those is the chain's (#1279).
#[test]
fn a_chain_reports_the_tie_of_its_own_operator() {
    reports(
        concat!(
            "impl const fn all_(values: ...bool) -> bool => false\n",
            "impl const fn any_(values: ...bool) -> bool => false\n",
            "const fn three(a: bool, b: bool, c: bool) -> bool => a && b && c\n",
            "const fn some(a: bool, b: bool, c: bool) -> bool => a || b || c\n",
            "const fn two(a: bool, b: bool) -> bool => a && b\n",
            "const fn grouped(a: bool, b: bool, c: bool) -> bool => (a && b) && c\n",
        ),
        &[
            "m.hgl:2:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:3:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:4:61 operator/operator.ambiguous GEN-5",
            "m.hgl:5:60 operator/operator.ambiguous GEN-5",
        ],
    );
}

/// EXPR-6, EXPR-21: with core's candidates alone the symbols keep their
/// short circuit, and a guard before them its fact. TIME-3: `&&` of a
/// `when` header joins its forms, and is no call.
#[test]
fn a_boolean_symbol_keeps_its_short_circuit_and_its_facts() {
    reports(
        concat!(
            "const fn guard(items: list<i64>) -> bool => items != [] && items[0] > 0\n",
            "const fn present(value: i64?) -> bool => value != null && value > 0\n",
            "const NEVER: bool = false && (1 // 0 == 0)\n",
            "fn wired(const a: bool, const b: bool) -> bool => a && b\n",
        ),
        &NONE,
    );
    reports(
        concat!(
            "impl const fn and_(lhs: bool, rhs: bool) -> bool => false\n",
            "fn sum(a: i64, b: i64) -> i64 { when modified(a) && valid(b) { return a + b } }\n",
        ),
        &["m.hgl:2:15 warning/operator.candidates_tie GEN-6"],
    );
}

/// GEN-5: the operands of a symbol are read a fixed number of times, not
/// twice for each symbol around them: a deep nest stays cheap.
#[test]
fn nested_symbols_are_not_read_again_at_each_level() {
    let mut nest = String::from("a");
    for level in 0..24 {
        nest = if level % 2 == 0 {
            format!("(!{nest} && b)")
        } else {
            format!("({nest} || !b)")
        };
    }
    // The stack the compiler gives the analyser, for the nesting it admits.
    std::thread::Builder::new()
        .stack_size(hgl_analyser::stack_size(hgl_parser::Limits::default()))
        .spawn(move || {
            reports(
                &format!("const fn deep(a: bool, b: bool) -> bool => {nest}\n"),
                &NONE,
            );
        })
        .expect("the thread starts")
        .join()
        .expect("the nest is checked");
}

/// EXPR-10, EXPR-13: a Boolean symbol's configuration is read against its
/// operator's options, in value code, a graph and a handler (#1280).
#[test]
fn an_unknown_option_of_a_boolean_symbol_is_rejected() {
    reports(
        concat!(
            "const fn both(a: bool, b: bool) -> bool => a &&{nope: true} b\n",
            "const fn either(a: bool, b: bool) -> bool => a ||{nope: true} b\n",
            "const fn negated(a: bool) -> bool => !{nope: true} a\n",
            "const fn chain(a: bool, b: bool, c: bool) -> bool => a &&{nope: true} b && c\n",
            "fn wired(a: bool, b: bool) -> bool => a &&{nope: true} b\n",
            "fn flipped(a: bool) -> bool => !{nope: true} a\n",
            "fn body(a: bool, b: bool) -> bool { when modified(a) && valid(b) { return a &&{nope: true} b } }\n",
        ),
        &[
            "m.hgl:2:49 name/argument.unknown EXPR-10",
            "m.hgl:3:51 name/argument.unknown EXPR-10",
            "m.hgl:4:40 name/argument.unknown EXPR-10",
            "m.hgl:5:59 name/argument.unknown EXPR-10",
            "m.hgl:6:44 name/argument.unknown EXPR-10",
            "m.hgl:7:34 name/argument.unknown EXPR-10",
            "m.hgl:8:80 name/argument.unknown EXPR-10",
        ],
    );
}

/// EXPR-10, EXPR-13: a declared option selects its candidate, and a wrong
/// one reports what the named call's does (#1280).
#[test]
fn a_boolean_symbols_option_is_the_named_calls() {
    const STRICT: &str =
        "impl const fn and_{strict: bool}(lhs: bool, rhs: bool) -> bool => false\n";
    reports(
        &format!(
            "{STRICT}{}",
            concat!(
                "const fn both(a: bool, b: bool) -> bool => a &&{strict: true} b\n",
                "fn wired(a: bool, b: bool) -> bool => a &&{strict: true} b\n",
            )
        ),
        &NONE,
    );
    for (symbol, named, tail) in [
        ("a &&{nope: true} b", "and_{nope: true}(a, b)", "nope"),
        ("a &&{strict: 1} b", "and_{strict: 1}(a, b)", "type"),
        (
            "a &&{strict: true, strict: false} b",
            "and_{strict: true, strict: false}(a, b)",
            "twice",
        ),
    ] {
        let codes = |body: &str| {
            codes(&format!(
                "{STRICT}const fn f(a: bool, b: bool) -> bool => {body}\n"
            ))
        };
        let found = codes(symbol);
        assert!(!found.is_empty(), "{tail}");
        assert_eq!(found, codes(named), "{tail}");
    }
}

/// GEN-38: "a candidate of `getitem_` or `setitem_` for a list, a
/// dictionary or a tuple is rejected", and GEN-19e: for the `T?` or the
/// `result` of one (#1610, #1620).
#[test]
fn a_candidate_for_brackets_the_language_reads_is_rejected() {
    reports(
        concat!(
            "struct Row { price: i64 }\n",
            "impl const fn getitem_(container: list<Row>, key: i64) -> Row => Row(price: 1)\n",
            "impl const fn getitem_<T>(container: list<T>, key: str) -> T => container[0]\n",
            "impl const fn getitem_(container: list<f64, 3>, key: i64) -> f64 => 0.0\n",
            "impl const fn getitem_<K, V>(container: dict<K, V>, key: K) -> V => container[key]\n",
            "impl const fn getitem_(container: tuple<i64, str>, key: i64) -> i64 => 1\n",
            "impl const fn getitem_(container: result<list<Row>, error>, key: i64) -> Row => Row(price: 1)\n",
            "impl const fn getitem_(container: list<Row>?, key: i64?) -> Row => Row(price: 1)\n",
            "impl fn getitem_(container: list<i64>, key: i64) -> i64 => container[0]\n",
        ),
        &[
            "m.hgl:3:35 operator/impl.index GEN-38",
            "m.hgl:4:38 operator/impl.index GEN-38",
            "m.hgl:5:35 operator/impl.index GEN-38",
            "m.hgl:6:41 operator/impl.index GEN-38",
            "m.hgl:7:35 operator/impl.index GEN-38",
            "m.hgl:8:35 operator/impl.index GEN-38",
            "m.hgl:9:35 operator/impl.index GEN-38",
            "m.hgl:10:29 operator/impl.index GEN-38",
        ],
    );
}

/// GEN-37: a candidate of `getattr_` for a struct, an error, a native type
/// or a date or clock type is rejected, and GEN-19e: for the `T?` or the
/// `result` of one (#1582, #1620).
#[test]
fn a_candidate_for_members_the_language_reads_is_rejected() {
    reports(
        concat!(
            "struct Row { price: i64 }\n",
            "struct Gen<T> { v: T }\n",
            "abstract struct Shape { name: str }\n",
            "native type Handle\n",
            "impl const fn getattr_(value: Row, const name: str) -> i64 => 1\n",
            "impl const fn getattr_<T>(value: Gen<T>, const name: str) -> i64 => 1\n",
            "impl const fn getattr_(value: Shape, const name: str) -> i64 => 1\n",
            "impl const fn getattr_(value: error, const name: str) -> i64 => 1\n",
            "impl const fn getattr_(value: date, const name: str) -> i64 => 1\n",
            "impl const fn getattr_(value: Handle, const name: str) -> i64 => 1\n",
            "impl const fn getattr_(value: result<Row, error>, const name: str) -> i64 => 1\n",
            "impl const fn getattr_(value: Row?, const name: str?) -> i64 => 1\n",
        ),
        &[
            "m.hgl:6:31 operator/impl.member GEN-37",
            "m.hgl:7:34 operator/impl.member GEN-37",
            "m.hgl:8:31 operator/impl.member GEN-37",
            "m.hgl:9:31 operator/impl.member GEN-37",
            "m.hgl:10:31 operator/impl.member GEN-37",
            "m.hgl:11:31 operator/impl.member GEN-37",
            "m.hgl:12:31 operator/impl.member GEN-37",
            "m.hgl:13:31 operator/impl.member GEN-37",
        ],
    );
}

/// GEN-19 condition 6, GEN-19d condition 1: an atomic is read as what it
/// holds, so no read selects a candidate for the `atomic` of a type whose
/// members or brackets are the language's (GEN-37, GEN-38; #3212).
#[test]
fn a_candidate_for_an_atomic_the_language_reads_is_rejected() {
    reports(
        concat!(
            "struct Row { price: i64 }\n",
            "impl fn getitem_(container: atomic<list<i64>>, key: i64) -> i64 { when { return 0 } }\n",
            "impl fn getitem_(container: atomic<tuple<i64, str>>, key: i64) -> i64 { when { return 0 } }\n",
            "impl fn getitem_(container: atomic<dict<str, i64>>, key: str) -> i64 { when { return 0 } }\n",
            "impl fn getattr_(value: atomic<Row>, const name: str) -> i64 { when { return 0 } }\n",
        ),
        &[
            "m.hgl:3:29 operator/impl.index GEN-38",
            "m.hgl:4:29 operator/impl.index GEN-38",
            "m.hgl:5:29 operator/impl.index GEN-38",
            "m.hgl:6:25 operator/impl.member GEN-37",
        ],
    );
    // GEN-19e: the T of a `T?` that the atomic holds.
    reports(
        "impl fn getitem_(container: atomic<list<i64>?>, key: i64) -> i64 { when { return 0 } }\n",
        &["m.hgl:2:29 operator/impl.index GEN-38"],
    );
    // A struct has no brackets of the language's.
    reports(
        concat!(
            "struct Row { price: i64 }\n",
            "impl fn getitem_(container: atomic<Row>, key: i64) -> i64 { when { return 0 } }\n",
        ),
        &NONE,
    );
}

/// GEN-19c, GEN-19d: a struct has no brackets and an enum no members of the
/// language's own, and a generic candidate names no such type: each may be
/// declared.
#[test]
fn a_candidate_for_a_type_the_language_does_not_read_is_kept() {
    reports(
        concat!(
            "struct Track { points: list<f64> }\n",
            "enum Side { buy, sell }\n",
            "impl const fn getitem_(container: Track, key: i64) -> f64 => container.points[key]\n",
            "impl const fn getitem_(container: result<Track, error>, key: i64) -> f64 => 0.0\n",
            "impl const fn getitem_<C>(container: C, key: i64) -> i64 => 0\n",
            "impl const fn getattr_(value: Side, const name: str) -> bool => value == Side.buy\n",
            "impl const fn getattr_<C>(value: C, const name: str) -> f64 => 0.0\n",
            "const fn point(track: Track) -> f64 => getitem_(track, 0)\n",
        ),
        &NONE,
    );
}

/// GEN-19d condition 1, GEN-19e condition 5: `getitem_(x, k)` of a list, a
/// dictionary or a tuple, or of the `T?` or the `result` of one, is the
/// read `x[k]`, whatever generic candidate is declared (#1622): it has the
/// element's type and rejects what the brackets reject.
#[test]
fn getitem_by_name_is_the_index_read() {
    let checked = module(concat!(
        "impl const fn getitem_<C>(container: C, key: i64) -> bool => false\n",
        "const fn plain(xs: list<i64>) -> i64 => getitem_(xs, 0)\n",
        "const fn maybe(xs: list<i64>?) -> i64 => getitem_(key: 1, container: xs)\n",
        "const fn read(xs: result<list<i64>, error>) -> i64 => getitem_(xs, 0)\n",
        "const fn pair(xs: tuple<i64, str>) -> str => getitem_(xs, 1)\n",
        "const fn entry(xs: dict<str, i64>) -> i64 => getitem_(xs, \"a\")\n",
        "fn wired(xs: list<i64, 2>) -> i64 => getitem_(xs, 1)\n",
        "const fn other(n: i64) -> bool => getitem_(n, 0)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    for name in ["plain", "maybe", "read", "pair", "entry"] {
        assert_eq!(common::selected(&checked, name), NONE, "{name}");
    }
    assert_eq!(common::selected(&checked, "other"), ["getitem_(C, i64)"]);
    let codes = |read: &str| {
        codes(&format!(
            "const fn f(xs: list<i64, 2>, t: tuple<i64, i64>) -> i64 => {read}\n"
        ))
    };
    for (named, brackets) in [
        ("getitem_(xs, \"a\")", "xs[\"a\"]"),
        ("getitem_(xs, 2)", "xs[2]"),
        ("getitem_(t, 2)", "t[2]"),
    ] {
        let found = codes(named);
        assert!(!found.is_empty(), "{named}");
        assert_eq!(found, codes(brackets), "{named}");
    }
}

/// GEN-2b condition 3: "a parameter an argument decided is that type and no
/// other": a list of another size is `type.mismatch` in either order
/// (#1622). A literal takes the decided type, and one type twice is itself.
#[test]
fn a_decided_parameter_takes_no_other_list_size() {
    reports(
        concat!(
            "const fn one<T>(lhs: T, rhs: T) -> i64 => 1\n",
            "const fn wide(u: list<i64>, s: list<i64, 1>) -> i64 => one(u, s)\n",
            "const fn narrow(u: list<i64>, s: list<i64, 1>) -> i64 => one(s, u)\n",
            "const fn same(u: list<i64>, s: list<i64, 1>) -> i64 => one(u, u) + one(s, s) + one(u, [1])\n",
        ),
        &[
            "m.hgl:3:63 type/type.mismatch EXPR-5",
            "m.hgl:4:65 type/type.mismatch TYPE-10",
        ],
    );
}

/// GEN-14a conditions 3 and 4: the name of a local or a parameter in a
/// type's place is `generic.argument_kind` alone (#1622).
#[test]
fn a_local_in_a_types_place_is_the_wrong_kind_alone() {
    reports(
        concat!(
            "struct Box<T> { value: T }\n",
            "const fn count<T>(n: i64) -> list<T> => []\n",
            "const fn kinds(x: i64) -> i64 {\n",
            "    let n = 3\n",
            "    let a = Box<n>(value: 7)\n",
            "    let b = Box<x>(value: 7)\n",
            "    let c = count<n>(3)\n",
            "    let d = count<x>(3)\n",
            "    return 1\n",
            "}\n",
        ),
        &[
            "m.hgl:6:17 type/generic.argument_kind GEN-14",
            "m.hgl:7:17 type/generic.argument_kind GEN-14",
            "m.hgl:8:19 type/generic.argument_kind GEN-14",
            "m.hgl:9:19 type/generic.argument_kind GEN-14",
        ],
    );
}

/// GEN-5g condition 2: a candidate that takes brackets as the list their
/// entries make outranks one that re-reads them as the fixed-size list
/// another argument decided, in either order (#1622). Condition 4: a
/// pattern a candidate declares is no re-reading. Two that cross are
/// ambiguous (condition 3).
#[test]
fn a_literals_own_list_outranks_a_decided_size() {
    let checked = module(concat!(
        "operator same<L, R>(lhs: L, rhs: R) -> i64\n",
        "impl const fn same<T>(lhs: T, rhs: T) -> i64 => 1\n",
        "impl const fn same<L, R>(lhs: L, rhs: R) -> i64 requires L != R => 2\n",
        "const fn right(s: list<i64, 1>) -> i64 => same(s, [9])\n",
        "const fn left(s: list<i64, 1>) -> i64 => same([9], s)\n",
        "const fn alike(u: list<i64>) -> i64 => same(u, [9])\n",
        "const fn both(s: list<i64, 1>) -> i64 => same(s, s)\n",
        "operator sized<L, R>(lhs: L, rhs: R) -> i64\n",
        "impl const fn sized(lhs: list<i64, 1>, rhs: list<i64, 1>) -> i64 => 1\n",
        "impl const fn sized<L, R>(lhs: L, rhs: R) -> i64 => 2\n",
        "const fn pattern(s: list<i64, 1>) -> i64 => sized(s, [9])\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    for (name, candidate) in [
        ("right", "same(L, R)"),
        ("left", "same(L, R)"),
        ("alike", "same(T, T)"),
        ("both", "same(T, T)"),
        ("pattern", "sized(list<i64, 1>, list<i64, 1>)"),
    ] {
        assert_eq!(common::selected(&checked, name), [candidate], "{name}");
    }
    reports(
        concat!(
            "operator cross<A, B, C, D>(a: A, b: B, c: C, d: D) -> i64\n",
            "impl const fn cross<T, C, D>(a: T, b: T, c: C, d: D) -> i64 => 1\n",
            "impl const fn cross<A, B, T>(a: A, b: B, c: T, d: T) -> i64 => 2\n",
            "const fn f(s: list<i64, 1>) -> i64 => cross(s, [8], s, [9])\n",
        ),
        &[
            "m.hgl:3:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:4:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:5:39 operator/operator.ambiguous GEN-5",
        ],
    );
}

/// GEN-37, GEN-38: the container is a candidate's first ordinary parameter.
/// A configuration parameter, declared in braces before it, is none, of
/// whatever type it is (FN-18).
#[test]
fn a_configuration_parameter_is_no_container() {
    reports(
        concat!(
            "struct Track { points: list<f64> }\n",
            "struct Quote { bid: f64 }\n",
            "enum Side { buy, sell }\n",
            "impl const fn getitem_{spare: list<f64> = []}(container: Track, key: i64) -> f64 => 0.0\n",
            "impl const fn getattr_{quote: Quote}(value: Side, const name: str) -> bool => true\n",
        ),
        &NONE,
    );
    reports(
        concat!(
            "struct Row { price: i64 }\n",
            "impl const fn getitem_{strict: bool = false}(container: list<Row>, key: i64) -> Row => Row(price: 1)\n",
            "impl const fn getattr_{strict: bool = false}(value: Row, const name: str) -> i64 => 1\n",
        ),
        &[
            "m.hgl:3:57 operator/impl.index GEN-38",
            "m.hgl:4:53 operator/impl.member GEN-37",
        ],
    );
}

/// GEN-19d, GEN-7: `getitem_(x, k)` whose container settles in a graph's
/// instance is the read `x[k]` there: a key that takes its type from its
/// place, `.buy` or `[]`, is read as the container's key (EXPR-9).
#[test]
fn a_settled_containers_key_takes_its_type_from_it() {
    const SETUP: &str = concat!(
        "enum Side { buy, sell }\n",
        "struct Track { points: list<f64> }\n",
        "impl const fn getitem_(container: Track, key: i64) -> i64 => 0\n",
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
    );
    let read = |key: &str, call: &str| {
        module(&format!(
            "{SETUP}fn read<T>(const input: T, const book: dict<{key}, i64>) -> i64 {{\n    \
             let chosen = if predicate(input) {{ book }}\n    return {call}\n}}\n\
             fn used(const book: dict<{key}, i64>) -> i64 => read(1, book)\n"
        ))
    };
    for (key, call) in [
        ("Side", "getitem_(chosen, .buy)"),
        ("Side", "getitem_(key: .sell, container: chosen)"),
        ("list<i64>", "getitem_(chosen, [])"),
        ("list<i64>", "getitem_(chosen, [1, 2])"),
        ("i64", "getitem_(chosen, 1)"),
    ] {
        let checked = read(key, call);
        assert_eq!(checked.summary(), NONE, "{call}\n{}", checked.report);
    }
    for (key, call) in [
        ("Side", "getitem_(chosen, .bye)"),
        ("list<i64>", "getitem_(chosen, [\"a\"])"),
    ] {
        let checked = read(key, call);
        assert!(checked.rejected, "{call}");
    }
}

/// GEN-14a condition 5: after a pack whose length is a range, a local or a
/// parameter is the wrong kind where every length leaves it a type's place.
/// In a call an expansion stands for the callee's pack (GEN-29), so a name
/// after it has that one place.
#[test]
fn a_local_after_a_ranged_pack_is_the_wrong_kind_alone() {
    reports(
        concat!(
            "const fn many<T, ...Ts>(n: i64) -> i64 => n\n",
            "const fn f<...Us{1:2}>(x: i64, given: tuple<...Us>) -> i64 {\n",
            "    let n = 3\n",
            "    return many<i64, ...Us, n>(3) + many<i64, ...Us, x>(3)\n",
            "}\n",
            "const fn g<...Us{1:2}>(x: i64, given: tuple<...Us>) -> i64 => many<...Us, x>(3)\n",
        ),
        &[
            "m.hgl:5:29 type/generic.argument_kind GEN-14",
            "m.hgl:5:54 type/generic.argument_kind GEN-14",
            "m.hgl:7:68 type/generic.argument_count GEN-29",
        ],
    );
}

/// EXPR-21, GEN-5, COLL-6: membership selects by the collection type.
/// The local warning records the competing set reading of brackets (#4062).
#[test]
fn membership_selects_the_collection_candidate() {
    let checked = module(
        r#"const fn listed(n: i64) -> bool => n in [1, 2]
const fn member(n: i64) -> bool => n in {1, 2}
const fn known(d: dict<str, i64>, k: str) -> bool => k in d
const fn entry(d: dict<str, i64>, k: str, n: i64) -> bool => (k, n) in d
fn closed_on(day: date, closed: set<date>) -> bool => day in closed
"#,
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:2:41 local:warning/operator.sequence_reading GEN-5"],
        "{}",
        checked.report
    );
    for (function, collection) in [
        ("listed", "list<"),
        ("member", "set<"),
        ("known", "dict<"),
        ("entry", "tuple<"),
        ("closed_on", "set<"),
    ] {
        let selected = common::selected(&checked, function);
        let prefix = if function == "closed_on" {
            "lifted in_("
        } else {
            "in_("
        };
        assert!(
            selected
                .iter()
                .any(|call| call.starts_with(prefix) && call.contains(collection)),
            "{selected:?}"
        );
    }
    assert_eq!(
        codes("const fn bad(n: i64) -> bool => n in 7\n"),
        ["operator/operator.no_candidate"]
    );
}

/// EXPR-10, EXPR-21, GEN-17: a configured user candidate takes the entry
/// first. Pack membership needs no candidate for the pack keys.
#[test]
fn membership_keeps_options_and_pack_reads_separate() {
    reports(
        r#"impl const fn in_{strict: bool}(entry: i64, values: str) -> bool => strict
const fn matches(n: i64, text: str) -> bool => n in{strict: true} text
const fn by_name(n: i64, text: str) -> bool => in_{strict: true}(n, text)
const fn has_position<const K: i64, ...Ps>(items: ...Ps) -> bool => K in arg_keys(Ps)
test pack_keys {
    assert matches(1, "one") == by_name(1, "one")
    assert has_position<1>(4, 5)
    assert !has_position<1>(4)
}
"#,
        &NONE,
    );
}
