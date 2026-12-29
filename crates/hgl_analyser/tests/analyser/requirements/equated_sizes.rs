//! The sizes that a `requires` equates, as a body reads them (GEN-3, GEN-7):
//! with a constant, with another parameter or with an expression of others.

use super::{NONE, module};

/// GEN-7, D1: a body is judged with "each generic parameter standing for
/// what the `requires` says of it". A parameter the `requires` equates with
/// a constant, or with another parameter, is that one in every type the
/// body fits, in a function, a candidate, a graph and a node.
#[test]
fn a_size_the_requires_equates_is_that_size_in_the_body() {
    let checked = module(concat!(
        "const K: i64 = 3\n",
        "struct W<const n: i64> { v: list<i64, n> }\n",
        "const fn left<const n: i64>(x: i64) -> list<i64, n> requires n == 3 => [for i in 0..<n: x]\n",
        "const fn right<const n: i64>(x: i64) -> list<i64, n> requires 3 == n => [for i in 0..<n: x]\n",
        "const fn named<const n: i64>(x: i64) -> list<i64, n> requires n == K => [for i in 0..<n: x]\n",
        "const fn more<const n: i64>(x: i64) -> list<i64, n + 1> requires n == 3 => [for i in 0..<(n + 1): x]\n",
        "const fn two<const n: i64, const m: i64>(x: i64) -> list<i64, n> requires n == m => [for i in 0..<m: x]\n",
        "const fn chain<const n: i64, const m: i64, const k: i64>(v: list<i64, k>) -> list<i64, n> requires n == m && m == k && k == n => v\n",
        "const fn given<const n: i64>(v: list<i64, 3>) -> list<i64, n> requires n == 3 => v\n",
        "const fn single<const n: i64>(v: list<i64, 3>) -> list<i64, n> requires n in {3} => v\n",
        "const fn narrowed<const n: i64>(v: list<i64, 3>) -> list<i64, n> requires n in {3, 4} && n in {2, 3} => v\n",
        "const fn back<const n: i64>(v: list<i64, n>) -> list<i64, 3> requires n == 3 => v\n",
        "const fn local<const n: i64>(x: i64) -> i64 requires n == 3 {\n",
        "    let b: list<i64, n> = [for i in 0..<n: x]\n",
        "    return b[0]\n",
        "}\n",
        "const fn field<const n: i64>(x: i64) -> W<n> requires n == 3 => W<3>(v: [for i in 0..<n: x])\n",
        "fn graph<const n: i64>(x: i64) -> list<i64, n> requires n == 3 => [for i in 0..<n: x]\n",
        "fn node<const n: i64>(x: i64) -> list<i64, n> requires n == 3 { when { return [for i in 0..<n: x] } }\n",
        "operator ladder<const n: i64>(price: f64) -> list<f64, n>\n",
        "impl const fn ladder<const n: i64>(price: f64) -> list<f64, n> requires n == 1 => [for i in 0..<n: price]\n",
        "impl const fn ladder<const n: i64>(price: f64) -> list<f64, n> requires n != 1 => [for i in 0..<n: price + i]\n",
        "test calls { assert left<3>(1)[2] == 1 && two<2, 2>(1)[1] == 1 && ladder<1>(2.0)[0] == 2.0 }\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-7, D1: a parameter the `requires` equates with an expression of
/// others stands for that expression in the body, whatever order the
/// conjuncts are written in (GEN-3c).
#[test]
fn a_size_the_requires_computes_is_that_size_in_the_body() {
    let checked = module(concat!(
        "struct Flag<const k: bool> { v: i64 }\n",
        "const fn after<const n: i64, const m: i64>(v: list<i64, m + 1>) -> list<i64, n> requires n == m + 1 => v\n",
        "const fn turned<const n: i64, const m: i64>(v: list<i64, n>) -> list<i64, m + 1> requires (m + 1) == n => v\n",
        "const fn inner<const n: i64, const m: i64>(v: list<i64, m + 1 + 1>) -> list<i64, n + 1> requires n == m + 1 => v\n",
        "const fn along<const n: i64, const m: i64, const k: i64>(v: list<i64, k * 2 + 1>) -> list<i64, n> requires n == m + 1 && m == k * 2 => v\n",
        "const fn along_turned<const n: i64, const m: i64, const k: i64>(v: list<i64, k * 2 + 1>) -> list<i64, n> requires m == k * 2 && n == m + 1 => v\n",
        "const fn shared<const n: i64, const m: i64, const k: i64>(v: list<i64, k>) -> list<i64, n> requires n == m + 1 && k == m + 1 => v\n",
        "const fn known<const n: i64, const m: i64>(v: list<i64, 3>) -> list<i64, n> requires n == m + 1 && m == 2 => v\n",
        "const fn fixed<const n: i64, const m: i64, const k: i64>(v: list<i64, 3>) -> list<i64, n> requires n == m + 1 && n == k && k == 3 => v\n",
        "const fn round<const n: i64, const m: i64>(v: list<i64, m + 1>) -> list<i64, n> requires n == m + 1 && m == n - 1 => v\n",
        "const fn round_turned<const n: i64, const m: i64>(v: list<i64, m + 1>) -> list<i64, n> requires m == n - 1 && n == m + 1 => v\n",
        "const fn either<const n: i64, const m: i64, const k: i64>(v: list<i64, m + 1>, w: list<i64, k + 1>) -> tuple<list<i64, n>, list<i64, n>> requires n == k + 1 && n == m + 1 => (v, w)\n",
        "const fn both_known<const n: i64, const m: i64>(v: list<i64, m + 1>) -> list<i64, 3> requires n == m + 1 && n == 3 => v\n",
        "const fn both_computed<const m: i64, const k: i64>(v: list<i64, m + 1>) -> list<i64, k * 2> requires m + 1 == k * 2 => v\n",
        "const fn flag<const k: bool, const n: i64>(v: Flag<(n > 2)>) -> Flag<k> requires k == (n > 2) => v\n",
        "test calls { assert after<3, 2>([1, 2, 3])[2] == 3 }\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-7, D1: an expression the `requires` equates is no other one, and one
/// that names its own parameter, or stands under `||` or `!=`, stands for
/// nothing.
#[test]
fn a_size_the_requires_computes_is_no_other_size() {
    for (size, condition) in [
        ("m + 2", "n == m + 1"),
        ("m", "n == m + 1"),
        ("m + 1", "n == m + 1 || n == m"),
        ("m + 1", "n != m + 1"),
        ("m", "n == n + m"),
    ] {
        let checked = module(&format!(
            "const fn f<const n: i64, const m: i64>(v: list<i64, {size}>) -> list<i64, n> requires {condition} => v\n"
        ));
        let summary = checked.summary();
        assert_eq!(summary.len(), 1, "{condition}: {}", checked.report);
        assert!(
            summary[0].contains("type/type.mismatch"),
            "{condition}: {}",
            checked.report
        );
    }
}

/// GEN-7: equalities that each double the next are not written out, and
/// each still holds by itself, in either order.
#[test]
fn sizes_the_requires_doubles_stay_bounded() {
    let count = 40;
    let parameters: Vec<_> = (0..=count).map(|i| format!("const p{i}: i64")).collect();
    let parameters = parameters.join(", ");
    let mut equalities: Vec<_> = (0..count)
        .map(|i| format!("p{i} == p{} + p{}", i + 1, i + 1))
        .collect();
    for _ in 0..2 {
        let condition = equalities.join(" && ");
        for i in [0, 5, count - 1] {
            let next = i + 1;
            let checked = module(&format!(
                "const fn f<{parameters}>(v: list<i64, p{next} + p{next}>) -> list<i64, p{i}> requires {condition} => v\n"
            ));
            assert_eq!(checked.summary(), NONE, "p{i}: {}", checked.report);
        }
        let checked = module(&format!(
            "const fn f<{parameters}>(v: list<i64, p{count}>) -> list<i64, p0> requires {condition} => v\n"
        ));
        let summary = checked.summary();
        assert_eq!(summary.len(), 1, "{}", checked.report);
        assert!(
            summary[0].contains("type/type.mismatch"),
            "{}",
            checked.report
        );
        equalities.reverse();
    }
}

/// GEN-7: a text that each equality doubles is worked out while it is short,
/// and stays an expression after that, in either order.
#[test]
fn texts_the_requires_doubles_stay_bounded() {
    let count = 60;
    let parameters: Vec<_> = (0..=count).map(|i| format!("const s{i}: str")).collect();
    let parameters = parameters.join(", ");
    let mut equalities = vec!["s0 == \"x\"".to_string()];
    equalities.extend((0..count).map(|i| format!("s{} == s{i} + s{i}", i + 1)));
    for _ in 0..2 {
        let condition = equalities.join(" && ");
        let checked = module(&format!(
            "struct Tag<const s: str> {{ v: i64 }}\n\
             const fn short<{parameters}>(v: Tag<\"xxxx\">) -> Tag<s2> requires {condition} => v\n\
             const fn last<{parameters}>(v: Tag<s10 + s10>) -> Tag<s11> requires {condition} => v\n\
             const fn long<{parameters}>(v: Tag<s59 + s59>) -> Tag<s60> requires {condition} => v\n"
        ));
        assert_eq!(checked.summary(), NONE, "{}", checked.report);
        equalities.reverse();
    }
}

/// TYPE-10, GEN-7, D1: a list literal is counted against the size that several
/// equalities give together, on either side of a computed one.
#[test]
fn a_literal_is_counted_against_the_size_the_requires_computes() {
    for (size, entries, fits) in [
        ("n", "x, x", true),
        ("m + 1", "x, x", true),
        ("n", "x, x, x", false),
        ("m + 1", "x, x, x", false),
    ] {
        let checked = module(&format!(
            "const fn f<const n: i64, const m: i64>(x: i64) -> list<i64, {size}> requires n == m + 1 && m == 1 => [{entries}]\n"
        ));
        let summary = checked.summary();
        assert_eq!(summary.len(), usize::from(!fits), "{}", checked.report);
        assert!(
            summary
                .iter()
                .all(|line| line.contains("type/type.mismatch")),
            "{}",
            checked.report
        );
    }
}

/// `terms` joined by `&&` in pairs of pairs, since the parser limits how deep
/// a condition nests.
fn joined(mut terms: Vec<String>) -> String {
    while terms.len() > 1 {
        let pairs = terms.chunks(2).map(|pair| pair.join(" && "));
        terms = pairs.map(|pair| format!("({pair})")).collect();
    }
    terms.concat()
}

/// GEN-3, GEN-7, TYPE-7: a `requires` may construct a member of a large enum
/// from a parameter many times. Each comparison of it is that one value.
#[test]
fn a_large_enum_the_requires_repeats_is_one_value() {
    let members: Vec<_> = (0..1_000).map(|i| format!("m{i:0511}")).collect();
    let members = members.join(", ");
    let mut terms = Vec::new();
    for _ in 0..64 {
        terms.push("k == (Mode(i) == Mode.fast)".to_string());
        terms.push("(Mode(i) == Mode.fast) == j".to_string());
    }
    let condition = joined(terms);
    let checked = module(&format!(
        "enum Mode {{ fast, {members} }}\n\
         struct Flag<const k: bool> {{ v: i64 }}\n\
         const fn f<const k: bool, const j: bool, const i: i64>(v: Flag<k>) -> Flag<j> requires {condition} => v\n"
    ));
    // A failure is not to print the long names.
    assert!(checked.summary().is_empty());
}

/// GEN-3, GEN-7: a `requires` may name a long module constant many times,
/// alone and in a computed side. Each name of it is that one value.
#[test]
fn a_long_constant_the_requires_repeats_is_one_value() {
    let computed = "u + \"y\" == big + \"y\"";
    let mut terms = Vec::new();
    for _ in 0..64 {
        terms.push("s == big".to_string());
        terms.push("big == t".to_string());
        terms.push(computed.to_string());
    }
    let condition = joined(terms);
    let big = "x".repeat(500_000);
    let own = "const s: str, const t: str, const u: str";
    let checked = module(&format!(
        "const big: str = \"{big}\"\n\
         struct Tag<const s: str> {{ v: i64 }}\n\
         const fn known<{own}>(v: Tag<big>) -> Tag<s> requires {condition} => v\n\
         const fn named<{own}>(v: Tag<t>) -> Tag<s> requires {condition} => v\n\
         const fn joined<{own}>(v: Tag<big + \"y\">) -> Tag<u + \"y\"> requires {condition} => v\n"
    ));
    // A failure is not to print the long text.
    assert!(checked.summary().is_empty());
}

/// GEN-7, D1 and TYPE-18: a type held as a value is read with the sizes that
/// the `requires` equates too.
#[test]
fn a_size_the_requires_computes_is_that_size_in_a_held_type() {
    let checked = module(concat!(
        "struct Kind<const K: Type> { v: i64 }\n",
        "const fn f<const n: i64, const m: i64>(a: list<i64, n>, b: list<i64, m + 1>) -> i64 requires n == m + 1 {\n",
        "    let held: Kind<type(a)> = Kind<type(b)>(v: 1)\n",
        "    return held.v\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-13d: a long value that the `requires` gives a parameter of a large
/// type leaves that type known: it fits its like and no other type.
#[test]
fn a_long_value_the_requires_equates_fits_no_other_type() {
    let value = vec!["1"; 100].join(", ");
    let fields = vec!["i64"; 120].join(", ");
    let wide = format!("tuple<{fields}, Tag<xs>>");
    for (result, fits) in [
        (format!("tuple<{fields}, Tag<[{value}]>>"), true),
        ("i64".to_string(), false),
    ] {
        let checked = module(&format!(
            "struct Tag<const xs: list<i64>> {{ v: i64 }}\n\
             const fn f<const xs: list<i64>>(v: {wide}) -> {result} requires xs == [{value}] => v\n"
        ));
        let summary = checked.summary();
        assert_eq!(summary.len(), usize::from(!fits), "{}", checked.report);
        assert!(
            summary
                .iter()
                .all(|line| line.contains("type/type.mismatch")),
            "{}",
            checked.report
        );
    }
}

/// GEN-3, condition 2: what stands under `||` or `!=` says nothing of a
/// parameter's value, and condition 4: `k == 0.0` holds of the two zeros,
/// which are two constants (UNIT-13). Another size is still another size.
#[test]
fn a_size_the_requires_does_not_equate_is_no_other_size() {
    for source in [
        "const fn f<const n: i64>(x: i64) -> list<i64, n> requires n == 3 => [for i in 0..<4: x]\n",
        "const fn f<const n: i64>(v: list<i64, 4>) -> list<i64, n> requires n == 3 => v\n",
        "const fn f<const n: i64>(v: list<i64, 3>) -> list<i64, n> requires n == 3 || n == 4 => v\n",
        "const fn f<const n: i64>(v: list<i64, 3>) -> list<i64, n> requires n in {3, 4} => v\n",
        "const fn f<const n: i64, const m: i64>(v: list<i64, m>) -> list<i64, n> requires n != m => v\n",
        "struct Z<const k: f64> { v: i64 }\nconst fn f<const k: f64>(x: i64) -> Z<k> requires k == 0.0 => Z<0.0>(v: x)\n",
    ] {
        let checked = module(source);
        assert_eq!(checked.summary().len(), 1, "{source}: {}", checked.report);
        assert!(
            checked.summary()[0].contains("type/type.mismatch"),
            "{source}: {}",
            checked.report
        );
    }
}
