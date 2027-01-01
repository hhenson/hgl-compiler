//! A standalone `for` over `arg_keys(Ps)` in a generic body (GEN-7,
//! GEN-17). The passes exist only in the instance that supplies the
//! pack's keys, one per key in the pack's own order; a pass binds its
//! key as a constant and selects constant branches (CTRL-16).

use crate::common;

use common::{Checked, body, check, module};
use hgl_analyser::hir::{ExprKind, PackKey, Stmt, Value, walk_statements};
use hgl_analyser::instance_set::{GenericArg, PackArg, TypeKey};
use hgl_analyser::{Scalar, Type};

/// The declaration `name` of module `m` as a `(module, declaration)`.
fn declared(checked: &Checked, name: &str) -> (usize, usize) {
    let module = checked
        .program
        .modules
        .iter()
        .position(|module| module.path == "m")
        .expect("module m exists");
    let declaration = checked.program.modules[module]
        .declarations
        .iter()
        .position(|declaration| declaration.name == name)
        .expect("the declaration exists");
    (module, declaration)
}

/// The instance body of `name` a call in the program makes, whose
/// reflected pack is the given `keys` and types, in that order (GEN-17).
fn instance_with_keys(
    checked: &Checked,
    name: &str,
    keys: &[(&str, Type)],
) -> hgl_analyser::hir::Body {
    let declaration = declared(checked, name);
    common::monomorphise(&checked.program);
    let program = &checked.program;
    let wanted = PackArg {
        keys: keys
            .iter()
            .map(|(key, _)| PackKey::Name((*key).to_string()))
            .collect(),
        types: keys
            .iter()
            .map(|(_, ty)| TypeKey::of(program, ty))
            .collect(),
        reflected: None,
    };
    let set = program.instances();
    let id = set
        .of_declaration(declaration)
        .iter()
        .copied()
        .find(|&id| {
            matches!(
                set.get(id).key().generics.as_slice(),
                [GenericArg::Pack(pack)] if pack.keys == wanted.keys && pack.types == wanted.types
            )
        })
        .expect("a call makes the instance");
    set.get(id).body().clone()
}

/// The `str` constants read in a body, in order (the pass keys among
/// them).
fn string_literals(body: &hgl_analyser::hir::Body) -> Vec<String> {
    let mut seen = Vec::new();
    walk_statements(&body.statements, &mut |value| {
        if let ExprKind::Literal(Value::Str(text)) = &value.kind
            && !text.is_empty()
        {
            seen.push(text.clone());
        }
    });
    seen
}

/// GEN-7 and GEN-17: an unbound `arg_keys(Ps)` in a standalone loop
/// unrolls the reflected keys in declared order, even when grouped.
#[test]
fn the_issue_example_unrolls_one_pass_per_key() {
    let checked = module(concat!(
        "fn fields(head: i64, tail: i64) -> i64 { when { return head + tail } }\n",
        "fn inspect<...Ps>(source: fn(...{Ps}) -> i64, input: i64) -> i64 {\n",
        "    var count = 0\n",
        "    for key in (arg_keys(Ps)) {\n",
        "        count += 1\n",
        "    }\n",
        "    return input + count\n",
        "}\n",
        "fn graph(input: i64) -> i64 => inspect(fields, input)\n",
        "test observed { assert eval graph(input: [7]) == [9] }\n",
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    // GEN-7: the declaration leaves the loop for its instances.
    let declared_body = body(&checked, "inspect");
    let mut deferred = 0;
    walk_statements(&declared_body.statements, &mut |value| {
        deferred += usize::from(matches!(value.kind, ExprKind::DeferredPackKeyLoop));
    });
    assert_eq!(deferred, 1, "the standalone loop defers to the instance");
    // The instance composes the body twice, once per key (GEN-7).
    let instance = instance_with_keys(
        &checked,
        "inspect",
        &[
            ("head", Type::Scalar(Scalar::I64)),
            ("tail", Type::Scalar(Scalar::I64)),
        ],
    );
    let mut increments = 0;
    walk_statements(&instance.statements, &mut |value| {
        increments += usize::from(matches!(value.kind, ExprKind::Literal(Value::Int(1))));
    });
    assert_eq!(increments, 2, "one `count += 1` per key");
}

/// UNIT-10, LEX-10, GEN-17b: a later local leaves the pack view visible.
#[test]
fn a_later_arg_keys_local_does_not_hide_the_pack_view() {
    let checked = module(concat!(
        "const fn id(x: i64) -> i64 => x\n",
        "const fn pack_names<...Ps>(f: const fn(...{Ps}) -> i64) -> str {\n",
        "    var names = \"\"\n",
        "    for k in arg_keys(Ps) { names += k }\n",
        "    let arg_keys = names\n",
        "    return arg_keys\n",
        "}\n",
        "test order { assert pack_names(id) == \"x\" }\n",
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    let instance = instance_with_keys(&checked, "pack_names", &[("x", Type::Scalar(Scalar::I64))]);
    assert_eq!(string_literals(&instance), ["x"]);
}

/// GEN-17: a tuple that captures the caller's pack beside the function that
/// names it keeps those names where the instance is made (#1976).
#[test]
fn a_tuple_capture_keeps_the_keys_of_a_forwarded_callback() {
    let checked = module(concat!(
        "const fn column_names<...Ps>(writer: const fn(...{Ps}{1:*}) -> str, cells: tuple<...Ps>) -> str {\n",
        "    var names = \"\"\n",
        "    for key in arg_keys(Ps) {\n",
        "        names += format(\"{};\", key)\n",
        "    }\n",
        "    return names\n",
        "}\n",
        "const fn money_columns<...Us>(writer: const fn(...{Us}{1:*}) -> str, cells: tuple<...Us>) -> str =>\n",
        "    column_names(writer, cells)\n",
        "const fn write_money(currency: str, minor: i64) -> str => format(\"{} {}\", currency, minor)\n",
        "test labels {\n",
        "    assert money_columns(write_money, (\"GBP\", 150)) == \"currency;minor;\"\n",
        "}\n",
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    let instance = instance_with_keys(
        &checked,
        "column_names",
        &[
            ("currency", Type::Scalar(Scalar::Str)),
            ("minor", Type::Scalar(Scalar::I64)),
        ],
    );
    // Each pass gives `format` its pattern and the key: a name, not 0 or 1.
    let mut keys = string_literals(&instance);
    keys.retain(|text| text != "{};");
    assert_eq!(keys, ["currency", "minor"]);
}

/// UNIT-2 and GEN-17: an import alias used bare rejects at the callee,
/// even when the argument is a valid type pack and the domain is grouped.
#[test]
fn arg_keys_alias_rejects_bare_statement_loop_domains() {
    let checked = check(&[
        ("feeds.hgl", "module feeds\n"),
        (
            "m.hgl",
            concat!(
                "module m\n",
                "use feeds as arg_keys\n",
                "fn inspect<...Ps>(source: fn(...{Ps}) -> i64, input: i64) -> i64 {\n",
                "    for key in arg_keys(Ps) {}\n",
                "    for key in (arg_keys(Ps)) {}\n",
                "    return input\n",
                "}\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:16 name/alias.unqualified UNIT-2",
            "m.hgl:5:17 name/alias.unqualified UNIT-2",
        ],
        "{}",
        checked.report
    );
    assert!(checked.findings.iter().all(|f| f.primary == "arg_keys"));
    assert!(matches!(
        body(&checked, "inspect").statements.as_slice(),
        [Stmt::For { .. }, Stmt::For { .. }, Stmt::Return { .. }]
    ));
}

/// A pass reads its key as the constant it is: a name as a `str`, in
/// the pack's order, and a comparison or membership of it selects the
/// constant branch only (CTRL-16, GEN-17).
#[test]
fn a_pass_reads_its_key_and_selects_constant_branches() {
    let checked = module(concat!(
        "fn mixed(head: i64, tail: str) -> i64 { when { return head } }\n",
        "fn inspect<...Ps>(source: fn(...{Ps}) -> i64, input: i64) -> i64 {\n",
        "    var seen = \"\"\n",
        "    var total = 0\n",
        "    for key in arg_keys(Ps) {\n",
        "        seen += key\n",
        "        if key == \"head\" { total += 1 }\n",
        "        if key in arg_keys(Ps) { total += 1 }\n",
        "    }\n",
        "    return input + total\n",
        "}\n",
        "fn graph(input: i64) -> i64 => inspect(mixed, input)\n",
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    let instance = instance_with_keys(
        &checked,
        "inspect",
        &[
            ("head", Type::Scalar(Scalar::I64)),
            ("tail", Type::Scalar(Scalar::Str)),
        ],
    );
    assert_eq!(
        string_literals(&instance),
        ["head", "tail"],
        "the passes run in the pack's declared order",
    );
    // The `key == "head"` branch composes only in the head pass: its
    // `total += 1` there, and the membership's in both passes.
    let mut increments = 0;
    walk_statements(&instance.statements, &mut |value| {
        increments += usize::from(matches!(value.kind, ExprKind::Literal(Value::Int(1))));
    });
    assert_eq!(increments, 3, "only the selected constant branch composes");
}

/// The written type `Ps[key]` names the key's member type in a pass.
#[test]
fn a_pass_reads_the_member_type_under_its_key() {
    let checked = module(concat!(
        "fn mixed(head: i64, tail: str) -> i64 { when { return head } }\n",
        "fn inspect<...Ps>(source: fn(...{Ps}) -> i64, input: i64) -> i64 {\n",
        "    var total = 0\n",
        "    for key in arg_keys(Ps) {\n",
        "        var sample: Ps[key]? = null\n",
        "        var drop = sample\n",
        "        total += 1\n",
        "    }\n",
        "    return input + total\n",
        "}\n",
        "fn graph(input: i64) -> i64 => inspect(mixed, input)\n",
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    let instance = instance_with_keys(
        &checked,
        "inspect",
        &[
            ("head", Type::Scalar(Scalar::I64)),
            ("tail", Type::Scalar(Scalar::Str)),
        ],
    );
    let mut locals = Vec::new();
    walk_statements(&instance.statements, &mut |value| {
        if let ExprKind::Local(local) = value.kind {
            locals.push(instance.locals[local].ty.to_string());
        }
    });
    assert!(
        locals.contains(&"i64?".to_string()) && locals.contains(&"str?".to_string()),
        "each pass reads `Ps[key]` as its member type, found {locals:?}",
    );
}

/// GEN-7: a pass that does not check rejects at the call that made the
/// instance, and names the failing body.
#[test]
fn a_failing_pass_reports_at_the_making_call() {
    let checked = module(concat!(
        "fn fields(head: i64, tail: i64) -> i64 { when { return head + tail } }\n",
        "fn wrong<...Ps>(source: fn(...{Ps}) -> i64, input: i64) -> i64 {\n",
        "    for key in arg_keys(Ps) {\n",
        "        var x: bool = key\n",
        "    }\n",
        "    return input\n",
        "}\n",
        "fn graph(input: i64) -> i64 => wrong(fields, input)\n",
    ));
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    let finding = &checked.findings[0];
    assert_eq!(finding.code, "type/type.mismatch", "{}", checked.report);
    assert_eq!(finding.rule, "EXPR-5", "{}", checked.report);
    assert!(
        finding.at.starts_with("m.hgl:9:"),
        "the report points at the making call, not the body: {}",
        checked.report
    );
    assert!(
        checked.report.contains("the instance's body rejects here"),
        "{}",
        checked.report
    );
}

/// GEN-8, GEN-17: a key given as a generic value argument is the constant of
/// its pass, and one of another type than the parameter rejects.
#[test]
fn a_key_given_as_a_generic_argument_is_held_to_its_parameter() {
    let checked = module(concat!(
        "const fn position<const Key: i64>() -> i64 => Key\n",
        "fn fields(head: i64, tail: i64) -> i64 { when { return head + tail } }\n",
        "fn wrong<...Ps>(source: fn(...{Ps}) -> i64, input: i64) -> i64 {\n",
        "    var total = 0\n",
        "    for key in arg_keys(Ps) { total += position<key>() }\n",
        "    return input + total\n",
        "}\n",
        "fn graph(input: i64) -> i64 => wrong(fields, input)\n",
    ));
    assert!(!checked.findings.is_empty(), "the keys are names");
    for finding in &checked.findings {
        assert_eq!(finding.code, "type/type.mismatch", "{}", checked.report);
    }
}

/// The iterable of a pack-key loop is checked where it is written.
#[test]
fn the_iterable_is_checked_where_it_is_written() {
    let checked = module(concat!(
        "fn fields(head: i64, tail: i64) -> i64 { when { return head + tail } }\n",
        "fn two_names<...Ps>(source: fn(...{Ps}) -> i64, input: i64) -> i64 {\n",
        "    for key, value in arg_keys(Ps) {\n",
        "        return input\n",
        "    }\n",
        "    return input\n",
        "}\n",
        "fn not_a_pack<T>(source: fn(T) -> i64, input: i64) -> i64 {\n",
        "    for key in arg_keys(T) {\n",
        "        return input\n",
        "    }\n",
        "    return input\n",
        "}\n",
        "fn not_a_name<...Ps>(source: fn(...{Ps}) -> i64, input: i64) -> i64 {\n",
        "    for key in arg_keys(3) {\n",
        "        return input\n",
        "    }\n",
        "    return input\n",
        "}\n",
    ));
    assert_eq!(checked.findings.len(), 3, "{}", checked.report);
    let codes: Vec<&str> = checked.findings.iter().map(|f| f.rule).collect();
    assert_eq!(codes, ["CTRL-15", "GEN-17", "GEN-17"], "{}", checked.report);
    assert!(
        checked.findings[0]
            .message
            .contains("one iteration binding"),
        "{}",
        checked.report
    );
    assert!(
        checked.findings[1].message.contains("needs a type pack"),
        "{}",
        checked.report
    );
    assert!(
        checked.findings[2]
            .message
            .contains("single type pack name"),
        "{}",
        checked.report
    );
}

/// The standalone loop keeps the quantifier and the computed spread
/// working alongside it, and all three read the same keys in order.
#[test]
fn quantifiers_and_spreads_keep_their_behavior() {
    let checked = module(concat!(
        "fn fields(head: i64, tail: i64) -> i64 { when { return head + tail } }\n",
        "fn pass<...Ps>(source: fn(...{Ps}) -> i64, input: i64) -> i64 {\n",
        "    var count = 0\n",
        "    for key in arg_keys(Ps) {\n",
        "        count += 1\n",
        "    }\n",
        "    return input + count\n",
        "}\n",
        "fn spread<...Ps>(source: fn(...{Ps}) -> i64) -> i64 =>\n",
        "    source(...{for key in arg_keys(Ps): 1})\n",
        "fn quantify<...Ps>(source: fn(...{Ps}) -> i64) -> i64\n",
        "    requires each key in arg_keys(Ps) { Ps[key] == i64 } =>\n",
        "    pass(source, 0)\n",
        "fn graph(input: i64) -> i64 => pass(fields, input)\n",
        "fn graph_spread(input: i64) -> i64 => spread(fields)\n",
        "fn graph_quantify(input: i64) -> i64 => quantify(fields)\n",
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    let instance = instance_with_keys(
        &checked,
        "pass",
        &[
            ("head", Type::Scalar(Scalar::I64)),
            ("tail", Type::Scalar(Scalar::I64)),
        ],
    );
    let mut increments = 0;
    walk_statements(&instance.statements, &mut |value| {
        increments += usize::from(matches!(value.kind, ExprKind::Literal(Value::Int(1))));
    });
    assert_eq!(increments, 2, "the standalone loop still unrolls");
    // The computed spread still defers to the instance's keys (FN-19),
    // which `check_instances` verified above by reporting nothing.
    let spread_body = body(&checked, "spread");
    let mut spread = 0;
    walk_statements(&spread_body.statements, &mut |value| {
        spread += usize::from(matches!(
            value.kind,
            ExprKind::Call {
                callee: hgl_analyser::hir::Callee::DeferredPackCall,
                ..
            }
        ));
    });
    assert_eq!(spread, 1, "the computed spread keeps its deferred call");
}

/// A pass over the pack is a body of its own: an outer `var` carries
/// across passes, as the reference range loop does.
#[test]
fn an_outer_var_carries_across_passes() {
    let checked = module(concat!(
        "fn fields(head: i64, tail: i64) -> i64 { when { return head + tail } }\n",
        "fn inspect<...Ps>(source: fn(...{Ps}) -> i64, input: i64) -> i64 {\n",
        "    var count = 0\n",
        "    for key in arg_keys(Ps) {\n",
        "        count += 1\n",
        "    }\n",
        "    return input + count\n",
        "}\n",
        "fn graph(input: i64) -> i64 => inspect(fields, input)\n",
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    let instance = instance_with_keys(
        &checked,
        "inspect",
        &[
            ("head", Type::Scalar(Scalar::I64)),
            ("tail", Type::Scalar(Scalar::I64)),
        ],
    );
    let Some(Stmt::Return {
        value: Some(sum), ..
    }) = instance.statements.last()
    else {
        panic!("the instance returns the sum");
    };
    // `count` is read after the loop, so the passes composed it.
    let mut reads = Vec::new();
    walk_statements(&[Stmt::Expr(sum.clone())], &mut |value| {
        if let ExprKind::Local(local) = value.kind {
            reads.push(instance.locals[local].name.clone());
        }
    });
    assert!(
        reads.iter().any(|name| name == "count"),
        "the return reads the carried var: {reads:?}",
    );
}

/// GEN-17a/b, CTRL-16: placement keeps the callback's keys through a
/// tuple-forwarding relay, including when a single marker gives one key.
#[test]
fn placed_tuple_forwarding_keeps_callback_keys() {
    let checked = check(&[(
        "m.hgl",
        r#"module m
const fn single(a: i64) -> i64 => a
const fn pair(a: i64, b: i64) -> i64 => a + b

const fn collect_pack_labels<...Ts>(rest: tuple<...Ts>, f: const fn(...{Ts}) -> i64) -> str {
    var out = ""
    for key in arg_keys(Ts) {
        if key == "a" { out += "first" }
        else if key == "b" { out += "second" }
    }
    return out
}

const fn relay<...Us>(rest: tuple<...Us>, f: const fn(...{Us}) -> i64) -> str
=> collect_pack_labels(rest, f)

test t {
    assert relay((1,), single) == "first"
    assert relay((1, 2), pair) == "firstsecond"
}
"#,
    )]);
    assert!(!checked.rejected, "{}", checked.report);
    let int = Type::Scalar(Scalar::I64);
    for keys in [
        vec![("a", int.clone())],
        vec![("a", int.clone()), ("b", int)],
    ] {
        instance_with_keys(&checked, "collect_pack_labels", &keys);
    }
}

/// GEN-7b.3, GEN-10, GEN-17: an arbitrary key exists in its own pass.
/// Its entry needs a stated operation or candidates for all types (#2687).
#[test]
fn a_key_loop_requires_the_operation_on_every_entry() {
    for suffix in ["", ", bool"] {
        for (condition, admitted) in [
            ("", false),
            ("requires each T in types(Ts) { shown(T) -> str }", true),
            (
                "requires each k in arg_keys(Ts) { shown(Ts[k]) -> str }",
                true,
            ),
            // An arbitrary key might be nonzero, so str remains possible.
            (
                "requires each k in arg_keys(Ts) { Ts[k] in {i64, str} && (k != 0 || Ts[k] != str) }",
                false,
            ),
            ("requires each T in types(Ts) { T in {i64} }", true),
            ("requires each T in types(Ts) { T in {i64, str} }", false),
            (
                "requires each T in types(Ts) { T in {i64, str} && T != str }",
                true,
            ),
            (
                "requires each T in types(Ts) { T in {str} && T != str }",
                false,
            ),
            (
                "requires each k in arg_keys(Ts) { Ts[k] in {i64, str} && Ts[k] != str }",
                true,
            ),
        ] {
            let checked = module(&format!(
                "operator shown<T>(value: T) -> str\n\
                 impl const fn shown(value: i64) -> str => \"i64\"\n\
                 const fn all<...Ts>(value: tuple<...Ts{suffix}>) -> str {condition} {{\n\
                     var out = \"\"\n\
                     for i in arg_keys(Ts) {{ out += shown(value[i]) }}\n\
                     return out\n}}\n"
            ));
            if admitted {
                assert!(
                    checked.judged().is_empty(),
                    "tuple<...Ts{suffix}> {condition}: {}",
                    checked.report
                );
            } else {
                assert_eq!(
                    checked.judged().len(),
                    1,
                    "tuple<...Ts{suffix}> {condition}: {}",
                    checked.report
                );
                assert!(
                    checked.judged()[0].starts_with("m.hgl:6:32 operator/operator.no_candidate"),
                    "{}",
                    checked.report
                );
            }
        }
    }
}

/// GEN-7b, GEN-17: only the selected key excludes str. A trial can
/// supply the compared position through a constant parameter (#2687).
#[test]
fn each_key_predicates_narrow_only_the_matching_position() {
    for (parameters, condition, index, admitted) in [
        ("...Ts{1:*}", "k != 0", 0, true),
        ("...Ts{2:*}", "k != 0", 1, false),
        ("const N: i64, ...Ts{1:*}", "k != N", 0, true),
        ("const N: i64, ...Ts{2:*}", "k != N", 1, false),
    ] {
        let bound = if parameters.starts_with("const") {
            "N in {0} && "
        } else {
            ""
        };
        let checked = module(&format!(
            "operator shown<T>(value: T) -> str\n\
             impl const fn shown(value: i64) -> str => \"i64\"\n\
             const fn show_at<{parameters}>(x: tuple<...Ts>) -> str\n\
             requires {bound}each k in arg_keys(Ts) {{ Ts[k] in {{i64, str}} && ({condition} || Ts[k] != str) }}\n\
             => shown(x[{index}])\n"
        ));
        checked.assert_operator_admission(admitted);
    }
}

/// GEN-17a.1, GEN-17b.2: Ps[0] names an integer key, but a tuple's
/// first position can hold a named entry of the same pack (#2687).
#[test]
fn a_reflected_pack_distinguishes_integer_keys_from_positions() {
    for (parameter, required, operand, admitted) in [
        ("a: Ps[FIRST]", "FIRST in arg_keys(Ps) && ", "a", true),
        ("a: tuple<...Ps>", "FIRST in arg_keys(Ps) && ", "a[0]", true),
        ("a: tuple<...Ps>", "", "a[0]", false),
    ] {
        let checked = module(&format!(
            "const FIRST: i64 = 0\n\
             operator shown<T>(value: T) -> str\n\
             impl const fn shown(value: i64) -> str => \"i64\"\n\
             const fn show_at<...Ps{{1:*}}>(f: const fn(...{{Ps}}) -> i64, {parameter}) -> str\n\
             requires {required}each k in arg_keys(Ps) {{ Ps[k] in {{i64, str}} && (k != 0 || Ps[k] != str) }}\n\
             => shown({operand})\n"
        ));
        checked.assert_operator_admission(admitted);
    }
}

/// GEN-17c, GEN-32: the unnamed argument supplies the guaranteed key
/// for the tuple entry whose type determines the operator (#2687).
#[test]
fn an_unnamed_argument_supplies_the_required_tuple_key() {
    module(
        r#"
const FIRST: i64 = 0
operator shown<T>(value: T) -> str
impl const fn shown(value: i64) -> str => "i64"
const fn first<...Ps{1:*}>(a: tuple<...Ps>, entries: ...{Ps}) -> str
    requires FIRST in arg_keys(Ps) && each k in arg_keys(Ps) {
        Ps[k] in {i64, str} && (k != 0 || Ps[k] != str)
    } => shown(a[0])
test example { assert first((10,), 20) == "i64" }
"#,
    )
    .assert_operator_admission(true);
}

/// FN-19a: the instance must contain exactly one call to `one`,
/// with the expected number of arguments after filtering.
fn assert_one_arguments(
    checked: &Checked,
    instance: &hgl_analyser::hir::Body,
    count: usize,
    guard: &str,
) {
    let one = declared(checked, "one");
    let mut given = Vec::new();
    walk_statements(&instance.statements, &mut |value| {
        if let ExprKind::Call {
            callee, arguments, ..
        } = &value.kind
            && callee.declaration() == Some(one)
        {
            given.push(arguments.len());
        }
    });
    assert_eq!(given, [count], "{guard}");
}

/// FN-1, FN-19a.3, UNIT-8: the typed guard reads d from the instance
/// and floor from the omitted parameter's default, including in the
/// arm chosen by a type query (CTRL-16, TYPE-18).
#[test]
fn a_guard_call_uses_its_omitted_default() {
    for guard in [
        "pos(d)",
        "(if type(xs[k]) == type(1) { pos(d) } else { false })",
    ] {
        for (d, count) in [(1, 1), (0, 0)] {
            let checked = module(&format!(
                r#"const fn one(a: i64 = 7) -> i64 => a
const fn pos(n: i64, floor: i64 = 0) -> bool => n > floor
const fn g<...Ts>(const d: i64, xs: ...{{Ts}}) -> i64 =>
    one(...{{for k in arg_keys(Ts): if {guard} {{ xs[k] }}}})
const fn use_g() -> i64 => g({d}, a: 1)
"#
            ));
            assert!(
                checked.findings.is_empty(),
                "{guard}, d = {d}\n{}",
                checked.report
            );
            let instance = instance_with_keys(&checked, "g", &[("a", Type::Scalar(Scalar::I64))]);
            assert_one_arguments(&checked, &instance, count, guard);
        }
    }
}

/// FN-19a, TYPE-1, TYPE-4, TYPE-8, EXPR-9: two struct keys with
/// boxed fields can coincide only after the guard receives its inputs.
#[test]
fn a_pack_guard_counts_distinct_struct_keys() {
    for (d, count) in [(1, 0), (2, 1)] {
        let checked = module(&format!(
            r#"struct Wrapped {{ item: any }}
const fn entries(a: any, b: any) -> dict<Wrapped, i64> =>
    {{Wrapped(item: a): 1, Wrapped(item: b): 2}}
const fn one(a: i64 = 7) -> i64 => a
const fn g<...Ts>(const d: i64, xs: ...{{Ts}}) -> i64 =>
    one(...{{for k in arg_keys(Ts): if len(entries(d, 1)) == 2 {{ xs[k] }}}})
const fn use_g() -> i64 => g({d}, a: 1)
"#
        ));
        assert!(checked.findings.is_empty(), "d = {d}\n{}", checked.report);
        let instance = instance_with_keys(&checked, "g", &[("a", Type::Scalar(Scalar::I64))]);
        assert_one_arguments(&checked, &instance, count, "len(entries(d, 1)) == 2");
    }
}

/// FN-17, FN-18, UNIT-8, FN-19a: by(5) supplies x and leaves limit
/// at 10. Swapping the ordinary and configuration slots reverses both outcomes.
#[test]
fn a_guard_callback_skips_configuration_slots() {
    for (argument, count) in [(5, 1), (25, 0)] {
        let checked = module(&format!(
            r#"const fn one(a: i64 = 7) -> i64 => a
const fn below{{limit: i64 = 10}}(x: i64 = 20) -> bool => x < limit
const fn apply(by: const fn(i64) -> bool) -> bool => by({argument})
const fn g<...Ts>(xs: ...{{Ts}}) -> i64 =>
    one(...{{for k in arg_keys(Ts): if apply(below) {{ xs[k] }}}})
const fn use_g() -> i64 => g(a: 1)
"#
        ));
        assert!(
            checked.findings.is_empty(),
            "by({argument})\n{}",
            checked.report
        );
        let instance = instance_with_keys(&checked, "g", &[("a", Type::Scalar(Scalar::I64))]);
        assert_one_arguments(&checked, &instance, count, "apply(below)");
    }
}

/// CTRL-16, FN-19: a guard written as an `if` reads the arm its key selects,
/// and the instance expands the spread, whatever the other arm reads.
#[test]
fn a_guard_that_is_an_if_expands_its_spread() {
    for guard in [
        r#"if k == "a" { c > 0 } else { true }"#,
        r#"if k == "a" { c > 0 } else { 1 > 0 }"#,
        r#"if k == "b" { true }"#,
        // TYPE-18: the integer entry skips the runtime arm.
        r#"if type(xs[k]) == type("") { c > 0 } else { true }"#,
        r#"if !(if k == "a" { true } else { true }) { c > 0 } else { true }"#,
    ] {
        let checked = module(&format!(
            "const fn one(b: i64 = 7) -> i64 => b\n\
             const fn g<...Ts>(c: i64, xs: ...{{Ts}}) -> i64 =>\n\
                 one(...{{for k in arg_keys(Ts): if ({guard}) {{ 1 }}}})\n\
             const fn use_g(c: i64) -> i64 => g(c, b: 1)\n"
        ));
        assert!(checked.findings.is_empty(), "{guard}\n{}", checked.report);
        let instance = instance_with_keys(&checked, "g", &[("b", Type::Scalar(Scalar::I64))]);
        assert_one_arguments(&checked, &instance, 1, guard);
    }
}

/// FN-19a.3, CTRL-16, TYPE-18: the string entry selects the runtime arm.
/// The probe must still know the query's answer when it checks that read.
#[test]
fn a_type_query_selects_a_runtime_pack_guard() {
    let checked = module(
        r#"const fn one(b: i64 = 7) -> i64 => b
const fn g<...Ts>(runtime: bool, xs: ...{Ts}) -> i64 =>
    one(...{for k in arg_keys(Ts): if (if type(xs[k]) == type("") { runtime } else { true }) { 1 }})
const fn use_g(runtime: bool) -> i64 => g(runtime, b: "text")
"#,
    );
    let [finding] = checked.findings.as_slice() else {
        panic!("{}", checked.report);
    };
    assert_eq!(finding.code, "type/type.mismatch");
    assert_eq!(
        finding.message,
        "a pack loop condition must be a constant bool"
    );
}

/// FN-19a.3, FN-1: a guard that reads a runtime binding in any part is no
/// constant: an entry of a literal, a statement of a block, a `switch` or
/// the body of an anonymous function it calls. Where the arguments of that
/// call select the arm that is read, the instance refuses it (GEN-7), as "a
/// constant bool".
#[test]
fn a_guard_that_reads_a_runtime_binding_in_any_part_is_refused() {
    let mut wrong = Vec::new();
    for guard in [
        "[c > 0][0]",
        "(c > 0, true)[0]",
        "(true, c > 0)[0]",
        "[xs[k] > 0][0]",
        "({ let q = c > 0\n        true })",
        "({ var q = true\n        q = c > 0\n        true })",
        "({ var q = [true, false]\n        q[c] = false\n        true })",
        "({ var q = [[true], [false]]\n        q[c][0] = false\n        true })",
        "({ for i in 0..<c { }\n        true })",
        "({ switch c { default: true } })",
        "(fn() -> bool => c > 0)()",
        "(fn(a: bool) -> bool => if a { c > 0 } else { true })(true)",
        "(fn(a: bool) -> bool => if a { true } else { c > 0 })(false)",
        "(fn(a: i64, b: i64) -> bool => if a > b { c > 0 } else { true })(b: 1, a: 2)",
        "(fn(a: bool) -> bool => if a { c > 0 } else { c < 0 })(pos(1))",
        "(s is Round)",
        "((s as Round) != null)",
    ] {
        let checked = module(&format!(
            "abstract struct Shape {{ v: i64 }}\n\
             struct Round : Shape {{ r: i64 }}\n\
             const fn one(b: i64 = 7) -> i64 => b\n\
             const fn pos(n: i64) -> bool => n > 0\n\
             const fn g<...Ts>(c: i64, s: Shape, xs: ...{{Ts}}) -> i64 =>\n\
                 one(...{{for k in arg_keys(Ts): if {guard} {{ 1 }}}})\n\
             const fn use_g(c: i64, s: Shape) -> i64 => g(c, s, b: 1)\n"
        ));
        let refused: Vec<_> = (checked.findings.iter())
            .filter(|finding| finding.code == "type/type.mismatch")
            .collect();
        let once = matches!(refused.as_slice(), [finding]
            if ["constant", "a constant bool"]
                .iter()
                .any(|what| finding.message == format!("a pack loop condition must be {what}")));
        if !once {
            wrong.push(format!("{guard}\n{}", checked.report));
        }
    }
    // Every guard is tried, so that one run names each that is wrong.
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// CTRL-16, FN-19a.3: a runtime key of a membership test is refused once, at
/// the key.
#[test]
fn a_guard_that_tests_a_runtime_key_is_refused_at_the_key() {
    let checked = module(concat!(
        "const fn one(b: i64 = 7) -> i64 => b\n",
        "const fn g<...Ts>(c: str, xs: ...{Ts}) -> i64 =>\n",
        "    one(...{for k in arg_keys(Ts): if (c in arg_keys(Ts)) { 1 }})\n",
        "const fn use_g(c: str) -> i64 => g(c, b: 1)\n",
    ));
    let [finding] = checked.findings.as_slice() else {
        panic!("{}", checked.report);
    };
    assert_eq!(finding.code, "type/type.mismatch");
    assert_eq!(finding.primary, "c");
}

/// FN-1, FN-19a.3: a constant expression can call a value function and read
/// a `const` parameter, so neither is refused as a runtime read.
#[test]
fn a_guard_of_constants_is_not_a_runtime_read() {
    for guard in [
        "pos(1)",
        "pos(d)",
        "[d > 0][0]",
        "(fn(a: i64) -> bool => a > 0)(1)",
        "(fn(a: bool) -> bool => if a { d > 0 } else { d < 0 })(pos(1))",
    ] {
        let checked = module(&format!(
            "const fn one(b: i64 = 7) -> i64 => b\n\
             const fn pos(n: i64) -> bool => n > 0\n\
             const fn g<...Ts>(const d: i64, xs: ...{{Ts}}) -> i64 =>\n\
                 one(...{{for k in arg_keys(Ts): if {guard} {{ 1 }}}})\n\
             const fn use_g() -> i64 => g(1, b: 1)\n"
        ));
        assert!(checked.findings.is_empty(), "{guard}\n{}", checked.report);
    }
}

/// FN-1, FN-19a.2–3, CTRL-16: a selected entry is checked against the
/// receiving parameter. A false guard omits it and leaves the default.
#[test]
fn computed_guards_select_or_omit_the_bad_entry() {
    for (guard, selected) in [
        ("pos(1)", true),
        ("pos(0)", false),
        ("pos(N)", true),
        ("[true][0]", true),
        ("[false][0]", false),
        ("(true, false)[0]", true),
        ("(true, false)[1]", false),
        ("({ true })", true),
        ("({ false })", false),
        (r#"[k == "a"][0]"#, true),
        ("len([1]) > 0", true),
        ("d > 0", true),
        ("d < 0", false),
        ("pos(d)", true),
        // CTRL-16, TYPE-18: the chosen call still checks the bad entry.
        (
            "(if type(xs[k]) == type(1) { pos(d) } else { false })",
            true,
        ),
        ("[d > 0][0]", true),
    ] {
        let checked = module(&format!(
            r#"const fn one(a: i64 = 7) -> i64 => a
const fn pos(n: i64) -> bool => n > 0
const fn g<const N: i64, ...Ts>(const d: i64, xs: ...{{Ts}}) -> i64 =>
    one(...{{for k in arg_keys(Ts): if {guard} {{ "s" }}}})
const fn use_g() -> i64 => g<1>(1, a: 1)
"#
        ));
        if selected {
            let [finding] = checked.findings.as_slice() else {
                panic!("{guard}\n{}", checked.report);
            };
            assert_eq!(finding.code, "type/type.mismatch", "{}", checked.report);
            assert!(
                !finding.message.contains("pack loop condition"),
                "{}",
                checked.report
            );
        } else {
            assert!(checked.findings.is_empty(), "{}", checked.report);
        }
    }
}

/// FN-19a, CTRL-16: even an empty result must expand the call. A deferred
/// spread would leave no call to inspect in the instance.
#[test]
fn a_computed_guard_filters_each_key_of_a_bound_pack() {
    for (guard, count) in [("pos(0)", 0), (r#"[k == "a"][0]"#, 1)] {
        let checked = module(&format!(
            r#"const fn one(a: i64 = 7) -> i64 => a
const fn pos(n: i64) -> bool => n > 0
const fn g<...Ts>(xs: ...{{Ts}}) -> i64 {{
    let kept = {{for k in arg_keys(Ts): if {guard} {{ xs[k] }}}}
    return one(...kept)
}}
const fn use_g() -> i64 => g(a: 1, b: 2)
"#
        ));
        assert!(checked.findings.is_empty(), "{guard}\n{}", checked.report);
        let i64_type = Type::Scalar(Scalar::I64);
        let instance =
            instance_with_keys(&checked, "g", &[("a", i64_type.clone()), ("b", i64_type)]);
        assert_one_arguments(&checked, &instance, count, guard);
    }
}
