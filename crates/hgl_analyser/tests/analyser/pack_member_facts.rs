//! What a `requires` over a type pack says of the pack and of its members in
//! the body, and of a call that passes the pack on (GEN-7, GEN-10, #2665).

use crate::common::check;

fn accepts(source: &str) {
    let checked = check(&[("m.hgl", source)]);
    assert!(!checked.rejected, "{}", checked.report);
}

fn rejects(source: &str, code: &str) {
    let checked = check(&[("m.hgl", source)]);
    let found: Vec<_> = checked
        .findings
        .iter()
        .map(|finding| &finding.code)
        .collect();
    assert_eq!(found, [code], "{source}\n{}", checked.report);
}

/// GEN-10a, EXPR-7: an `any` over no type does not hold, so one that must
/// hold gives the pack a first member. It is not said which member it holds
/// for: `value[1]` is an `i64` in the second call.
#[test]
fn an_any_that_must_hold_gives_the_pack_a_member() {
    accepts(
        r#"module m
struct Label { text: str }
const fn has_one<...Ts>(value: tuple<i64, ...Ts>) -> bool
    requires any T in types(Ts) { T in struct } {
    let selected = value[1]
    return true
}
const fn not_all<...Ts>(value: tuple<i64, ...Ts>) -> bool
    requires !each T in types(Ts) { T == i64 } {
    let selected = value[1]
    return true
}
const fn at_least<...Ts{1:*}>(value: tuple<...Ts>) -> i64 => 1
const fn keyed<...Us>(value: tuple<...Us>) -> i64
    requires any k in arg_keys(Us) { k == 0 } => at_least(value)
test t {
    assert has_one((1, Label(text: "a")))
    assert has_one((1, 2, Label(text: "b")))
}
"#,
    );
}

/// GEN-7: what does not rule out the empty pack proves no member, and an
/// `any` proves neither a second member nor what the first one is.
#[test]
fn a_condition_that_the_empty_pack_meets_gives_no_member() {
    for (condition, index) in [
        ("each T in types(Ts) { T in struct }", 1),
        ("!any T in types(Ts) { T in struct }", 1),
        (
            "any T in types(Ts) { T in struct } || each T in types(Ts) { T == i64 }",
            1,
        ),
        ("any U in types(Us) { U in struct }", 1),
        ("any T in types(Ts) { T in struct }", 2),
    ] {
        rejects(
            &format!(
                "module m\nconst fn f<...Ts, ...Us>(value: tuple<i64, ...Ts>, other: tuple<...Us>) -> bool\n    \
                 requires {condition} {{\n    let selected = value[{index}]\n    return true\n}}\n"
            ),
            "type/tuple.index",
        );
    }
    rejects(
        r#"module m
const fn needs<T>(x: T) -> i64 requires T in struct => 1
const fn f<...Ts>(value: tuple<...Ts>) -> i64
    requires any T in types(Ts) { T in struct } => needs(value[0])
"#,
        "constraint/requires.unmet",
    );
}

/// GEN-10a, GEN-3: a call that gives the pack nothing is held to the
/// `requires`, and not to a cardinality that nobody wrote.
#[test]
fn a_call_with_an_empty_pack_is_held_to_the_requires() {
    rejects(
        r#"module m
const fn has_text<...Ts>(items: ...Ts) -> i64 requires any T in types(Ts) { T == str } => 2
test t { assert has_text() == 2 }
"#,
        "constraint/requires.unmet",
    );
}

const FIRST_ONLY: &str = "module m
const fn inner<...Ts>(x: tuple<...Ts>) -> i64 requires each k in arg_keys(Ts) { k == 0 } => 1
";

/// GEN-7c: a pack passed on has the keys that its bounds give it, and a
/// wrapper that states the callee's condition of its own pack meets it.
#[test]
fn a_condition_on_the_keys_of_a_pack_passed_on_is_met_where_it_is_stated() {
    accepts(&format!(
        "{FIRST_ONLY}{}",
        r#"const fn stated<...Us>(x: tuple<...Us>) -> i64
    requires each j in arg_keys(Us) { j == 0 } => inner(x)
const fn one<...Us{1}>(x: tuple<...Us>) -> i64 => inner(x)
const fn second<...Ts>(x: tuple<...Ts>) -> i64 requires any k in arg_keys(Ts) { k == 1 } => 1
const fn two<...Us{2:*}>(x: tuple<...Us>) -> i64 => second(x)
const fn structs<...Ts>(x: tuple<...Ts>) -> i64 requires each k in arg_keys(Ts) { Ts[k] in struct } => 1
const fn by_type<...Us>(x: tuple<...Us>) -> i64 requires each U in types(Us) { U in struct } => structs(x)
const fn by_key<...Us>(x: tuple<...Us>) -> i64 requires each j in arg_keys(Us) { Us[j] in struct } => structs(x)
"#
    ));
}

/// GEN-7c: with no such statement the wrapper rejects where it is declared,
/// with no call of it (#693).
#[test]
fn a_condition_on_the_keys_of_a_pack_passed_on_rejects_where_it_is_not_stated() {
    for wrapper in [
        "<...Us>(x: tuple<...Us>) -> i64",
        "<...Us{2}>(x: tuple<...Us>) -> i64",
        "<...Us>(x: tuple<...Us>) -> i64 requires each j in arg_keys(Us) { j == 1 }",
        "<...Us>(x: tuple<...Us>) -> i64 requires any j in arg_keys(Us) { j == 0 }",
        "<...Us>(x: tuple<i64, ...Us>) -> i64 requires each j in arg_keys(Us) { j == 0 }",
        "<...Us, ...Vs>(x: tuple<...Us>, y: tuple<...Vs>) -> i64 requires each j in arg_keys(Vs) { j == 0 }",
    ] {
        rejects(
            &format!("{FIRST_ONLY}const fn outer{wrapper} => inner(x)\n"),
            "constraint/requires.unmet",
        );
    }
}

/// GEN-3, GEN-17a: a key is a constant, and may be sought in a set of them
/// (#2788).
#[test]
fn a_key_is_sought_in_a_set_of_constants() {
    for (quantifier, given, unmet) in [
        ("each", "a: 1", "a: 1, c: 2"),
        ("any", "a: 1, c: 2", "c: 1"),
    ] {
        let source = |arguments| {
            format!(
                "module m\nconst fn one<...Ps>(args: ...{{Ps}}) -> i64\n    \
                 requires {quantifier} k in arg_keys(Ps) {{ k in {{\"a\", \"b\"}} }} => 1\n\
                 const fn used() -> i64 => one({arguments})\n"
            )
        };
        accepts(&source(given));
        rejects(&source(unmet), "constraint/requires.unmet");
    }
}

const ALLOWED: &str = "module m
const fn allowed<T>(x: T) -> i64 requires T in {list<i64>, list<str>, f64} => 1
";

/// GEN-3, GEN-7c: `list<U>` in a set is a list of each type that U can be,
/// and T and U are tried in the pairs that the set admits (#618).
#[test]
fn an_alternative_written_with_a_bounded_parameter_has_its_types() {
    accepts(&format!(
        "{ALLOWED}{}",
        r#"const fn fwd<T, U>(x: T, y: U) -> i64 requires T in {list<U>, f64} && U in {i64, str} => allowed<T>(x)
const fn paired<T, U>(x: T, y: U) -> i64 requires T in {list<U>, f64} && U in {i64, str} => 1
const fn both<T, U>(x: T, y: U) -> i64 requires T in {list<U>, f64} && U in {i64, str} => paired(x, y)
const fn deep<T, U, V>(x: T, y: U, z: V) -> i64
    requires T in {list<U>, f64} && U in {V, str} && V in {i64} => allowed(x)
const fn narrowed<T, U>(x: T, y: U) -> i64
    requires T in {list<U>, bool} && U in {i64, str} && T != bool => allowed(x)
operator size_of<T>(x: T) -> i64
impl const fn size_of(x: list<i64>) -> i64 => 1
impl const fn size_of(x: list<str>) -> i64 => 2
const fn sized<T, U>(x: T, y: U) -> i64 requires T in {list<U>} && U in {i64, str} => size_of(x)
test t { assert fwd([1], 2) == 1 }
"#
    ));
    for condition in [
        "T in {list<U>, f64} && U in {i64, bool}",
        "T in {list<U>, f64}",
        "T in {list<U>, bool} && U in {i64, str}",
        "T in {list<U>, f64} && (U in {i64, str} || U == bool)",
    ] {
        rejects(
            &format!(
                "{ALLOWED}const fn fwd<T, U>(x: T, y: U) -> i64 requires {condition} => allowed<T>(x)\n"
            ),
            "constraint/requires.unmet",
        );
    }
}

const DESCRIBE: &str = r#"module m
operator describe<T>(value: T) -> str
impl const fn describe(value: i64) -> str => "i64"
impl const fn describe(value: str) -> str => "str"
operator allowed<T>(x: T) -> bool
impl const fn allowed(x: i64) -> bool => true
const fn inner<T>(x: T) -> bool requires allowed(T) -> bool => true
"#;

/// GEN-7b, GEN-7c, GEN-10: an `each` over the types states of a member that
/// the pack must have what it states of all: the types it may be, and the
/// operators that take it (#723).
#[test]
fn an_each_over_the_types_speaks_for_a_guaranteed_member() {
    accepts(&format!(
        "{DESCRIBE}{}",
        r#"const fn first<...Us{1:*}>(value: tuple<...Us>) -> str
    requires each U in types(Us) { U in {i64, str} } => describe(value[0])
const fn last<...Us>(value: tuple<...Us>) -> str
    requires any V in types(Us) { V == str } && each U in types(Us) { U in {i64, str} } => describe(value[0])
const fn second<...Us{2:*}>(x: tuple<...Us>) -> bool
    requires each U in types(Us) { allowed(U) -> bool && U != bool } => inner(x[1])
test t {
    assert first(("x", 1)) == "str"
    assert second((1, 2))
}
"#
    ));
}

/// GEN-7, GEN-10: a member the pack may not have, another pack's, and what
/// an `any`, a disjunction or a negation leaves open are not proved, and two
/// members are not one type.
#[test]
fn an_each_over_the_types_proves_no_more_than_it_states() {
    let unmet = "constraint/requires.unmet";
    let refused = "operator/operator.no_candidate";
    for (wrapper, code) in [
        (
            "<...Us>(x: tuple<...Us>) -> str requires each U in types(Us) { U in {i64, str} } => describe(x[0])",
            "type/tuple.index",
        ),
        (
            "<...Us{1:*}>(x: tuple<...Us>) -> str requires any U in types(Us) { U in {i64, str} } => describe(x[0])",
            refused,
        ),
        (
            "<...Us{1:*}>(x: tuple<...Us>) -> str requires each U in types(Us) { U in {i64, bool} } => describe(x[0])",
            refused,
        ),
        (
            "<...Us{1:*}, ...Vs{1:*}>(x: tuple<...Us>, y: tuple<...Vs>) -> str requires each U in types(Vs) { U in {i64, str} } => describe(x[0])",
            refused,
        ),
        (
            "<...Us{1:*}>(x: tuple<...Us>) -> bool requires any U in types(Us) { allowed(U) -> bool } => inner(x[0])",
            unmet,
        ),
        (
            "<...Us{1:*}>(x: tuple<...Us>) -> bool requires each U in types(Us) { allowed(U) -> bool || U == str } => inner(x[0])",
            unmet,
        ),
        (
            "<...Us{1:*}, ...Vs{1:*}>(x: tuple<...Us>, y: tuple<...Vs>) -> bool requires each U in types(Vs) { allowed(U) -> bool } => inner(x[0])",
            unmet,
        ),
        (
            "<...Us{1:*}>(x: tuple<...Us>) -> bool requires !each U in types(Us) { allowed(U) -> bool } => inner(x[0])",
            unmet,
        ),
    ] {
        rejects(&format!("{DESCRIBE}const fn outer{wrapper}\n"), code);
    }
    rejects(
        &format!(
            "{DESCRIBE}const fn same<T>(a: T, b: T) -> i64 => 1\nconst fn outer<...Us{{2:*}}>(x: tuple<...Us>) -> i64\n    \
             requires each U in types(Us) {{ U in {{i64, str}} }} => same(x[0], x[1])\n"
        ),
        "type/type.mismatch",
    );
}

/// GEN-7b, GEN-7c: a function and an operator's candidate whose condition of
/// every type is the one that the body states take the whole pack.
#[test]
fn a_whole_pack_meets_the_condition_that_the_body_states_of_it() {
    let shared = format!(
        "{DESCRIBE}{}",
        r#"const fn whole<...Ts>(x: tuple<...Ts>) -> i64
    requires each T in types(Ts) { allowed(T) -> bool || T in {bool} } => 1
operator shown<T>(x: T) -> str
impl const fn shown<...Ts{2:*}>(x: tuple<...Ts>) -> str
    requires each T in types(Ts) { T in {bool} || allowed(T) -> bool } => "tuple"
"#
    );
    accepts(&format!(
        "{shared}{}",
        r#"const fn on<...Us>(x: tuple<...Us>) -> i64
    requires each U in types(Us) { allowed(U) -> bool || U in {bool} } => whole(x)
const fn pick<...Us{2:*}>(x: tuple<...Us>) -> str
    requires each U in types(Us) { U in {bool} || allowed(U) -> bool } => shown(x)
test t {
    assert on((1, true)) == 1
    assert pick((1, true)) == "tuple"
}
"#
    ));
    rejects(
        &format!(
            "{shared}const fn on<...Us>(x: tuple<...Us>) -> i64\n    \
             requires each U in types(Us) {{ allowed(U) -> bool || U in {{str}} }} => whole(x)\n"
        ),
        "constraint/requires.unmet",
    );
    rejects(
        &format!(
            "{shared}const fn pick<...Us{{2:*}}>(x: tuple<...Us>) -> str\n    \
             requires each U in types(Us) {{ U in {{str}} || allowed(U) -> bool }} => shown(x)\n"
        ),
        "operator/operator.no_candidate",
    );
}

/// GEN-10: over the fields of a type that is no struct no `each` holds, so
/// one that does not hold there has no member to fail for. Over a pack it has.
#[test]
fn an_each_over_fields_that_does_not_hold_gives_the_pack_no_member() {
    let source = |generic: &str, first: &str, view: &str| {
        format!(
            "module m\nconst fn f<{generic}, ...Ts>(s: {first}, value: tuple<i64, ...Ts>) -> bool\n    \
             requires !each F in {view} {{ each T in types(Ts) {{ T == i64 }} }} {{\n    \
             let selected = value[1]\n    return true\n}}\n"
        )
    };
    rejects(&source("S", "S", "field_types(S)"), "type/tuple.index");
    accepts(&source("...Vs", "tuple<...Vs>", "types(Vs)"));
}

/// GEN-17: the key of a pack passed on is its place in the pack an instance
/// has, wherever the condition uses it: to find a member of another pack, or
/// to ask whether another pack has the key.
#[test]
fn a_key_of_a_pack_passed_on_finds_its_own_member_of_another_pack() {
    let source = |condition: &str, given: &str| {
        format!(
            "module m\nconst fn inner<...Ts, ...Vs>(x: tuple<...Ts>, y: tuple<...Vs>) -> i64\n    \
             requires {condition} => 1\n\
             const fn outer<...Us{{2}}>(x: tuple<...Us>) -> i64 => inner(x, {given})\n"
        )
    };
    let each = "each k in arg_keys(Ts) { Vs[k] == i64 }";
    let any = "any k in arg_keys(Ts) { Vs[k] == str }";
    let both = "each k in arg_keys(Ts) { k in arg_keys(Vs) }";
    let apart = "each k in arg_keys(Ts) { k == 0 || !(k in arg_keys(Vs)) }";
    for (condition, met, unmet) in [
        (each, "(1, 2)", "(1, \"a\")"),
        (any, "(1, \"a\")", "(1, 2)"),
        (both, "x", "(1,)"),
        (apart, "(1,)", "x"),
    ] {
        accepts(&source(condition, met));
        rejects(&source(condition, unmet), "constraint/requires.unmet");
    }
}

/// GEN-17: the keys of named inputs are names, which a tuple of their types
/// does not have, so a condition on the ones says nothing of the others.
#[test]
fn a_condition_on_the_names_of_a_pack_is_none_on_the_places_in_a_tuple() {
    let source = |parameters: &str| {
        format!(
            "module m\nconst fn inner<...Ts>(x: tuple<...Ts>) -> i64\n    \
             requires each k in arg_keys(Ts) {{ k != 1 }} => 1\n\
             const fn outer<...Us>({parameters}) -> i64\n    \
             requires each j in arg_keys(Us) {{ j != 1 }} => inner(x)\n"
        )
    };
    accepts(&source("x: tuple<...Us>"));
    for parameters in [
        "x: tuple<...Us>, args: ...{Us}",
        "f: const fn(...{Us}) -> i64, x: tuple<...Us>",
    ] {
        rejects(&source(parameters), "constraint/requires.unmet");
    }
}

/// GEN-7c, GEN-10c: a pack of no more than so many types has no more keys,
/// and one that an instance may not have proves no `any`.
#[test]
fn a_pack_passed_on_has_no_key_past_its_upper_bound() {
    let source = |condition: &str, bounds: &str| {
        format!(
            "module m\nconst fn inner<...Ts>(x: tuple<...Ts>) -> i64 requires {condition} => 1\n\
             const fn outer<...Us{{{bounds}}}>(x: tuple<...Us>) -> i64 => inner(x)\n"
        )
    };
    let first = "each k in arg_keys(Ts) { k == 0 }";
    let pair = "each k in arg_keys(Ts) { k in {0, 1} }";
    let second = "any k in arg_keys(Ts) { k == 1 }";
    for (condition, bounds) in [
        (first, "0:1"),
        (pair, "0:2"),
        (pair, "1:2"),
        (second, "2:3"),
    ] {
        accepts(&source(condition, bounds));
    }
    for (condition, bounds) in [
        (first, "0:2"),
        (pair, "1:3"),
        (pair, "0:*"),
        (second, "1:2"),
    ] {
        rejects(&source(condition, bounds), "constraint/requires.unmet");
    }
}

/// GEN-7c, GEN-16: a condition that a callee of another module states of each
/// type, or of each member by its key, alone or in a written type, is met by
/// the same one of the body's.
#[test]
fn a_requirement_of_each_member_is_compared_as_the_callee_reads_it() {
    let across = |callee: &str, own: &str| {
        check(&[
            (
                "a.hgl",
                &format!(
                    "module a\nexport operator allowed<T>(x: T) -> bool\n\
                     export const fn inner<...Ts>(x: tuple<...Ts>) -> i64 requires {callee} => 1\n"
                ),
            ),
            (
                "m.hgl",
                &format!(
                    "module m\nuse a as a\n\
                     const fn outer<...Us>(x: tuple<...Us>) -> i64 requires {own} => a::inner(x)\n"
                ),
            ),
        ])
    };
    let by_type = |of: &str, ty: &str| format!("each T in types({of}) {{ {ty} -> bool }}");
    let by_key = |of: &str, ty: &str| format!("each k in arg_keys({of}) {{ {ty} -> bool }}");
    for (callee, own) in [
        (by_type("Ts", "allowed(T)"), by_type("Us", "a::allowed(T)")),
        (
            by_key("Ts", "allowed(Ts[k])"),
            by_key("Us", "a::allowed(Us[k])"),
        ),
        (
            by_key("Ts", "allowed(list<Ts[k]>)"),
            by_key("Us", "a::allowed(list<Us[k]>)"),
        ),
    ] {
        let checked = across(&callee, &own);
        assert!(!checked.rejected, "{callee}\n{}", checked.report);
    }
    let other = across(
        &by_key("Ts", "allowed(Ts[k])"),
        &by_key("Us", "a::allowed(list<Us[k]>)"),
    );
    let codes: Vec<_> = other.findings.iter().map(|found| &found.code).collect();
    assert_eq!(codes, ["constraint/requires.unmet"], "{}", other.report);
    let listed = |of: &str| {
        format!("each k in arg_keys({of}) {{ list<{of}[k]> in {{list<i64>, list<str>}} }}")
    };
    accepts(&format!(
        "module m\nconst fn inner<...Ts>(x: tuple<...Ts>) -> i64 requires {} => 1\n\
         const fn outer<...Us>(x: tuple<...Us>) -> i64 requires {} => inner(x)\n",
        listed("Ts"),
        listed("Us")
    ));
}

/// A call of a function of two packs that states `condition`, `Ts` and `Vs`
/// of them, from one that has `outer` for its generics, inputs and `requires`.
fn passed_on(condition: &str, outer: (&str, &str, &str), given: &str) -> String {
    let (generics, inputs, requires) = outer;
    format!(
        "module m\nconst fn inner<...Ts, ...Vs>(x: tuple<...Ts>, y: tuple<...Vs>) -> i64\n    \
         requires {condition} => 1\n\
         const fn outer<{generics}>({inputs}) -> i64 {requires} => inner({given})\n"
    )
}

/// GEN-7c, GEN-17: a member that an instance may lack is not one of the
/// pack's types, alone or in a written type, and one of a pack given twice is
/// the same in both.
#[test]
fn a_member_that_an_instance_may_lack_meets_no_condition() {
    let unmet = "constraint/requires.unmet";
    let one = "x: tuple<...Us>";
    let two = "x: tuple<...Us>, y: tuple<...Ws>";
    let structs = "requires each T in types(Ws) { T in struct }";
    let of_other = "each k in arg_keys(Ts) { Vs[k] in struct }";
    rejects(
        &passed_on(of_other, ("...Us{2}, ...Ws", two, structs), "x, y"),
        unmet,
    );
    accepts(&passed_on(
        of_other,
        ("...Us{2}, ...Ws{2:*}", two, structs),
        "x, y",
    ));
    let own = "requires each T in types(Us) { T in struct }";
    accepts(&passed_on(of_other, ("...Us", one, own), "x, x"));
    accepts(&passed_on(of_other, ("...Us{0:2}", one, own), "x, x"));
    let listed = "each k in arg_keys(Ts) { list<Vs[k]> != i64 }";
    rejects(&passed_on(listed, ("...Us", one, ""), "x, ()"), unmet);
    accepts(&passed_on(listed, ("...Us", one, ""), "x, x"));
}

/// GEN-3, GEN-7c: two types of a pack passed on are one type only where they
/// are the same one of it.
#[test]
fn two_types_of_a_pack_passed_on_are_not_one() {
    let unmet = "constraint/requires.unmet";
    let same = "each k in arg_keys(Ts) { Vs[k] == Ts[k] }";
    for (generics, inputs, given, met) in [
        ("...Us", "x: tuple<...Us>", "x, x", true),
        ("...Us{2}", "x: tuple<...Us>", "x, x", true),
        (
            "...Us",
            "x: tuple<...Us>, y: tuple<...Us, i64>",
            "x, y",
            true,
        ),
        (
            "...Us",
            "x: tuple<...Us>, y: tuple<i64, ...Us>",
            "x, y",
            false,
        ),
        (
            "...Us, ...Ws",
            "x: tuple<...Us>, y: tuple<...Ws>",
            "x, y",
            false,
        ),
    ] {
        let source = passed_on(same, (generics, inputs, ""), given);
        if met {
            accepts(&source);
        } else {
            rejects(&source, unmet);
        }
    }
    let of_one = |condition: &str, generics: &str| {
        passed_on(condition, (generics, "x: tuple<...Us>", ""), "x, x")
    };
    let pairs =
        |relation: &str| format!("each T in types(Ts) {{ each S in types(Ts) {{ {relation} }} }}");
    for relation in [
        "T == S",
        "T is S",
        "T in {S, str}",
        "!(T != S)",
        "list<T> == list<S>",
    ] {
        rejects(&of_one(&pairs(relation), "...Us{2}"), unmet);
        accepts(&of_one(&pairs(relation), "...Us{0:1}"));
    }
    accepts(&of_one("each T in types(Ts) { T == T }", "...Us"));
    let by_key = "each k in arg_keys(Ts) { each j in arg_keys(Ts) { Ts[k] == Ts[j] } }";
    rejects(&of_one(by_key, "...Us{2}"), unmet);
    rejects(&of_one(by_key, "...Us"), unmet);
    let where_one =
        "each k in arg_keys(Ts) { each j in arg_keys(Ts) { k != j || Ts[k] == Ts[j] } }";
    accepts(&of_one(where_one, "...Us{2}"));
    let whole = "each k in arg_keys(Ts) { tuple<Ts[k]> == tuple<...Ts> }";
    rejects(&of_one(whole, "...Us{2}"), unmet);
}

/// GEN-7c, GEN-10a: whether one pack has the keys or the types of another is
/// told by the packs of the caller that both hold, whatever their lengths.
#[test]
fn two_packs_that_hold_one_of_the_callers_are_compared_by_it() {
    let one = "x: tuple<...Us>";
    let after = "x: tuple<...Us>, y: tuple<...Us, i64>";
    let before = "x: tuple<...Us>, y: tuple<i64, ...Us>";
    let longer = "x: tuple<i64, ...Us>, y: tuple<...Us>";
    let keys = "each k in arg_keys(Ts) { k in arg_keys(Vs) }";
    let types = "each T in types(Ts) { any V in types(Vs) { T == V } }";
    let by_key = "each k in arg_keys(Ts) { any j in arg_keys(Vs) { Ts[k] == Vs[j] } }";
    let listed = "each k in arg_keys(Ts) { list<Vs[k]> != i64 }";
    for generics in ["...Us", "...Us{0:2}", "...Us{2}", "...Us{1:*}"] {
        for condition in [keys, types, by_key, listed] {
            for (inputs, given) in [(one, "x, x"), (after, "x, y"), (before, "x, y")] {
                accepts(&passed_on(condition, (generics, inputs, ""), given));
            }
            let source = passed_on(condition, (generics, longer, ""), "x, y");
            rejects(&source, "constraint/requires.unmet");
        }
    }
    let none = "each k in arg_keys(Ts) { !(k in arg_keys(Vs)) }";
    accepts(&passed_on(none, ("...Us", one, ""), "x, ()"));
    rejects(
        &passed_on(none, ("...Us", one, ""), "x, x"),
        "constraint/requires.unmet",
    );
}

/// GEN-7c, TYPE-9, GEN-10d: where the lengths of a caller's pack do not judge
/// a condition, two types that may be one or a member of an entry that is not
/// known, it is read by the entries, and no key past them counts (#3010).
#[test]
fn a_condition_that_lengths_do_not_judge_is_read_by_the_entries() {
    let source = |condition: &str, (generics, inputs, given): (&str, &str, &str)| {
        format!(
            "module m\nenum Color {{ Red }}\nstruct Point {{ x: i64 }}\n\
             struct Row<...Rs> {{ r: tuple<...Rs> }}\n\
             const fn inner<...Ts, ...Vs, const N: i64 = 1>(x: tuple<...Ts>, y: tuple<...Vs>)\n    \
             -> i64 requires {condition} => 1\n\
             const fn outer<{generics}>({inputs}) -> i64 => inner({given})\n"
        )
    };
    let each = |condition: &str| format!("each k in arg_keys(Ts) {{ {condition} }}");
    let any = |condition: &str| format!("any k in arg_keys(Ts) {{ {condition} }}");
    let unmet = "constraint/requires.unmet";
    let one = "x: tuple<...Us>";
    let shifted = ("...Us", "x: tuple<...Us>, y: tuple<i64, ...Us>", "x, y");
    for condition in [
        "atomic<Vs[k]> != i64",
        "i64 != atomic<Vs[k]>",
        "!(atomic<Vs[k]> == i64)",
        "!(atomic<Vs[k]> in {str, i64})",
        "list<atomic<Vs[k]>> != list<i64>",
        "delta<Vs[k]> != i64",
        "type(N) != atomic<Vs[k]>",
        "!(type(N) == atomic<Vs[k]>)",
        "!(type(N) in {atomic<Vs[k]>, str})",
        "!(type(N) is atomic<Vs[k]>)",
        "type(N) != delta<Vs[k]>",
    ] {
        rejects(&source(&each(condition), shifted), unmet);
    }
    let of_enum = ("...Us", "x: tuple<...Us>, y: tuple<Color, ...Us>", "x, y");
    for condition in ["!(atomic<Vs[k]> in enum)", "!(delta<Vs[k]> in enum)"] {
        rejects(&source(&each(condition), of_enum), unmet);
        accepts(&source(&each(condition), shifted));
    }
    // The second key of the pack is no entry, so it does not make these hold.
    let two = ("...Us{2}", one, r#"(1, "a"), x"#);
    rejects(&source(&each("!(atomic<Vs[k]> is i64)"), two), unmet);
    let two = ("...Us{2}", "x: tuple<...Us>, y: tuple<i64, ...Us>", "x, y");
    rejects(&source(&any("atomic<Vs[k]> != i64"), two), unmet);
    let any_type = "each T in types(Ts) { any V in types(Vs) { atomic<V> != i64 } }";
    rejects(&source(any_type, ("...Us", one, "x, x")), unmet);
    for generics in ["...Us", "...Us{1}", "...Us{2}", "...Us{0:2}"] {
        for condition in [
            "tuple<...Ts> != Point",
            "!(tuple<...Ts> is Point)",
            "!(tuple<...Ts> in {Point, i64})",
            "Row<...Ts> != tuple<i64, i64>",
            "!(Row<...Ts> is Point)",
            "atomic<Ts[k]> != list<i64>",
            "tuple<...Vs> != tuple<Ts[k], i64, i64>",
        ] {
            accepts(&source(&each(condition), (generics, one, "x, x")));
        }
    }
}

/// GEN-3, GEN-7c, GEN-17: a condition is not met by the form of a type that
/// is not read, `strip_null(U)` or a member that an instance may not have.
/// Such a verdict is the entries' to give (#3010).
#[test]
fn a_type_that_is_not_read_meets_no_condition_by_its_form() {
    let source = |condition: &str, (generics, inputs, given): (&str, &str, &str)| {
        format!(
            "module m\nenum Color {{ Red }}\nabstract struct Base {{ b: i64 }}\n\
             struct Point {{ x: i64 }}\n\
             const fn inner<...Ts, ...Vs, const N: i64 = 1>(x: tuple<...Ts>, y: tuple<...Vs>)\n    \
             -> i64 requires {condition} => 1\n\
             const fn outer<{generics}>({inputs}) -> i64 => inner({given})\n"
        )
    };
    let each = |condition: &str| format!("each k in arg_keys(Ts) {{ {condition} }}");
    let any = |condition: &str| format!("any k in arg_keys(Ts) {{ {condition} }}");
    let unmet = "constraint/requires.unmet";
    for (given, category) in [
        ("Point?", "struct"),
        ("Color?", "enum"),
        ("Base?", "abstract struct"),
    ] {
        let condition = format!("!(strip_null(Vs[k]) in {category})");
        // The second key of the pack is no entry, so it does not meet the `any`.
        let two = format!("x: tuple<...Us>, y: tuple<{given}, ...Us>");
        rejects(&source(&any(&condition), ("...Us{2}", &two, "x, y")), unmet);
        let apart = format!("x: tuple<...Us>, y: tuple<{given}, ...Ws>");
        let apart = ("...Us, ...Ws", apart.as_str(), "x, y");
        rejects(&source(&each(&condition), apart), unmet);
        let nested = format!("each A in types(Ts) {{ {} }}", each(&condition));
        rejects(&source(&nested, apart), unmet);
        let other = ("...Us{2}", "x: tuple<...Us>, y: tuple<i64, ...Us>", "x, y");
        accepts(&source(&any(&condition), other));
        accepts(&source(&each(&condition), other));
    }
    let either = "!(strip_null(Vs[k]) in struct || strip_null(Vs[k]) in abstract struct)";
    let two = (
        "...Us{2}",
        "x: tuple<...Us>, y: tuple<Point?, ...Us>",
        "x, y",
    );
    rejects(&source(&any(either), two), unmet);
    // A set leaves out an alternative that supplies no type.
    let two = ("...Us{2}", "x: tuple<...Us>, y: tuple<i64?, ...Us>", "x, y");
    let left_out = "!(type(N) in {strip_null(Vs[k]), str})";
    rejects(&source(&any(left_out), two), unmet);

    // `Vs` is empty, so no instance with a member in `Ts` has `Vs[k]`. Each
    // call `one7(x, ())` has its own condition, and each is rejected.
    for member in [
        "list<Vs[k]>",
        "set<Vs[k]>",
        "tuple<Vs[k]>",
        "Vs[k]?",
        "strip_null(Vs[k])",
        "list<strip_null(Vs[k])>",
    ] {
        let mut conditions = Vec::new();
        for condition in [
            format!("!({member} in struct)"),
            format!("!({member} in enum)"),
            format!("!({member} in abstract struct)"),
            format!("{member} != i64"),
            format!("!({member} in {{i64, str}})"),
            format!("!({member} is i64)"),
        ] {
            conditions.extend([
                each(&condition),
                format!("each A in types(Ts) {{ {} }}", each(&condition)),
                format!("each A in types(Ts) {{ {} }}", any(&condition)),
                each(&format!("each F in field_types(Point) {{ {condition} }}")),
            ]);
        }
        let mut source = String::from("module m\nstruct Point { x: i64 }\n");
        for (at, condition) in conditions.iter().enumerate() {
            source += &format!(
                "const fn one{at}<...Ts, ...Vs>(x: tuple<...Ts>, y: tuple<...Vs>) -> i64\n    \
                 requires {condition} => 1\n\
                 const fn outer{at}<...Us>(x: tuple<...Us>) -> i64 => one{at}(x, ())\n"
            );
        }
        let checked = check(&[("m.hgl", &source)]);
        for (at, condition) in conditions.iter().enumerate() {
            let call = format!("one{at}(x, ())");
            let mut findings = checked.findings.iter();
            assert!(
                findings.any(|finding| {
                    finding.primary == call
                        && (finding.code == "type/pack.name" || finding.code == unmet)
                }),
                "{condition}: {}",
                checked.report
            );
        }
    }
    let none = ("...Us", "x: tuple<...Us>", "x, ()");
    for condition in ["list<Vs[k]> != i64", "!(list<Vs[k]> in struct)"] {
        accepts(&source(
            &each(condition),
            ("...Us", "x: tuple<...Us>", "x, x"),
        ));
        let guarded = format!("!(k in arg_keys(Vs)) || {condition}");
        accepts(&source(&each(&guarded), none));
    }
}
