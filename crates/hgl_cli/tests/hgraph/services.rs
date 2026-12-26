//! The services an HGL adaptor serves, built and run on hgraph (SVC-4 to
//! SVC-9, SVC-27, SVC-37, hgl-compiler#1999), and the channels (SVC-12,
//! hgl-compiler#2000): the emitted clients, adaptors and runs beside the
//! library's own tests of one instance.

use super::{hgl_in, scratch, sdk_named, text, write};

/// Runs `hgl` with `arguments` over `files`, written into the directory
/// `name`: what it printed, once it ended with success.
fn printed(name: &str, arguments: &[&str], files: &[(&str, &str)]) -> String {
    let root = scratch(name);
    let written: Vec<String> = files
        .iter()
        .map(|(file, program)| write(&root, file, program))
        .collect();
    let arguments: Vec<&str> = arguments
        .iter()
        .copied()
        .chain(written.iter().map(String::as_str))
        .collect();
    let output = hgl_in(&arguments, &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    stdout
}

/// Asserts that the `cases` tests of `program` all pass on hgraph.
fn runs(name: &str, program: &str, cases: usize) {
    if !sdk_named() {
        return;
    }
    let stdout = printed(
        name,
        &["test", "--target", "hgraph"],
        &[(&format!("{name}.hgl"), program)],
    );
    let passed = format!("executable cases: {cases} passed, 0 failed, 0 not run");
    assert!(stdout.contains(&passed), "{stdout}");
}

/// The chapter's `examples.services.desk` and its test `timing` (SVC-24).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn the_chapters_desk_runs_on_the_sdk() {
    runs(
        "service-desk",
        include_str!("../../../hgl_lower/src/tests/fixtures/services/desk.hgl"),
        1,
    );
}

/// SVC-3, SVC-4 to SVC-7, CSVC-14, CSVC-23, ERR-8: clients in each kind of
/// child, and the instances of adaptors.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn clients_and_instances_run_on_the_sdk() {
    runs(
        "services",
        include_str!("../fixtures/demo.services.hgl"),
        10,
    );
}

/// SVC-6 to SVC-9, CSVC-15 to CSVC-17, CSVC-25 to CSVC-27, CSVC-36.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn replies_time_outs_and_removals_run_on_the_sdk() {
    runs(
        "service-replies",
        include_str!("../fixtures/demo.service_replies.hgl"),
        9,
    );
}

/// CSVC-6, SVC-24, TYPE-9 (#2832): a struct that holds a request's key, in
/// each place the target writes a struct, takes the key there and back.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_struct_that_holds_a_requests_key_runs_on_the_sdk() {
    runs(
        "service-keys",
        include_str!("../fixtures/demo.service_keys.hgl"),
        6,
    );
}

/// SVC-37, CSVC-29, END-9: the windows a `subscribe` gives.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn windows_of_a_subscription_run_on_the_sdk() {
    runs(
        "service-windows",
        include_str!("../fixtures/demo.service_windows.hgl"),
        8,
    );
}

/// TYPE-11, ERR-14, END-9: `removed_value` of a sampled window (#2040).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_sampled_window_loses_nothing_on_the_sdk() {
    runs(
        "window-samples",
        include_str!("../fixtures/demo.window_samples.hgl"),
        4,
    );
}

/// SVC-22 to SVC-24, SVC-39: what is given at once and what crosses a
/// feedback, an adaptor's own calls, and the order of adaptors.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn the_timing_of_each_form_runs_on_the_sdk() {
    runs(
        "service-timing",
        include_str!("../fixtures/demo.service_timing.hgl"),
        6,
    );
}

/// CTRL-15, SVC-4 to SVC-9, SVC-39, SVC-50 (hgl-compiler#2729): of several
/// calls of a service that an ordinary value chooses between, the one composed
/// counts alone, in a child too, which is not ranked by the others.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn the_call_an_ordinary_value_chooses_runs_on_the_sdk() {
    runs(
        "service-choice",
        include_str!("../fixtures/demo.service_choice.hgl"),
        14,
    );
}

/// SVC-9, FN-17 (hgl-compiler#2698): the functions given in an adaptor's body
/// read what its clients ask for, one inside another and in a generic one.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_function_captures_a_member_on_the_sdk() {
    runs(
        "demo.service_captures",
        "module demo.service_captures

subscribe scaled(key: i64) -> i64
subscribe latest<T>(key: T) -> i64
request doubled{timeout: duration = 1s}(value: i64) -> response<i64, i64>

const fn sizes<T>(keys: set<T>, seen: set<T>) -> dict<T, i64> {
    var entries: dict<T, i64> = {:}
    var held = 0
    for key in keys { held += 10 }
    for key in seen { entries[key] = held }
    return entries
}
fn sized<T>(keys: set<T>, seen: set<T>) -> dict<T, i64> { when { return sizes(keys, seen) } }
fn once<T>(f: fn(set<T>) -> dict<T, i64>, keys: set<T>) -> dict<T, i64> => f(keys)

adaptor plain serves scaled { scaled = sized(scaled.keys, scaled.keys) }
adaptor direct serves scaled {
    scaled = once(fn(seen: set<i64>) => sized(scaled.keys, seen), scaled.keys)
}
adaptor nested serves scaled {
    scaled = once(fn(a: set<i64>) => once(fn(b: set<i64>) => sized(scaled.keys, b), a), scaled.keys)
}
adaptor open<T> serves latest<T> {
    latest = once(fn(seen: set<T>) => sized(latest.keys, seen), latest.keys)
}

fn read(k: i64) -> i64 => scaled(k)
fn newest(k: str) -> i64 => latest(k)

# SVC-23: the keys cross a feedback, with a function and without one.
test in_no_function {
    bind plain
    assert eval read(k: [1]) == [_, 10]
}
test in_a_function {
    bind direct
    assert eval read(k: [1]) == [_, 10]
}
test in_a_function_of_a_function {
    bind nested
    assert eval read(k: [1]) == [_, 10]
}
test in_a_generic_adaptor {
    bind open
    assert eval newest(k: [\"a\"]) == [_, 10]
}
",
        4,
    );
}

/// SVC-3b item 5, SVC-11 (hgl-compiler#2698): a generic binding that nothing
/// uses, in a module that calls no service.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_generic_binding_that_nothing_uses_runs_on_the_sdk() {
    runs(
        "demo.unused_binding",
        "module demo.unused_binding

feed latest<T>() -> T
fn silent<T>() -> T { when { } }
adaptor open<T> serves latest<T> { latest = silent<T>() }
fn plain(x: i64) -> i64 => x

test unused {
    bind open
    assert eval plain(x: [1]) == [1]
}
",
        1,
    );
}

/// SVC-3b items 2 and 5 (hgl-compiler#2795): a generic binding used for two
/// structs of one name, of two modules, reads the source of each.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_generic_binding_of_structs_of_one_name_runs_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let stdout = printed(
        "service-same-name",
        &["test", "--target", "hgraph"],
        &[
            ("a.hgl", "module a\nexport struct Tag { x: i64 }\n"),
            ("b.hgl", "module b\nexport struct Tag { x: i64 }\n"),
            (
                "m.hgl",
                include_str!("../../../hgl_lower/src/tests/fixtures/services/same_name.hgl"),
            ),
        ],
    );
    let passed = "executable cases: 1 passed, 0 failed, 0 not run";
    assert!(stdout.contains(passed), "{stdout}");
}

/// The chapter's `examples.services.wire` and its test `stubbed` (SVC-12).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn the_chapters_wire_runs_on_the_sdk() {
    runs(
        "service-wire",
        include_str!("../../../hgl_lower/src/tests/fixtures/services/wire.hgl"),
        1,
    );
}

/// SVC-9, SVC-12 to SVC-19, SVC-25, SVC-32 to SVC-36, SVC-40, SVC-47,
/// SVC-49, CSVC-11, CSVC-12, CSVC-19, CSVC-20, CSVC-33, CSVC-38, CSVC-39: a
/// channel that an adaptor of HGL serves.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn channels_run_on_the_sdk() {
    runs(
        "channels",
        include_str!("../fixtures/demo.channels.hgl"),
        48,
    );
}

/// SVC-49 item 4, ERR-1: an `ok` of `failed` ends the run with a failure.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_status_with_no_error_fails_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("channel-failed");
    let program = write(
        &root,
        "failed.hgl",
        include_str!("../fixtures/demo.channel_failure.hgl"),
    );
    let output = hgl_in(&["test", "--target", "hgraph", &program], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(output.status.code(), Some(1), "{stdout}");
    for told in [
        "a channel's status is set to an `ok` of `failed`, which carries no error (SVC-49)",
        "executable cases: 0 passed, 1 failed, 0 not run",
    ] {
        assert!(stdout.contains(told), "{stdout}");
    }
}

/// TYPE-9, TYPE-16: an atomic of a list, a set or a dictionary, which
/// `burst` gives (SVC-16).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn atomic_collections_run_on_the_sdk() {
    runs(
        "atomic-collections",
        include_str!("../fixtures/demo.atomic_collections.hgl"),
        12,
    );
}

/// SVC-11, SVC-27: an application that binds an adaptor, simulated.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn an_application_binds_an_adaptor_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let stdout = printed(
        "service-application",
        &["run"],
        &[
            ("service_runs.hgl", SERVICE_RUNS),
            (
                "simulated.hgl",
                include_str!("../fixtures/demo.service_runs/simulated.hgl"),
            ),
        ],
    );
    assert_eq!(
        stdout,
        "1970-01-01T00:00:00.001003Z  \"2\"
1970-01-01T00:00:00.002003Z  \"4\"
ran demo.service_runs.simulated on hgraph: 2 publications
"
    );
}

/// SVC-50 to SVC-53, SVC-55, CSVC-43 to CSVC-47: the clients of a `publish`
/// join, tick and leave, in each kind of child, at once and through a feedback.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_publish_runs_on_the_sdk() {
    runs(
        "demo.publishes",
        include_str!("../fixtures/demo.publishes.hgl"),
        15,
    );
}

/// SVC-52, SVC-54, CSVC-44, CSVC-46: an entry of each kind of type, one whose
/// argument changes its source among them, tells one thing at once and through
/// a feedback.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn what_a_publish_takes_runs_on_the_sdk() {
    runs(
        "demo.publish_types",
        include_str!("../fixtures/demo.publish_types.hgl"),
        12,
    );
}

/// SVC-51 to SVC-54, CSVC-44 to CSVC-46, #2708: a struct and a list are
/// published as they tick, a window inside either included, at once and
/// through a feedback.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_published_struct_or_list_runs_on_the_sdk() {
    runs(
        "demo.publish_composites",
        include_str!("../fixtures/demo.publish_composites.hgl"),
        6,
    );
}

/// SVC-51, EXPR-9 (#3152): a `publish` whose argument is a struct literal
/// constructed at the call site sets the node's input endpoint for each field.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_published_struct_literal_at_the_call_runs_on_the_sdk() {
    runs(
        "demo.publish_struct_literal",
        r#"module demo.publish_struct_literal

export struct Out {
    n: i64
    s: str
}
export publish place(output: Out)
export feed got() -> str

fn got_of(o: dict<requestor_id, Out>) -> str {
    when modified(o) {
        var t = ""
        for id, d in delta_value(o).updated {
            if valid(o[id].n) && valid(o[id].s) { t = t + convert<str>(o[id].n) + o[id].s }
        }
        return t
    }
}
export adaptor imp serves place, got { got = got_of(place.output) }

fn direct(n: i64, s: str) -> str {
    place(Out(n: n, s: s))
    return got()
}

fn inc(x: i64) -> i64 { when { return x + 10 } }
fn node_and_constant(n: i64) -> str {
    place(Out(n: inc(n), s: "k"))
    return got()
}

struct WithDict {
    n: i64
    d: dict<str, i64>
}
publish place_dict(output: WithDict)
feed got_dict() -> str
fn got_dict_of(o: dict<requestor_id, WithDict>) -> str {
    when modified(o) {
        var t = ""
        for id, d in delta_value(o).updated {
            if valid(o[id].n) && valid(o[id].d) {
                for k, v in o[id].d {
                    t = t + format("{}:{}={}", o[id].n, k, v)
                }
            }
        }
        return t
    }
}
adaptor imp_dict serves place_dict, got_dict { got_dict = got_dict_of(place_dict.output) }
fn direct_dict(n: i64, d: dict<str, i64>) -> str {
    place_dict(WithDict(n: n, d: d))
    return got_dict()
}

# Reproducer from #3152.
test t_direct {
    bind imp
    assert eval direct(n: [0us: 1], s: [0us: "a", 5us: "b"]) == [0us: "", 1us: "1a", 6us: "1b"]
}

# One field from a node and one constant field.
test t_node_and_constant {
    bind imp
    assert eval node_and_constant(n: [0us: 1, 5us: 2]) == [0us: "", 1us: "11k", 6us: "12k"]
}

# `n` ticks alone later.
test t_n_ticks_alone_later {
    bind imp
    assert eval direct(n: [0us: 1, 5us: 2], s: [0us: "a"]) == [0us: "", 1us: "1a", 6us: "2a"]
}

# `s` arrives later than `n`.
test t_s_arrives_later {
    bind imp
    assert eval direct(n: [0us: 1], s: [5us: "a"]) == [0us: "", 1us: "", 6us: "1a"]
}

# Struct literal with a dictionary field (exercises `PublishKeyed`).
test t_struct_with_dict_literal {
    bind imp_dict
    assert eval direct_dict(n: [0us: 1], d: [0us: {"a": 2}, 5us: {"a": 3}]) ==
        [0us: "", 1us: "1:a=2", 6us: "1:a=3"]
}
"#,
        5,
    );
}

/// SVC-52 item 5, SVC-53 item 7, TYPE-11, END-9: a window that is published,
/// alone and inside an entry, at once and through a feedback.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_published_window_runs_on_the_sdk() {
    runs(
        "demo.publish_windows",
        include_str!("../fixtures/demo.publish_windows.hgl"),
        14,
    );
}

/// The module of the applications and the integration tests below.
const SERVICE_RUNS: &str = include_str!("../fixtures/demo.service_runs/service_runs.hgl");

/// SVC-27, CSVC-5, CSVC-12, CSVC-16, CSVC-38: what crosses a feedback, what
/// times out, a channel's arrivals and its status do so in real time as in a
/// simulation. In the integration tier.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn services_run_in_real_time_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let stdout = printed(
        "service-live-tests",
        &["test", "--integration-only", "--target", "hgraph"],
        &[("service_runs.hgl", SERVICE_RUNS)],
    );
    assert!(
        stdout.contains("executable cases: 4 passed, 0 failed, 0 not run"),
        "{stdout}"
    );
    let stdout = printed(
        "service-live-application",
        &["run"],
        &[
            ("service_runs.hgl", SERVICE_RUNS),
            (
                "live.hgl",
                include_str!("../fixtures/demo.service_runs/live.hgl"),
            ),
        ],
    );
    assert!(
        stdout.ends_with("ran demo.service_runs.live on hgraph: 2 publications\n"),
        "{stdout}"
    );
}
