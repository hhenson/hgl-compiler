//! Runs `hgl emit`, `hgl test` and `hgl run` with `--target hgraph` as a user would.
//!
//! The tests that build and run C++ need hgraph's C++ SDK, which `HGL_HGRAPH_SDK` and
//! `HGL_HGRAPH_DEPS` name. Run all with `cargo test -p hgl_cli --test hgraph -- --ignored`.
//! The SDK script's `--gate` selects the names in `hgraph/gate.txt`. Other
//! subprocess tests here use `cfg` so `--ignored` selects only SDK tests.
//! Without an SDK, they report the missing prerequisite and skip the native checks.

#[path = "hgraph/application_candidates.rs"]
mod application_candidates;
#[path = "hgraph/application_output.rs"]
mod application_output;
#[path = "hgraph/assignment_through.rs"]
mod assignment_through;
#[path = "hgraph/atomic_collection_fields.rs"]
mod atomic_collection_fields;
#[cfg(unix)]
#[path = "hgraph/build_reuse.rs"]
mod build_reuse;
#[path = "hgraph/captured_functions.rs"]
mod captured_functions;
#[allow(dead_code)]
#[path = "common/cases.rs"]
mod cases;
#[path = "hgraph/changed_endpoint.rs"]
mod changed_endpoint;
#[path = "hgraph/channels.rs"]
mod channels;
#[allow(dead_code)]
#[path = "common/checked.rs"]
mod checked;
#[path = "hgraph/child_sinks.rs"]
mod child_sinks;
#[path = "hgraph/collection_out_reads.rs"]
mod collection_out_reads;
mod common;
#[path = "hgraph/debug_tests.rs"]
mod debug_tests;
#[path = "hgraph/dict_runtime_keys.rs"]
mod dict_runtime_keys;
#[path = "hgraph/direct_calls.rs"]
mod direct_calls;
#[path = "hgraph/documents.rs"]
mod documents;
#[path = "hgraph/elements.rs"]
mod elements;
#[cfg(unix)]
#[path = "../../hgl_driver/tests/support/executable.rs"]
mod executable;
#[path = "hgraph/failure_places.rs"]
mod failure_places;
/// Installs a test-specific Ninja wrapper and prepares a CLI command to use it.
#[cfg(unix)]
fn hgl_with_ninja_wrapper(root: &std::path::Path, script: &str) -> Command {
    use std::os::unix::fs::PermissionsExt as _;

    let ninja = which::which("ninja").expect("the SDK uses Ninja");
    let bin = root.join("bin");
    executable::publish_executable(
        &bin.join("ninja"),
        script.as_bytes(),
        fs::Permissions::from_mode(0o755),
    );
    let path = std::env::join_paths(
        std::iter::once(bin).chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
    )
    .unwrap();
    let mut command = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"));
    command.env("PATH", path).env("HGL_TEST_REAL_NINJA", ninja);
    command
}

#[path = "hgraph/expect_guards.rs"]
mod expect_guards;
// `macro_use` lets the modules below call the macro that this one defines.
#[macro_use]
#[path = "hgraph/fixture_folders.rs"]
mod fixture_folders;
#[path = "hgraph/fixtures.rs"]
mod fixtures;
#[path = "hgraph/formatting.rs"]
mod formatting;
#[cfg(feature = "nightly")]
#[path = "hgraph/generic_window_fields.rs"]
mod generic_window_fields;
#[path = "hgraph/graph_control.rs"]
mod graph_control;
#[path = "hgraph/graph_depth.rs"]
mod graph_depth;
#[path = "hgraph/hgraph_0_9_36.rs"]
mod hgraph_0_9_36;
#[cfg(feature = "nightly")]
#[path = "hgraph/instance_obligations.rs"]
mod instance_obligations;
#[cfg(unix)]
#[path = "hgraph/jobs.rs"]
mod jobs;
#[cfg(unix)]
#[path = "hgraph/kept_library.rs"]
mod kept_library;
#[path = "hgraph/left_out_offsets.rs"]
mod left_out_offsets;
#[path = "hgraph/list_indices.rs"]
mod list_indices;
#[path = "hgraph/loops_counted_when_built.rs"]
mod loops_counted_when_built;
#[path = "hgraph/lost_children.rs"]
mod lost_children;
#[allow(dead_code)]
#[path = "common/markdown.rs"]
mod markdown;
#[path = "hgraph/native_types.rs"]
mod native_types;
#[path = "hgraph/nullable_delta_expectations.rs"]
mod nullable_delta_expectations;
#[path = "hgraph/nullable_dict.rs"]
mod nullable_dict;
#[path = "hgraph/nullable_struct_fields.rs"]
mod nullable_struct_fields;
#[path = "hgraph/octets.rs"]
mod octets;
#[cfg(feature = "nightly")]
#[path = "hgraph/parent_order.rs"]
mod parent_order;
#[path = "hgraph/part_equality.rs"]
mod part_equality;
#[path = "hgraph/pools.rs"]
mod pools;
#[path = "hgraph/progress.rs"]
mod progress;
#[path = "hgraph/providers.rs"]
mod providers;
#[path = "hgraph/range_passes.rs"]
mod range_passes;
#[path = "hgraph/records.rs"]
mod records;
#[cfg(feature = "nightly")]
#[path = "hgraph/reflected_packs.rs"]
mod reflected_packs;
#[path = "hgraph/result_only.rs"]
mod result_only;
#[allow(dead_code)]
#[path = "common/rules.rs"]
mod rules;
#[path = "hgraph/run_entry_order.rs"]
mod run_entry_order;
#[path = "hgraph/same_state.rs"]
mod same_state;
#[path = "hgraph/services.rs"]
mod services;
#[path = "hgraph/shared_results.rs"]
mod shared_results;
#[cfg(feature = "nightly")]
#[path = "hgraph/string_append.rs"]
mod string_append;
#[path = "hgraph/supplied_configuration.rs"]
mod supplied_configuration;
#[path = "hgraph/test_candidate_options.rs"]
mod test_candidate_options;
#[path = "hgraph/tuple_fields.rs"]
mod tuple_fields;
#[path = "hgraph/unbundled_structs.rs"]
mod unbundled_structs;
#[path = "hgraph/value_code_forms.rs"]
mod value_code_forms;
#[path = "hgraph/window_children.rs"]
mod window_children;
#[path = "hgraph/window_values.rs"]
mod window_values;

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;

use common::{argument, hgl_in, scratch, text, write};

/// A module with a value function and two tests: one that the target
/// writes whole, needing no native of the runtime library's, and one it
/// does not write yet: a set of dictionaries.
const FLAGS: &str = concat!(
    "module demo.flags\n",
    "\n",
    "const fn yes() -> bool => true\n",
    "\n",
    "fn pass(value: set<dict<i64, bool>>) -> set<dict<i64, bool>> {\n",
    "    when { return value }\n",
    "}\n",
    "\n",
    "test holds {\n",
    "    assert yes()\n",
    "}\n",
    "\n",
    "test evaluates {\n",
    "    assert eval pass(value: [{{1: true},}]) == [{{1: true},}]\n",
    "}\n",
);

/// The smallest program the target writes whole with the runtime
/// library's natives: a `const fn` over `i64` whose `+` is checked
/// (NUM-2), a test that passes, and one whose sum is past the largest
/// `i64`.
const CALC: &str = concat!(
    "module demo.calc\n",
    "\n",
    "const fn total(a: i64, b: i64) -> i64 => a + b\n",
    "\n",
    "test sums {\n",
    "    assert total(2, 3) == 5\n",
    "}\n",
    "\n",
    "test overflows {\n",
    "    assert total(9223372036854775807, 1) == 0\n",
    "}\n",
);

/// A module of entries over a source: one that publishes a list of
/// values a step apart, one that counts a beat for as long as its run
/// goes, one that reads the run's store and one with no result over a
/// node that writes it, a graph that sets the store where it is built
/// (FN-9), and one whose run fails.
const TICKS: &str = concat!(
    "module demo.ticks\n",
    "\n",
    "export fn ticks(const values: list<i64>, const every: duration = 1s) -> i64 {\n",
    "    for value in values {\n",
    "        yield every: value\n",
    "    }\n",
    "}\n",
    "\n",
    "fn beats(const every: duration) -> i64 {\n",
    "    while true {\n",
    "        yield every: 1\n",
    "    }\n",
    "}\n",
    "\n",
    "fn count_of(value: i64) -> i64 {\n",
    "    state count: i64 = 0\n",
    "    when {\n",
    "        count += 1\n",
    "        return count\n",
    "    }\n",
    "}\n",
    "\n",
    "export fn counted(const every: duration = 1s) -> i64 {\n",
    "    return count_of(beats(every))\n",
    "}\n",
    "\n",
    "export fn doubled(const values: list<i64>) -> i64 {\n",
    "    return ticks(values) * 2\n",
    "}\n",
    "\n",
    "fn limited(value: i64) -> i64 {\n",
    "    inject global_state\n",
    "    when {\n",
    "        if value <= get<i64>(global_state, \"limit\") { return value }\n",
    "    }\n",
    "}\n",
    "\n",
    "export fn bounded(const values: list<i64>) -> i64 {\n",
    "    return limited(ticks(values))\n",
    "}\n",
    "\n",
    "export fn seeded(const limit: i64, const values: list<i64>) -> i64 {\n",
    "    inject global_state\n",
    "    put(global_state, \"limit\", limit)\n",
    "    return limited(ticks(values, every: get<i64>(global_state, \"limit\") * 1s))\n",
    "}\n",
    "\n",
    "fn kept(value: i64) {\n",
    "    inject global_state\n",
    "    when { put(global_state, \"last\", value) }\n",
    "}\n",
    "\n",
    "export fn quiet(const values: list<i64>) {\n",
    "    kept(ticks(values))\n",
    "}\n",
    "\n",
    "fn inverse(value: i64) -> i64 {\n",
    "    when { return 6 // (value - 2) }\n",
    "}\n",
    "\n",
    "export fn failing() -> i64 {\n",
    "    return inverse(ticks([1, 2, 3]))\n",
    "}\n",
    "\n",
    "fn told(value: i64) -> bool {\n",
    "    inject global_state\n",
    "    when { return get<bool>(global_state, \"started\") }\n",
    "}\n",
    "\n",
    "export fn started(const values: list<i64>) -> bool {\n",
    "    return told(ticks(values))\n",
    "}\n",
);

/// RUN-3: `eval`, a simulation.
const BACKTEST: &str = concat!(
    "application demo.ticks.backtest\n",
    "\n",
    "use demo.ticks::{doubled}\n",
    "\n",
    "const rounds: list<i64> = [1, 2, 3]\n",
    "\n",
    "eval doubled(values: rounds)\n",
);

/// UNIT-14: an application that sets the run's store before its run,
/// calling a specialization of a named operator requirement (GEN-16).
const STORED: &str = concat!(
    "application demo.ticks.stored\n",
    "\n",
    "use demo.ticks::{bounded}\n",
    "\n",
    "const fn sum<T>(a: T, b: T) -> T requires add_(T, T) -> T => a + b\n",
    "\n",
    "inject global_state\n",
    "put(key: \"limit\", store: global_state, value: sum(1, 1))\n",
    "\n",
    "eval bounded(values: [1, 2, 3, 4])\n",
);

/// FN-9: one whose entry is a graph that sets the store as it is built.
const SEEDED: &str = concat!(
    "application demo.ticks.seeded\n",
    "\n",
    "use demo.ticks::{seeded}\n",
    "\n",
    "eval seeded(limit: 2, values: [1, 2, 3])\n",
);

/// An entry with no result: the run has no output (CRUN-8).
const SILENT: &str = concat!(
    "application demo.ticks.silent\n",
    "\n",
    "use demo.ticks::{quiet}\n",
    "\n",
    "eval quiet(values: [1, 2])\n",
);

/// An application whose run fails.
const BROKEN: &str = concat!(
    "application demo.ticks.broken\n",
    "\n",
    "use demo.ticks::{failing}\n",
    "\n",
    "eval failing()\n",
);

/// CRUN-2: a simulation from a start of its own, for a length: its end
/// is exclusive.
const LATER: &str = concat!(
    "application demo.ticks.later\n",
    "\n",
    "use demo.ticks::{doubled}\n",
    "\n",
    "inject run_config{start: @2026-01-02T00:00:00Z, length: 3s}\n",
    "eval doubled(values: [1, 2, 3, 4])\n",
);

/// CRUN-2: a configuration with both an `end` and a `length`, refused
/// before the run's graph is built.
const BOTH: &str = concat!(
    "application demo.ticks.both\n",
    "\n",
    "use demo.ticks::{doubled}\n",
    "\n",
    "inject run_config{end: @2026-01-02T00:00:00Z, length: 3s}\n",
    "eval doubled(values: [1])\n",
);

/// RUN-6: an application gives its run's configuration defaults, and its
/// store reads the configuration as it is supplied: "a start left out is
/// null there".
const STARTED: &str = concat!(
    "application demo.ticks.started\n",
    "\n",
    "use demo.ticks::{started}\n",
    "\n",
    "inject run_config{length: 3s}\n",
    "inject global_state\n",
    "put(global_state, \"started\", run_config.start != null)\n",
    "\n",
    "eval started(values: [1, 2])\n",
);

/// RUN-3: `run`, in real time, here for a fifth of a second: it ends at
/// its end, with nothing asked of it.
const LIVE: &str = concat!(
    "application demo.ticks.live\n",
    "\n",
    "use demo.ticks::{counted}\n",
    "\n",
    "inject run_config{length: 220ms}\n",
    "run counted(every: 50ms)\n",
);

/// RUN-3 (`run`, in real time) and CRUN-2: with no end, until its host stops
/// it. Only
/// the Unix-only interrupt test uses it.
#[cfg(unix)]
const ENDLESS: &str = concat!(
    "application demo.ticks.endless\n",
    "\n",
    "use demo.ticks::{counted}\n",
    "\n",
    "run counted(every: 20ms)\n",
);

/// TST-17, SVC-11 items 7 and 8: a test whose run fails admission is not
/// run, and is told the report `hgl check` gives, at its place (#2621). It
/// needs no SDK. The program's other tests are run where there is one.
#[test]
fn a_test_whose_run_fails_admission_is_not_run() {
    let root = scratch("not_admitted_test");
    let file = write(
        &root,
        "u.hgl",
        concat!(
            "module u\n",
            "feed f() -> i64\n",
            "adaptor one serves f { f = 1 }\n",
            "fn read() -> i64 => f()\n",
            "test unbound { assert eval read() == [1] }\n",
            "test twice {\n",
            "    bind one\n",
            "    bind one\n",
            "    assert eval read() == [1]\n",
            "}\n",
            "integration_test live { assert run read() == [1] }\n",
            "test bound {\n",
            "    bind one\n",
            "    assert eval read() == [1]\n",
            "}\n",
        ),
    );
    let output = hgl_in(
        &["test", &file, "--target", "hgraph", "--integration"],
        &[],
        &["HGL_HGRAPH_SDK", "HGL_HGRAPH_DEPS"],
    );
    let stdout = text(&output.stdout);
    assert_eq!(output.status.code(), Some(2), "{stdout}");
    let unbound = "the default instance of `f` is called, and no `bind` of the run serves it";
    let twice = "`one` serves the default instance of `f`, and another `bind` serves it";
    for told in [
        format!("not run  executable  u::unbound\n    {file}:4:21: {unbound}\n"),
        format!("not run  executable  u::twice\n    {file}:8:5: {twice}\n"),
        format!("not run  executable  u::live\n    {file}:4:21: {unbound}\n"),
        "not run  executable  u::bound\n    HGL_HGRAPH_SDK is not set".to_string(),
    ] {
        assert!(stdout.contains(&told), "{told}\n{stdout}");
    }
}

/// With no SDK named, `hgl test --target hgraph` says so plainly for each
/// test it could run, and still lists one it does not write with what
/// it lacks: nothing is built, and nothing passes.
#[test]
fn with_no_sdk_named_the_tests_are_not_run_and_it_is_said() {
    let root = scratch("no_sdk");
    let file = write(&root, "flags.hgl", FLAGS);
    let json = root.join("results.json");
    let output = hgl_in(
        &[
            "test",
            &argument(&root),
            "--target",
            "hgraph",
            "--results-json",
            &argument(&json),
        ],
        &[],
        &["HGL_HGRAPH_SDK", "HGL_HGRAPH_DEPS"],
    );
    assert_eq!(output.status.code(), Some(2), "{}", text(&output.stderr));
    assert_eq!(
        text(&output.stdout),
        format!(
            "not run  executable  demo.flags::holds\n    \
             HGL_HGRAPH_SDK is not set and the executable has no bundled `../libexec/hgraph-sdk`: \
             set it to the install prefix of hgraph's C++ SDK, the directory that holds `lib/cmake/hgraph`\n\
             not run  executable  demo.flags::evaluates\n    \
             {file}:14:29: the hgraph target does not write a temporal value of `set<dict<i64, bool>>` yet\n\
             rejection cases: 0 passed, 0 failed\n\
             executable cases: 0 passed, 0 failed, 2 not run\n"
        )
    );

    let rows: Vec<serde_json::Value> =
        serde_json::from_slice(&std::fs::read(json).unwrap()).unwrap();
    assert_eq!(rows[0]["cause"], serde_json::Value::Null);
    assert_eq!(
        rows[1]["cause"]["unsupported"],
        "a temporal value of `set<dict<i64, bool>>`"
    );

    // A variable that names a directory without what it should hold is
    // named with what it names.
    let wrong = argument(&root);
    let output = hgl_in(
        &["test", &file, "--target", "hgraph", "--test", "holds"],
        &[("HGL_HGRAPH_SDK", &wrong)],
        &["HGL_HGRAPH_DEPS"],
    );
    assert_eq!(output.status.code(), Some(2));
    assert!(
        text(&output.stdout).contains(&format!(
            "HGL_HGRAPH_SDK names {wrong}, which holds no `lib/cmake/hgraph/hgraphConfig.cmake`"
        )),
        "{}",
        text(&output.stdout)
    );
}

/// A bundled SDK and its dependencies are found through a symlink to
/// the binary. An explicit prefix overrides the matching bundle path.
#[cfg(unix)]
#[cfg(feature = "nightly")]
#[test]
fn release_prefixes_follow_the_real_executable() {
    let root = scratch("release_prefixes");
    let file = write(&root, "flags.hgl", FLAGS);
    let bundle = root.join("bundle");
    let hgl = bundle.join("bin/hgl");
    let source = fs::File::open(hgl_test_paths::path!("CARGO_BIN_EXE_hgl")).unwrap();
    let permissions = source.metadata().unwrap().permissions();
    executable::publish_executable(&hgl, source, permissions);
    let linked = root.join("hgl");
    std::os::unix::fs::symlink(&hgl, &linked).unwrap();
    let sdk = bundle.join("libexec/hgraph-sdk/lib/cmake/hgraph");
    fs::create_dir_all(&sdk).unwrap();
    fs::write(sdk.join("hgraphConfig.cmake"), "").unwrap();
    fs::write(
        bundle.join("libexec/hgraph-sdk/hgl-sdk.txt"),
        format!(
            "tag={}\ncommit={}\n",
            common::HGRAPH_TAG,
            common::HGRAPH_COMMIT
        ),
    )
    .unwrap();
    let deps = bundle.join("libexec/hgraph-deps");
    fs::create_dir_all(deps.join("include")).unwrap();
    fs::create_dir_all(deps.join("lib")).unwrap();

    let from_bundle = |sdk_override: Option<&Path>| {
        let mut hgl = Command::new(&linked);
        hgl.args(["test", &file, "--target", "hgraph", "--test", "holds"])
            .env("CXX", "true")
            .env_remove("HGL_HGRAPH_SDK")
            .env_remove("HGL_HGRAPH_DEPS");
        if let Some(sdk_override) = sdk_override {
            hgl.env("HGL_HGRAPH_SDK", sdk_override);
        }
        hgl.output().expect("the linked hgl runs")
    };
    let found_both = text(&from_bundle(None).stdout);
    assert!(
        found_both.contains("neither GCC nor Apple clang"),
        "{found_both}"
    );
    let explicit = text(&from_bundle(Some(&root)).stdout);
    assert!(explicit.contains("HGL_HGRAPH_SDK names"), "{explicit}");
    let empty = text(&from_bundle(Some(Path::new(""))).stdout);
    assert!(empty.contains("HGL_HGRAPH_SDK is empty"), "{empty}");
}

/// This program needs its module header, unit and test entry only.
/// A program with an unsupported form is left unwritten.
#[test]
fn emit_writes_a_unit_a_header_and_an_entry() {
    let root = scratch("emit");
    let source = write(
        &root,
        "src/flags.hgl",
        concat!(
            "module demo.flags\n",
            "const fn yes() -> bool => true\n",
            "test holds {\n",
            "    assert yes()\n",
            "}\n",
        ),
    );
    let out = root.join("out");
    let output = hgl_in(
        &[
            "emit",
            &source,
            "--target",
            "hgraph",
            "--out",
            &argument(&out),
        ],
        &[],
        &[],
    );
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_eq!(text(&output.stdout), common::emit_summary(&out));
    for file in [
        "modules/mod-demo-flags.h",
        "modules/mod-demo-flags.cpp",
        "tests/test-demo-flags.cpp",
    ] {
        assert!(out.join(file).is_file(), "{file}");
        // Module and type headers must work without a forced include.
        if file.ends_with(".h") {
            let header = fs::read_to_string(out.join(file)).unwrap();
            assert!(
                header.contains(&format!("#include <{}>", hgl_hgraph::runtime::HEADER)),
                "{file}"
            );
        }
    }

    let source = write(&root, "src/flags.hgl", FLAGS);
    let output = hgl_in(
        &[
            "emit",
            &source,
            "--target",
            "hgraph",
            "--out",
            &argument(&out),
        ],
        &[],
        &[],
    );
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        text(&output.stdout),
        "nothing written: the hgraph target does not write all of the program yet\n"
    );
}

/// TYPE-6: a nullable recursive field with a null default is written
/// through `hgl emit`: the module's types header holds the field's
/// payload indirectly (`hglrt::recursive`), and nothing is reported.
#[cfg(feature = "nightly")]
#[test]
fn emit_writes_a_nullable_recursive_struct_indirectly() {
    let root = scratch("recursive-emit");
    let source = write(
        &root,
        "src/recursive.hgl",
        concat!(
            "module demo.recursive\n",
            "struct Link { tail: Link? = null }\n",
            "const fn has_end() -> bool => Link().tail == null\n",
            "test native_case { assert has_end() }\n",
        ),
    );
    let out = root.join("out");
    let output = hgl_in(
        &[
            "emit",
            &source,
            "--target",
            "hgraph",
            "--out",
            &argument(&out),
        ],
        &[],
        &[],
    );
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_eq!(text(&output.stdout), common::emit_summary(&out));
    let types = text(&std::fs::read(out.join("modules/type-demo-recursive.h")).unwrap());
    assert!(
        types.contains("::hglrt::recursive<::hgl::demo_hgl::recursive_hgl::m_::Link_hgl>"),
        "{types}"
    );
    // TYPE-6: a struct that holds itself has no delta of its own.
    assert!(!types.contains("(TYPE-16)"), "{types}");
}

/// `hgl run --target hgraph` says what an application needs that the
/// target does not write, and runs nothing: here a handler selecting on
/// its own window result (TIME-7).
#[test]
fn run_says_what_an_application_lacks() {
    let root = scratch("run");
    let file = write(
        &root,
        "app.hgl",
        concat!(
            "application demo.app\n",
            "fn cleared(reading: i64) -> rolling_window<i64, 2> {\n",
            "    inject out\n",
            "    when valid(out, reading) { return reading }\n",
            "}\n",
            "fn counted(readings: rolling_window<i64, 2>) -> i64 {\n",
            "    when { return delta_value(readings) }\n",
            "}\n",
            "fn later() -> i64 {\n",
            "    return counted(readings: cleared(reading: 1))\n",
            "}\n",
            "eval later()\n",
        ),
    );
    let output = hgl_in(&["run", &argument(&root), "--target", "hgraph"], &[], &[]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(
        text(&output.stdout),
        "not run: the hgraph target does not write all that demo.app needs yet\n"
    );
    assert_eq!(
        text(&output.stderr),
        format!(
            "{file}:4:5: the hgraph target does not write a handler that selects on a node's own window result yet\n"
        )
    );
}

/// With no SDK named, `hgl run --target hgraph` of an application the
/// target writes says so, and runs nothing: status 2.
#[cfg(feature = "nightly")]
#[test]
fn run_with_no_sdk_named_says_so() {
    let root = scratch("run_no_sdk");
    write(&root, "ticks.hgl", TICKS);
    write(&root, "backtest.hgl", BACKTEST);
    let output = hgl_in(
        &["run", &argument(&root), "--target", "hgraph"],
        &[],
        &["HGL_HGRAPH_SDK", "HGL_HGRAPH_DEPS"],
    );
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(text(&output.stdout), "");
    assert_eq!(
        text(&output.stderr),
        "hgl: demo.ticks.backtest was not run: HGL_HGRAPH_SDK is not set and the executable has no bundled \
         `../libexec/hgraph-sdk`: set it to the install prefix of hgraph's C++ SDK, the directory that holds `lib/cmake/hgraph`\n"
    );
}

/// Whether the C++ SDK is named, and with it the tests that build. Where
/// the ignored tests are run with none named, a test that needs it says
/// so and checks nothing.
fn sdk_named() -> bool {
    let named = std::env::var_os("HGL_HGRAPH_SDK").is_some_and(|named| !named.is_empty());
    if !named {
        eprintln!("HGL_HGRAPH_SDK is not set: there is no C++ SDK to build with");
    }
    named
}

/// The whole route on the SDK: the program is written, the runtime
/// library and the precompiled header are made for the SDK, the units
/// compiled, the executable linked and run, and what it records read
/// back: a test passes, and one fails at its statement with the code
/// of the checked sum's failure. A second run with nothing changed
/// builds nothing.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn the_whole_route_runs_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("route");
    let file = write(&root, "src/calc.hgl", CALC);
    let kept = root.join("build");
    let arguments = [
        "test",
        &file,
        "--target",
        "hgraph",
        "--keep",
        &argument(&kept),
    ];
    let output = hgl_in(&arguments, &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{stdout}{}",
        text(&output.stderr)
    );
    let rows: Vec<&str> = stdout.lines().collect();
    assert_eq!(rows[0], "passed   executable  demo.calc::sums", "{stdout}");
    assert_eq!(
        rows[1], "FAILED   executable  demo.calc::overflows",
        "{stdout}"
    );
    assert!(
        rows[2].starts_with(&format!("    {file}:10:5: "))
            && rows[2].contains("numeric.out_of_range"),
        "{stdout}"
    );
    assert_eq!(
        &rows[3..],
        [
            "rejection cases: 0 passed, 0 failed",
            "executable cases: 1 passed, 1 failed, 0 not run"
        ]
    );

    let executable = kept
        .join("bin")
        .join(format!("test-demo-calc{}", std::env::consts::EXE_SUFFIX));
    let built = fs::metadata(&executable).unwrap().modified().unwrap();
    let again = hgl_in(&arguments, &[], &[]);
    assert_eq!(text(&again.stdout), stdout);
    assert_eq!(
        fs::metadata(&executable).unwrap().modified().unwrap(),
        built,
        "nothing changed, and nothing is linked again"
    );
}

/// EXPR-7: `values[index]`, a child of a fixed list selected by a live
/// index, on the SDK: the child follows the index as it ticks, and the
/// eval's result is `[4, 12]`, as the issue's case has it.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_child_of_a_fixed_list_follows_a_live_index_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("live_index");
    let file = write(
        &root,
        "src/list_dynamic_graph.hgl",
        concat!(
            "module audit.list_dynamic_graph\n",
            "fn item(values: list<i64, 2>, index: i64) -> i64 => values[index]\n",
            "test observed { assert eval item(values: [[4, 8], [5, 12]], index: [0, 1]) == [4, 12] }\n",
        ),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert_eq!(
        stdout,
        "passed   executable  audit.list_dynamic_graph::observed\n\
         rejection cases: 0 passed, 0 failed\n\
         executable cases: 1 passed, 0 failed, 0 not run\n"
    );
}

/// GEN-7: a call a requirement with no result arrow admits,
/// `requires pick(T)`, is of its selected candidate's `i64` in the
/// instance: the local it initialises is written and the test runs
/// (#615, #939).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_required_call_takes_its_candidate_s_result_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("required_result");
    let file = write(
        &root,
        "src/m.hgl",
        concat!(
            "module m\n",
            "operator pick<T, O>(value: T) -> O\n",
            "impl const fn pick(value: i64) -> i64 => value\n",
            "const fn wrapper<T>(value: T) -> bool requires pick(T) {\n",
            "    let ignored = pick(value)\n",
            "    return true\n",
            "}\n",
            "const fn twice<T>(value: T) -> i64 requires pick(T) {\n",
            "    let got = pick(value)\n",
            "    return got + got\n",
            "}\n",
            "test observed {\n",
            "    assert wrapper(1)\n",
            "    assert twice(4) == 8\n",
            "}\n",
        ),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert_eq!(
        stdout,
        "passed   executable  m::observed\n\
         rejection cases: 0 passed, 0 failed\n\
         executable cases: 1 passed, 0 failed, 0 not run\n"
    );
}

/// TYPE-11: a rolling window of an enum and of an ordinary struct holds
/// ordinary V values, oldest first, and publishes its arrivals as V
/// (#964). A window of an enum is hgraph's `TSW` of the enum's C++ type,
/// and one of a struct of the struct's.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn windows_of_enums_and_structs_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("window_enum_struct");
    let enumeration = write(
        &root,
        "src/audit/window_enum.hgl",
        concat!(
            "module audit.window_enum\n",
            "enum Side { buy, sell }\n",
            "fn keep(value: Side) -> rolling_window<Side, 2> { when { return value } }\n",
            "test native_case { assert eval keep(value: [Side.buy, Side.sell]) == [Side.buy, Side.sell] }\n",
            "const fn last(held: list<Side>) -> Side => held[1]\n",
            "fn latest(held: rolling_window<Side, 2>) -> Side { when all_valid(held) { return last(held) } }\n",
            "fn read(value: Side) -> Side => latest(keep(value))\n",
            "test read_case { assert eval read(value: [Side.buy, Side.sell, Side.buy]) == [_, Side.sell, Side.buy] }\n",
            "fn arrived(held: rolling_window<Side, 2>) -> Side { when { return delta_value(held) } }\n",
            "fn arrival(value: Side) -> Side => arrived(keep(value))\n",
            "test delta_case { assert eval arrival(value: [Side.buy, Side.sell]) == [Side.buy, Side.sell] }\n",
        ),
    );
    let structure = write(
        &root,
        "src/audit/window_struct.hgl",
        concat!(
            "module audit.window_struct\n",
            "struct Quote { amount: i64 }\n",
            "fn keep(value: Quote) -> rolling_window<Quote, 2> { when all_valid(value) { return value } }\n",
            "test native_case { assert eval keep(value: [Quote(amount: 4), Quote(amount: 6)]) == [Quote(amount: 4), Quote(amount: 6)] }\n",
            "const fn total(held: list<Quote>) -> i64 => held[0].amount + held[1].amount\n",
            "fn summed(held: rolling_window<Quote, 2>) -> i64 { when all_valid(held) { return total(held) } }\n",
            "fn read(value: Quote) -> i64 => summed(keep(value))\n",
            "test read_case { assert eval read(value: [Quote(amount: 4), Quote(amount: 6), Quote(amount: 1)]) == [_, 10, 7] }\n",
            "fn arrived(held: rolling_window<Quote, 2>) -> Quote { when { return delta_value(held) } }\n",
            "fn arrival(value: Quote) -> Quote => arrived(keep(value))\n",
            "test delta_case { assert eval arrival(value: [Quote(amount: 4), Quote(amount: 6)]) == [Quote(amount: 4), Quote(amount: 6)] }\n",
        ),
    );
    let output = hgl_in(
        &["test", &enumeration, &structure, "--target", "hgraph"],
        &[],
        &[],
    );
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert_eq!(
        stdout,
        "passed   executable  audit.window_enum::native_case\n\
         passed   executable  audit.window_enum::read_case\n\
         passed   executable  audit.window_enum::delta_case\n\
         passed   executable  audit.window_struct::native_case\n\
         passed   executable  audit.window_struct::read_case\n\
         passed   executable  audit.window_struct::delta_case\n\
         rejection cases: 0 passed, 0 failed\n\
         executable cases: 6 passed, 0 failed, 0 not run\n"
    );
}

/// TYPE-14, TYPE-15: a nullable of an ordinary struct is one endpoint,
/// hgraph's `TS<Optional<Quote>>`, that replays and records a present
/// value, then a published null, then a present value again (#965).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_nullable_struct_replays_and_records_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("nullable_struct");
    let file = write(
        &root,
        "src/audit/nullable_struct.hgl",
        concat!(
            "module audit.nullable_struct\n",
            "struct Quote { amount: i64 }\n",
            "fn hold(value: Quote?) -> Quote? => value\n",
            "test native_case { assert eval hold(value: [Quote(amount: 4), null]) == [Quote(amount: 4), null] }\n",
            "test null_first { assert eval hold(value: [null, Quote(amount: 4), Quote(amount: 6)]) == [null, Quote(amount: 4), Quote(amount: 6)] }\n",
            "fn present(value: Quote?) -> bool { when { return value != null } }\n",
            "test null_test { assert eval present(value: [Quote(amount: 4), null, Quote(amount: 1)]) == [true, false, true] }\n",
            "fn amount(value: Quote?) -> i64 { when value != null { return value.amount } }\n",
            "test payload { assert eval amount(value: [Quote(amount: 4), null, Quote(amount: 1)]) == [4, _, 1] }\n",
            "fn changed(value: i64) -> Quote? { when { return delta<Quote>(amount: value) } }\n",
            "test delta_return { assert eval changed(value: [4, 6]) == [Quote(amount: 4), Quote(amount: 6)] }\n",
            "fn mixed() -> Quote? {\n",
            "    yield 0s: Quote(amount: 1)\n",
            "    yield 1s: delta<Quote>(amount: 2)\n",
            "}\n",
            "test yield_mixed { assert eval mixed() == [0s: Quote(amount: 1), 1s: Quote(amount: 2)] }\n",
            "fn only() -> Quote? { yield 0s: delta<Quote>(amount: 3) }\n",
            "test yield_delta { assert eval only() == [0s: Quote(amount: 3)] }\n",
        ),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert_eq!(
        stdout,
        "passed   executable  audit.nullable_struct::native_case\n\
         passed   executable  audit.nullable_struct::null_first\n\
         passed   executable  audit.nullable_struct::null_test\n\
         passed   executable  audit.nullable_struct::payload\n\
         passed   executable  audit.nullable_struct::delta_return\n\
         passed   executable  audit.nullable_struct::yield_mixed\n\
         passed   executable  audit.nullable_struct::yield_delta\n\
         rejection cases: 0 passed, 0 failed\n\
         executable cases: 7 passed, 0 failed, 0 not run\n"
    );
}

/// UNIT-12 and CTRL-5: a `switch` case has no scope of its own, and a
/// case binding read after the `switch` is written: declared around the
/// `switch`, and given its value where the continuing case binds it. The
/// returned paths leave the continuation, so the value the switch gives
/// is the case's: `[12]` for the wiring-time `switch` over the `const`
/// selector, `[12, 5]` for the temporal one, and `11` for the ordinary
/// one.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn case_bindings_read_after_a_switch_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("case_wiring");
    let file = write(
        &root,
        "src/audit/case_wiring.hgl",
        concat!(
            "module audit.case_wiring\n",
            "fn wire_pick(value: i64, const choice: i64) -> i64 {\n",
            "    switch choice {\n",
            "        case 1: let selected = value + 10\n",
            "        default: return value\n",
            "    }\n",
            "    return selected\n",
            "}\n",
            "fn live_pick(value: i64, choice: i64) -> i64 {\n",
            "    switch choice {\n",
            "        case 1: let selected = value + 10\n",
            "        default: return value\n",
            "    }\n",
            "    return selected\n",
            "}\n",
            "const fn value_pick(choice: i64) -> i64 {\n",
            "    switch choice {\n",
            "        case 1: let selected = choice + 10\n",
            "        default: return 0\n",
            "    }\n",
            "    return selected\n",
            "}\n",
            "test wiring { assert eval wire_pick([2], 1) == [12] }\n",
            "test temporal { assert eval live_pick([2, 5], [1, 0]) == [12, 5] }\n",
            "test ordinary { assert value_pick(1) == 11 }\n",
            "const fn nested_pick(a: i64, b: i64) -> i64 {\n",
            "    switch a {\n",
            "        case 1:\n",
            "            switch b {\n",
            "                case 2: let selected = 3\n",
            "                default: return 0\n",
            "            }\n",
            "        default:\n",
            "            return 1\n",
            "    }\n",
            "    return selected\n",
            "}\n",
            "test nested { assert nested_pick(1, 2) == 3 }\n",
        ),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert_eq!(
        stdout,
        "passed   executable  audit.case_wiring::wiring\n\
         passed   executable  audit.case_wiring::temporal\n\
         passed   executable  audit.case_wiring::ordinary\n\
         passed   executable  audit.case_wiring::nested\n\
         rejection cases: 0 passed, 0 failed\n\
         executable cases: 4 passed, 0 failed, 0 not run\n"
    );
}

/// TYPE-17, TEN-2 and TEN-3 through generated C++ against the released SDK.
/// The two zero forms are unordered, arithmetic keeps its form, and mixing
/// forms is an HGL execution failure.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn tenors_use_the_shared_sdk_scalar() {
    if !sdk_named() {
        return;
    }
    let root = scratch("shared_tenor");
    let file = write(
        &root,
        "src/tenors.hgl",
        r#"module demo.tenors
const fn plus(a: tenor, b: tenor) -> tenor => a + b
const fn before(a: tenor, b: tenor) -> bool => a < b
const fn at_most(a: tenor, b: tenor) -> bool => a <= b

test counts {
    assert before(plus(1Y2M, 1D), 1Y2M2D)
    assert before(plus(2B, 1B), 4B)
    assert !at_most(0D, 0B)
    assert !at_most(0B, 0D)
}

test mixed {
    assert at_most(plus(0B, 0D), 0D)
}
"#,
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let report = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{report}{}",
        text(&output.stderr)
    );
    assert!(
        report.contains("passed   executable  demo.tenors::counts"),
        "{report}"
    );
    assert!(
        report.contains("FAILED   executable  demo.tenors::mixed"),
        "{report}"
    );
    assert!(report.contains("tenor.mixed_units"), "{report}");
}

/// #3476, #3689: the output check rejects a directory at an object's
/// path before writing the Ninja manifest or touching the directory.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_directory_at_an_object_path_stops_the_build() {
    if !sdk_named() {
        return;
    }
    let root = scratch("object_directory");
    let file = write(&root, "src/calc.hgl", CALC);
    let kept = root.join("build");
    let object = kept.join("obj/modules/mod-demo-calc.o");
    fs::create_dir_all(&object).unwrap();
    let arguments = [
        "test",
        &file,
        "--target",
        "hgraph",
        "--keep",
        &argument(&kept),
        "--test",
        "sums",
    ];
    let output = hgl_in(&arguments, &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(output.status.code(), Some(2), "{stdout}");
    assert!(
        stdout.starts_with("not run  executable  demo.calc::sums\n"),
        "{stdout}"
    );
    assert!(
        stdout.contains("mod-demo-calc.o is not a regular file"),
        "{stdout}"
    );
    assert!(object.is_dir());
    assert!(!kept.join("build.ninja").exists());
}

/// END-8 and ERR-14: report the HGL place and wording of four failing
/// child reads, and the wording of the generic nullable failure.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn endpoint_read_forms_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("endpoint-read-forms");
    let fixture = include_str!("../../hgl_hgraph/tests/fixtures/demo.endpoint_read_forms.hgl");
    let file = write(&root, "src/demo.endpoint_read_forms.hgl", fixture);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert!(
        stdout.ends_with("executable cases: 0 passed, 5 failed, 0 not run\n"),
        "{stdout}"
    );
    let line = fixture
        .lines()
        .position(|line| line.contains("# consuming read"))
        .expect("the read to which the error points")
        + 1;
    let failure = stdout
        .split_once(
            "FAILED   executable  demo.endpoint_read_forms::a_plain_child_failure_points_to_the_read\n",
        )
        .and_then(|(_, tail)| tail.lines().next());
    assert!(
        failure.is_some_and(|report| report
            .contains("value.unset_read: the child read has no complete value")
            && report.ends_with(&format!(", raised at {file}:{line}"))),
        "{stdout}"
    );
    let child_line = fixture
        .lines()
        .position(|line| line.contains("# consuming scalar child read"))
        .expect("the scalar read to which the error points")
        + 1;
    assert!(
        stdout.contains("FAILED   executable  demo.endpoint_read_forms::unset_child_diagnostic_names_the_child\n")
            && stdout.contains(&format!(", raised at {file}:{child_line}")),
        "{stdout}"
    );
    for (case, marker) in [
        (
            "bound_nested_child_failure_points_to_the_read",
            "# nested bound-child read",
        ),
        (
            "bound_single_child_failure_points_to_the_read",
            "# single bound-child read",
        ),
    ] {
        let line = fixture
            .lines()
            .position(|line| line.contains(marker))
            .expect("the bound-child read to which the error points")
            + 1;
        let failure = stdout
            .split_once(&format!(
                "FAILED   executable  demo.endpoint_read_forms::{case}\n"
            ))
            .and_then(|(_, tail)| tail.lines().next());
        assert!(
            failure.is_some_and(|report| report
                .contains("value.unset_read: the child read has no complete value")
                && report.ends_with(&format!(", raised at {file}:{line}"))),
            "{case}: {stdout}"
        );
    }
    // The generic nullable failure checks its wording only.
    assert!(
        stdout
            .split_once(
                "FAILED   executable  demo.endpoint_read_forms::generic_nullable_child_still_raises_if_unset\n"
            )
            .and_then(|(_, tail)| tail.lines().next())
            .is_some_and(|report| report.contains("value.unset_read: the child read has no complete value")),
        "{stdout}"
    );
}

/// ERR-4, ERR-17. Inspect the report, including the site that survives
/// capture, and allow either member to be the first to fail.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn first_failure_places_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("failure-places");
    let fixture = failure_places::source();
    let file = write(&root, "src/audit.failure_places.hgl", &fixture);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{stdout}{}",
        text(&output.stderr)
    );
    let report = |case: &str| {
        stdout
            .split_once(&format!(
                "FAILED   executable  audit.failure_places::{case}\n"
            ))
            .and_then(|(_, tail)| tail.lines().next())
            .unwrap_or_else(|| panic!("{case}: {stdout}"))
    };
    let place = |marker: &str| {
        let line = fixture
            .lines()
            .position(|row| match marker {
                "gate" => row.trim_start().starts_with("fn gate("),
                "grow" => row.contains("return big * x"),
                _ => row.ends_with(&format!("# site {marker}")),
            })
            .unwrap()
            + 1;
        format!(", raised at {file}:{line}")
    };
    let overflow = "numeric.out_of_range";
    let zero = "numeric.division_by_zero";
    for (case, code, marker) in [
        ("in_value_code", overflow, "multiply"),
        ("through_core", overflow, "scale"),
        ("bad_index", "value.index_out_of_range", "index"),
        ("no_label", "switch.unmatched", "switch"),
        ("in_a_node", overflow, "multiply"),
        ("raised_again", overflow, "multiply"),
        ("raised_data", "ordinary", "read"),
        ("no_label_in_a_node", "switch.unmatched", "switch"),
        ("in_a_source", zero, "tick"),
        ("two_equal_calls", zero, "first"),
        ("after_clear", "value.write_after_invalidate", "write"),
        ("in_stop", zero, "stop"),
        ("bounds", "run.bounds", "bounds"),
        ("branch", overflow, "grow"),
        ("outside_branch", zero, "gate"),
        ("live_position", "value.index_out_of_range", "live"),
        ("write_position", "value.index_out_of_range", "last_write"),
        ("empty_atomic", "value.index_out_of_range", "atomic"),
        ("configuration", "value.index_out_of_range", "configured"),
        ("hook_position", "value.index_out_of_range", "hook"),
        ("temporal_operator", overflow, "temporal"),
        ("node_data", "node data", "result"),
        ("source_data", "source data", "pending"),
    ] {
        let line = report(case);
        assert!(
            line.contains(code) && line.ends_with(&place(marker)),
            "{case}: {line}"
        );
    }
    assert!(report("raised_again").contains("::lines_node@"), "{stdout}");
    assert!(
        !report("two_equal_calls").contains(&place("second")),
        "{stdout}"
    );
    let member = report("two_members");
    assert!(
        (member.contains(zero) && member.ends_with(&place("zero")))
            || (member.contains(overflow) && member.ends_with(&place("large"))),
        "{member}"
    );
}

/// TIME-8 and CAP-4: the first dropped-wake warning names the generated node.
/// Later drops are reported even when the scheduler is passed to a value
/// helper and the HGL node has no explicit stop hook.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn dropped_wake_counts_reach_the_run_log_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("wake-logs");
    let node = write(
        &root,
        "wakes.hgl",
        "module wakes\n\
         const fn ask(scheduler: Scheduler, at: datetime) { schedule(scheduler, at) }\n\
         export fn requests() -> bool {\n\
             inject scheduler, clock\n\
             start { schedule(scheduler, 0us) }\n\
             when scheduled() {\n\
                 ask(scheduler, clock.evaluation_time)\n\
                 ask(scheduler, clock.evaluation_time - 1us)\n\
                 return true\n\
             }\n\
         }\n",
    );
    let app = write(
        &root,
        "wakes.app.hgl",
        "application wakes.main\nuse wakes::{requests}\neval requests()\n",
    );
    let output = hgl_in(&["run", &node, &app, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    let stderr = text(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{stdout}{stderr}");
    assert!(stdout.contains(": 1 publication"), "{stdout}");
    // OUT-1: standard output is the program's, and has none of the log.
    assert!(!stdout.contains("ropped wake"), "{stdout}");
    assert_eq!(
        stderr.matches("Dropped wake requested").count(),
        1,
        "{stderr}"
    );
    assert!(
        stderr
            .lines()
            .any(|line| line.contains("Dropped wake requested by wakes::requests")),
        "{stderr}"
    );
    assert_eq!(
        stderr.matches("Additional dropped wakes totaled 1").count(),
        1,
        "{stderr}"
    );
}

/// TIME-7 and SOURCE-1: whole yields replace a list and delta yields
/// change it. An empty delta on a valid list wakes no reader.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_source_yields_whole_values_and_deltas_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("mixed-yields");
    let module = write(
        &root,
        "src/demo.mixed.hgl",
        r#"module demo.mixed

fn mixed(const step: duration) -> list<i64> {
    yield step: [1, 2]
    yield step: delta<list<i64>>(updated: {2: 3})
    yield step: delta<list<i64>>()
    yield step: [8]
    yield step: delta<list<i64>>(updated: {1: 9})
}

fn read(items: list<i64>) -> i64 {
    when {
        var digits = 0
        for item in items { digits = 10 * digits + item }
        return digits
    }
}

export fn observed(const step: duration) -> i64 => read(mixed(step))

test mixed_in_simulation {
    assert eval observed(step: 20ms) == [20ms: 12, 40ms: 123, 80ms: 8, 100ms: 89]
}
"#,
    );
    let simulated = hgl_in(&["test", &module, "--target", "hgraph"], &[], &[]);
    let report = text(&simulated.stdout);
    assert_eq!(
        simulated.status.code(),
        Some(0),
        "{report}{}",
        text(&simulated.stderr)
    );
    assert!(
        report.ends_with("executable cases: 1 passed, 0 failed, 0 not run\n"),
        "{report}"
    );

    write(
        &root,
        "src/demo.mixed.live.hgl",
        "application demo.mixed.live\n\nuse demo.mixed::{observed}\n\n\
         inject run_config{length: 2s}\nrun observed(step: 20ms)\n",
    );
    let source = argument(&root.join("src"));
    let live = hgl_in(
        &["run", &source, "--application", "demo.mixed.live"],
        &[],
        &[],
    );
    assert_eq!(live.status.code(), Some(0), "{}", text(&live.stderr));
    let report = text(&live.stdout);
    let lines: Vec<_> = report.lines().collect();
    let (summary, publications) = lines.split_last().expect("the run reports its output");
    assert_eq!(
        *summary, "ran demo.mixed.live on hgraph: 4 publications",
        "{report}"
    );
    let values: Vec<_> = publications
        .iter()
        .map(|line| line.split_once("Z  ").expect("a timed publication").1)
        .collect();
    assert_eq!(values, ["12", "123", "8", "89"], "{report}");
}

/// SDOC-9: examples run through the named-test C++ entry, and failures
/// identify the assertion in the original comment.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn runnable_documentation_examples_use_the_named_test_runner() {
    if !sdk_named() {
        return;
    }
    let root = scratch("runnable-documentation-examples");
    let source = include_str!("fixtures/doc_examples.hgl");
    let file = write(&root, "examples.hgl", source);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let listing = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{listing}{}",
        text(&output.stderr)
    );
    assert!(
        listing.contains("FAILED   executable  demo.documentation_examples::Box#example-1"),
        "{listing}"
    );
    let line = source
        .lines()
        .position(|line| line.contains("assert box.value"))
        .unwrap()
        + 1;
    assert!(listing.contains(&format!("{file}:{line}:")), "{listing}");
    assert!(
        listing.ends_with("executable cases: 8 passed, 1 failed, 0 not run\n"),
        "{listing}"
    );
}

/// TST-14 and SDOC-9: giving Core's source makes its tests executable.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn explicitly_supplied_core_examples_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("explicit-core-documentation-examples");
    let file = write(
        &root,
        "core.hgl",
        concat!(
            "/** Core.\n\nExamples:\n    ```hgl\n    assert true\n    ```\n*/\n",
            "module core\n",
            "test supplied { assert true }\n",
        ),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert!(
        stdout.contains("passed   executable  core::[module]#example-1"),
        "{stdout}"
    );
    assert!(
        stdout.contains("passed   executable  core::supplied"),
        "{stdout}"
    );
    assert!(
        stdout.ends_with("executable cases: 2 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

/// SDOC-1 and SDOC-9: an application header's example is a runnable test.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn an_application_header_example_runs_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("application-header-example");
    let file = write(
        &root,
        "app.hgl",
        concat!(
            "/** Runs once.\n\nExamples:\n    ~~~hgl\n    assert one() == 1\n    ~~~\n*/\n",
            "application demo.app\n",
            "const fn one() -> i64 => 1\n",
            "fn started() -> i64 => one()\n",
            "eval started()\n",
        ),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.contains("passed   executable  demo.app::[module]#example-1"),
        "{stdout}"
    );
}

/// SDOC-6: an invalid documentation example cannot affect a production run,
/// including the second parse that applies its argument override.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn running_an_application_ignores_documentation_examples() {
    if !sdk_named() {
        return;
    }
    let root = scratch("application-with-documentation-example");
    // A type error, and a parser error: a helper after the statements.
    let example = "/** Example.\n\nExamples:\n    ```hgl\n    assert 1\n    const fn late() -> bool => true\n    ```\n*/\n";
    let app = format!(
        "application demo.app\n\n{example}fn echo(const value: i64) -> i64 {{\n    yield 1s: value\n}}\n\neval echo(value: 2)\n"
    );
    let file = write(&root, "app.hgl", &app);
    let run = || {
        hgl_in(
            &["run", &file, "--target", "hgraph", "--arg", "value=3"],
            &[],
            &[],
        )
    };
    let with_example = run();
    assert!(
        with_example.status.success(),
        "{}",
        text(&with_example.stderr)
    );
    assert!(text(&with_example.stdout).contains("  3\n"));
    write(
        &root,
        "app.hgl",
        &app.replace(example, &"\n".repeat(example.lines().count())),
    );
    let without_example = run();
    assert!(
        without_example.status.success(),
        "{}",
        text(&without_example.stderr)
    );
    assert_eq!(with_example.stdout, without_example.stdout);
}

/// TST-1 and GEN-16: private declarations belong to their own test, but
/// candidates reach sibling tests and the functions and operators they call.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn named_test_declarations_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("named-test-declarations");
    let file = write(
        &root,
        "local.hgl",
        include_str!("fixtures/test_local_declarations.hgl"),
    );
    let foreign = write(
        &root,
        "foreign.hgl",
        r#"module demo.foreign
use demo.test_local_declarations::{classify, relay, render_relay}
test keeps_production_candidate {
    assert classify(7) == 0
    assert relay(7) == 0
    assert render_relay("[{}]", 7) == "production"
}
"#,
    );
    let output = hgl_in(&["test", &file, &foreign, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert!(
        stdout.ends_with("executable cases: 11 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );

    let directory = root.join("production");
    let build = hgl_in(
        &["build", &file, &foreign, "--out", &argument(&directory)],
        &[],
        &[],
    );
    assert!(build.status.success(), "{}", text(&build.stderr));
    let source = fs::read_to_string(directory.join("modules/mod-demo-test_local_declarations.cpp"))
        .expect("the production module source is written");
    assert!(!source.contains("test_candidates_"), "{source}");
}

/// TST-1: withholding candidates from the application does not skip
/// validation of either a candidate body or another test's assertion.
#[cfg(feature = "nightly")]
#[test]
fn production_commands_report_test_errors_in_modules_with_test_candidates() {
    let root = scratch("test-candidate-production-diagnostics");
    let module = write(
        &root,
        "owner.hgl",
        r#"module demo.diagnostics
export operator kind<T>(value: T) -> i64
impl const fn kind<T>(value: T) -> i64 => 0
export const fn via(value: i64) -> i64 => kind(value)
test declares {
    impl const fn kind(value: i64) -> i64 => value + true
    assert via(1) == 1
}
test rejects {
    assert via(2) == "two"
}
"#,
    );
    let app = write(
        &root,
        "app.hgl",
        r#"application demo.diagnostics.app
use demo.diagnostics::{via}
fn present(const values: list<i64>) -> i64 {
    for value in values { yield 1s: value }
}
eval present(values: [via(7)])
"#,
    );
    for command in ["check", "build", "run"] {
        let output = hgl_in(&[command, &module, &app], &[], &[]);
        let stderr = text(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{command}\n{stderr}");
        assert_eq!(stderr.matches("error[").count(), 2, "{command}\n{stderr}");
        assert!(stderr.contains("`+` takes no `i64` and `bool`"), "{stderr}");
        assert!(stderr.contains("`==` takes no `i64` and `str`"), "{stderr}");
    }
}

/// ERR-9 and TST-1: a report from a declaration survives a test-view
/// reread once, even when two tests in another module call its body.
#[cfg(feature = "nightly")]
#[test]
fn a_test_view_does_not_repeat_an_existing_declaration_error() {
    let root = scratch("test-candidate-diagnostic-reread");
    let provider = write(
        &root,
        "provider.hgl",
        r#"module demo.provider
export operator kind<T>(value: T) -> i64
impl const fn kind<T>(value: T) -> i64 => 0
export const fn broken(value: i64) -> i64 => value + true
"#,
    );
    let tests = write(
        &root,
        "tests.hgl",
        r#"module demo.caller
use demo.provider::{kind, broken}
test first {
    impl const fn kind(value: i64) -> i64 => 1
    assert broken(1) == 1
}
test second {
    assert broken(2) == 2
}
"#,
    );
    let output = hgl_in(&["check", &provider, &tests], &[], &[]);
    let stderr = text(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert_eq!(stderr.matches("error[").count(), 1, "{stderr}");
    assert!(stderr.contains("`+` takes no `i64` and `bool`"), "{stderr}");
}

/// TST-2: an application build omits test units, and a mixed build keeps
/// their code and candidate instances out of the application executable.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn building_tests_preserves_the_applications_production_link() {
    if !sdk_named() {
        return;
    }
    let root = scratch("mixed-test-and-application-link");
    write(
        &root,
        "src/a.hgl",
        r#"module p21.a
export operator kind<T>(value: T) -> i64
impl const fn kind<T>(value: T) -> i64 => 0
export const fn via(value: i64) -> i64 => kind(value)
test a_plain { assert via(7) == 0 }
"#,
    );
    write(
        &root,
        "src/b.hgl",
        r#"module p21.b
use p21.a::{kind, via}
test b_declares {
    impl const fn kind(value: i64) -> i64 => 2
    assert via(7) == 2
}
"#,
    );
    write(
        &root,
        "src/app.hgl",
        r#"application p21.app
use p21.a::{via}
fn present(const values: list<i64>) -> i64 {
    for value in values { yield 1s: value }
}
test app_plain {
    struct AppTestValue { value: i64 }
    const fn app_expected(value: AppTestValue) -> i64 => value.value
    assert app_expected(AppTestValue(value: via(7))) == 0
}
eval present(values: [via(7)])
"#,
    );
    let sources = argument(&root.join("src"));
    let workspace = argument(&root.join("mixed"));
    let build = |directory: &str, options: &[&str]| {
        let mut args = vec![
            "build",
            &sources,
            "--out",
            directory,
            "--format",
            "json",
            "--compile-commands",
        ];
        args.extend_from_slice(options);
        let built = hgl_in(&args, &[], &[]);
        assert!(built.status.success(), "{}", text(&built.stderr));
        serde_json::from_slice::<serde_json::Value>(&built.stdout).unwrap()
    };
    let manifest =
        |directory: &str| fs::read_to_string(Path::new(directory).join("build.ninja")).unwrap();
    let link = |manifest: &str, target: &str| {
        let prefix = format!("build {target}{}: link ", std::env::consts::EXE_SUFFIX);
        manifest
            .lines()
            .find_map(|line| line.strip_prefix(&prefix))
            .unwrap()
            .to_owned()
    };
    let production = argument(&root.join("production"));
    let built = build(&production, &[]);
    let production_units = built["units"].as_array().unwrap();
    // UNIT-1, CEVAL-1: only the unnamed part with record is reached.
    assert_eq!(production_units.as_slice(), ["core", "p21.a", "p21.app"]);
    assert_eq!(built["tests"], serde_json::json!([]));
    let production_manifest = manifest(&production);
    assert!(
        !production_manifest.contains("test-mod-"),
        "{production_manifest}"
    );
    assert!(!root.join("production/modules/test-mod-p21-a.cpp").exists());
    assert!(
        !root
            .join("production/obj/modules/test-mod-p21-a.o")
            .exists()
    );
    assert!(!root.join("production/modules/type-p21-app.h").exists());
    assert!(
        !fs::read_to_string(root.join("production/modules/mod-p21-app.h"))
            .unwrap()
            .contains("AppTestValue")
    );

    let mixed = build(&workspace, &["--tests"]);
    let mixed_manifest = manifest(&workspace);
    let mixed_db = fs::read_to_string(mixed["compileCommands"].as_str().unwrap()).unwrap();
    assert!(mixed_db.contains("test-mod-"));
    let units = mixed["units"].as_array().unwrap();
    for unit in [
        "p21.a",
        "test:p21.a",
        "test:p21.b",
        "p21.app",
        "test:p21.app",
    ] {
        assert_eq!(
            units.iter().filter(|name| *name == unit).count(),
            1,
            "{units:?}"
        );
    }
    assert_eq!(mixed["tests"].as_array().unwrap().len(), 3);
    assert_eq!(
        link(&mixed_manifest, "run/app-p21-app"),
        link(&production_manifest, "run/app-p21-app")
    );
    let other_module_test = link(&mixed_manifest, "bin/test-p21-b");
    assert!(
        other_module_test.contains("obj/modules/test-mod-p21-a.o"),
        "{other_module_test}"
    );
    assert!(
        other_module_test.contains("obj/modules/test-mod-p21-b.o"),
        "{other_module_test}"
    );
    assert!(
        !other_module_test.contains("test-mod-p21-app.o"),
        "{other_module_test}"
    );
    let application_test = link(&mixed_manifest, "bin/test-p21-app");
    assert!(
        application_test.contains("obj/modules/mod-p21-app.o"),
        "{application_test}"
    );
    assert!(
        application_test.contains("obj/modules/test-mod-p21-app.o"),
        "{application_test}"
    );
    let module = fs::read_to_string(root.join("mixed/modules/mod-p21-a.cpp")).unwrap();
    assert!(!module.contains("test_candidates_"), "{module}");

    let runtime = argument(&root.join("runtime"));
    for directory in [&runtime, &workspace] {
        let app = hgl_in(
            &["run", &sources, "--target", "hgraph", "--keep", directory],
            &[],
            &[],
        );
        let stdout = text(&app.stdout);
        assert!(app.status.success(), "{stdout}{}", text(&app.stderr));
        assert!(stdout.contains("  0\n"), "{stdout}");
        assert!(
            stdout.contains("ran p21.app on hgraph: 1 publication"),
            "{stdout}"
        );
    }
    assert_eq!(manifest(&workspace), mixed_manifest);
    let runtime_manifest = manifest(&runtime);
    assert!(
        !runtime_manifest.contains("test-mod-"),
        "{runtime_manifest}"
    );
    assert!(!root.join("runtime/modules/test-mod-p21-a.cpp").exists());

    let tests = hgl_in(
        &[
            "test",
            &sources,
            "--target",
            "hgraph",
            "--keep",
            &workspace,
            "--optimise",
            "normal",
        ],
        &[],
        &[],
    );
    let stdout = text(&tests.stdout);
    assert!(tests.status.success(), "{stdout}{}", text(&tests.stderr));
    for test in ["p21.a::a_plain", "p21.b::b_declares", "p21.app::app_plain"] {
        assert!(
            stdout.contains(&format!("passed   executable  {test}\n")),
            "{stdout}"
        );
    }

    let rebuilt = build(&workspace, &[]);
    assert_eq!(rebuilt["units"], built["units"]);
    assert_eq!(rebuilt["tests"], serde_json::json!([]));
    let rebuilt_manifest = manifest(rebuilt["workspace"].as_str().unwrap());
    assert!(
        !rebuilt_manifest.contains("test-mod-"),
        "{rebuilt_manifest}"
    );
    assert_eq!(manifest(&workspace), mixed_manifest);
    assert_eq!(
        fs::read_to_string(mixed["compileCommands"].as_str().unwrap()).unwrap(),
        mixed_db
    );
    let compile_commands =
        fs::read_to_string(rebuilt["compileCommands"].as_str().unwrap()).unwrap();
    assert!(
        !compile_commands.contains("test-mod-"),
        "{compile_commands}"
    );
}

#[cfg(feature = "nightly")]
fn dependent_pack_program(root: &Path) -> (String, String) {
    let declarations = write(
        root,
        "demo.packdepends.hgl",
        include_str!("hgraph/fixtures/full/packs/demo.packdepends.hgl"),
    );
    let tests = write(
        root,
        "demo.packdepends_tests.hgl",
        include_str!("hgraph/fixtures/full/packs/demo.packdepends_tests.hgl"),
    );
    (declarations, tests)
}

/// FN-8 and GEN-17: the C++ instance accounts for both the static function
/// and the supplied argument shape, even where the body reads neither.
#[cfg(feature = "nightly")]
#[test]
fn dependent_pack_instances_distinguish_callable_and_shape() {
    let root = scratch("dependent-pack-instances");
    let (declarations, tests) = dependent_pack_program(&root);
    let out = root.join("out");
    let output = hgl_in(
        &[
            "emit",
            &declarations,
            &tests,
            "--target",
            "hgraph",
            "--out",
            &argument(&out),
        ],
        &[],
        &[],
    );
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}{}",
        text(&output.stdout),
        text(&output.stderr)
    );
    let written = fs::read_to_string(out.join("modules/mod-demo-packdepends.cpp")).unwrap();
    let instances: Vec<_> = written
        .lines()
        .filter(|line| {
            line.trim_start().starts_with("// call_shape<") && line.contains("the instance")
        })
        .collect();
    assert_eq!(instances.len(), 6, "{instances:?}");
}

/// UNIT-14, EXPR-17, CTRL-17: the arguments of an application's entry
/// run in the body read for copies, so a loop form there that changes
/// the dictionary it reads (by an index assignment, or through a `var`
/// parameter) still reads the entries the dictionary held when it began.
/// Before the fix each read the changed value, 99.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_loop_form_in_an_entry_argument_reads_a_snapshot_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("dictionary-loop-form-entry");
    write(
        &root,
        "demo.apps.hgl",
        concat!(
            "module demo.apps\n",
            "export fn ticks(const values: list<i64>, const every: duration = 1s) -> i64 {\n",
            "    for value in values {\n",
            "        yield every: value\n",
            "    }\n",
            "}\n",
            "export const fn overwrite(var book: dict<i64, i64>) {\n",
            "    book[0] = 99\n",
            "}\n",
        ),
    );
    for (application, change) in [
        ("snapshot_index", "book[k] = 99"),
        ("snapshot_var", "overwrite(book)"),
    ] {
        write(
            &root,
            &format!("demo.apps.{application}.hgl"),
            &format!(
                concat!(
                    "application demo.apps.{application}\n",
                    "use demo.apps::{{ticks, overwrite}}\n",
                    "inject run_config{{length: 10s}}\n",
                    "eval ticks(values: {{\n",
                    "    var book: dict<i64, i64> = {{0: 10}}\n",
                    "    let seen = [for k, v in book: {{\n",
                    "        {change}\n",
                    "        v\n",
                    "    }}]\n",
                    "    seen\n",
                    "}})\n",
                ),
                application = application,
                change = change,
            ),
        );
        let output = hgl_in(
            &[
                "run",
                &argument(&root),
                "--application",
                &format!("demo.apps.{application}"),
            ],
            &[],
            &[],
        );
        let stdout = text(&output.stdout);
        assert_eq!(
            output.status.code(),
            Some(0),
            "{stdout}{}",
            text(&output.stderr)
        );
        assert!(
            stdout.contains("  10\n") && !stdout.contains("99"),
            "{application}: {stdout}"
        );
    }
}

/// MAP-1, RED-1, RED-4 and RED-5: C++ reports the remaining native forms.
/// C++ writes joined keyed maps and growing ordered folds with
/// and without callback captures.
#[cfg(feature = "nightly")]
#[test]
fn native_mapping_forms_decline_cpp_emission() {
    let root = scratch("native-mapping-forms");
    let file = write(
        &root,
        "demo.native_mapping.hgl",
        r#"module demo.native_mapping

fn twice_for_map(item: i64) -> i64 => item * 2
fn sum_for_map(left: i64, right: i64) -> i64 => left + right
const fn fold_digit(accumulated: i64, member: i64) -> i64 => accumulated * 10 + member

export fn keyed_map(values: dict<str, i64>, selected: set<str>) -> dict<str, i64> =>
    map{keys: selected}(twice_for_map, values)
export fn joined_map(left: dict<str, i64>, right: dict<str, i64>) -> dict<str, i64> =>
    map(sum_for_map, left, right)
export fn joined_lists(left: list<i64>, right: list<i64>) -> list<i64> =>
    map(sum_for_map, left, right)
export fn growing_tree(values: list<i64>) -> i64 => reduce(add_, values, 0)
export fn ordered_growing(values: list<i64>) -> i64 => reduce(fold_digit, values, 0)
export fn ordered_captured(values: list<i64>, bias: i64) -> i64 =>
    reduce(fn(accumulated, member) => accumulated * 10 + member + bias, values, 0)
export fn set_tree(values: set<i64>) -> i64 => reduce(add_, values, 0)
export fn dictionary_tree(values: dict<str, i64>) -> i64 => reduce(add_, values, 0)
"#,
    );
    let checked = hgl_in(&["check", &file], &[], &[]);
    assert_eq!(checked.status.code(), Some(0), "{}", text(&checked.stderr));

    let out = root.join("emitted");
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
    let stderr = text(&emitted.stderr);
    assert_eq!(emitted.status.code(), Some(1), "{stderr}");
    assert!(
        !stderr.contains("reduce(fn(accumulated, member)"),
        "{stderr}"
    );
    assert!(
        !stderr.contains("reduce(fold_digit, values, 0)"),
        "{stderr}"
    );
    assert!(!stderr.contains("map{keys: selected}"), "{stderr}");
    // MAP-6: only the call over two split growing lists declines.
    assert_eq!(
        stderr.matches("map(sum_for_map, left, right)").count(),
        1,
        "{stderr}"
    );
    assert_eq!(
        stderr.matches("error[build/target.unsupported]").count(),
        4,
        "{stderr}"
    );
}

/// MAP-1, MAP-2, FN-17: a keyed map and one by fixed position give each child
/// a function whole, bound, returned or read for its keys.
#[cfg(feature = "nightly")]
#[test]
fn maps_that_give_a_function_whole_are_written() {
    let root = scratch("maps-with-functions");
    let file = write(
        &root,
        "demo.maps_with_functions.hgl",
        r#"module demo.maps_with_functions

const fn twice(x: i64) -> i64 => x * 2
fn applied(member: i64, f: fn(i64) -> i64) -> i64 => f(member)
export fn mapped_function(items: dict<i64, i64>) -> dict<i64, i64> => map(applied, items, twice)
export fn mapped_local(items: dict<i64, i64>) -> dict<i64, i64> {
    let r = map(applied, items, twice)
    return r
}
export fn mapped_keys(items: dict<i64, i64>) -> set<i64> => keys(map(applied, items, twice))
export fn fixed_local(items: list<i64, 3>) -> list<i64, 3> {
    let r = map(applied, items, twice)
    return r
}
"#,
    );
    let out = root.join("emitted");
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
    assert!(emitted.status.success(), "{}", text(&emitted.stderr));
    let cpp = fs::read_to_string(out.join("modules/mod-demo-maps_with_functions.cpp")).unwrap();
    assert_eq!(cpp.matches("::hgraph::compiled::map_(").count(), 3, "{cpp}");
}

/// MAP-1, MAP-6: the map over one split growing list is written with no key
/// set and no dictionary publisher.
#[cfg(feature = "nightly")]
#[test]
fn growing_list_map_emits_without_a_key_set() {
    let root = scratch("growing-list-map-emit");
    let file = write(
        &root,
        "demo.growing_map.hgl",
        r#"module demo.growing_map

fn twice(x: i64) -> i64 => x * 2

fn doubled(values: list<i64>) -> list<i64> => map(twice, values)
"#,
    );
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
    assert!(emitted.status.success(), "{}", text(&emitted.stderr));
    let cpp = fs::read_to_string(out.join("modules/mod-demo-growing_map.cpp")).unwrap();
    assert!(cpp.contains("::hgraph::compiled::map_("), "{cpp}");
    assert!(
        cpp.contains("::hgraph::MapKeyArg::None, ::std::nullopt)"),
        "{cpp}"
    );
    assert!(!cpp.contains("published_map_entries"), "{cpp}");
}

/// MAP-2, EXPR-9: an inline dictionary is wired as its typed binding is,
/// a dictionary constant given whole, or split for a member parameter.
#[cfg(feature = "nightly")]
#[test]
fn keyed_map_literals_emit_as_their_typed_bindings() {
    let root = scratch("keyed-map-literals-emit");
    let file = write(
        &root,
        "demo.keyed_map_literals.hgl",
        r#"module demo.keyed_map_literals

fn add_bonus(member: i64, catalog: dict<str, i64>) -> i64 {
    when {
        if valid(catalog["bonus"]) { return member + catalog["bonus"] }
    }
}

fn add_two(member: i64, bonus: i64) -> i64 => member + bonus

export fn inline_catalog(items: dict<str, i64>) -> dict<str, i64> =>
    map(add_bonus, items, {"bonus": 5})

export fn typed_catalog(items: dict<str, i64>) -> dict<str, i64> {
    let catalog: dict<str, i64> = {"bonus": 5}
    return map(add_bonus, items, catalog)
}

export fn split_literal(bonus: i64) -> dict<str, i64> =>
    map(add_two, {"a": 1, "b": 2}, bonus)
"#,
    );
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
    assert!(emitted.status.success(), "{}", text(&emitted.stderr));
    let cpp = fs::read_to_string(out.join("modules/mod-demo-keyed_map_literals.cpp")).unwrap();
    assert_eq!(
        cpp.matches("::hglrt::constant<::hglrt::dict<::hgraph::Str, ::hgraph::Int>, ")
            .count(),
        3,
        "{cpp}"
    );
    // Each graph's one `compiled::map_` call splits at index zero: the array
    // passed as its split argument (`inputs, split, ...`) holds `{0}`.
    for graph in ["inline_catalog", "typed_catalog", "split_literal"] {
        // The graph's namespace opens and closes on lines ending in its name.
        let body = cpp.split(&format!("n_::{graph}_hgl\n")).nth(1).unwrap();
        let calls: Vec<_> = body.split("compiled::map_(wiring_, ").skip(1).collect();
        assert_eq!(calls.len(), 1, "{graph}: {body}");
        let split = calls[0].split(", ").nth(1).unwrap();
        let array = format!("constexpr ::std::array<::std::size_t, 1> {split}{{0}};");
        assert_eq!(body.matches(&array).count(), 1, "{graph}: {body}");
    }
}

/// FN-19, UNIT-13: a module constant computed by a call can be a pack's key.
/// The check succeeds even when C++ cannot yet write the lookup: the constant
/// reader does not follow a loop.
#[cfg(feature = "nightly")]
#[test]
fn pack_entries_with_unread_constant_keys_decline_cpp_emission() {
    let root = scratch("unread-pack-keys");
    let cases = [
        (
            "module_key",
            concat!(
                "const fn name() -> str { var text = \"\"\n for i in 0..<1 { text += \"a\" }\n return text }\n",
                "const key: str = name()\n",
                "const fn fetch<...As>(args: ...{As}) -> i64 => args[key + \"b\"]\n",
                "test example { assert fetch(ab: 1) == 1 }\n",
            ),
        ),
        (
            "generic_key",
            concat!(
                "const fn name() -> str { var text = \"\"\n for i in 0..<1 { text += \"a\" }\n return text }\n",
                "const key: str = name()\n",
                "const fn fetch<const given: str, ...As>(args: ...{As}) -> i64 => args[given]\n",
                "test example { assert fetch<key>(a: 1) == 1 }\n",
            ),
        ),
    ];
    for (name, body) in cases {
        let file = write(
            &root,
            &format!("{name}.hgl"),
            &format!("module {name}\n{body}"),
        );
        let checked = hgl_in(&["check", &file], &[], &[]);
        assert_eq!(
            checked.status.code(),
            Some(0),
            "{name}: {}",
            text(&checked.stderr)
        );
        let out = root.join(name);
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
        let stderr = text(&emitted.stderr);
        assert_eq!(emitted.status.code(), Some(1), "{name}: {stderr}");
        assert!(
            stderr.contains("error[build/target.unsupported]"),
            "{name}: {stderr}"
        );
    }
}

/// FN-19, GEN-13, UNIT-13: a module constant computed by a call that the
/// constant reader follows selects its pack entry, in a body and as a
/// generic argument.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn pack_entries_with_computed_constant_keys_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let _ = formatting::printed_cases(
        "computed-pack-keys",
        "demo.computed_pack_keys",
        concat!(
            "module demo.computed_pack_keys\n",
            "const fn name() -> str => \"a\"\n",
            "const key: str = name()\n",
            "const fn joined<...As>(args: ...{As}) -> i64 => args[key + \"b\"]\n",
            "const fn given<const at: str, ...As>(args: ...{As}) -> i64 => args[at]\n",
            "test module_key { assert joined(a: 1, ab: 2) == 2 }\n",
            "test generic_key { assert given<key>(b: 1, a: 2) == 2 }\n",
        ),
        2,
    );
}

/// ERR-5 and ERR-12: an application's failed build reports the failure at
/// the application's own `bad()` statement (line 6), not at the imported
/// `from_source`.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn contextual_result_reads_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("fallible_forms");
    write(
        &root,
        "demo.fallible.hgl",
        include_str!("../../hgl_hgraph/tests/fixtures/demo.fallible.hgl"),
    );

    let app = write(
        &root,
        "demo.fallible.entry.hgl",
        concat!(
            "application demo.fallible.entry\n",
            "use demo.fallible::{from_source}\n",
            "const fn bad() -> result<i64, error> => err(error(message: \"invalid configuration\", code: \"convert.invalid\"))\n",
            "inject global_state\n",
            "put(global_state, \"start\", {\n",
            "    let value: i64 = bad()\n",
            "    value\n",
            "})\n",
            "eval from_source(input: 1)\n",
        ),
    );
    let output = hgl_in(
        &[
            "run",
            &argument(&root),
            "--target",
            "hgraph",
            "--application",
            "demo.fallible.entry",
        ],
        &[],
        &[],
    );
    assert_eq!(output.status.code(), Some(1), "{}", text(&output.stderr));
    let stderr = text(&output.stderr);
    let expected = format!(
        "hgl: demo.fallible.entry failed: convert.invalid: invalid configuration, raised at {app}:6"
    );
    assert_eq!(stderr.lines().last(), Some(expected.as_str()), "{stderr}");
}

/// RUN-6, UNIT-14: an entry receives the supplied configuration's start;
/// an omitted start is still null when the argument is evaluated.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn an_application_entry_reads_the_run_configuration() {
    if !sdk_named() {
        return;
    }
    let root = scratch("entry_run_config");
    let app = write(
        &root,
        "demo.entry_config.hgl",
        concat!(
            "application demo.entry_config\n",
            "fn chosen(const supplied: datetime?) -> bool {\n",
            "    yield 0s: supplied == null\n",
            "}\n",
            "inject run_config\n",
            "eval chosen(supplied: run_config.start)\n",
        ),
    );
    let omitted = hgl_in(&["run", &app, "--target", "hgraph"], &[], &[]);
    assert_eq!(omitted.status.code(), Some(0), "{}", text(&omitted.stderr));
    assert_eq!(
        text(&omitted.stdout),
        "1970-01-01T00:00:00.000001Z  true\nran demo.entry_config on hgraph: 1 publication\n"
    );
    let supplied = hgl_in(
        &[
            "run",
            &app,
            "--target",
            "hgraph",
            "--config",
            "start=@2026-01-02T00:00:00Z",
        ],
        &[],
        &[],
    );
    assert_eq!(
        supplied.status.code(),
        Some(0),
        "{}",
        text(&supplied.stderr)
    );
    assert_eq!(
        text(&supplied.stdout),
        "2026-01-02T00:00:00Z  false\nran demo.entry_config on hgraph: 1 publication\n"
    );
}

/// CTRL-6: "An unmatched selector uses default or fails." A `switch`
/// over a connection with no `default` fails in the cycle its selector
/// has a value no case has, with `switch.unmatched`, and says the value.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn an_unmatched_connection_selector_fails_the_run() {
    if !sdk_named() {
        return;
    }
    let root = scratch("unmatched_connection");
    let file = write(
        &root,
        "src/demo.routed.hgl",
        concat!(
            "module demo.routed\n",
            "\n",
            "fn routed(route: str, value: i64) -> i64 {\n",
            "    var out = value\n",
            "    switch route {\n",
            "        case \"a\": out = value + 1\n",
            "    }\n",
            "    return out\n",
            "}\n",
            "\n",
            "test another_value {\n",
            "    assert eval routed(route: [\"a\", \"c\"], value: [1, 2]) == [2, 3]\n",
            "}\n",
        ),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    let rows: Vec<&str> = stdout.lines().collect();
    assert_eq!(
        rows[0], "FAILED   executable  demo.routed::another_value",
        "{stdout}"
    );
    assert!(
        rows[1].starts_with(&format!("    {file}:12:5: "))
            && rows[1].contains("no case of the `switch` has the value \"c\""),
        "{stdout}"
    );
}

/// A failing trace comparison of concrete generic structs with inferred fixed
/// list sizes (value-only and mixed) and Boolean value parameters compiles and
/// renders their generic arguments accurately (GEN-13, TYPE-3, TYPE-9, CEVAL-4).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn generic_inferred_size_and_bool_trace_failure_displays_arguments() {
    if !sdk_named() {
        return;
    }
    let root = scratch("generic-inferred-size-display");
    let file = write(
        &root,
        "src/demo.inferred-size-display.hgl",
        concat!(
            "module demo.inferred_size_display\n",
            "struct Sized<N> { items: list<i64, N> }\n",
            "struct Row<T, N> { items: list<T, N> }\n",
            "struct Flagged<const B: bool> { value: i64 }\n",
            "fn copy_sized(p: Sized<2>) -> Sized<2> => p\n",
            "fn copy_row(p: Row<i64, 2>) -> Row<i64, 2> => p\n",
            "fn copy_true(p: Flagged<true>) -> Flagged<true> => p\n",
            "fn copy_false(p: Flagged<false>) -> Flagged<false> => p\n",
            "test sized_mismatch {\n",
            "    assert eval copy_sized(p: [1s: Sized<2>(items: [19, 31])]) == [1s: Sized<2>(items: [19, 32])]\n",
            "}\n",
            "test row_mismatch {\n",
            "    assert eval copy_row(p: [1s: Row<i64, 2>(items: [19, 31])]) == [1s: Row<i64, 2>(items: [19, 32])]\n",
            "}\n",
            "test bool_true_mismatch {\n",
            "    assert eval copy_true(p: [1s: Flagged<true>(value: 1)]) == [1s: Flagged<true>(value: 2)]\n",
            "}\n",
            "test bool_false_mismatch {\n",
            "    assert eval copy_false(p: [1s: Flagged<false>(value: 1)]) == [1s: Flagged<false>(value: 2)]\n",
            "}\n",
        ),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    let stderr = text(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stdout}{stderr}");
    for expected in [
        "demo.inferred_size_display::Sized<2>(items: [19, 31])",
        "demo.inferred_size_display::Row<i64, 2>(items: [19, 31])",
        "demo.inferred_size_display::Flagged<true>(value: 1)",
        "demo.inferred_size_display::Flagged<false>(value: 1)",
    ] {
        assert!(
            stdout.contains(expected),
            "missing `{expected}` in:\n{stdout}"
        );
    }
    assert!(!stdout.contains("Flagged<1>"), "{stdout}");
    assert!(!stdout.contains("Flagged<0>"), "{stdout}");
}

/// A failing trace comparison of a concrete generic struct parameterized by a
/// named or composite `Type` value displays `Type::canonical_spelling` rather
/// than the compiler-local declaration identity (TYPE-18, FMT-5, CEVAL-4).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn generic_type_value_argument_trace_failure_uses_canonical_spelling() {
    if !sdk_named() {
        return;
    }
    let root = scratch("generic-type-value-display");
    let file = write(
        &root,
        "src/demo.type-arg-display.hgl",
        concat!(
            "module demo.type_arg_display\n",
            "struct Descriptor { value: i64 }\n",
            "struct Tagged<const K: Type> { value: i64 }\n",
            "const fn pair() -> list<Descriptor, 2> => [Descriptor(value: 0), Descriptor(value: 1)]\n",
            "fn same_named(value: Tagged<type(Descriptor(value: 0))>) -> Tagged<type(Descriptor(value: 0))> => value\n",
            "fn same_composite(value: Tagged<type(pair())>) -> Tagged<type(pair())> => value\n",
            "test named_type_mismatch {\n",
            "    assert eval same_named(value: [Tagged<type(Descriptor(value: 0))>(value: 1)]) ==\n",
            "        [Tagged<type(Descriptor(value: 0))>(value: 2)]\n",
            "}\n",
            "test composite_type_mismatch {\n",
            "    assert eval same_composite(value: [Tagged<type(pair())>(value: 3)]) ==\n",
            "        [Tagged<type(pair())>(value: 4)]\n",
            "}\n",
        ),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert!(
        stdout.contains("demo.type_arg_display::Tagged<Descriptor>(value: 1)"),
        "{stdout}"
    );
    assert!(
        stdout.contains("demo.type_arg_display::Tagged<list<Descriptor, 2>>(value: 3)"),
        "{stdout}"
    );
    assert!(!stdout.contains("declaration("), "{stdout}");
    assert!(
        stdout.ends_with("executable cases: 0 passed, 2 failed, 0 not run\n"),
        "{stdout}"
    );
}

/// TIME-7: an all_valid observer of a dictionary of scalars reads the writes
/// that the evaluation holds (#4702).
#[cfg(feature = "nightly")]
#[test]
fn keyed_output_observers_of_scalar_dictionaries_hold_their_writes() {
    let root = scratch("keyed-output-observers");
    let source = write(
        &root,
        "src/demo.keyed_output_observers.hgl",
        r#"module demo.keyed_output_observers
export fn observes_all_valid(step: i64) -> dict<i64, i64> {
    inject out
    when {
        if step == 1 { return {5: 1} }
        out = delta<dict<i64, i64>>(updated: {8: step})
        if all_valid(out) { out = delta<dict<i64, i64>>(removed: {8,}) }
    }
}
"#,
    );
    let out = root.join("out");
    let result = hgl_in(
        &[
            "emit",
            &source,
            "--target",
            "hgraph",
            "--out",
            &argument(&out),
        ],
        &[],
        &[],
    );
    assert!(result.status.success(), "{}", text(&result.stderr));
    let cpp = fs::read_to_string(out.join("modules/mod-demo-keyed_output_observers.cpp")).unwrap();
    assert_eq!(cpp.matches("::hglrt::KeyedEvaluation<").count(), 1, "{cpp}");
    assert!(cpp.contains("::hglrt::fn_all_valid(out_)"), "{cpp}");
}

/// TIME-7, END-4: keyed paths that combine `invalidate(out)` with a write or
/// multiple writes stay on the staged path while mutually exclusive single
/// actions remain direct.
#[cfg(feature = "nightly")]
#[test]
fn keyed_invalidation_keeps_staging_for_multiple_writes() {
    let root = scratch("keyed-invalidation-staging");
    let source = write(
        &root,
        "src/demo.keyed_invalidation_staging.hgl",
        r#"module demo.keyed_invalidation_staging
export fn staged_with_invalidation(step: i64) -> dict<i64, set<i64>> {
    inject out
    when {
        if step == 1 { return {1: {10,}} }
        if step == 2 {
            out = delta<dict<i64, set<i64>>>(removed: {1,})
            out = delta<dict<i64, set<i64>>>(updated: {1: delta<set<i64>>(added: {12,})})
        }
        if step == 99 { invalidate(out) }
    }
}

export fn staged_invalidate_then_return(step: i64) -> dict<str, set<i64>> {
    inject out
    when {
        if step == 0 { return {"a": {1, 2}, "z": {8,}} }
        if step == 1 { invalidate(out) }
        return {"a": {1, 2}, "z": {9,}}
    }
}

export fn staged_invalidate_inside_return_literal(step: i64) -> dict<str, set<i64>> {
    inject out
    when {
        return {"a": {1, 2}, "z": {if step > 0 {
            invalidate(out)
            9
        } else { 8 },}}
    }
}

export fn direct_with_invalidation(step: i64) -> dict<i64, set<i64>> {
    inject out
    when {
        if step == 1 { return {1: {10,}} }
        if step == 99 { invalidate(out) }
    }
}

export fn direct_if_else_invalidation(step: i64) -> dict<i64, set<i64>> {
    inject out
    when {
        if step == 1 { out = {1: {10,}} }
        else { invalidate(out) }
    }
}
"#,
    );
    let out = root.join("out");
    let result = hgl_in(
        &[
            "emit",
            &source,
            "--target",
            "hgraph",
            "--out",
            &argument(&out),
        ],
        &[],
        &[],
    );
    assert!(result.status.success(), "{}", text(&result.stderr));
    let cpp =
        fs::read_to_string(out.join("modules/mod-demo-keyed_invalidation_staging.cpp")).unwrap();
    assert_eq!(cpp.matches("::hglrt::KeyedEvaluation<").count(), 3, "{cpp}");
    assert_eq!(
        cpp.matches("::hglrt::fn_invalidate(out_)").count(),
        5,
        "{cpp}"
    );
}

/// TIME-7: an evaluation stages its writes wherever the path can write more
/// than once: a loop, a sequence of writes, or two handlers.
#[cfg(feature = "nightly")]
#[test]
fn keyed_cancelling_shapes_stage_their_writes() {
    let root = scratch("keyed-cancelling-shapes");
    let source = write(
        &root,
        "src/demo.keyed_cancelling_shapes.hgl",
        r#"module demo.keyed_cancelling_shapes
export fn two_handlers(step: i64) -> dict<i64, i64> {
    inject out
    when {
        if step == 1 { return {5: 1} }
        if step == 2 { out = delta<dict<i64, i64>>(updated: {8: 1}) }
    }
    when {
        if step == 2 { out = delta<dict<i64, i64>>(removed: {8,}) }
    }
}

export fn looped(step: i64) -> set<i64> {
    inject out
    when {
        if step == 1 { return {5,} }
        for member in [8] {
            out = delta<set<i64>>(added: {member,})
            out = delta<set<i64>>(removed: {member,})
        }
    }
}

export fn sequenced(step: i64) -> set<i64> {
    inject out
    when {
        if step == 1 { return {5,} }
        if step == 2 {
            out = delta<set<i64>>(removed: {8,})
            out = delta<set<i64>>(added: {8,})
            out = delta<set<i64>>(removed: {8,})
        }
    }
}
"#,
    );
    let out = root.join("out");
    let result = hgl_in(
        &[
            "emit",
            &source,
            "--target",
            "hgraph",
            "--out",
            &argument(&out),
        ],
        &[],
        &[],
    );
    assert!(result.status.success(), "{}", text(&result.stderr));
    let cpp = fs::read_to_string(out.join("modules/mod-demo-keyed_cancelling_shapes.cpp")).unwrap();
    assert_eq!(cpp.matches("::hglrt::KeyedEvaluation<").count(), 3, "{cpp}");
}

/// TIME-7: mutually exclusive writes still use the single-write path.
#[cfg(feature = "nightly")]
#[test]
fn single_keyed_write_needs_no_staging() {
    let root = scratch("single-keyed-write");
    let source = write(
        &root,
        "src/demo.single_keyed_write.hgl",
        r#"module demo.single_keyed_write
export fn selected(step: i64) -> set<i64> {
    inject out
    when {
        if step == 1 { out = delta<set<i64>>(added: {5,}) }
        else { out = delta<set<i64>>(removed: {5,}) }
    }
}
"#,
    );
    let out = root.join("out");
    let result = hgl_in(
        &[
            "emit",
            &source,
            "--target",
            "hgraph",
            "--out",
            &argument(&out),
        ],
        &[],
        &[],
    );
    assert!(result.status.success(), "{}", text(&result.stderr));
    let cpp = fs::read_to_string(out.join("modules/mod-demo-single_keyed_write.cpp")).unwrap();
    assert!(cpp.contains("::hglrt::publish(out_"), "{cpp}");
    assert!(!cpp.contains("KeyedEvaluation"), "{cpp}");
}

/// LEX-12: "The selected run provider checks exact catalog membership and
/// offset consistency." A zone the provider's catalogue does not have,
/// of a `timezone`, a `zoned_time` and a `zoned_datetime`, and an offset
/// that is not the zone's at the instant written, fail where the literal
/// is evaluated; an offset that is the zone's does not.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_zone_literal_is_checked_by_the_run_provider() {
    if !sdk_named() {
        return;
    }
    let root = scratch("zones");
    let file = write(
        &root,
        "src/demo.zones.hgl",
        concat!(
            "module demo.zones\n",
            "test a_zone_not_in_the_catalogue {\n",
            "    let zone = @[Nowhere/Atlantis]\n",
            "    assert zone == zone\n",
            "}\n",
            "test a_time_in_a_zone_not_in_the_catalogue {\n",
            "    let opening = @09:30[Nowhere/Atlantis]\n",
            "    assert opening == opening\n",
            "}\n",
            "test an_instant_in_a_zone_not_in_the_catalogue {\n",
            "    let at = @2026-09-03T09:30+01:00[Nowhere/Atlantis]\n",
            "    assert at == at\n",
            "}\n",
            "test an_offset_the_zone_does_not_have {\n",
            "    let at = @2026-09-03T08:30+00:00[Europe/London]\n",
            "    assert at == at\n",
            "}\n",
            "test an_offset_the_zone_has {\n",
            "    let at = @2026-09-03T09:30+01:00[Europe/London]\n",
            "    assert at == @2026-09-03T09:30+01:00[Europe/London]\n",
            "}\n",
        ),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    let absent = "date_time.zone_resolution: the zone `Nowhere/Atlantis` is not in the run provider's zone catalogue";
    for (test, line, message) in [
        ("a_zone_not_in_the_catalogue", 3, absent),
        ("a_time_in_a_zone_not_in_the_catalogue", 7, absent),
        ("an_instant_in_a_zone_not_in_the_catalogue", 11, absent),
        (
            "an_offset_the_zone_does_not_have",
            15,
            "date_time.zone_resolution: the offset of `2026-09-03T08:30:00` is not the offset of the zone `Europe/London` at that time",
        ),
    ] {
        let row = format!("FAILED   executable  demo.zones::{test}\n    {file}:{line}:");
        let at = stdout
            .find(&row)
            .unwrap_or_else(|| panic!("{row}\n{stdout}"));
        let reason = stdout[at + row.len()..].lines().next().unwrap_or_default();
        assert!(reason.contains(message), "{stdout}");
    }
    assert!(
        stdout.contains("passed   executable  demo.zones::an_offset_the_zone_has"),
        "{stdout}"
    );
}

/// TYPE-2: a `timezone` and a `zoned_time` scalar port replay and record
/// each supplied value, and a delta read of one replays it (hgl-compiler
/// #957); a window of either holds its arrivals (TYPE-11, which #957's
/// scalar connection representation was the only lack for).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn timezone_and_zoned_time_ports_replay_and_record_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("timezone_ports");
    let zone = write(
        &root,
        "src/audit/timezone_trace.hgl",
        concat!(
            "module audit.timezone_trace\n",
            "fn zone(x: timezone) -> timezone => x\n",
            "test native_case { assert eval zone(x: [@[UTC]]) == [@[UTC]] }\n",
        ),
    );
    let time = write(
        &root,
        "src/audit/zoned_time_trace.hgl",
        concat!(
            "module audit.zoned_time_trace\n",
            "fn time_at(x: zoned_time) -> zoned_time => x\n",
            "test native_case { assert eval time_at(x: [@09:30[UTC]]) == [@09:30[UTC]] }\n",
        ),
    );
    let ports = write(
        &root,
        "src/audit/temporal_ports.hgl",
        concat!(
            "module audit.temporal_ports\n",
            "\n",
            "# A supplied timezone or zoned_time replays as the scalar it is,\n",
            "# and its trace records each published value whole (TYPE-2), as a\n",
            "# delta read of it does.\n",
            "fn zone_delta(x: timezone) -> timezone { when { return delta_value(x) } }\n",
            "fn time_delta(x: zoned_time) -> zoned_time { when { return delta_value(x) } }\n",
            "\n",
            "# An ordinary timezone or zoned_time wired as a constant connection\n",
            "# publishes once (FN-3).\n",
            "fn same_zone(held: timezone, supplied: timezone) -> timezone => supplied\n",
            "fn constant_zone(x: timezone) -> timezone => same_zone(x, @[UTC])\n",
            "fn same_time(held: zoned_time, supplied: zoned_time) -> zoned_time => supplied\n",
            "fn constant_time(x: zoned_time) -> zoned_time => same_time(x, @09:30[UTC])\n",
            "\n",
            "# A window of either holds its arrivals and replays them (TYPE-11).\n",
            "fn zone_window(x: timezone) -> rolling_window<timezone, 2> { when { return x } }\n",
            "fn time_window(x: zoned_time) -> rolling_window<zoned_time, 3us, 0s> { when { return x } }\n",
            "\n",
            "test zone_delta_replays {\n",
            "    assert eval zone_delta(x: [@[UTC], @[Europe/London]]) == [@[UTC], @[Europe/London]]\n",
            "}\n",
            "test time_delta_replays {\n",
            "    assert eval time_delta(x: [@09:30[UTC], @10:45[Europe/London]]) ==\n",
            "        [@09:30[UTC], @10:45[Europe/London]]\n",
            "}\n",
            "test a_zone_is_a_constant_connection {\n",
            "    assert eval constant_zone(x: [@[Europe/London]]) == [@[UTC]]\n",
            "}\n",
            "test a_time_is_a_constant_connection {\n",
            "    assert eval constant_time(x: [@10:45[Europe/London]]) == [@09:30[UTC]]\n",
            "}\n",
            "test a_zone_window_records_arrivals {\n",
            "    assert eval zone_window(x: [@[UTC], @[Europe/London]]) == [@[UTC], @[Europe/London]]\n",
            "}\n",
            "test a_time_window_records_arrivals {\n",
            "    assert eval time_window(x: [@09:30[UTC], @10:45[UTC]]) ==\n",
            "        [@09:30[UTC], @10:45[UTC]]\n",
            "}\n",
        ),
    );
    let output = hgl_in(
        &["test", &zone, &time, &ports, "--target", "hgraph"],
        &[],
        &[],
    );
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert_eq!(
        stdout,
        "passed   executable  audit.temporal_ports::zone_delta_replays\n\
         passed   executable  audit.temporal_ports::time_delta_replays\n\
         passed   executable  audit.temporal_ports::a_zone_is_a_constant_connection\n\
         passed   executable  audit.temporal_ports::a_time_is_a_constant_connection\n\
         passed   executable  audit.temporal_ports::a_zone_window_records_arrivals\n\
         passed   executable  audit.temporal_ports::a_time_window_records_arrivals\n\
         passed   executable  audit.timezone_trace::native_case\n\
         passed   executable  audit.zoned_time_trace::native_case\n\
         rejection cases: 0 passed, 0 failed\n\
         executable cases: 8 passed, 0 failed, 0 not run\n"
    );
}

/// CTRL-6: "An unmatched selector uses default or fails": a `switch`
/// with no `default` whose selector no case has fails its test.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn an_unmatched_switch_fails() {
    if !sdk_named() {
        return;
    }
    let root = scratch("unmatched");
    let file = write(
        &root,
        "src/demo.unmatched.hgl",
        concat!(
            "module demo.unmatched\n",
            "const fn matched(x: i64) -> i64 {\n",
            "    var r = 0\n",
            "    switch x {\n",
            "        case 1:\n",
            "            r = 10\n",
            "    }\n",
            "    return r\n",
            "}\n",
            "test matched_one { assert matched(1) == 10 }\n",
            "test unmatched_two { assert matched(2) == 0 }\n",
        ),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(
        stdout.contains("passed   executable  demo.unmatched::matched_one")
            && stdout.contains("FAILED   executable  demo.unmatched::unmatched_two")
            && stdout.contains("no case of the `switch` has the selector's value"),
        "{stdout}"
    );
}

/// TYPE-7: a dynamic enum construction, `Side(written)` with a number
/// known only when it is evaluated, is the member that number is, and
/// fails with the catalogue's `enum.no_member` where it is no member's.
/// The two probes are #961's: the failing number and the zero control.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn an_invalid_dynamic_enum_construction_reports_enum_no_member() {
    if !sdk_named() {
        return;
    }
    let root = scratch("enum-no-member");
    let failing = write(
        &root,
        "audit.enum_dynamic.hgl",
        concat!(
            "module audit.enum_dynamic\n",
            "enum Side { buy, sell }\n",
            "const fn select(written: i64) -> Side => Side(written)\n",
            "test native_case { assert select(100) == Side.buy }\n",
        ),
    );
    let control = write(
        &root,
        "audit.enum_construction_control.hgl",
        concat!(
            "module audit.enum_construction_control\n",
            "enum Side { buy, sell }\n",
            "const fn select(written: i64) -> Side => Side(written)\n",
            "test native_case { assert select(0) == Side.buy }\n",
        ),
    );
    let output = hgl_in(&["test", &failing, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{stdout}{}",
        text(&output.stderr)
    );
    let rows: Vec<&str> = stdout.lines().collect();
    assert_eq!(
        rows[0], "FAILED   executable  audit.enum_dynamic::native_case",
        "{stdout}"
    );
    assert!(
        rows[1].starts_with(&format!("    {failing}:4:"))
            && rows[1].contains("enum.no_member: no member of the enum is numbered 100"),
        "{stdout}"
    );
    assert_eq!(
        &rows[2..],
        [
            "rejection cases: 0 passed, 0 failed",
            "executable cases: 0 passed, 1 failed, 0 not run"
        ],
        "{stdout}"
    );

    let output = hgl_in(&["test", &control, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert_eq!(
        stdout,
        concat!(
            "passed   executable  audit.enum_construction_control::native_case\n",
            "rejection cases: 0 passed, 0 failed\n",
            "executable cases: 1 passed, 0 failed, 0 not run\n",
        ),
        "{stdout}"
    );
}

/// Follow a debugger description with the exact arguments, working directory
/// and environment additions supplied by the driver.
fn run_debug_launch(launch: &Value) -> Output {
    Command::new(launch["executable"].as_str().unwrap())
        .args(
            launch["arguments"]
                .as_array()
                .unwrap()
                .iter()
                .map(|value| value.as_str().unwrap()),
        )
        .current_dir(launch["workingDirectory"].as_str().unwrap())
        .envs(
            launch["environment"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(key, value)| (key, value.as_str().unwrap())),
        )
        .output()
        .unwrap()
}

/// UNIT-14, RUN-1: preparing a debugger launch executes no user code. The
/// described child can run with its debugger's closed stdin and reports each publication.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn builds_an_isolated_debug_application_without_running_it() {
    if !sdk_named() {
        return;
    }
    let root = scratch("debug application");
    write(&root, "ticks.hgl", TICKS);
    write(&root, "backtest.hgl", BACKTEST);
    let builds = root.join("debug builds");
    // The test binary has no release beside it. Only a package stamped
    // for this hgl can supply debug libraries through HGL_HGRAPH_DEBUG.
    let version = std::env::var_os("HGL_HGRAPH_DEBUG")
        .and_then(|directory| fs::read_to_string(Path::new(&directory).join("hgl-debug.txt")).ok());
    let libraries = if version.as_deref().map(str::trim) == Some(env!("CARGO_PKG_VERSION")) {
        "debug"
    } else {
        "optimised"
    };
    let prepare = || {
        let report = hgl_in(
            &["run", &argument(&root), "--debug-build", &argument(&builds)],
            &[],
            &["LD_LIBRARY_PATH"],
        );
        assert!(report.status.success(), "{}", text(&report.stderr));
        assert!(
            text(&report.stderr).starts_with(&format!(
                "hgl: a debug build, with hgraph's {libraries} libraries "
            )),
            "{}",
            text(&report.stderr)
        );
        serde_json::from_slice::<serde_json::Value>(&report.stdout).unwrap()
    };
    let launch = prepare();
    assert_eq!(launch["version"], 1);
    assert_eq!(launch["hgraph"]["libraries"], libraries);
    for prefix in ["sdk", "dependencies"] {
        assert!(Path::new(launch["hgraph"][prefix].as_str().unwrap()).is_dir());
    }
    let executable = launch["executable"].as_str().unwrap();
    #[cfg(target_os = "linux")]
    {
        let directories = launch["environment"]["LD_LIBRARY_PATH"].as_str().unwrap();
        assert!(std::env::split_paths(directories).all(|path| !path.as_os_str().is_empty()));
        check_backtest_line_table(executable);
    }
    let results = std::path::Path::new(launch["arguments"][0].as_str().unwrap());
    assert!(!results.exists());
    // A subsequent session cannot rebuild the executable a debugger is using.
    assert_ne!(prepare()["executable"], executable);
    let run = run_debug_launch(&launch);
    assert!(run.status.success(), "{}", text(&run.stderr));
    assert_eq!(std::fs::read(results).unwrap(), run.stdout);
    assert_eq!(
        text(&run.stdout)
            .lines()
            .filter(|line| line.starts_with("published "))
            .count(),
        3
    );
}

/// Inspect the native addresses a debugger can bind to (RUN-1). Line 18 is
/// an assignment in count_of, which this application never wires.
#[cfg(target_os = "linux")]
fn check_backtest_line_table(executable: &str) {
    let dump = Command::new("readelf")
        .args(["--debug-dump=decodedline", executable])
        .env("LC_ALL", "C")
        .output()
        .expect("GNU readelf reads the SDK executable");
    assert!(dump.status.success(), "{}", text(&dump.stderr));
    let table = text(&dump.stdout);
    let count_line = TICKS
        .lines()
        .position(|line| line.trim() == "count += 1")
        .unwrap()
        + 1;
    let mut count_addresses = Vec::new();
    for (file, source) in [("ticks.hgl", TICKS), ("backtest.hgl", BACKTEST)] {
        let end = source.lines().count();
        let mut seen = false;
        for row in table.lines() {
            let mut fields = row.split_whitespace();
            if fields.next() != Some(file) {
                continue;
            }
            // A dash ends a DWARF line sequence and has no source line.
            let number = fields.next().unwrap();
            if number == "-" {
                continue;
            }
            let line: usize = number.parse().unwrap();
            seen = true;
            assert!((1..=end).contains(&line), "{file} has {end} lines: {row}");
            if file == "ticks.hgl" && line == count_line {
                count_addresses.push(fields.next().unwrap());
            }
        }
        assert!(seen, "no line entries for {file}");
    }
    assert!(!count_addresses.is_empty(), "no address for count += 1");
    let symbols = Command::new("addr2line")
        .args(["--functions", "--demangle", "--exe", executable])
        .args(&count_addresses)
        .output()
        .expect("GNU addr2line reads the breakpoint addresses");
    assert!(symbols.status.success(), "{}", text(&symbols.stderr));
    let locations = text(&symbols.stdout);
    let owners: Vec<_> = locations.lines().step_by(2).collect();
    assert_eq!(owners.len(), count_addresses.len());
    assert!(
        owners
            .iter()
            .all(|name| name.contains("::count_of_hgl::impl_::eval(")),
        "{locations}"
    );
}

/// RUN-2, RUN-6: inserting a configuration or replacing a multiline one
/// keeps the native bounds and entry call on the eval line the user sees.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn debug_overrides_keep_the_on_disk_eval_line() {
    if !sdk_named() {
        return;
    }
    let root = scratch("debug overrides");
    write(&root, "ticks.hgl", TICKS);
    for inject in ["", "inject run_config{\n    length: 2s\n}\n"] {
        let app = format!(
            "application demo.backtest\nuse demo.ticks::{{doubled}}\n{inject}eval doubled(values: [1, 2])\n"
        );
        let file = write(&root, "entry.hgl", &app);
        let result = hgl_in(
            &[
                "run",
                &argument(&root),
                "--config",
                "length=4s",
                "--arg",
                "values=[3]",
                "--debug-build",
                &argument(&root.join("builds")),
            ],
            &[],
            &[],
        );
        assert!(result.status.success(), "{}", text(&result.stderr));
        let manifest: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        let executable = std::path::Path::new(manifest["executable"].as_str().unwrap());
        let build = executable.parent().unwrap().parent().unwrap();
        let unit = fs::read_to_string(build.join("modules/mod-demo-backtest.cpp")).unwrap();
        let eval_line = app.lines().count();
        assert!(unit.contains(&format!("demo.backtest, line {eval_line}: `eval`")));
        let directive = format!("#line {eval_line} {file:?}");
        let preceding = |code: &str| {
            unit.lines()
                .zip(unit.lines().skip(1))
                .find_map(|(before, line)| line.contains(code).then_some(before))
                .unwrap()
        };
        assert_eq!(preceding("::Bounds bounds_ ="), directive);
        assert_eq!(preceding("::record_hgl::"), directive);
        let config = preceding("::RunConfig run_config_hgl =");
        if inject.is_empty() {
            assert!(
                config.ends_with(r#""modules/mod-demo-backtest.cpp""#),
                "{config}"
            );
        } else {
            assert_eq!(config, format!("#line 3 {file:?}"));
        }
        assert_eq!(fs::read_to_string(file).unwrap(), app);
    }
}

/// A rejected debug build has no launch description on stdout.
#[test]
fn a_rejected_debug_application_has_no_launch_description() {
    let root = scratch("rejected debug build");
    write(
        &root,
        "backtest.hgl",
        "application demo.backtest\neval unknown()\n",
    );
    let report = hgl_in(
        &[
            "run",
            &argument(&root),
            "--debug-build",
            &argument(&root.join("build")),
        ],
        &[],
        &[],
    );
    assert!(!report.status.success());
    assert!(report.stdout.is_empty());
    assert!(text(&report.stderr).contains("unknown"));
    assert!(!root.join("build").exists());
}

/// A valid application that cannot be built because no SDK is named
/// exits with status 2 and reports why it was not run.
#[cfg(feature = "nightly")]
#[test]
fn an_application_is_not_run_without_an_sdk() {
    let root = scratch("application_no_sdk");
    write(&root, "ticks.hgl", TICKS);
    write(&root, "backtest.hgl", BACKTEST);
    let output = hgl_in(
        &["run", &argument(&root), "--target", "hgraph"],
        &[],
        &["HGL_HGRAPH_SDK", "HGL_HGRAPH_DEPS"],
    );
    let stderr = text(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "{stderr}");
    assert_eq!(text(&output.stdout), "");
    assert!(
        stderr.starts_with("hgl: demo.ticks.backtest was not run: HGL_HGRAPH_SDK is not set"),
        "{stderr}"
    );
}

/// UNIT-14, RUN-1: an application runs on the SDK, and its output is
/// printed: a line for each publication of its entry's result, in time
/// order, its instant and then what was published (core's CRUN-8). The
/// run's store holds what the application put there before its run
/// (CRUN-7), and what a graph put there as it was built (FN-9). An entry
/// with no result has no output. A run that fails has none either
/// (CRUN-6), and says why: status 1. What was written for the run is kept
/// where `--keep` says, and what starts the application may replace an
/// argument of its entry (RUN-2).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn an_application_runs_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("applications");
    write(&root, "ticks.hgl", TICKS);
    for (name, text) in [
        ("backtest.hgl", BACKTEST),
        ("stored.hgl", STORED),
        ("seeded.hgl", SEEDED),
        ("silent.hgl", SILENT),
        ("broken.hgl", BROKEN),
        ("later.hgl", LATER),
        ("both.hgl", BOTH),
        ("live.hgl", LIVE),
        ("started.hgl", STARTED),
    ] {
        write(&root, name, text);
    }
    let kept = root.join("build");
    let run = |application: &str, more: &[&str]| {
        let mut arguments = vec![
            "run",
            root.to_str().unwrap(),
            "--target",
            "hgraph",
            "--application",
            application,
            "--keep",
            kept.to_str().unwrap(),
        ];
        arguments.extend(more);
        hgl_in(&arguments, &[], &[])
    };
    let output = run("demo.ticks.backtest", &[]);
    assert_eq!(
        text(&output.stdout),
        concat!(
            "1970-01-01T00:00:01.000001Z  2\n",
            "1970-01-01T00:00:02.000001Z  4\n",
            "1970-01-01T00:00:03.000001Z  6\n",
            "ran demo.ticks.backtest on hgraph: 3 publications\n",
        ),
        "{}",
        text(&output.stderr)
    );
    assert_eq!(output.status.code(), Some(0));
    assert!(
        kept.join("applications/app-demo-ticks-backtest.cpp")
            .is_file()
    );
    assert!(
        kept.join(format!(
            "run/app-demo-ticks-backtest{}",
            std::env::consts::EXE_SUFFIX
        ))
        .is_file()
    );

    // RUN-2: an argument replaced.
    let output = run("demo.ticks.backtest", &["--arg", "values=[5]"]);
    assert_eq!(
        text(&output.stdout),
        "1970-01-01T00:00:01.000001Z  10\nran demo.ticks.backtest on hgraph: 1 publication\n",
        "{}",
        text(&output.stderr)
    );

    for application in ["demo.ticks.stored", "demo.ticks.seeded"] {
        let output = run(application, &[]);
        let step = if application == "demo.ticks.stored" {
            1
        } else {
            2
        };
        assert_eq!(
            text(&output.stdout),
            format!(
                "1970-01-01T00:00:0{}.000001Z  1\n1970-01-01T00:00:0{}.000001Z  2\n\
                 ran {application} on hgraph: 2 publications\n",
                step,
                2 * step
            ),
            "{}",
            text(&output.stderr)
        );
        assert_eq!(output.status.code(), Some(0));
    }

    let output = run("demo.ticks.silent", &[]);
    assert_eq!(
        text(&output.stdout),
        "ran demo.ticks.silent on hgraph: its entry has no result\n"
    );
    assert_eq!(output.status.code(), Some(0));

    for (application, code) in [
        ("demo.ticks.broken", "numeric.division_by_zero"),
        ("demo.ticks.both", "run.end_and_length"),
    ] {
        let output = run(application, &[]);
        assert_eq!(output.status.code(), Some(1));
        assert_eq!(text(&output.stdout), "");
        let said = text(&output.stderr);
        let last = said.lines().last().unwrap_or("");
        assert!(
            last.starts_with(&format!("hgl: {application} failed: {code}: ")),
            "{said}"
        );
        if code == "run.end_and_length" {
            // ERR-17.5: bounds fail at the eval, after the injected configuration.
            let file = root.join("both.hgl");
            assert!(
                last.ends_with(&format!(", raised at {}:6", file.display())),
                "{said}"
            );
        }
    }

    // CRUN-2: the run's own start, and an end that is exclusive; a field
    // replaced (RUN-2).
    let output = run("demo.ticks.later", &[]);
    assert_eq!(
        text(&output.stdout),
        concat!(
            "2026-01-02T00:00:01Z  2\n",
            "2026-01-02T00:00:02Z  4\n",
            "ran demo.ticks.later on hgraph: 2 publications\n",
        ),
        "{}",
        text(&output.stderr)
    );
    let output = run("demo.ticks.later", &["--config", "length=2s"]);
    assert_eq!(
        text(&output.stdout),
        "2026-01-02T00:00:01Z  2\nran demo.ticks.later on hgraph: 1 publication\n",
        "{}",
        text(&output.stderr)
    );

    // RUN-6: `run_config` reads the configuration as supplied: the
    // application's defaults, then a start supplied over them, and an end
    // supplied, which replaces the default length.
    let output = run("demo.ticks.started", &[]);
    assert_eq!(
        text(&output.stdout),
        "1970-01-01T00:00:01.000001Z  false\n1970-01-01T00:00:02.000001Z  false\n\
         ran demo.ticks.started on hgraph: 2 publications\n",
        "{}",
        text(&output.stderr)
    );
    let opening = ["--config", "start=@2026-01-02T00:00:00Z"];
    let output = run("demo.ticks.started", &opening);
    assert_eq!(
        text(&output.stdout),
        "2026-01-02T00:00:01Z  true\n2026-01-02T00:00:02Z  true\n\
         ran demo.ticks.started on hgraph: 2 publications\n",
        "{}",
        text(&output.stderr)
    );
    let output = run(
        "demo.ticks.started",
        &[
            opening[0],
            opening[1],
            "--config",
            "end=@2026-01-02T00:00:02Z",
        ],
    );
    assert_eq!(
        text(&output.stdout),
        "2026-01-02T00:00:01Z  true\nran demo.ticks.started on hgraph: 1 publication\n",
        "{}",
        text(&output.stderr)
    );

    // RUN-3, CRUN-5: in real time it ends at its end, counting from 1 at
    // the host clock's pace.
    let output = run("demo.ticks.live", &[]);
    let printed = text(&output.stdout);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    let lines: Vec<&str> = printed.lines().collect();
    let (summary, published) = lines.split_last().expect("something is printed");
    assert!(!published.is_empty() && published.len() <= 5, "{printed}");
    for (position, line) in published.iter().enumerate() {
        assert!(line.ends_with(&format!("Z  {}", position + 1)), "{printed}");
    }
    assert!(
        summary.starts_with("ran demo.ticks.live on hgraph: "),
        "{printed}"
    );
}

/// UNIT-1, UNIT-2. A case-insensitive filesystem keeps both builds,
/// including the executable of a path ending in `.app` on macOS.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn case_distinct_module_paths_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let fixtures = hgl_test_paths::path!("CARGO_MANIFEST_DIR")
        .join("../hgl_hgraph/tests/fixtures/module-stems/case");
    let kept = scratch("case_distinct_module_build");
    let output = hgl_in(
        &[
            "test",
            "--target",
            "hgraph",
            "--keep",
            &argument(&kept),
            &argument(&fixtures),
        ],
        &[],
        &[],
    );
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    let printed = text(&output.stdout);
    assert!(
        printed.contains("passed   executable  tm.Pricing.App::upper_price"),
        "{printed}"
    );
    assert!(
        printed.contains("passed   executable  tm.pricing.app::lower_price"),
        "{printed}"
    );
    assert!(
        printed.contains("executable cases: 2 passed, 0 failed, 0 not run"),
        "{printed}"
    );
    let suffix = std::env::consts::EXE_SUFFIX;
    for name in ["tm-+pricing-+app", "tm-pricing-app"] {
        for artifact in [
            format!("bin/test-{name}{suffix}"),
            format!("obj/modules/mod-{name}.o"),
            format!("obj/tests/test-{name}.o"),
        ] {
            assert!(kept.join(&artifact).is_file(), "missing {artifact}");
        }
    }
    let mut results: Vec<_> = fs::read_dir(kept.join("results"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    results.sort();
    assert_eq!(results.len(), 2);
    assert!(
        results[0].starts_with("test-tm-+pricing-+app."),
        "{results:?}"
    );
    assert!(
        results[1].starts_with("test-tm-pricing-app."),
        "{results:?}"
    );
}

/// UNIT-14: application paths stay visible, while their files have
/// distinct stems. The `.app` case also exercises launch on macOS,
/// which treats a dotted `.app` filename as a bundle.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn applications_with_extension_like_names_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("application_filenames");
    let kept = root.join("build");
    let cases = [
        ("demo.pricing.app", "app-demo-pricing-app", 11),
        ("demo.pricing.exe", "app-demo-pricing-exe", 12),
        ("demo.pricing.so", "app-demo-pricing-so", 13),
        ("a.b_c", "app-a-b_c", 21),
        ("a_b.c", "app-a_b-c", 22),
        ("a.B_c", "app-a-+b_c", 23),
    ];
    for (index, (path, _, value)) in cases.iter().enumerate() {
        let test = if *path == "demo.pricing.app" {
            "test artifact_identity { assert true }\n"
        } else {
            ""
        };
        write(
            &root,
            &format!("case-{index}.hgl"),
            &format!(
                "application {path}\n\
                 struct Quote {{ cents: i64 }}\n\
                 fn price(const item: Quote) -> i64 {{ yield 0s: item.cents }}\n\
                 {test}eval price(item: Quote(cents: {value}))\n"
            ),
        );
    }
    let suffix = std::env::consts::EXE_SUFFIX;
    for (path, stem, value) in cases {
        let output = hgl_in(
            &[
                "run",
                &argument(&root),
                "--target",
                "hgraph",
                "--keep",
                &argument(&kept),
                "--application",
                path,
            ],
            &[],
            &[],
        );
        assert_eq!(
            output.status.code(),
            Some(0),
            "{path}: {}",
            text(&output.stderr)
        );
        assert_eq!(
            text(&output.stdout),
            format!("1970-01-01T00:00:00.000001Z  {value}\nran {path} on hgraph: 1 publication\n"),
        );
        let name = stem.strip_prefix("app-").unwrap();
        for artifact in [
            format!("applications/{stem}.cpp"),
            format!("modules/mod-{name}.cpp"),
            format!("modules/mod-{name}.h"),
            format!("modules/type-{name}.h"),
            format!("obj/applications/{stem}.o"),
            format!("obj/modules/mod-{name}.o"),
            format!("results/{stem}.run.txt"),
            format!("run/{stem}{suffix}"),
        ] {
            assert!(kept.join(&artifact).is_file(), "{path}: missing {artifact}");
        }
    }

    let tests = hgl_in(
        &[
            "test",
            &argument(&root),
            "--target",
            "hgraph",
            "--keep",
            &argument(&kept),
            "--test",
            "artifact_identity",
        ],
        &[],
        &[],
    );
    assert_eq!(tests.status.code(), Some(0), "{}", text(&tests.stderr));
    assert!(
        text(&tests.stdout).contains("passed   executable  demo.pricing.app::artifact_identity")
    );
    let kept = kept.join(".hgl-tests");
    assert!(kept.join("tests/test-demo-pricing-app.cpp").is_file());
    assert!(
        kept.join(format!("bin/test-demo-pricing-app{suffix}"))
            .is_file()
    );
    assert!(kept.join("results/test-demo-pricing-app.0.txt").is_file());
}

/// An application of `ticks` whose arguments and configuration are
/// replaced together.
const PACED: &str = concat!(
    "application demo.ticks.paced\n",
    "\n",
    "use demo.ticks::{ticks}\n",
    "\n",
    "inject run_config{length: 10s}\n",
    "eval ticks(values: [1, 2, 3])\n",
);

/// A module with an entry that takes an enum, and a generic one.
const SIDES: &str = concat!(
    "module demo.sides\n",
    "\n",
    "export enum Side { buy, sell }\n",
    "\n",
    "export fn sided(const side: Side, const upto: i64 = 2) -> i64 {\n",
    "    cache count: i64 = 0\n",
    "    while count < upto {\n",
    "        count += 1\n",
    "        yield 1s: if side == .buy { count } else { -count }\n",
    "    }\n",
    "}\n",
    "\n",
    "export fn echo<T>(const value: T) -> T {\n",
    "    yield 1s: value\n",
    "}\n",
    "export fn second<T, U, const N: i64>(const tag: T, const value: U) -> U { yield 1s: value }\n",
    "export fn emit<const N: i64, const M: i64 = 2>(const value: i64 = 1) -> i64 { yield 1s: value }\n",
);

/// The applications of `SIDES`: of the enum's entry; of the generic one,
/// whose `T` its argument makes an `i64`, a `Side` and an `f64`.
const SIDED: [(&str, &str); 6] = [
    (
        "omitted.hgl",
        "application demo.sides.omitted\n\nuse demo.sides::{emit}\n\neval emit(N: 4)\n",
    ),
    (
        "suffix.hgl",
        "application demo.sides.suffix\n\nuse demo.sides::{second}\n\neval second<i64>(1, 2.5, N: 4)\n",
    ),
    (
        "sided.hgl",
        "application demo.sides.sided\n\nuse demo.sides::{sided}\n\neval sided(side: .buy)\n",
    ),
    (
        "echoed.hgl",
        "application demo.sides.echoed\n\nuse demo.sides::{echo}\n\neval echo(value: 3)\n",
    ),
    (
        "member.hgl",
        "application demo.sides.member\n\nuse demo.sides::{echo, Side}\n\neval echo(value: Side.buy)\n",
    ),
    (
        "real.hgl",
        "application demo.sides.real\n\nuse demo.sides::{echo}\n\neval echo(value: 2.5)\n",
    ),
];

/// RUN-2: the replaced arguments and the replaced field are what the
/// application runs with, "and what the application writes is the
/// default". A replacement is read as the argument it replaces was
/// expected: with the `Side` and the `f64` the application's own
/// argument made the entry's `T`, `.sell` is a member (TYPE-7) and `3`
/// an `f64` (EXPR-5). The target is hgraph where none is named.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn an_application_runs_with_what_starts_it_replaces() {
    if !sdk_named() {
        return;
    }
    let root = scratch("replaced");
    write(&root, "ticks.hgl", TICKS);
    write(&root, "paced.hgl", PACED);
    write(&root, "sides.hgl", SIDES);
    for (name, text) in SIDED {
        write(&root, name, text);
    }
    let run = |application: &str, more: &[&str]| {
        let mut arguments = vec!["run", root.to_str().unwrap(), "--application", application];
        arguments.extend(more);
        hgl_in(&arguments, &[], &[])
    };
    // As written: `ticks(values: [1, 2, 3])` a second apart, for 10s.
    let output = run(
        "demo.ticks.paced",
        &[
            "--arg",
            "values=[1, 2, 3, 4, 5]",
            "--arg",
            "every=500ms",
            "--config",
            "length=2s",
        ],
    );
    assert_eq!(
        text(&output.stdout),
        concat!(
            "1970-01-01T00:00:00.500001Z  1\n",
            "1970-01-01T00:00:01.000001Z  2\n",
            "1970-01-01T00:00:01.500001Z  3\n",
            "ran demo.ticks.paced on hgraph: 3 publications\n",
        ),
        "{}",
        text(&output.stderr)
    );
    assert_eq!(output.status.code(), Some(0));
    let output = run("demo.sides.sided", &["--arg", "side=.sell"]);
    assert_eq!(
        text(&output.stdout),
        concat!(
            "1970-01-01T00:00:01.000001Z  -1\n",
            "1970-01-01T00:00:02.000001Z  -2\n",
            "ran demo.sides.sided on hgraph: 2 publications\n",
        ),
        "{}",
        text(&output.stderr)
    );
    let output = run("demo.sides.echoed", &["--arg", "value=4 + 1"]);
    assert_eq!(
        text(&output.stdout),
        "1970-01-01T00:00:01.000001Z  5\nran demo.sides.echoed on hgraph: 1 publication\n",
        "{}",
        text(&output.stderr)
    );
    let output = run("demo.sides.member", &["--arg", "value=.sell"]);
    assert_eq!(
        text(&output.stdout),
        "1970-01-01T00:00:01.000001Z  Side.sell\nran demo.sides.member on hgraph: 1 publication\n",
        "{}",
        text(&output.stderr)
    );
    let output = run("demo.sides.real", &["--arg", "value=3"]);
    assert_eq!(
        text(&output.stdout),
        "1970-01-01T00:00:01.000001Z  3.0\nran demo.sides.real on hgraph: 1 publication\n",
        "{}",
        text(&output.stderr)
    );
    // RUN-2, GEN-8c: the reread keeps N by name and still makes 3 an f64.
    let output = run("demo.sides.suffix", &["--arg", "value=3"]);
    assert_eq!(
        text(&output.stdout),
        "1970-01-01T00:00:01.000001Z  3.0\nran demo.sides.suffix on hgraph: 1 publication\n",
        "{}",
        text(&output.stderr)
    );
    // RUN-2, GEN-8c, GEN-8d: the guarded reread moves N to reach M's
    // default. The override then supplies the first ordinary argument.
    let output = run("demo.sides.omitted", &["--arg", "value=3"]);
    assert_eq!(
        text(&output.stdout),
        "1970-01-01T00:00:01.000001Z  3\nran demo.sides.omitted on hgraph: 1 publication\n",
        "{}",
        text(&output.stderr)
    );
    // With nothing replaced it runs as it is written.
    let output = run("demo.ticks.paced", &[]);
    assert_eq!(
        text(&output.stdout),
        concat!(
            "1970-01-01T00:00:01.000001Z  1\n",
            "1970-01-01T00:00:02.000001Z  2\n",
            "1970-01-01T00:00:03.000001Z  3\n",
            "ran demo.ticks.paced on hgraph: 3 publications\n",
        )
    );
}

/// RUN-3: an interrupt of `hgl` alone, a signal its executable does not
/// get, stops a run in real time all the same: `hgl` passes it on, and
/// prints what the run recorded up to then. Needs the SDK, as above, and
/// a system with `kill`.
#[cfg(unix)]
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn an_interrupt_of_hgl_alone_stops_a_run_in_real_time() {
    if !sdk_named() {
        return;
    }
    let root = scratch("interrupted");
    write(&root, "ticks.hgl", TICKS);
    write(&root, "endless.hgl", ENDLESS);
    let kept = root.join("build");
    let results = kept.join("results/app-demo-ticks-endless.run.txt");
    // Build in the workspace that `run` will reuse so the startup hang
    // guard excludes compilation and any wait for the toolchain lock.
    let sources = argument(&root);
    let workspace = argument(&kept);
    let built = hgl_in(
        &["build", &sources, "--target", "hgraph", "--out", &workspace],
        &[],
        &[],
    );
    assert!(built.status.success(), "{}", text(&built.stderr));
    let mut child = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"))
        .args(["run", &sources, "--target", "hgraph", "--keep", &workspace])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("the hgl binary runs");
    // Only interrupt once the application has recorded its start.
    let started = std::time::Instant::now();
    loop {
        let recorded = fs::read_to_string(&results).unwrap_or_default();
        if recorded.starts_with("start\n") {
            break;
        }
        if started.elapsed() >= std::time::Duration::from_secs(120)
            || child.try_wait().expect("hgl can be polled").is_some()
        {
            let _ = child.kill();
            let output = child.wait_with_output().expect("hgl ends");
            panic!("the application never started: {}", text(&output.stderr));
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    // To `hgl` alone: its process, and not its group.
    let sent = Command::new("kill")
        .args(["-INT", &child.id().to_string()])
        .status()
        .expect("`kill` runs");
    assert!(sent.success());
    let output = child.wait_with_output().expect("hgl ends");
    let printed = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{printed}{}",
        text(&output.stderr)
    );
    let lines: Vec<&str> = printed.lines().collect();
    let (summary, published) = lines.split_last().expect("something is printed");
    // It counted from 1 for as long as it ran. The host can receive the
    // stop before the engine publishes its first value.
    for (position, line) in published.iter().enumerate() {
        assert!(line.ends_with(&format!("Z  {}", position + 1)), "{printed}");
    }
    assert!(
        summary.starts_with("ran demo.ticks.endless on hgraph until it was stopped: "),
        "{printed}"
    );
}

/// RUN-4 and CRUN-6 on the SDK: a graph wiring failure reports the
/// construction phase without losing its code or HGL source location.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_construction_failure_reports_its_phase_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("construction_failure");
    let file = write(
        &root,
        "audit.construction.hgl",
        concat!(
            "application audit.construction\n",
            "\n",
            "fn ticks(const value: i64) -> i64 { yield 1us: value }\n",
            "fn entry() -> i64 {\n",
            "    inject global_state\n",
            "    return ticks(value: get<i64>(global_state, \"seed\"))\n",
            "}\n",
            "\n",
            "eval entry()\n",
        ),
    );
    let output = hgl_in(&["run", &argument(&root), "--target", "hgraph"], &[], &[]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let stderr = text(&output.stderr);
    let last = stderr.lines().last().unwrap_or("");
    assert!(
        last.starts_with(
            "hgl: audit.construction failed: value.missing_key: the global store holds nothing under 'seed'"
        ),
        "{stderr}"
    );
    assert!(last.contains(", construction, at "), "{stderr}");
    assert!(last.ends_with(&format!(", raised at {file}:6")), "{stderr}");
}

/// CAP-6 on the SDK: every ordinary value put in the run's store is got
/// back as itself, including nullables, structs, tuples, dictionaries,
/// sets and deltas. Values are written in a node, where a graph is built,
/// and by an application. Generated `#line` directives give failures
/// in the graph build and application statements their HGL file and line.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn store_values_and_failure_places_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("store_values");
    let module = write(
        &root,
        "demo.store.hgl",
        include_str!("../../hgl_hgraph/tests/fixtures/demo.store.hgl"),
    );
    for (name, source) in [
        (
            "demo.store.quotes.hgl",
            include_str!("../../hgl_hgraph/tests/fixtures/demo.store.quotes.hgl"),
        ),
        (
            "demo.store.failing.hgl",
            include_str!("../../hgl_hgraph/tests/fixtures/demo.store.failing.hgl"),
        ),
        (
            "demo.store.unbuilt.hgl",
            include_str!("../../hgl_hgraph/tests/fixtures/demo.store.unbuilt.hgl"),
        ),
        (
            "demo.store.nullable.hgl",
            include_str!("../../hgl_hgraph/tests/fixtures/demo.store.nullable.hgl"),
        ),
    ] {
        write(&root, name, source);
    }
    // Include the rejected source only in the test harness. The ordinary
    // application runs reject a program with an invalid test context.
    let rejection = write(
        &scratch("store_inferred_nullable"),
        "demo.store.inferred_nullable.hgl",
        include_str!("../../hgl_hgraph/tests/fixtures/demo.store.inferred_nullable.hgl"),
    );
    let kept = root.join("build");
    let output = hgl_in(
        &[
            "test",
            &argument(&root),
            &rejection,
            "--target",
            "hgraph",
            "--keep",
            &argument(&kept),
        ],
        &[],
        &[],
    );
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert!(
        stdout.ends_with("executable cases: 4 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
    assert!(
        stdout.contains(
            "passed   rejection   demo.store.inferred_nullable::an_unwritten_store_read_rejects\n"
        ),
        "{stdout}"
    );
    let run = |application: &str| {
        hgl_in(
            &[
                "run",
                &argument(&root),
                "--target",
                "hgraph",
                "--application",
                application,
                "--keep",
                &argument(&kept),
            ],
            &[],
            &[],
        )
    };
    let output = run("demo.store.quotes");
    assert_eq!(
        text(&output.stdout),
        concat!(
            "1970-01-01T00:00:01.000001Z  delta<demo.store::Quote>(bid: 11, ask: 12)\n",
            "1970-01-01T00:00:02.000001Z  delta<demo.store::Quote>(bid: 12, ask: 13)\n",
            "ran demo.store.quotes on hgraph: 2 publications\n",
        ),
        "{}",
        text(&output.stderr)
    );
    // The failing `l[3]` is on line 7 of the application's file; the `get`
    // of a key put nowhere on line 80 of the module's, in the graph (CAP-6).
    let failing = root.join("demo.store.failing.hgl").display().to_string();
    for (application, said) in [
        (
            "demo.store.failing",
            format!(
                "hgl: demo.store.failing failed: value.index_out_of_range: the index 3 is \
                 outside a list of 1, raised at {failing}:7"
            ),
        ),
        (
            "demo.store.unbuilt",
            format!(
                "hgl: demo.store.unbuilt failed: value.missing_key: the global store holds nothing under 'by' \
                 (in graph, construction, at 1970-01-01T00:00:00.000001), raised at {module}:80"
            ),
        ),
    ] {
        let output = run(application);
        assert_eq!(output.status.code(), Some(1));
        let stderr = text(&output.stderr);
        assert_eq!(stderr.lines().last(), Some(said.as_str()), "{stderr}");
    }
}

/// CAP-6 and CRUN-8 check fixed hook keys before start and recursive keys
/// at the store operation that uses them. TIME-8: fixedness is per route,
/// so one helper is checked in source, at the build or at its operation by
/// the route it is called on.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn reserved_store_keys_are_checked_when_fixed_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("reserved_store_keys");
    let generic = write(
        &root,
        "demo.store.generic_keys.hgl",
        include_str!("../../hgl_hgraph/tests/fixtures/demo.store.generic_keys.hgl"),
    );
    let output = hgl_in(&["test", &generic], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.contains("rejection cases: 4 passed, 0 failed\n"),
        "{stdout}"
    );
    let routes = write(
        &root,
        "demo.store.reserved_routes.hgl",
        include_str!("../../hgl_hgraph/tests/fixtures/demo.store.reserved_routes.hgl"),
    );
    let output = hgl_in(&["test", &routes, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.contains("rejection cases: 14 passed, 0 failed\n"),
        "{stdout}"
    );
    // TIME-8, CAP-6: explicit Core adds forwarding documentation examples;
    // an unrelated unread route must not erase either fixed-key rejection.
    let core = hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../../spec/hgl_core/hgl");
    let core = core.to_str().unwrap();
    let output = hgl_in(
        &[
            "test",
            core,
            &routes,
            "--target",
            "hgraph",
            "--test-path",
            &routes,
        ],
        &[],
        &[],
    );
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.contains("rejection cases: 14 passed, 0 failed\n"),
        "{stdout}"
    );
    let file = write(
        &root,
        "demo.store.reserved.hgl",
        include_str!("../../hgl_hgraph/tests/fixtures/demo.store.reserved.hgl"),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.ends_with("executable cases: 63 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
    let output = hgl_in(
        &[
            "test",
            core,
            &file,
            "--target",
            "hgraph",
            "--test-path",
            &file,
        ],
        &[],
        &[],
    );
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.ends_with("executable cases: 63 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

/// A failure names the HGL line of the statement it is raised in, though
/// the target writes more than one line of C++ for it: `xs[i] = ys[j]`
/// holds its index and checks its place first (EXPR-2), and its value
/// fails; and a block's last statement, after such a statement, fails in
/// turn. Each is raised in a value function an application's store
/// statement calls (UNIT-14).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn failure_places_of_statements_written_on_several_lines_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("failure_places");
    write(
        &root,
        "demo.places.hgl",
        concat!(
            "module demo.places\n",
            "\n",
            "export fn ticks(const values: list<i64>) -> i64 {\n",
            "    for value in values {\n",
            "        yield 1s: value\n",
            "    }\n",
            "}\n",
        ),
    );
    let preludes = write(
        &root,
        "demo.places.preludes.hgl",
        concat!(
            "application demo.places.preludes\n",
            "\n",
            "use demo.places::{ticks}\n",
            "\n",
            "const fn moved(i: i64, j: i64) -> i64 {\n",
            "    var xs = [1, 2]\n",
            "    let ys = [3, 4]\n",
            "    xs[i] = ys[j]\n",
            "    return xs[0]\n",
            "}\n",
            "\n",
            "inject global_state\n",
            "put(global_state, \"moved\", moved(0, 5))\n",
            "\n",
            "eval ticks(values: [1])\n",
        ),
    );
    let block = write(
        &root,
        "demo.places.block.hgl",
        concat!(
            "application demo.places.block\n",
            "\n",
            "use demo.places::{ticks}\n",
            "\n",
            "const fn read_after(i: i64, j: i64) -> i64 {\n",
            "    var xs = [1, 2]\n",
            "    let ys = [3, 4]\n",
            "    if i >= 0 {\n",
            "        xs[i] = ys[j - 5]\n",
            "        return xs[j]\n",
            "    }\n",
            "    return 0\n",
            "}\n",
            "\n",
            "inject global_state\n",
            "put(global_state, \"read\", read_after(0, 5))\n",
            "\n",
            "eval ticks(values: [1])\n",
        ),
    );
    let kept = root.join("build");
    // The assignment is on line 8 of its file; the block's last statement
    // on line 10 of its.
    for (application, file, line) in [
        ("demo.places.preludes", &preludes, 8),
        ("demo.places.block", &block, 10),
    ] {
        let output = hgl_in(
            &[
                "run",
                &argument(&root),
                "--target",
                "hgraph",
                "--application",
                application,
                "--keep",
                &argument(&kept),
            ],
            &[],
            &[],
        );
        assert_eq!(output.status.code(), Some(1), "{}", text(&output.stderr));
        let stderr = text(&output.stderr);
        let said = format!(
            "hgl: {application} failed: value.index_out_of_range: the index 5 is outside a list \
             of 2, raised at {file}:{line}"
        );
        assert_eq!(stderr.lines().last(), Some(said.as_str()), "{stderr}");
    }
}

/// A test's failing statement is still named in HGL after a node the test
/// writes ahead of itself, whose statements set their own HGL lines: an
/// eval's lifted call of a value function (TST-8).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_tests_failure_is_named_after_a_node_written_ahead_of_it() {
    if !sdk_named() {
        return;
    }
    let root = scratch("ahead");
    let file = write(
        &root,
        "demo.ahead.hgl",
        concat!(
            "module demo.ahead\n",
            "const fn scale(value: i64) -> i64 => value * 2\n",
            "test a_failure_after_an_eval_of_a_value_function {\n",
            "    assert eval scale(value: [1]) == [2]\n",
            "    assert scale(1) == 3\n",
            "}\n",
        ),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert!(
        stdout.contains(&format!("    {file}:5:5: the assertion does not hold\n")),
        "{stdout}"
    );
}

/// UNIT-10 and UNIT-12: emitted code uses the nearest binding while a
/// module or prelude function still works outside the hiding scope.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn lexical_names_can_hide_module_and_prelude_functions() {
    if !sdk_named() {
        return;
    }
    let root = scratch("unit12_shadowing");
    let file = write(
        &root,
        "src/demo.unit12_shadowing.hgl",
        include_str!("../../hgl_hgraph/tests/fixtures/demo.unit12_shadowing.hgl"),
    );
    let checked = hgl_in(&["check", &file], &[], &[]);
    let diagnostics = text(&checked.stderr);
    assert!(checked.status.success(), "{diagnostics}");
    assert_eq!(
        diagnostics.matches("warning[name.hides_function]").count(),
        1,
        "{diagnostics}"
    );
    assert_eq!(
        diagnostics
            .matches("warning[name.hides_declaration]")
            .count(),
        2,
        "{diagnostics}"
    );

    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    let stderr = text(&output.stderr);
    assert!(output.status.success(), "{stdout}\n{stderr}");
    assert!(
        stdout.contains("passed   executable  demo.unit12_shadowing::uses_nearest_binding"),
        "{stdout}"
    );
}
