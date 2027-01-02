//! The run's store, and the applications that set it and are run with it
//! (CAP-6, UNIT-14, RUN-1).

use super::{assert_goldens, emit_with};

/// The program whose temporal arms use the run's store, as its file's name
/// and text (FN-9, CRUN-7). The parent module reads it too.
pub(super) const STORE_CHILD_START: (&str, &str) = (
    "demo.store.child_start.hgl",
    include_str!("../../../hgl_cli/tests/hgraph/fixtures/full/timing/demo.store.child_start.hgl"),
);

/// FN-9, CRUN-7: a selected child can use a live store read to choose
/// its wiring, including through a captured alias.
#[test]
fn a_store_read_that_drives_branch_wiring_is_written() {
    let emitted = emit_with(&[STORE_CHILD_START], &hgl_hgraph::runtime::provides);
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_goldens("demo.store.child_start", &emitted.output);
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
}

/// The run's store where a graph is built (FN-9) and where an application
/// sets it (UNIT-14), and the applications themselves: each a function in
/// its module's unit and an entry unit of its own, whose executable links
/// what it calls (RUN-1, RUN-3).
#[test]
fn the_store_and_applications_are_written() {
    let emitted = emit_with(
        &[
            ("demo.apps.hgl", include_str!("../fixtures/demo.apps.hgl")),
            (
                "demo.apps.backtest.hgl",
                include_str!("../fixtures/demo.apps.backtest.hgl"),
            ),
            (
                "demo.apps.live.hgl",
                include_str!("../fixtures/demo.apps.live.hgl"),
            ),
        ],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_goldens("demo.apps", &emitted.output);
    assert_eq!(
        emitted.blocked("the_store_is_set_where_the_graph_is_built"),
        None
    );
    let applications = &emitted.output.applications;
    assert_eq!(applications.len(), 2);
    for (application, (stem, real_time)) in applications.iter().zip([
        ("app-demo-apps-backtest", false),
        ("app-demo-apps-live", true),
    ]) {
        assert!(application.blocked.is_none(), "{}", application.path);
        assert_eq!(application.real_time, real_time, "{}", application.path);
        assert_eq!(application.source, Some(format!("applications/{stem}.cpp")));
        // Linked from its own module's unit, the entry's and core's.
        let units: Vec<&str> = application
            .units
            .iter()
            .map(|&unit| emitted.output.units[unit].source.as_str())
            .collect();
        for unit in [
            "modules/mod-core.cpp",
            "modules/mod-demo-apps.cpp",
            &format!("modules/mod-{}.cpp", stem.strip_prefix("app-").unwrap()),
        ] {
            assert!(units.contains(&unit), "{unit} in {units:?}");
        }
    }
}

/// UNIT-14, RUN-6, EXPR-2: an application's run configuration and its
/// store are set first, in the order written; then the run's bounds of
/// its configuration, which the run checks before its graph is built
/// (CRUN-2, CRUN-3); then, in the entry, as the graph is built (RUN-4,
/// #2078), its arguments and the defaults of those it leaves out, each
/// held in the order written, as its HGL type, where more than one may
/// fail.
#[test]
fn an_applications_parts_are_evaluated_in_the_order_written() {
    let emitted = emit_with(
        &[
            ("demo.apps.hgl", include_str!("../fixtures/demo.apps.hgl")),
            (
                "demo.apps.ordered.hgl",
                concat!(
                    "application demo.apps.ordered\n",
                    "use demo.apps::{ticks}\n",
                    "const step: i64 = 2\n",
                    "inject run_config{length: step * 2s}\n",
                    "inject global_state\n",
                    "put(global_state, \"first\", 6 // step)\n",
                    "eval ticks(values: [6 // step], every: step * 1s)\n",
                ),
            ),
        ],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-demo-apps-ordered.cpp")
        .unwrap()
        .text;
    let at = |text: &str| {
        unit.find(text)
            .unwrap_or_else(|| panic!("{text} in\n{unit}"))
    };
    // The store's `put` holds its three arguments first: its key is
    // checked where the call is evaluated (CAP-6).
    let values = "const ::hglrt::list<::hgraph::Int> argument_03_ = ";
    let every = "const ::hgraph::TimeDelta argument_04_ = ";
    assert!(
        at("::hglrt::application::Store store_;")
            < at("const ::hglrt::RunConfig run_config_hgl = ")
    );
    assert!(at("const ::hglrt::RunConfig run_config_hgl = ") < at("put_GlobalState_str_V"));
    assert!(at("put_GlobalState_str_V") < at(values));
    assert!(at("put_GlobalState_str_V") < at("const ::hglrt::testing::Bounds bounds_ = "));
    assert!(at("bounds_ = ") < at("::hglrt::application::run"));
    assert!(at("::hglrt::application::run") < at(values));
    assert!(at(values) < at(every));
    // The entry, wired in the run, is given what was held.
    assert!(
        at(
            "argument_05_ = argument_03_;\n        const ::hgraph::TimeDelta argument_06_ = argument_04_;"
        ) > at(every)
    );
}

/// CRUN-2, CRUN-3, RUN-4, CRUN-6 (#2078): a run's bounds are evaluated
/// ahead of it and checked before its graph is built; its entry's
/// arguments are evaluated in the entry, as the graph is built, whether
/// the plan holds each (more than one may fail) or writes it in the call.
/// So the precedence of a bounds failure over an argument's, and the
/// construction phase of an argument's, are the same in both plans.
#[test]
fn a_runs_failing_arguments_are_evaluated_in_its_entry_after_its_bounds() {
    let emitted = emit_with(
        &[
            (
                "m.hgl",
                concat!(
                    "module m\n",
                    "export const fn inverse(x: i64) -> i64 => 1 // x\n",
                    "fn one(const a: i64) { when {} }\n",
                    "fn two(const a: i64, const b: i64) { when {} }\n",
                    "export fn pair(const a: i64, const b: i64) -> i64 { yield 1us: a + b }\n",
                    "test written {\n",
                    "    let zero = 0\n",
                    "    assert raises(\"run.end_and_length\") {\n",
                    "        eval{end: @2026-01-01T00:00:00Z, length: 2us} one(a: 1 // zero)\n",
                    "    }\n",
                    "}\n",
                    "test held {\n",
                    "    let zero = 0\n",
                    "    assert raises(\"run.end_and_length\") {\n",
                    "        eval{end: @2026-01-01T00:00:00Z, length: 2us} two(a: 1 // zero, b: 2 // zero)\n",
                    "    }\n",
                    "}\n",
                ),
            ),
            (
                "m.app.hgl",
                concat!(
                    "application m.app\n",
                    "use m::{inverse, pair}\n",
                    "inject run_config{end: @2026-01-01T00:00:00Z, length: 2us}\n",
                    "eval pair(a: inverse(0), b: inverse(1))\n",
                ),
            ),
        ],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_eq!(emitted.blocked("written"), None);
    assert_eq!(emitted.blocked("held"), None);
    let unit = |path: &str| {
        emitted
            .output
            .files
            .iter()
            .find(|file| file.path == path)
            .unwrap_or_else(|| panic!("{path}"))
            .text
            .clone()
    };
    let tests = unit("modules/test-mod-m.cpp");
    let body = |name: &str| {
        let after = tests
            .split(&format!("void {name}_hgl()"))
            .nth(1)
            .unwrap_or_else(|| panic!("the test `{name}` in\n{tests}"));
        after.split("\n}\n").next().unwrap().to_string()
    };
    let divide = "::hglrt::floordiv__i64_i64<::hglrt::ZeroPolicy::fail>";
    // Written in the call: the bounds are the run's argument, the division
    // the entry's.
    let written = body("written");
    let entry = written.find("::hglrt::testing::run([&]").expect("the run");
    assert!(entry < written.find(divide).unwrap(), "{written}");
    assert!(
        written.find(divide).unwrap() < written.find("::hglrt::testing::Bounds{").unwrap(),
        "{written}"
    );
    // Held: the bounds ahead of the run, each argument in its entry.
    let held = body("held");
    let bounds = held.find("const auto bounds_").expect("the bounds held");
    let entry = held.find("::hglrt::testing::run([&]").expect("the run");
    let first = held
        .find(&format!("argument_01_ = {divide}(1,"))
        .expect("`a` held");
    let second = held
        .find(&format!("argument_02_ = {divide}(2,"))
        .expect("`b` held");
    assert!(bounds < entry && entry < first && first < second, "{held}");
    // An application's: its bounds ahead of the run, each argument held in
    // its entry.
    let application = unit("modules/mod-m-app.cpp");
    let at = |text: &str| {
        application
            .find(text)
            .unwrap_or_else(|| panic!("{text} in\n{application}"))
    };
    assert!(at("const ::hglrt::testing::Bounds bounds_ = ") < at("::hglrt::application::run"));
    assert!(at("::hglrt::application::run") < at("inverse_hgl(0);"));
    assert!(at("inverse_hgl(0);") < at("inverse_hgl(1);"));
}

/// The fixtures of what the run's store holds (CAP-6): the module and its
/// applications.
const STORE: [(&str, &str); 4] = [
    ("demo.store.hgl", include_str!("../fixtures/demo.store.hgl")),
    (
        "demo.store.quotes.hgl",
        include_str!("../fixtures/demo.store.quotes.hgl"),
    ),
    (
        "demo.store.failing.hgl",
        include_str!("../fixtures/demo.store.failing.hgl"),
    ),
    (
        "demo.store.unbuilt.hgl",
        include_str!("../fixtures/demo.store.unbuilt.hgl"),
    ),
];

/// CAP-6: every ordinary value is put in the run's store and got back as
/// itself, in a node, where a graph is built and by an application: a
/// struct, a tuple, a dictionary, a set and a delta among them, through the
/// library's natives, whatever schema hgraph has of the value.
#[test]
fn every_ordinary_value_is_put_in_the_store() {
    let emitted = emit_with(&STORE, &hgl_hgraph::runtime::provides);
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_goldens("demo.store", &emitted.output);
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
    for application in &emitted.output.applications {
        assert!(application.blocked.is_none(), "{}", application.path);
    }
}

/// TIME-8: "Where a function calls itself ... and the key can differ
/// between the calls on the way round ... the call that uses it fails ...
/// as it is evaluated", and "a key handed round unchanged is as fixed as in
/// a function that does not call itself" (CAP-6). Every store operation
/// checks its key as it is evaluated, on every route; attachment checks,
/// earlier, only the keys the node's configuration fixes.
#[test]
fn every_store_operation_checks_its_key_and_attachment_the_fixed_ones() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            r#"module m
const fn save(store: GlobalState, const key: str) { put(store, key, 7) }
const fn middle(store: GlobalState, const name: str) { save(store, name) }
const fn recur(store: GlobalState, depth: i64, const key: str) {
    if depth == 0 { middle(store, key) }
    else { recur(store, depth - 1, key + ".output") }
}
fn both(const key: str, const fixed: str) {
    inject global_state
    when {}
    stop {
        save(global_state, fixed)
        middle(global_state, fixed)
        recur(global_state, 1, key)
        put(global_state, "user.literal", 1)
    }
}
"#,
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    let module = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    let piece = |name: &str| {
        let start = module.find(name).unwrap_or_else(|| panic!("{name}"));
        &module[start..start + module[start..].find("\n}\n").unwrap()]
    };
    // The helper checks its key wherever it is called from.
    assert!(
        piece("void save_hgl(").contains(
            "put_GlobalState_str_V<::hgraph::Int>(store_hgl, ::hglrt::checked_store_key(key_hgl), 7)"
        ),
        "{module}"
    );
    // The store is handed on as it is, and carries no proof.
    assert!(
        piece("void recur_hgl(").contains("middle_hgl(store_hgl, key_hgl)"),
        "{module}"
    );
    assert!(
        piece("void middle_hgl(").contains("save_hgl(store_hgl, name_hgl)"),
        "{module}"
    );
    let node = &module[module.find("namespace n_::both_hgl").unwrap()..];
    assert!(
        node.contains("const ::hglrt::GlobalState global_state_hgl{capability_"),
        "{node}"
    );
    assert!(
        !node.contains("global_state_hgl{capability_00_, true}"),
        "{node}"
    );
    // A literal key is checked at its operation too.
    assert!(
        node.contains("::hglrt::checked_store_key(::hgraph::Str{\"user.literal\"})"),
        "{node}"
    );
    // Attachment checks only the key fixed on every route, once.
    assert_eq!(node.matches("prepare_store_key(").count(), 1, "{node}");
    assert!(node.contains("{ return fixed_hgl; }"), "{node}");
}

/// An application that needs a form the target does not write yet is
/// written with no entry unit, and says what it lacks.
#[test]
fn an_application_that_needs_what_is_not_written_is_blocked() {
    let emitted = emit_with(
        &[(
            "m.app.hgl",
            concat!(
                "application m.app\n",
                "\n",
                "fn held(x: i64) -> tuple<list<i64>, i64>? { when { return null } }\n",
                "\n",
                "fn seen(pair: tuple<list<i64>, i64>?) -> i64 { when { return 1 } }\n",
                "\n",
                "fn listed() -> i64 => seen(held(1))\n",
                "\n",
                "eval listed()\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    let application = &emitted.output.applications[0];
    let blocked = application.blocked.as_ref().expect("it is blocked");
    // The first form it reaches, in the entry or in core's `record` of
    // its result.
    assert_eq!(
        blocked.message,
        "the hgraph target does not write a temporal value of `tuple<list<i64>, i64>?` yet"
    );
    assert_eq!(application.source, None);
    assert!(
        emitted
            .output
            .files
            .iter()
            .all(|file| !file.path.starts_with("applications/"))
    );
}

/// CRUN-8, CEVAL-4, hgl-compiler#1429: an application whose result is a
/// dictionary of atomic structs is written: its output is core's recording of
/// the result, a trace of it, whose entry's delta is the whole struct
/// (TYPE-16).
#[test]
fn an_application_of_a_dictionary_of_atomic_structs_is_written() {
    for word in ["eval", "run"] {
        let emitted = emit_with(
            &[(
                "m.app.hgl",
                &format!(
                    concat!(
                        "application m.app\n",
                        "struct Fill {{\n",
                        "    quantity: i64\n",
                        "}}\n",
                        "fn fills() -> dict<str, atomic<Fill>> {{\n",
                        "    yield 1s: delta<dict<str, atomic<Fill>>>(updated: {{\"a\": Fill(quantity: 1)}})\n",
                        "}}\n",
                        "{} fills()\n",
                    ),
                    word
                ),
            )],
            &hgl_hgraph::runtime::provides,
        );
        let application = &emitted.output.applications[0];
        assert_eq!(application.blocked, None, "{word}");
        assert!(application.source.is_some(), "{word}");
    }
}

/// UNIT-14, RUN-1, RUN-6 (#1950, #2069): the entry argument and bounds
/// read the same configuration even when a comprehension binds
/// `run_config` first and the store disambiguates the injection. TYPE-8,
/// GEN-5k (#2082): an `any` boxes the field, a `T?`, whole.
#[test]
fn an_applications_arguments_and_bounds_read_the_run_config_its_store_binds() {
    // EXPR-2: the first case is wired inline. The second is
    // held before wiring because the block runs a statement.
    let inline = "run_config.length";
    let block = "{ let length = run_config.length\n length }";
    let held = "length_hgl = (run_config_hgl).length();";
    for (ty, argument, read) in [
        (
            "duration?",
            inline,
            "ticks_hgl(wiring_, (run_config_hgl).length())",
        ),
        ("duration?", block, held),
        (
            "any",
            inline,
            "::hglrt::any::box_nullable((run_config_hgl).length())",
        ),
        ("any", block, held),
    ] {
        let source = format!(
            "application m\n\
             fn ticks(const len: {ty}) -> i64 {{ yield 1s: 1 }}\n\
             inject run_config{{length: [for run_config in 3..<5: run_config * 1s][0]}}\n\
             eval ticks(len: {argument})\n"
        );
        let emitted = emit_with(&[("m.hgl", &source)], &hgl_hgraph::runtime::provides);
        assert_eq!(emitted.reported, Vec::<String>::new());
        let application = &emitted.output.applications[0];
        assert!(application.blocked.is_none(), "{:?}", application.blocked);
        let unit = emitted
            .output
            .files
            .iter()
            .find(|file| file.path == "modules/mod-m.cpp")
            .expect("the application's module unit");
        let text = &unit.text;
        let declared = text
            .lines()
            .find_map(|line| {
                let (_, rest) = line.split_once("const ::hglrt::RunConfig ")?;
                rest.split_once(' ').map(|(name, _)| name.to_string())
            })
            .expect("the store's run_config");
        let (before, _) = text.split_once(read).unwrap_or_else(|| panic!("{text}"));
        assert_ne!(declared, "run_config_hgl");
        assert!(
            before.contains(&format!("const auto& run_config_hgl = {declared};")),
            "{text}"
        );
        let bounds = text
            .lines()
            .find(|line| line.contains("bounds_ ="))
            .expect("the run's bounds");
        for field in ["start", "end", "length"] {
            assert!(
                bounds.contains(&format!(".{field} = {declared}.{field}()")),
                "{bounds}\n{text}"
            );
        }
        assert_eq!(
            text.contains("::hglrt::any::box_nullable("),
            ty == "any",
            "{text}"
        );
    }
}

/// RUN-1, FN-1, FN-17a: an application's entry may take a function, named
/// or anonymous, of either kind: the target writes its run.
#[test]
fn an_applications_entry_may_take_a_function() {
    for call in [
        "paced(square, 3)",
        "paced(fn(n) => n + 1, 3)",
        "composed(doubled, 3)",
        "composed(fn(x) => doubled(x), 3)",
    ] {
        let source = format!(
            "application m\n\
             const fn square(n: i64) -> i64 => n * n\n\
             fn doubled(x: i64) -> i64 {{ when {{ return x + x }} }}\n\
             fn paced(g: const fn(i64) -> i64, const n: i64) -> i64 {{ yield 1s: g(n) }}\n\
             fn composed(g: fn(i64) -> i64, const n: i64) -> i64 => g(paced(square, n))\n\
             eval {call}\n"
        );
        let emitted = emit_with(&[("m.hgl", &source)], &hgl_hgraph::runtime::provides);
        assert_eq!(emitted.reported, Vec::<String>::new(), "{call}");
        let application = &emitted.output.applications[0];
        assert!(
            application.blocked.is_none(),
            "{call}: {:?}",
            application.blocked
        );
    }
}

/// RUN-1, NATIVE-1, NATIVE-7, #1950: an application's entry is a temporal
/// function, native or not: its call is wired as one, whose native body
/// the target reports where it is not provided, never lifted as value
/// code; with its arguments held where each may fail (EXPR-2).
#[test]
fn an_applications_native_entry_is_wired_as_a_temporal_call() {
    for (declared, call) in [
        ("native fn source() -> i64\n", "eval source()\n"),
        (
            "native fn source(const a: i64, const b: i64) -> i64\n",
            "eval source(a: 6 // divisor, b: 7 // divisor)\n",
        ),
    ] {
        let source = format!("application m\nconst divisor: i64 = 2\n{declared}{call}");
        let emitted = emit_with(&[("m.hgl", &source)], &hgl_hgraph::runtime::provides);
        let application = &emitted.output.applications[0];
        let blocked = application.blocked.as_ref().expect("it is blocked");
        assert_eq!(
            blocked.message, "the hgraph target does not write this call of connections yet",
            "{call}"
        );
    }
}
