//! Check graph argument order in the code and diagnostics from `hgl emit`.

mod common;

use common::{argument, fixture, hgl, scratch, text, write};

#[test]
fn ordered_bindings_emit_successfully() {
    let source = argument(
        &hgl_test_paths::path!("CARGO_MANIFEST_DIR")
            .join("tests/hgraph/fixtures/selection/demo.ordered_bindings.hgl"),
    );
    let out = scratch("ordered-bindings").join("out");
    let output = hgl(&["emit", &source, "--out", &argument(&out)]);
    assert!(output.status.success(), "{}", text(&output.stderr));
    assert!(out.join("modules/mod-demo-ordered_bindings.cpp").is_file());
}

#[test]
fn graph_calls_emit_successfully() {
    let out = scratch("graph_calls").join("out");
    let output = hgl(&[
        "emit",
        &fixture("demo.graph_calls.hgl"),
        "--out",
        &argument(&out),
    ]);
    assert!(output.status.success(), "{}", text(&output.stderr));
    assert!(out.join("modules/mod-demo-graph_calls.cpp").is_file());
}

/// EXPR-2, CTRL-7, CTRL-14: the second written argument can capture the
/// first one's binding even when their parameter order is reversed.
#[test]
fn a_later_argument_captures_a_connection_bound_by_both_arms() {
    let directory = scratch("bindings");
    let source = write(
        &directory,
        "m.hgl",
        "module m
fn pair(a: i64, b: i64) -> i64 => a + b
fn choose(flag: bool, n: i64, k: i64) -> i64 {
    var x: i64
    return pair(b: if flag { x = n
        n } else { x = k
        k }, a: if flag { x } else { k })
}
",
    );
    let out = directory.join("out");
    let output = hgl(&["emit", &source, "--out", &argument(&out)]);
    assert!(output.status.success(), "{}", text(&output.stderr));
    let code = std::fs::read_to_string(out.join("modules/mod-m.cpp")).unwrap();
    assert!(code.contains("::wire_(wiring_, flag_hgl, k_hgl, x_hgl)"));
    assert!(code.contains("inputs_{k_hgl.erased(), x_hgl.erased()}"));
    assert_eq!(
        code.lines()
            .filter(|line| line.contains(" compose(") && line.contains(" x_hgl)"))
            .count(),
        2
    );
}

/// CTRL-5, EXPR-2, LEX-12: a returning argument stays refused where a later
/// argument, the call around it or the continuing branch calls a graph that
/// places a zone, which building the continuing branch would check while
/// the returning one is selected. A later graph call with no such literal
/// lets it stand as a statement.
#[test]
fn a_later_graph_that_places_a_zone_keeps_the_argument_refused() {
    let directory = scratch("zoned-later");
    let source = write(
        &directory,
        "m.hgl",
        "module m
fn summed(a: i64, b: i64) -> i64 => a + b
fn doubled(x: i64) -> i64 => x * 2
fn placed(const zone: timezone, value: i64) -> i64 => value
fn zoned(value: i64) -> i64 => placed(@[Nowhere/Atlantis], value)
fn zoned_inside(flag: bool, value: i64) -> i64 {
    return summed(if flag { return 1 } else { value }, zoned(value))
}
fn graph_after(flag: bool, value: i64) -> i64 {
    return summed(if flag { return 1 } else { value }, doubled(value))
}
fn zoned_outer(flag: bool, value: i64) -> i64 {
    return zoned(if flag { return 1 } else { value })
}
fn zoned_continuing(flag: bool, value: i64) -> i64 {
    return doubled(if flag { return 1 } else { zoned(value) })
}
",
    );
    let output = hgl(&["emit", &source, "--out", &argument(&directory.join("out"))]);
    let errors = text(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{errors}");
    let refused: Vec<_> = errors.split("error[").skip(1).collect();
    assert_eq!(refused.len(), 3, "{errors}");
    for (refused, at) in refused
        .iter()
        .zip(["m.hgl:7:19", "m.hgl:13:18", "m.hgl:16:20"])
    {
        assert!(
            refused.contains("a `return` in an `if` over a connection whose value is used here")
                && refused.contains(at),
            "{at}: {errors}"
        );
    }
}

/// CTRL-11, EXPR-3: one arm assigning current cannot supply the second
/// argument's temporal choice.
#[test]
fn a_partial_binding_cannot_supply_a_later_argument() {
    let directory = scratch("partial-argument");
    let source = write(
        &directory,
        "m.hgl",
        "module m
fn digits(a: i64, b: i64) -> i64 => a * 10 + b
fn pass(x: i64) -> i64 => x
fn partial(first: i64, other: i64, flag: bool, const gate: bool) -> i64 {
    var current: i64
    return digits(if gate { current = first
        first } else { other },
        pass(if gate { if flag { current } else { other } } else { first }))
}
",
    );
    let output = hgl(&["emit", &source, "--out", &argument(&directory.join("out"))]);
    let errors = text(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{errors}");
    assert!(
        errors.contains("error[name/binding.unassigned]") && errors.contains("m.hgl:8:"),
        "{errors}"
    );
}

/// UNIT-12, CTRL-15, EXPR-17: the choice in each comprehension pass
/// needs both ports, including the one bound in a nested ordinary case.
#[test]
fn ordinary_switch_supplies_the_tail_selection() {
    let directory = scratch("switch-entry");
    let source = write(
        &directory,
        "m.hgl",
        hgl_test_paths::fixture!("crates/hgl_cli/tests/hgraph/fixtures/elements/m.hgl"),
    );
    let out = directory.join("out");
    let output = hgl(&["emit", &source, "--out", &argument(&out)]);
    assert!(output.status.success(), "{}", text(&output.stderr));
    let code = std::fs::read_to_string(out.join("modules/mod-m.cpp")).unwrap();
    assert_eq!(
        code.matches("::wire_(wiring_, flag_hgl, item_hgl, saved_hgl)")
            .count(),
        2
    );
    assert_eq!(
        code.matches("inputs_{item_hgl.erased(), saved_hgl.erased()}")
            .count(),
        2
    );
}

/// CTRL-11, EXPR-3: a continuing case without an assignment cannot
/// supply a first binding to a temporal alternative.
#[test]
fn partial_switch_binding_is_rejected_before_the_tail_selection() {
    let directory = scratch("partial-switch-entry");
    let source = write(
        &directory,
        "m.hgl",
        "module m
fn partial(xs: list<i64, 2>, flag: bool, const route: i64) -> list<i64, 2> =>
    [for item in xs: {
        switch route {
            case 0: let saved = item + 1
            default: let other = item
        }
        if flag { saved } else { item }
    }]
",
    );
    let output = hgl(&["emit", &source, "--out", &argument(&directory.join("out"))]);
    let errors = text(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{errors}");
    assert!(
        errors.contains("error[name/binding.unassigned]") && errors.contains("m.hgl:8:19"),
        "{errors}"
    );
}

/// TYPE-14, MAP-6: a struct given as its nullable and a join of two growing lists
/// are written, and give no diagnostic.
/// CTRL-5: a refused selection is reported once, with no error for its siblings or
/// for a view of its own result.
/// NATIVE-7: an unavailable candidate is diagnosed before its arguments.
/// GEN-21e.3: skipping the left operand does not itself refuse writeback.
#[test]
fn graph_calls_report_each_refused_selection_and_the_unwired_native() {
    let directory = scratch("calls");
    let source = write(
        &directory,
        "m.hgl",
        "module m
struct Quote { amount: i64 }
fn take(p: Quote?, q: Quote?) -> Quote? => p
fn widen(p: Quote, q: Quote) -> Quote? => take(p, q)
const fn add(a: i64, b: i64) -> i64 => a + b
fn both(xs: list<i64>, ys: list<i64>) -> list<i64> => map(add, xs, ys)
fn middle(p: Quote?, n: i64 = 0, q: Quote?) -> i64 => n
fn mixed(p: Quote, flag: bool, n: i64, q: Quote) -> i64 {
    return middle(p, if flag { return n } else { n }, q)
}
fn widened(p: Quote, flag: bool, n: i64, q: Quote) -> i64 {
    return middle(if flag { return n } else { p }, n, q)
}
operator tripled<T>(value: T) -> T
native impl fn tripled(value: i64) -> i64
fn chosen(flag: bool, n: i64) -> i64 {
    return tripled(if flag { return n } else { n })
}
struct Holding { price: Quote }
native impl fn add_(lhs: Quote, rhs: i64) -> Quote
fn change(first: Holding, by: i64) -> Holding {
    var next = first
    next.price += by
    return next
}
fn pick(p: Quote) -> Quote => p
fn mixed_after_call(p: Quote, flag: bool, n: i64, q: Quote) -> i64 {
    return middle(pick(p), if flag { return n } else { n }, q)
}
fn widened_ordinary(p: Quote, flag: bool, n: i64, q: Quote) -> i64 {
    return middle(if flag { return n } else { Quote(amount: 1) }, n, q)
}
",
    );
    let output = hgl(&["emit", &source, "--out", &argument(&directory.join("out"))]);
    let errors = text(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{errors}");
    let mut messages = errors.split("error[build/target.unsupported]").skip(1);
    for (reason, place) in [
        ("this call of connections", "m.hgl:17:12"),
        ("this call of connections", "m.hgl:23:5"),
        // CTRL-5: a returning argument after a call stays refused; so does one
        // whose continuing value is ordinary.
        ("a `return` in an `if` over a connection", "m.hgl:28:28"),
        ("a `return` in an `if` over a connection", "m.hgl:31:19"),
    ] {
        let message = messages.next().expect(&errors);
        assert!(
            message.contains(reason) && message.contains(place),
            "{errors}"
        );
    }
    assert!(messages.next().is_none(), "{errors}");
}

/// ERR-7, ERR-15: a graph takes a result as its `T?` inside the
/// boundary. The reader runs once, in the child before the call (#1656).
#[test]
fn a_captured_reader_precedes_the_child_call() {
    let directory = scratch("capture_read");
    let source = write(
        &directory,
        "m.hgl",
        "module m
fn twice(k: i64, n: i64?) -> i64 => k
fn bounded(n: result<i64, error>, k: i64) -> i64 => capture(twice, k, n).value
",
    );
    let out = directory.join("out");
    let output = hgl(&["emit", &source, "--out", &argument(&out)]);
    assert!(output.status.success(), "{}", text(&output.stderr));
    let code = std::fs::read_to_string(out.join("modules/mod-m.cpp")).unwrap();
    // FN-16: `twice` gives `k` back, so `bounded` has a second body, with
    // separate designations. ERR-15: each reads the held result as its
    // nullable once, in a node of its own.
    let reader = " = ::hglrt::result_nullable<read_";
    let call = "return ::hgl::m_hgl::m_::w_::twice_hgl(wiring_, ";
    assert_eq!(code.matches(reader).count(), 2, "{code}");
    assert_eq!(code.matches(call).count(), 2, "{code}");
    let pieces: Vec<_> = code.split(reader).collect();
    for pair in pieces.windows(2) {
        let (_, port) = pair[0].rsplit_once("const auto ").expect("the port read");
        let (_, called) = pair[1]
            .split_once(call)
            .expect("the child call after the read");
        let (given, _) = called.split_once(", [] {").expect("the call's place");
        assert!(given.ends_with(&format!(", {port}")), "{given} in\n{code}");
    }
}

/// OPS-2, ERR-7, NATIVE-7: report both unavailable captures in source order.
#[test]
fn nullable_comparison_reports_both_refused_inputs() {
    let out = scratch("graph_refusals").join("out");
    let output = hgl(&[
        "emit",
        &fixture("demo.graph_refusals.hgl"),
        "--out",
        &argument(&out),
    ]);
    let errors = text(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{errors}");
    let mut messages = errors.split("error[build/target.unsupported]").skip(1);
    for place in ["graph_refusals.hgl:6:31", "graph_refusals.hgl:6:57"] {
        let message = messages.next().expect(&errors);
        assert!(
            message.contains("a `capture` of a call of this") && message.contains(place),
            "{errors}"
        );
    }
    assert!(messages.next().is_none(), "{errors}");
}

fn check_input(place: &str, expected: &[&str]) {
    // The checks share the diagnostics of one invocation, even when
    // the test harness runs them on different threads.
    static ERRORS: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let errors = ERRORS.get_or_init(|| {
        let out = scratch("graph_inputs").join("out");
        let output = hgl(&[
            "emit",
            &fixture("demo.graph_inputs.hgl"),
            "--out",
            &argument(&out),
        ]);
        let errors = text(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{errors}");
        errors
    });
    let location = format!("graph_inputs.hgl:{place}");
    let messages: Vec<_> = errors
        .split("error[build/target.unsupported]")
        .skip(1)
        .filter(|message| message.contains(&location))
        .map(|message| message.lines().next().unwrap())
        .collect();
    assert_eq!(messages.len(), expected.len(), "{location}: {messages:?}");
    for (message, reason) in messages.iter().zip(expected) {
        assert!(message.contains(reason), "{location}: {messages:?}");
    }
}

/// FN-3: report the constant before the schema of its child port.
#[test]
fn capture_wires_ordinary_inputs_before_checking_the_child_port() {
    check_input(
        "12:76",
        &[
            "a constant connection of `list<set<set<i64>>>`",
            "a temporal value of `list<set<set<i64>>>`",
        ],
    );
}

/// TYPE-14: a struct's nullable adds no error of its own to a refused operand.
#[test]
fn a_refused_capture_is_reported_under_its_nullable_view() {
    check_input("17:31", &["a `capture` of a call of this"]);
}

/// ERR-7, ERR-12: a refused capture of a nullable is reported, and its place
/// takes the connection as it is, with no reader of its own.
#[test]
fn a_nullable_capture_reports_its_refusal_alone() {
    check_input("22:31", &["a `capture` of a call of this"]);
}

/// ERR-15: each result taken as a nullable reports the form after the schema.
#[test]
fn unsupported_projections_identify_the_result_read() {
    check_input(
        "29:30",
        &[
            "a temporal value of `ReadingBatch?`",
            "a result connection taken as its `T?`",
        ],
    );
    check_input(
        "34:39",
        &[
            "a temporal value of `list<set<set<i64>>>?`",
            "a result connection taken as its `T?`",
        ],
    );
}

/// TYPE-14, NATIVE-7: the nullable list schema adds no error after its producer fails.
#[test]
fn a_refused_native_call_stops_the_nullable_view() {
    check_input("42:31", &["this call of connections"]);
    check_input("42:9", &[]);
}

/// GEN-21e.2, Core IDX-7, EXPR-7: an atomic intermediate parent stops
/// writeback before the live index is needed. A structural one reaches it.
#[test]
fn a_plain_replacement_checks_its_parents_before_the_selected_root() {
    let out = scratch("graph_replacements").join("out");
    let output = hgl(&[
        "emit",
        &fixture("demo.graph_replacements.hgl"),
        "--out",
        &argument(&out),
    ]);
    let errors = text(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{errors}");
    let mut messages = errors.split("error[build/target.unsupported]").skip(1);
    let message = messages.next().expect(&errors);
    assert!(
        message.contains("graph_replacements.hgl:10:5")
            && message.contains("an assignment to this part of a connection"),
        "{errors}"
    );
    assert!(messages.next().is_none(), "{errors}");
}

/// MAP-1, RED-5, NATIVE-7, EXPR-2: a refused child call still leaves
/// each parent argument to report its own refusal in written order.
#[test]
fn refused_callbacks_keep_parent_diagnostics() {
    for (file, places) in [
        ("demo.map_refusal.hgl", &["6:43", "6:53"][..]),
        ("demo.reduce_refusal.hgl", &["7:43", "7:58", "7:73"][..]),
    ] {
        let out = scratch("callback_refusal").join("out");
        let output = hgl(&["emit", &fixture(file), "--out", &argument(&out)]);
        let errors = text(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{errors}");
        let mut messages = errors.split("error[build/target.unsupported]").skip(1);
        for place in places {
            let message = messages.next().expect(&errors);
            assert!(
                message.contains("this call of connections")
                    && message.contains(&format!("{file}:{place}")),
                "{errors}"
            );
        }
        assert!(messages.next().is_none(), "{errors}");
    }
}

/// MAP-1, MAP-5, EXPR-15: a refused initializer still leaves the
/// declaration's temporal type to check. Diagnostics follow source order.
/// MAP-2: a map that gives its child a function is itself written, and leaves
/// its result's type and its child's call to report theirs. A form that an
/// issue tracks names it, and no other does (#4758).
#[test]
fn refused_maps_keep_the_declaration_diagnostic() {
    let temporal = "a temporal value of `dict<i64, any>`";
    let keys = "a keyed map with a nullable keys connection";
    for (file, expected) in [
        (
            "demo.map_nullable_keys.hgl",
            &[("6:9", temporal), ("6:43", keys)][..],
        ),
        (
            "demo.map_function_argument.hgl",
            &[
                ("5:9", temporal),
                ("5:33", temporal),
                ("5:37", "this call of connections"),
            ][..],
        ),
    ] {
        let out = scratch("map_declaration").join("out");
        let output = hgl(&["emit", &fixture(file), "--out", &argument(&out)]);
        let errors = text(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{errors}");
        let mut messages = errors.split("error[build/target.unsupported]").skip(1);
        for (place, reason) in expected {
            let message = messages.next().expect(&errors);
            assert!(
                message.contains(&format!("{file}:{place}")) && message.contains(reason),
                "{errors}"
            );
            let issue = "tracked by https://github.com/hhenson/hgl-compiler/issues/370";
            assert_eq!(message.contains(issue), *reason == keys, "{errors}");
        }
        assert!(messages.next().is_none(), "{errors}");
    }
}
