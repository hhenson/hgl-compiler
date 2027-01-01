//! Omitted defaults reached through a static callable (UNIT-8, FN-17).

use crate::common;

use common::check;

#[test]
fn invoking_a_bound_callback_can_close_a_default_cycle() {
    let checked = check(&[
        (
            "callback.hgl",
            r#"module callback_cycle
struct Point { x: i64 = apply(read_x) }
const fn apply(f: const fn(i64) -> i64) -> i64 => f(1)
const fn read_x(value: i64) -> i64 => Point().x
"#,
        ),
        (
            "anonymous.hgl",
            r#"module anonymous_cycle
struct Point { x: i64 = apply(fn(n) => Point().x) }
const fn apply(f: const fn(i64) -> i64) -> i64 => f(1)
"#,
        ),
        (
            "relay.hgl",
            r#"module relayed_cycle
struct Point { x: i64 = relay(read_x) }
const fn relay(f: const fn(i64) -> i64) -> i64 => apply(fn(n) => f(n))
const fn apply(f: const fn(i64) -> i64) -> i64 => f(1)
const fn read_x(value: i64) -> i64 => Point().x
"#,
        ),
        (
            "parameter.hgl",
            r#"module parameter_cycle
const fn first(value: i64 = apply(again)) -> i64 => value
const fn apply(f: const fn(i64) -> i64) -> i64 => f(1)
const fn again(value: i64) -> i64 => first()
"#,
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "anonymous.hgl:2:25 name/default.cycle UNIT-8",
            "callback.hgl:2:25 name/default.cycle UNIT-8",
            "parameter.hgl:2:29 name/default.cycle UNIT-8",
            "relay.hgl:2:25 name/default.cycle UNIT-8",
        ],
        "{}",
        checked.report,
    );
    assert!(checked.report.contains("through `relay` and `read_x`"));
}

#[test]
fn only_omitted_arguments_add_the_callbacks_defaults_to_the_cycle() {
    let checked = check(&[
        (
            "omitted.hgl",
            r#"module omitted_callback_argument
struct Point { x: i64 = apply(read_x) }
const fn apply(f: const fn(i64?) -> i64) -> i64 => f()
const fn read_x(value: i64? = Point().x) -> i64 => 17
"#,
        ),
        (
            "supplied.hgl",
            r#"module supplied_callback_argument
struct Point { x: i64 = apply(read_x) }
const fn apply(f: const fn(i64?) -> i64) -> i64 => f(3)
const fn read_x(value: i64? = Point().x) -> i64 => 17
"#,
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "omitted.hgl:2:25 name/default.cycle UNIT-8",
            "omitted.hgl:4:31 name/default.cycle UNIT-8",
        ],
        "{}",
        checked.report,
    );
}

/// FN-18 and UNIT-8: callback argument positions skip configuration defaults.
#[test]
fn callback_arguments_use_ordinary_parameter_slots() {
    let checked = check(&[
        (
            "given.hgl",
            r#"module given_ordinary_slots
struct Point { x: i64 = apply(read_x) }
const fn apply(f: const fn(i64?) -> i64) -> i64 => f(3)
const fn read_x{cfg: i64 = 0}(value: i64? = Point().x) -> i64 => 17
"#,
        ),
        (
            "omitted.hgl",
            r#"module omitted_ordinary_slot
struct Point { x: i64 = apply(read_x) }
const fn apply(f: const fn(i64?) -> i64) -> i64 => f()
const fn read_x{cfg: i64 = 0}(value: i64? = Point().x) -> i64 => 17
"#,
        ),
        (
            "configuration.hgl",
            r#"module omitted_configuration_slot
struct Point { x: i64 = apply(read_x) }
const fn apply(f: const fn(i64?) -> i64) -> i64 => f(3)
const fn read_x{cfg: i64 = Point().x}(value: i64?) -> i64 => 17
"#,
        ),
        (
            "second.hgl",
            r#"module second_ordinary_slot
struct Point { x: i64 = apply(read_x) }
const fn apply(f: const fn(i64?, i64?) -> i64) -> i64 => f(3)
const fn read_x{first: i64 = 0, second: i64 = 1}(a: i64? = Point().x, b: i64? = Point().x) -> i64 => 17
"#,
        ),
        (
            "two.hgl",
            r#"module second_configuration_slot
struct Point { x: i64 = apply(read_x) }
const fn apply(f: const fn(i64?, i64?) -> i64) -> i64 => f(3, 4)
const fn read_x{first: i64 = 0, second: i64 = Point().x}(a: i64?, b: i64?) -> i64 => 17
"#,
        ),
        (
            "both.hgl",
            r#"module both_ordinary_slots
struct Point { x: i64 = apply(read_x) }
const fn apply(f: const fn(i64?, i64?) -> i64) -> i64 => f(3, 4)
const fn read_x{first: i64 = 0, second: i64 = 1}(a: i64? = Point().x, b: i64? = Point().x) -> i64 => 17
"#,
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "configuration.hgl:2:25 name/default.cycle UNIT-8",
            "configuration.hgl:4:28 name/default.cycle UNIT-8",
            "omitted.hgl:2:25 name/default.cycle UNIT-8",
            "omitted.hgl:4:45 name/default.cycle UNIT-8",
            "second.hgl:2:25 name/default.cycle UNIT-8",
            "second.hgl:4:81 name/default.cycle UNIT-8",
            "two.hgl:2:25 name/default.cycle UNIT-8",
            "two.hgl:4:47 name/default.cycle UNIT-8",
        ],
        "{}",
        checked.report,
    );
}

#[test]
fn a_callback_dependency_belongs_to_the_call_that_invokes_it() {
    let checked = check(&[(
        "controls.hgl",
        r#"module callback_controls
struct Point { x: i64 = apply(identity) }
const fn apply(f: const fn(i64) -> i64) -> i64 => f(1)
const fn ignore(f: const fn(i64) -> i64) -> i64 => 17
const fn identity(value: i64) -> i64 => value
const fn read_x(value: i64) -> i64 => Point().x
const fn elsewhere() -> i64 => apply(read_x)

struct Unused { x: i64 = ignore(fn(n) => Unused().x) }

struct Finite { x: i64 = grow(identity, 2) }
const fn grow(f: const fn(i64) -> i64, step: i64) -> i64 =>
    if step == 0 { f(1) } else { grow(fn(n) => f(n + 1), step - 1) }
"#,
    )]);
    assert!(checked.summary().is_empty(), "{}", checked.report);
}

/// UNIT-8: a default's written dependencies count in a branch that never
/// runs, also inside a directly invoked anonymous function.
#[test]
fn a_directly_invoked_anonymous_default_keeps_its_written_dependencies() {
    let checked = check(&[
        (
            "direct.hgl",
            r#"module direct_default_cycle
const fn pick(value: i64 = (fn() -> i64 => if false { pick() } else { 0 })()) -> i64 => value
"#,
        ),
        (
            "named.hgl",
            r#"module named_default_cycle
const fn relay() -> i64 => if false { pick() } else { 0 }
const fn pick(value: i64 = relay()) -> i64 => value
"#,
        ),
        (
            "nested.hgl",
            r#"module nested_default_cycle
const fn relay() -> i64 => (fn() -> i64 => (fn() -> i64 => if false { pick() } else { 0 })())()
const fn pick(value: i64 = relay()) -> i64 => value
"#,
        ),
        (
            "supplied.hgl",
            r#"module supplied_default
const fn pick(value: i64 = (fn() -> i64 => if false { pick(1) } else { 0 })()) -> i64 => value
"#,
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "direct.hgl:2:28 name/default.cycle UNIT-8",
            "named.hgl:3:28 name/default.cycle UNIT-8",
            "nested.hgl:3:28 name/default.cycle UNIT-8",
        ],
        "{}",
        checked.report,
    );
}

/// UNIT-8: a directly invoked anonymous function counts only where it is
/// reached, so one in a callable the callee never invokes adds nothing.
#[test]
fn a_direct_call_in_an_uninvoked_callback_adds_no_dependency() {
    let checked = check(&[
        (
            "field.hgl",
            r#"module uninvoked_field
struct Unused { x: i64 = ignore(fn(n) => (fn() -> i64 => Unused().x)()) }
const fn ignore(f: const fn(i64) -> i64) -> i64 => 17
"#,
        ),
        (
            "default.hgl",
            r#"module uninvoked_default
const fn take(f: const fn(i64) -> i64) -> i64 => 0
const fn pick(value: i64 = take(fn(n) => (fn() -> i64 => if false { pick() } else { 0 })())) -> i64 => value
"#,
        ),
        (
            "invoked.hgl",
            r#"module invoked_default
const fn apply(f: const fn(i64) -> i64) -> i64 => f(1)
const fn pick(value: i64 = apply(fn(n) => (fn() -> i64 => if false { pick() } else { 0 })())) -> i64 => value
"#,
        ),
    ]);
    assert_eq!(
        checked.summary(),
        ["invoked.hgl:3:28 name/default.cycle UNIT-8"],
        "{}",
        checked.report,
    );
}

/// FN-17, UNIT-8: a body invokes a callable parameter where a function
/// it invokes directly does, so the supplied function is read (#1869).
#[test]
fn a_callback_a_direct_call_invokes_can_close_a_default_cycle() {
    let checked = check(&[
        (
            "direct.hgl",
            r#"module direct_cycle
const fn first(value: bool = apply(again)) -> bool => value
const fn apply(f: const fn(i64) -> bool) -> bool => (fn() -> bool => f(1))()
const fn again(n: i64) -> bool => first()
"#,
        ),
        (
            "uninvoked.hgl",
            r#"module uninvoked_direct
const fn first(value: bool = apply(again)) -> bool => value
const fn apply(f: const fn(i64) -> bool) -> bool => (fn() -> bool => true)()
const fn again(n: i64) -> bool => first()
"#,
        ),
    ]);
    assert_eq!(
        checked.summary(),
        ["direct.hgl:2:30 name/default.cycle UNIT-8"],
        "{}",
        checked.report,
    );
}

/// FN-17, FN-19, UNIT-8: a direct call that waits for pack inputs is
/// followed too, so a callback it invokes is read (#1869).
#[test]
fn a_callback_a_pack_direct_call_invokes_can_close_a_default_cycle() {
    let checked = check(&[(
        "pack.hgl",
        r#"module pack_cycle
const fn sink<...Ps>(args: ...Ps) -> i64 => 0
const fn first(value: bool = apply(again, 1)) -> bool => value
const fn apply<...Ps>(f: const fn(i64) -> bool, args: ...Ps) -> bool => (fn() -> bool {
    let ignored = sink(...args)
    return f(1)
})()
const fn again(n: i64) -> bool => first()
"#,
    )]);
    assert_eq!(
        checked.summary(),
        ["pack.hgl:3:30 name/default.cycle UNIT-8"],
        "{}",
        checked.report,
    );
}

/// FN-17d.3–4, GEN-2d.1: a bare reference needs a template binding,
/// including when the reference appears inside a generic value default.
#[test]
fn bare_callbacks_report_unresolved_generics_at_the_reference() {
    for (generic, parameter, body) in [("const x: i64 = three()", "x", "x"), ("T", "T", "3")] {
        let prelude = format!(
            "module m\nconst fn three() -> i64 => 3\n\
             const fn called<{generic}>() -> i64 => {body}\n\
             const fn apply(f: const fn() -> i64) -> i64 => f()\n"
        );
        for (declaration, column) in [
            ("const fn rejected() -> i64 => apply(called)", 37),
            (
                "const fn outer<const y: i64 = apply(called)>() -> i64 => y",
                37,
            ),
        ] {
            let source = format!("{prelude}{declaration}\n");
            let checked = check(&[("m.hgl", &source)]);
            assert_eq!(
                checked.summary(),
                [format!("m.hgl:5:{column} type/generic.unresolved FN-17")],
                "{}",
                checked.report,
            );
            assert!(
                checked
                    .report
                    .contains(&format!("generic `{parameter}` unresolved")),
                "{}",
                checked.report,
            );
        }
    }
}

/// FN-17d.3–5: candidate admission cannot take a bare reference's
/// unresolved public generic default.
#[test]
fn bare_operator_callbacks_need_public_value_arguments() {
    let source = |reference| {
        format!(
            "module m\n\
             operator pick<const n: i64 = 3>(value: i64) -> i64\n\
             impl const fn pick<const n: i64>(value: i64) -> i64 => n\n\
             const fn apply(f: const fn(i64) -> i64) -> i64 => f(1)\n\
             const fn use_it() -> i64 => apply({reference})\n"
        )
    };
    let rejected = check(&[("m.hgl", &source("pick"))]);
    assert_eq!(
        rejected.summary(),
        ["m.hgl:5:35 type/generic.unresolved FN-17"],
        "{}",
        rejected.report,
    );
    assert!(rejected.report.contains("generic `n` unresolved"));
    let explicit = check(&[("m.hgl", &source("pick<3>"))]);
    assert!(explicit.summary().is_empty(), "{}", explicit.report);
}

/// FN-17d.3–5, GEN-17: a reflected named entry does not bind a same-named
/// public generic when the entry belongs to the operator's input pack.
#[test]
fn reflected_operator_pack_names_do_not_bind_public_value_arguments() {
    let source = |reference| {
        format!(
            "module m\n\
             operator pick<const n: i64 = 3, ...Ks>(entries: ...{{Ks}}) -> i64\n\
             impl const fn pick<const n: i64, ...Ks>(entries: ...{{Ks}}) -> i64 => n\n\
             const fn apply<...Ps, ...As>(f: const fn(...{{Ps}}) -> i64, args: ...{{As for f}}) -> i64 => f(...args)\n\
             const fn use_it() -> i64 => apply({reference}, n: 1)\n"
        )
    };
    let rejected = check(&[("m.hgl", &source("pick"))]);
    assert_eq!(
        rejected.summary(),
        ["m.hgl:5:35 type/generic.unresolved FN-17"],
        "{}",
        rejected.report,
    );
    assert!(rejected.report.contains("generic `n` unresolved"));
}

/// FN-17a, FN-17d: a temporal candidate binds the size from the
/// callback input's atomic list type.
#[test]
fn bare_temporal_operator_callbacks_bind_sizes_from_atomic_inputs() {
    let checked = check(&[(
        "m.hgl",
        r#"module m
operator width<const N: i64 = 3>(items: atomic<list<i64, N>>) -> i64
impl fn width<const N: i64>(items: atomic<list<i64, N>>) -> i64 {
    when valid(items) { return N }
}
fn apply(f: fn(atomic<list<i64, 2>>) -> i64, items: atomic<list<i64, 2>>) -> i64 => f(items)
fn use_it(items: atomic<list<i64, 2>>) -> i64 => apply(width, items)
"#,
    )]);
    assert!(checked.summary().is_empty(), "{}", checked.report);
}

/// FN-17a, FN-17d, GEN-17: a lifted value candidate binds the size from
/// the held list of a reflected atomic input.
#[test]
fn bare_lifted_operator_callbacks_bind_sizes_from_reflected_atomic_inputs() {
    let checked = check(&[(
        "m.hgl",
        r#"module m
operator width<const N: i64 = 3>(items: list<i64, N>) -> i64
impl const fn width<const N: i64>(items: list<i64, N>) -> i64 => N
fn apply<...Ps, ...As>(f: fn(...{Ps}) -> i64, args: ...{As for f}) -> i64 => f(...args)
fn use_it(items: atomic<list<i64, 2>>) -> i64 => apply(width, items)
"#,
    )]);
    assert!(checked.summary().is_empty(), "{}", checked.report);
}
