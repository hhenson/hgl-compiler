//! The analyser against the rules on an endpoint given to a function
//! (TIME-9, TYPE-12). Each test cites its rule.
//!
//! A finding is written `file:line:column category/code rule`.

use crate::common;

use common::{Checked, body, check, locals};
use hgl_analyser::hir::{ExprKind, Stmt};

/// No lines.
const NONE: [&str; 0] = [];

/// A core that declares the endpoint operations as TIME-9 has core
/// declare them, with the one operator the tests' symbols need. Each
/// test gives it, so that what is checked does not turn on which core
/// the compiler is built with.
const CORE: &str = concat!(
    "module core\n",
    "export native const fn valid<T>(input: endpoint<T>) -> bool\n",
    "export native const fn all_valid<T>(input: endpoint<T>) -> bool\n",
    "export native const fn modified<T>(input: endpoint<T>) -> bool\n",
    "export native const fn delta_value<T>(input: endpoint<T>) -> T\n",
    "export native const fn last_modified<T>(input: endpoint<T>) -> datetime?\n",
    "export native const fn invalidate<T>(var input: endpoint<T>)\n",
    "export native const fn activate<T>(input: endpoint<T>)\n",
    "export native const fn passivate<T>(input: endpoint<T>)\n",
    "export native const fn is_active<T>(input: endpoint<T>) -> bool\n",
    "export operator add_<L, R, O>(lhs: L, rhs: R) -> O\n",
    "native impl const fn add_(lhs: i64, rhs: i64) -> i64\n",
);

/// Checks `core.hgl`, the core above, with one file, `m.hgl`, of module
/// `m`. The `module` line is added, so the text given starts on line 2.
fn module(text: &str) -> Checked {
    check(&[("core.hgl", CORE), ("m.hgl", &format!("module m\n{text}"))])
}

/// TIME-9: "The operations on an endpoint are core's native value
/// functions with such a parameter: `valid`, `modified`, `delta_value`,
/// `last_modified`, `invalidate`, `activate`, and `passivate` ...
/// `modified` and `valid` are selectors in a `when` header (TIME-3):
/// there they are forms of the language, which set subscription and
/// admission." TIME-4: "A guard is a test of `valid(input)`, on the
/// input by its name". So a node reads the same whether core has
/// declared the functions or not.
#[test]
fn the_endpoint_operations_are_cores_and_the_selectors_the_languages() {
    let checked = module(concat!(
        "fn manual_forward(value: i64) -> i64 {\n",
        "    inject out\n",
        "    when modified() && valid([]) {\n",
        "        if valid(value) { return value }\n",
        "    }\n",
        "}\n",
        "fn summed(a: i64, b: i64) -> i64 {\n",
        "    inject out\n",
        "    when modified(a, b) && valid(a) {\n",
        "        if valid(b) { return a + b }\n",
        "        let last = last_modified(a)\n",
        "        let change = delta_value(a)\n",
        "        let fresh = modified(b)\n",
        "        if fresh { invalidate(out) }\n",
        // `b` is not among those the header requires, and no guard
        // proves it here.
        "        return a + b\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:16:20 phase/payload.unguarded TIME-4"]
    );
    // The names are core's now, and none is left for the prelude.
    assert_eq!(checked.prelude_names("m"), NONE);
    assert_eq!(
        locals(&checked, "summed")[3..],
        ["last: datetime?", "change: i64", "fresh: bool"]
    );
    // The header's selectors are the language's forms.
    let Some(Stmt::Hook {
        condition: Some(condition),
        ..
    }) = body(&checked, "manual_forward")
        .statements
        .iter()
        .find(|statement| matches!(statement, Stmt::Hook { .. }))
    else {
        panic!("`manual_forward` has a `when` with a header");
    };
    let ExprKind::Binary { left, right, .. } = &condition.kind else {
        panic!("the header is a conjunction");
    };
    assert!(matches!(left.kind, ExprKind::Endpoint { inputs: None, .. }));
    assert!(matches!(
        &right.kind,
        ExprKind::Endpoint { inputs: Some(named), .. } if named.is_empty()
    ));
}

/// TIME-9: an endpoint operation written with its generic argument is
/// the form it is without one. TIME-7: "`out` is read in a `when` and
/// in `stop`", so not in `start`, however the read is written. GEN-8:
/// a call may supply its generic arguments; core declares each
/// operation with one, the type its endpoint holds.
#[test]
fn an_endpoint_operation_with_a_generic_argument_is_the_same_form() {
    let checked = module(concat!(
        "fn typed(a: i64) -> i64 {\n",
        "    inject out\n",
        "    start { let first = delta_value<i64>(out) }\n",
        "    when valid([]) {\n",
        "        if valid<i64>(a) { return a }\n",
        "        let texts = valid<str>(a)\n",
        "        let two = valid<i64, i64>(a)\n",
        "        let number = modified<3>(a)\n",
        "        return 0\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:25 phase/out.lifecycle TIME-7",
            "m.hgl:7:27 type/type.mismatch EXPR-5",
            "m.hgl:8:19 type/generic.argument_count GEN-8",
            "m.hgl:9:31 type/generic.argument_kind GEN-14",
        ]
    );
    // The guard written with its argument proves its input as the one
    // without does: `return a` under manual admission is not reported.

    // A header's selector written so sets admission as the one without
    // does (TIME-3): `b` is not among those it names.
    let header = module(concat!(
        "fn selected(a: i64, b: i64) -> i64 {\n",
        "    when valid<i64>(a) { return b }\n",
        "}\n",
    ));
    assert_eq!(
        header.summary(),
        ["m.hgl:3:33 phase/payload.unguarded TIME-4"]
    );
}

/// TIME-9: "A call gives an `endpoint<T>` parameter a temporal input of
/// the enclosing node by its name, or `out`, and nothing else ... Every
/// other function takes the payload". TYPE-12: "`endpoint<T>` is the
/// endpoint of a temporal value of T, for a function that takes the
/// endpoint and not its payload". Core's LIFT-15 keeps the view borrowed:
/// a held payload cannot supply the endpoint.
#[test]
fn an_endpoint_parameter_takes_an_input_by_its_name() {
    let checked = module(concat!(
        "native const fn peek<T>(input: endpoint<T>) -> T\n",
        "native const fn seen(input: endpoint<i64>) -> bool\n",
        "fn reads(a: i64, const fixed: i64) -> i64 {\n",
        "    state kept: i64 = 0\n",
        "    inject out\n",
        // No input is required to be valid: the endpoint is given, and
        // its payload is not read.
        "    when valid([]) {\n",
        "        let one = peek(a)\n",
        "        let two = seen((a))\n",
        "        let mine = peek(out)\n",
        // What has no endpoint: a state, a `const` parameter, an
        // expression. An input of another type does not fit.
        "        let held = peek(kept)\n",
        "        let constant = seen(fixed)\n",
        "        let sum = seen(1 + 2)\n",
        "        return one\n",
        "    }\n",
        "}\n",
        "fn texts(a: str) -> bool {\n",
        "    when valid([]) { return seen(a) }\n",
        "}\n",
        // A graph and a value function have no input of their own to
        // give.
        "fn graph(a: i64) -> bool => seen(a)\n",
        "const fn value(a: i64) -> bool => seen(a)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:11:25 phase/endpoint.argument TIME-9",
            "m.hgl:12:29 phase/endpoint.argument TIME-9",
            "m.hgl:13:24 phase/endpoint.argument TIME-9",
            "m.hgl:18:34 type/type.mismatch EXPR-5",
            "m.hgl:20:34 phase/endpoint.argument TIME-9",
            "m.hgl:21:40 phase/endpoint.argument TIME-9",
        ]
    );
    assert_eq!(
        locals(&checked, "reads")[4..7],
        ["one: i64", "two: bool", "mine: i64"]
    );
    // `peek(a)`: the endpoint of `a`, and no read of it.
    let reads = body(&checked, "reads");
    let Some(Stmt::Hook { body, .. }) = reads
        .statements
        .iter()
        .find(|statement| matches!(statement, Stmt::Hook { .. }))
    else {
        panic!("`reads` has a `when`");
    };
    let Some(Stmt::Declare {
        value: Some(one), ..
    }) = body.first()
    else {
        panic!("the `when` begins with a `let`");
    };
    let ExprKind::Call { arguments, .. } = &one.kind else {
        panic!("`peek(a)` is a call");
    };
    assert!(matches!(arguments[0].value.kind, ExprKind::EndpointOf(0)));
    assert_eq!(arguments[0].value.ty.to_string(), "endpoint<i64>");
}

/// UNIT-8 and TIME-9: the default's place needs a borrowed endpoint,
/// which an ordinary literal cannot supply, even when the call omits it.
#[test]
fn a_native_endpoint_default_is_checked_as_an_endpoint() {
    let checked = module(concat!(
        "native const fn observe(input: endpoint<i64> = 1) -> bool\n",
        "fn use_it(input: i64) -> bool {\n",
        "    when { return observe() }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:2:48 phase/endpoint.argument TIME-9"],
        "{}",
        checked.report
    );
}

/// UNIT-7, UNIT-8 and TIME-9: a cold default has no node input to
/// borrow. Null, named values and a generic payload do not provide one.
#[test]
fn cold_endpoint_defaults_cannot_supply_an_ordinary_value() {
    for source in [
        "native const fn observe(input: endpoint<i64> = null) -> bool\n",
        "const ordinary: i64 = 1\nnative const fn observe(input: endpoint<i64> = ordinary) -> bool\n",
        "native const fn observe<T>(input: endpoint<T> = 1) -> bool\n",
    ] {
        let checked = module(source);
        assert_eq!(checked.findings.len(), 1, "{source}\n{}", checked.report);
        assert_eq!(
            checked.findings[0].code, "phase/endpoint.argument",
            "{source}\n{}",
            checked.report
        );
        assert_eq!(checked.findings[0].rule, "TIME-9");
    }
    // GEN-6c.5: a candidate takes no plain endpoint (#5479), and the default
    // that it writes for one is still judged.
    let checked = module(concat!(
        "operator observe<T>(input: T) -> bool\n",
        "native impl const fn observe(input: endpoint<i64> = 1) -> bool\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:30 operator/impl.parameter GEN-6",
            "m.hgl:3:53 phase/endpoint.argument TIME-9",
        ],
        "{}",
        checked.report
    );
}

/// TIME-9 and UNIT-8: an explicitly supplied endpoint is still borrowed,
/// while an ordinary parameter beside it can use its own cold default.
#[test]
fn supplied_native_endpoints_keep_their_borrowed_binding() {
    let checked = module(concat!(
        "native const fn observe(input: endpoint<i64>, fallback: i64 = 1) -> bool\n",
        "fn use_it(input: i64) -> bool {\n",
        "    when valid([]) {\n",
        "        let actual = observe(input)\n",
        "        return actual\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let node = body(&checked, "use_it");
    let Some(Stmt::Hook { body, .. }) = node.statements.first() else {
        panic!("`use_it` has a `when`");
    };
    let Some(Stmt::Declare {
        value: Some(value), ..
    }) = body.first()
    else {
        panic!("the hook starts with the call result");
    };
    let ExprKind::Call { arguments, .. } = &value.kind else {
        panic!("`observe(input)` is a call");
    };
    assert!(matches!(arguments[0].value.kind, ExprKind::EndpointOf(0)));
    assert_eq!(arguments[0].value.ty.to_string(), "endpoint<i64>");
}

/// TIME-9: a node can change the activity of a direct temporal input.
/// Its output and a computed payload have no input subscription to change.
#[test]
fn activity_operations_take_direct_inputs() {
    let checked = module(concat!(
        "fn change(input: i64) -> i64 {\n",
        "    inject out\n",
        "    when {\n",
        "        passivate(input)\n",
        "        activate<i64>(input)\n",
        "        activate(out)\n",
        "        passivate<i64>(out)\n",
        "        activate(input + 1)\n",
        "        return input\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:7:18 phase/endpoint.argument TIME-9",
            "m.hgl:8:24 phase/endpoint.argument TIME-9",
            "m.hgl:9:18 phase/endpoint.argument TIME-9",
        ]
    );
}

/// END-5 and TIME-9: core's activity query takes a direct input in a
/// handler or in stop. As an ordinary boolean guard it proves no validity.
#[test]
fn activity_is_an_observation_of_a_direct_input() {
    let checked = module(concat!(
        "use core as c\n",
        "fn observe(data: i64, const fixed: i64) -> i64 {\n",
        "    inject out\n",
        "    start { let early = is_active(data) }\n",
        "    when valid([]) && is_active(input: data) { return data }\n",
        "    when valid([]) {\n",
        "        let current = c::is_active<i64>(input: (data))\n",
        "        let output = is_active(out)\n",
        "        let constant = is_active(fixed)\n",
        "        let expression = is_active(1)\n",
        "        let wrong = is_active(other: fixed)\n",
        "        return 0\n",
        "    }\n",
        "    stop { let final_activity = is_active(data) }\n",
        "}\n",
        "fn wired(data: i64) -> bool => is_active(data)\n",
        "test no_node { let unused = eval is_active<i64>(input: []) }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:35 phase/input.lifecycle TIME-5",
            "m.hgl:6:55 phase/payload.unguarded TIME-4",
            "m.hgl:9:32 phase/endpoint.argument TIME-9",
            "m.hgl:10:34 phase/endpoint.argument TIME-9",
            "m.hgl:11:36 phase/endpoint.argument TIME-9",
            "m.hgl:12:21 type/argument.missing EXPR-2",
            "m.hgl:12:31 name/argument.unknown EXPR-2",
            "m.hgl:17:42 phase/endpoint.argument TIME-9",
            "m.hgl:18:56 phase/endpoint.argument TIME-9",
        ],
        "{}",
        checked.report
    );
    let observed = locals(&checked, "observe");
    assert!(observed.iter().any(|entry| entry == "current: bool"));
    assert!(observed.iter().any(|entry| entry == "final_activity: bool"));
}

/// UNIT-11: a program whose core has no activity query can define an
/// ordinary function with that name. The call reads its payload arguments.
#[test]
fn the_spelling_is_active_alone_does_not_make_an_endpoint_query() {
    let checked = check(&[
        ("core.hgl", "module core\n"),
        (
            "local.hgl",
            concat!(
                "module local\n",
                "const fn is_active(left: i64, right: i64) -> i64 => left\n",
                "fn use_local(data: i64) -> i64 {\n",
                "    when { return is_active(left: data, right: 0) }\n",
                "}\n",
            ),
        ),
    ]);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// UNIT-11: a cached core must not fill gaps in a program's own core.
/// LEX-16, LEX-21 and SDOC-1 allow these spellings of the same header.
#[test]
fn custom_core_with_comment_bom_or_tab_header_is_not_hidden_by_cached_core() {
    let probe = (
        "probe.hgl",
        "module probe\nconst fn read(clock: Clock) -> i64 => 0\n",
    );
    let warm = check(&[probe]);
    assert!(warm.core_supplied);
    assert!(hgl_inputs::source::CoreBase::shared().is_some());
    assert_eq!(warm.summary(), NONE, "{}", warm.report);

    let local = (
        "local.hgl",
        concat!(
            "module local\n",
            "const fn is_active(left: i64, right: i64) -> i64 => left\n",
            "const fn call() -> i64 => is_active(1, 2)\n",
            "const fn probe(clock: Clock) -> i64 => 0\n",
        ),
    );
    for header in [
        "/* minimal core */\nmodule core part custom\n",
        "/** minimal core */\nmodule core part custom\n",
        "\u{feff}module core part custom\n",
        "module core\tpart custom\n",
        "module  core\n",
        "module core/*note*/\n",
        "/* minimal core */\nmodule core\n",
        // LEX-5, LEX-21: one break may follow the incomplete keyword.
        "module\ncore part custom\n",
        "module/* one\n\nbreak */core part custom\n",
        // TST-18: the annotation is a comment when the file stays in the check.
        "# expect-error(module, \"module.duplicate_unnamed\")\nmodule core\n",
    ] {
        let files = [local, ("core.hgl", header)];
        for (path, checked) in [
            ("check", check(&files)),
            ("isolated", common::check_broken_isolated(&files, &[])),
        ] {
            assert!(
                !checked.core_supplied,
                "{path} {header:?}\n{}",
                checked.report
            );
            // UNIT-10: only Clock is missing. No duplicate unnamed core (UNIT-1).
            assert_eq!(
                checked.summary(),
                ["local.hgl:4:23 name/name.unknown UNIT-10"],
                "{path} {header:?}\n{}",
                checked.report
            );
            assert_eq!(checked.findings[0].primary, "Clock", "{path} {header:?}");
        }
    }

    // LEX-5: a dot continues the path across one break, independently
    // of the break before the name. A multiline comment counts once (LEX-21).
    for header in [
        "module core.sub\n",
        "module core/*note*/\n.sub\n",
        "module\ncore/* one\n\nbreak */.sub\n",
        "module core .\nsub\n",
    ] {
        let files = [probe, ("sub.hgl", header)];
        for (path, sub) in [
            ("check", check(&files)),
            ("isolated", common::check_broken_isolated(&files, &[])),
        ] {
            assert!(sub.core_supplied, "{path} {header:?}\n{}", sub.report);
            assert_eq!(sub.summary(), NONE, "{path} {header:?}\n{}", sub.report);
        }
    }

    // UNIT-1, UNIT-11: a trailing dot leaves the header incomplete, so
    // the driver supplies core. LEX-5, LEX-21: two breaks
    // separate tokens on either side of a dot even in a rejected file.
    for (header, supplied) in [
        ("module/* first\n*/\ncore part custom\n", true),
        ("module core/** first\n*/\n.sub\n", false),
        ("module core .\n", true),
        // TST-18: both checks keep this file with its incomplete header.
        (
            "# expect-error(parse, \"syntax.expected_token\")\nmodule core .",
            true,
        ),
        ("module core ./* first\n*/\nsub\n", true),
        // UNIT-1: recovery keeps the module even when it comes too late.
        ("const fn before() -> i64 => 0\nmodule core\n", false),
    ] {
        let files = [probe, ("broken.hgl", header)];
        for (path, broken) in [
            ("check", common::check_broken(&files)),
            ("isolated", common::check_broken_isolated(&files, &[])),
        ] {
            assert!(broken.front_end_errors > 0, "{path} {header:?}");
            assert_eq!(broken.core_supplied, supplied, "{path} {header:?}");
            if supplied {
                assert_eq!(
                    broken.summary(),
                    NONE,
                    "{path} {header:?}\n{}",
                    broken.report
                );
            } else {
                // UNIT-10: Clock stays unknown without a duplicate core (UNIT-1).
                assert_eq!(
                    broken.summary(),
                    ["probe.hgl:2:22 name/name.unknown UNIT-10"],
                    "{path} {header:?}\n{}",
                    broken.report
                );
                assert_eq!(broken.findings[0].primary, "Clock", "{path} {header:?}");
            }
        }
    }
}

/// TIME-9: "`all_valid` is true where every one is, by its own `valid`,
/// one level deep ... `all_valid` takes only a type with children or a
/// window; another endpoint, a set's among them, is rejected
/// (`endpoint.argument`)." A type with children is "a list, a tuple, a
/// struct and a dictionary". A test of it, as one of `valid`, guards the
/// payload it reads (TIME-4).
#[test]
fn all_valid_takes_a_type_with_children_and_guards_it() {
    let checked = module(concat!(
        "struct Quote {\n    bid: f64\n    ask: f64\n}\n",
        "fn spread(quote: Quote) -> f64 {\n",
        "    when all_valid(quote) { return quote.ask - quote.bid }\n",
        "}\n",
        "fn sized(pair: list<i64, 2>, rows: list<i64>, parts: tuple<i64, i64>,\n",
        "         table: dict<str, i64>) -> bool {\n",
        "    when valid([]) {\n",
        "        return all_valid(pair) && all_valid(rows) && all_valid(parts)\n",
        "            && all_valid(table)\n",
        "    }\n",
        "}\n",
        "fn scalar(price: f64) -> bool {\n",
        "    when valid([]) { return all_valid(price) }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:17:39 phase/endpoint.argument TIME-9"]
    );
}

/// TIME-9: "`all_valid` takes only a type with children or a window;
/// another endpoint, a set's among them, is rejected
/// (`endpoint.argument`)". The message names what it takes, a set is no
/// type with children, and neither is a set that is a child.
#[test]
fn all_valid_of_a_set_says_what_it_takes() {
    let checked = module(concat!(
        "fn members(values: set<i64>) -> bool {\n",
        "    when valid([]) { return all_valid(values) }\n",
        "}\n",
        "fn nested(rows: list<set<i64>>) -> bool {\n",
        "    when valid([]) { return all_valid(rows[0]) }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:39 phase/endpoint.argument TIME-9",
            "m.hgl:6:39 phase/endpoint.argument TIME-9",
        ]
    );
    let expected = "`all_valid` takes a type with children (a list, a tuple, a struct or a \
                    dictionary) or a window, and `set<i64>` is neither";
    for finding in &checked.findings {
        assert_eq!(finding.message, expected, "{}", checked.report);
    }
}

/// TIME-9, GEN-7q.2: "For `a: T` with nothing said of `T`, or with
/// `requires T in {i64, Quote}`, `all_valid(a)` rejects where the body is
/// declared, whatever a call gives". So does one of a child whose type is
/// such a `T`. The report is the declaration's alone, with a scalar
/// instance, a struct instance, both or none (#1227).
#[test]
fn all_valid_of_a_bare_type_parameter_rejects_where_declared() {
    let calls = concat!(
        "fn scalar(value: i64) -> i64 => held(value)\n",
        "fn whole(value: Quote) -> Quote => held(value)\n",
        "fn listed(value: list<i64, 2>) -> list<i64, 2> => held(value)\n",
    );
    for (parameter, requires) in [
        ("T", ""),
        ("T?", ""),
        ("T", " requires T in {i64, Quote}"),
        ("T", " requires T == i64 || T in struct"),
        ("T", " requires !(T in struct)"),
        ("T", " requires T in enum"),
    ] {
        let node = format!(
            "struct Quote {{\n    bid: i64\n    ask: i64\n}}\n\
             fn held<T>(value: {parameter}) -> {parameter}{requires} {{\n    \
                 when all_valid(value) {{ return value }}\n\
             }}\n"
        );
        // Only a bare `T` takes each of the calls.
        let called = format!("{node}{calls}");
        let sources = if requires.is_empty() && parameter == "T" {
            vec![&node, &called]
        } else {
            vec![&node]
        };
        for source in sources {
            let checked = module(source);
            assert_eq!(
                checked.summary(),
                ["m.hgl:7:20 phase/endpoint.argument TIME-9"],
                "{parameter}{requires}: {}",
                checked.report
            );
        }
    }
    let child = module(concat!(
        "fn first<T>(rows: list<T, 2>) -> bool {\n",
        "    when valid([]) { return all_valid(rows[0]) }\n",
        "}\n",
    ));
    assert_eq!(
        child.summary(),
        ["m.hgl:3:39 phase/endpoint.argument TIME-9"],
        "{}",
        child.report
    );
}

/// TIME-9, GEN-7q.4: an input whose type names a type parameter is a type
/// with children "by the declared type, `list<T, 2>`, or by the
/// `requires`": a category, an equality, `is`, or a membership whose every
/// type is one, written with another parameter or not.
#[test]
fn all_valid_takes_what_the_declaration_makes_a_type_with_children() {
    for (generics, parameter, requires) in [
        ("T", "list<T, 2>", ""),
        ("T", "T", " requires T in struct"),
        ("T", "T", " requires T in abstract struct"),
        ("T", "T", " requires T in struct || T in abstract struct"),
        ("T", "T", " requires T == Quote"),
        ("T", "T", " requires T == rolling_window<i64, 3, 2>"),
        ("T", "T", " requires T is Shape"),
        ("T", "T", " requires T in {Quote, dict<str, i64>}"),
        ("T", "T", " requires T in struct || T == Quote"),
        ("T, U", "T, other: U", " requires T == list<U, 2>"),
        ("T, U", "T, other: U", " requires T == U && U == Quote"),
    ] {
        let checked = module(&format!(
            "struct Quote {{\n    bid: i64\n    ask: i64\n}}\n\
             abstract struct Shape {{\n    name: str\n}}\n\
             fn held<{generics}>(value: {parameter}) -> bool{requires} {{\n    \
                 when valid([]) {{ return all_valid(value) }}\n\
             }}\n"
        ));
        assert_eq!(
            checked.summary(),
            NONE,
            "{parameter}{requires}: {}",
            checked.report
        );
    }
}

/// TIME-9, GEN-7 D1, GEN-7d: the whole `requires` decides. An equality says
/// as much from either side, each arm of a disjunction is judged with what
/// holds in it, and a listed type the rest rules out does not count.
#[test]
fn the_whole_requires_decides_what_all_valid_takes() {
    let checked = |requires: &str| {
        module(&format!(
            "struct Quote {{\n    bid: i64\n    ask: i64\n}}\n\
             abstract struct Shape {{\n    name: str\n}}\n\
             fn held<T, U>(value: T, other: U) -> bool requires {requires} {{\n    \
                 when valid([]) {{ return all_valid(value) }}\n\
             }}\n"
        ))
    };
    for requires in [
        "U == T && U == Quote",
        "Quote == T",
        "list<U, 2> == T",
        "U == list<T, 2> && U in {list<Quote, 2>, list<i64, 2>} && U != list<i64, 2>",
        "(U == list<T, 2> && U == list<Quote, 2>) || T in struct",
        "(T == U && U == Quote) || T == Quote",
        "(T == U || T == Quote) && U == Quote",
        "T in {i64, Quote} && T != i64",
        "T in {i64, Quote} && !(T == i64)",
        "T in {i64, Quote} && T != U && U == i64",
        "(T in {i64, Quote} && T != i64) || T in struct",
        "(T == U && U in {i64, Quote} && T != i64) || T in struct",
        "!(T == i64 || !(T in struct))",
        "!(T != Quote)",
        "!(U != T || Quote != U)",
    ] {
        let checked = checked(requires);
        assert_eq!(checked.summary(), NONE, "{requires}: {}", checked.report);
    }
    for requires in [
        "T == U",
        "U == T && U == i64",
        "!(T != i64)",
        "(U == list<T, 2> && U in {list<Quote, 2>, list<i64, 2>}) || T in struct",
        "!(T != Quote && U == T)",
        "(T == U && U == Quote) || U == Quote",
        "(T == U && U == Quote) || T == i64",
        "T in {i64, str, Quote} && T != i64",
        "T in {i64, Quote} && U != i64",
        "(T == i64 && U is Shape && U != Shape) || T == Quote",
        "(T in {i64, Quote} && U == i64) || T in struct",
    ] {
        let checked = checked(requires);
        assert_eq!(
            checked.summary(),
            ["m.hgl:10:39 phase/endpoint.argument TIME-9"],
            "{requires}: {}",
            checked.report
        );
    }
}

/// TIME-9, GEN-7 D1, GEN-7b.2: a child of a type parameter is judged in each type the
/// `requires` leaves for its receiver, with no call. A receiver it leaves
/// open is judged in the instance.
#[test]
fn all_valid_of_a_child_is_judged_in_each_listed_receiver() {
    let checked = |requires: &str, call: &str| {
        module(&format!(
            "struct A {{\n    bid: i64\n}}\n\
             struct B {{\n    bid: i64\n}}\n\
             struct C {{\n    bid: list<i64, 2>\n}}\n\
             struct D {{\n    bid: A\n}}\n\
             struct E<V> {{\n    bid: V\n}}\n\
             fn held<T, U, V>(q: T, other: U, third: V) -> bool requires {requires} {{\n    \
                 when valid([]) {{ return all_valid(q.bid) }}\n\
             }}\n{call}"
        ))
    };
    for requires in [
        "T in {A, B}",
        "T == A || T == B",
        "T in {A, C}",
        "T in {A, B, C} && T != C",
        "U == T && U in {A, B}",
        "T == A || T in abstract struct",
        "(!(U != A) && U == T) || T in abstract struct",
        "U == A && (T == U || T in abstract struct)",
        "T in abstract struct || (T == U && U == A)",
        "T in {A, C} && T != C || T in abstract struct",
        "!(T != A)",
        "T == E<U> && U == i64 || T == C",
        "(T == E<U> && U in {i64, A} && T != E<A>) || T == C",
        "(T in {E<i64>, E<A>} && T == E<U> && U != A) || T == C",
        // GEN-3b.5, GEN-7q, TIME-9: narrowing V also narrows U and E<U>.
        "(T == E<U> && U in {i64, A} && V in {i64, B} && V != i64 && U != V) || T == C",
    ] {
        let checked = checked(requires, "");
        assert_eq!(
            checked.summary(),
            ["m.hgl:18:39 phase/endpoint.argument TIME-9"],
            "{requires}: {}",
            checked.report
        );
    }
    for requires in [
        "T in {C, D}",
        "T in {A, C} && T != A",
        "T in struct",
        "T == C || T in abstract struct",
        "(!(U != C) && U == T) || T in abstract struct",
        "U == C && (T == U || T in abstract struct)",
        "(U == C && U == T) || T in abstract struct",
        "!(C != T)",
        "T in {A, C} && T != A || T in abstract struct",
        "T == E<U> && U == A || T == C",
        "(T == E<U> && U in {i64, A} && T != E<i64>) || T == C",
        "T == E<U> && U in {i64, A} && T != E<i64>",
        "(T in {E<i64>, E<A>} && T == E<U> && U != i64) || T == C",
        // GEN-3b.5, GEN-7q, TIME-9: narrowing V also narrows U and E<U>.
        "(T == E<U> && U in {i64, A} && V in {i64, B} && V != B && U != V) || T == C",
        // GEN-3b.5, GEN-7q, TIME-9: neither V can coexist with U = i64.
        "(T == E<U> && U in {i64, A} && V in {i64, E<i64>} && U != V && T != V) || T == C",
        "(T == E<U> && T in {E<A>, E<C>}) || T == C",
    ] {
        let checked = checked(requires, "");
        assert_eq!(checked.summary(), NONE, "{requires}: {}", checked.report);
    }
    let call = "fn scalar(q: A) -> bool => held(q, 1, 2)\n";
    let open = checked("T in struct", call);
    assert_eq!(open.findings.len(), 1, "{}", open.report);
    assert_eq!(open.findings[0].code, "phase/endpoint.argument");
}

/// FN-8, FN-19, TIME-9: a borrowed pack reflects the input payloads;
/// each receiving formal decides whether the hook reads or borrows.
#[test]
fn native_packs_borrow_temporal_entries_and_reflect_their_payloads() {
    let source = r#"
native const fn inspect<...As, ...Ks>(
    const tag: str, args: ...endpoint<As>, kwargs: ...{endpoint<Ks>}
) -> i64
    requires each k in arg_keys(As) { As[k] == i64 }
          && each k in arg_keys(Ks) { Ks[k] == str }
fn pass<...As, ...Ks>(args: ...As, kwargs: ...{Ks}) -> i64
    requires each k in arg_keys(As) { As[k] == i64 }
          && each k in arg_keys(Ks) { Ks[k] == str } {
    when valid([]) { return inspect("quote", ...args, ...kwargs) }
}
fn both(a: i64, b: str) -> i64 {
    when valid([]) { return inspect("quote", a, bid: b) }
}
fn wired(a: i64) -> i64 => pass(a, label: "bid")
fn empty(a: i64) -> i64 => pass()
"#;
    let checked = module(source);
    assert!(checked.findings.is_empty(), "{}", checked.report);
    let wrong = module(&source.replace("bid: b", "bid: a"));
    assert_eq!(wrong.findings.len(), 1, "{}", wrong.report);
    assert_eq!(wrong.findings[0].code, "constraint/requires.unmet");
    // GEN-7c: `pass` states what `inspect` requires of each pack (#2367).
    let stated = "requires each k in arg_keys(As) { As[k] == i64 }
          && each k in arg_keys(Ks) { Ks[k] == str } {";
    for partly in [
        "{",
        "requires each k in arg_keys(As) { As[k] == i64 } {",
        "requires each k in arg_keys(Ks) { Ks[k] == str } {",
    ] {
        let source = source.replace(stated, partly);
        let unstated = module(&source);
        assert_eq!(unstated.findings.len(), 1, "{source}: {}", unstated.report);
        assert_eq!(unstated.findings[0].code, "constraint/requires.unmet");
    }
}

#[test]
fn an_ordinary_value_cannot_supply_a_borrowed_pack_and_a_value_pack_still_reads() {
    for (declarations, error) in [
        (
            r#"native const fn inspect<...As>(args: ...endpoint<As>) -> i64
fn read(tick: i64) -> i64 { when { return inspect(3) } }"#,
            "phase/endpoint.argument",
        ),
        (
            r#"native const fn inspect<...As>(args: ...endpoint<As>) -> i64
const fn pass<...As>(args: ...As) -> i64 => inspect(...args)
const fn call() -> i64 => pass(3)"#,
            "phase/endpoint.argument",
        ),
        (
            r#"native const fn inspect<...Ks>(payload: i64, args: ...{endpoint<Ks>}) -> i64
fn pass<...As>(args: ...As) -> i64 { when valid([]) { return inspect(...args) } }
fn call(a: i64) -> i64 => pass(a)"#,
            "phase/payload.unguarded",
        ),
        (
            r#"native const fn inspect(args: ...endpoint<str>) -> i64
fn read(tick: i64) -> i64 { when valid([]) { return inspect(tick) } }"#,
            "type/type.mismatch",
        ),
        (
            r#"native const fn inspect<...As>(args: ...endpoint<As>) -> i64
fn read<...As>(args: ...As) -> i64 { when { return inspect(...{for k in arg_keys(As): args[k]}) } }
fn call(a: i64) -> i64 => read(a)"#,
            "phase/endpoint.argument",
        ),
        (
            "const fn read<...As>(args: ...endpoint<As>) -> i64 => 1",
            "type/endpoint.position",
        ),
    ] {
        let checked = module(declarations);
        assert_eq!(checked.findings.len(), 1, "{}", checked.report);
        assert_eq!(checked.findings[0].code, error, "{}", checked.report);
    }
}

/// TIME-5, TIME-7, TIME-9: native endpoint borrows observe the same
/// lifecycle as core endpoint operations.
#[test]
fn start_cannot_lend_an_endpoint_to_a_native_call() {
    let checked = module(
        "native const fn seen(input: endpoint<i64>) -> bool
native const fn many(inputs: ...endpoint<i64>) -> bool
fn observe(ref a: i64, b: i64) -> i64 {
    inject out
    start {
        let reference = seen(a)
        let input = seen(b)
        let output = seen(out)
        let packed = many(b)
    }
    when { return b }
    stop { let final_seen = many(b) }
}
",
    );
    let findings: Vec<_> = checked
        .findings
        .iter()
        .map(|finding| (finding.primary.as_str(), finding.code.as_str()))
        .collect();
    assert_eq!(
        findings,
        [
            ("a", "phase/input.lifecycle"),
            ("b", "phase/input.lifecycle"),
            ("out", "phase/out.lifecycle"),
            ("b", "phase/input.lifecycle"),
        ],
        "{}",
        checked.report
    );
}
