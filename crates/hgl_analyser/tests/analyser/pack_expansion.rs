//! An expansion among type arguments: the bare pack it replaces, its
//! pattern, the pack it binds, a call's expansion and the keys a named
//! pack gives (GEN-10d, GEN-28 to GEN-32).

use crate::common;

/// No findings.
const NONE: [&str; 0] = [];

const DECLARATIONS: &str = "struct Pair<A, B> {
    first: A
    second: B
}
struct Row<...Ts> {
    cells: tuple<...Ts>
}
const fn echo<...Ts>(value: tuple<...Ts>) -> tuple<...Ts> => value
const fn count<...Ts>(items: ...Ts) -> i64 => 0
const fn same<T>(a: T, b: T) -> T => a
const fn apply<T>(g: const fn(T) -> T, x: T) -> T => g(x)
";

/// The one finding of `source` after the declarations, as its code and
/// the text it points at.
fn only(source: &str) -> (String, String) {
    let checked = common::module(&format!("{DECLARATIONS}{source}"));
    assert_eq!(checked.findings.len(), 1, "{source}\n{}", checked.report);
    let finding = &checked.findings[0];
    (finding.code.clone(), finding.primary.clone())
}

fn accepts(source: &str) {
    let checked = common::module(&format!("{DECLARATIONS}{source}"));
    assert!(!checked.rejected, "{source}\n{}", checked.report);
}

#[test]
fn a_bare_pack_among_type_arguments_is_unexpanded() {
    // GEN-10d condition 5, GEN-28 (proposed): a tuple's type, a struct's
    // generic argument, a call's and a reference's, at the name.
    for source in [
        "const fn f<...Ts>(value: tuple<Ts>) -> bool => true",
        "const fn f<...Ts>(value: tuple<i64, Ts>) -> bool => true",
        "const fn f<...Ts{2}>(value: tuple<...Ts>) -> bool {\n    let pair: Pair<Ts>? = null\n    return true\n}",
        "const fn f<...Us>(xs: tuple<...Us>) -> tuple<...Us> => echo<Us>(xs)",
        "const fn f<...Us>(xs: tuple<...Us>) -> tuple<...Us> => apply(echo<Us>, xs)",
    ] {
        let (code, primary) = only(source);
        assert_eq!(code, "type/pack.unexpanded", "{source}");
        assert!(primary == "Ts" || primary == "Us", "{source}: {primary}");
    }
}

#[test]
fn a_bare_pack_where_one_type_stands_is_no_type() {
    // GEN-10d condition 5: `list<Ts>` and `value: Ts` stay
    // `type.not_a_type`; the expansion code is for type argument lists.
    for source in [
        "const fn f<...Ts>(value: list<Ts>) -> bool => true",
        "const fn f<...Ts>(value: Ts) -> bool => true",
    ] {
        assert_eq!(only(source).0, "type/type.not_a_type", "{source}");
    }
}

#[test]
fn a_second_pack_in_a_pattern_stands_as_outside_one() {
    // GEN-30 (proposed) condition 3: the pattern's pack is the first it
    // writes, whatever the declared order.
    for generics in ["...As, ...Bs", "...Bs, ...As"] {
        let source =
            format!("const fn f<{generics}>(value: tuple<...Pair<As, Bs>>) -> bool => true");
        assert_eq!(
            only(&source),
            ("type/pack.unexpanded".to_string(), "Bs".to_string()),
            "{source}"
        );
    }
}

#[test]
fn a_pattern_that_names_no_pack_is_undeclared() {
    // GEN-30 (proposed) conditions 2 and 4: at the expansion's `...`.
    for source in [
        "const fn f(value: tuple<...i64>) -> bool => true",
        "const fn f<...Ts>(value: tuple<...tuple<...Ts>>) -> bool => true",
        "const fn f<T>(value: tuple<...list<T>>) -> bool => true",
    ] {
        assert_eq!(
            only(source),
            ("type/pack.undeclared".to_string(), "...".to_string()),
            "{source}"
        );
    }
}

#[test]
fn a_pattern_is_written_once_for_each_type() {
    // GEN-30, GEN-31 (proposed): `tuple<...list<Ts>>` binds the pack from
    // the lists' element types and gives one list for each.
    accepts(
        "const fn columns<...Ts>(value: tuple<...list<Ts>>) -> tuple<...list<Ts>> => value
const fn pairs<...As>(value: tuple<...Pair<As, i64>>) -> tuple<...Pair<As, i64>> => value
test t {
    let both = columns(([1, 2], [\"a\"]))
    let typed: tuple<list<i64>, list<str>> = both
    let none: tuple<> = columns(())
    let paired = pairs((Pair<str, i64>(first: \"a\", second: 1),))
    let paired_typed: tuple<Pair<str, i64>> = paired
}",
    );
    let checked = common::module(&format!(
        "{DECLARATIONS}const fn columns<...Ts>(value: tuple<...list<Ts>>) -> bool => true
test t {{ assert columns(([1], 2)) }}"
    ));
    assert!(checked.rejected, "{}", checked.report);
}

#[test]
fn an_expansion_gives_a_struct_its_pack() {
    // GEN-10d condition 3, GEN-31: a struct's result and its matching.
    accepts(
        "const fn row<...Ts>(value: tuple<...Ts>) -> Row<...Ts> => Row<...Ts>(cells: value)
const fn unrow<...Ts>(value: Row<...Ts>) -> tuple<...Ts> => value.cells
test t {
    let made = row((1, \"a\"))
    let typed: Row<i64, str> = made
    let back: tuple<i64, str> = unrow(made)
}",
    );
}

#[test]
fn an_expansion_binds_what_the_fixed_arguments_leave() {
    // GEN-31 (proposed) condition 2: from the front and from the back.
    accepts(
        "const fn after<...Ts>(value: tuple<bool, ...Ts>) -> bool
    requires tuple<...Ts> == tuple<i64, str> => true
const fn around<...Ts>(value: tuple<bool, ...Ts, str>) -> bool
    requires tuple<...Ts> == tuple<i64, f64> => true
test t {
    assert after((true, 1, \"a\"))
    assert around((true, 1, 2.0, \"z\"))
}",
    );
    let checked = common::module(&format!(
        "{DECLARATIONS}const fn after<...Ts>(value: tuple<bool, ...Ts>) -> bool
    requires tuple<...Ts> == tuple<i64, str> => true
test t {{ assert after((true, 1)) }}"
    ));
    assert_eq!(
        checked
            .findings
            .iter()
            .map(|f| f.code.as_str())
            .collect::<Vec<_>>(),
        ["constraint/requires.unmet"],
        "{}",
        checked.report
    );
}

#[test]
fn a_call_expansion_is_for_the_callee_pack_alone() {
    // GEN-29 (proposed) condition 1: at the expansion's `...`.
    assert_eq!(
        only("const fn f<...Us>(xs: tuple<...Us>) -> tuple<...Us> => same<...Us>(xs, xs)"),
        ("type/generic.argument_count".to_string(), "...".to_string())
    );
    accepts("const fn relay<...Us>(xs: tuple<...Us>) -> tuple<...Us> => echo<...Us>(xs)");
}

#[test]
fn arguments_written_out_for_a_callers_pack_hold_for_every_pack() {
    // GEN-29a (proposed) condition 3: one beyond the least the caller's
    // pack may hold rejects at that argument, fewer than the most at the
    // closing parenthesis.
    for (source, primary) in [
        (
            "const fn f<...Us>(xs: tuple<...Us>) -> i64 => count<...Us>(1)",
            "1",
        ),
        (
            "const fn f<...Us{2}>(xs: tuple<...Us>) -> i64 => count<...Us>(xs[0])",
            ")",
        ),
        (
            "const fn f<...Us{1:2}>(xs: tuple<...Us>) -> i64 => count<...Us>(xs[0])",
            ")",
        ),
    ] {
        assert_eq!(
            only(source),
            ("type/pack.cardinality".to_string(), primary.to_string()),
            "{source}"
        );
    }
    accepts("const fn f<...Us{2}>(xs: tuple<...Us>) -> i64 => count<...Us>(xs[0], xs[1])");
}

#[test]
fn a_named_pack_gives_keys_to_the_types_an_expansion_decided() {
    // GEN-32 (proposed) conditions 2 to 4: the tuple decides the types,
    // the named arguments their keys, and the two are held to each other.
    let declared = "const fn defaulted<...Ks>(defaults: tuple<...Ks>, kwargs: ...{Ks}) -> bool
    requires any k in arg_keys(Ks) { k == \"size\" } => true
";
    accepts(&format!(
        "{declared}test t {{ assert defaulted((0, \"\"), size: 2, side: \"bid\") }}"
    ));
    for (call, code) in [
        ("defaulted((0, \"\"), size: 2)", "type/pack.cardinality"),
        (
            "defaulted((0, \"\"), size: 2, side: 3)",
            "type/type.mismatch",
        ),
        (
            "defaulted((0, \"\"), length: 2, side: \"bid\")",
            "constraint/requires.unmet",
        ),
    ] {
        let checked = common::module(&format!(
            "{DECLARATIONS}{declared}test t {{ assert {call} }}"
        ));
        assert!(
            checked.findings.iter().any(|finding| finding.code == code),
            "{call}\n{}",
            checked.report
        );
    }
}

/// Whether `source` after the declarations has a finding of `code`.
fn rejects_with(source: &str, code: &str) {
    let checked = common::module(&format!("{DECLARATIONS}{source}"));
    assert!(
        checked.findings.iter().any(|finding| finding.code == code),
        "{source}\n{}",
        checked.report
    );
}

#[test]
fn arguments_written_out_for_a_callers_pack_take_its_types() {
    // GEN-29a (proposed) condition 2: each argument written out for the
    // caller's pack has the type at its place among the written types.
    for source in [
        "const fn f<...Us{2}>(xs: tuple<...Us>) -> i64 => count<...Us>(1, \"a\")",
        "const fn f<...Us{2}>(xs: tuple<...Us>) -> i64 => count<...Us>(xs[1], xs[0])",
        "const fn f<...Us{2}>(xs: tuple<...Us>) -> i64 => count<...Us, i64>(xs[0], xs[1], \"bad\")",
    ] {
        rejects_with(source, "type/type.mismatch");
    }
    accepts("const fn f<...Us{2}>(xs: tuple<...Us>) -> i64 => count<...Us, i64>(xs[0], xs[1], 3)");
}

#[test]
fn a_call_keeps_the_pack_it_writes_for_a_callers_pack() {
    // GEN-29a (proposed): the call's pack is the written `...Us`, not one
    // entry for each argument written out for it.
    let checked = common::module(&format!(
        "{DECLARATIONS}const fn f<...Us{{2}}>(xs: tuple<...Us>) -> i64 => count<...Us>(xs[0], xs[1])
test t {{ assert f((1, \"a\")) == 0 }}"
    ));
    assert!(!checked.rejected, "{}", checked.report);
    assert_eq!(call_packs(&checked, "f"), [["Us"]]);
}

/// GEN-31.1–2: only the expected result supplies the pattern's element types.
#[test]
fn a_result_alone_binds_a_patterned_pack() {
    let checked = common::module(
        "const fn rows<...Ts>() -> list<tuple<...list<Ts>>> => []
const fn use_rows() -> list<tuple<list<i64>, list<str>>> => rows()",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(call_packs(&checked, "use_rows"), [["i64", "str"]]);
}

/// The type packs retained on function calls in the given body.
fn call_packs(checked: &common::Checked, name: &str) -> Vec<Vec<String>> {
    use hgl_analyser::hir::{Callee, ExprKind, walk_statements};
    let mut packs = Vec::new();
    walk_statements(&common::body(checked, name).statements, &mut |value| {
        if let ExprKind::Call {
            callee: Callee::Function { type_packs, .. },
            ..
        } = &value.kind
        {
            for pack in type_packs {
                packs.push(
                    pack.types
                        .iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>(),
                );
            }
        }
    });
    packs
}

#[test]
fn a_pack_in_its_own_pattern_is_one_type() {
    // GEN-30 (proposed) condition 1: within the pattern the pack stands
    // for one of its types, whatever the number it holds.
    let mut source = String::from(
        "struct Box<T> {
    value: T
}
struct Sized<T, const N: i64> {
    values: list<T, N>
}
",
    );
    for (size, bounds) in [
        ("two", "{2}"),
        ("zero", "{0}"),
        ("at_least_three", "{3:*}"),
        ("any", ""),
    ] {
        for (case, pattern) in [
            ("box", "Box<Ts>"),
            ("pair", "Pair<Ts, i64>"),
            ("repeat", "Pair<Ts, Ts>"),
            ("sized", "Sized<Ts, 3>"),
        ] {
            source.push_str(&format!(
                "const fn {size}_{case}<...Ts{bounds}>(value: tuple<...{pattern}>) -> bool => true\n"
            ));
        }
    }
    accepts(&source);
}

#[test]
fn an_expansion_in_a_callee_takes_written_types() {
    // GEN-8, GEN-29, GEN-30: a callee whose pack is written in a pattern
    // or a struct takes the types a call writes, or a caller's pack.
    accepts(
        "const fn columns<...Ts>(value: tuple<...list<Ts>>) -> tuple<...list<Ts>> => value
const fn unrow<...Ts>(value: Row<...Ts>) -> tuple<...Ts> => value.cells
const fn relay<...Us>(xs: tuple<...list<Us>>) -> tuple<...list<Us>> => columns<...Us>(xs)
const fn unrelay<...Us>(made: Row<...Us>) -> tuple<...Us> => unrow<...Us>(made)
test t {
    let both: tuple<list<i64>, list<str>> = columns<i64, str>(([1], [\"a\"]))
    let made = Row<i64, str>(cells: (1, \"a\"))
    let back: tuple<i64, str> = unrow<i64, str>(made)
    let relayed: tuple<list<i64>, list<str>> = relay(([1], [\"a\"]))
    let unrelayed: tuple<i64, str> = unrelay(made)
}",
    );
}

#[test]
fn a_field_expands_its_struct_pack() {
    // GEN-10d condition 3: a field `Row<...Ts>` of an instance is the row
    // of its types.
    accepts(
        "struct Wrap<...Ts> {
    row: Row<...Ts>
}
struct Columns<...Ts> {
    row: Row<...list<Ts>>
}
test t {
    let wrapped = Wrap<i64, str>(row: Row<i64, str>(cells: (1, \"a\")))
    let row: Row<i64, str> = wrapped.row
    let columns = Columns<i64>(row: Row<list<i64>>(cells: ([1],)))
    let lists: Row<list<i64>> = columns.row
}",
    );
}

#[test]
fn a_struct_pack_binds_beside_value_parameters() {
    // GEN-31 (proposed): a struct with a value parameter beside its pack,
    // and two packs written in one struct.
    accepts(
        "struct Tagged<const K: str, ...Ts> {
    cells: tuple<...Ts>
}
const fn untag<const K: str, ...Ts>(value: Tagged<K, ...Ts>) -> tuple<...Ts> => value.cells
const fn split<...As, ...Bs>(both: Row<...As, ...Bs>, first: Row<...As>) -> bool
    requires tuple<...Bs> == tuple<str> => true
test t {
    let tagged = Tagged<\"a\", i64, str>(cells: (1, \"a\"))
    let cells: tuple<i64, str> = untag(tagged)
    assert split(Row<i64, str>(cells: (1, \"a\")), Row<i64>(cells: (1,)))
}",
    );
}

#[test]
fn a_pattern_binds_its_other_generics_once_the_pack_is_known() {
    // GEN-31 (proposed) condition 2: `U` binds from the pattern though an
    // earlier argument bound the pack.
    accepts(
        "const fn second<...Ts{1}, U>(xs: tuple<...Ts>, ys: tuple<...Pair<Ts, U>>) -> U => ys[0].second
test t {
    let flag: bool = second((1,), (Pair<i64, bool>(first: 1, second: true),))
}",
    );
}

#[test]
fn a_pack_member_is_no_pattern_pack() {
    // GEN-30 (proposed) conditions 2 and 3: `Qs[item]` is one type, not the
    // pack written in the pattern.
    assert_eq!(
        only(
            "const item: str = \"item\"
const fn f<...Qs>(g: const fn(tuple<...Qs[item]>, ...{Qs}) -> i64) -> bool => true"
        ),
        ("type/pack.undeclared".to_string(), "...".to_string())
    );
    accepts(
        "const item: str = \"item\"
const fn f<...Qs, ...Us>(g: const fn(tuple<...Pair<Qs[item], Us>>, ...{Qs}) -> i64) -> bool => true",
    );
}

#[test]
fn a_paired_callable_takes_no_expansion_it_has_no_pack_for() {
    // GEN-29 (proposed) condition 1, on a value and temporal pair.
    let checked = common::module(&format!(
        "{DECLARATIONS}const fn scaled<T>(value: T) -> T => value
fn scaled<T>(value: T) -> T => value
const fn f<...Us{{1}}>(xs: tuple<...Us>) -> bool {{
    let y = scaled<...Us>(1)
    return true
}}"
    ));
    assert!(
        checked
            .findings
            .iter()
            .any(|f| f.code == "type/generic.argument_count" && f.primary == "..."),
        "{}",
        checked.report
    );
}

#[test]
fn an_operator_holds_arguments_written_out_for_a_callers_pack() {
    // GEN-29a (proposed) condition 3, through an operator's candidates.
    let declared = "operator op_count<...Ts>(items: ...Ts) -> i64
impl const fn op_count<...Ts>(items: ...Ts) -> i64 => 0
";
    assert_eq!(
        only(&format!(
            "{declared}const fn f<...Us>(xs: tuple<...Us>) -> i64 => op_count<...Us>(1)"
        )),
        ("type/pack.cardinality".to_string(), "1".to_string())
    );
    accepts(&format!(
        "{declared}const fn f<...Us{{2}}>(xs: tuple<...Us>) -> i64 => op_count<...Us>(xs[0], xs[1])"
    ));
    rejects_with(
        &format!(
            "{declared}const fn f<...Us{{2}}>(xs: tuple<...Us>) -> i64 => op_count<...Us>(xs[1], xs[0])"
        ),
        "type/type.mismatch",
    );
}

#[test]
fn an_operator_named_pack_keeps_its_keys() {
    // GEN-32 (proposed) on an operator's candidate: the tuple decides the
    // types and the named arguments keep their keys in the selected call.
    use hgl_analyser::hir::{Callee, ExprKind, PackKey, walk_statements};
    let declared = "operator op_defaulted<...Ks>(defaults: tuple<...Ks>, kwargs: ...{Ks}) -> bool
impl const fn op_defaulted<...Ks>(defaults: tuple<...Ks>, kwargs: ...{Ks}) -> bool
    requires any k in arg_keys(Ks) { k == \"size\" } => true
";
    let checked = common::module(&format!(
        "{DECLARATIONS}{declared}const fn g() -> bool => op_defaulted((0, \"\"), size: 2, side: \"bid\")"
    ));
    assert!(!checked.rejected, "{}", checked.report);
    let mut keys = Vec::new();
    walk_statements(&common::body(&checked, "g").statements, &mut |value| {
        if let ExprKind::Call {
            callee: Callee::Candidate { type_packs, .. },
            ..
        } = &value.kind
        {
            keys.extend(type_packs.iter().map(|pack| pack.keys.clone()));
        }
    });
    assert_eq!(
        keys,
        [vec![
            PackKey::Name("size".to_string()),
            PackKey::Name("side".to_string())
        ]]
    );
    // The candidate's `requires` reads the keys: without `size` no
    // candidate takes the call.
    rejects_with(
        &format!("{declared}test t {{ assert op_defaulted((0, \"\"), length: 2, side: \"bid\") }}"),
        "operator/operator.no_candidate",
    );
}

/// GEN-32, GEN-17c, FN-19. The candidate sees the keys of a named
/// argument, a positional argument and a caller's whole named spread.
#[test]
fn operator_tuple_entries_retain_their_keys() {
    let declared = r#"operator op_defaults<...Ks{1}>(defaults: tuple<...Ks>, kwargs: ...{Ks}) -> bool
impl const fn op_defaults<...Ks{1}>(defaults: tuple<...Ks>, kwargs: ...{Ks}) -> bool
    requires "side" in arg_keys(Ks) => true
"#;
    accepts(&format!(
        r#"{declared}const fn forward<...Us{{1}}>(xs: tuple<...Us>) -> bool =>
    op_defaults(xs, side: xs[0])
const fn relay<...Us{{1}}>(xs: tuple<...Us>, named: ...{{Us}}) -> bool
    requires "side" in arg_keys(Us) => op_defaults(xs, ...named)
test named {{
    assert forward((10,))
    assert relay((10,), side: 20)
}}"#
    ));
    accepts(&format!(
        "{}test positional {{ assert op_defaults((10,), 20) }}",
        declared.replace("\"side\"", "0")
    ));
    // The declaration must still prove the candidate's key requirement
    // before an instance can supply the spread.
    rejects_with(
        &format!(
            r#"{declared}const fn relay<...Us{{1}}>(xs: tuple<...Us>, named: ...{{Us}}) -> bool
    requires "other" in arg_keys(Us) => op_defaults(xs, ...named)"#
        ),
        "operator/operator.no_candidate",
    );
    rejects_with(
        &format!(
            "{declared}const fn bad<...Us{{1}}>(xs: tuple<...Us>) -> bool => op_defaults(xs, other: xs[0])"
        ),
        "operator/operator.no_candidate",
    );
}

/// GEN-8b, GEN-32. A fixed generic prefix leaves the named pack to
/// the tuple. The public requirement sees the candidate's forwarded keys.
#[test]
fn a_public_operator_requirement_reads_a_whole_spread() {
    let source = r#"operator keyed<T, ...Ks{1}>(tag: T, xs: tuple<...Ks>, entries: ...{Ks}) -> bool
    requires "side" in arg_keys(Ks)
impl const fn keyed<...Ks{1}>(tag: i64, xs: tuple<...Ks>, entries: ...{Ks}) -> bool => true
const fn relay<...Us{1}>(xs: tuple<...Us>, named: ...{Us}) -> bool
    requires "KEY" in arg_keys(Us) => keyedPREFIX(0, xs, ...named)
"#;
    for prefix in ["", "<i64>"] {
        let relay = source.replace("PREFIX", prefix);
        let valid = relay.replace("KEY", "side");
        accepts(&format!(
            "{valid}test t {{ assert relay((10,), side: 20) }}"
        ));
        rejects_with(
            &relay.replace("KEY", "other"),
            "operator/operator.no_candidate",
        );
        let too_few = valid.replace("Ks{1}", "Ks{2}");
        rejects_with(&too_few, "type/pack.cardinality");
    }
}

/// GEN-7c, GEN-8. The public operator or another candidate can claim
/// a name before the candidate taking the tuple receives the spread.
#[test]
fn a_whole_spread_must_avoid_all_operator_selectors() {
    let public = r#"operator keyed<const side: i64 = 0, ...Ks{1}>(tag: i64, xs: tuple<...Ks>, entries: ...{Ks}) -> bool
    requires "side" in arg_keys(Ks)
impl const fn keyed<...Ks{1}>(tag: i64, xs: tuple<...Ks>, entries: ...{Ks}) -> bool => true
const fn relay<...Us{1}>(xs: tuple<...Us>, named: ...{Us}) -> bool
    requires "side" in arg_keys(Us) => keyed<0>(0, xs, ...named)
"#;
    rejects_with(public, "type/generic.argument_constant");
    accepts(&public.replace("const side:", "const mode:"));
    let braced = public.replace("keyed<0>", "keyed{side: 0}");
    rejects_with(&braced, "type/generic.argument_constant");
    accepts(&braced.replace("side:", "mode:"));

    let candidate = public
        .replace(
            "impl const fn keyed<",
            "impl const fn keyed<const mode: i64 = 0, ",
        )
        .replace("keyed<0>", "keyed{mode: 0}");
    rejects_with(&candidate, "type/generic.argument_constant");
    accepts(&candidate.replace("const side:", "const limit:"));

    let sibling = r#"operator route<T, ...Ks{1}>(tag: T, xs: tuple<...Ks>, entries: ...{Ks}) -> bool
impl const fn route<...Ks{1}>(tag: i64, xs: tuple<...Ks>, entries: ...{Ks}) -> bool => true
impl const fn route<const side: i64 = 0, ...Ks{1}>(tag: str, xs: tuple<...Ks>, entries: ...{Ks}) -> bool => false
const fn relay<...Us{1}>(xs: tuple<...Us>, named: ...{Us}) -> bool
    requires "side" in arg_keys(Us) => route(0, xs, ...named)
"#;
    rejects_with(sibling, "type/generic.argument_constant");
    accepts(&sibling.replace("const side:", "const mode:"));
}

/// FN-8, FN-18. After the callback, side belongs to its dependent pack.
#[test]
fn a_dependent_spread_can_name_an_operator_selector() {
    let source = r#"operator route<const side: i64 = 0, ...Ps, ...As>(xs: tuple<...As>, f: const fn(...{Ps}) -> bool, args: ...{As for f}) -> bool
impl const fn route<...Ps, ...As>(xs: tuple<...As>, f: const fn(...{Ps}) -> bool, args: ...{As for f}) -> bool => true
const fn g(side: i64) -> bool => side == 7
const fn relay<...Us{1}>(xs: tuple<...Us>, named: ...{Us}) -> bool
    requires "side" in arg_keys(Us) => route(xs, g, ...named)
test t { assert relay((1,), side: 7) }
"#;
    accepts(source);
    let candidate = "impl const fn route<const side: i64 = 0, ";
    accepts(&source.replace("impl const fn route<", candidate));
}

/// GEN-10, GEN-17c, GEN-32. Two distinct keys settle a range of one
/// to two entries for both function calls and operator admission.
#[test]
fn required_keys_settle_a_whole_spreads_width() {
    let signature = "pair_values<...Ks{2}>(xs: tuple<...Ks>, entries: ...{Ks}) -> bool";
    let relay = r#"const fn relay<...Us{1:2}>(xs: tuple<...Us>, named: ...{Us}) -> bool
    requires "side" in arg_keys(Us) && "size" in arg_keys(Us) => pair_values(xs, ...named)
"#;
    for receiver in [
        format!("const fn {signature} => true"),
        format!("operator {signature}\nimpl const fn {signature} => true"),
    ] {
        let source = format!("{receiver}\n{relay}");
        accepts(&format!(
            r#"{source}test t {{ assert relay(("bid", 1), side: "ask", size: 2) }}"#
        ));
        let one = source.replace(r#" && "size" in arg_keys(Us)"#, "");
        rejects_with(&one, "type/pack.cardinality");
        let repeated = source.replace("\"size\"", "\"side\"");
        rejects_with(&repeated, "type/pack.cardinality");
    }
}

/// GEN-17a, GEN-32. A forwarding callback determines the candidate's names.
#[test]
fn operator_tuple_entries_do_not_override_callback_names() {
    let source = r#"operator op_both<...Ks>(xs: tuple<...Ks>, f: const fn(...{Ks}) -> i64, kwargs: ...{Ks}) -> bool
impl const fn op_both<...Ks>(xs: tuple<...Ks>, f: const fn(...{Ks}) -> i64, kwargs: ...{Ks}) -> bool
    requires "side" in arg_keys(Ks) => true
const fn relay<...Us{1}>(xs: tuple<...Us>, f: const fn(...{Us}) -> i64) -> bool
    CONDITION => op_both(xs, f, side: xs[0])
"#;
    let named = source.replace("CONDITION", r#"requires "side" in arg_keys(Us)"#);
    accepts(&named);
    // GEN-17a: a tuple equality supplies types and keeps the callback's keys.
    let stated = named
        .replace(", kwargs: ...{Ks}", "")
        .replace(", side: xs[0]", "")
        .replace("=> op_both", "&& tuple<...Us> == tuple<i64> => op_both");
    accepts(&stated);
    // GEN-17a, EXPR-7: the same naming source survives reconstruction.
    let rebuilt = stated.replace("op_both(xs, f)", "op_both((xs[0],), f)");
    accepts(&rebuilt);
    accepts(&rebuilt.replace(" && tuple<...Us> == tuple<i64>", ""));
    rejects_with(
        &rebuilt.replace(r#""side" in arg_keys(Us) && "#, ""),
        "operator/operator.no_candidate",
    );
    rejects_with(
        &stated.replace(r#""side" in arg_keys(Us) && "#, ""),
        "operator/operator.no_candidate",
    );
    rejects_with(
        &source.replace("CONDITION", ""),
        "operator/operator.no_candidate",
    );
    // GEN-7a.1, EXPR-7: the key proves no type. Only the corresponding
    // member of the forwarded pack is known to fit each input.
    let other = named
        .replace("...Us{1}>", "...Us{1}, ...Vs{1}>")
        .replace("(xs: tuple<...Us>", "(ys: tuple<...Vs>, xs: tuple<...Us>")
        .replace("side: xs[0]", "side: ys[0]");
    let pair = named
        .replace("...Us{1}", "...Us{2}")
        .replace("side: xs[0]", "side: xs[0], size: xs[1]");
    accepts(&pair);
    for wrong in [
        named.replace("side: xs[0]", "side: 1"),
        other,
        pair.replace("size: xs[1]", "size: xs[0]"),
    ] {
        rejects_with(&wrong, "operator/operator.no_candidate");
    }
}

#[test]
fn an_operators_own_requirement_reads_the_keys_of_a_named_pack() {
    // GEN-10, GEN-17, GEN-32 (proposed), #2498: the tuple gives the types
    // and the named arguments the keys, for the operator's `requires` too.
    let declared = "operator sample<...Ks>(defaults: tuple<...Ks>, kwargs: ...{Ks}) -> bool
    requires \"size\" in arg_keys(Ks)
impl const fn sample<...Ks>(defaults: tuple<...Ks>, kwargs: ...{Ks}) -> bool => true
";
    accepts(&format!(
        "{declared}test named {{ assert sample((0, \"\"), size: 2, side: \"bid\") }}"
    ));
    rejects_with(
        &format!("{declared}test named {{ assert sample((0, \"\"), count: 2, side: \"bid\") }}"),
        "operator/operator.no_candidate",
    );
}

#[test]
fn a_pattern_given_for_a_value_parameter_is_a_type() {
    // GEN-14, GEN-30 (proposed): a pattern's expansion stands for types.
    assert_eq!(
        only(
            "struct Sized<const N: i64> {
    values: list<i64, N>
}
const fn f<...Ts{1}>(value: Sized<...Pair<Ts, i64>>) -> bool => true"
        )
        .0,
        "type/generic.argument_kind"
    );
}

/// The codes of the findings of `source` after the declarations.
fn codes(source: &str) -> Vec<String> {
    let checked = common::module(&format!("{DECLARATIONS}{source}"));
    checked.findings.iter().map(|f| f.code.clone()).collect()
}

#[test]
fn r6_1_a_forwarded_pack_keeps_the_parameters_bounds() {
    // GEN-10c, GEN-29a: the callee's own `...Ts{2}` still holds.
    let declared = "const fn two<...Ts>(items: ...Ts{2}) -> i64 => 0\n";
    rejects_with(
        &format!("{declared}const fn f<...Us{{1}}>(xs: tuple<...Us>) -> i64 => two<...Us>(xs[0])"),
        "type/pack.cardinality",
    );
    accepts(&format!(
        "{declared}const fn f<...Us{{2}}>(xs: tuple<...Us>) -> i64 => two<...Us>(xs[0], xs[1])"
    ));
    // Bounds that leave no count are the parameter's own (GEN-10), not
    // those of arguments written out for a caller's pack.
    let checked = common::module(&format!(
        "{DECLARATIONS}const fn narrow<...Ts{{0:2}}>(items: ...Ts{{3}}) -> i64 => 0
test t {{ assert narrow(1, 2, 3) == 0 }}"
    ));
    let rules: Vec<_> = checked
        .findings
        .iter()
        .filter(|finding| finding.code == "type/pack.cardinality")
        .map(|finding| finding.rule)
        .collect();
    assert!(
        !rules.is_empty() && !rules.contains(&"GEN-29"),
        "{}",
        checked.report
    );
}

#[test]
fn r6_2_an_index_counts_a_pattern_as_its_types() {
    // GEN-30, EXPR-7: `tuple<...list<Ts>, str>` under `Ts{2}` has the
    // `str` at index 2.
    accepts("const fn f<...Ts{2}>(xs: tuple<...list<Ts>, str>) -> str => xs[2]");
    rejects_with(
        "const fn f<...Ts{2}>(xs: tuple<...list<Ts>, str>) -> str => xs[1]",
        "type/type.mismatch",
    );
    rejects_with(
        "const fn f<...Ts{2}>(xs: tuple<...list<Ts>, str>) -> str => xs[0]",
        "type/type.mismatch",
    );
}

#[test]
fn r6_3_an_inferred_capture_of_a_pattern_counts_its_types() {
    // GEN-10, GEN-30: `tuple<...list<Us>>` under `Us{2}` is two types.
    let declared = "const fn one<...Ts{1}>(xs: tuple<...Ts>) -> bool => true\n";
    assert!(
        !codes(&format!(
            "{declared}const fn f<...Us{{2}}>(xs: tuple<...list<Us>>) -> bool => one(xs)"
        ))
        .is_empty()
    );
    accepts(&format!(
        "{declared}const fn f<...Us{{1}}>(xs: tuple<...list<Us>>) -> bool => one(xs)"
    ));
}

#[test]
fn r6_4_a_forwarded_named_pack_is_counted() {
    // GEN-32: the tuple decides two types, and no named argument is given.
    let declared =
        "const fn named<...Ks>(defaults: tuple<...Ks>, kwargs: ...{Ks}) -> bool => true\n";
    rejects_with(
        &format!("{declared}const fn f<...Us{{2}}>(xs: tuple<...Us>) -> bool => named(xs)"),
        "type/pack.cardinality",
    );
    // Each named argument has the type at its place, and keeps its key.
    accepts(&format!(
        "{declared}const fn f<...Us{{2}}>(xs: tuple<...Us>) -> bool => named(xs, size: xs[0], side: xs[1])"
    ));
    rejects_with(
        &format!(
            "{declared}const fn f<...Us{{2}}>(xs: tuple<...Us>) -> bool => named(xs, size: xs[1], side: xs[0])"
        ),
        "type/type.mismatch",
    );
}

#[test]
fn r6_5_an_operator_written_pack_reaches_fixed_inputs() {
    // GEN-8, GEN-29: `op<...Us>(())` under `Us{2}` gives `()` for a
    // `tuple<Us[0], Us[1]>`.
    let declared = "operator op<...Ts>(xs: tuple<...Ts>) -> bool
impl const fn op<...Ts>(xs: tuple<...Ts>) -> bool => true
";
    assert!(
        !codes(&format!(
            "{declared}const fn f<...Us{{2}}>(xs: tuple<...Us>) -> bool => op<...Us>(())"
        ))
        .is_empty()
    );
    accepts(&format!(
        "{declared}const fn f<...Us{{2}}>(xs: tuple<...Us>) -> bool => op<...Us>(xs)"
    ));
}

#[test]
fn r6_6_a_pattern_binds_from_a_pattern() {
    // GEN-31: `tuple<...list<Us>>` matched with `tuple<...list<Ts>>`.
    accepts(
        "const fn columns<...Ts>(value: tuple<...list<Ts>>) -> bool => true
const fn f<...Us>(xs: tuple<...list<Us>>) -> bool => columns(xs)",
    );
}

#[test]
fn r6_7_a_field_of_a_forwarded_struct_keeps_its_pattern() {
    // GEN-30: `Columns<...Us>.cells` is `tuple<...list<Us>>`.
    accepts(
        "struct Columns<...Ts> {
    cells: tuple<...list<Ts>>
}
const fn f<...Us>(row: Columns<...Us>) -> tuple<...list<Us>> => row.cells",
    );
}

#[test]
fn r6_8_a_construction_takes_the_pack_its_field_binds() {
    // GEN-31, GEN-2: `Columns(cells: ([1], ["a"]))` is `Columns<i64, str>`.
    accepts(
        "struct Columns<...Ts> {
    cells: tuple<...list<Ts>>
}
test t {
    let c = Columns(cells: ([1], [\"a\"]))
    let typed: Columns<i64, str> = c
    let e = Columns(cells: ())
    let none: tuple<> = e.cells
}",
    );
}

#[test]
fn r6_9_a_fixed_pair_is_more_specific_than_a_pattern() {
    // GEN-5: `tuple<A, B>` before `tuple<...list<Ts>>` for two lists.
    let checked = common::module(&format!(
        "{DECLARATIONS}operator pick<T>(value: T) -> str
impl const fn pick<...Ts>(value: tuple<...list<Ts>>) -> str => \"pattern\"
impl const fn pick<A, B>(value: tuple<A, B>) -> str => \"pair\"
const fn choices() -> str => pick(([1], [\"a\"]))"
    ));
    assert!(!checked.rejected, "{}", checked.report);
    assert_eq!(common::selected(&checked, "choices"), ["pick(tuple<A, B>)"]);
}

#[test]
fn r6_10_a_selected_value_member_takes_no_expansion() {
    // FN-4, GEN-29: value code selects `pick<T>`, which has no pack.
    let checked = common::module(&format!(
        "{DECLARATIONS}fn pick<...Ts>(x: tuple<...Ts>) -> bool => true
const fn pick<T>(x: T) -> bool => true
const fn f<...Us>(xs: tuple<...Us>) -> bool => pick<...Us>(1)"
    ));
    assert!(
        checked
            .findings
            .iter()
            .any(|f| f.code == "type/generic.argument_count" && f.primary == "..."),
        "{}",
        checked.report
    );
}

#[test]
fn r6_12_repeated_pack_arities_are_correlated() {
    // GEN-10d condition 4: `Three<...list<Ts>, ...Ts>` gives 2n arguments.
    rejects_with(
        "struct Three<A, B, C> {
    a: A
    b: B
    c: C
}
const fn f<...Ts>(x: Three<...list<Ts>, ...Ts>) -> bool => true",
        "type/generic.argument_count",
    );
    // Two of each type for four arguments is a pack of two.
    accepts(
        "struct Four<A, B, C, D> {
    a: A
    b: B
    c: C
    d: D
}
const fn f<...Ts>(x: Four<...list<Ts>, ...Ts>) -> bool => true",
    );
}

#[test]
fn r6_13_an_inner_expansion_of_the_pattern_pack_is_whole() {
    // GEN-30 condition 2: in `tuple<...tuple<Ts, ...Ts>>` the inner `...Ts`
    // is every type, after the one the pattern is written for.
    accepts(
        "const fn g<...Ts>(x: tuple<...Ts>, y: tuple<...tuple<Ts, ...Ts>>) -> bool => true
test t { assert g((1, \"a\"), ((1, 2, \"b\"), (\"a\", 3, \"c\"))) }",
    );
    assert!(
        !codes(
            "const fn g<...Ts>(x: tuple<...Ts>, y: tuple<...tuple<Ts, ...Ts>>) -> bool => true
test t { assert g((1, \"a\"), ((1, 1), (\"a\", \"a\"))) }"
        )
        .is_empty()
    );
}

#[test]
fn r6_11_a_nested_expansion_is_weighed_whole() {
    // GEN-10, GEN-30: `tuple<...tuple<Ts, ...Ts>>` holds every type of the
    // pack once for each of them. For 101 types it is past the type-size
    // bound, and the field has no type, where for 3 it has one.
    let field = |count: usize| {
        let types = vec!["i64"; count].join(", ");
        common::module(&format!(
            "{DECLARATIONS}struct Square<...Ts> {{
    cells: tuple<...tuple<Ts, ...Ts>>
}}
const fn f(s: Square<{types}>) -> bool {{
    let c: tuple<> = s.cells
    return true
}}"
        ))
    };
    let small = field(3);
    assert!(
        small
            .findings
            .iter()
            .any(|f| f.code == "type/type.mismatch"),
        "{}",
        small.report
    );
    let large = field(101);
    assert!(
        !large
            .findings
            .iter()
            .any(|f| f.code == "type/type.mismatch"),
        "{}",
        large.report.chars().take(2000).collect::<String>()
    );
}

#[test]
fn r6_r2_3_an_inferred_pattern_capture_keeps_its_type_and_requirements() {
    // GEN-7, GEN-30: `echo(xs)` for `xs: tuple<...list<Us>>` is that tuple,
    // and the callee's requirements are proved for `list<Us>`.
    let wrapper = "const fn f<...Us{2}>(xs: tuple<...list<Us>>) -> tuple<...list<Us>> {
    let copy = echo(xs)
    return copy
}";
    accepts(wrapper);
    rejects_with(
        "const fn f<...Us{2}>(xs: tuple<...list<Us>>) -> bool {
    let copy: i64 = echo(xs)
    return true
}",
        "type/type.mismatch",
    );
    let structures = "const fn structures<...Ts>(x: tuple<...Ts>) -> bool requires each T in types(Ts) { T in struct } => true\n";
    rejects_with(
        &format!(
            "{structures}const fn f<...Us{{2}}>(xs: tuple<...list<Us>>) -> bool => structures(xs)"
        ),
        "constraint/requires.unmet",
    );
    // The pattern's type is tested at each of the source's types: a
    // `Pair<Us, i64>` is a struct, and no type of `Us{0}` is tested
    // (GEN-7, GEN-10a).
    accepts(&format!(
        "{structures}const fn f<...Us{{2}}>(xs: tuple<...Pair<Us, i64>>) -> bool => structures(xs)"
    ));
    accepts(&format!(
        "{structures}const fn f<...Us{{0}}>(xs: tuple<...list<Us>>) -> bool => structures(xs)"
    ));
}

#[test]
fn r6_r2_4_a_forwarded_named_pack_keeps_its_keys() {
    // GEN-32: the keys `size` and `side` hold when the wrapper is
    // specialised, and the callee's requirement on them is rechecked.
    let declared = "const fn named<...Ks>(defaults: tuple<...Ks>, kwargs: ...{Ks}) -> bool
    requires any k in arg_keys(Ks) { k == \"side\" } => true
";
    accepts(&format!(
        "{declared}const fn f<...Us{{2}}>(xs: tuple<...Us>) -> bool => named(xs, size: xs[0], side: xs[1])
test t {{ assert f((1, \"a\")) }}"
    ));
    rejects_with(
        &format!(
            "{declared}const fn f<...Us{{2}}>(xs: tuple<...Us>) -> bool => named(xs, size: xs[0], width: xs[1])
test t {{ assert f((1, \"a\")) }}"
        ),
        "constraint/requires.unmet",
    );
}

#[test]
fn r6_r2_10_runtime_code_checks_the_member_it_selects() {
    // FN-4, GEN-29: in a `when` block `pick<...Us>(1)` selects the value
    // member, which has no pack.
    let checked = common::module(&format!(
        "{DECLARATIONS}fn pick<...Ts>(x: tuple<...Ts>) -> bool => true
const fn pick<T>(x: T) -> bool => true
fn f<...Us>(xs: tuple<...Us>) -> bool {{
    when {{ return pick<...Us>(1) }}
}}"
    ));
    assert!(
        checked
            .findings
            .iter()
            .any(|f| f.code == "type/generic.argument_count" && f.primary == "..."),
        "{}",
        checked.report
    );
}

#[test]
fn r6_r2_10_composition_keeps_the_temporal_member() {
    // FN-4, GEN-29: composition selects `pick<...Ts>` for a connection,
    // which takes the expansion.
    accepts(
        "fn pick<...Ts>(x: tuple<...Ts>) -> bool => true
const fn pick<T>(x: T) -> bool => true
fn f<...Us>(xs: tuple<...Us>) -> bool => pick<...Us>(xs)",
    );
}

#[test]
fn r6_r2_11_a_projected_member_is_weighed_at_each_expansion() {
    // GEN-10, GEN-30: `Ts[key]` is written once for each type of the
    // pack. With key 0, a first type of 200 `i64`s and 59 more types, the
    // field weighs past the type-size bound and has no type.
    let wide = vec!["i64"; 200].join(", ");
    let rest = vec!["i64"; 59].join(", ");
    let checked = common::module(&format!(
        "{DECLARATIONS}struct Wide<const key: i64, ...Ts> {{
    cells: tuple<...tuple<Ts, Ts[key]>>
}}
const fn f(s: Wide<0, tuple<{wide}>, {rest}>) -> bool {{
    let c: tuple<> = s.cells
    return true
}}"
    ));
    assert!(
        !checked
            .findings
            .iter()
            .any(|f| f.code == "type/type.mismatch"),
        "{}",
        checked.report.chars().take(2000).collect::<String>()
    );
    // A small pack still has its type.
    let checked = common::module(&format!(
        "{DECLARATIONS}struct Wide<const key: i64, ...Ts> {{
    cells: tuple<...tuple<Ts, Ts[key]>>
}}
const fn f(s: Wide<0, i64, str>) -> bool {{
    let c: tuple<> = s.cells
    return true
}}"
    ));
    assert!(
        checked
            .findings
            .iter()
            .any(|f| f.code == "type/type.mismatch"),
        "{}",
        checked.report
    );
}

#[test]
fn r6_r2_13_an_inner_expansion_is_whole_when_only_the_pattern_binds() {
    // GEN-30 condition 2, GEN-31: with no other parameter, the pattern
    // `tuple<Ts, ...Ts>` alone binds `Ts` as `i64, str`.
    accepts(
        "const fn g<...Ts>(y: tuple<...tuple<Ts, ...Ts>>) -> bool => true
test t { assert g(((1, 2, \"b\"), (\"a\", 3, \"c\"))) }",
    );
    accepts(
        "const fn g<...Ts>(y: tuple<...tuple<Ts, ...Ts>>) -> tuple<...Ts>? => null
const fn h() -> bool {
    let typed: tuple<i64, str>? = g(((1, 2, \"b\"), (\"a\", 3, \"c\")))
    return true
}",
    );
    rejects_with(
        "const fn g<...Ts>(y: tuple<...tuple<Ts, ...Ts>>) -> tuple<...Ts>? => null
const fn h() -> bool {
    let n: i64? = g(((1, 2, \"b\"), (\"a\", 3, \"c\")))
    return true
}",
        "type/type.mismatch",
    );
    // Inference weighs the inner expansions as it writes them: three
    // nested ones over 22 types are past the type-size bound, and a flat
    // tuple of integers matches none of them.
    let flat = vec!["1"; 22].join(", ");
    let checked = common::module(&format!(
        "{DECLARATIONS}const fn g<...Ts>(y: tuple<...tuple<Ts, ...tuple<Ts, ...tuple<Ts, ...Ts>>>>) -> bool => true
test t {{ assert g(({flat})) }}"
    ));
    assert!(checked.rejected, "{}", checked.report);
    // Each inner tuple holds every type of the pack after its own.
    assert!(
        !codes(
            "const fn g<...Ts>(y: tuple<...tuple<Ts, ...Ts>>) -> bool => true
test t { assert g(((1, 1), (\"a\", \"a\"))) }"
        )
        .is_empty()
    );
}

/// The codes a module reports, each with the text it stands at.
fn faults(text: &str) -> Vec<String> {
    common::module(text)
        .findings
        .iter()
        .map(|finding| format!("{} {}", finding.code, finding.primary))
        .collect()
}

/// GEN-8b, condition 4: a named pack's types are never written, so the
/// arguments a call writes are for the other parameters, in order.
#[test]
fn written_arguments_skip_a_named_pack() {
    let body = "(named: ...{Fields}) -> str => B\n";
    let call = "const fn f() -> str => tag<1, \"x\">(k: 2)\ninstantiate tag<1, \"x\">\n";
    for generics in [
        "<...Fields, const A: i64, const B: str>",
        "<const A: i64, ...Fields, const B: str>",
        "<const A: i64, const B: str, ...Fields>",
    ] {
        let text = format!("const fn tag{generics}{body}{call}");
        assert_eq!(faults(&text), NONE, "{generics}");
    }
    for text in [
        "const fn t<...Fields, T>(x: T, named: ...{Fields}) -> T => x\n\
         const fn f() -> i64 => t<i64>(3, k: 2)\n",
        "operator t<...Fields, T>(named: ...{Fields}) -> T\n\
         impl const fn t<...Fields>(named: ...{Fields}) -> str => \"s\"\n\
         const fn f() -> str => t<str>(k: 2)\n",
        "const fn t<...Fields, const A: i64, ...Ts>(items: ...Ts, named: ...{Fields}) -> i64 => A\n\
         const fn f() -> i64 => t<7, i64, bool>(1, true, k: \"a\")\n",
        "const fn t<...Fields, T, const v: list<T>>(named: ...{Fields}) -> list<T> => v\n\
         const fn f() -> list<i64> => t<i64, [1, 2]>(k: 2)\n",
    ] {
        assert_eq!(faults(text), NONE, "{text}");
    }
    let tag = format!("const fn tag<...Fields, const A: i64, const B: str>{body}");
    for (call, found) in [
        ("tag<1, 2>(k: 2)", "type/type.mismatch 2"),
        ("tag<i64, \"x\">(k: 2)", "type/generic.argument_kind i64"),
        (
            "tag<1, \"x\", i64>(k: 2)",
            "type/generic.argument_count tag",
        ),
    ] {
        let text = format!("{tag}const fn f() -> str => {call}\n");
        assert_eq!(faults(&text), [found], "{call}");
    }
}

/// GEN-8, GEN-8b, GEN-14a: a call writes a pack's types whether or not a
/// parameter uses the pack.
#[test]
fn a_call_writes_a_pack_no_parameter_uses() {
    let blank = "const fn blank<...Ts>() -> tuple<...Ts>? => null\n";
    let sized =
        "const fn sized<...Ts>(n: i64) -> i64 requires each T in types(Ts) { T == i64 } => n\n";
    for text in [
        format!("{blank}const fn f() -> tuple<i64, str>? => blank<i64, str>()\n"),
        format!("{blank}const fn f<...Us>(x: tuple<...Us>) -> tuple<...Us>? => blank<...Us>()\n"),
        format!("{sized}const fn f() -> i64 => sized<i64>(1)\n"),
        "struct Row<T, ...Ts> { v: T }\n\
         const fn row<T, ...Ts>(v: T) -> Row<T, ...Ts> => Row<T, ...Ts>(v: v)\n\
         const fn f() -> i64 { let r = row<i64, str>(1)\n return r.v }\n"
            .to_string(),
        "const fn n<...Ts>() -> i64 { var c = 0\n for k in arg_keys(Ts) { c += 1 }\n return c }\n\
         const fn f() -> i64 => n<i64, str>()\n"
            .to_string(),
        "operator e<...Ts>() -> list<tuple<...Ts>>\n\
         impl const fn e<...Ts>() -> list<tuple<...Ts>> => []\n\
         const fn f() -> bool { let v = e<i64, str>()\n return v == [] }\n"
            .to_string(),
    ] {
        assert_eq!(faults(&text), NONE, "{text}");
    }
    let keys = "const fn order<R, ...Ps>(g: const fn(...{Ps}) -> R) -> i64 => 1\n\
                const fn s(p: i64) -> i64 => p\n";
    for (text, found) in [
        (
            format!("{blank}const fn f() -> bool {{ let v = blank<3>()\n return true }}\n"),
            "type/generic.argument_kind 3",
        ),
        (
            format!("{sized}const fn f() -> i64 => sized<str>(1)\n"),
            "constraint/requires.unmet sized<str>(1)",
        ),
        (
            "const fn t<...Fields>(named: ...{Fields}) -> i64 => 1\n\
             const fn f() -> i64 => t<i64>(k: 2)\n"
                .to_string(),
            "type/generic.argument_count t",
        ),
        (
            format!("{keys}const fn f() -> i64 => order<i64, i64>(s)\n"),
            "type/generic.argument_count order",
        ),
    ] {
        assert_eq!(faults(&text), [found], "{text}");
    }
}

/// GEN-10c, condition 4, and GEN-14a: a struct's application writes every
/// argument, so the parameters after its pack take the last ones.
#[test]
fn struct_arguments_after_a_pack_are_the_last_ones() {
    let tagged = "struct Tagged<...Ts, const n: i64> { v: i64 }\n";
    for text in [
        "const limit: i64 = 3\n\
         const fn f(t: Tagged<i64, 3>) -> i64 => t.v\n\
         const fn g(t: Tagged<i64, limit>) -> i64 => f(t)\n\
         const fn h<T, const k: i64>(t: Tagged<T, k>) -> i64 => t.v\n\
         const fn i(t: Tagged<3>) -> i64 => t.v\n\
         const fn j() -> i64 => f(Tagged<i64, 3>(v: 1))\n",
        "const fn f<...Us{2}>(t: Tagged<...Us, 3>) -> i64 => t.v\n\
         const fn g<...Us>(t: Tagged<...Us, 3>) -> i64 => t.v\n",
        "struct M<A, ...Ts, U, const n: i64> {\n a: A\n u: U\n}\n\
         const fn f(t: M<i64, str, bool, 3>) -> i64 => t.a\n",
        "struct M<...Ts, const v: tuple<...Ts>> { a: i64 }\n\
         const fn f(t: M<i64, str, (1, \"a\")>) -> i64 => t.a\n",
        "abstract struct P<const n: i64> { xs: list<i64, n> }\n\
         struct M<...Ts, const n: i64>: P<n> { v: i64 }\n\
         const fn f(t: M<i64, 2>) -> P<2> => t\n",
    ] {
        assert_eq!(faults(&format!("{tagged}{text}")), NONE, "{text}");
    }
    for (text, found) in [
        (
            "const fn f(t: Tagged<i64, str>) -> i64 => t.v\n",
            "type/generic.argument_kind str",
        ),
        (
            "const fn f(t: Tagged<3, 3>) -> i64 => t.v\n",
            "type/generic.argument_kind 3",
        ),
        (
            "struct M<...Ts{2}, const n: i64> { v: i64 }\n\
             const fn f(t: M<i64, str, bool>) -> i64 => t.v\n",
            "type/generic.argument_kind bool",
        ),
        (
            "const fn f<...Us{1:*}>(t: Tagged<...Us>) -> i64 => t.v\n",
            "type/generic.argument_kind Us",
        ),
        (
            "struct M<...Ts, const v: tuple<...Ts>> { a: i64 }\n\
             const fn f(t: M<i64, str, (1, 2)>) -> i64 => t.a\n",
            "type/type.mismatch (1, 2)",
        ),
        (
            "struct M<...Ts, const n: i64> { xs: list<i64, n> }\n\
             const fn f() -> i64 { let m = M<i64, 2>(xs: [4, 5, 6])\n return 1 }\n",
            "type/type.mismatch [4, 5, 6]",
        ),
        (
            "struct M<...Ts, const n: i64> { v: set<tuple<...Ts>> }\n\
             const fn f(t: M<f64, 3>) -> i64 => 1\n",
            "type/key.unstable M<f64, 3>",
        ),
        (
            "abstract struct P<T> { x: T }\n\
             struct M<...Ts, U>: P<U> { v: i64 }\n\
             const fn f(t: M<i64, str>) -> P<i64> => t\n",
            "type/type.mismatch t",
        ),
    ] {
        assert_eq!(faults(&format!("{tagged}{text}")), [found], "{text}");
    }
    // The report names the parameter the argument is for.
    let checked = common::module(&format!(
        "{tagged}const fn f(t: Tagged<i64, str>) -> i64 => t.v\n"
    ));
    assert!(
        checked.report.contains("`Tagged` takes a value for `n`"),
        "{}",
        checked.report
    );
}

/// GEN-10c and GEN-14a: a field that names a struct's second pack is typed by
/// that pack's argument, so a value of another type does not fit it.
#[test]
fn a_field_of_a_second_pack_has_its_argument() {
    let two = "struct S<...As, ...Ps> {\n a: tuple<...As>\n p: tuple<...Ps>\n}\n";
    for text in [
        "const fn f(s: S<i64, str>) -> tuple<str> => s.p\n",
        "const fn f() -> S<i64, str> => S<i64, str>(a: (1,), p: (\"x\",))\n",
    ] {
        assert_eq!(faults(&format!("{two}{text}")), NONE, "{text}");
    }
    for (text, found) in [
        (
            "const fn f(s: S<i64, str>) -> tuple<bool> => s.p\n",
            "type/type.mismatch s.p",
        ),
        (
            "const fn f() -> S<i64, str> => S<i64, str>(a: (1,), p: (true,))\n",
            "type/type.mismatch true",
        ),
    ] {
        assert_eq!(faults(&format!("{two}{text}")), [found], "{text}");
    }
}

/// GEN-2e, GEN-10d, TYPE-4: the same flat arguments have two different
/// splits. Only the first pack contributes to `left`.
#[test]
fn constructor_fields_keep_the_inferred_pack_split() {
    let source = |left: &str, expected: &str| {
        format!(
            "struct S<...As, ...Ps> {{
                left: tuple<...As>
                a: list<tuple<...As, ...Ps>>
            }}
            const fn direct() -> bool {{
                let s = S(left: {left}, a: [(true, 1, 1.5)])
                let l: {expected} = s.left
                let middle: i64 = s.a[0][1]
                return true
            }}\n"
        )
    };
    for (left, right, wrong) in [
        ("(true,)", "tuple<bool>", "tuple<bool, i64>"),
        ("(true, 1)", "tuple<bool, i64>", "tuple<bool>"),
    ] {
        assert_eq!(faults(&source(left, right)), NONE, "{left}");
        for expected in [wrong, "str"] {
            let checked = common::module(&source(left, expected));
            assert_eq!(checked.findings.len(), 1, "{}", checked.report);
            let finding = &checked.findings[0];
            assert_eq!(finding.code, "type/type.mismatch");
            assert_eq!(finding.primary, "s.left");
            assert!(finding.message.contains(right), "{}", checked.report);
        }
    }
}

/// GEN-10d: the second pack itself expands to all its types, or none.
#[test]
fn later_struct_pack_keeps_its_own_width() {
    let text = "struct S<...As, ...Ps> {
        left: tuple<...As>
        right: tuple<...Ps>
    }
    const fn f() -> bool {
        let wide = S(left: (true,), right: (1, 1.5))
        let narrow = S(left: (true, 1, 1.5), right: ())
        let pair: tuple<i64, f64> = wide.right
        let empty: tuple<> = narrow.right
        return true
    }\n";
    assert_eq!(faults(text), NONE);
}

/// GEN-10d: a single forwarded parameter in the later pack can still
/// expand to zero or several types at the making call.
#[test]
fn a_forwarded_later_pack_keeps_its_boundary() {
    use hgl_analyser::Type;
    let checked = common::module(
        "struct S<...As, ...Ps> {
            left: tuple<...As>
            right: tuple<...Ps>
        }
        const fn make<...Us>(u: tuple<...Us>) -> tuple<bool> {
            let s = S(left: (true,), right: u)
            return s.left
        }
        const fn caller() -> bool {
            let empty = make(())
            let wide = make((1, 1.5))
            return true
        }\n",
    );
    assert!(!checked.rejected, "{}", checked.report);
    let local = common::body(&checked, "make")
        .locals
        .iter()
        .find(|local| local.name == "s")
        .unwrap();
    let Type::Named { widths, .. } = &local.ty else {
        panic!("expected the inferred struct")
    };
    assert_eq!(widths.as_deref(), Some(&[1, 1][..]));
}

/// GEN-10d, TYPE-1: the list belongs to the second pack, outside the key.
#[test]
fn a_key_uses_only_the_pack_in_its_field() {
    let checked = common::module(
        "struct S<...As, ...Ps> {
            left: dict<tuple<...As>, i64>
            a: list<tuple<...As, ...Ps>>
        }
        const fn direct() -> bool {
            let s = S(left: {(true,): 1}, a: [(true, [1], 1.5)])
            let keys: dict<tuple<bool>, i64> = s.left
            return true
        }\n",
    );
    assert!(!checked.rejected, "{}", checked.report);
}

/// TYPE-25.8, GEN-10d: each argument keeps a key's parts only where its own
/// pack is used in a key, by the inferred split and not by its position.
#[test]
fn an_inferred_split_keeps_key_parts_in_the_pack_that_uses_them() {
    use hgl_analyser::{Argument, Type};
    let checked = common::module(
        "struct Bond { id: str }
        struct S<...As, ...Ps> {
            left: tuple<...As>
            right: set<tuple<...Ps>>
        }
        const fn f(b: Bond, held: set<tuple<Bond with key {.id}, Bond with key {.id}>>) -> bool {
            let s = S(left: (b,), right: held)
            let one: tuple<Bond> = s.left
            let back: set<tuple<Bond with key {.id}, Bond with key {.id}>> = s.right
            return true
        }\n",
    );
    assert!(!checked.rejected, "{}", checked.report);
    let local = common::body(&checked, "f")
        .locals
        .iter()
        .find(|local| local.name == "s")
        .unwrap();
    let Type::Named {
        arguments, widths, ..
    } = &local.ty
    else {
        panic!("expected the inferred struct")
    };
    assert_eq!(widths.as_deref(), Some(&[1, 2][..]));
    let keyed: Vec<_> = arguments
        .iter()
        .map(|argument| matches!(argument, Argument::Type(Type::Keyed(..))))
        .collect();
    assert_eq!(keyed, [false, true, true]);
}

/// UNIT-7, TYPE-5, GEN-10d: a default inherited through an ordinary
/// parameter between two packs uses that parameter's actual argument.
#[test]
fn an_inherited_default_uses_the_slot_between_packs() {
    let checked = common::module(
        "abstract struct Base<T> { copy: T = 1 }
        struct S<...As, T, ...Ps> : Base<T> {
            left: tuple<...As>
            middle: T
            right: tuple<...Ps>
        }
        const fn direct() -> bool {
            let s = S(left: (true,), middle: 2, right: (false, 1.5))
            let copied: i64 = s.copy
            return true
        }\n",
    );
    assert!(!checked.rejected, "{}", checked.report);
}

/// TYPE-9, TYPE-16, GEN-10d: an atomic in the second pack belongs to
/// the delta even when it is not the last argument.
#[test]
fn held_values_use_the_pack_that_owns_each_argument() {
    use hgl_analyser::hir::TypePackArgument;
    use hgl_analyser::{Argument, Detail, NamedKind, Scalar, Type, held_type};

    let checked = common::module(
        "struct S<...As, ...Ps> {
            first: tuple<...As>
            changes: delta<tuple<...Ps>>
        }\n",
    );
    assert!(!checked.rejected, "{}", checked.report);
    let program = &checked.program;
    let module = program.module_index("m").unwrap();
    let unit = &program.modules[module];
    let declaration = unit
        .declarations
        .iter()
        .position(|d| d.name == "S")
        .unwrap();
    let Detail::Struct(read) = &unit.details[declaration] else {
        panic!("expected S")
    };
    let payload = Type::Tuple(vec![Type::Scalar(Scalar::Bool)]);
    let atomic = Type::atomic(payload.clone());
    let packs = [
        TypePackArgument::positional(0, vec![atomic.clone()]),
        TypePackArgument::positional(1, vec![atomic.clone(), atomic.clone()]),
    ];
    let ty = Type::Named {
        module,
        declaration,
        name: "S".into(),
        kind: NamedKind::Struct,
        arguments: vec![Argument::Type(atomic.clone()); 3],
        widths: read.pack_widths(&packs),
    };
    let Type::Named { arguments, .. } = held_type(program, &ty) else {
        panic!("expected S")
    };
    assert_eq!(
        arguments,
        [
            Argument::Type(payload),
            Argument::Type(atomic.clone()),
            Argument::Type(atomic)
        ]
    );
}

/// Each text of `clean` reports nothing, and each of `faulty` just what is
/// beside it, both after `declared`.
#[track_caller]
fn each(declared: &str, clean: &[&str], faulty: &[(&str, &str)]) {
    for text in clean {
        assert_eq!(faults(&format!("{declared}{text}")), NONE, "{text}");
    }
    for (text, found) in faulty {
        assert_eq!(faults(&format!("{declared}{text}")), [*found], "{text}");
    }
}

/// GEN-10c, ERR-9: an expansion of a pack whose bounds are out of order is
/// read on, after that one report.
#[test]
fn an_expansion_with_faulty_bounds_is_read_on() {
    let checked = common::module(
        "struct Tagged<...Ts, const n: i64> { x: i64 }\n\
         const fn f<...Us{1:0}>(t: Tagged<...Us, 3>) -> i64 => t.x\n",
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:3:20 type/pack.cardinality GEN-10"]
    );
}

/// GEN-10d, GEN-14: a struct's arguments reject where no number of types that
/// an expansion may hold gives each parameter one of its kind.
#[test]
fn an_expansion_needs_one_length_that_fits() {
    let declared = "struct Tagged<...Ts, const n: i64> { x: i64 }\n\
                    struct Two<const a: i64, ...Ts, const b: i64> { x: i64 }\n\
                    struct Pair<T, const a: i64> { x: T }\n";
    each(
        declared,
        &[
            "const fn f<...Us{0:1}>(t: Tagged<str, ...Us, 3>) -> i64 => 1\n",
            "const fn f<...Us{0:1}>(t: Tagged<3, ...Us>) -> i64 => 1\n",
            "const fn f<...Us{0:2}, ...Vs{0:*}>(t: Tagged<...Us, str, ...Vs, 3>) -> i64 => 1\n",
            "const fn f<...Us{0:1}>(t: Two<1, ...Us, 2>) -> i64 => 1\n",
            "const fn f<...Us{0:2}>(t: Two<...Us, 1, 2>) -> i64 => 1\n",
            "const fn f<...Us{0:1}>(t: Pair<...Us, 2>) -> i64 => 1\n",
        ],
        &[
            (
                "const fn f<...Us{0:1}>(t: Tagged<str, ...Us>) -> i64 => 1\n",
                "type/generic.argument_kind Us",
            ),
            (
                "const fn f<...Us{0:*}>(t: Tagged<...Us>) -> i64 => 1\n",
                "type/generic.argument_kind Us",
            ),
            (
                "const fn f<...Us{0:2}>(t: Two<...Us, str, 2>) -> i64 => 1\n",
                "type/generic.argument_kind Us",
            ),
        ],
    );
}

/// GEN-10c, GEN-10d, GEN-14: that length also gives the struct's pack a
/// number of types it takes, and is one for each time a pack is spread.
#[test]
fn an_expansion_fits_with_one_length_and_the_packs_bounds() {
    let declared = "struct One<...Ts{1}, const n: i64> { x: i64 }\n\
                    struct Most<...Ts{0:1}, const n: i64> { x: i64 }\n\
                    struct Many<...Ts{3:*}, const n: i64> { x: i64 }\n\
                    struct R<A, ...Ts, const n: i64> { x: A }\n\
                    struct Ends<const a: i64, ...Ts, T> { x: T }\n";
    each(
        declared,
        &[
            "const fn f<...Us{0:1}>(t: One<...Us, 3>) -> i64 => 1\n",
            "const fn f<...Us{0:1}>(t: One<...Us, str, 3>) -> i64 => 1\n",
            "const fn f<...Us{0:4}>(t: Most<str, ...Us, 3>) -> i64 => 1\n",
            "const fn f<...Us>(t: Many<...Us, 3>) -> i64 => 1\n",
            "const fn f<...Us{0:1}>(t: Many<...Us, str, ...Us, 3>) -> i64 => 1\n",
            "const fn f<...Us{0:1}>(t: R<...Us, ...Us, 3>) -> i64 => 1\n",
            "const fn f<...Us{0:1}, ...Vs{0:1}>(t: R<...Us, 3, ...Vs>) -> i64 => 1\n",
            "const fn f<...Us{0:2}>(t: Ends<1, ...Us, ...Us>) -> i64 => 1\n",
            "const fn f<...Us{0:1}, ...Vs{0:1}>(t: Ends<...Us, 1, ...Vs>) -> i64 => 1\n",
        ],
        &[
            (
                "const fn f<...Us{0:1}>(t: One<3, ...Us>) -> i64 => 1\n",
                "type/generic.argument_kind Us",
            ),
            (
                "const fn f<...Us{0:4}>(t: Many<3, ...Us>) -> i64 => 1\n",
                "type/generic.argument_kind Us",
            ),
            (
                "const fn f<...Us{0:1}>(t: R<...Us, 3, ...Us>) -> i64 => 1\n",
                "type/generic.argument_kind Us",
            ),
            (
                "const fn f<...Us{0:*}>(t: R<...Us, 3, ...Us>) -> i64 => 1\n",
                "type/generic.argument_kind Us",
            ),
            (
                "const fn f<...Us{0:1}>(t: Ends<...Us, 1, ...Us>) -> i64 => 1\n",
                "type/generic.argument_kind Us",
            ),
        ],
    );
}

/// GEN-10c, GEN-10d: two packs that are each spread twice add an even number
/// of types, whatever their lengths are, and a count that no lengths give
/// rejects at the struct's name.
#[test]
fn the_lengths_of_several_packs_are_judged_together() {
    let declared = "struct Two<...Ts{2}, const n: i64> { x: i64 }\n\
                    struct Three<...Ts{3}, const n: i64> { x: i64 }\n\
                    struct Row<...Ts{3}> { x: i64 }\n";
    each(
        declared,
        &[
            "const fn f<...Us{1:2}, ...Vs{0:1}>(t: Two<...Us, ...Us, 3, ...Vs>) -> i64 => 1\n",
            "const fn f<...Us{0:1}, ...Vs{0:1}>(t: Two<...Us, ...Us, ...Vs, ...Vs, 3>) -> i64 => 1\n",
            "const fn f<...Us{0:1}, ...Vs{0:1}>(t: Row<...Us, ...Us, str, ...Vs, ...Vs>) -> i64 => 1\n",
            "const fn f<...Us{0:1}, ...Vs{0:1}>(t: Row<...Us, ...Us, ...Vs>) -> i64 => 1\n",
        ],
        &[
            (
                "const fn f<...Us{1:2}, ...Vs{0:1}>(t: Three<...Us, ...Us, 3, ...Vs>) -> i64 => 1\n",
                "type/generic.argument_kind Us",
            ),
            (
                "const fn f<...Us{0:1}, ...Vs{0:1}>(t: Three<3, ...Us, ...Us, ...Vs, ...Vs>) -> i64 => 1\n",
                "type/generic.argument_count Three",
            ),
            (
                "const fn f<...Us{0:1}, ...Vs{0:1}>(t: Row<...Us, ...Us, ...Vs, ...Vs>) -> i64 => 1\n",
                "type/generic.argument_count Row",
            ),
        ],
    );
    let checked = common::module(
        "struct Three<...Ts{3}, const n: i64> { x: i64 }\n\
         const fn f<...Us{0:1}, ...Vs{0:1}>(t: Three<3, ...Us, ...Us, ...Vs, ...Vs>) -> i64 => 1\n",
    );
    assert_eq!(
        checked.findings[0].message,
        "`Three` takes 4 arguments, and 1, 2 for each type of `Us` and 2 for each type of `Vs` \
         are given"
    );
}

/// GEN-10d, GEN-14: a list that spreads many packs twice is judged as a short
/// one is, with no number of packs past which it is accepted.
#[test]
fn many_packs_spread_twice_are_still_judged() {
    let packs: Vec<String> = (0..40).map(|at| format!("U{at}")).collect();
    let bounded: Vec<String> = packs.iter().map(|at| format!("...{at}{{0:1}}")).collect();
    let spread: Vec<String> = packs.iter().map(|at| format!("...{at}")).collect();
    let (bounded, spread) = (bounded.join(", "), spread.join(", "));
    each(
        "struct R<A, ...Ts, const n: i64> { x: A }\n",
        &[&format!(
            "const fn f<{bounded}>(t: R<{spread}, {spread}, 3>) -> i64 => 1\n"
        )],
        &[(
            &format!("const fn f<{bounded}>(t: R<{spread}, 3, {spread}>) -> i64 => 1\n"),
            "type/generic.argument_kind U0",
        )],
    );
}

/// GEN-10d, GEN-14: what is spread before the first value is counted by
/// itself too. Each `Y` is there twice and `Z` is empty, so no lengths give
/// the struct's pack the 81 types it takes, though they may give it 80.
#[test]
fn what_is_before_the_first_value_is_counted_by_itself() {
    let each_of = |text: &str| -> String {
        let one = |at: usize| text.replace('#', &at.to_string());
        (1..=80).map(one).collect()
    };
    let (parameters, types) = (each_of("const n#: i64, A#, "), each_of("A#, "));
    let bounded = each_of("...X#{0:1}, ...Y#{0:1}, ");
    let (twice, beside) = (each_of("...Y#, ...Y#, "), each_of("1, ...X#, ...Y#, "));
    let declared = |held: u64| {
        format!(
            "struct R<...Ts{{{held}}}, {parameters}const last: i64> {{ x: tuple<{types}i64> }}\n"
        )
    };
    let given = format!(
        "const fn f<{bounded}...Z{{0:1}}>(t: R<{twice}...Z, {beside}1, ...Z>) -> i64 => 1\n"
    );
    each(&declared(80), &[&given], &[]);
    each(
        &declared(81),
        &[],
        &[(&given, "type/generic.argument_kind Y1")],
    );
}

/// GEN-10: a list made to need more failed tries than the compiler makes is
/// refused as undecided, by that one report at the struct's name. The odd
/// count stands between the first two values here, where no count is taken.
#[test]
fn a_list_past_the_limit_is_refused_as_undecided() {
    let each_of = |text: &str, count: usize| -> String {
        let one = |at: usize| text.replace('#', &at.to_string());
        (1..=count).map(one).collect()
    };
    let list = |pairs: usize| {
        let odd = pairs + 1;
        let (between, parameters) = (each_of("B#, ", odd), each_of("const n#: i64, A#, ", pairs));
        let types = each_of("A#, ", pairs);
        let bounded = each_of("...X#{0:1}, ...Y#{0:1}, ", pairs);
        let twice = each_of("...Y#, ...Y#, ", pairs);
        let beside = each_of("1, ...X#, ...Y#, ", pairs);
        format!(
            "struct R<...Ts, const first: i64, {between}{parameters}const last: i64> \
             {{ x: tuple<{between}{types}i64> }}\n\
             const fn f<{bounded}...Z{{0:1}}>(t: R<1, {twice}...Z, {beside}1, ...Z>) -> i64 => 1\n"
        )
    };
    // 14 pairs need little more than the limit, and 12 about a quarter of it.
    for pairs in [14, 20] {
        assert_eq!(
            faults(&list(pairs)),
            ["local:type/generic.length_limit R"],
            "{pairs}"
        );
    }
    assert_eq!(faults(&list(12)), ["type/generic.argument_kind Y1"]);
}

/// GEN-10, GEN-14, ERR-9: a count that the kinds were judged by is not
/// searched for again. One search here spends 4,083 of the 10,000 failed
/// tries, so a third would add the limit's report to the first.
#[test]
fn a_count_that_is_known_is_not_searched_for_again() {
    let coefficients: Vec<usize> = (1..=11).collect();
    assert_eq!(
        sums(&coefficients, 10_065, ""),
        ["type/generic.argument_kind P1"]
    );
}

/// GEN-10, GEN-14, ERR-9: `R` given each of the packs `P1` on, of at most one
/// type, as often as `coefficients` says, then three packs of any length a
/// hundred times and more, and `last` at the end. Its own pack takes `held`.
fn sums(coefficients: &[usize], held: usize, last: &str) -> Vec<String> {
    let bounded: String = (1..=coefficients.len())
        .map(|at| format!("...P{at}{{0:1}}, "))
        .collect();
    let mut spread: Vec<String> = Vec::new();
    for (at, &times) in coefficients.iter().enumerate() {
        spread.extend(vec![format!("...P{}", at + 1); times]);
    }
    for (pack, times) in [("...X", 100), ("...Y", 200), ("...Z", 300)] {
        spread.extend(vec![pack.to_string(); times]);
    }
    let spread = spread.join(", ");
    faults(&format!(
        "struct R<...Ts{{{held}}}, const n: i64> {{ x: i64 }}\n\
         const fn probe<{bounded}...X, ...Y, ...Z>(t: R<{spread}{last}>) -> i64 => 1\n"
    ))
}

/// GEN-10, GEN-14, ERR-9: a list whose count is not told within the limit has
/// that one report, though an argument has the wrong kind for every length.
#[test]
fn the_limit_is_the_one_report_beside_a_known_wrong_kind() {
    let coefficients: Vec<usize> = (1..=13).collect();
    assert_eq!(
        sums(&coefficients, 10_091, ", i64"),
        ["local:type/generic.length_limit R"]
    );
}

/// GEN-10d, condition 4: a count that the first search shows to be none, after
/// 8,190 failed tries here, is not searched for again.
#[test]
fn a_count_that_is_known_to_be_none_is_reported_at_once() {
    let coefficients: Vec<usize> = (1..=11).chain([13]).collect();
    assert_eq!(
        sums(&coefficients, 10_079, ""),
        ["type/generic.argument_count R"]
    );
}

/// GEN-2b (item 4), GEN-5, TYPE-14, EXPR-9: a tuple with a part that has no
/// type decides no pack of a candidate, which then does not admit the call. A
/// later tuple that is whole decides it, and gives the part its type.
#[test]
fn a_partly_known_tuple_decides_no_pack_of_a_candidate() {
    let candidate = "impl const fn f<...Ps>(a: tuple<...Ps>) -> i64 => 1\n";
    for operator in [
        "operator f<...Ps>(a: tuple<...Ps>) -> i64\n",
        "operator f<T>(a: T) -> i64\n",
    ] {
        for given in ["(1, null)", "(1, [])", "(1, .bad)"] {
            rejects_with(
                &format!("{operator}{candidate}const fn probe() -> i64 => f({given})\n"),
                "operator/operator.no_candidate",
            );
        }
        accepts(&format!(
            "{operator}{candidate}const fn probe() -> i64 => f((1, \"a\"))\n"
        ));
    }
    accepts(
        "operator g<A, B>(a: A, b: B) -> i64\n\
         impl const fn g<...Ps>(a: tuple<...Ps>, b: tuple<...Ps>) -> i64 => 1\n\
         const fn probe() -> i64 => g((1, []), (2, [\"a\"]))\n",
    );
}

/// The code and the line of each finding of `source`.
fn codes_by_line(source: &str) -> Vec<String> {
    let line = |place: &str| place.split(':').nth(1).unwrap_or_default().to_string();
    let checked = common::module(source);
    checked
        .findings
        .iter()
        .map(|finding| format!("{} {}", line(&finding.at), finding.code))
        .collect()
}

/// GEN-3, GEN-10, TYPE-5: a struct's `requires` is judged with the types its
/// pack takes, inferred from a field or written, with a parameter after the
/// pack too.
#[test]
fn a_structs_requires_reads_the_types_of_its_pack() {
    let declared = concat!(
        "struct S<...Ps> requires each T in types(Ps) { T == str } { a: tuple<...Ps> }\n",
        "struct N<...Ps, const n: i64> requires n == 1 && each T in types(Ps) { T == str } { v: i64 }\n",
    );
    let fails: &[&str] = &["4 constraint/requires.unmet"];
    let holds: &[&str] = &[];
    for (body, expected) in [
        ("S(a: (1, 1))", fails),
        ("S<i64, i64>(a: (1, 1))", fails),
        ("S(a: (\"a\", 1))", fails),
        ("N<i64, 1>(v: 1)", fails),
        ("N<str, 2>(v: 1)", fails),
        ("S(a: (\"a\", \"b\"))", holds),
        ("S<str, str>(a: (\"a\", \"b\"))", holds),
        ("N<str, str, 1>(v: 1)", holds),
        ("N<1>(v: 1)", holds),
    ] {
        let source =
            format!("{declared}const fn e() -> bool {{ let s = {body}\n    return true\n}}\n");
        assert_eq!(codes_by_line(&source), expected, "{body}");
    }
}

/// GEN-3, GEN-10d: identical flat arguments can put a different type
/// between the packs. An empty last pack still has its own slot.
#[test]
fn a_struct_requirement_reads_the_slot_between_inferred_packs() {
    let declared = "struct S<...As, T, ...Ps> requires T in {str} {
        left: tuple<...As>
        middle: T
        right: tuple<...Ps>
    }\n";
    let check = |fields: &str| {
        codes_by_line(&format!(
            "{declared}const fn f() -> bool {{ let s = S({fields})\n return true\n}}\n"
        ))
    };
    assert_eq!(check(r#"left: (1,), middle: "s", right: (true, 2)"#), NONE);
    assert_eq!(
        check(r#"left: (1, "s"), middle: true, right: (2,)"#),
        ["7 constraint/requires.unmet"]
    );
    assert_eq!(
        check(r#"left: (1, "s"), middle: true, right: ()"#),
        ["7 constraint/requires.unmet"]
    );
}

/// GEN-7c.6, GEN-10d: the named operation for the middle type is
/// selected at the outer call. Neither adjacent pack supplies that type.
#[test]
fn an_instance_checks_the_requirement_between_inferred_packs() {
    let declared = r#"operator shown<T>(x: T) -> str
impl const fn shown<T>(x: T) -> str requires T == str => "s"
struct S<...As, B, ...Ps> requires shown(B) -> str {
    left: tuple<...As>
    middle: B
    right: tuple<...Ps>
}
const fn wrap<U>(x: U) -> bool {
    let s = S(left: (1,), middle: x, right: ("a", true))
    return true
}
"#;
    let check = |value: &str| {
        codes_by_line(&format!(
            "{declared}const fn f() -> bool => wrap({value})\n"
        ))
    };
    assert_eq!(check(r#""yes""#), NONE);
    assert_eq!(check("1"), ["13 constraint/requires.unmet"]);
}

/// GEN-7, GEN-10d: a provisional result cannot postpone a failure
/// decided entirely by the second pack.
#[test]
fn a_provisional_field_keeps_an_independent_pack_rejection() {
    let source = r#"operator items_of<T, C>(value: T) -> C
impl const fn items_of<T>(value: T) -> list<i64, 2> => [1, 2]
impl const fn items_of(value: i64) -> list<i64, 3> => [1, 2, 3]
struct S<...As, B, ...Ps> requires each P in types(Ps) { P == i64 } {
    left: tuple<...As>
    middle: B
    right: tuple<...Ps>
}
export const fn wrong<T>(value: T) -> i64 {
    let values = items_of(value)
    return S(left: (true,), middle: values, right: ("x", 1)).middle[0]
}
"#;
    assert_eq!(codes_by_line(source), ["12 constraint/requires.unmet"]);
}

/// GEN-3, GEN-7, GEN-10d: a struct applied to a pack of the body is judged in
/// each instance, with every type the instance gives the pack.
#[test]
fn a_structs_requires_over_a_pack_passed_on_is_judged_in_each_instance() {
    let declared = concat!(
        "struct S<...Ps> requires each T in types(Ps) { T == str } { a: tuple<...Ps> }\n",
        "const fn wrap<...Us>(x: tuple<...Us>) -> i64 {\n",
        "    let s = S<...Us>(a: x)\n",
        "    return 1\n",
        "}\n",
    );
    assert_eq!(
        codes_by_line(&format!(
            "{declared}const fn good() -> i64 => wrap((\"a\", \"b\"))\n"
        )),
        NONE
    );
    assert_eq!(
        codes_by_line(&format!(
            "{declared}const fn bad() -> i64 => wrap((\"a\", 1))\n"
        )),
        ["7 constraint/requires.unmet"]
    );
}

/// GEN-7c, condition 5: a body proves what a struct asks of its pack where
/// the application gives it the body's own parameter as one type.
#[test]
fn a_body_proves_the_requires_over_a_pack_of_known_width() {
    let declared =
        "struct S<...Ps> requires each T in types(Ps) { T == str } { a: tuple<...Ps> }\n";
    assert_eq!(
        codes_by_line(&format!("{declared}const fn f<T>(x: S<T>) -> i64 => 1\n")),
        ["3 constraint/requires.unmet"]
    );
    assert_eq!(
        codes_by_line(&format!(
            "{declared}const fn f<T>(x: S<T>) -> i64 requires T == str => 1\n"
        )),
        NONE
    );
}

/// GEN-7c, condition 5, GEN-10d: a pack spread beside a parameter of the body
/// leaves to the instances only what reads the struct's own pack.
#[test]
fn a_body_proves_what_a_spread_cannot_affect() {
    for pack in ["", " && each P in types(Ps) { P == i64 }"] {
        let declared = format!("struct S<A, ...Ps> requires A == str{pack} {{ a: A }}\n");
        let body = |requires: &str| {
            format!("{declared}const fn f<T, ...Us>(x: S<T, ...Us>) -> i64{requires} => 1\n")
        };
        assert_eq!(
            codes_by_line(&body("")),
            ["3 constraint/requires.unmet"],
            "{pack}"
        );
        assert_eq!(codes_by_line(&body(" requires T == str")), NONE, "{pack}");
    }
}

/// GEN-7c, condition 5, GEN-10d: a spread of an exact width leaves the
/// parameters behind it where they are.
#[test]
fn a_body_proves_what_stands_behind_a_spread_of_exact_width() {
    let declared = "struct S<A, B, ...Ps> requires B == str { v: tuple<A, B> }\n";
    let body = |requires: &str| {
        format!("{declared}const fn f<T, ...Us{{1}}>(x: S<...Us, T>) -> i64{requires} => 1\n")
    };
    assert_eq!(codes_by_line(&body("")), ["3 constraint/requires.unmet"]);
    assert_eq!(codes_by_line(&body(" requires T == str")), NONE);
}

/// GEN-7c, condition 5, GEN-10d: a spread of an exact width that ends where the
/// struct's own pack begins, or begins where it ends, leaves the pack known.
#[test]
fn a_body_proves_the_pack_beside_a_spread_of_exact_width() {
    for (parameters, given) in [
        ("A, B, ...Ps", "...Us, T"),
        ("...Ps, A, B", "T, ...Us"),
        ("A, ...Ps, B", "...Vs, T, ...Vs"),
    ] {
        let declared = format!(
            "struct S<{parameters}> requires each P in types(Ps) {{ P == str }} {{ v: tuple<A, B> }}\n"
        );
        let body = |requires: &str| {
            let packs = "...Us{2}, ...Vs{1}";
            format!("{declared}const fn f<T, {packs}>(x: S<{given}>) -> i64{requires} => 1\n")
        };
        assert_eq!(
            codes_by_line(&body("")),
            ["3 constraint/requires.unmet"],
            "{given}"
        );
        assert_eq!(codes_by_line(&body(" requires T == str")), NONE, "{given}");
    }
}

/// GEN-3, GEN-10d: a pack spread over a fixed parameter and the struct's own
/// pack says what each takes only once its length is known.
#[test]
fn a_spread_that_fills_a_fixed_parameter_is_judged_in_the_instance() {
    let declared = concat!(
        "struct First<A, ...Ps> requires A != bool && any T in types(Ps) { T == str } { v: i64 }\n",
        "const fn g<...Us{2}>(xs: tuple<...Us>) -> i64 => First<...Us>(v: 1).v\n",
    );
    assert_eq!(
        codes_by_line(&format!(
            "{declared}const fn good() -> i64 => g((1, \"a\"))\n"
        )),
        NONE
    );
    for given in ["\"a\", 1", "true, \"a\""] {
        let source = format!("{declared}const fn bad() -> i64 => g(({given}))\n");
        assert_eq!(
            codes_by_line(&source),
            ["4 constraint/requires.unmet"],
            "{given}"
        );
    }
}

/// GEN-13: a wide pack that a field passes on unchanged does not grow, however
/// many instances pass it on, and one that a field spreads many times over is
/// stopped before it is made, by the size of its types and not their number.
#[test]
fn only_a_pack_that_grows_is_bounded() {
    let types = vec!["i64"; 70].join(", ");
    let spread = vec!["...Ts"; 300].join(", ");
    let source = |field: &str, given: &str| {
        format!(
            "struct Wide<...Ts> requires each T in types(Ts) {{ T != str }} {{\n    \
             next: Wide<{field}>?\n}}\n\
             const fn read(value: Wide<{given}>) -> i64 => 1\n"
        )
    };
    assert_eq!(codes_by_line(&source("...Ts", &types)), NONE);
    let large = format!("tuple<{}>", vec!["i64"; 200].join(", "));
    for given in ["i64", large.as_str()] {
        assert_eq!(
            codes_by_line(&source(&spread, given)),
            ["5 type/generic.instance_limit"]
        );
    }
    // Seventy instances of one width, each making the next: the one `bool`
    // among the fixed parameters is in another place in each. A recursive
    // field may turn its parameters, and may build nothing from them (TYPE-6).
    let turned = |by: usize| -> String {
        let names: Vec<String> = (0..70).map(|at| format!("A{}", (at + by) % 70)).collect();
        names.join(", ")
    };
    let (fixed, next) = (turned(0), turned(1));
    let given = vec!["i64"; 69].join(", ");
    let chain = format!(
        "struct Turn<{fixed}, ...Ts> requires each T in types(Ts) {{ T != str }} {{\n    \
         all: tuple<{fixed}>\n    \
         next: Turn<{next}, ...Ts>?\n}}\n\
         const fn read(value: Turn<bool, {given}, {types}>) -> i64 => 1\n"
    );
    assert_eq!(codes_by_line(&chain), NONE);
}

/// GEN-3, GEN-13: a struct whose fields add to its pack without end is
/// followed no further than its `requires` needs, and not at all where no
/// `requires` reads the pack.
#[test]
fn a_struct_that_adds_to_its_pack_without_end_is_bounded() {
    let grows = |requires: &str| {
        format!(
            "struct Grow<...Ts>{requires} {{\n    all: tuple<...Ts>\n    \
             next: Grow<...Ts, i64>?\n}}\n\
             const fn read(value: Grow<i64>) -> i64 => 1\n"
        )
    };
    assert_eq!(codes_by_line(&grows("")), NONE);
    assert_eq!(
        codes_by_line(&grows(" requires each T in types(Ts) { T == i64 }")),
        ["6 type/generic.instance_limit"]
    );
}

/// GEN-13, GEN-14: a parameter whose kind its own declaration does not
/// tell may be a type or a value among the arguments.
#[test]
fn a_name_of_no_known_kind_fits_either_place() {
    let declared = "struct Tagged<...Ts, const n: i64> { x: i64 }\n\
                    struct Front<const a: i64, T, ...Ts, const n: i64> { x: T }\n";
    each(
        declared,
        &[
            "const fn f<T, ...Us{0:1}>(x: T, t: Tagged<T, ...Us, 3>) -> i64 => 1\n",
            "const fn f<T, ...Us{0:1}>(x: T, t: Front<1, ...Us, T, 3>) -> i64 => 1\n",
        ],
        &[],
    );
}

/// GEN-10d, EXPR-5: an expansion of no types leaves the pack's others known,
/// and one that begins before the pack, or ends after it, does not.
#[test]
fn an_expansion_gives_the_pack_what_falls_in_it() {
    let declared = "struct M<...Ts, const v: tuple<...Ts>> { x: i64 }\n\
                    struct Front<A, ...Ts, const v: tuple<...Ts>> { x: A }\n\
                    struct Back<...Ts, A, const v: tuple<...Ts>> { x: A }\n";
    each(
        declared,
        &[
            "const fn f<...Us{0}>(t: M<...Us, i64, (1,)>) -> i64 => 1\n",
            "const fn f<...Us{2}>(t: Front<...Us, (1,)>) -> i64 => 1\n",
            "const fn f<...Us{1}>(t: Front<...Us, i64, (1,)>) -> i64 => 1\n",
            "const fn f<...Us{2}>(t: Back<...Us, (1,)>) -> i64 => 1\n",
            "const fn f<...Us{1}>(t: Back<i64, ...Us, (1,)>) -> i64 => 1\n",
        ],
        &[
            (
                "const fn f<...Us{0}>(t: M<...Us, i64, (1, 2)>) -> i64 => 1\n",
                "type/type.mismatch (1, 2)",
            ),
            (
                "const fn f<...Us{1}>(t: Front<...Us, i64, (1, 2)>) -> i64 => 1\n",
                "type/type.mismatch (1, 2)",
            ),
            (
                "const fn f<...Us{1}>(t: Back<i64, ...Us, (1, 2)>) -> i64 => 1\n",
                "type/type.mismatch (1, 2)",
            ),
        ],
    );
}

/// GEN-10c, GEN-14a: what reads a struct's arguments again, its field
/// defaults, its `requires` and a `type(...)` argument, gives those after the
/// pack to the last parameters.
#[test]
fn the_arguments_after_a_pack_are_the_last_wherever_they_are_read() {
    each(
        "struct Share<...Ts, const K: i64, const B: i64> { part: i64 = 100 // K }\n\
         abstract struct Parent<...Ts, const K: i64, const B: i64> { part: i64 = 100 // K }\n\
         struct Child<...Us>: Parent<...Us, 2, 0> { own: i64 = 1 }\n",
        &[
            "const fn f() -> i64 => Share<2, 0>().part\n",
            "const fn f() -> i64 => Share<str, bool, 2, 0>().part\n",
            "const fn f() -> i64 => Child<str>().part\n",
        ],
        &[(
            "const fn f() -> i64 => Share<str, 0, 2>().part\n",
            "type/constant.failure 100 // K",
        )],
    );
    each(
        "struct M<...Ts, const A: i64, const B: i64> requires A == 1 { x: i64 }\n",
        &[
            "const fn f() -> i64 => M<1, 2>(x: 1).x\n",
            "const fn f(m: M<str, 1, 2>) -> i64 => m.x\n",
            "const fn f(m: M<1, 2>) -> bool => m == m\n",
        ],
        &[
            (
                "const fn f() -> i64 => M<2, 1>(x: 1).x\n",
                "constraint/requires.unmet M<2, 1>",
            ),
            (
                "const fn f(m: M<str, 2, 1>) -> i64 => 1\n",
                "constraint/requires.unmet M<str, 2, 1>",
            ),
        ],
    );
    each(
        "struct M<...Ts, const n: i64, const k: Type> { x: i64 = 1 }\n",
        &[
            "const fn f(m: M<1, type(2)>) -> i64 => m.x\n",
            "const fn f() -> i64 => M<1, type(2)>().x\n",
            "const fn f() -> i64 => M<str, bool, 1, type(2)>().x\n",
            "struct Holds { m: M<str, 1, type(2)> }\n",
        ],
        &[(
            "const fn f(m: M<type(2), type(3)>) -> i64 => m.x\n",
            "type/type.mismatch type(2)",
        )],
    );
}

/// GEN-8b, GEN-13: a written constant whose type is another parameter's is
/// held to its own parameter past a named pack.
#[test]
fn a_dependent_constant_is_held_to_its_parameter_past_a_named_pack() {
    each(
        "const fn later<...Fields, const Key: T, T>(x: T, named: ...{Fields}) -> T => x\n",
        &["const fn f() -> i64 => later<3, i64>(4, k: 2)\n"],
        &[(
            "const fn f() -> i64 => later<\"bid\", i64>(4, k: 2)\n",
            "type/type.mismatch \"bid\"",
        )],
    );
}

/// GEN-10c: the bounds of a pack hold of the types written for it where no
/// value pack takes them: in an operator's call, and where a function is given.
#[test]
fn a_written_pack_is_held_to_its_bounds() {
    each(
        "operator e<...Ts{2}>() -> i64\n\
         impl const fn e() -> i64 => 1\n\
         const fn g<...Ts{2}>() -> i64 => 1\n\
         const fn call(made: const fn() -> i64) -> i64 => made()\n",
        &[
            "const fn f() -> i64 => e<str, i64>()\n",
            "const fn f() -> i64 => call(g<str, i64>)\n",
        ],
        &[
            (
                "const fn f() -> i64 => e<str>()\n",
                "type/pack.cardinality e",
            ),
            (
                "const fn f() -> i64 => call(g<str>)\n",
                "type/pack.cardinality g<str>",
            ),
        ],
    );
}

/// GEN-3, GEN-8b: an operator's `requires` is tested with what the call
/// writes, a pack or a type, that neither its result nor an input names.
#[test]
fn an_operators_requirement_reads_what_the_call_writes() {
    each(
        "operator e<...Ts>() -> i64 requires each T in types(Ts) { T == i64 }\n\
         impl const fn e() -> i64 => 1\n\
         operator g<T, U>(x: U) -> i64 requires T in {i64, bool} && U in {i64, str}\n\
         impl const fn g<T, U>(x: U) -> i64 => 1\n",
        &[
            "const fn f() -> i64 => e<i64, i64>()\n",
            "const fn f() -> i64 => g<i64, str>(\"a\")\n",
            "const fn f() -> i64 => g<bool>(1)\n",
        ],
        &[
            (
                "const fn f() -> i64 => e<i64, str>()\n",
                "operator/operator.no_candidate e",
            ),
            (
                "const fn f() -> i64 => g<str, str>(\"a\")\n",
                "operator/operator.no_candidate g",
            ),
        ],
    );
}

/// GEN-2d, GEN-3: what a call writes for the operator alone is given to the
/// operator's defaults, and says whether its `requires` reads one. The first
/// candidate of `g` loses, so its default rejects only a call that reads it.
#[test]
fn a_written_argument_reaches_the_operators_defaults() {
    each(
        "operator e<const N: i64, const K: i64 = 10 // N>() -> i64\n\
         impl const fn e() -> i64 => 1\n\
         operator g<T, const N: i64, U, const K: i64 = 10 // N>(x: U) -> i64 \
         requires T == i64 || K == 5\n\
         impl const fn g<T, U>(x: U) -> i64 => 1\n\
         impl const fn g<T, const K: i64 = 5>(x: i64) -> i64 => 2\n",
        &[
            "const fn f() -> i64 => e<1>()\n",
            "const fn f() -> i64 => g<i64, 0>(1)\n",
            "const fn f() -> i64 => g<str, 2>(1)\n",
        ],
        &[
            (
                "const fn f() -> i64 => e<0>()\n",
                "type/generic.argument_constant e",
            ),
            (
                "const fn f() -> i64 => g<str, 0>(1)\n",
                "type/generic.argument_constant g",
            ),
        ],
    );
}

/// GEN-8b, FN-17: an operator given as a function is settled and tested with
/// what the reference writes, as a call of it is.
#[test]
fn an_operator_given_with_written_arguments_is_tested_with_them() {
    each(
        "operator e<...Ts>() -> i64 requires each T in types(Ts) { T == i64 }\n\
         impl const fn e() -> i64 => 1\n\
         operator g<T>() -> i64 requires T == i64\n\
         impl const fn g<T>() -> i64 => 1\n\
         operator h<...Ts{2}>() -> i64\n\
         impl const fn h() -> i64 => 1\n\
         const fn call(made: const fn() -> i64) -> i64 => made()\n",
        &[
            "const fn f() -> i64 => call(e<i64>)\n",
            "const fn f() -> i64 => call(g<i64>)\n",
            "const fn f() -> i64 => call(h<str, str>)\n",
        ],
        &[
            (
                "const fn f() -> i64 => call(e<str>)\n",
                "operator/operator.no_candidate e<str>",
            ),
            (
                "const fn f() -> i64 => call(g<str>)\n",
                "operator/operator.no_candidate g<str>",
            ),
            (
                "const fn f() -> i64 => call(h<str>)\n",
                "type/pack.cardinality h<str>",
            ),
        ],
    );
}

/// GEN-8b: the help for an unresolved result counts the arguments a call can
/// write, and a named pack takes none.
#[test]
fn the_help_for_a_result_counts_no_named_pack() {
    let checked = common::module(
        "operator pick<...Fields, O>(named: ...{Fields}) -> O\n\
         impl const fn pick<...Fields, T>(named: ...{Fields}) -> result<T, error> =>\n\
             err(error(message: \"none\", code: \"sample.none\"))\n\
         const fn f() -> i64? => pick(k: 1)\n\
         errors { \"sample.none\" }\n",
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:25 type/generic.unresolved GEN-8"]
    );
    assert!(
        checked.report.contains("`pick<i64?>(...)`"),
        "{}",
        checked.report
    );
}
#[test]
fn an_equality_binds_a_pack() {
    // GEN-3c condition 1, GEN-31 (proposed): the match of an equality's
    // known side binds a pack that nothing has resolved.
    for (declaration, call) in [
        (
            "const fn f<...Ts>() -> list<tuple<...Ts>> requires tuple<...Ts> == tuple<i64, str> => []",
            "f()",
        ),
        (
            "const fn f<...Ts>() -> list<tuple<...Ts>> requires tuple<i64, str> == tuple<...Ts> => []",
            "f()",
        ),
        (
            "const fn f<...Ts>() -> list<tuple<...Ts>>
    requires tuple<...list<Ts>> == tuple<list<i64>, list<str>> => []",
            "f()",
        ),
        (
            "const fn f<...Ts>() -> list<tuple<...Ts>> requires Row<...Ts> == Row<i64, str> => []",
            "f()",
        ),
        (
            "const fn f<T, ...Ts>(x: T) -> list<tuple<...Ts>> requires T == tuple<...Ts> => []",
            "f((1, \"a\"))",
        ),
        (
            "operator f<T, R>(x: T) -> R
impl const fn f<T, ...Ts>(x: T) -> list<tuple<...Ts>> requires T == tuple<...Ts> => []",
            "f((1, \"a\"))",
        ),
        (
            "const fn f<...As, ...Ts>(xs: ...As) -> list<tuple<...Ts>>
    requires any X in types(As) { X == tuple<...Ts> } => []",
            "f(1, (1, \"a\"))",
        ),
        // A pack one conjunct binds is known to the next.
        (
            "const fn f<T, U, ...Ts>(x: T) -> list<U>
    requires U == tuple<...Ts> && T == list<tuple<...Ts>> => []",
            "f([(1, \"a\")])",
        ),
    ] {
        accepts(&format!(
            "{declaration}\ntest t {{\n    let r = {call}\n    let typed: list<tuple<i64, str>> = r\n}}"
        ));
    }
    // Two unresolved packs in one list bind neither (GEN-31, condition 3),
    // `!` and `||` bind nothing (GEN-3c, condition 2), and a pack takes
    // only a length its cardinality admits (GEN-10c).
    for declaration in [
        "const fn f<...As, ...Bs>() -> i64 requires tuple<...As, ...Bs> == tuple<i64, str> => 1",
        "const fn f<...Ts>() -> i64 requires !(tuple<...Ts> == tuple<i64, str>) => 1",
        "const fn f<...Ts>() -> i64
    requires tuple<...Ts> == tuple<i64, str> || tuple<...Ts> == tuple<str> => 1",
        "const fn f<...Ts{3}>() -> i64 requires tuple<...Ts> == tuple<i64, str> => 1",
    ] {
        let source = format!("{declaration}\nconst fn t() -> i64 => f()");
        assert_eq!(codes(&source), ["type/generic.unresolved"], "{source}");
    }
}

#[test]
fn a_tuple_bound_named_pack_reports_the_first_extra_key() {
    // GEN-32: the tuple fixes the width, so the third key is in excess.
    assert_eq!(
        only(concat!(
            "const fn defaulted<...Ks>(defaults: tuple<...Ks>, kwargs: ...{Ks}) -> bool => true\n",
            "const fn t() -> bool => defaulted((0, \"\"), size: 2, side: \"bid\", more: 1)",
        )),
        ("type/pack.cardinality".into(), "more".into())
    );
    // GEN-10 and GEN-32: the declared bound supplies the same limit.
    assert_eq!(
        only(concat!(
            "const fn bounded<...Ks>(kwargs: ...{Ks}{2}) -> bool => true\n",
            "const fn t() -> bool => bounded(size: 2, side: \"bid\", more: 1)",
        )),
        ("type/pack.cardinality".into(), "more".into())
    );
}

#[test]
fn a_constructor_and_a_function_report_their_own_pack_bound_codes() {
    // GEN-10: mismatched inferred width is diagnosed at the callee.
    for bound in ["{2}", "{1:2}"] {
        assert_eq!(
            only(&format!(
                "struct BoundedRow<...Ts{bound}> {{ c: tuple<...Ts> }}\n\
                 const fn made() -> i64 {{\n let r = BoundedRow(c: (1, 2, 3))\n return 1\n}}",
            )),
            ("type/generic.argument_count".into(), "BoundedRow".into())
        );
        assert_eq!(
            only(&format!(
                "const fn sized<...Ts{bound}>(c: tuple<...Ts>) -> i64 => 1\n\
                 const fn made() -> i64 => sized((1, 2, 3))",
            )),
            ("type/pack.cardinality".into(), "sized".into())
        );
    }
}

#[test]
fn a_tuple_shape_mismatch_takes_precedence_over_missing_type_arguments() {
    // GEN-2b and GEN-31: each mismatch prevents inference but is itself
    // enough to reject the argument.
    for (generics, pattern, input, argument) in [
        (
            "...Ts",
            "tuple<...list<Ts>>",
            "x: tuple<list<i64>, i64>",
            "x",
        ),
        ("A", "tuple<bool, A>", "", "(true, 2, 3)"),
        ("...Ts", "tuple<bool, ...Ts, bool>", "", "(true,)"),
    ] {
        assert_eq!(
            only(&format!(
                "const fn f<{generics}>(v: {pattern}) -> i64 => 1\n\
                 const fn t({input}) -> i64 => f({argument})",
            )),
            ("type/type.mismatch".into(), argument.into()),
            "{pattern}, {argument}"
        );
    }
}

/// GEN-10d, GEN-29: a call that writes the pack of its caller and spreads the
/// arguments has as many types as that pack holds, none included (#2283).
#[test]
fn a_written_expansion_counts_the_types_of_its_pack() {
    let function = "const fn f<...Ts>(items: ...Ts) -> i64 => 1
const fn g<A, ...Ts>(a: A, items: ...Ts) -> i64 => 1
";
    let operator = "operator f<...Ts>(items: ...Ts) -> i64
impl const fn f<...Ts>(items: ...Ts) -> i64 => 1
operator g<A, ...Ts>(a: A, items: ...Ts) -> i64
impl const fn g<A, ...Ts>(a: A, items: ...Ts) -> i64 => 1
";
    let graph = "fn f<...Ts>(items: ...Ts) -> i64 => 1
fn g<A, ...Ts>(a: A, items: ...Ts) -> i64 => 1
";
    for (declared, kind) in [
        (function, "const fn"),
        (operator, "const fn"),
        (graph, "fn"),
    ] {
        let relayed = |pack: &str, body: &str, call: &str| {
            format!(
                "{declared}{kind} relay<{pack}>(xs: ...Us) -> i64 => {body}
{kind} t() -> i64 => relay({call})
"
            )
        };
        for (body, call) in [
            ("f<...Us>(...xs)", ""),
            ("f<...Us>(...xs)", "1"),
            ("f<...Us>(...xs)", "1, \"a\""),
            ("f<bool, ...Us>(true, ...xs)", ""),
            ("f<bool, ...Us>(true, ...xs)", "1, \"a\""),
            ("f<...Us, ...Us>(...xs, ...xs)", "1, \"a\""),
            ("g<bool, ...Us>(true, ...xs)", "1, \"a\""),
            ("f<i64, str>(...xs)", "1, \"a\""),
        ] {
            accepts(&relayed("...Us", body, call));
        }
        accepts(&relayed("...Us{2}", "f<...Us>(...xs)", "1, \"a\""));
        rejects_with(
            &relayed("...Us", "f<...Us>(1, ...xs)", ""),
            "type/pack.cardinality",
        );
        // The pack of another parameter: the types are held to it.
        let beside = |call: &str| {
            format!(
                "{declared}{kind} relay<...Us, ...Ws>(xs: ...Us, ys: ...{{Ws}}) -> i64 => f<...Ws>(...xs)
{kind} t() -> i64 => relay({call})
"
            )
        };
        accepts(&beside("1, a: 2"));
        rejects_with(&beside("1, a: \"x\""), "type/type.mismatch");
        // The arguments written out, from a tuple of the pack.
        accepts(&format!(
            "{declared}{kind} relay<...Us{{2}}>(xs: tuple<...Us>) -> i64 => f<bool, ...Us>(true, xs[0], xs[1])
{kind} t() -> i64 => relay((1, \"a\"))
"
        ));
    }
    // A graph also lifts a value function over the pack it passes on.
    accepts(&format!(
        "{function}fn relay<...Us>(xs: ...Us) -> i64 => f<...Us>(...xs)
fn t(a: i64, b: str) -> i64 => relay(a, b)
"
    ));
}

/// GEN-8, GEN-10, FN-19: an operator call holds each entry of a spread to the
/// type it writes for it, as a function call does (#2397).
#[test]
fn an_operator_holds_a_spread_to_the_types_the_call_writes() {
    let relayed = |parameter: &str, body: &str, call: &str| {
        format!(
            "operator o<...Ts>(v: {parameter}) -> i64
impl const fn o<...Ts>(v: {parameter}) -> i64 => 1
const fn relay<...Us>(xs: ...Us) -> i64 => {body}
const fn t() -> i64 => relay({call})
"
        )
    };
    for (parameter, body, fits, differs) in [
        ("...Ts", "o<str>(...xs)", "\"a\"", "1"),
        ("...Ts", "o<bool, str>(true, ...xs)", "\"a\"", "1"),
        ("...Ts", "o<str, i64>(...xs)", "\"a\", 1", "1, \"a\""),
        ("tuple<...Ts>", "o<str>(...xs)", "(\"a\",)", "(1,)"),
    ] {
        accepts(&relayed(parameter, body, fits));
        rejects_with(&relayed(parameter, body, differs), "type/type.mismatch");
    }
}

/// GEN-8, GEN-10: a type the call writes beside the pack, and the pack, stand
/// together in the one input that takes both, given by a spread or written out.
#[test]
fn an_operator_input_takes_a_written_type_beside_the_written_pack() {
    let declared = "operator o<A, ...Ts>(v: tuple<A, ...Ts>) -> i64
impl const fn o<A, ...Ts>(v: tuple<A, ...Ts>) -> i64 => 1
const fn relay<...Us>(xs: ...Us) -> i64 => o<bool, str>(...xs)
";
    for call in ["relay", "o<bool, str>"] {
        let given = |tuple: &str| format!("{declared}const fn t() -> i64 => {call}({tuple})\n");
        accepts(&given("(true, \"a\")"));
        for differs in ["(true, 1)", "(1, \"a\")", "(true, \"a\", 1)"] {
            rejects_with(&given(differs), "type/type.mismatch");
        }
    }
}

/// GEN-10d, GEN-14: a parameter that the signature uses as a type, before the
/// application or after it, is no value of the struct (#2478).
#[test]
fn a_type_parameter_before_an_expansion_is_no_value() {
    let declared = "struct Tagged<...Ts, const n: i64> { x: i64 }\n";
    each(
        declared,
        &[
            "const fn f<T, ...Us{0:1}>(x: T, t: Tagged<T, ...Us, 3>) -> i64 => 1\n",
            "const fn f<T, ...Us{0:1}>(t: Tagged<T, ...Us, 3>, x: T) -> i64 => 1\n",
        ],
        &[
            (
                "const fn f<T, ...Us{0:1}>(x: T, t: Tagged<T, ...Us>) -> i64 => 1\n",
                "type/generic.argument_kind Us",
            ),
            (
                "const fn f<T, ...Us{0:1}>(t: Tagged<T, ...Us>, x: T) -> i64 => 1\n",
                "type/generic.argument_kind Us",
            ),
        ],
    );
    // In the body the kind is settled already.
    rejects_with(
        &format!(
            "{declared}const fn f<T, ...Us{{0:1}}>(x: T) -> i64 {{
    let t: Tagged<T, ...Us>? = null
    return 1
}}
"
        ),
        "type/generic.argument_kind",
    );
}

/// GEN-8b, FN-17: an operator given with the types of its pack takes them in
/// an input that spreads the pack, a tuple or a struct (#2478).
#[test]
fn an_operator_reference_spreads_its_written_pack_in_an_input() {
    let given = |requires: &str, reference: &str| {
        format!(
            "operator k<...Ts>(xs: tuple<...Ts>) -> bool{requires}
impl const fn k<...Ts>(xs: tuple<...Ts>) -> bool => true
const fn call(f: const fn(tuple<i64, i64>) -> bool) -> bool => f((1, 2))
const fn good() -> bool => call({reference})
"
        )
    };
    accepts(&given("", "k<i64, i64>"));
    rejects_with(&given("", "k<i64, str>"), "type/type.mismatch");
    accepts(&given(
        " requires each T in types(Ts) { T == i64 }",
        "k<i64, i64>",
    ));
    accepts(
        "operator w<...Ts>(row: Row<...Ts>) -> bool
impl const fn w<...Ts>(row: Row<...Ts>) -> bool => true
const fn call(f: const fn(Row<i64, str>) -> bool, row: Row<i64, str>) -> bool => f(row)
const fn good(row: Row<i64, str>) -> bool => call(w<i64, str>, row)
",
    );
}
