//! The analyser against the rules on applications and run statements
//! (UNIT-14, RUN-1, RUN-3). Each test cites its rule.
//!
//! A finding is written `file:line:column category/code rule`.

use crate::common;

use common::{check, check_with_rejection_owner};
use hgl_analyser::hir::{Callee, ExprKind, Stmt};

/// No lines.
const NONE: [&str; 0] = [];

/// A module with an entry: `beats` has no temporal parameter.
const MODULE: &str = concat!(
    "module app.feed\n",
    "\n",
    "export fn beats(const every: duration = 1s) -> i64 {\n",
    "    state count: i64 = 0\n",
    "    while {\n",
    "        count += 1\n",
    "        yield every: count\n",
    "    }\n",
    "}\n",
);

/// A module whose entry reads a key of the store.
const LIMITED: &str = concat!(
    "module app.limited\n",
    "\n",
    "export fn counted(const every: duration = 1s) -> i64 {\n",
    "    inject global_state\n",
    "    cache count: i64 = 0\n",
    "    while count < get<i64>(global_state, \"limit\") {\n",
    "        count += 1\n",
    "        yield every: count\n",
    "    }\n",
    "}\n",
);

/// UNIT-14: "Between its declarations and its run statement it may set
/// the run's store: `inject global_state`, and then calls of `put` on
/// it. Each is evaluated once, in the order written, before the run's
/// graph is built, and its value is read as a constant's is (UNIT-13),
/// with no parameter in scope." FN-9: "An application injects
/// `global_state` and no other".
#[test]
fn an_application_sets_its_runs_store_before_its_run() {
    let checked = check(&[
        ("limited.hgl", LIMITED),
        (
            "three.hgl",
            concat!(
                "application app.limited.three\n",
                "\n",
                "use app.limited::{counted}\n",
                "\n",
                "const base: i64 = 2\n",
                "\n",
                "inject global_state\n",
                "put(global_state, \"limit\", base + 1)\n",
                "put(global_state, \"venue\", \"XLON\")\n",
                // The store is `put`'s first parameter, wherever its
                // argument is written.
                "put(key: \"pace\", store: global_state, value: 2s)\n",
                "\n",
                "eval counted()\n",
            ),
        ),
    ]);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let application = checked.program.module("app.limited.three").unwrap();
    assert_eq!(application.store.len(), 4);
    // The statements are typed together: the store is the one local,
    // and each `put` a call of core's.
    let body = application.store_body.as_ref().expect("the store is set");
    let locals: Vec<String> = body
        .locals
        .iter()
        .map(|local| format!("{}: {}", local.name, local.ty))
        .collect();
    assert_eq!(locals, ["global_state: GlobalState"]);
    let puts = body
        .statements
        .iter()
        .filter(|statement| {
            matches!(
                statement,
                Stmt::Expr(value) if matches!(value.kind, ExprKind::Call { .. })
            )
        })
        .count();
    assert_eq!(puts, 3);
    // A module has none, and neither has an application that writes
    // none.
    let module = checked.program.module("app.limited").unwrap();
    assert!(module.store.is_empty() && module.store_body.is_none());
}

/// UNIT-14: "Any other statement there rejects
/// (`application.statement`). A module holds none of these." TIME-8: a
/// capability is used "for the `global_state` an application injects,
/// in the statements before its run statement".
#[test]
fn a_statement_that_sets_no_store_is_rejected() {
    let checked = check(&[
        ("limited.hgl", LIMITED),
        (
            "module.hgl",
            // In a module.
            concat!(
                "module app.other\n",
                "inject global_state\n",
                "put(global_state, \"limit\", 3)\n",
            ),
        ),
        (
            "wrong.hgl",
            concat!(
                "application app.limited.wrong\n",
                "use app.limited::{counted}\n",
                // Before a declaration.
                "inject global_state\n",
                "const base: i64 = 2\n",
                "eval counted()\n",
                // After the run statement.
                "put(global_state, \"limit\", 3)\n",
            ),
        ),
        (
            "calls.hgl",
            concat!(
                "application app.limited.calls\n",
                "use app.limited::{counted}\n",
                // Another capability, and one beside the store.
                "inject clock\n",
                "inject global_state, logger\n",
                // A call that is no `put`, and one on no store.
                "has(global_state, \"limit\")\n",
                "log_info(logger, \"set\")\n",
                "put(global_state, \"limit\", 3)\n",
                // A value that reads the store: no constant's.
                "put(global_state, \"next\", get<i64>(global_state, \"limit\") + 1)\n",
                "eval counted()\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "calls.hgl:3:8 phase/application.statement UNIT-14",
            "calls.hgl:4:22 phase/application.statement UNIT-14",
            "calls.hgl:5:1 phase/application.statement UNIT-14",
            "calls.hgl:6:1 phase/application.statement UNIT-14",
            "calls.hgl:8:36 phase/application.statement UNIT-14",
            "module.hgl:2:1 phase/application.statement UNIT-14",
            "module.hgl:3:1 phase/application.statement UNIT-14",
            "wrong.hgl:3:1 phase/application.statement UNIT-14",
            "wrong.hgl:6:1 phase/application.statement UNIT-14",
        ],
        "{}",
        checked.report
    );
}

/// UNIT-14: "An application is one file, headed `application name`,
/// where a module's files are headed `module name`. It holds what a
/// module holds, and one run statement (RUN-1)".
#[test]
fn an_application_is_a_unit_that_holds_what_a_module_holds() {
    let checked = check(&[
        ("feed.hgl", MODULE),
        (
            "live.hgl",
            concat!(
                "application app.feed.live\n",
                "\n",
                "use app.feed::{beats}\n",
                "\n",
                "const pace: duration = 2s\n",
                "\n",
                "fn twice() -> i64 => beats(every: pace) * 2\n",
                "\n",
                "run twice()\n",
            ),
        ),
    ]);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let application = checked.program.module("app.feed.live").unwrap();
    assert!(application.application);
    assert!(!checked.program.module("app.feed").unwrap().application);
    // Its declarations are a unit's own: a constant and a function.
    let names: Vec<&str> = application
        .declarations
        .iter()
        .map(|declaration| declaration.name.as_str())
        .collect();
    assert_eq!(names, ["pace", "twice"]);
}

/// UNIT-14: "Its declarations are private: an application exports
/// nothing, and no `use` names one."
#[test]
fn an_application_exports_nothing_and_no_use_names_one() {
    let checked = check(&[
        ("feed.hgl", MODULE),
        (
            "live.hgl",
            concat!(
                "application app.feed.live\n",
                "\n",
                "use app.feed::{beats}\n",
                "\n",
                "export const pace: duration = 2s\n",
                "export fn twice() -> i64 => beats(every: pace) * 2\n",
                "\n",
                "run twice()\n",
            ),
        ),
        (
            "other.hgl",
            concat!(
                "module app.other\n",
                "\n",
                "use app.feed.live::{twice}\n",
                "use app.feed.live as live\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "live.hgl:5:1 module/application.export UNIT-14",
            "live.hgl:6:1 module/application.export UNIT-14",
            "other.hgl:3:5 module/application.import UNIT-14",
            "other.hgl:4:5 module/application.import UNIT-14",
        ],
        "{}",
        checked.report
    );
    // What is marked `export` is private all the same.
    let application = checked.program.module("app.feed.live").unwrap();
    assert!(
        application
            .declarations
            .iter()
            .all(|declaration| !declaration.exported)
    );
}

/// UNIT-14: an application holds "one run statement".
/// `application.run_count`: "Application with no run statement, or with
/// a second; the application's path, or the later statement".
#[test]
fn an_application_has_one_run_statement() {
    let checked = check(&[
        ("feed.hgl", MODULE),
        (
            "none.hgl",
            concat!(
                "application app.feed.none\n",
                "\n",
                "use app.feed::{beats}\n",
            ),
        ),
        (
            "two.hgl",
            concat!(
                "application app.feed.two\n",
                "\n",
                "use app.feed::{beats}\n",
                "\n",
                "run beats()\n",
                "eval beats(every: 2s)\n",
                "run beats(every: 3s)\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "none.hgl:1:13 module/application.run_count UNIT-14",
            "two.hgl:6:1 module/application.run_count UNIT-14",
            "two.hgl:7:1 module/application.run_count UNIT-14",
        ],
        "{}",
        checked.report
    );
}

/// UNIT-14: an application holds "one run statement (RUN-1), which
/// follows its declarations. A module holds none." `run.position`: "Run
/// statement in a module or before a declaration of its application
/// ...; the word".
#[test]
fn a_run_statement_stands_in_no_module_and_after_its_declarations() {
    let checked = check(&[
        (
            "feed.hgl",
            &format!("{MODULE}\nrun beats()\neval beats()\n"),
        ),
        (
            "early.hgl",
            concat!(
                "application app.feed.early\n",
                "\n",
                "use app.feed::{beats}\n",
                "\n",
                "run beats()\n",
                "\n",
                "const pace: duration = 2s\n",
                "test late { assert true }\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "early.hgl:5:1 phase/run.position UNIT-14",
            "feed.hgl:11:1 phase/run.position UNIT-14",
            "feed.hgl:12:1 phase/run.position UNIT-14",
        ],
        "{}",
        checked.report
    );
}

/// The findings of an application over [`MODULE`] and a module of
/// things that are no entry, with `run` as its run statement on line 5
/// of `live.hgl`.
fn running(run: &str) -> common::Checked {
    check(&[
        ("feed.hgl", MODULE),
        (
            "other.hgl",
            concat!(
                "module app.other\n",
                "\n",
                "export fn scaled(price: f64, const factor: f64 = 2.0) -> f64 => price * factor\n",
                "export const fn fixed() -> i64 => 1\n",
                "export struct Held { value: i64 }\n",
                "export fn paced(const every: i64) -> i64 => every\n",
                "export fn chosen(const supplied: datetime?) -> bool => supplied == null\n",
            ),
        ),
        (
            "live.hgl",
            &format!(
                "application app.feed.live\n\nuse app.feed::{{beats}}\n\
                 use app.other::{{scaled, fixed, Held, paced, chosen}}\n{run}\n"
            ),
        ),
    ])
}

/// RUN-1: "An entry is a temporal function with no temporal parameters.
/// An application (UNIT-14) runs one: its run statement is `run call` or
/// `eval call`, where the call is of an entry, written as any call is and
/// giving the entry's const arguments. The statement gives no
/// configuration: the run's is supplied to it (RUN-6)." RUN-3: "The word
/// of a run statement is its mode." RUN-6: "the application gives the
/// fields that leaves out their defaults, `inject run_config{length:
/// 3s}`".
#[test]
fn a_run_statement_calls_an_entry_under_a_configuration() {
    let live = running("run beats(every: 2s)");
    assert_eq!(live.summary(), NONE, "{}", live.report);
    let run = live
        .program
        .module("app.feed.live")
        .unwrap()
        .run_body
        .as_ref()
        .expect("the run statement is read");
    assert!(run.real_time);
    // The call is the entry's, with what it is given.
    let ExprKind::Call {
        callee: Callee::Function { .. },
        arguments,
        ..
    } = &run.call.kind
    else {
        panic!("a call of a function: {:?}", run.call.kind);
    };
    assert_eq!(arguments.len(), 1);
    assert_eq!(run.call.ty.to_string(), "i64");

    // `eval` is a simulation, and the configuration's defaults are the
    // entries of the application's `inject run_config`, each of its
    // field's type.
    let backtest = running("inject run_config{end: @2026-01-01T00:00:00Z}\neval beats()");
    assert_eq!(backtest.summary(), NONE, "{}", backtest.report);
    let module = backtest.program.module("app.feed.live").unwrap();
    let run = module.run_body.as_ref().unwrap();
    assert!(!run.real_time);
    let store = module.store_body.as_ref().expect("the inject is read");
    let defaults: Vec<(String, String)> = store
        .statements
        .iter()
        .flat_map(|statement| match statement {
            Stmt::Inject { local, config, .. } => {
                assert_eq!(store.locals[*local].name, "run_config");
                assert_eq!(store.locals[*local].ty.to_string(), "RunConfig");
                assert_eq!(
                    store.locals[*local].kind,
                    hgl_analyser::LocalKind::Inject(hgl_analyser::Injectable::RunConfig)
                );
                config
                    .iter()
                    .map(|entry| (entry.field.clone(), entry.value.ty.to_string()))
                    .collect()
            }
            _ => Vec::new(),
        })
        .collect();
    assert_eq!(defaults, [("end".to_string(), "datetime".to_string())]);
    // A module has no run statement to read.
    assert!(
        backtest
            .program
            .module("app.feed")
            .unwrap()
            .run_body
            .is_none()
    );
}

/// RUN-6 and UNIT-14: entry arguments see the typed configuration
/// binding after its injection.
#[test]
fn entry_arguments_read_the_injected_run_configuration() {
    let checked = running("inject run_config\neval chosen(supplied: run_config.start)");
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let module = checked.program.module("app.feed.live").unwrap();
    let run = module.run_body.as_ref().unwrap();
    let ExprKind::Call { arguments, .. } = &run.call.kind else {
        panic!("the run statement calls the entry");
    };
    let value = &arguments[0].value;
    assert_eq!(value.ty.to_string(), "datetime?");
    let ExprKind::Field { base, .. } = &value.kind else {
        panic!("the argument reads a configuration property");
    };
    let ExprKind::Local(local) = base.kind else {
        panic!("the property reads the injected local");
    };
    let store = module.store_body.as_ref().unwrap();
    assert_eq!(run.locals[local], store.locals[0]);

    let missing = running("eval chosen(supplied: run_config.start)");
    assert_eq!(
        missing.summary(),
        ["live.hgl:5:23 name/name.unknown UNIT-10"],
        "{}",
        missing.report
    );
}

/// RUN-1, `run.entry`: "A run statement's call is of no entry (RUN-1);
/// the call". The entry's arguments are a call's. RUN-6: "a
/// configuration on an application's run statement" rejects
/// (`run.configuration`), and an entry of the application's `inject
/// run_config` "that names no field is an argument that names no
/// parameter (`argument.unknown`)".
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_run_statement_that_calls_no_entry_is_reported() {
    let cases = [
        // A function with a temporal input; a value function; a struct.
        (
            "run scaled(price: [1.0])",
            "live.hgl:5:5 type/run.entry RUN-1",
        ),
        ("run fixed()", "live.hgl:5:5 type/run.entry RUN-1"),
        ("run Held(value: 1)", "live.hgl:5:5 type/run.entry RUN-1"),
        // The entry's arguments.
        (
            "run beats(every: 1)",
            "live.hgl:5:18 type/type.mismatch EXPR-5",
        ),
        (
            "run beats(pace: 1s)",
            "live.hgl:5:11 name/argument.unknown EXPR-2",
        ),
        // LEX-7: an integer literal out of range, as anywhere.
        (
            "run paced(every: 9223372036854775808)",
            "live.hgl:5:18 parse/number.integer_range LEX-7",
        ),
        // UNIT-14: "the arguments of the run statement's call are value
        // code": a call of a node there is `call.role`, the code
        // proposed.
        (
            "run paced(every: beats())",
            "live.hgl:5:18 function-kind/call.role UNIT-14",
        ),
        // RUN-6: the configuration is supplied, and not written on the
        // run statement.
        (
            "eval{length: 3s} beats()",
            "live.hgl:5:5 phase/run.configuration RUN-6",
        ),
        // What it holds is not read (ERR-9): a name in it nothing binds
        // is not reported.
        (
            "eval{length: missing} beats()",
            "live.hgl:5:5 phase/run.configuration RUN-6",
        ),
        // The defaults, each of its field's type, and of a field of
        // core's `RunConfig`.
        (
            "inject run_config{until: 3s}\nrun beats()",
            "live.hgl:5:19 name/argument.unknown RUN-6",
        ),
        (
            "inject run_config{length: 3}\nrun beats()",
            "live.hgl:5:27 type/type.mismatch EXPR-5",
        ),
        (
            "inject run_config{length: 3s, length: 4s}\nrun beats()",
            "live.hgl:5:31 name/argument.duplicate EXPR-10",
        ),
        // RUN-6: "braces on an `inject` of any other capability".
        (
            "inject global_state{key: 1}\nrun beats()",
            "live.hgl:5:20 injectable/inject.configuration RUN-6",
        ),
        // Each braces are their own name's: what rejected ones hold is
        // not read (ERR-9), after a `run_config` that has its own.
        (
            "inject run_config{length: 1s}, global_state{step: missing}\nrun beats()",
            "live.hgl:5:44 injectable/inject.configuration RUN-6",
        ),
        // RUN-6: "no expression constructs one".
        (
            "inject global_state\nput(global_state, \"bounds\", RunConfig(length: 3s))\nrun beats()",
            "live.hgl:6:29 type/call.not_callable NATIVE-6",
        ),
    ];
    for (run, expected) in cases {
        let checked = running(run);
        assert_eq!(checked.summary(), [expected], "{run}\n{}", checked.report);
    }
    // The `run_config` braces written second are still read.
    let checked =
        running("inject global_state{step: missing}, run_config{length: absent}\nrun beats()");
    assert_eq!(
        checked.summary(),
        [
            "live.hgl:5:20 injectable/inject.configuration RUN-6",
            "live.hgl:5:56 name/name.unknown UNIT-10",
        ],
        "{}",
        checked.report
    );
}

/// RUN-6: "It is read in the statements that follow its `inject`, where
/// no other capability is (UNIT-14, TST-17)": a value given to `put` may
/// read `run_config`, as supplied, "a start left out is null there". FN-9:
/// "An application injects `global_state` ... and `run_config` (RUN-6),
/// and no other."
#[test]
fn an_applications_store_may_read_its_run_configuration() {
    let read = running(concat!(
        "inject run_config{start: @2026-01-05T09:30:00Z}\n",
        "inject global_state\n",
        "put(global_state, \"opened\", run_config.start)\n",
        "put(global_state, \"length\", run_config.length)\n",
        "eval beats()",
    ));
    assert_eq!(read.summary(), NONE, "{}", read.report);
    for (statements, expected) in [
        // The store is read nowhere it is put.
        (
            concat!(
                "inject run_config, global_state\n",
                "put(global_state, \"held\", has(global_state, \"k\"))\n",
                "run beats()",
            ),
            "live.hgl:6:31 phase/application.statement UNIT-14",
        ),
        // Any other capability is no application's.
        (
            "inject run_config, clock\nrun beats()",
            "live.hgl:5:20 phase/application.statement UNIT-14",
        ),
    ] {
        let checked = running(statements);
        assert_eq!(
            checked.summary(),
            [expected],
            "{statements}\n{}",
            checked.report
        );
    }
}

/// UNIT-14: "An application's path is no module's and no other
/// application's." `application.duplicate_path`: "the path in every
/// such file but one".
#[test]
fn an_applications_path_is_no_other_files() {
    let checked = check(&[
        ("feed.hgl", MODULE),
        (
            "a.hgl",
            "application app.feed\n\nuse app.feed.parts::{one}\n\nrun one()\n",
        ),
        ("b.hgl", "application app.twice\n\nrun one()\n"),
        ("c.hgl", "application app.twice\n\nrun one()\n"),
    ]);
    // The first file of a path is its unit, and each later one is
    // reported and left out: nothing more is said of what it holds.
    assert_eq!(
        checked.summary(),
        [
            "a.hgl:1:13 module/application.duplicate_path UNIT-14",
            "b.hgl:3:5 name/name.unknown UNIT-10",
            "c.hgl:1:13 module/application.duplicate_path UNIT-14",
        ],
        "{}",
        checked.report
    );
    assert!(!checked.program.module("app.feed").unwrap().application);
    assert_eq!(checked.program.module("app.twice").unwrap().files.len(), 1);
}

/// TST-20: where a file that owns a rejection case is checked alongside
/// the surviving source, `module.duplicate_unnamed`,
/// `module.duplicate_part` and `application.duplicate_path` are reported
/// once, in the owner's file, and in no surviving file, regardless of
/// path order or how many surviving files hold the path.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn duplicate_file_errors_report_once_in_the_rejection_owner() {
    // Duplicate part: owner sorts first.
    let checked = check_with_rejection_owner(
        &[
            ("a.hgl", "module examples.shared part curves\n"),
            ("b.hgl", "module examples.shared part curves\n"),
        ],
        "a.hgl",
    );
    assert_eq!(
        checked.summary(),
        ["a.hgl:1:29 module/module.duplicate_part UNIT-1"]
    );

    // Duplicate unnamed: owner sorts first.
    let checked = check_with_rejection_owner(
        &[
            ("a.hgl", "module examples.shared\n"),
            ("b.hgl", "module examples.shared\n"),
        ],
        "a.hgl",
    );
    assert_eq!(
        checked.summary(),
        ["a.hgl:1:8 module/module.duplicate_unnamed UNIT-1"]
    );

    // Application colliding with a two-part surviving module (and a
    // third module importing from it): one error in the application's
    // file, none in the surviving module or its importer.
    let checked = check_with_rejection_owner(
        &[
            (
                "a.hgl",
                "application examples.two_parts\nfn started() -> i64 => 1\nrun started()\n",
            ),
            (
                "b.hgl",
                "module examples.two_parts part a\nexport const A: i64 = 1\n",
            ),
            (
                "c.hgl",
                "module examples.two_parts part b\nexport const B: i64 = 2\n",
            ),
            (
                "d.hgl",
                "module examples.consumer\nuse examples.two_parts::{A, B}\nconst SUM: i64 = A + B\n",
            ),
        ],
        "a.hgl",
    );
    assert_eq!(
        checked.summary(),
        ["a.hgl:1:13 module/application.duplicate_path UNIT-14"]
    );
    assert!(
        !checked
            .program
            .module("examples.two_parts")
            .unwrap()
            .application
    );

    // A colliding application rejection owner is still diagnosed for
    // its own missing `run` statement and body errors, while the
    // surviving module and its importers remain intact (TST-18, TST-20).
    let checked = check_with_rejection_owner(
        &[
            (
                "a.hgl",
                "application examples.two_parts\nconst fn wrong() -> i64 => true\n",
            ),
            (
                "b.hgl",
                "module examples.two_parts part a\nexport const A: i64 = 1\n",
            ),
            (
                "c.hgl",
                "module examples.two_parts part b\nexport const B: i64 = 2\n",
            ),
            (
                "d.hgl",
                "module examples.consumer\nuse examples.two_parts::{A, B}\nconst SUM: i64 = A + B\n",
            ),
        ],
        "a.hgl",
    );
    assert_eq!(
        checked.summary(),
        [
            "a.hgl:1:13 module/application.duplicate_path UNIT-14",
            "a.hgl:1:13 module/application.run_count UNIT-14",
            "a.hgl:2:28 type/type.mismatch EXPR-5",
        ]
    );
}

/// TST-3, UNIT-14: an application has no `assert`, in the arguments of a
/// store call or of its run statement.
#[test]
fn an_application_asserts_nothing() {
    let application = |assertion: &str| {
        format!(
            "application app\n\nfn quote(const lots: i64) -> i64 => lots\n\n\
             inject global_state\nput(global_state, \"lots\", if true {{\n{assertion}    1\n}} \
             else {{ 2 }})\nrun quote(lots: if true {{\n{assertion}    1\n}} else {{ 2 }})\n"
        )
    };
    for (assertion, expected) in [
        (
            "    assert false\n",
            &[
                "app.hgl:7:5 phase/assert.position TST-3",
                "app.hgl:11:5 phase/assert.position TST-3",
            ][..],
        ),
        ("", &[]),
    ] {
        let checked = check(&[("app.hgl", &application(assertion))]);
        assert_eq!(checked.summary(), expected, "{}", checked.report);
    }
}

/// RUN-1, FN-1: "A parameter that takes a function is neither temporal nor
/// `const`", so an entry may have one, given a named or an anonymous
/// function. One with a temporal parameter beside it is no entry, and
/// FN-17a holds what the function given may be.
#[test]
fn an_entry_may_take_a_function() {
    let source = concat!(
        "application app\n",
        "fn paced(g: const fn(i64) -> i64, const n: i64) -> i64 {\n",
        "    for i in [1] { yield 1s: g(n) }\n",
        "}\n",
        "const fn square(n: i64) -> i64 => n * n\n",
        "fn doubled(x: i64) -> i64 { when { return x + x } }\n",
        "fn chosen(g: fn(i64) -> i64, const n: i64) -> i64 => g(paced(square, n))\n",
        "fn mixed(g: fn(i64) -> i64, n: i64) -> i64 => g(n)\n",
    );
    for (call, expected) in [
        ("paced(square, 3)", &[][..]),
        ("paced(n: 3, g: fn(n) => n * n)", &[]),
        ("chosen(doubled, 3)", &[]),
        ("chosen(fn(x) => doubled(x), 3)", &[]),
        ("mixed(doubled, 3)", &["app.hgl:9:6 type/run.entry RUN-1"]),
        (
            "paced(doubled, 3)",
            &["app.hgl:9:12 type/type.mismatch FN-17"],
        ),
        (
            "chosen(fn(x) { state s: i64 = 0\nreturn x }, 3)",
            &["app.hgl:9:21 phase/node.in_composition FN-17"],
        ),
    ] {
        let checked = check(&[("app.hgl", &format!("{source}eval {call}\n"))]);
        assert_eq!(checked.summary(), expected, "{call}: {}", checked.report);
    }
}

/// UNIT-10, UNIT-14, ERR-9: a failed name inside a put has its own
/// diagnostic. An inject later in the same block binds a local (#2334).
#[test]
fn store_statements_report_the_failing_name_once() {
    for (value, expected) in [
        ("missing", "28 name/name.unknown UNIT-10"),
        ("lib::k", "33 module/import.private UNIT-2"),
        ("lib", "28 name/alias.unqualified UNIT-2"),
    ] {
        let app = format!(
            "application p\nuse library as lib\nfn f() -> i64 => 1\n\
             inject global_state\nput(global_state, \"limit\", {value})\neval f()\n"
        );
        let checked = check(&[
            ("lib.hgl", "module library\nconst k: i64 = 1\n"),
            ("p.hgl", &app),
        ]);
        assert_eq!(
            checked.summary(),
            [format!("p.hgl:5:{expected}")],
            "{}",
            checked.report
        );
    }
    for (body, location) in [
        (
            "put(global_state, \"limit\", 1)\ninject global_state",
            "5:5",
        ),
        (
            "inject global_state\nput(global_state, \"limit\", run_config.start)\ninject run_config",
            "6:28",
        ),
    ] {
        let checked = running(&format!("{body}\neval beats()"));
        assert_eq!(
            checked.summary(),
            [format!(
                "live.hgl:{location} name/name.used_before_declaration UNIT-6"
            )],
            "{}",
            checked.report
        );
    }
}
