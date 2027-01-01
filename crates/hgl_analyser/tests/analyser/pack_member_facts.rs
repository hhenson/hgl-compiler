//! What a `requires` over a type pack says of the pack and of its members in
//! the body, and of a call that passes the pack on (GEN-7, GEN-10, #2665).

use crate::common::check;

fn accepts(source: &str) {
    let checked = check(&[("m.hgl", source)]);
    assert!(!checked.rejected, "{}", checked.report);
}

fn rejects(source: &str, code: &str) {
    let checked = check(&[("m.hgl", source)]);
    let found: Vec<_> = checked.judging().map(|finding| &finding.code).collect();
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
const fn structs<...Ts>(x: tuple<...Ts>) -> i64 requires each k in arg_keys(Ts) { Ts[k] in struct } => 1
const fn by_type<...Us>(x: tuple<...Us>) -> i64 requires each U in types(Us) { U in struct } => structs(x)
const fn by_key<...Us>(x: tuple<...Us>) -> i64 requires each j in arg_keys(Us) { Us[j] in struct } => structs(x)
"#
    ));
}

/// GEN-7c: with no such statement the wrapper rejects where it is declared,
/// with no call of it (#693). Equivalent bounds on the wrapper, its
/// argument or its operator still suffice (#4102).
#[test]
fn a_condition_on_the_keys_of_a_pack_passed_on_rejects_where_it_is_not_stated() {
    let source = |wrapper: &str| {
        format!(
            "{FIRST_ONLY}struct Row<...Rs> requires each k in arg_keys(Rs) {{ k == 0 }} {{ r: tuple<...Rs> }}\n\
             operator op<...Us>(x: tuple<...Us>) -> i64 requires each j in arg_keys(Us) {{ j == 0 }}\n{wrapper} => inner(x)\n"
        )
    };
    for wrapper in [
        "const fn outer<...Us>(x: tuple<...Us>) -> i64",
        "const fn outer<...Us{2}>(x: tuple<...Us>) -> i64",
        "const fn outer<...Us>(x: tuple<i64, ...Us>) -> i64",
        "const fn outer<...Us, T>(x: tuple<...Us>, y: T) -> i64 requires T in struct",
        "const fn outer<...Us, ...Vs>(x: tuple<...Us>, y: tuple<...Vs>) -> i64 requires each j in arg_keys(Vs) { j == 0 }",
    ] {
        rejects(&source(wrapper), "constraint/requires.unmet");
    }
    for wrapper in [
        "const fn outer<...Us>(x: tuple<...Us>) -> i64 requires each j in arg_keys(Us) { j in {0} }",
        "const fn outer<...Us>(r: Row<...Us>, x: tuple<...Us>) -> i64",
        "impl const fn op<...Us>(x: tuple<...Us>) -> i64",
    ] {
        accepts(&source(wrapper));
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
operator inner<T>(x: T) -> bool
impl const fn inner<T>(x: T) -> bool requires allowed(T) -> bool => true
"#;

/// GEN-7b, GEN-7c, GEN-10: an `each` over the types states of a member that
/// the pack must have what it states of all: the types it may be, and the
/// operators that take it, which an operator's candidate asks (#723).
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
            refused,
        ),
        (
            "<...Us{1:*}>(x: tuple<...Us>) -> bool requires each U in types(Us) { allowed(U) -> bool || U == str } => inner(x[0])",
            refused,
        ),
        (
            "<...Us{1:*}, ...Vs{1:*}>(x: tuple<...Us>, y: tuple<...Vs>) -> bool requires each U in types(Vs) { allowed(U) -> bool } => inner(x[0])",
            refused,
        ),
        (
            "<...Us{1:*}>(x: tuple<...Us>) -> bool requires !each U in types(Us) { allowed(U) -> bool } => inner(x[0])",
            refused,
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

/// GEN-7b, condition 2, GEN-10: the body's own call of an operator that an
/// `each` over the types or the keys states by name is known of a guaranteed
/// member, and each instance selects its candidate (GEN-7e, #723).
#[test]
fn an_each_states_the_bodys_own_call_of_a_guaranteed_member() {
    accepts(&format!(
        "{DESCRIBE}{}",
        r#"const fn direct<...Us{1:*}>(x: tuple<...Us>) -> bool
    requires each U in types(Us) { allowed(U) -> bool } => allowed(x[0])
const fn by_key<...Us{2:*}>(x: tuple<...Us>) -> str
    requires each k in arg_keys(Us) { describe(Us[k]) -> str } => describe(x[1])
const fn implied<...Us>(x: tuple<...Us>) -> bool
    requires any V in types(Us) { V == i64 } && each U in types(Us) { allowed(U) -> bool } => allowed(x[0])
const fn both<...Us{1:*}>(x: tuple<...Us>) -> bool
    requires each U in types(Us) { allowed(U) -> bool && U == i64 || allowed(U) -> bool } => allowed(x[0])
fn graph<...Us{1:*}>(x: tuple<...Us>) -> bool
    requires each U in types(Us) { allowed(U) -> bool } => allowed(x[0])
test t {
    assert direct((1,))
    assert by_key((1, "x")) == "str"
    assert implied((1, 2))
}
"#
    ));
    for wrapper in [
        "<...Us>(x: tuple<...Us>, y: tuple<...Us>) -> bool requires any U in types(Us) { allowed(U) -> bool } => allowed(x[0])",
        "<...Us{1:*}>(x: tuple<...Us>) -> bool requires each U in types(Us) { allowed(U) -> bool || U == str } => allowed(x[0])",
        "<...Us{1:*}>(x: tuple<...Us>) -> bool requires !each U in types(Us) { allowed(U) -> bool } => allowed(x[0])",
        "<...Us{1:*}>(x: tuple<...Us>) -> str requires each U in types(Us) { allowed(U) -> bool } => describe(x[0])",
        "<...Us{1:*}, ...Vs{1:*}>(x: tuple<...Us>, y: tuple<...Vs>) -> bool requires each U in types(Vs) { allowed(U) -> bool } => allowed(x[0])",
    ] {
        rejects(
            &format!("{DESCRIBE}const fn outer{wrapper}\n"),
            "operator/operator.no_candidate",
        );
    }
    // The call that gives a type the operator does not take is held to it.
    rejects(
        &format!(
            "{DESCRIBE}const fn outer<...Us{{1:*}}>(x: tuple<...Us>) -> bool\n    \
             requires each U in types(Us) {{ allowed(U) -> bool }} => allowed(x[0])\n\
             test t {{ assert outer((\"a\",)) }}\n"
        ),
        "constraint/requires.unmet",
    );
}

/// GEN-7b: an operator on an entry of a type pack is known only where the
/// `requires` states it of that entry, as it is of a type parameter (#688).
#[test]
fn an_operator_on_a_pack_entry_needs_a_stated_candidate() {
    for wrapper in [
        "<...As>(args: ...As) -> i64 => args[0] + args[1]",
        "<...As{2:2}>(args: ...As) -> i64 => (args[0]) + 1",
        "<...As>(args: ...As) -> bool => 1 == args[-1]",
        "<...As>(args: ...As) -> i64 => -args[0]",
        "<...As>(args: ...{As}) -> i64 => args[\"x\"] * 2",
        "<...As>(args: ...As) -> str => describe(args[0])",
        "<...As>(args: ...As) -> i64 requires each A in types(As) { A in {i64, bool} } => args[0] + args[1]",
        "<...As{1:*}>(args: ...As) -> i64 requires each A in types(As) { A in struct } => args[0] + 1",
        "<...As>(args: ...As) -> i64 requires each A in types(As) { A in struct } => args[0] + 1",
        "<...As>(args: ...{As}) -> i64 requires each k in arg_keys(As) { As[k] in struct } => -args[\"x\"]",
        "<...As>(args: ...As) -> str requires each A in types(As) { allowed(A) -> bool } => describe(args[0])",
        "<...As>(args: ...As) -> str requires any A in types(As) { describe(A) -> str } => describe(args[0])",
        "<...As{1:*}>(args: ...As) -> str requires each A in types(As) { allowed(A) -> bool } => describe(args[0])",
    ] {
        rejects(
            &format!("{DESCRIBE}const fn outer{wrapper}\n"),
            "operator/operator.no_candidate",
        );
    }
    accepts(&format!(
        "{DESCRIBE}{}",
        r#"abstract struct Shape { sides: i64 }
struct Round : Shape {}
struct Plain {}
operator outline<T>(x: T) -> str
impl const fn outline(x: Shape) -> str => "shape"
impl const fn outline<T>(x: T) -> str requires T in struct => "struct"
const fn total<...As>(args: ...As) -> i64
    requires each A in types(As) { A == i64 } => args[0] + args[1]
const fn named<...As>(args: ...{As}) -> i64
    requires each A in types(As) { A == i64 } => args["x"] * 2
const fn text<...As>(args: ...As) -> str
    requires each A in types(As) { describe(A) -> str } => describe(args[0])
const fn keyed<...As>(args: ...{As}) -> i64
    requires each k in arg_keys(As) { add_(As[k], i64) -> i64 } => args["x"] + 1
const fn under<...As>(args: ...As) -> str
    requires each A in types(As) { A is Shape } => outline(args[0])
const fn within<...As>(args: ...{As}) -> str
    requires each A in types(As) { A in struct } => outline(args["x"])
const fn sure<...As{1:*}>(args: ...As) -> str
    requires each A in types(As) { describe(A) -> str } => describe(args[0])
test t {
    assert total(1, 2) == 3
    assert named(x: 4) == 8
    assert text("a") == "str"
    assert keyed(x: 1) == 2
    assert under(Round(sides: 0)) == "shape"
    assert within(x: Plain()) == "struct"
    assert sure(1, "a") == "i64"
}
"#
    ));
}

/// FN-19: an entry is of the type that the instance gives it, so what is made
/// of it beside an operator's use, a conversion or a call that takes any
/// type, is left to the instance.
#[test]
fn a_pack_entry_is_converted_in_the_instance() {
    let source = r#"module m
const fn price_of<R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> f64 => args["price"]
const fn scaled(price: f64, factor: f64) -> f64 => price * factor
const fn labelled(price: str) -> str => price
const fn first<...As>(args: ...As) -> i64 => args[0]
test t {
    assert price_of(scaled, 2.0, 4.0) == 2.0
    assert first(1) == 1
}
"#;
    accepts(source);
    rejects(
        &format!("{source}const fn wrong() -> f64 => price_of(labelled, \"a\")\n"),
        "type/type.mismatch",
    );
}

/// GEN-7b, GEN-7c: a function and an operator's candidate whose condition of
/// every type is the one that the body states take the whole pack. What the
/// function asks of an operator is left to each instance, whatever the body
/// states (GEN-7c, condition 6).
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
    let on = format!(
        "{shared}const fn on<...Us>(x: tuple<...Us>) -> i64\n    \
         requires each U in types(Us) {{ allowed(U) -> bool || U in {{str}} }} => whole(x)\n"
    );
    accepts(&on);
    rejects(
        &format!("{on}test t {{ assert on((\"a\",)) == 1 }}\n"),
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

/// GEN-7c, GEN-16: a condition that a candidate of another module states of each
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
                     export operator inner<T>(x: T) -> i64\n\
                     impl const fn inner<...Ts{{1:*}}>(x: tuple<...Ts>) -> i64 requires {callee} => 1\n"
                ),
            ),
            (
                "m.hgl",
                &format!(
                    "module m\nuse a as a\n\
                     const fn outer<...Us{{1:*}}>(x: tuple<...Us>) -> i64 requires {own} => a::inner(x)\n"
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
    let codes: Vec<_> = other.judging().map(|found| &found.code).collect();
    assert_eq!(
        codes,
        ["operator/operator.no_candidate"],
        "{}",
        other.report
    );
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

/// GEN-7b, condition 6, and GEN-16h: what a body states of each member answers
/// what a candidate asks only with the same options.
#[test]
fn a_requirement_of_each_member_is_compared_with_its_options() {
    let source = |own: &str| {
        format!(
            "module m\nenum Mode {{ fast, slow }}\n\
             operator paced<T, const mode: Mode = .fast>(value: T) -> T\n\
             operator one<T>(x: T) -> i64\n\
             impl const fn one<T>(x: T) -> i64 requires paced{{mode: .slow}}(T) -> T => 1\n\
             operator whole<T>(x: T) -> i64\n\
             impl const fn whole<...Ts{{1:*}}>(x: tuple<...Ts>) -> i64\n    \
             requires each T in types(Ts) {{ paced{{mode: .slow}}(T) -> T }} => 1\n\
             const fn of_member<...Us{{1:*}}>(x: tuple<...Us>) -> i64\n    \
             requires each U in types(Us) {{ {own} }} => one(x[0])\n\
             const fn of_pack<...Us{{1:*}}>(x: tuple<...Us>) -> i64\n    \
             requires each U in types(Us) {{ {own} }} => whole(x)\n"
        )
    };
    accepts(&source("paced{mode: .slow}(U) -> U"));
    for own in ["paced{mode: .fast}(U) -> U", "paced(U) -> U"] {
        let checked = check(&[("m.hgl", &source(own))]);
        let codes: Vec<_> = checked.judging().map(|found| &found.code).collect();
        let refused = "operator/operator.no_candidate";
        assert_eq!(codes, [refused, refused], "{}", checked.report);
    }
}

/// How the calls of `inner`, a function of two packs that states a condition,
/// read from each of `callers`: its generics, its inputs and what it gives. A
/// table has a row for each condition and in it a sign for each caller: `+`
/// accepted, `-` `requires.unmet`, `m` a member that is missing.
fn assert_answers(callers: &[(&str, &str, &str)], table: &[(&str, &str)]) {
    let mut source = String::from(
        "module m\nenum Color { Red }\nabstract struct Base { b: i64 }\nstruct Point { x: i64 }\n\
         operator allowed<T>(x: T) -> bool\nimpl const fn allowed(x: i64) -> bool => true\n",
    );
    let before = source.lines().count();
    for (row, (_, condition)) in table.iter().enumerate() {
        source += &format!(
            "const fn inner{row}<...Ts, ...Vs, const N: i64 = 1>(x: tuple<...Ts>, y: tuple<...Vs>) -> i64 requires {condition} => 1\n"
        );
        for (column, (generics, inputs, given)) in callers.iter().enumerate() {
            source += &format!(
                "const fn outer{row}_{column}<{generics}>({inputs}) -> i64 => inner{row}({given})\n"
            );
        }
    }
    let checked = check(&[("m.hgl", &source)]);
    let mut found = vec![vec!['+'; callers.len() + 1]; table.len()];
    for finding in checked.judging() {
        let line = finding
            .at
            .split(':')
            .nth(1)
            .and_then(|line| line.parse().ok());
        let at = line
            .map(|line: usize| line - 1 - before)
            .expect(&finding.at);
        let sign = &mut found[at / (callers.len() + 1)][at % (callers.len() + 1)];
        *sign = match finding.code.as_str() {
            "constraint/requires.unmet" if *sign == '+' => '-',
            "type/pack.name" if *sign == '+' => 'm',
            _ => '?',
        };
    }
    let wrong: Vec<_> = (table.iter().zip(&found))
        .map(|((wanted, condition), found)| (format!("+{wanted}"), found, condition))
        .filter(|(wanted, found, _)| !wanted.chars().eq(found.iter().copied()))
        .map(|(wanted, found, condition)| {
            format!(
                "{wanted} wanted, {} found: {condition}",
                String::from_iter(found)
            )
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// GEN-7c, GEN-10a, GEN-17: the conditions that are proved for packs of any
/// length at once, and the same for an empty pack and for a tuple of the types
/// of named inputs, whose keys are positions.
#[test]
fn a_listed_condition_on_the_keys_is_read_by_every_instance() {
    assert_answers(
        &[
            ("...Us", "x: tuple<...Us>", "x, x"),
            ("...Us{0:1}", "x: tuple<...Us>", "x, (1,)"),
            ("...Us{2}", "x: tuple<...Us>", "x, (1,)"),
            ("...Us{2}", "x: tuple<...Us>", "(1, 2), x"),
            ("...Us", "x: tuple<...Us>, y: tuple<...Us, i64>", "x, y"),
            ("...Us", "x: tuple<...Us>, y: tuple<i64, ...Us>", "x, y"),
            ("...Us, ...Ws", "x: tuple<...Us>, y: tuple<...Ws>", "x, y"),
            (
                "...Us, ...Ws",
                "x: tuple<...Us, ...Ws>, y: tuple<...Ws, ...Us>",
                "x, y",
            ),
            ("...Us", "x: tuple<...Us>", "x, ()"),
            ("...Us", "x: tuple<...Us>, args: ...{Us}", "x, (1,)"),
        ],
        &[
            ("-+--------", "each k in arg_keys(Ts) { k == 0 }"),
            ("-+--------", "each k in arg_keys(Ts) { 0 == k }"),
            ("----------", "each k in arg_keys(Ts) { k == 1 }"),
            ("++-+++-+--", "each k in arg_keys(Ts) { k in arg_keys(Vs) }"),
            ("++++++++++", "each k in arg_keys(Ts) { k in arg_keys(Ts) }"),
            ("+-m-+---m-", "each k in arg_keys(Ts) { Vs[k] == Ts[k] }"),
            (
                "-+--------",
                "each k in arg_keys(Ts) { k == 0 && k in arg_keys(Vs) }",
            ),
            (
                "+---+-----",
                "each k in arg_keys(Ts) { k in arg_keys(Vs) && Vs[k] == Ts[k] }",
            ),
            ("+-++---++-", "each j in arg_keys(Vs) { j in arg_keys(Ts) }"),
            (
                "+---mm----",
                "each k in arg_keys(Ts) { k in arg_keys(Vs) } && each j in arg_keys(Vs) { Ts[j] == Vs[j] }",
            ),
        ],
    );
}

/// GEN-7c, GEN-10d, GEN-17: any other condition is read for each length its
/// packs can have, and is met where no instance fails it (#3010). The answers
/// were compared with those of concrete calls. A defaulted value parameter
/// counts with its default (GEN-2d). What a conjunct asks of an operator is
/// left to each instance.
#[test]
fn a_condition_that_is_not_listed_is_read_for_each_length_of_the_packs() {
    assert_answers(
        &[
            ("...Us", "x: tuple<...Us>", "x, x"),
            ("...Us{2}", "x: tuple<...Us>", r#"x, (1, "a")"#),
            ("...Us", "x: tuple<...Us>", "x, ()"),
            ("...Us", "x: tuple<...Us>, y: tuple<i64, ...Us>", "x, y"),
            (
                "...Us{2}",
                "x: tuple<...Us>, y: tuple<Point?, ...Us>",
                "x, y",
            ),
            (
                "...Us, ...Ws",
                "x: tuple<...Us>, y: tuple<Point?, ...Ws>",
                "x, y",
            ),
            ("...Us", "x: tuple<...Us>, y: tuple<Color, ...Us>", "x, y"),
            (
                "...Us, ...Ws{1:*}",
                "x: tuple<...Us>, y: tuple<...Ws>",
                "x, y",
            ),
            ("...Us{0:2}", "x: tuple<...Us>", "(1, 2), x"),
            ("...Us", "x: tuple<...Us>, args: ...{Us}", "x, x"),
        ],
        &[
            // `strip_null` and the categories.
            (
                "-+m-------",
                "each k in arg_keys(Ts) { !(strip_null(Vs[k]) in struct) }",
            ),
            (
                "-+m-------",
                "each k in arg_keys(Ts) { !(strip_null(Vs[k]) in enum) }",
            ),
            (
                "-+m-------",
                "each k in arg_keys(Ts) { !(strip_null(Vs[k]) in abstract struct) }",
            ),
            (
                "--m-------",
                "each k in arg_keys(Ts) { strip_null(Vs[k]) in struct }",
            ),
            ("--m-------", "each k in arg_keys(Ts) { Vs[k] in struct }"),
            ("-+m-------", "each k in arg_keys(Ts) { !(Vs[k] in enum) }"),
            (
                "--m-------",
                "each k in arg_keys(Ts) { Vs[k] in struct || Vs[k] in abstract struct }",
            ),
            (
                "++m++-+--+",
                "each k in arg_keys(Ts) { !(list<Vs[k]> in struct) }",
            ),
            (
                "-+m-------",
                "each k in arg_keys(Ts) { !(atomic<Vs[k]> in enum) }",
            ),
            (
                "-+m-------",
                "each k in arg_keys(Ts) { !(delta<Vs[k]> in enum) }",
            ),
            (
                "-+m-------",
                "any k in arg_keys(Ts) { !(strip_null(Vs[k]) in struct) }",
            ),
            ("--m-------", "any k in arg_keys(Ts) { Vs[k] in struct }"),
            (
                "-++-------",
                "each V in types(Vs) { !(strip_null(V) in struct) }",
            ),
            // Two types that are compared, one of them written or built.
            ("--m-------", "each k in arg_keys(Ts) { Vs[k] == i64 }"),
            ("--m-------", "each k in arg_keys(Ts) { Vs[k] != i64 }"),
            ("--m-------", "each k in arg_keys(Ts) { Vs[k] != Ts[k] }"),
            ("--m-------", "each k in arg_keys(Ts) { !(Vs[k] == Ts[k]) }"),
            (
                "----------",
                "each k in arg_keys(Ts) { (Vs[k]) == (Ts[k]) }",
            ),
            ("+-m------+", "each k in arg_keys(Ts) { Vs[k] is Ts[k] }"),
            ("--m-------", "each k in arg_keys(Ts) { !(Vs[k] is i64) }"),
            (
                "+-m------+",
                "each k in arg_keys(Ts) { list<Vs[k]> == list<Ts[k]> }",
            ),
            ("+-m------+", "each k in arg_keys(Ts) { Vs[k]? == Ts[k]? }"),
            (
                "++m++-+--+",
                "each k in arg_keys(Ts) { list<Vs[k]> != i64 }",
            ),
            ("++m++-+--+", "each k in arg_keys(Ts) { set<Vs[k]> != i64 }"),
            (
                "++m++-+--+",
                "each k in arg_keys(Ts) { tuple<Vs[k]> != i64 }",
            ),
            ("++m++-+--+", "each k in arg_keys(Ts) { Vs[k]? != i64 }"),
            (
                "+-m------+",
                "each k in arg_keys(Ts) { strip_null(Vs[k]) == strip_null(Ts[k]) }",
            ),
            (
                "++m++-+--+",
                "each k in arg_keys(Ts) { list<strip_null(Vs[k])> != i64 }",
            ),
            (
                "--m-------",
                "each k in arg_keys(Ts) { atomic<Vs[k]> != i64 }",
            ),
            (
                "--m-------",
                "each k in arg_keys(Ts) { delta<Vs[k]> != i64 }",
            ),
            (
                "+--------+",
                "each k in arg_keys(Ts) { tuple<...Ts> == tuple<...Vs> }",
            ),
            (
                "--+++-+---",
                "each k in arg_keys(Ts) { tuple<...Ts> != tuple<...Vs> }",
            ),
            (
                "-++-+++---",
                "each k in arg_keys(Ts) { tuple<...Vs> != tuple<i64, i64> }",
            ),
            ("+--------+", "tuple<...Ts> == tuple<...Vs>"),
            // Sets of types and of keys.
            (
                "--m-------",
                "each k in arg_keys(Ts) { Vs[k] in {i64, Point?} }",
            ),
            (
                "--m-------",
                "each k in arg_keys(Ts) { !(Vs[k] in {i64, str}) }",
            ),
            (
                "+-m------+",
                "each k in arg_keys(Ts) { Vs[k] in {Ts[k], str} }",
            ),
            (
                "--m-------",
                "each k in arg_keys(Ts) { !(type(N) in {strip_null(Vs[k]), str}) }",
            ),
            (
                "--m-------",
                "each k in arg_keys(Ts) { !(type(N) in {atomic<Vs[k]>, str}) }",
            ),
            ("-+--+---+-", "each k in arg_keys(Ts) { k in {0, 1} }"),
            ("-+--+---+-", "each k in arg_keys(Ts) { !(k in {5}) }"),
            (
                "-+m-+-----",
                "any k in arg_keys(Ts) { !(type(N) in {strip_null(Vs[k]), str}) }",
            ),
            // A value parameter.
            ("--m-------", "each k in arg_keys(Ts) { type(N) == Vs[k] }"),
            (
                "--m-------",
                "each k in arg_keys(Ts) { type(N) != atomic<Vs[k]> }",
            ),
            (
                "--m-------",
                "each k in arg_keys(Ts) { !(type(N) is Vs[k]) }",
            ),
            ("----------", "each k in arg_keys(Ts) { k == N }"),
            // Every caller omits N, so N == 1 leaves the key test unchanged.
            ("++++++++++", "each k in arg_keys(Ts) { N == 1 }"),
            ("----------", "each k in arg_keys(Ts) { N == 2 }"),
            ("++-++-+--+", "each k in arg_keys(Ts) { k in arg_keys(Vs) }"),
            (
                "++-++-+--+",
                "each k in arg_keys(Ts) { k in arg_keys(Vs) && N == 1 }",
            ),
            (
                "++-++-+--+",
                "each k in arg_keys(Ts) { 1 == N && k in arg_keys(Vs) }",
            ),
            (
                "++-++-+--+",
                "each k in arg_keys(Ts) { k in arg_keys(Vs) } && N == 1",
            ),
            (
                "++-++-+--+",
                "N == 1 && each k in arg_keys(Ts) { k in arg_keys(Vs) }",
            ),
            // Keys: another relation, a computed key, a written one.
            ("----------", "each k in arg_keys(Ts) { k != 0 }"),
            ("----------", "each k in arg_keys(Ts) { k == -1 }"),
            ("----------", "each k in arg_keys(Ts) { k == 0 + 0 }"),
            ("++++++++++", "each k in arg_keys(Ts) { k == k }"),
            (
                "--+-------",
                "each k in arg_keys(Ts) { !(k in arg_keys(Vs)) }",
            ),
            ("++-+++++-+", "each k in arg_keys(Ts) { 0 in arg_keys(Vs) }"),
            ("----------", "each k in arg_keys(Ts) { Vs[0] == Ts[0] }"),
            ("----------", "each k in arg_keys(Ts) { Vs[0] == Ts[k] }"),
            ("----------", "each k in arg_keys(Ts) { Vs[1] == i64 }"),
            ("-+-+++++--", "0 in arg_keys(Vs)"),
            ("----------", "Vs[0] == i64"),
            // `!`, `||` and `any` round what is listed.
            (
                "++-++-+--+",
                "each k in arg_keys(Ts) { !!(k in arg_keys(Vs)) }",
            ),
            (
                "++-++-+--+",
                "each k in arg_keys(Ts) { k in arg_keys(Vs) || k == 0 }",
            ),
            (
                "+--------+",
                "each k in arg_keys(Ts) { k == 0 || Vs[k] == Ts[k] }",
            ),
            (
                "+-+------+",
                "each k in arg_keys(Ts) { !(k in arg_keys(Vs)) || Vs[k] == Ts[k] }",
            ),
            (
                "++++++++++",
                "each k in arg_keys(Ts) { !(k in arg_keys(Vs)) || list<Vs[k]> != i64 }",
            ),
            ("-+--+-----", "any k in arg_keys(Ts) { k in arg_keys(Vs) }"),
            ("-+--+---+-", "any k in arg_keys(Ts) { k == 1 }"),
            ("--m-------", "any k in arg_keys(Ts) { Vs[k] == Ts[k] }"),
            ("-+--+---+-", "!each k in arg_keys(Ts) { k == 0 }"),
            ("----------", "!any k in arg_keys(Ts) { k != 0 }"),
            (
                "++-++-+--+",
                "each k in arg_keys(Ts) { k == 0 } || each k in arg_keys(Ts) { k in arg_keys(Vs) }",
            ),
            // One part off the list, the rest on it.
            (
                "----------",
                "each k in arg_keys(Ts) { k in arg_keys(Vs) && Vs[k] in struct }",
            ),
            (
                "-+--------",
                "each k in arg_keys(Ts) { k in arg_keys(Vs) && !(strip_null(Vs[k]) in struct) }",
            ),
            (
                "--m-------",
                "each k in arg_keys(Ts) { Vs[k] == Ts[k] && Vs[k] != str }",
            ),
            (
                "++-++-+--+",
                "each k in arg_keys(Ts) { k in arg_keys(Vs) } && each k in arg_keys(Ts) { !(list<Vs[k]> in struct) }",
            ),
            (
                "-+--+-----",
                "each k in arg_keys(Ts) { k in arg_keys(Vs) } && any k in arg_keys(Ts) { k == 0 }",
            ),
            (
                "----------",
                "each k in arg_keys(Ts) { k in arg_keys(Vs) } && each V in types(Vs) { V != str }",
            ),
            // Another quantifier, and one within one.
            ("++++++++++", "each T in types(Ts) { T == T }"),
            ("----------", "each T in types(Ts) { T in struct }"),
            ("-+--+---+-", "any T in types(Ts) { T == T }"),
            (
                "+--++-+--+",
                "each T in types(Ts) { any V in types(Vs) { T == V } }",
            ),
            (
                "--------+-",
                "each T in types(Ts) { each S in types(Ts) { T == S } }",
            ),
            (
                "-+--+++---",
                "each T in types(Ts) { any V in types(Vs) { atomic<V> != i64 } }",
            ),
            (
                "++-++-+--+",
                "each T in types(Ts) { each k in arg_keys(Ts) { k in arg_keys(Vs) } }",
            ),
            (
                "++m++-+--+",
                "each T in types(Ts) { each k in arg_keys(Ts) { list<Vs[k]> != i64 } }",
            ),
            (
                "-+m-------",
                "each T in types(Ts) { each k in arg_keys(Ts) { !(strip_null(Vs[k]) in struct) } }",
            ),
            (
                "--+-------",
                "each k in arg_keys(Ts) { each j in arg_keys(Vs) { Vs[j] == Ts[k] } }",
            ),
            (
                "+--++-+--+",
                "each k in arg_keys(Ts) { any j in arg_keys(Vs) { Vs[j] == Ts[k] } }",
            ),
            (
                "++-++-+--+",
                "each k in arg_keys(Ts) { each j in arg_keys(Ts) { j in arg_keys(Vs) } }",
            ),
            (
                "--m-------",
                "each k in arg_keys(Ts) { each F in field_types(Point) { F != Vs[k] } }",
            ),
            (
                "++-++-+--+",
                "each F in field_types(Point) { each k in arg_keys(Ts) { k in arg_keys(Vs) } }",
            ),
            // A named operator: each instance judges it (GEN-7c, condition 6).
            (
                "++++++++++",
                "each k in arg_keys(Ts) { allowed(Vs[k]) -> bool }",
            ),
            (
                "++++++++++",
                "each k in arg_keys(Ts) { !(allowed(Vs[k]) -> bool) }",
            ),
            (
                "++++++++++",
                "each k in arg_keys(Ts) { k in arg_keys(Vs) && allowed(Ts[k]) -> bool }",
            ),
        ],
    );
}

/// GEN-7c, GEN-10d, GEN-17, TYPE-9, TYPE-16: two types that may be one are not
/// told apart, and an unknown entry is not read as the first (#3010).
#[test]
fn a_pack_passed_on_is_not_told_apart_from_what_an_instance_gives() {
    let program = |quantifier: &str, asked: &str, outer: &str| {
        format!(
            "module m\nenum Color {{ Red }}\nstruct Point {{ x: i64 }}\n\
             struct Row<...Rs> {{ r: tuple<...Rs> }}\n\
             abstract struct Base<...Rs> {{ r: tuple<...Rs> }}\n\
             struct Kid<...Ks> : Base<...Ks> {{}}\n\
             const fn inner<...Ts, ...Vs, const N: i64 = 1>(x: tuple<...Ts>, y: tuple<...Vs>) -> i64 \
             requires {quantifier} k in arg_keys(Ts) {{ {asked} }} => 1\n\
             const fn outer<{outer}\n"
        )
    };
    let same = "...Us>(x: tuple<...Us>) -> i64 => inner(x, x)";
    let point = "Point?, ...Us>) -> i64 => inner(x, y)";
    let after = |first: &str| {
        format!("...Us>(x: tuple<...Us>, y: tuple<{first}, ...Us>) -> i64 => inner(x, y)")
    };
    for asked in [
        "Row<...Ts> != Row<i64, i64>",
        "!(Kid<...Ts> is Base<i64, i64>)",
        "tuple<...Ts> != tuple<i64, i64>",
        "k in {0, 1}",
        "k != 1",
        "k + 1 != 5",
    ] {
        rejects(&program("each", asked, same), "constraint/requires.unmet");
    }
    for (quantifier, asked, outer) in [
        ("each", "Vs[k] == i64", after("i64")),
        ("each", "Vs[k] in enum", after("Color")),
        ("each", "type(N) != atomic<Vs[k]>", after("i64")),
        ("each", "!(atomic<Vs[k]> in enum)", after("Color")),
        (
            "any",
            "!(strip_null(Vs[k]) in struct)",
            format!("...Us{{2}}>(x: tuple<...Us>, y: tuple<{point}"),
        ),
        (
            "each",
            "!(strip_null(Vs[k]) in struct)",
            "...Us, ...Ws>(x: tuple<...Us>, y: tuple<Point?, ...Ws>) -> i64 => inner(x, y)"
                .to_string(),
        ),
    ] {
        rejects(
            &program(quantifier, asked, &outer),
            "constraint/requires.unmet",
        );
    }
    for asked in [
        "tuple<...Ts> != Point",
        "atomic<Vs[k]> != list<i64>",
        "list<Vs[k]> != i64",
        "Row<...Ts> != Point",
        "!(atomic<Vs[k]> in struct)",
    ] {
        accepts(&program("each", asked, same));
    }
    // More lengths than are tried, or a number past them, is not known.
    rejects(
        &program("each", "k != 1000000", same),
        "constraint/requires.unmet",
    );
    accepts(&program(
        "each",
        "k != 1000000",
        "...Us{0:3}>(x: tuple<...Us>) -> i64 => inner(x, x)",
    ));
}

/// GEN-7c, GEN-10a: two packs differ in length by what their bounds say, and a
/// pack too long to be read for is not told, without its entries being made.
#[test]
fn a_pack_passed_on_keeps_the_lengths_its_bounds_say() {
    let program = |asked: &str, packs: &str, x: &str, y: &str| {
        format!(
            "module m\nconst fn inner<...Ts, ...Vs>(x: tuple<...Ts>, y: tuple<...Vs>) -> i64 \
             requires each k in arg_keys(Ts) {{ {asked} }} => 1\n\
             const fn outer<{packs}>(x: tuple<{x}>, y: tuple<{y}>) -> i64 => inner(x, y)\n"
        )
    };
    // The double negation is no listed form.
    let has = "!!(k in arg_keys(Vs))";
    let unmet = "constraint/requires.unmet";
    for (asked, packs, x, y) in [
        (has, "...Us{6}, ...Ws{5}", "...Us", "...Ws"),
        (has, "...Us{6}, ...Ws{5:*}", "...Us", "...Ws"),
        (has, "...A{3}, ...B{3}, ...Ws{0:5}", "...A, ...B", "...Ws"),
        (
            "!(tuple<...Ts> == tuple<...Vs>)",
            "...Us{6}, ...Ws{5:6}",
            "...Us",
            "...Ws",
        ),
        // A pack that stands twice counts twice, in the call or the condition.
        (has, "...Us{6}, ...Ws", "...Ws", "...Us, ...Us"),
        (
            "!(tuple<...Ts, ...Ts> == tuple<...Vs>)",
            "...Us{6}, ...Ws",
            "...Us",
            "...Ws",
        ),
        ("k != 127", "...Us{0:128}", "...Us", "...Us"),
        ("k != 200000000", "...Us{200000001}", "...Us", "...Us"),
        ("k != 200000000", "...Us{200000000:*}", "...Us", "...Us"),
    ] {
        rejects(&program(asked, packs, x, y), unmet);
    }
    for (asked, packs, x, y) in [
        (has, "...Us{5}, ...Ws{6}", "...Us", "...Ws"),
        (has, "...A{2}, ...B{1:2}, ...Ws{4:*}", "...A, ...B", "...Ws"),
        (
            "!(tuple<...Ts> == tuple<...Vs>)",
            "...Us{6}, ...Ws{5}",
            "...Us",
            "...Ws",
        ),
        (has, "...Us{6}, ...Ws{0:12}", "...Ws", "...Us, ...Us"),
        ("list<Vs[k]> != i64", "...Us{40}", "...Us", "...Us"),
        // Each length takes the passes of its own entries, not of the most.
        ("k != 128", "...Us{0:128}", "...Us", "...Us"),
        ("k != 250", "...Us{0:250}", "...Us", "...Us"),
    ] {
        accepts(&program(asked, packs, x, y));
    }
}

/// GEN-10a, GEN-17a: a pass over a forwarded named pack witnesses an
/// entry in either view. The relay is checked without any call to it.
#[test]
fn a_named_pack_has_a_key_on_each_type_pass() {
    let relay = |condition: &str| {
        format!(
            "module m\nconst fn need<...Ts>(xs: ...{{Ts}}) -> i64\n    requires {condition} => 1\n\
             const fn relay<...Us>(xs: ...{{Us}}) -> i64 => need(...xs)\n"
        )
    };
    accepts(&relay(
        "each T in types(Ts) { any k in arg_keys(Ts) { k == k } }",
    ));
    accepts(&relay(
        "each k in arg_keys(Ts) { any T in types(Ts) { T == T } }",
    ));

    // The pack can still be empty outside the pass, and no name is fixed.
    for condition in [
        "any k in arg_keys(Ts) { k == k }",
        "each T in types(Ts) { any k in arg_keys(Ts) { k == \"price\" } }",
        "each T in types(Ts) { any k in arg_keys(Ts) { k != k } }",
    ] {
        rejects(&relay(condition), "constraint/requires.unmet");
    }
}

/// GEN-7c, GEN-17a, FN-19b: a named pack passed on beside a positional one does
/// not fix the length of that one, and which names it has is not known.
#[test]
fn a_named_pack_passed_on_hides_nothing_of_a_positional_one() {
    let both = |asked: &str, bounds: &str| {
        format!(
            "module m\nconst fn inspect<...As, ...Ks>(args: ...As, kwargs: ...{{Ks}}) -> i64 \
             requires {asked} => 1\n\
             const fn pass<...As{bounds}, ...Ks>(args: ...As, kwargs: ...{{Ks}}) -> i64 => inspect(...args, ...kwargs)\n"
        )
    };
    // GEN-10a: visiting As at position zero supplies no key for Ks.
    let separate = "each T in types(As) { any k in arg_keys(Ks) { k == k } }";
    rejects(&both(separate, "{1}"), "constraint/requires.unmet");
    let apart = "each k in arg_keys(As) { k != 1 } && each j in arg_keys(Ks) { j == j }";
    rejects(&both(apart, ""), "constraint/requires.unmet");
    accepts(&both(apart, "{0:1}"));
    // GEN-17a, conditions 3 and 4: a name is no position, whatever name it is.
    let shared = "each k in arg_keys(Ks) { k in arg_keys(As) }";
    rejects(&both(shared, "{1}"), "constraint/requires.unmet");
    accepts(&both("each k in arg_keys(Ks) { k in arg_keys(Ks) }", "{1}"));
    accepts(&both(
        "each k in arg_keys(Ks) { !(k in arg_keys(As)) }",
        "{1}",
    ));
    accepts(&both(
        "each k in arg_keys(As) { !(k in arg_keys(Ks)) }",
        "{2}",
    ));
    let named = |asked: &str, stated: &str| {
        format!(
            "module m\nstruct Tag<const s: str> {{ x: i64 }}\n\
             const fn take<...Ts>(args: ...{{Ts}}) -> i64 requires each k in arg_keys(Ts) {{ {asked} }} => 1\n\
             const fn pass<...Us>(args: ...{{Us}}) -> i64{stated} => take(...args)\n"
        )
    };
    for asked in [
        "k in {0, 1}",
        "!(k in {0, \"b\"})",
        "!(k in {\"a\", \"b\"})",
        "k != \"a\"",
        "Tag<k> != Tag<\"a\">",
        "each j in arg_keys(Ts) { k == j }",
    ] {
        rejects(&named(asked, ""), "constraint/requires.unmet");
    }
    for asked in ["k == k && k in {k}", "!(k in {0, 1})", "k != 1"] {
        accepts(&named(asked, ""));
    }
    // A tuple of the types, or a function that takes them, may give a position.
    let mixed = |asked: &str| {
        format!(
            "module m\nconst fn take<...Ts>(t: tuple<...Ts>, args: ...{{Ts}}) -> i64 \
             requires each k in arg_keys(Ts) {{ {asked} }} => 1\n\
             const fn pass<...Us>(t: tuple<...Us>, args: ...{{Us}}) -> i64 => take(t, ...args)\n"
        )
    };
    rejects(&mixed("!(k in {0, 1})"), "constraint/requires.unmet");
    let callback = |asked: &str| {
        let shape = "<R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> R";
        format!(
            "module m\nconst fn need{shape} requires {asked} => f(...args)\n\
             const fn relay{shape} => need(f, ...args)\n"
        )
    };
    // FN-8b: the arguments of `f` are among its inputs, and not all of them.
    accepts(&callback("each k in arg_keys(As) { k in arg_keys(Ps) }"));
    for asked in [
        "each k in arg_keys(Ps) { k in arg_keys(As) }",
        "each k in arg_keys(As) { !(k in {0, 1}) }",
    ] {
        rejects(&callback(asked), "constraint/requires.unmet");
    }
    accepts(&named(
        "k in {0, 1}",
        " requires each k in arg_keys(Us) { k in {0, 1} }",
    ));
}

/// GEN-2, GEN-17a, FN-8c: of several functions that read a pack the first names
/// its entries. The arguments of another are not among those names.
#[test]
fn the_arguments_of_a_function_are_keys_of_the_pack_that_it_names() {
    let program = |of: &str, given: &str| {
        format!(
            "module m\n\
             const fn need<...Ps, ...As>(f: const fn(...{{Ps}}) -> i64, args: ...{{As}}) -> i64 \
             requires each k in arg_keys(As) {{ k in arg_keys(Ps) }} => 1\n\
             const fn relay<...Ps, ...As>(f: const fn(...{{Ps}}) -> i64, g: const fn(...{{Ps}}) -> i64, args: ...{{As for {of}}}) -> i64 \
             => need({given}, ...args)\n"
        )
    };
    accepts(&program("f", "f"));
    for (of, given) in [("g", "f"), ("f", "g"), ("g", "g")] {
        rejects(&program(of, given), "constraint/requires.unmet");
    }
}

/// GEN-7d, GEN-10, EXPR-5: a guaranteed positional member can
/// be passed or returned as the struct bound stated for every type.
#[test]
fn indexed_pack_values_fit_their_stated_struct() {
    accepts(
        r#"module m
abstract struct Shape { name: str }
struct Round : Shape { radius: f64 }
const fn name_of(shape: Shape) -> str => shape.name
const fn first_name<...Ts{1:*}>(items: tuple<...Ts>) -> str
    requires each T in types(Ts) { T is Shape }
=> name_of(items[0])
const fn first_shape<...Ts>(items: ...Ts) -> Shape
    requires any T in types(Ts) { T is Shape } && each T in types(Ts) { T is Shape }
=> items[0]
const FIRST: i64 = 0
const fn first_equal<...Ts{1:*}>(items: tuple<...Ts>) -> Shape
    requires Round == Ts[FIRST]
=> items[0]
"#,
    );
}

/// GEN-7c, GEN-10d: each wrapper admits a third key (#4102).
#[test]
fn a_third_key_can_reach_the_callee() {
    for wrapper in [
        "const fn outer<...Us>(x: tuple<...Us>) -> i64 requires each j in arg_keys(Us) { j != 7 } => inner(x)",
        "struct Row<...Rs> { r: tuple<...Rs> }\nconst fn outer<...Us>(row: Row<...Us>) -> i64 => inner(row.r)",
        "operator op<...Us>(x: tuple<...Us>) -> i64\nimpl const fn op<...Us>(x: tuple<...Us>) -> i64 => inner(x)",
    ] {
        rejects(
            &format!(
                "module m\nconst fn inner<...Ts>(x: tuple<...Ts>) -> i64 requires each k in arg_keys(Ts) {{ k in {{0, 1}} }} => 1\n{wrapper}\n"
            ),
            "constraint/requires.unmet",
        );
    }
}

/// GEN-7c, GEN-10a: distinct entries can have different types even where
/// only the caller knows their names (#4384).
#[test]
fn two_named_entries_need_not_have_the_same_type() {
    for (given, received) in [("...{Us}", "...{Ts}"), ("...Us", "...Ts")] {
        let source = format!("module m
const fn need<...Ts>(xs: {received}) -> i64 requires each T in types(Ts) {{ each S in types(Ts) {{ T == S }} }} => 1
const fn relay<...Us{{2}}>(xs: {given}) -> i64 => need(...xs)
");
        rejects(&source, "constraint/requires.unmet");
        accepts(&source.replace("{2}", "{1}"));
    }
}

/// FN-19b, GEN-10a: the fixed parameter leaves no witness (#4373).
#[test]
fn a_fixed_parameter_can_take_the_whole_pack() {
    let source = "module m
const fn need<H, ...Ts>(h: H, xs: ...Ts) -> i64 requires any T in types(Ts) { T == T } => 1
const fn relay<...Us{1}>(xs: ...Us) -> i64 => need(...xs)
";
    rejects(source, "constraint/requires.unmet");
    accepts(&source.replace("{1}", "{2}"));
}

/// GEN-7c, GEN-10a–b, FN-19b (#4716). The second entry supplies the
/// whole tail and a witness in the original pack.
#[test]
fn a_fact_about_the_second_entry_survives_a_spread() {
    accepts(
        r#"module m
const fn rest<...Ts>(head: i64, tail: ...Ts) -> i64 requires each T in types(Ts) { T == str } => 1
const fn some<...Ts>(xs: ...Ts) -> i64 requires any T in types(Ts) { T == str } => 1
const fn keyed<const n: i64, ...Ts>(head: i64, tail: ...Ts) -> i64 requires any k in arg_keys(Ts) { n == k } => n

const fn a<...Us{2}>(xs: ...Us) -> i64 requires each k in arg_keys(Us) { k == 0 || Us[k] == str } => rest(...xs)
const fn b<...Us{2}>(xs: ...Us) -> i64 requires each k in arg_keys(Us) { k == 0 || Us[k] == str } => some(...xs)
const fn d<...Us{2:3}>(xs: ...Us) -> i64 => keyed(...xs)

test spread {
    assert a(2, "a") == 1
    assert b(2, "a") == 1
    assert d(2, "a") == 0
}
"#,
    );
}

/// FN-19b, GEN-17, GEN-10b (#5177). Only the tail supplies keys,
/// starting at zero even when the instance fills a fixed input first.
#[test]
fn an_exact_width_spread_offers_only_the_remaining_positions() {
    let source = r#"module m
const fn key_after<const n: i64, ...Ts>(head: str, xs: ...Ts) -> i64
    requires any p in arg_keys(Ts) { n == p } => n
const fn forward_after<...Us{2}>(xs: ...Us) -> i64 => key_after(...xs)
"#;
    accepts(&format!(
        r#"{source}
test witness {{ assert forward_after("header", 7) == 0 }}
"#
    ));
    rejects(&source.replace("{2}", "{1}"), "constraint/requires.unmet");
}

/// GEN-17b, GEN-3 (#4716). Only the type under the named key decides
/// the equality, even if another entry is text.
#[test]
fn a_named_constant_selects_the_first_type_in_a_requirement() {
    let source = r#"module m
const ZERO: i64 = 0
const fn first<...Ts>(xs: ...Ts) -> i64 requires Ts[ZERO] == str => 1
const fn c() -> i64 => first("a")
"#;
    accepts(source);
    rejects(
        &source.replace("first(\"a\")", "first(2, \"a\")"),
        "constraint/requires.unmet",
    );
}

/// GEN-7c, GEN-17: the written entries are known before reflection (#4213).
#[test]
fn written_entries_beside_a_reflected_pack_are_checked() {
    let source = r#"module m
const fn need<R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> R
    requires each T in types(As) { T == i64 } => f(...args)
const fn relay<R, ...Ps, ...Us>(f: const fn(...{Ps}) -> R, xs: ...Us) -> R => need(f, 1, "a")
"#;
    rejects(source, "constraint/requires.unmet");
    accepts(&source.replace("\"a\"", "2"));
}

/// GEN-7c, GEN-17: only the suffix after the str input waits for
/// reflection. Even the empty suffix leaves a real entry (#4213).
#[test]
fn reflected_trials_keep_the_fixed_callback_inputs() {
    let source = r#"module m
const fn need<R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> R
    requires each T in types(Ps) { T == i64 } => f(...args)
const fn relay<R, ...Ps, ...Us>(f: const fn(str, ...{Ps}) -> R, xs: ...Us) -> R => need(f, "a", 2)
"#;
    // FN-19b: forwarding the arguments leaves the same fixed prefix.
    let forwarded = source.replace(r#""a", 2"#, "...xs");
    let each = "each T in types(Ps) { T == i64 }";
    for call in [source, &forwarded] {
        rejects(call, "constraint/requires.unmet");
        accepts(&call.replace(each, "any T in types(Ps) { T == str }"));
    }
    // GEN-17a: g names the suffix. Only f's fixed str has a known
    // position when f is reflected by need.
    let second = forwarded.replace("Us>(f:", "Us>(g: const fn(...{Ps}) -> R, f:");
    accepts(&second.replace(each, "0 in arg_keys(Ps)"));
    // GEN-17a/c: naming the fixed input excludes its positional key,
    // even though g still supplies the suffix keys.
    let tagged = second.replace("fn(str,", "fn(tag: str,");
    accepts(&tagged.replace(each, r#""tag" in arg_keys(Ps)"#));
    accepts(&tagged.replace(each, "!(0 in arg_keys(Ps))"));
    rejects(
        &tagged.replace(each, "0 in arg_keys(Ps)"),
        "constraint/requires.unmet",
    );
    for asked in ["1 in arg_keys(Ps)", "!(1 in arg_keys(Ps))"] {
        rejects(&second.replace(each, asked), "constraint/requires.unmet");
    }
    // GEN-17a/c: the prefix supplies position 0 and shifts the suffix's
    // position 0 to 1, whether the caller states presence or absence.
    for (stated, asked, holds) in [
        ("!(0 in arg_keys(Ps))", "0 in arg_keys(Ps)", true),
        ("!(0 in arg_keys(Ps))", "!(0 in arg_keys(Ps))", false),
        ("0 in arg_keys(Ps)", "1 in arg_keys(Ps)", true),
        ("0 in arg_keys(Ps)", "!(1 in arg_keys(Ps))", false),
        ("!(0 in arg_keys(Ps))", "1 in arg_keys(Ps)", false),
        ("!(0 in arg_keys(Ps))", "!(1 in arg_keys(Ps))", true),
    ] {
        let call = forwarded
            .replace(each, asked)
            .replace("=> need", &format!("requires {stated} => need"));
        if holds {
            accepts(&call);
        } else {
            rejects(&call, "constraint/requires.unmet");
        }
    }
    accepts(&source.replace("T == i64", "T in {str, i64}"));
    // GEN-10a: an unresolved alternative needs a suffix trial. Neither
    // the empty nor a nonempty suffix can remove the fixed str.
    rejects(
        &source.replace(
            "T == i64 }",
            "T == i64 } || any T in types(Ps) { T == str && T == i64 }",
        ),
        "constraint/requires.unmet",
    );
    accepts(&source.replace(
        "T == i64 }",
        "T in {str, i64} } && any T in types(Ps) { T == i64 }",
    ));
}

/// GEN-7c, GEN-17a, FN-8b: a written argument before a named spread
/// gets its key from the callback. In relay(b: 2), 1 binds to a.
#[test]
fn a_written_argument_is_not_a_reflected_position() {
    rejects(
        "module m
const fn need<R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> R
    requires 0 in arg_keys(As) => f(...args)
const fn plus(a: i64, b: i64) -> i64 => a + b
const fn relay<...Us>(xs: ...{Us}) -> i64 => need(plus, 1, ...xs)
",
        "constraint/requires.unmet",
    );
}

/// GEN-7c, GEN-10a, GEN-17: the leading str is fixed. A one-entry
/// suffix can supply i64 or bool, but cannot witness both (#4213).
#[test]
fn reflected_witnesses_fit_the_forwarded_suffix() {
    let source = r#"module m
const fn need<R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> R
    requires (any T in types(Ps) { T == i64 }) && (any U in types(Ps) { U == bool }) => f(...args)
const fn relay<R, ...Ps{1}, ...Us>(f: const fn(str, ...{Ps}) -> R, xs: ...Us) -> R => need(f, "a", 2)
"#;
    rejects(source, "constraint/requires.unmet");
    accepts(&source.replace("U == bool", "U == str"));
    accepts(&source.replace("U == bool", "U == i64"));
    let wider = source
        .replace("Ps{1}", "Ps{2}")
        .replace("need(f, \"a\", 2)", "need(f, \"a\", 2, true)");
    accepts(&wider);
    // The callback can state the bound on the view instead of the declaration.
    let on_view = source
        .replace("Ps{1}", "Ps")
        .replace("str, ...{Ps}", "str, ...{Ps}{1}");
    rejects(&on_view, "constraint/requires.unmet");
}

/// GEN-7c, GEN-17: reflecting the same one-entry suffix twice does
/// not give it room for two incompatible witnesses (#4213). FN-18:
/// put g before f so only the last argument belongs to f.
#[test]
fn two_reflections_of_one_suffix_share_its_witnesses() {
    let source = "module m
const fn need<...Ps, ...Qs, ...As>(g: const fn(...{Qs}) -> i64, f: const fn(...{Ps}) -> i64, args: ...{As for f}) -> i64
    requires (any T in types(Ps) { T == i64 }) && (any U in types(Qs) { U == bool }) => f(...args)
const fn relay<...Us{1}>(f: const fn(...{Us}) -> i64) -> i64 => need(f, f, 1)
";
    rejects(source, "constraint/requires.unmet");
    accepts(&source.replace("U == bool", "U == i64"));
}

/// GEN-10a, GEN-17: a positive minimum rules out the empty selection.
/// A repeated type can occupy both entries of a two-entry pack (#4213).
#[test]
fn reflected_minimum_counts_entries_including_repetitions() {
    let source = "module m
const fn need<R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> R
    requires each T in types(Ps) { T == i64 && T == bool } => f(...args)
const fn relay<R, ...Ps{2}, ...Us>(f: const fn(...{Ps}) -> R, xs: ...Us) -> R => need(f, 1, 2)
";
    rejects(source, "constraint/requires.unmet");
    accepts(&source.replace(" && T == bool", ""));
    accepts(
        &source
            .replace("Ps{2}", "Ps{0}")
            .replace("need(f, 1, 2)", "need(f)"),
    );
}

/// GEN-3c.3, GEN-10b.5: a list cannot match the first integer (#4330).
#[test]
fn a_list_alternative_cannot_change_the_rank_of_an_integer() {
    for set in ["list<K>, i64", "i64, list<K>"] {
        accepts(&format!("module m
const fn need<K, ...Ts>(xs: ...Ts) -> i64 requires any T in types(Ts) {{ T in {{{set}}} }} && any S in types(Ts) {{ S == list<K> }} => 1
const fn relay<...Us>(xs: ...Us) -> i64 => need(7, [1], ...xs)
const fn direct() -> i64 => need(7, [1])
"));
    }
}

/// GEN-7c, GEN-18b: a stated alternative suffices without the law (#2413).
#[test]
fn a_stated_each_can_settle_a_disjunction_with_a_law() {
    let source = "module m
const fn need<R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> R
    requires associative(f) || each k in arg_keys(As) { As[k] == Ps[k] } => f(...args)
const fn relay<R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> R
    requires each k in arg_keys(As) { As[k] == Ps[k] } => need(f, ...args)
const fn used() -> i64 => relay(add_<i64>, 2, 3)
";
    accepts(source);
    rejects(
        &source.replace("requires each k in arg_keys(As) { As[k] == Ps[k] } ", ""),
        "constraint/requires.unmet",
    );
}

/// GEN-7c, GEN-17: reflection cannot supply a proof about R (#4213).
#[test]
fn the_callback_result_must_meet_an_independent_requirement() {
    let source = "module m
const fn need<R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> R
    requires R == i64 => f(...args)
const fn relay<R, ...Ps, ...Us>(f: const fn(...{Ps}) -> R, xs: ...Us) -> R => need(f, 1, 2)
";
    rejects(source, "constraint/requires.unmet");
    accepts(&source.replace("=> need", "requires R == i64 => need"));
    accepts(&source.replace("=> need", "requires R in {i64} => need"));
    rejects(
        &source.replace("=> need", "requires R in {i64, str} => need"),
        "constraint/requires.unmet",
    );
}

/// GEN-3, GEN-7c: one witness settles the disjunction even when the
/// other view must wait for the instance (#4213).
#[test]
fn a_written_witness_can_refute_a_negated_condition_before_reflection() {
    let source = r#"module m
const fn need<R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> R
    requires !(any T in types(As) { T != i64 } || any P in types(Ps) { P != i64 }) => f(...args)
const fn relay<R, ...Ps, ...Us>(f: const fn(...{Ps}) -> R, xs: ...Us) -> R => need(f, 1, "a")
"#;
    rejects(source, "constraint/requires.unmet");
    rejects(
        &source.replace(
            "any T in types(As) { T != i64 } || any P in types(Ps) { P != i64 }",
            "any P in types(Ps) { P != i64 } || any T in types(As) { T != i64 }",
        ),
        "constraint/requires.unmet",
    );
    accepts(&source.replace("\"a\"", "2"));
}

/// GEN-7c, GEN-10a, GEN-17a: a named pair can differ in type and
/// have neither entry named override (#4384).
#[test]
fn a_key_alternative_keeps_named_types_distinct() {
    let source = r#"module m
const fn need<...Ts>(xs: ...{Ts}) -> i64
    requires each T in types(Ts) { each S in types(Ts) { T == S } }
        || any k in arg_keys(Ts) { k == "override" } => 1
const fn relay<...Us{2}>(xs: ...{Us}) -> i64 => need(...xs)
"#;
    rejects(source, "constraint/requires.unmet");
    accepts(&source.replace("{2}", "{1}"));
    // Named keys are strings even when the types are read in order.
    accepts(&source.replace(
        "any k in arg_keys(Ts) { k == \"override\" }",
        "each k in arg_keys(Ts) { k != 0 }",
    ));
}

/// GEN-7c, GEN-17: R = str refutes the whole condition before any
/// reflected input is known. R = i64 alone leaves it open (#4213).
#[test]
fn admitted_results_are_tried_before_deferring_a_mixed_condition() {
    let source = "module m
const fn need<R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> R
    requires !(R != i64 || any P in types(Ps) { P != i64 }) => f(...args)
const fn relay<R, ...Ps, ...Us>(f: const fn(...{Ps}) -> R, xs: ...Us) -> R
    requires R in {i64, str} => need(f, 1, 2)
";
    rejects(source, "constraint/requires.unmet");
    rejects(
        &source.replace("{i64, str}", "{str, i64}"),
        "constraint/requires.unmet",
    );
    accepts(&source.replace("{i64, str}", "{i64}"));
    // GEN-7c: an unrestricted R also admits str. Only the reflected
    // quantifier may wait, on either side of the negated disjunction.
    let open = source.replace("\n    requires R in {i64, str}", "");
    rejects(&open, "constraint/requires.unmet");
    rejects(
        &open.replace(
            "R != i64 || any P in types(Ps) { P != i64 }",
            "any P in types(Ps) { P != i64 } || R != i64",
        ),
        "constraint/requires.unmet",
    );
    accepts(&source.replace("R in {i64, str}", "R == i64"));
}

/// GEN-3, GEN-7c, GEN-10a: when R is str, no reflected input pack
/// can meet these conditions. Each admits a callback returning i64 (#4213).
#[test]
fn reflected_answers_and_witnesses_must_be_consistent_for_each_result() {
    let source = "module m
const fn need<R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> R
    requires CONDITION => f(...args)
const fn relay<R, ...Ps, ...Us>(f: const fn(...{Ps}) -> R, xs: ...Us) -> R
    requires R in {i64, str} => need(f, 1, 2)
";
    for condition in [
        "(R == i64 || any P in types(Ps) { P != i64 }) && (R == i64 || !(any P in types(Ps) { P != i64 }))",
        "(R == i64 || any P in types(Ps) { P != i64 }) && (R == i64 || !(any T in types(Ps) { T != i64 }))",
        "any P in types(Ps) { R == i64 && P == i64 }",
        "any P in types(Ps) { P == i64 && R == i64 }",
        "!(each P in types(Ps) { R != i64 || P != i64 })",
        "R == i64 || any P in types(Ps) { P == i64 && !(P == i64) }",
        "R == i64 || any P in types(Ps) { P == i64 && P == str }",
        "R == i64 || any P in types(Ps) { P == i64 && P == str && P == P }",
        "R == i64 || any P in types(Ps) { !(P != P) && P == i64 && P == str }",
        "R == i64 || any P in types(Ps) { P in {P, str} && P == i64 && P == str }",
        "R == i64 || any P in types(Ps) { P == i64 && P != i64 }",
        "R == i64 || ((each P in types(Ps) { P != i64 }) && (any T in types(Ps) { T == i64 }))",
        "R == i64 || ((any T in types(Ps) { str == T }) && (each P in types(Ps) { P in {i64, bool} }))",
    ] {
        let call = source.replace("CONDITION", condition);
        rejects(&call, "constraint/requires.unmet");
        accepts(&call.replace("{i64, str}", "{i64}"));
    }
    // Either answer works for the tautology. Separate witnesses can differ.
    for condition in [
        "any P in types(Ps) { P != i64 } || !(any P in types(Ps) { P != i64 })",
        "any P in types(Ps) { P == i64 } && any P in types(Ps) { !(P == i64) }",
        "any P in types(Ps) { R == i64 || P == i64 }",
        "any P in types(Ps) { P == i64 } && any P in types(Ps) { P == str }",
        "any P in types(Ps) { P == P && P != i64 }",
        "each P in types(Ps) { P != i64 } && any T in types(Ps) { T == str }",
        "each P in types(Ps) { P != i64 } && each T in types(Ps) { T == i64 }",
    ] {
        accepts(&source.replace("CONDITION", condition));
    }
}

/// GEN-7c, GEN-10a: one callback pack can give a different answer
/// for each outer type. Only the first pass needs an i64 witness (#4213).
#[test]
fn reflected_predicates_read_the_current_outer_entry() {
    let source = r#"module m
const fn need<R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> R
    requires each T in types(As) { (T != i64 || Q) && (T == i64 || !Q) } => f(...args)
const fn relay<R, ...Ps, ...Us>(f: const fn(...{Ps}) -> R, xs: ...Us) -> R => need(f, 1, "a")
"#;
    accepts(&source.replace("Q", "(any P in types(Ps) { T == i64 && P == i64 })"));
    accepts(&source.replace("Q", "(any P in types(Ps) { P == T })"));
    rejects(
        &source.replace("Q", "(any P in types(Ps) { P == i64 })"),
        "constraint/requires.unmet",
    );
}

/// GEN-7c, GEN-10d, GEN-17a: the sequence in a written tuple has the
/// same length as the types view. Its keys are still names (#4384).
#[test]
fn a_named_pack_expands_at_its_trial_length() {
    let source = "module m
const fn need<...Ts>(xs: ...{Ts}) -> i64
    requires each T in types(Ts) { tuple<...Ts> != tuple<i64, i64> } => 1
const fn relay<...Us{1}>(xs: ...{Us}) -> i64 => need(...xs)
";
    accepts(source);
    rejects(&source.replace("{1}", "{2}"), "constraint/requires.unmet");
    accepts(&source.replace(
        "each T in types(Ts) { tuple<...Ts> != tuple<i64, i64> }",
        "tuple<...Ts> != tuple<i64, i64> && each k in arg_keys(Ts) { k != 0 }",
    ));
}

/// GEN-7c, GEN-10a, GEN-17a: the second expanded type also witnesses
/// a key. A sibling quantifier sees the same nonempty pack.
#[test]
fn forwarded_keys_and_types_share_the_trial_length() {
    let source = r#"module m
const fn need<...Ts>(cells: ...{Ts}) -> str
    requires each T in types(Ts) { any k in arg_keys(Ts) { k == k } } => "ok"
const fn relay<...Us>(cells: ...{Us}) -> str => need(...cells)
test rows {
    assert relay() == "ok"
    assert relay(price: 1, currency: "GBP") == "ok"
}
"#;
    accepts(source);
    accepts(&source.replace(
        "each T in types(Ts) { any k in arg_keys(Ts) { k == k } }",
        "!any T in types(Ts) { T == T } || any k in arg_keys(Ts) { k == k }",
    ));
}

/// GEN-7c, FN-19a/b: state the requirement over the source pack. The
/// comprehension preserves every key, including through let bindings.
#[test]
fn computed_entries_are_judged_at_the_call_in_the_body() {
    for body in [
        "=> need(...{for k in arg_keys(Us): xs[k]})",
        "{\n    let copy = {for k in arg_keys(Us): xs[k]}\n    let given = copy\n    return need(...given)\n}",
    ] {
        // GEN-17b: the type member names the constant used by xs[0].
        for (pack, width, index, stated) in [
            ("...Us", "", "k", "each U in types(Us) { U == i64 }"),
            ("...{Us}", "", "k", "each U in types(Us) { U == i64 }"),
            ("...Us", "{1}", "0", "Us[ZERO] == i64"),
            ("...Us", "{2}", "0", "Us[ZERO] == i64"),
        ] {
            let body = body.replace("xs[k]", &format!("xs[{index}]"));
            let source = format!(
                "module m\nconst ZERO: i64 = 0\nconst fn need<...Ts>(args: {}) -> bool requires each T in types(Ts) {{ T == i64 }} => true\n\
                 const fn relay<...Us{width}>(xs: {pack}) -> bool requires {stated} {body}\n",
                pack.replace("Us", "Ts")
            );
            accepts(&source);
            rejects(
                &source.replace(&format!(" requires {stated}"), ""),
                "constraint/requires.unmet",
            );
        }
    }
}

/// GEN-7c, FN-19b: a fixed input receives the pass result, which can
/// differ from the input type. The loop may also drop the first key.
#[test]
fn a_computed_entry_can_give_a_fixed_parameter_its_type() {
    let source = "module m
const fn need<T>(value: T) -> bool requires T == str => true
const fn relay<...Us{1}>(xs: ...Us) -> bool => need(...{for k in arg_keys(Us): 1})
";
    rejects(source, "constraint/requires.unmet");
    accepts(&source.replace("T == str", "T == i64"));
    accepts(
        &source
            .replace("Us{1}", "Us{2}")
            .replace(": 1}", ": if k == 1 { \"ok\" }}"),
    );
}

/// GEN-7c, GEN-17, FN-19b: the same key relates the computed arguments
/// to the inputs of the callback. The caller can state that relation.
#[test]
fn a_dependent_comprehension_keeps_its_key_relation() {
    let source = "module m
const fn need<R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> R
    requires each k in arg_keys(As) { As[k] == Ps[k] } => f(...args)
const fn relay<R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> R
    requires each j in arg_keys(As) { As[j] == Ps[j] } => need(f, ...{for k in arg_keys(As): args[k]})
";
    accepts(source);
    rejects(
        &source.replace("requires each j in arg_keys(As) { As[j] == Ps[j] } ", ""),
        "constraint/requires.unmet",
    );
}
