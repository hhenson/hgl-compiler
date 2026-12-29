//! Checks packs read through a callback's signature: computed spreads,
//! written member types and what a `requires` proves about them.

use super::{argument, hgl_in, scratch, text, write};

/// GEN-7, GEN-10 and GEN-17: evidence that leaves a member's type unknown
/// does not prove the callee's requirement at the declaration.
#[test]
fn an_unproved_reflected_type_rejects_at_the_declaration() {
    let root = scratch("unproved-reflected-type");
    let cases = [
        (
            "existential",
            concat!(
                "const fn choose<...Ps>(f: const fn(...{Ps}) -> i64, item: Ps[key]) -> Ps[key]\n",
                "    requires any arg in arg_keys(Ps) { Ps[arg] == i64 } => exact<Ps[key]>(item)\n",
            ),
        ),
        (
            "cross_pack",
            concat!(
                "const fn choose<...Ps, ...Qs>(f: const fn(...{Ps}) -> i64, g: const fn(...{Qs}) -> i64,\n",
                "    item: Ps[key]) -> Ps[key]\n",
                "    requires each arg in arg_keys(Ps) { Ps[arg] == Qs[arg] } => exact<Ps[key]>(item)\n",
            ),
        ),
        (
            "inequality",
            concat!(
                "const fn choose<...Ps>(f: const fn(...{Ps}) -> i64, item: Ps[key]) -> Ps[key]\n",
                "    requires Ps[key] != str => exact<Ps[key]>(item)\n",
            ),
        ),
        (
            "disjunction",
            concat!(
                "const fn choose<...Ps>(f: const fn(...{Ps}) -> i64, item: Ps[key]) -> Ps[key]\n",
                "    requires (each arg in arg_keys(Ps) { Ps[arg] == i64 }) || Ps[key] == str\n",
                "    => exact<Ps[key]>(item)\n",
            ),
        ),
        (
            "two_members",
            concat!(
                "const other: str = \"other\"\n",
                "const fn choose<...Ps>(f: const fn(...{Ps}) -> i64, item: Ps[key]) -> Ps[key]\n",
                "    requires Ps[key] == Ps[other] => exact<Ps[key]>(item)\n",
            ),
        ),
    ];
    for (name, body) in cases {
        let file = write(
            &root,
            &format!("{name}.hgl"),
            &format!(
                "module {name}\nconst key: str = \"item\"\n\
                 const fn exact<T>(value: T) -> T requires T == i64 => value\n{body}"
            ),
        );
        let checked = hgl_in(&["check", &file], &[], &[]);
        let stderr = text(&checked.stderr);
        assert_eq!(checked.status.code(), Some(1), "{name}: {stderr}");
        assert!(
            stderr.contains("error[constraint/requires.unmet]")
                && stderr.contains("the `requires` of `exact` is not known to hold")
                && stderr.matches("error[").count() == 1,
            "{name}: {stderr}"
        );
    }
}

/// GEN-3 and GEN-7: a finite membership that admits a failing type
/// rejects the call before the caller's concrete instance is checked.
#[test]
fn an_insufficient_reflected_membership_rejects_at_the_declaration() {
    let root = scratch("unread-reflected-membership");
    let file = write(
        &root,
        "m.hgl",
        concat!(
            "module m\n",
            "const item_key: str = \"item\"\n",
            "const fn words(item: str) -> i64 => 0\n",
            "const fn twice<T>(x: T) -> T requires T in {i64, f64} => x + x\n",
            "const fn call<...Ps>(f: const fn(...{Ps}) -> i64, a: Ps[item_key]) -> Ps[item_key]\n",
            "    requires Ps[item_key] in {i64, str} => twice<Ps[item_key]>(a)\n",
            "test t { assert call(words, \"s\") == \"ss\" }\n",
        ),
    );
    let checked = hgl_in(&["check", &file], &[], &[]);
    let stderr = text(&checked.stderr);
    assert_eq!(checked.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.contains("error[constraint/requires.unmet]")
            && stderr.contains("the `requires` of `twice` does not hold for this call")
            && stderr.matches("error[").count() == 1,
        "{stderr}"
    );
}

/// GEN-16 and ERR-15: a requirement's result arrow is taken as written,
/// so a call whose requirement a candidate meets only by an implicit
/// result or nullable read rejects at the call (`requires.unmet`),
/// instead of emitting an instance with no read (hgl_spec#306).
#[test]
fn a_requirement_s_result_arrow_is_taken_as_written() {
    let root = scratch("requirement-result-arrow");
    let file = write(
        &root,
        "m.hgl",
        concat!(
            "module m\n",
            "operator parse<R, T>(value: T) -> R\n",
            "impl const fn parse(value: str) -> result<i64, error> => convert<i64>(value)\n",
            "operator find<R, T>(value: T) -> R\n",
            "impl const fn find(value: str) -> i64? => null\n",
            "const fn via_parse<T>(x: T) -> i64 requires parse(T) -> i64 => parse<i64>(x)\n",
            "const fn via_find<T>(x: T) -> i64 requires find(T) -> i64 => find<i64>(x)\n",
            "const fn calls() {\n",
            "    let a = via_parse(\"7\")\n",
            "    let b = via_find(\"x\")\n",
            "}\n",
        ),
    );
    let checked = hgl_in(&["check", &file], &[], &[]);
    let stderr = text(&checked.stderr);
    assert_eq!(checked.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.matches("error[constraint/requires.unmet]").count() == 2
            && stderr.contains("the `requires` of `via_parse` does not hold for this call")
            && stderr.contains("the `requires` of `via_find` does not hold for this call")
            && stderr.matches("error[").count() == 2,
        "{stderr}"
    );
}

/// FN-19 and GEN-17: a computed spread emits its selected entries.
/// A function inside an entry can capture its iteration key (FN-14).
#[test]
fn a_computed_pack_spread_emits_selected_key_captures() {
    let root = scratch("computed-pack-spread");
    let file = write(
        &root,
        "m.hgl",
        concat!(
            "module m\n",
            "const fn identity(x: i64) -> i64 => x\n",
            "const fn named(unused: i64) -> i64 => unused\n",
            "const fn apply(f: const fn() -> i64) -> i64 => f()\n",
            "const fn forward<...Ps, ...As>(f: const fn(...{Ps}) -> i64, args: ...{As for f}) -> i64 =>\n",
            "    f(...{for key in arg_keys(Ps):\n",
            "        if key == \"unused\" { apply(fn() => if key == \"unused\" { 0 } else { 1 }) }\n",
            "        else if key in arg_keys(As) { args[key] }})\n",
            "test example {\n",
            "    assert forward(identity, 3) == 3\n",
            "    assert forward(named, unused: 3) == 0\n",
            "}\n",
        ),
    );
    let checked = hgl_in(&["check", &file], &[], &[]);
    assert_eq!(checked.status.code(), Some(0), "{}", text(&checked.stderr));
    let out = root.join("out");
    let emitted = hgl_in(
        &[
            "emit",
            &file,
            "--target",
            "hgraph",
            "--out",
            &argument(&out),
        ],
        &[],
        &[],
    );
    assert_eq!(emitted.status.code(), Some(0), "{}", text(&emitted.stderr));
}

/// GEN-17 and FN-19: the keys in a computed spread are those of a type pack.
#[test]
fn a_computed_pack_spread_reports_a_value_pack_used_as_a_type_pack() {
    let root = scratch("computed-spread-value-pack");
    let file = write(
        &root,
        "m.hgl",
        concat!(
            "module m\n",
            "const fn pair(a: i64, b: i64) -> i64 => a + b\n",
            "const fn forward(items: ...i64{2}) -> i64 =>\n",
            "    pair(...{for key in arg_keys(items): items[key]})\n",
        ),
    );
    let checked = hgl_in(&["check", &file], &[], &[]);
    let stderr = text(&checked.stderr);
    assert_eq!(checked.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.contains("error[type/type.mismatch]")
            && stderr.contains("`arg_keys` needs a type pack, and `items` is not one"),
        "{stderr}"
    );
}

/// GEN-17 and FN-19: a written member type in a deferred entry keeps its
/// type reading in calls, nested types and binding or parameter annotations.
#[test]
fn a_computed_pack_spread_preserves_written_pack_member_types() {
    let root = scratch("computed-pack-entry-types");
    let file = write(
        &root,
        "m.hgl",
        concat!(
            "module m\n",
            "const fn exact<T>(value: T) -> T => value\n",
            "const fn apply<T>(f: const fn(T) -> T, value: T) -> T => f(value)\n",
            "operator pick_value<T>(value: T) -> T\n",
            "impl const fn pick_value<T>(value: T) -> T => value\n",
            "const fn forward<...Ps, ...As>(f: const fn(...{Ps}) -> i64, args: ...{As for f}) -> i64 =>\n",
            "    f(...{for key in arg_keys(Ps): {\n",
            "        let value: Ps[key] = args[key]\n",
            "        let values: list<Ps[key]> = [value]\n",
            "        let picked = pick_value<Ps[key]>(value)\n",
            "        apply<Ps[key]>(fn(item: Ps[key]) => item, exact<Ps[key]>(picked))\n",
            "    }})\n",
        ),
    );
    let checked = hgl_in(&["check", &file], &[], &[]);
    assert_eq!(checked.status.code(), Some(0), "{}", text(&checked.stderr));
}

/// CTRL-16 and FN-19: a constant range's pass gives the computed entry
/// a compile-time name in both a graph statement and a list comprehension.
#[test]
fn a_computed_pack_spread_can_read_a_graph_range_binding_in_a_guard() {
    let root = scratch("computed-pack-graph-range-guard");
    let file = write(
        &root,
        "m.hgl",
        concat!(
            "module m\n",
            "fn looped<...Ps, ...As>(f: const fn(...{Ps}) -> f64, args: ...{As for f}) -> f64 {\n",
            "    var out = 0.0\n",
            "    for i in 0..<2 {\n",
            "        out = f(...{for key in arg_keys(Ps): if i == 0 { args[key] } else { 1.0 }})\n",
            "    }\n",
            "    return out\n",
            "}\n",
            "fn nested<...Ps, ...As>(f: const fn(...{Ps}) -> f64, args: ...{As for f}) -> f64 {\n",
            "    var out = 0.0\n",
            "    for i in 0..<2 {\n",
            "        for j in 0..<(i + 1) {\n",
            "            out = f(...{for key in arg_keys(Ps): if j == 0 { args[key] } else { 1.0 }})\n",
            "        }\n",
            "    }\n",
            "    return out\n",
            "}\n",
            "fn listed<...Ps, ...As>(f: const fn(...{Ps}) -> f64, args: ...{As for f}) -> list<f64, 2> =>\n",
            "    [for i in 0..<2: f(...{for key in arg_keys(Ps): if i == 0 { args[key] } else { 1.0 }})]\n",
        ),
    );
    let checked = hgl_in(&["check", &file], &[], &[]);
    assert_eq!(checked.status.code(), Some(0), "{}", text(&checked.stderr));
}

/// FN-17, FN-19 and GEN-17: an entry recognizes the same direct
/// callback operands and written member types as an ordinary expression.
#[test]
fn computed_pack_entries_preserve_call_operands_and_type_places() {
    let cases = [
        ("positional_callback", "apply(1, cb)", true),
        ("named_callback", "apply(x: 1, cb: cb)", true),
        ("braced_callback", "apply{cb: cb}(1)", true),
        ("callback_callee", "(cb)(1)", true),
        ("callback_in_list", "{ let stored = [cb]\n 1 }", false),
        (
            "callback_called_in_lambda",
            "apply(1, fn(v) => cb(v))",
            true,
        ),
        ("callback_read_in_lambda", "apply(1, fn(v) => cb)", false),
        ("callback_forwarded_twice", "relay{cb: cb}(1)", true),
        (
            "member_annotation",
            "{ let value: Ps[key] = args[key]\n 1 }",
            true,
        ),
        (
            "member_argument",
            "{ let value = exact<Ps[key]>(args[key])\n 1 }",
            true,
        ),
        (
            "nested_member_argument",
            "{ let values = exact<list<Ps[key]>>([])\n 1 }",
            true,
        ),
        (
            "lambda_member_annotation",
            "apply_typed<Ps[key]>(args[key], fn(v: Ps[key]) => 1)",
            true,
        ),
    ];
    for (name, expression, valid) in cases {
        for in_entry in [false, true] {
            let root = scratch(&format!("computed-pack-{name}-{in_entry}"));
            let (generics, expression) = if in_entry {
                (
                    "...Ps, ...As",
                    format!("shape(...{{for key in arg_keys(Ps): {expression}}})"),
                )
            } else {
                ("...Ps, ...As, const key: str", expression.to_string())
            };
            let file = write(
                &root,
                "m.hgl",
                &format!(
                    "module m\n\
                     const fn apply(x: i64, cb: const fn(i64) -> i64) -> i64 => cb(x)\n\
                     const fn relay(x: i64, cb: const fn(i64) -> i64) -> i64 => apply{{cb: cb}}(x)\n\
                     const fn exact<T>(value: T) -> T => value\n\
                     const fn apply_typed<T>(value: T, cb: const fn(T) -> i64) -> i64 => cb(value)\n\
                     const fn compare<{generics}>(cb: const fn(i64) -> i64,\n\
                         shape: const fn(...{{Ps}}) -> i64, args: ...{{As for shape}}) -> i64 => {expression}\n"
                ),
            );
            let checked = hgl_in(&["check", &file], &[], &[]);
            let stderr = text(&checked.stderr);
            assert_eq!(
                checked.status.code(),
                Some(i32::from(!valid)),
                "{name} in entry {in_entry}: {stderr}"
            );
            if !valid {
                assert!(
                    stderr.contains("error[type/function.value]"),
                    "{name} in entry {in_entry}: {stderr}"
                );
            }
        }
    }
}

/// FN-19, FN-17 and EXPR-3: invalid places, iterables and declaration-bound
/// reads are diagnosed without unrolling the computed pack.
#[test]
fn a_computed_pack_spread_rejects_invalid_declaration_uses() {
    let cases = [
        (
            "pair(item: {for k in arg_keys(Ps): 1}, other: 2)",
            "type/type.mismatch",
            "a pack loop must be bound",
        ),
        (
            "{ let xs = [({for k in arg_keys(Ps): 1})]\n return 1 }",
            "type/type.mismatch",
            "a pack loop must be bound",
        ),
        (
            "f(...{for k in arg_keys(Ps): {for j in arg_keys(Ps): 1}})",
            "type/type.mismatch",
            "a pack loop must be bound",
        ),
        (
            "f(...{for k in arg_keys(Ps): Ps})",
            "type/type.mismatch",
            "is a type pack and cannot be read as a value",
        ),
        (
            "f(...{for k in arg_keys(Ps): Ps[k]})",
            "type/type.mismatch",
            "is a type pack and cannot be read as a value",
        ),
        (
            "f(...{for k in arg_keys(Ps): f})",
            "type/function.value",
            "a function parameter can be invoked or passed",
        ),
        (
            "f(...{for k in arg_keys(Ps): { k = \"x\"\n 1 }})",
            "name/binding.immutable",
            "is a pack key and cannot be assigned",
        ),
        (
            "f(...{for k in arg_keys(Ps): if b { 1 } else { 2 }})",
            "type/type.mismatch",
            "a pack loop condition must be constant",
        ),
        (
            "{ let flag = x > 1\n return f(...{for k in arg_keys(Ps): if flag { 1 } else { 2 }}) }",
            "type/type.mismatch",
            "a pack loop condition must be constant",
        ),
        (
            "{ var t = 0\n for i in [1, 2] { t += f(...{for k in arg_keys(Ps): if i == 1 { 1 } else { 2 }}) }\n return t }",
            "type/type.mismatch",
            "a pack loop condition must be constant",
        ),
        (
            "f(...{for k in arg_keys(Ps): if false { 1 } else if k in arg_keys(Ps) && b { 2 }})",
            "type/type.mismatch",
            "a pack loop condition must be constant",
        ),
        (
            "f(...{for i in 0..<3: i})",
            "type/type.mismatch",
            "a pack loop needs `arg_keys` of a type pack",
        ),
        (
            "f(...{for i in [1, 2]: i})",
            "type/type.mismatch",
            "a pack loop needs `arg_keys` of a type pack",
        ),
    ];
    let guards = [
        (
            "const fn",
            "one(...{for k in arg_keys(Ts): if pos(c) { 1 }})",
        ),
        (
            "const fn",
            "one(...{for k in arg_keys(Ts): if flag.on { 1 }})",
        ),
        (
            "const fn",
            "one(...{for k in arg_keys(Ts): if (if c > 0 { true } else { false }) { 1 }})",
        ),
        (
            "const fn",
            "{ let p = {for k in arg_keys(Ts): if flag.on { 1 }}\n return one(...p) }",
        ),
        (
            "const fn",
            "{ let p = {for k in arg_keys(Ts): if xs[k] > 0 { 1 }}\n return one(...p) }",
        ),
        ("fn", "one(...{for k in arg_keys(Ts): if xs[k] > 0 { 1 }})"),
    ];
    let cases = cases
        .into_iter()
        .map(|(entry, code, message)| {
            (
                "const fn g<...Ps>(f: const fn(...{Ps}) -> i64, b: bool, x: i64) -> i64"
                    .to_string(),
                entry,
                code,
                message,
            )
        })
        .chain(guards.into_iter().map(|(role, entry)| {
            (
                format!("{role} g<...Ts>(c: i64, flag: Flag, xs: ...{{Ts}}) -> i64"),
                entry,
                "type/type.mismatch",
                "a pack loop condition must be constant",
            )
        }));
    for (index, (signature, entry, code, message)) in cases.enumerate() {
        let root = scratch(&format!("computed-pack-rejection-{index}"));
        let body = if entry.starts_with('{') { "" } else { "=> " };
        let file = write(
            &root,
            "m.hgl",
            &format!(
                "module m\n\
                 struct Flag {{ on: bool }}\n\
                 const fn one(a: i64 = 7) -> i64 => a\n\
                 const fn pos(n: i64) -> bool => n > 0\n\
                 const fn pair(item: i64, other: i64) -> i64 => item + other\n\
                 {signature} {body}{entry}\n"
            ),
        );
        let checked = hgl_in(&["check", &file], &[], &[]);
        let stderr = text(&checked.stderr);
        assert_eq!(checked.status.code(), Some(1), "{entry}\n{stderr}");
        assert!(
            stderr.contains(&format!("error[{code}]")) && stderr.contains(message),
            "{entry}\n{stderr}",
        );
    }
}

/// CTRL-16 and FN-19: a concrete key selects the nested guard's arm.
#[test]
fn a_computed_pack_checks_only_the_selected_arm_of_a_nested_guard() {
    let direct = r#"if k == "a" { c > 0 } else { true }"#;
    let cases = [
        ("a", direct, false),
        ("b", direct, true),
        ("b", r#"if k == "b" { true }"#, true),
        (
            "a",
            r#"if !(if k == "a" { false } else { false }) { c > 0 } else { false }"#,
            false,
        ),
        (
            "b",
            r#"if !(if k == "a" { true } else { true }) { c > 0 } else { true }"#,
            true,
        ),
    ];
    for (index, (key, guard, valid)) in cases.into_iter().enumerate() {
        let root = scratch(&format!("computed-pack-nested-guard-{index}"));
        let file = write(
            &root,
            "m.hgl",
            &format!(
                "module m\n\
                 const fn one(b: i64 = 7) -> i64 => b\n\
                 const fn g<...Ts>(c: i64, xs: ...{{Ts}}) -> i64 =>\n\
                     one(...{{for k in arg_keys(Ts): if ({guard}) {{ 1 }}}})\n\
                 const fn use_g(c: i64) -> i64 => g(c, {key}: 1)\n\
                 test selected {{ assert use_g(0) == 1 }}\n"
            ),
        );
        let checked = hgl_in(&["check", &file], &[], &[]);
        let stderr = text(&checked.stderr);
        assert_eq!(checked.status.code(), Some(i32::from(!valid)), "{stderr}");
        if valid {
            let out = root.join("out");
            let emitted = hgl_in(
                &[
                    "emit",
                    &file,
                    "--target",
                    "hgraph",
                    "--out",
                    &argument(&out),
                ],
                &[],
                &[],
            );
            assert_eq!(emitted.status.code(), Some(0), "{}", text(&emitted.stderr));
        } else {
            assert!(
                stderr.contains("error[type/type.mismatch]")
                    && stderr.contains("a pack loop condition must be a constant bool"),
                "{stderr}",
            );
        }
    }
}
