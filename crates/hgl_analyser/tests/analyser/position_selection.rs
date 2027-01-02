//! Core's private `at_position` selection (MAP-2, FN-17; hgl_core#322,
//! hgl_spec#406). Core's fixed-size `map` bodies give each child
//! `at_position<Ps[arg]>(args[arg], i)`: the argument whole where its
//! type is the matched parameter's, its entry at `i` where it is a
//! `list<P, N>`. The compiler selects it, keyed to core's private
//! declaration, so a whole function argument reaches the function
//! parameter it is matched to. A program's own `at_position` is an
//! ordinary operator.
//!
//! A finding is written `file:line:column category/code rule`.

use crate::common;

use common::{Checked, check, locals, module};

/// No lines.
const NONE: [&str; 0] = [];

/// The callbacks the `map` tests share: `added` takes two values,
/// `stepped` a value and a temporal function, `valued` a value and a
/// value function.
const CALLBACKS: &str = concat!(
    "fn added(member: i64, step: i64) -> i64 => member + step\n",
    "fn stepped(member: i64, step: fn(i64) -> i64) -> i64 => step(member)\n",
    "const fn valued(member: i64, step: const fn(i64) -> i64) -> i64 => step(member)\n",
    "const fn twice(x: i64) -> i64 => x * 2\n",
    "const fn halve(x: f64) -> f64 => x / 2.0\n",
    "fn later(x: i64) -> i64 => x * 3\n",
);

/// The callbacks above, then `text`. `text` starts on line 8.
fn with_callbacks(text: &str) -> Checked {
    module(&format!("{CALLBACKS}{text}"))
}

/// MAP-2: over lists of one fixed size, an argument of the parameter's
/// type is given whole to every child, and a `list<P, N>` gives each
/// child its entry. Both through core's selection, which now selects no
/// candidate of `at_position`.
#[test]
fn whole_values_and_split_entries_are_selected() {
    let checked = with_callbacks(concat!(
        "fn whole(items: list<i64, 3>) -> list<i64, 3> => map(added, items, 5)\n",
        "fn split(items: list<i64, 3>, steps: list<i64, 3>) -> list<i64, 3> => map(added, items, steps)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// MAP-2, MAP-7, FN-1: a whole ordinary argument reaches the const
/// parameter in each fixed-position call. A connection still rejects (FN-3).
#[test]
fn whole_constant_inputs_keep_their_category() {
    const SOURCE: &str = concat!(
        "fn save(value: i64, const tag: str) -> i64 { when { return value } }\n",
        "fn all(values: list<i64, 2>) -> list<i64, 2> => map(save, values, \"mine\")\n",
        "fn named(values: list<i64, 2>, const tag: str) -> list<i64, 2> => map(save, values, tag: tag)\n",
    );
    let accepted = module(SOURCE);
    assert_eq!(accepted.summary(), NONE, "{}", accepted.report);

    let rejected = module(&format!(
        "{SOURCE}fn live(values: list<i64, 2>, tag: str) -> list<i64, 2> => map(save, values, tag)\n"
    ));
    let findings = rejected.summary();
    assert!(!findings.is_empty(), "{}", rejected.report);
    assert!(
        findings
            .iter()
            .all(|finding| finding.starts_with("m.hgl:5:")
                && finding.ends_with("phase/connection.as_constant FN-3")),
        "{}",
        rejected.report,
    );
}

/// MAP-7, FN-1, UNIT-13: distinct patterns make distinct callback instances
/// even when the types of the arguments passed to map are the same.
#[test]
fn whole_constants_supply_child_specialization() {
    let checked = module(concat!(
        "fn render(value: i64, const pattern: str) -> str { when { return format(pattern, value) } }\n",
        "const fn pattern() -> str => \"[{}]\"\n",
        "const PATTERN: str = pattern()\n",
        "fn bracketed(values: list<i64, 2>) -> list<str, 2> => map(render, values, PATTERN)\n",
        "fn labelled(values: list<i64, 2>) -> list<str, 2> => map(render, values, \"value {}\")\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);

    let mut diagnostics = hgl_diagnostics::Diagnostics::new();
    let made = common::monomorphise_with_diagnostics(&checked.program, &mut diagnostics);
    assert!(!diagnostics.has_errors(), "{:?}", diagnostics.as_slice());
    let mut patterns: Vec<_> = made
        .instances()
        .iter()
        .filter(|instance| {
            let (module, declaration) = instance.key.declaration;
            checked.program.modules[module].declarations[declaration].name == "render"
        })
        .flat_map(|instance| &instance.key.constants)
        .map(|input| input.key.as_str())
        .collect();
    patterns.sort_unstable();
    assert_eq!(
        patterns,
        ["fixed-store:str:4:[{}]", "fixed-store:str:8:value {}"]
    );
}

/// MAP-2 and FN-17 (hgl_spec#406): a function given for the child's own
/// function parameter is given whole. The selection passes on the
/// function the call fixed, by position or by name, and the result is
/// the fixed-size list. Before the built-in selection the instance's
/// `at_position` had no candidate (`operator.no_candidate`).
#[test]
fn a_whole_function_reaches_its_function_parameter() {
    let checked = with_callbacks(concat!(
        "fn fixed(items: list<i64, 3>) -> list<i64, 3> => map(stepped, items, twice)\n",
        "fn named(items: list<i64, 3>) -> list<i64, 3> => map(stepped, items, step: twice)\n",
        "fn value(items: list<i64, 3>) -> list<i64, 3> => map(valued, items, twice)\n",
        "fn fixed_local(items: list<i64, 3>) -> list<i64, 3> {\n",
        "    let r = map(stepped, items, twice)\n",
        "    return r\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    // The fixed-size candidate gives the list of one fixed size.
    assert_eq!(
        locals(&checked, "fixed_local"),
        ["items: list<i64, 3>", "r: list<i64, 3>"]
    );
}

/// MAP-2, TYPE-14 (hgl-compiler#1564): a parameter of `T?` takes a `T` whole
/// and an entry of a `list<T, N>`, a fixed list among the Ts. Core's own
/// candidates select neither.
#[test]
fn a_nullable_parameter_takes_a_whole_value_and_an_entry() {
    let checked = with_fixture(
        false,
        concat!(
            "const fn pair_or(a: i64, pair: tuple<i64, i64>?) -> i64 => a\n",
            "const fn row_or(a: i64, row: list<i64, 2>?) -> i64 => a\n",
            "fn whole(pair: tuple<i64, i64>) -> i64 => first(pair_or, 1, pair)\n",
            "fn split(pairs: list<tuple<i64, i64>, 2>) -> i64 => first(pair_or, 1, pairs)\n",
            "fn row(row: list<i64, 2>) -> i64 => first(row_or, 1, row)\n",
            "fn rows(rows: list<list<i64, 2>, 3>) -> i64 => first(row_or, 1, rows)\n",
        ),
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// MAP-7 and MAP-2: the fixed-size form with no result gives the whole
/// function to each child the same way.
#[test]
fn a_whole_function_reaches_a_child_with_no_result() {
    let checked = with_callbacks(concat!(
        "fn noted(member: i64, step: fn(i64) -> i64) { let seen = step(member) }\n",
        "fn each(items: list<i64, 3>) { map(noted, items, twice) }\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// FN-17: outside the selection, a function is still no value. Given to
/// an ordinary generic parameter it is read as a value
/// (`function.value`), and a generic function cannot return it to a
/// parameter that takes a function (`function.argument`).
#[test]
fn a_function_is_still_no_value_of_an_ordinary_generic() {
    let checked = with_callbacks(concat!(
        "fn same<T>(x: T) -> T => x\n",
        "fn once(f: fn(i64) -> i64) -> i64 => f(1)\n",
        "fn as_value() -> i64 => same(twice)(3)\n",
        "fn returned() -> i64 => once(same(twice))\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:10:30 type/function.value FN-17",
            "m.hgl:11:30 type/function.argument FN-17",
        ],
        "{}",
        checked.report,
    );
}

/// FN-17: the function reaching the child's parameter is held to it.
/// Another signature is `type.mismatch`; a temporal function where the
/// parameter takes a value function, too; and a function reaching a
/// parameter that takes a value is read as a value (`function.value`).
#[test]
fn a_whole_function_is_checked_at_its_parameter() {
    let checked = with_callbacks(concat!(
        "fn signature(items: list<i64, 3>) -> list<i64, 3> => map(stepped, items, halve)\n",
        "fn phase(items: list<i64, 3>) -> list<i64, 3> => map(valued, items, later)\n",
        "fn slot(items: list<i64, 3>) -> list<i64, 3> => map(added, items, twice)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:8:74 type/type.mismatch FN-17",
            "m.hgl:9:69 type/type.mismatch FN-17",
            "m.hgl:10:67 type/function.value FN-17",
        ],
        "{}",
        checked.report,
    );
}

/// The selection is keyed to core's private declaration, not to the
/// name a call spells. A program's own `at_position`, written as core's
/// is, is an ordinary operator: its candidate takes the function as a
/// value and returns it, which FN-17 rejects, so the instance has no
/// candidate.
#[test]
fn a_program_s_own_at_position_follows_the_ordinary_rules() {
    let checked = with_callbacks(concat!(
        "operator at_position<P, A>(arg: A, const at: i64) -> P\n",
        "impl fn at_position<P>(arg: P, const at: i64) -> P => arg\n",
        "operator first<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> R\n",
        "impl fn first<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> R =>\n",
        "    f(...{for arg in arg_keys(Ps): if arg in arg_keys(As) { at_position<Ps[arg]>(args[arg], 0) }})\n",
        "fn values() -> i64 => first(added, 1, 2)\n",
        "fn function() -> i64 => first(stepped, 1, twice)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:14:25 operator/operator.no_candidate GEN-5"],
        "{}",
        checked.report,
    );
}

/// A core that declares the selection as `core/mapping.hgl` does, and an
/// operator whose body gives each entry through it. `exported` makes the
/// selection public: it is then not core's private selection.
fn fixture_core(exported: bool) -> String {
    format!(
        concat!(
            "module core\n",
            "{}operator at_position<P, A>(arg: A, const at: i64) -> P\n",
            "impl fn at_position<P, N>(arg: list<P, N>, const at: i64) -> P => arg[at]\n",
            "impl fn at_position<P>(arg: P, const at: i64) -> P => arg\n",
            "export operator first<R, ...Ps, ...As>(f: fn(...{{Ps}}) -> R, args: ...{{As for f}}) -> R\n",
            "impl fn first<R, ...Ps, ...As>(f: fn(...{{Ps}}) -> R, args: ...{{As for f}}) -> R =>\n",
            "    f(...{{for arg in arg_keys(Ps): if arg in arg_keys(As) {{ at_position<Ps[arg]>(args[arg], 0) }}}})\n",
        ),
        if exported { "export " } else { "" },
    )
}

/// The program `text`, of module `m` from its line 2, with the core above.
fn with_fixture(exported: bool, text: &str) -> Checked {
    check(&[
        ("core.hgl", &fixture_core(exported)),
        ("m.hgl", &format!("module m\n{text}")),
    ])
}

/// The module the fixture tests share: a whole value, a split entry and
/// a whole function given through core's `first`.
const FIXTURE_PROGRAM: &str = concat!(
    "fn kept(member: i64, other: i64) -> i64 => member\n",
    "fn stepped(member: i64, step: fn(i64) -> i64) -> i64 => step(member)\n",
    "fn twice(x: i64) -> i64 => x\n",
    "fn whole() -> i64 => first(kept, 1, 2)\n",
    "fn split(items: list<i64, 2>) -> i64 => first(kept, items, 2)\n",
    "fn function() -> i64 => first(stepped, 1, twice)\n",
);

/// Core's private declaration selects, with no help from its candidates'
/// bodies: a whole value, a split entry and a whole function each check.
#[test]
fn a_private_core_declaration_is_the_selection() {
    let checked = with_fixture(false, FIXTURE_PROGRAM);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// The same declaration exported is no private selection: its
/// candidates judge the calls, and the whole function has none.
#[test]
fn an_exported_at_position_is_no_selection() {
    let checked = with_fixture(true, FIXTURE_PROGRAM);
    assert_eq!(
        checked.summary(),
        ["m.hgl:7:25 operator/operator.no_candidate GEN-5"],
        "{}",
        checked.report,
    );
}

/// MAP-2, FN-1: selecting from a const list in a format reread keeps
/// the binding of the list, just as a written index does.
#[test]
fn at_position_keeps_the_const_binding_of_a_grouped_base() {
    let checked = check(&[(
        "core.hgl",
        r#"module core
operator at_position<P, A>(arg: A, const at: i64) -> P
impl const fn at_position<P, N>(arg: list<P, N>, const at: i64) -> P => arg[at]
impl const fn at_position<P>(arg: P, const at: i64) -> P => arg
operator format<...As, ...Ks>(const fmt_str: str, args: ...As, kwargs: ...{Ks}) -> str
native impl const fn format<...As, ...Ks>(const fmt_str: str, args: ...As, kwargs: ...{Ks}) -> str
const fn take(const text: str) -> str => text
const fn show(const patterns: list<str, 2>) -> str {
    let tag = take(at_position<str>((patterns), 0))
    return format(patterns[0], 1)
}
const fn run_it() -> str => show(["{}", "b"])
"#,
    )]);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// A core whose `at_position` takes a position of any type, and whose
/// `under` gives each entry through it at `"x"`.
const KEYED_CORE: &str = concat!(
    "module core\n",
    "operator at_position<P, A, I>(arg: A, at: I) -> P\n",
    "export operator under<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> R\n",
    "impl fn under<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> R =>\n",
    "    f(...{for arg in arg_keys(Ps): if arg in arg_keys(As) { at_position<Ps[arg]>(args[arg], \"x\") }})\n",
);

/// MAP-2, FN-17 (#2719): a whole argument, a function included, reads no
/// entry, so a map by key selects it under its `str` key.
#[test]
fn a_whole_argument_is_selected_under_a_key() {
    let checked = check(&[
        ("core.hgl", KEYED_CORE),
        (
            "m.hgl",
            concat!(
                "module m\n",
                "fn kept(member: i64, other: i64) -> i64 => member\n",
                "fn stepped(member: i64, step: fn(i64) -> i64) -> i64 => step(member)\n",
                "fn twice(x: i64) -> i64 => x\n",
                "fn values() -> i64 => under(kept, 1, 2)\n",
                "fn function() -> i64 => under(stepped, 1, twice)\n",
            ),
        ),
    ]);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// MAP-2 (#2719): a split `list<P, N>` is read at an `i64`, whatever type
/// core declares for the position. A whole argument is still held to a
/// position declared `i64`.
#[test]
fn a_position_of_another_type_is_rejected() {
    let split = check(&[(
        "core.hgl",
        concat!(
            "module core\n",
            "operator at_position<P, A, I>(arg: A, at: I) -> P\n",
            "fn entry(items: list<i64, 2>) -> i64 => at_position<i64>(items, 1)\n",
            "fn keyed(items: list<i64, 2>) -> i64 => at_position<i64>(items, \"x\")\n",
        ),
    )]);
    assert_eq!(
        split.summary(),
        ["core.hgl:4:65 type/type.mismatch EXPR-5"],
        "{}",
        split.report
    );
    let declared = check(&[(
        "core.hgl",
        concat!(
            "module core\n",
            "operator at_position<P, A>(arg: A, const at: i64) -> P\n",
            "fn entry(item: i64) -> i64 => at_position<i64>(item, 1)\n",
            "fn keyed(item: i64) -> i64 => at_position<i64>(item, \"x\")\n",
        ),
    )]);
    assert_eq!(
        declared.summary(),
        ["core.hgl:4:54 type/type.mismatch EXPR-5"],
        "{}",
        declared.report
    );
}

/// MAP-2, GEN-2 (#2719): a whole argument's generic `at` takes a key whose
/// type is known. A `null`, an empty list and a function are none, by
/// position or by name: the call is reported, not selected.
#[test]
fn a_position_of_no_known_type_is_rejected() {
    let checked = check(&[(
        "core.hgl",
        concat!(
            "module core\n",
            "operator at_position<P, A, I>(arg: A, at: I) -> P\n",
            "const fn twice(x: i64) -> i64 => x * 2\n",
            "fn known(item: i64) -> i64 => at_position<i64>(item, [1])\n",
            "fn nothing(item: i64) -> i64 => at_position<i64>(item, null)\n",
            "fn empty(item: i64) -> i64 => at_position<i64>(item, [])\n",
            "fn named(item: i64) -> i64 => at_position<i64>(at: null, arg: item)\n",
            "fn function(item: i64) -> i64 => at_position<i64>(item, twice)\n",
        ),
    )]);
    assert_eq!(
        checked.summary(),
        [
            "core.hgl:5:33 operator/operator.no_candidate GEN-5",
            "core.hgl:6:31 operator/operator.no_candidate GEN-5",
            "core.hgl:7:31 operator/operator.no_candidate GEN-5",
            "core.hgl:8:57 type/function.value FN-17",
        ],
        "{}",
        checked.report
    );
    // A candidate that takes any position does not let one through.
    let implemented = check(&[(
        "core.hgl",
        concat!(
            "module core\n",
            "operator at_position<P, A, I>(arg: A, at: I) -> P\n",
            "impl fn at_position<P, I>(arg: P, at: I) -> P => arg\n",
            "fn nothing(item: i64) -> i64 => at_position<i64>(item, null)\n",
            "fn empty(item: i64) -> i64 => at_position<i64>(item, [])\n",
        ),
    )]);
    assert_eq!(
        implemented.summary(),
        [
            "core.hgl:4:33 operator/operator.no_candidate GEN-5",
            "core.hgl:5:31 operator/operator.no_candidate GEN-5",
        ],
        "{}",
        implemented.report
    );
}

/// GEN-2, GEN-8 (#2719): a whole argument's `at` is held to the type core
/// declares, with the generic arguments the call writes in place: a
/// `list<I>` takes a list alone, and a written `i64?` types a `null`.
#[test]
fn a_whole_argument_s_position_is_held_to_its_declared_type() {
    let compound = check(&[(
        "core.hgl",
        concat!(
            "module core\n",
            "operator at_position<P, A, I>(arg: A, at: list<I>) -> P\n",
            "fn listed(item: i64) -> i64 => at_position<i64>(item, [1, 2])\n",
            "fn single(item: i64) -> i64 => at_position<i64>(item, 1)\n",
        ),
    )]);
    assert_eq!(
        compound.summary(),
        ["core.hgl:4:32 operator/operator.no_candidate GEN-5"],
        "{}",
        compound.report
    );
    let written = check(&[(
        "core.hgl",
        concat!(
            "module core\n",
            "operator at_position<P, A, I>(arg: A, at: I) -> P\n",
            "fn nullable(item: i64) -> i64 => at_position<i64, i64, i64?>(item, null)\n",
            "fn widened(item: i64) -> i64 => at_position<i64, i64, f64>(item, 1)\n",
            "fn other(item: i64) -> i64 => at_position<i64, i64, str>(item, 1)\n",
        ),
    )]);
    assert_eq!(
        written.summary(),
        ["core.hgl:5:64 type/type.mismatch EXPR-5"],
        "{}",
        written.report
    );
}
