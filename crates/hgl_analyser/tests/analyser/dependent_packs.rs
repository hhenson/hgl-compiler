//! The declaration and name-resolution boundary of FN-8 and GEN-17.

use crate::common;

use common::{as_annotated, check, example_modules, expected_rejections, module};
use hgl_analyser::{Argument, Binding, ConstantValue, Detail, LocalKind, Type};

#[test]
fn a_function_type_rejects_a_positional_pack_where_written() {
    // FN-17 and GEN-17: a positional pack remains parseable, but must
    // not be read as a fixed input or give a callback a fixed arity.
    for arguments in ["\"a\"", "\"a\", \"b\""] {
        let checked = module(&format!(
            "const fn one(a: str) -> str => a\n\
             const fn all(parts: ...str) -> str => \"\"\n\
             const fn through(f: const fn(...str) -> str) -> str => f({arguments})\n\
             test dropped {{ assert through(one) == \"a\" }}"
        ));
        assert_eq!(checked.findings.len(), 1, "{}", checked.report);
        let error = &checked.findings[0];
        assert_eq!(error.at, "m.hgl:4:30");
        assert_eq!(error.code, "type/pack.function_type");
        assert_eq!(error.rule, "FN-17");
    }

    let checked = module("operator read(f: fn(i64, ...list<str>{1:*}) -> str) -> str");
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].at, "m.hgl:2:26");
    assert_eq!(checked.findings[0].code, "type/pack.function_type");
}

#[test]
fn fixed_function_type_inputs_and_positional_callable_packs_can_coexist() {
    // FN-17 and FN-8: a fixed, named callback input and a separately
    // declared variadic function retain their normal call shapes.
    let checked = module(
        r#"const fn one(a: str) -> str => a
const fn all(parts: ...str) -> str => parts[0]
const fn through(f: const fn(a: str) -> str) -> str => f(a: "a")
test preserved {
    assert through(one) == "a"
    assert all("a", "b") == "a"
}"#,
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

#[test]
fn a_named_pack_of_function_parameters_and_call_exclusions_are_bound() {
    // GEN-17 and FN-8: fixed inputs come first; the reflected pack and
    // the independent argument pack bind to different generic parameters.
    // An exclusion may supply a single name or a set.
    let checked = module(
        r#"operator pass<R, ...Ps, ...As, const key: str = "key", const given: set<str> = {,}>(
    f: fn(fixed: i64, ...{Ps}{1:*}) -> R,
    args: ...{As for f without key, given},
) -> R"#,
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    let module = checked.program.module("m").unwrap();
    let Detail::Callable(signature) = &module.details[0] else {
        panic!("expected a callable");
    };
    let Type::Function(template) = &signature.parameters[0].ty else {
        panic!("expected a function type");
    };
    assert_eq!(template.parameters.len(), 1);
    assert_eq!(template.parameters[0].name(), Some("fixed"));
    let reflected = template.named_pack.as_ref().expect("a reflected pack");
    assert_eq!(reflected.at, signature.generics[1].at);
    assert_eq!(reflected.bounds, (1, None));
    let call_pack = &signature.parameters[1];
    let dependent = &module.dependent_packs[&call_pack.at];
    assert_eq!(dependent.function, signature.parameters[0].at);
    assert_eq!(
        dependent.without,
        [signature.generics[3].at, signature.generics[4].at]
    );
    assert!(matches!(call_pack.ty, Type::Parameter { at, .. } if at == signature.generics[2].at));
}

#[test]
fn a_pack_member_type_keeps_string_and_position_keys() {
    // GEN-17: names are str and positions are i64. The grammar uses a
    // name for either key. A generic argument with this shape is a type
    // when its base resolves to a type pack.
    let checked = module(
        r#"const name_key: str = "price"
const position_key: i64 = 0
struct Holder<T> { value: T }
operator by_key<...Ps>(f: fn(...{Ps})) -> Holder<Ps[name_key]>
operator by_position<...Ps>(f: fn(...{Ps})) -> list<Ps[position_key]>"#,
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    let module = checked.program.module("m").unwrap();
    let Detail::Callable(by_key) = &module.details[3] else {
        panic!("expected a callable");
    };
    let Some(Type::Named { arguments, .. }) = &by_key.result else {
        panic!("expected an applied struct");
    };
    assert!(matches!(
        arguments.as_slice(),
        [Argument::Type(Type::PackMember { pack, key, .. })]
            if *pack == by_key.generics[0].at && matches!(&key.value, ConstantValue::Str(name) if name == "price")
    ));
    let Detail::Callable(by_position) = &module.details[4] else {
        panic!("expected a callable");
    };
    let Some(Type::List { element, .. }) = &by_position.result else {
        panic!("expected a list");
    };
    assert!(matches!(
        element.as_ref(),
        Type::PackMember { pack, key, .. }
            if *pack == by_position.generics[0].at && matches!(key.value, ConstantValue::Int(0))
    ));
}

/// FN-19, GEN-17 and ERR-9: the written result already rejects this
/// making call. Its entry read adds no second report, and the report
/// uses the key supplied by the call.
#[test]
fn a_missing_pack_key_in_a_result_and_body_is_reported_once() {
    let checked = module(concat!(
        "const fn fetch<const key: str, ...As>(args: ...{As}) -> As[key] => args[key]\n",
        "test missing { assert fetch<\"z\">(given: 1) == 1 }\n",
    ));
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "type/pack.name");
    assert_eq!(
        checked.findings[0].message,
        "pack `As` has no member under `\"z\"`"
    );
}

/// FN-19 and GEN-17: a hook's keyed entry reports the concrete position
/// when the making call specializes its generic key.
#[test]
fn a_missing_positional_pack_key_reports_its_value() {
    let checked = module(concat!(
        "fn read<const k: i64>(items: ...i64) -> i64 { when { return items[k] } }\n",
        "fn graph(a: i64, b: i64) -> i64 => read<5>(a, b)\n",
    ));
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "type/pack.name");
    assert_eq!(
        checked.findings[0].message,
        "pack `items` has no member under `5`"
    );
}

/// GEN-17: a module constant keeps its written name in the diagnostic
/// even when the compiler knows the value that failed the lookup.
#[test]
fn a_missing_module_pack_key_reports_its_name() {
    let checked = module(concat!(
        "const absent: str = \"z\"\n",
        "const fn fetch<...As>(args: ...{As}) -> As[absent] => args[absent]\n",
        "test missing { assert fetch(given: 1) == 1 }\n",
    ));
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "type/pack.name");
    assert_eq!(
        checked.findings[0].message,
        "pack `As` has no member under `absent`"
    );
}

#[test]
fn key_membership_reads_the_bound_key_as_a_value() {
    // GEN-17: key membership refers to the compile-time key that each binds.
    let checked = module(
        "operator present<...Ps, ...As>(f: fn(...{Ps}), args: ...{As for f})
    requires each key in arg_keys(Ps) { key in arg_keys(As) }",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    let module = checked.program.module("m").unwrap();
    assert!(module.uses.iter().any(|used| used.name == "key"
        && matches!(
            used.binding,
            Binding::Local {
                kind: LocalKind::PackKey,
                ..
            }
        )));
}

#[test]
fn each_binds_a_key_and_member_operands_keep_their_pack_bindings() {
    // GEN-17: `arg_keys` is a reflection form, and `each` binds the
    // compile-time key shared by the two member operands.
    let checked = module(
        "operator pass<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> R
    requires each key in arg_keys(As) { As[key] == Ps[key] }",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    let module = checked.program.module("m").unwrap();
    assert!(
        !module
            .prelude_names
            .iter()
            .any(|name| name.name == "arg_keys")
    );
    let keys: Vec<_> = module
        .uses
        .iter()
        .filter(|used| used.name == "key")
        .collect();
    let [first, second] = keys.as_slice() else {
        panic!("expected two uses of the same key");
    };
    assert_eq!(first.binding, second.binding);
    assert!(matches!(
        first.binding,
        Binding::Local {
            kind: LocalKind::PackKey,
            ..
        }
    ));
    let written: Vec<_> = module
        .written
        .iter()
        .filter_map(|written| match &written.ty {
            Type::PackMember { name, key, .. } => Some((name.as_str(), &key.value)),
            _ => None,
        })
        .collect();
    assert!(matches!(
        written.as_slice(),
        [("As", ConstantValue::Parameter { at: left, .. }), ("Ps", ConstantValue::Parameter { at: right, .. })]
            if left == right
    ));
}

#[test]
fn duplicate_packs_are_reported_at_the_second_pack_of_each_kind() {
    // FN-8: both kinds are allowed together, but a second of either kind
    // would leave the argument matcher unable to place arguments.
    let checked = module(
        "operator positional(first: ...i64, second: ...i64)
operator named<...As, ...Bs>(first: ...{As}, second: ...{Bs})
operator both<...As>(first: ...i64, second: ...{As})",
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:36 type/pack.duplicate FN-8",
            "m.hgl:3:46 type/pack.duplicate FN-8",
        ],
        "{}",
        checked.report
    );
}

#[test]
fn dependent_pack_names_have_the_kinds_their_places_require() {
    // FN-8: `for` needs a parameter taking a function. `without` needs
    // a generic value parameter of type str or set<str>.
    let checked = module(
        "operator bad_target<...As>(f: i64, args: ...{As for f})
operator bad_key<...Ps, ...As, const key: i64 = 0>(f: fn(...{Ps}), args: ...{As for f without key})",
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:53 type/type.mismatch FN-8",
            "m.hgl:3:95 type/type.mismatch FN-8",
        ],
        "{}",
        checked.report
    );
}

/// FN-8d with FN-8b: an argument a pack declared for a function cannot
/// match is reported at the call, once. The instance's body, which reads
/// the pack, reports nothing that follows from it (#1628). A call whose
/// arguments match still has its body checked.
#[test]
fn a_rejected_argument_of_a_pack_without_reports_only_at_the_call() {
    let checked = module(concat!(
        "const fn blast(face: str, depth: i64, charge: i64 = 2, wet: bool = false) -> i64 => depth * charge\n",
        "const fn depth_of<R, ...Ps, ...As, const hold: set<str>>(\n",
        "    f: const fn(...{Ps}) -> R, args: ...{As for f without hold},\n",
        ") -> i64 => args[\"depth\"]\n",
        "fn sum<R, ...Ps, ...As, const hold: str = \"face\">(\n",
        "    f: const fn(...{Ps}) -> R, args: ...{As for f without hold},\n",
        ") -> i64 => args[\"depth\"] + args[\"charge\"]\n",
        "const fn unexpected() -> i64 {\n",
        "    return depth_of{hold: {\"face\",}}(blast, 9, 1, true, 5)\n",
        "}\n",
        "fn unknown(x: i64) -> i64 {\n",
        "    return sum(blast, x, nope: 1)\n",
        "}\n",
        "fn duplicate(x: i64) -> i64 {\n",
        "    return sum(blast, depth: x, depth: 1)\n",
        "}\n",
        // Matched: `\"x\"` is for `depth`, and the body reads a `str`.
        "fn matched() -> i64 {\n",
        "    return sum(blast, \"x\", 9)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:10:57 type/argument.unexpected FN-8",
            "m.hgl:13:26 name/argument.unknown FN-8",
            "m.hgl:16:33 name/argument.duplicate EXPR-2",
            "m.hgl:19:12 operator/operator.no_candidate OPS-1",
        ],
        "{}",
        checked.report
    );
}

/// FN-8d: the specification's own example has its one rejection, where it is
/// annotated, and no other finding. `fewer` is given its set of names in the
/// call's braces (GEN-8c, EXPR-9, #5688).
#[test]
fn the_example_of_without_has_only_its_stated_rejection() {
    let sample = example_modules()
        .into_iter()
        .find(|sample| {
            let text = sample.text.trim_start();
            text.starts_with("module examples.pack_without\n")
        })
        .expect("the specification has the module");
    assert!(sample.text.contains(r#"fewer{skip: {"key", "weight"}}"#));
    assert_eq!(expected_rejections(&sample.text).len(), 1);
    as_annotated("m.hgl", &sample.text);
}

/// A function that reads its setting in its body, and the call `{call}` of it.
fn called_with_a_setting(call: &str) -> common::Checked {
    module(&format!(
        r#"const fn trade(instrument: str, price: f64) -> bool => true
const NAMES: set<str> = {{"instrument",}}
const fn rest<R, ...Ps, const skip: set<str>>(f: const fn(...{{Ps}}) -> R) -> str {{
    var out = ""
    for name in arg_keys(Ps) {{
        if name in skip {{ }} else {{ out += name + " " }}
    }}
    return out
}}
const fn priced<const book: dict<str, i64>>(name: str) -> i64 => book[name]
const fn sized<const sizes: list<i64>>() -> i64 => len(sizes)
test names {{
    assert {call}
}}
"#
    ))
}

/// GEN-8c, EXPR-9: a set, a dictionary and a list of constants are each given
/// to a setting in the call's braces. A set of one member has its comma (#5688).
#[test]
fn a_setting_takes_a_collection_of_constants() {
    for call in [
        r#"rest{skip: {"instrument",}}(trade) == "price ""#,
        r#"rest{skip: {"instrument", "price"}}(trade) == """#,
        r#"rest{skip: {,}}(trade) == "instrument price ""#,
        r#"rest{skip: NAMES}(trade) == "price ""#,
        r#"priced{book: {"a": 1}}("a") == 1"#,
        r#"sized{sizes: [1, 2]}() == 2"#,
        r#"sized{sizes: [1]}() == 1"#,
    ] {
        let checked = called_with_a_setting(call);
        assert!(checked.judged().is_empty(), "{call}: {}", checked.report);
    }
}

/// EXPR-9, CTRL-10: "`{a}`" is a block, and no place makes it a set. The reports
/// say what a set of one member looks like (#5688).
#[test]
fn a_block_given_to_a_set_setting_is_told_how_to_be_a_set() {
    let checked = called_with_a_setting(r#"rest{skip: {"instrument"}}(trade) == "price ""#);
    let refused = (checked.judging())
        .find(|finding| finding.code == "type/generic.argument_constant")
        .unwrap_or_else(|| panic!("{}", checked.report));
    assert!(refused.message.contains("`{a,}`"), "{}", checked.report);
    let mismatch = (checked.judging())
        .find(|finding| finding.code == "type/type.mismatch")
        .unwrap_or_else(|| panic!("{}", checked.report));
    assert_eq!(
        mismatch.notes,
        [r#"write `{"instrument",}` for a set of one member"#],
        "{}",
        checked.report
    );
}

/// GEN-8, EXPR-9: a comma makes no constant of a block whose expression is none,
/// so no report speaks of one: a set that the function is given, and a name
/// that it is given. The same name makes a set where no constant is asked for.
#[test]
fn a_block_of_no_constant_is_not_told_to_be_a_set() {
    for (given, ty) in [("xs", "set<str>"), ("name", "str")] {
        let checked = module(&format!(
            "const fn sized<const names: set<str>>() -> i64 => len(names)\n\
             const fn through({given}: {ty}) -> i64 => sized{{names: {{{given}}}}}()\n"
        ));
        let refused = (checked.judging())
            .find(|finding| finding.code == "type/generic.argument_constant")
            .unwrap_or_else(|| panic!("{given}: {}", checked.report));
        assert!(!refused.message.contains("`{a,}`"), "{}", checked.report);
        let report = &checked.report;
        assert!(!report.contains("for a set of one member"), "{report}");
    }
    let checked = module(
        "const fn one(name: str) -> i64 {\n    let s: set<str> = {name}\n    return len(s)\n}\n",
    );
    let report = &checked.report;
    assert!(
        report.contains("write `{name,}` for a set of one member"),
        "{report}"
    );
}

/// GEN-8, EXPR-9: a block after the function's name has the reason that one in
/// the call's braces has, and only where a comma makes it a constant (#5904).
#[test]
fn a_block_in_angle_brackets_is_told_how_to_be_a_set() {
    for (given, told) in [
        (r#"{"a"}"#, true),
        ("{NAME}", true),
        ("{made()}", true),
        ("{1}", false),
        ("{name}", false),
    ] {
        let checked = module(&format!(
            "const NAME: str = \"a\"\n\
             const fn made() -> str => \"a\"\n\
             const fn sized<const names: set<str>>() -> i64 => len(names)\n\
             const fn through(name: str) -> i64 => sized<{given}>()\n"
        ));
        let report = &checked.report;
        assert!(checked.rejected, "{given}");
        assert_eq!(report.contains("`{a,}`"), told, "{given}: {report}");
    }
    let accepted = module(
        "const fn sized<const names: set<str>>() -> i64 => len(names)\n\
         const fn through() -> i64 => sized<{\"a\",}>()\n",
    );
    assert!(accepted.judged().is_empty(), "{}", accepted.report);
}

/// GEN-8c, EXPR-9: a comparison that has no value here makes no constant of a
/// set either, so the report of the block does not offer one (#5904).
#[test]
fn a_block_of_an_unsettled_comparison_is_not_told_to_be_a_set() {
    for call in [
        "sized{S: {LEFT == MAYBE}}()",
        "sized<{LEFT == MAYBE}>()",
        "sized{S: {LEFT == MAYBE,}}()",
    ] {
        let checked = module(&format!(
            r#"
const fn given(n: i64) -> i64 => if n <= 0 {{ 1 }} else {{ given(n - 1) }}
const NUMBER: i64 = given(1000)
const LEFT: any = NUMBER
const MAYBE: any? = NUMBER
const fn sized<const S: set<bool>>() -> i64 => len(S)
test boxes {{
    impl const fn eq_(lhs: any?, rhs: any?) -> bool => true
    assert {call} == 1
}}
"#
        ));
        let report = &checked.report;
        assert!(
            (checked.judging()).any(|found| found.code == "type/generic.argument_constant"),
            "{call}: {report}"
        );
        assert!(!report.contains("`{a,}`"), "{call}: {report}");
        assert!(
            !report.contains("for a set of one member"),
            "{call}: {report}"
        );
    }
}

/// GEN-5, GEN-8c, EXPR-9: a comparison of constants that its candidate settles is
/// a constant member, so both spellings of the block have the hint, and the set
/// with the comma is accepted (#5904). An arm that a test of a type selects
/// (CTRL-16) leaves the reports outside it as they are.
#[test]
fn a_block_of_a_settled_comparison_is_told_how_to_be_a_set() {
    let called = |call: &str| {
        module(&format!(
            "struct Lot {{ size: i64 }}\n\
             const FIRST: Lot = Lot(size: 1)\n\
             const SECOND: Lot = Lot(size: 2)\n\
             const fn chosen<T>(x: T) -> i64 {{\n    if T is i64 {{ return 0 }}\n    return 1\n}}\n\
             const fn sized<const S: set<bool>>() -> i64 => len(S)\n\
             const fn through() -> i64 => {call}\n"
        ))
    };
    for member in ["FIRST == SECOND", "Lot(size: 1) == Lot(size: 1)"] {
        for call in [
            format!("sized<{{{member}}}>()"),
            format!("sized{{S: {{{member}}}}}()"),
        ] {
            let checked = called(&call);
            let refused = (checked.judging())
                .find(|finding| finding.code == "type/generic.argument_constant")
                .unwrap_or_else(|| panic!("{call}: {}", checked.report));
            assert!(refused.message.contains("`{a,}`"), "{}", checked.report);
        }
        let accepted = called(&format!("sized<{{{member},}}>()"));
        assert!(accepted.judged().is_empty(), "{}", accepted.report);
    }
}

/// CTRL-16, EXPR-9: a refused block inside an arm that a test of a type selects
/// keeps its comma hint once that arm is read, both in an ordinary body and in
/// a generic instance, and an arm that is not selected reports nothing (#5904).
#[test]
fn a_block_inside_a_selected_type_test_arm_is_told_how_to_be_a_set() {
    let base = "abstract struct Shape { area: i64 }\n\
                struct Round : Shape { radius: i64 }\n\
                struct Lot { size: i64 }\n\
                const FIRST: Lot = Lot(size: 1)\n\
                const SECOND: Lot = Lot(size: 2)\n\
                const fn sized<const S: set<bool>>() -> i64 => len(S)\n";
    let ordinary = module(&format!(
        "{base}\
         const fn selected() -> i64 {{\n\
             if Round is Shape {{ return sized<{{FIRST == SECOND}}>() }} else {{ return 0 }}\n\
         }}\n\
         const fn skipped() -> i64 {{\n\
             if Round is Shape {{ return 0 }} else {{ return sized<{{FIRST == SECOND}}>() }}\n\
         }}\n"
    ));
    let refused: Vec<_> = ordinary.judging().collect();
    assert_eq!(refused.len(), 1, "{}", ordinary.report);
    assert_eq!(refused[0].code, "type/generic.argument_constant");
    assert!(refused[0].message.contains("`{a,}`"), "{}", ordinary.report);

    let generic = format!(
        "{base}\
         const fn chosen<T>(x: T) -> i64 {{\n\
             if T is i64 {{ return sized<{{FIRST == SECOND}}>() }} else {{ return 1 }}\n\
         }}\n"
    );
    let skipped = module(&format!(
        "{generic}const fn call() -> i64 => chosen(\"a\")\n"
    ));
    assert!(skipped.judged().is_empty(), "{}", skipped.report);

    let selected = module(&format!("{generic}const fn call() -> i64 => chosen(1)\n"));
    let refused: Vec<_> = selected.judging().collect();
    assert_eq!(refused.len(), 1, "{}", selected.report);
    assert_eq!(refused[0].code, "type/generic.argument_constant");
    assert!(refused[0].message.contains("`{a,}`"), "{}", selected.report);
}

/// EXPR-9: the note is for braces that could have been the set. An arm of an
/// `if` is no such place, and a value that is no member of the set has none.
#[test]
fn the_note_on_a_set_of_one_member_is_only_where_one_could_be_meant() {
    let noted = |value: &str| {
        let checked = module(&format!(
            "const fn a(on: bool) -> i64 {{\n    let s: set<str> = {value}\n    return len(s)\n}}\n"
        ));
        assert!(checked.rejected, "{value}");
        checked.report.contains("for a set of one member")
    };
    assert!(noted(r#"{"a"}"#));
    assert!(!noted("{1}"));
    assert!(!noted(r#"if on { "a" } else { "b" }"#));
}

/// FN-8d with EXPR-2: an exclusion given twice in the braces is reported
/// once; the pack's keys are then not known, so the instance's body adds
/// nothing (#1628).
#[test]
fn a_duplicated_exclusion_reports_only_at_the_call() {
    let checked = module(concat!(
        "const fn blast(face: str, depth: i64 = 1) -> i64 => depth\n",
        "const fn depth_of<R, ...Ps, ...As, const hold: str>(\n",
        "    f: const fn(...{Ps}) -> R, args: ...{As for f without hold},\n",
        ") -> i64 => args[\"depth\"]\n",
        "const fn twice() -> i64 {\n",
        "    return depth_of{hold: \"depth\", hold: \"face\"}(blast, 9)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:7:36 name/argument.duplicate EXPR-2"],
        "{}",
        checked.report
    );
}

/// FN-8d with GEN-8, EXPR-5: an exclusion of the wrong type is reported
/// once, as the mismatch it is; the pack's keys are then not known, so no
/// missing argument or body error follows (ERR-9, #1628).
#[test]
fn a_mistyped_exclusion_reports_only_the_mismatch() {
    let checked = module(concat!(
        "const fn blast(face: str, depth: i64 = 1) -> i64 => depth\n",
        "const fn depth_of<R, ...Ps, ...As, const hold: str>(\n",
        "    f: const fn(...{Ps}) -> R, args: ...{As for f without hold},\n",
        ") -> i64 => args[\"depth\"]\n",
        "const fn mistyped() -> i64 {\n",
        "    return depth_of{hold: 1}(blast, depth: 9)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:7:27 type/type.mismatch EXPR-5"],
        "{}",
        checked.report
    );
}

/// FN-8d with GEN-8, ERR-9: the same call through an operator callback
/// selects no implementation by the pack's arguments while its exclusion is
/// unknown, so only the mismatch is reported.
#[test]
fn a_mistyped_exclusion_selects_no_operator_implementation() {
    let checked = module(concat!(
        "operator blast(face: str, depth: i64) -> i64\n",
        "impl const fn blast(face: str, depth: i64) -> i64 => depth\n",
        "const fn depth_of<R, ...Ps, ...As, const hold: str>(\n",
        "    f: const fn(...{Ps}) -> R, args: ...{As for f without hold},\n",
        ") -> i64 => args[\"depth\"]\n",
        "const fn mistyped() -> i64 {\n",
        "    return depth_of{hold: 1}(blast, depth: 9)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:8:27 type/type.mismatch EXPR-5"],
        "{}",
        checked.report
    );
}

/// FN-8d, GEN-17, ERR-9: a callback whose reflected pack is bounded to exactly
/// two entries is accepted when its exclusion is valid and it reflects two.
#[test]
fn a_valid_exclusion_checks_the_bounded_reflected_pack() {
    let checked = module(concat!(
        "operator blast(face: str, depth: i64) -> i64\n",
        "impl const fn blast(face: str, depth: i64) -> i64 => depth\n",
        "const fn depth_of<R, ...Ps, ...As, const hold: str>(\n",
        "    f: const fn(...{Ps}{2:2}) -> R, args: ...{As for f without hold},\n",
        ") -> i64 => args[\"depth\"]\n",
        "const fn accepted() -> i64 {\n",
        "    return depth_of{hold: \"face\"}(blast, depth: 9)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        Vec::<String>::new(),
        "{}",
        checked.report
    );
}

/// FN-8d, GEN-17, ERR-9: while the exclusion is unknown the callback's
/// reflected pack is not known either, so its cardinality is not checked
/// and only the mismatch is reported.
#[test]
fn a_mistyped_exclusion_leaves_the_bounded_reflected_pack_unchecked() {
    let checked = module(concat!(
        "operator blast(face: str, depth: i64) -> i64\n",
        "impl const fn blast(face: str, depth: i64) -> i64 => depth\n",
        "const fn depth_of<R, ...Ps, ...As, const hold: str>(\n",
        "    f: const fn(...{Ps}{2:2}) -> R, args: ...{As for f without hold},\n",
        ") -> i64 => args[\"depth\"]\n",
        "const fn mistyped() -> i64 {\n",
        "    return depth_of{hold: 1}(blast, depth: 9)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:8:27 type/type.mismatch EXPR-5"],
        "{}",
        checked.report
    );
}

/// FN-8d, GEN-10: with a valid exclusion the reflected pack is known, so a
/// bound its two entries violate is reported.
#[test]
fn a_valid_exclusion_checks_the_reflected_pack_against_its_bound() {
    let checked = module(concat!(
        "operator blast(face: str, depth: i64) -> i64\n",
        "impl const fn blast(face: str, depth: i64) -> i64 => depth\n",
        "const fn depth_of<R, ...Ps, ...As, const hold: str>(\n",
        "    f: const fn(...{Ps}{3:3}) -> R, args: ...{As for f without hold},\n",
        ") -> i64 => args[\"depth\"]\n",
        "const fn too_few() -> i64 {\n",
        "    return depth_of{hold: \"face\"}(blast, depth: 9)\n",
        "}\n",
    ));
    assert!(
        checked
            .summary()
            .iter()
            .any(|line| line.contains("type/pack.cardinality GEN-10")),
        "{}",
        checked.report
    );
}

/// ERR-9, GEN-10: a callback argument that fails to read reports
/// `function.argument` alone; its unknown type is no empty reflected pack,
/// so the pack's bound is not checked against it (#1762).
#[test]
fn a_failed_callback_argument_leaves_the_reflected_pack_unchecked() {
    let checked = module(concat!(
        "const fn sample<R, ...Ps{2}>(given: tuple<...Ps>, f: const fn(...{Ps}) -> R) -> bool => true\n",
        "const fn probe() -> bool => sample((2.0, 3), true)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:3:46 type/function.argument FN-17"],
        "{}",
        checked.report
    );
}

/// GEN-10: a callback that reads and reflects no parameter gives an empty
/// reflected pack, which a bound of two entries rejects (#1762).
#[test]
fn an_empty_reflection_is_checked_against_the_pack_bound() {
    let checked = module(concat!(
        "const fn none() -> bool => true\n",
        "const fn sample<R, ...Ps{2}>(f: const fn(...{Ps}) -> R) -> bool => true\n",
        "const fn probe() -> bool => sample(none)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:40 type/pack.cardinality GEN-10"],
        "{}",
        checked.report
    );
}

/// FN-18, FN-8b: "every argument in the parentheses after that function is
/// the function's own", so no name of its parameters collides with one of
/// the declaration's, in a named call and in an operator's.
#[test]
fn a_name_after_the_function_is_the_functions_own() {
    let declared = concat!(
        "const fn leaf(n: i64, g: i64) -> i64 => n - g\n",
        "const fn lead<R, ...Ps, ...As>(\n",
        "    n: i64, g: const fn(...{Ps}) -> R, args: ...{As for g},\n",
        ") -> R => g(...args)\n",
        "operator led<R, ...Ps, ...As>(\n",
        "    n: i64, g: const fn(...{Ps}) -> R, args: ...{As for g},\n",
        ") -> R\n",
        "impl const fn led<R, ...Ps, ...As>(\n",
        "    n: i64, g: const fn(...{Ps}) -> R, args: ...{As for g},\n",
        ") -> R => g(...args)\n",
        "const fn passed<R, ...Ps, ...As>(h: const fn(...{Ps}) -> R, args: ...{As for h}) -> R =>\n",
        "    lead(1, h, ...args)\n",
    );
    let accepted = module(&format!(
        "{declared}{}",
        concat!(
            "test own {\n",
            "    assert lead(1, leaf, n: 5, g: 2) == 3\n",
            "    assert lead(1, leaf, 5, g: 2) == 3\n",
            "    assert led(1, leaf, n: 5, g: 2) == 3\n",
            "    assert lead(n: 1, g: leaf, n: 5, g: 2) == 3\n",
            "    assert passed(leaf, n: 5, g: 2) == 3\n",
            "}\n",
            "fn scale(price: f64, f: f64) -> f64 => price * f\n",
            "fn scaled(prices: dict<str, f64>, factors: dict<str, f64>) -> dict<str, f64> =>\n",
            "    map(scale, prices, f: factors)\n",
        )
    ));
    assert!(accepted.findings.is_empty(), "{}", accepted.report);
    // The function's own name is still given once, and a name it has no
    // parameter for is unknown to it.
    for (call, code) in [
        ("lead(1, leaf, n: 5, n: 6, g: 2)", "name/argument.duplicate"),
        ("led(1, leaf, n: 5, n: 6, g: 2)", "name/argument.duplicate"),
        ("lead(1, leaf, 5, 2, rate: 1)", "name/argument.unknown"),
    ] {
        let checked = module(&format!("{declared}const fn c() -> i64 => {call}\n"));
        assert!(
            checked.findings.iter().any(|found| found.code == code),
            "{call}: {}",
            checked.report
        );
    }
}

/// FN-18: so is a position. A parameter the declaration writes after the
/// function takes none: its default stands, and one with none is missing.
#[test]
fn a_position_after_the_function_is_the_functions_own() {
    let declared = concat!(
        "const fn leaf(n: i64, g: i64) -> i64 => n - g\n",
        "const fn kept<R, ...Ps, ...As>(\n",
        "    g: const fn(...{Ps}) -> R, k: i64 = 7, args: ...{As for g},\n",
        ") -> i64 => g(...args) * 10 + k\n",
        "operator keeps<R, ...Ps, ...As>(\n",
        "    g: const fn(...{Ps}) -> R, k: i64 = 7, args: ...{As for g},\n",
        ") -> i64\n",
        "impl const fn keeps<R, ...Ps, ...As>(\n",
        "    g: const fn(...{Ps}) -> R, k: i64 = 7, args: ...{As for g},\n",
        ") -> i64 => g(...args) * 10 + k\n",
        "const fn two<R, ...Ps, ...As>(\n",
        "    g: const fn(...{Ps}) -> R, k: i64, args: ...{As for g},\n",
        ") -> R => g(...args)\n",
        "const fn passed<...Ts>(xs: ...Ts) -> i64 => kept(leaf, ...xs)\n",
        "const fn passes<...Ts>(xs: ...Ts) -> i64 => keeps(leaf, ...xs)\n",
    );
    let accepted = module(&format!(
        "{declared}{}",
        concat!(
            "test own {\n",
            "    assert kept(leaf, 5, 2) == 37\n",
            "    assert kept(leaf, 5, g: 2) == 37\n",
            "    assert keeps(leaf, 5, 2) == 37\n",
            "    assert keeps(leaf, 5, g: 2) == 37\n",
            "    assert passed(5, 2) == 37\n",
            "    assert passes(5, 2) == 37\n",
            "}\n",
        )
    ));
    assert!(accepted.findings.is_empty(), "{}", accepted.report);
    for call in ["two(leaf, 5, 2)", "two(leaf, 5, g: 2)"] {
        let checked = module(&format!("{declared}const fn c() -> i64 => {call}\n"));
        let [found] = checked.findings.as_slice() else {
            panic!("{call}: {}", checked.report);
        };
        assert_eq!(found.code, "type/argument.missing", "{call}");
    }
}

/// FN-18, FN-19b: a call that gives a pack on after the function leaves a
/// parameter with nothing whatever the pack holds, so it is rejected where
/// it is written, once, with an instance (#2782) or without.
#[test]
fn a_forwarding_call_reports_what_no_entry_can_reach() {
    let declared = concat!(
        "const fn leaf(n: i64, g: i64) -> i64 => n - g\n",
        "const fn need<R, ...Ps, ...As>(\n",
        "    f: const fn(...{Ps}) -> R, t: i64, args: ...{As for f},\n",
        ") -> R => f(...args)\n",
        "const fn may<R, ...Ps, ...As>(\n",
        "    f: const fn(...{Ps}) -> R, t: i64?, args: ...{As for f},\n",
        ") -> R => f(...args)\n",
    );
    let relay = |role: &str, call: &str| {
        format!(
            "{declared}{role} relay<R, ...Ps, ...As>(\n    \
             f: const fn(...{{Ps}}) -> R, args: ...{{As for f}},\n\
             ) -> R =>\n    {call}\n"
        )
    };
    let used = "const fn used() -> i64 => relay(leaf, 5, 2)\n";
    for call in [
        "need(f, 1, ...args)",
        "need(f, t: 1, ...args)",
        "need(f, ...args)",
        "need(f: f, ...args)",
        "need(f, 1, ...{for k in arg_keys(As): args[k]})",
    ] {
        for (role, rest) in [("const fn", ""), ("const fn", used), ("fn", "")] {
            let checked = module(&format!("{}{rest}", relay(role, call)));
            let [found] = checked.findings.as_slice() else {
                panic!("{call}: {}", checked.report);
            };
            assert_eq!(found.at, "m.hgl:12:5", "{call}");
            assert_eq!(found.code, "type/argument.missing", "{call}");
            assert_eq!(found.rule, "EXPR-2", "{call}");
        }
    }
    // Given before the function or in the braces it is not missing, nor is
    // one that may be omitted.
    for call in [
        "need(t: 1, f: f, ...args)",
        "need{t: 1}(f, ...args)",
        "may(f, ...args)",
    ] {
        let checked = module(&format!("{}{used}", relay("const fn", call)));
        assert!(checked.findings.is_empty(), "{call}: {}", checked.report);
    }
    // A pack that may itself hold the function is judged in the instance.
    let open = module(&format!(
        "{declared}const fn open<...Ts>(xs: ...Ts) -> i64 => need{{t: 1}}(...xs)\n\
         const fn late<...Ts>(xs: ...Ts) -> i64 => need(...xs)\n"
    ));
    assert!(open.findings.is_empty(), "{}", open.report);
}

/// GEN-5, EXPR-2, FN-18: the forwarded pack supplies the callback's
/// arguments. It cannot fill a missing ordinary operator parameter.
#[test]
fn a_forwarded_operator_pack_cannot_supply_an_ordinary_input() {
    let check = |call: &str, public_type: &str, candidate_type: &str| {
        module(&format!(
            r#"operator needs<R, ...Ps, ...As>(
    f: const fn(...{{Ps}}) -> R, t: {public_type}, args: ...{{As for f}},
) -> R
impl const fn needs<R, ...Ps, ...As>(
    f: const fn(...{{Ps}}) -> R, t: {candidate_type}, args: ...{{As for f}},
) -> R => f(...args)
const fn leaf(a: i64, b: i64) -> i64 => a - b
const fn relay<R, ...Ps, ...As>(
    f: const fn(...{{Ps}}) -> R, args: ...{{As for f}},
) -> R => {call}
const fn used() -> i64 => relay(leaf, 5, 2)"#
        ))
    };
    for (call, public_type) in [
        ("needs(f, ...args)", "i64"),
        ("needs(f, 1, ...args)", "i64"),
        ("needs(f, ...args)", "i64?"),
    ] {
        let checked = check(call, public_type, "i64");
        let [found] = checked.findings.as_slice() else {
            panic!("{call}: {}", checked.report);
        };
        assert_eq!(found.code, "operator/operator.no_candidate", "{call}");
        assert_eq!(found.rule, "GEN-5", "{call}");
    }
    for (call, input_type) in [
        ("needs{t: 1}(f, ...args)", "i64"),
        ("needs(f, ...args)", "i64?"),
    ] {
        let checked = check(call, input_type, input_type);
        assert!(checked.findings.is_empty(), "{call}: {}", checked.report);
    }
}

/// GEN-5, GEN-6, FN-18: an option the spread call supplies can rule out
/// the only candidate that lets it omit an ordinary input.
#[test]
fn a_candidate_without_the_written_option_cannot_admit_an_omission() {
    let checked = module(
        r#"operator needs<R, ...Ps, ...As>(
    f: const fn(...{Ps}) -> R, t: i64?, args: ...{As for f},
) -> R
impl const fn needs<R, ...Ps, ...As>(
    f: const fn(...{Ps}) -> R, t: i64?, args: ...{As for f},
) -> R => f(...args)
impl const fn needs<R, ...Ps, ...As>{tag: i64}(
    f: const fn(...{Ps}) -> R, t: i64, args: ...{As for f},
) -> R => f(...args)
const fn leaf(a: i64, b: i64) -> i64 => a - b
const fn relay<R, ...Ps, ...As>(
    f: const fn(...{Ps}) -> R, args: ...{As for f},
) -> R => needs{tag: 1}(f, ...args)
const fn used() -> i64 => relay(leaf, 5, 2)"#,
    );
    let [found] = checked.findings.as_slice() else {
        panic!("{}", checked.report);
    };
    assert_eq!(found.code, "operator/operator.no_candidate");
    assert_eq!(found.rule, "GEN-5");
}

/// GEN-2b, GEN-5, GEN-8: a written type fixes the public input before checking
/// whether the spread call can omit another input.
#[test]
fn a_spread_operator_call_checks_written_input_types_before_selection() {
    let checked = module(
        r#"operator needs<T, R, ...Ps, ...As>(
    x: T, f: const fn(...{Ps}) -> R, t: i64, args: ...{As for f},
) -> R
impl const fn needs<T, R, ...Ps, ...As>(
    x: T, f: const fn(...{Ps}) -> R, t: i64, args: ...{As for f},
) -> R => f(...args)
const fn leaf(a: i64, b: i64) -> i64 => a - b
const fn relay<...Ts>(args: ...Ts) -> i64 => needs<i64>("wrong", leaf, ...args)
const fn used() -> i64 => relay(5, 2)"#,
    );
    let [found] = checked.findings.as_slice() else {
        panic!("{}", checked.report);
    };
    assert_eq!(found.code, "operator/operator.no_candidate");
}

/// EXPR-10, FN-18: the braces give a parameter the declaration writes
/// after the function. No position in the parentheses is kept for it, as
/// those after the function are the function's own.
#[test]
fn the_braces_give_a_parameter_after_the_function() {
    let declared = concat!(
        "const fn leaf(n: i64, g: i64) -> i64 => n - g\n",
        "const fn need<R, ...Ps, ...As>(\n",
        "    f: const fn(...{Ps}) -> R, t: i64, args: ...{As for f},\n",
        ") -> i64 => f(...args) * 10 + t\n",
        "const fn lead<R, ...Ps, ...As>(\n",
        "    n: i64, f: const fn(...{Ps}) -> R, args: ...{As for f},\n",
        ") -> R => f(...args)\n",
    );
    let accepted = module(&format!(
        "{declared}{}",
        concat!(
            "test own {\n",
            "    assert need{t: 1}(leaf, 5, 2) == 31\n",
            "    assert need{t: 1}(leaf, 5, g: 2) == 31\n",
            "    assert need{t: 1}(leaf, n: 5, g: 2) == 31\n",
            "}\n",
        )
    ));
    assert!(accepted.findings.is_empty(), "{}", accepted.report);
    // EXPR-2: a position up to the function is still the declaration's.
    for (call, code) in [
        ("lead{n: 1}(2, leaf, 5, 2)", "name/argument.duplicate"),
        ("need{t: 1, t: 2}(leaf, 5, 2)", "name/argument.duplicate"),
    ] {
        let checked = module(&format!("{declared}const fn c() -> i64 => {call}\n"));
        assert!(
            checked.findings.iter().any(|found| found.code == code),
            "{call}: {}",
            checked.report
        );
    }
}

/// FN-4, FN-18: a pack that a graph gives on may decide which definition of
/// a pair the call takes, so what one definition alone lacks is judged in
/// the instance, and what both lack where the call is written.
#[test]
fn a_forwarding_call_of_a_pair_waits_for_its_definition() {
    let pair = |value: &str, temporal: &str| {
        format!(
            "const fn zero() -> i64 => 42\n\
             const fn leaf(n: i64) -> i64 => n\n\
             const fn both<R, ...Ps, ...As>(f: const fn(...{{Ps}}) -> R,{value} args: ...{{As for f}}) -> R => f(...args)\n\
             fn both<R, ...Ps, ...As>(f: fn(...{{Ps}}) -> R,{temporal} args: ...{{As for f}}) -> R => f(...args)\n"
        )
    };
    let unlike = pair("", " t: i64,");
    for rest in [
        "fn relay<...Ts>(xs: ...Ts) -> i64 => both(zero, ...xs)\n\
         fn used(x: i64) -> i64 => x + relay()\n",
        "fn relay<...Ts>(xs: ...Ts) -> i64 => both(leaf, ...{for k in arg_keys(Ts): 1})\n\
         fn used(x: i64) -> i64 => x + relay(5)\n",
        "fn relay<R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> R => both(f, ...args)\n\
         fn used(x: i64) -> i64 => x + relay(zero)\n",
    ] {
        let checked = module(&format!("{unlike}{rest}"));
        assert!(checked.findings.is_empty(), "{rest}: {}", checked.report);
    }
    // An entry that is a connection takes the temporal definition, which is
    // given no `t`: the call that makes the instance is rejected.
    let checked = module(&format!(
        "{unlike}fn relay<...Ts>(xs: ...Ts) -> i64 => both(leaf, ...xs)\n\
         fn used(x: i64) -> i64 =>\n    relay(x)\n"
    ));
    let [found] = checked.findings.as_slice() else {
        panic!("{}", checked.report);
    };
    assert_eq!(found.at, "m.hgl:8:5");
    assert_eq!(found.code, "type/argument.missing");
    // Neither definition is given `t`, and in value code only the value
    // definition can be called.
    for (declared, role) in [
        (pair(" t: i64,", " t: i64,"), "fn"),
        (pair(" t: i64,", ""), "const fn"),
    ] {
        let checked = module(&format!(
            "{declared}{role} relay<...Ts>(xs: ...Ts) -> i64 =>\n    both(leaf, ...xs)\n"
        ));
        let [found] = checked.findings.as_slice() else {
            panic!("{role}: {}", checked.report);
        };
        assert_eq!(found.at, "m.hgl:7:5", "{role}");
        assert_eq!(found.code, "type/argument.missing", "{role}");
    }
}

/// GEN-7, FN-19 (#686): an entry of the enclosing declaration's pack has its
/// type in the instance, so the pack it is given on to is resolved there.
#[test]
fn a_pack_entry_given_to_another_pack_waits_for_the_instance() {
    let declared = r#"const fn named<...Bs>(b: ...{Bs}) -> i64 => b["n"]
const fn first<...Bs>(b: ...Bs) -> i64 => b[0]
const fn whole<...As>(args: ...{As}) -> i64 => named(n: args["n"])
const fn less<...As>(args: ...{As}) -> i64 requires each A in types(As) { A == i64 } => named(n: args["n"] - 1)
const fn placed<...As>(args: ...{As}) -> i64 => first(args["n"])
const fn bound<...As>(args: ...{As}) -> i64 {
    let x = args["n"]
    return first(x)
}
fn wired<...Bs>(b: ...{Bs}) -> i64 => b["n"]
fn composed<...As>(args: ...{As}) -> i64 => wired(n: args["n"])
"#;
    let calls = r#"fn used(x: i64) -> i64 => composed(n: x)
test entries {
    assert whole(n: 3) == 3
    assert less(n: 3) == 2
    assert placed(n: 3) == 3
    assert bound(n: 3) == 3
}
"#;
    for source in [declared.to_string(), format!("{declared}{calls}")] {
        let checked = module(&source);
        assert!(checked.findings.is_empty(), "{}", checked.report);
    }
    // What the instance's body does with the entry is checked there.
    let checked = module(
        r#"const fn missing<...Bs>(b: ...{Bs}) -> i64 => b["m"]
const fn given<...As>(args: ...{As}) -> i64 => missing(n: args["n"])
const fn called() -> i64 => given(n: 1)"#,
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:29 type/pack.name GEN-17"],
        "{}",
        checked.report
    );
    // GEN-8: an argument that reads no entry must resolve its own type.
    let checked = module(
        r#"const fn first<...Bs>(b: ...Bs) -> i64 => 1
const fn given<...As>(args: ...{As}) -> i64 => first(null)"#,
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:3:48 type/generic.unresolved GEN-8"],
        "{}",
        checked.report
    );
}

/// FN-17e condition 2 (#1624): a plain generic function reads a function in
/// its pack against the callback parameter the entry reaches, as an
/// operator's candidate does.
#[test]
fn a_plain_functions_pack_reads_a_function_entry() {
    let declared = r#"const fn apply(f: const fn(i64) -> i64, value: i64) -> i64 => f(value)
const fn compose(f: const fn(i64) -> i64, h: const fn(i64) -> i64, value: i64) -> i64 => h(f(value))
const fn folded(f: const fn(i64, i64) -> i64, x: i64) -> i64 requires associative(f) => f(x, x)
const fn add_one(x: i64) -> i64 => x + 1
const fn halved(x: f64) -> f64 => x / 2.0
const fn less(a: i64, b: i64) -> i64 => a - b
const fn same<T>(x: T) -> T => x
const fn picked<R, ...Ps, ...As>(g: const fn(...{Ps}) -> R, args: ...{As for g}) -> R {
    let given = {for arg in arg_keys(Ps): args[arg]}
    return g(...given)
}
const fn outer<R, ...Ps, ...As>(g: const fn(...{Ps}) -> R, args: ...{As for g}) -> R => picked(g, ...args)
"#;
    let accepted = module(&format!(
        "{declared}{}",
        r#"test entries {
    assert picked(apply, add_one, 2) == 3
    assert picked(apply, (add_one), 2) == 3
    assert picked(apply, value: 2, f: add_one) == 3
    assert picked(apply, same, 2) == 2
    assert picked(compose, add_one, same, 2) == 3
    assert outer(apply, add_one, 2) == 3
}"#
    ));
    assert!(accepted.findings.is_empty(), "{}", accepted.report);
    for (call, expected) in [
        (
            "picked(apply, halved, 2)",
            "m.hgl:14:43 type/type.mismatch FN-17",
        ),
        (
            "picked(apply, 1, add_one)",
            "m.hgl:14:46 type/function.value FN-17",
        ),
        (
            "picked(folded, less, 2)",
            "m.hgl:14:36 constraint/requires.unmet GEN-3",
        ),
    ] {
        let checked = module(&format!("{declared}const fn called() -> i64 => {call}"));
        assert_eq!(checked.summary(), [expected], "{call}: {}", checked.report);
    }
}

/// FN-8d, ERR-9 (#1624): a mistyped exclusion leaves the pack's keys
/// unknown, so a function entry is not read against what they reach.
#[test]
fn a_mistyped_exclusion_leaves_a_function_entry_unread() {
    for call in [
        "picked{key: 1}(apply, add_one, 2)",
        "picked<1>(apply, add_one, 2)",
    ] {
        let checked = module(&format!(
            r#"const fn apply(skip: i64, f: const fn(i64) -> i64, value: i64 = 0) -> i64 => f(value)
const fn add_one(x: i64) -> i64 => x + 1
const fn picked<const key: str, R, ...Ps, ...As>(
    g: const fn(...{{Ps}}) -> R,
    args: ...{{As for g without key}},
) -> i64 => 1
const fn called() -> i64 => {call}"#
        ));
        let codes: Vec<_> = checked
            .findings
            .iter()
            .map(|found| found.code.as_str())
            .collect();
        assert!(codes.contains(&"type/type.mismatch"), "{}", checked.report);
        assert!(
            !codes.contains(&"type/function.value"),
            "{}",
            checked.report
        );
        if call.contains('{') {
            assert_eq!(codes.len(), 1, "{}", checked.report);
        }
    }
}

/// FN-8b, FN-14, FN-17c, FN-17e, MAP-2 (#3106): a dependent pack reads
/// anonymous callbacks with the matched parameter's type and passes them on whole.
#[test]
fn a_dependent_pack_reads_anonymous_functions_in_context() {
    let checked = module(
        r#"const fn apply(f: const fn(i64) -> i64, value: i64) -> i64 => f(value)
const fn mapped<R>(f: const fn(i64) -> R, value: i64) -> R => f(value)
const fn record(value: i64) { }
const fn visited<R>(f: const fn(i64) -> R, value: i64) -> i64 {
    f(value)
    return value
}
const fn chained<T, R>(first: const fn(T) -> R, second: const fn(i64) -> T) -> R =>
    first(second(1))
const fn picked<R, ...Ps, ...As>(g: const fn(...{Ps}) -> R, args: ...{As for g}) -> R
    requires each arg in arg_keys(As) { As[arg] == Ps[arg] } => g(...args)
const fn outer<R, ...Ps, ...As>(g: const fn(...{Ps}) -> R, args: ...{As for g}) -> R
    requires each arg in arg_keys(As) { As[arg] == Ps[arg] } => picked(g, ...args)
const fn count_dependent_entries<R, ...Ps, ...As>(g: const fn(...{Ps}) -> R, args: ...{As for g}) -> i64 {
    var count = 0
    for arg in arg_keys(As) { count += 1 }
    return count
}
operator pass<R, ...Ps, ...As>(g: const fn(...{Ps}) -> R, args: ...{As for g}) -> R
impl const fn pass<R, ...Ps, ...As>(g: const fn(...{Ps}) -> R, args: ...{As for g}) -> R
    requires each arg in arg_keys(As) { As[arg] == Ps[arg] } => g(...args)

const fn captured(n: i64) -> i64 => picked(apply, fn(x) => x + n, 2)
fn composed(value: i64) -> i64 => picked(apply, fn(x) => x + 1, value)
fn applied(member: i64, f: fn(i64) -> i64) -> i64 => f(member)
fn mapped_list(items: list<i64, 3>) -> list<i64, 3> => map(applied, items, fn(x) => x + 1)
test entries {
    assert picked(apply, fn(x: i64) => x + 1, 2) == 3
    assert picked(apply, value: 2, f: fn(x) => x + 1) == 3
    assert outer(apply, (fn(x) => x + 1), 2) == 3
    assert outer(apply, value: 2, f: fn(x: i64) => x + 1) == 3
    assert pass(apply, fn(x) => x + 1, 2) == 3
    assert pass(apply, value: 2, f: fn(x: i64) => x + 1) == 3
    assert count_dependent_entries(apply, fn(x) => x + 1, 2) == 2
    let inferred = picked(mapped, fn(x) => x + 1, 2)
    assert inferred == 3
    assert picked(visited, fn(x) => record(x), 2) == 2
    let inferred_in_steps = picked(chained, fn(x) => x + 1, fn(x) => x + 1)
    assert inferred_in_steps == 3
}"#,
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

/// FN-8b, EXPR-2 (#5320): an operator takes an argument given by name as the
/// callback's parameter of that name, in whatever order the call writes them.
#[test]
fn an_operator_matches_a_callbacks_arguments_by_name() {
    let declarations = r#"const fn sub(a: f64, b: i64) -> f64 => a
operator dependent<...Ps>(f: const fn(...{Ps}) -> f64, xs: ...{Ps for f}) -> f64
impl const fn dependent<...Ps>(f: const fn(...{Ps}) -> f64, xs: ...{Ps for f}) -> f64 => f(...xs)
operator shared<...Ps>(f: const fn(...{Ps}) -> f64, xs: ...{Ps}) -> f64
impl const fn shared<...Ps>(f: const fn(...{Ps}) -> f64, xs: ...{Ps}) -> f64 => f(...xs)
"#;
    for operator in ["dependent", "shared"] {
        for (arguments, admitted) in [
            ("a: 1.5, b: 2", true),
            ("b: 2, a: 1.5", true),
            ("b: 1.5, a: 2", false),
            ("c: 1.5, b: 2", false),
        ] {
            let checked = module(&format!(
                "{declarations}const fn called() -> f64 => {operator}(sub, {arguments})"
            ));
            let found = checked.findings.len();
            assert_eq!(
                found == 0,
                admitted,
                "{operator}({arguments}): {}",
                checked.report
            );
        }
    }
}

/// FN-8b, GEN-17, EXPR-5 (#5320): a callback with a known input `a` and a tail
/// of a stated type. `1` is an `f64` only at `a`, and the tail takes an `i64`,
/// in whatever order the call writes them.
#[test]
fn a_forwarded_tail_keeps_its_type_before_a_named_input() {
    let signature = "sample<...Ps>(f: const fn(...{Ps}) -> bool, xs: ...{Ps}) -> bool";
    for declarations in [
        format!("const fn {signature} => true"),
        format!("operator {signature}\nimpl const fn {signature} => true"),
    ] {
        for (arguments, admitted) in [
            ("a: 1, tail: 2", true),
            ("tail: 2, a: 1", true),
            ("a: 1, tail: \"x\"", false),
            ("tail: \"x\", a: 1", false),
        ] {
            let checked = module(&format!(
                "{declarations}
export const fn probe<...Us>(g: const fn(a: f64, ...{{Us}}) -> bool) -> bool requires tuple<...Us> == tuple<i64> => sample(g, {arguments})"
            ));
            assert_eq!(
                checked.findings.is_empty(),
                admitted,
                "{declarations}\n{arguments}: {}",
                checked.report
            );
        }
    }
}

/// FN-8b, EXPR-2, EXPR-5 (#5544): a function reads an argument given by name
/// in the place of the callback's parameter of that name.
#[test]
fn a_function_places_a_callbacks_arguments_by_name() {
    for (arguments, admitted) in [
        ("a: 1.5, b: 2", true),
        ("b: 2, a: 1.5", true),
        ("b: 2, a: 1", true),
        ("b: 1.5, a: 2", false),
    ] {
        let checked = module(&format!(
            "const fn sub(a: f64, b: i64) -> f64 => a
const fn shared<...Ps>(f: const fn(...{{Ps}}) -> f64, xs: ...{{Ps}}) -> f64 => f(...xs)
const fn called() -> f64 => shared(sub, {arguments})"
        ));
        assert_eq!(
            checked.findings.is_empty(),
            admitted,
            "{arguments}: {}",
            checked.report
        );
    }
}

/// FN-8b, GEN-7a.1, GEN-17 (#5544): a tail whose types only the caller's pack
/// knows is checked at the input it stands at, in whatever order the call
/// writes the names.
#[test]
fn a_forwarded_tail_is_checked_at_its_own_input() {
    let signature = "sample<...Ps>(f: const fn(...{Ps}) -> bool, xs: ...{Ps}) -> bool";
    let parameters = "<...Us{1}>(g: const fn(a: f64, ...{Us}) -> bool, xs: tuple<...Us>)";
    for declarations in [
        format!("const fn {signature} => true"),
        format!("operator {signature}\nimpl const fn {signature} => true"),
    ] {
        for (arguments, admitted) in [
            ("a: 1.0, tail: xs[0]", true),
            ("tail: xs[0], a: 1.0", true),
            ("tail: xs[0], a: 1", true),
            ("a: 1.0, tail: 2", false),
            ("tail: 2, a: 1.0", false),
            ("tail: 1.0, a: xs[0]", false),
        ] {
            let checked = module(&format!(
                "{declarations}\nexport const fn probe{parameters} -> bool => sample(g, {arguments})"
            ));
            assert_eq!(
                checked.findings.is_empty(),
                admitted,
                "{declarations}\n{arguments}: {}",
                checked.report
            );
        }
    }
}

/// FN-8b, GEN-17 (#5544, #5830): the pack has the order of the callback's
/// inputs in the result, for a function and for an operator, in whatever order
/// the call writes the names.
#[test]
fn a_forwarded_pack_has_the_callbacks_order_in_the_result() {
    let signature =
        "rows_of<...Ps>(f: const fn(...{Ps}) -> bool, xs: ...{Ps}) -> list<tuple<...Ps>>";
    for declarations in [
        format!("const fn {signature} => []"),
        format!("operator {signature}\nimpl const fn {signature} => []"),
    ] {
        for (width, arguments) in [
            (1, "a: 1.0, tail: xs[0]"),
            (1, "tail: xs[0], a: 1.0"),
            (1, "tail: xs[0], a: 1"),
            (2, "a: 1.0, next: xs[0], last: xs[1]"),
            (2, "next: xs[0], a: 1.0, last: xs[1]"),
            (2, "next: xs[0], last: xs[1], a: 1.0"),
        ] {
            let checked = module(&format!(
                "{declarations}
const fn starts_with_a<...Vs>(rows: list<tuple<f64, ...Vs>>) -> bool => true
export const fn probe<...Us{{{width}}}>(g: const fn(a: f64, ...{{Us}}) -> bool, xs: tuple<...Us>) -> bool {{
    let rows = rows_of(g, {arguments})
    return starts_with_a(rows)
}}"
            ));
            assert!(
                checked.findings.is_empty(),
                "{declarations}\n{arguments}: {}",
                checked.report
            );
        }
    }
}

/// FN-8b, GEN-17a (#5994): the first callback alone names the inputs of a pack,
/// so the names of a second one change no argument's place. Its types still hold.
#[test]
fn a_second_callback_does_not_name_the_inputs() {
    let signature = "rows_of<...Ps>(f: const fn(...{Ps}) -> bool, g: const fn(...{Ps}) -> bool, xs: ...{Ps}) -> list<tuple<...Ps>>";
    for declarations in [
        format!("const fn {signature} => []"),
        format!("operator {signature}\nimpl const fn {signature} => []"),
    ] {
        for (second, arguments, admitted) in [
            ("x: str", "label: \"opening\", amount: rest[0]", true),
            ("x: str", "amount: rest[0], label: \"opening\"", true),
            // The second names its first input as the call names the tail.
            ("amount: str", "label: \"opening\", amount: rest[0]", true),
            ("amount: str", "amount: rest[0], label: \"opening\"", true),
            ("x: str", "amount: \"opening\", label: rest[0]", false),
            ("x: i64", "amount: rest[0], label: \"opening\"", false),
        ] {
            let checked = module(&format!(
                "{declarations}
const fn starts_with_text<...Vs>(rows: list<tuple<str, ...Vs>>) -> bool => true
export const fn probe<...Us{{1}}>(
    check: const fn(label: str, ...{{Us}}) -> bool,
    other: const fn({second}, ...{{Us}}) -> bool,
    rest: tuple<...Us>,
) -> bool {{
    let rows = rows_of(check, other, {arguments})
    return starts_with_text(rows)
}}"
            ));
            assert_eq!(
                checked.findings.is_empty(),
                admitted,
                "{declarations}\n{second}; {arguments}: {}",
                checked.report
            );
        }
    }
}

/// FN-8b, EXPR-5, GEN-10b.5 (#5830): an `any` binds from the first match in the
/// order of the callback's inputs, so `.buy` is a `Side` in whatever order the
/// call writes the names.
#[test]
fn a_requirement_binds_from_a_pack_in_the_callbacks_order() {
    let signature = "check_it<U, ...Ps>(f: const fn(...{Ps}) -> bool, tag: U, xs: ...{Ps}) -> bool";
    let condition = "requires any T in types(Ps) { T == U }";
    for declarations in [
        format!("const fn {signature} {condition} => true"),
        format!("operator {signature}\nimpl const fn {signature} {condition} => true"),
    ] {
        for (arguments, admitted) in [
            (".buy, a: Side.sell, b: 1", true),
            (".buy, b: 1, a: Side.sell", true),
            (".other, a: Side.sell, b: 1", false),
            (".other, b: 1, a: Side.sell", false),
        ] {
            let checked = module(&format!(
                "enum Side {{ buy, sell }}
const fn cb(a: Side, b: i64) -> bool => true
{declarations}
const fn probe() -> bool => check_it(cb, {arguments})"
            ));
            assert_eq!(
                checked.findings.is_empty(),
                admitted,
                "{declarations}\n{arguments}: {}",
                checked.report
            );
        }
    }
}

/// FN-8b, GEN-17 (#5830, #6023): a call gives each fixed input of a callback
/// that forwards the caller's pack, by its name — both directly and after a
/// spread expands in an instance. One it leaves out is reported alone, whatever
/// the count and the types of the others are.
#[test]
fn a_call_gives_each_fixed_input_of_a_forwarding_callback() {
    let check_missing = |source: &str, code: Option<&str>| {
        let checked = module(source);
        let codes: Vec<_> = (checked.findings.iter())
            .map(|finding| finding.code.as_str())
            .collect();
        assert_eq!(codes, Vec::from_iter(code), "{source}\n{}", checked.report);
        assert!(
            code.is_none() || checked.report.contains("given no `a`"),
            "{}",
            checked.report
        );
    };
    let signature = "sample<...Ps>(f: const fn(...{Ps}) -> bool, xs: ...{Ps}) -> bool";
    for declarations in [
        format!("const fn {signature} => true"),
        format!("operator {signature}\nimpl const fn {signature} => true"),
    ] {
        for (stated, arguments, code) in [
            (true, "a: 1, tail: 2", None),
            (true, "tail: 2, a: 1", None),
            (true, "tail: 2", Some("type/argument.missing")),
            (true, "c: 1, tail: 2", Some("type/argument.missing")),
            (true, "c: 1.5, tail: 2", Some("type/argument.missing")),
            (true, "tail: 2, c: 1.5", Some("type/argument.missing")),
            (false, "c: 1.5, tail: 2", Some("type/argument.missing")),
        ] {
            let condition = if stated {
                " requires tuple<...Us> == tuple<i64>"
            } else {
                ""
            };
            check_missing(
                &format!(
                    "{declarations}
export const fn probe<...Us>(g: const fn(a: f64, ...{{Us}}) -> bool) -> bool{condition} => sample(g, {arguments})"
                ),
                code,
            );
        }
        // `a` is given, and `c` stands in the tail, which takes an `i64`.
        let checked = module(&format!(
            "{declarations}
export const fn probe<...Us>(g: const fn(a: f64, ...{{Us}}) -> bool) -> bool requires tuple<...Us> == tuple<i64> => sample(g, c: 1.5, a: 1)"
        ));
        assert!(!checked.findings.is_empty(), "{declarations}");
        assert!(
            !checked.report.contains("argument.missing"),
            "{}",
            checked.report
        );
        // Once a spread expands in an instance, functions and operators check
        // missing fixed callback inputs alike.
        let forwarded = format!(
            "const fn cb(a: f64, b: i64) -> bool => a > 0.0\n\
             {declarations}\n\
             const fn forward<...Vs, ...Ks>(g: const fn(a: f64, ...{{Vs}}) -> bool, args: ...{{Ks}}) -> bool => sample(g, ...args)\n"
        );
        for (arguments, code) in [
            ("c: 1.5, b: 2", Some("type/argument.missing")),
            ("a: 1.5, b: 2", None),
        ] {
            check_missing(
                &format!(
                    "{forwarded}const fn probe_spread() -> bool => forward(cb, {arguments})\n"
                ),
                code,
            );
        }
    }
}

/// FN-17b, FN-17e, ERR-9 (#3106): report the matched entry's own fault once.
#[test]
fn a_dependent_pack_reports_an_anonymous_entry_at_its_matched_parameter() {
    let declarations = r#"const fn apply(f: const fn(i64) -> i64, value: i64) -> i64 => f(value)
const fn target<...Fields>(x: i64, fields: ...{Fields}) -> i64 => x
const fn named(f: const fn(price: i64) -> i64, value: i64) -> i64 => f(value)
const fn picked<R, ...Ps, ...As>(g: const fn(...{Ps}) -> R, args: ...{As for g}) -> R => g(...args)
operator pass<R, ...Ps, ...As>(g: const fn(...{Ps}) -> R, args: ...{As for g}) -> R
impl const fn pass<R, ...Ps, ...As>(g: const fn(...{Ps}) -> R, args: ...{As for g}) -> R => g(...args)
"#;
    for wrapper in ["picked", "pass"] {
        for (entries, code) in [
            ("apply, fn(x: f64) => 1, 2", "type/type.mismatch"),
            ("apply, fn(x) => \"a\", 2", "type/type.mismatch"),
            ("apply, fn(x, y) => 1, 2", "type/type.mismatch"),
            ("named, fn(x) => x + 1, 2", "type/type.mismatch"),
            (
                "apply, fn(x) => x + 1, fn(n: i64) => n",
                "type/function.value",
            ),
            ("target, 2, extra: fn(n: i64) => n", "type/function.value"),
            ("apply, fn(x) => missing_name, 2", "name/name.unknown"),
        ] {
            let checked = module(&format!(
                "{declarations}const fn called() -> i64 => {wrapper}({entries})"
            ));
            assert_eq!(checked.findings.len(), 1, "{}", checked.report);
            assert_eq!(checked.findings[0].code, code, "{}", checked.report);
        }
    }
}

/// FN-8: a pack declared for a function takes both positions and names.
#[test]
fn a_pack_for_a_function_conflicts_with_a_positional_pack_in_either_order() {
    let checked = check(&[(
        "m.hgl",
        "module m
const fn first<R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, xs: ...i64, args: ...{As for f}) -> i64 => 1
const fn second<R, ...Ps, ...As, ...Ts>(f: const fn(...{Ps}) -> R, args: ...{As for f}, xs: ...Ts) -> i64 => 1
const fn dependent<R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> i64 => 1
const fn ordinary<...Ts, ...Ks>(xs: ...Ts, args: ...{Ks}) -> i64 => 1
",
    )]);
    assert_eq!(checked.front_end_errors, 0, "{}", checked.report);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:72 type/pack.duplicate FN-8",
            "m.hgl:3:89 type/pack.duplicate FN-8",
        ],
        "{}",
        checked.report
    );
}

/// GEN-7c, FN-19: a pending callback pack cannot repair the written prefix.
#[test]
fn a_dependent_spread_checks_the_written_arguments() {
    crate::common::marked(&[(
        "m.hgl",
        r#"module m
const fn apply<...Ps, ...As>(n: i64, f: const fn(...{Ps}) -> i64, args: ...{As for f}) -> i64 => f(...args)
const fn bad0<...Us, ...Vs>(f: const fn(...{Us}) -> i64, args: ...{Vs for f}) -> i64 => apply<i64, str>(1, f, ...args) #! type/generic.argument_count GEN-8
const fn bad1<...Us, ...Vs>(f: const fn(...{Us}) -> i64, args: ...{Vs for f}) -> i64 => apply{junk: 1}(1, f, ...args) #! name/argument.unknown EXPR-2
const fn bad2<...Us, ...Vs>(f: const fn(...{Us}) -> i64, args: ...{Vs for f}) -> i64 => apply("wrong", f, ...args) #! type/type.mismatch EXPR-5
const fn bad3<...Us, ...Vs>(f: const fn(...{Us}) -> i64, args: ...{Vs for f}) -> i64 => apply(1, f, ...args)
const fn leaf(x: i64) -> i64 => x
const fn relay<...Us>(args: ...{Us}) -> i64 => apply(1, leaf, ...args)
const fn use_leaf() -> i64 => relay(x: 1)
"#,
    )]);
}

/// FN-17e (#5297): a function parameter is given on through a pack declared
/// for a function, to a parameter that takes a function.
#[test]
fn a_dependent_pack_gives_on_a_function_parameter() {
    let declared = r#"const fn both(f: const fn(i64) -> i64, g: const fn(i64) -> i64, x: i64) -> i64 => f(x) * 100 + g(x)
const fn apply(f: const fn(i64) -> i64, value: i64) -> i64 => f(value)
const fn target<...Fields>(x: i64, fields: ...{Fields}) -> i64 => x
const fn add_two(x: i64) -> i64 => x + 2
const fn picked<R, ...Ps, ...As>(g: const fn(...{Ps}) -> R, args: ...{As for g}) -> R => g(...args)
const fn outer<R, ...Ps, ...As>(g: const fn(...{Ps}) -> R, args: ...{As for g}) -> R => picked(g, ...args)
operator pass<R, ...Ps, ...As>(g: const fn(...{Ps}) -> R, args: ...{As for g}) -> R
impl const fn pass<R, ...Ps, ...As>(g: const fn(...{Ps}) -> R, args: ...{As for g}) -> R => g(...args)
"#;
    let accepted = module(&format!(
        "{declared}{}",
        r#"const fn first(f: const fn(i64) -> i64) -> i64 => picked(both, f, add_two, 1)
const fn second(n: i64, f: const fn(i64) -> i64) -> i64 => picked(both, add_two, (f), n)
const fn named(f: const fn(i64) -> i64) -> i64 => outer(both, x: 1, g: f, f: add_two)
const fn passed(f: const fn(i64) -> i64) -> i64 => pass(both, f, f, 1)
fn applied(member: i64, f: fn(i64) -> i64) -> i64 => f(member)
fn mapped(member: list<i64, 2>, f: fn(i64) -> i64) -> list<i64, 2> => map(applied, member, f)
fn use_mapped(member: list<i64, 2>) -> list<i64, 2> => mapped(member, fn(x) => x + 1)
test entries {
    assert first(add_two) == 303
    assert second(1, fn(x) => x + 1) == 302
    assert named(add_two) == 303
    assert passed(add_two) == 303
}"#
    ));
    assert!(accepted.findings.is_empty(), "{}", accepted.report);
    let mut diagnostics = hgl_diagnostics::Diagnostics::new();
    common::monomorphise_with_diagnostics(&accepted.program, &mut diagnostics);
    assert!(!diagnostics.has_errors(), "{diagnostics:?}");
    for wrapper in ["picked", "pass"] {
        for (parameter, entries, code) in [
            ("i64", "apply, f, f", "type/function.value"),
            ("i64", "target, 2, extra: f", "type/function.value"),
            ("f64", "apply, f, 2", "type/type.mismatch"),
        ] {
            let checked = module(&format!(
                "{declared}const fn called(f: const fn({parameter}) -> {parameter}) -> i64 => {wrapper}({entries})"
            ));
            let found: Vec<_> = checked.findings.iter().map(|f| f.code.as_str()).collect();
            assert_eq!(found, [code], "{wrapper}({entries}): {}", checked.report);
        }
    }
}
