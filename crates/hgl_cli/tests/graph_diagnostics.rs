//! Check graph argument order in the code and diagnostics from `hgl emit`.

mod common;

use common::{argument, fixture, hgl, scratch, text, write};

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

/// EXPR-2, CTRL-4, CTRL-14: a wiring-time argument can supply a later
/// call's capture. A later assignment cannot supply an earlier capture.
#[test]
fn graph_arguments_capture_only_prior_bindings() {
    let out = scratch("ordered-bindings").join("out");
    let output = hgl(&[
        "emit",
        &fixture("demo.ordered_bindings.hgl"),
        "--out",
        &argument(&out),
    ]);
    assert!(output.status.success(), "{}", text(&output.stderr));
    let code = std::fs::read_to_string(out.join("modules/mod-demo-ordered_bindings.cpp")).unwrap();
    let (ordered, inverse) = code.split_once("namespace n_::inverse_hgl\n").unwrap();
    let (inverse, _) = inverse
        .split_once("namespace n_::left_rebinds_hgl\n")
        .unwrap();
    assert!(ordered.contains("::wire_(wiring_, flag_hgl, other_hgl, current_hgl)"));
    assert!(ordered.contains("inputs_{other_hgl.erased(), current_hgl.erased()}"));
    assert_eq!(
        inverse
            .matches("::wire_(wiring_, flag_hgl, first_hgl, other_hgl)")
            .count(),
        2
    );
    assert!(!inverse.contains("current_hgl.erased()"));
}

/// EXPR-2, CTRL-14: a nullable comparison holds its left port before the
/// right operand reads or rebinds the same `var`.
#[test]
fn comparison_operands_bind_in_written_order() {
    let out = scratch("ordered-comparison").join("out");
    let output = hgl(&[
        "emit",
        &fixture("demo.ordered_bindings.hgl"),
        "--out",
        &argument(&out),
    ]);
    assert!(output.status.success(), "{}", text(&output.stderr));
    let code = std::fs::read_to_string(out.join("modules/mod-demo-ordered_bindings.cpp")).unwrap();
    let (_, rebinds) = code.split_once("namespace n_::left_rebinds_hgl\n").unwrap();
    let (left, right) = rebinds
        .split_once("namespace n_::right_rebinds_hgl\n")
        .unwrap();
    let compare = "::hgraph::wire<::hglrt::CompareNullable<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>, true>>(wiring_, left_00_, ";
    assert!(left.contains("const auto left_00_ = [&]()"), "{left}");
    assert!(left.contains(&format!("{compare}current_hgl)")), "{left}");
    assert!(
        right.contains("const auto left_00_ = current_hgl;"),
        "{right}"
    );
    assert!(right.contains(&format!("{compare}[&]()")), "{right}");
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
        include_str!("../../hgl_lower/src/tests/fixtures/comprehension/switch/m.hgl"),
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

/// TYPE-14: both struct views are refused. MAP-6: an unsupported positional
/// map is reported at the call, before trying to bind its argument pack.
/// CTRL-5: a refused selection keeps its place between sibling views.
/// CTRL-5, TYPE-14: it also precedes a view of its own result.
/// NATIVE-7: an unavailable candidate is diagnosed before its arguments.
/// GEN-21e.3: skipping the left operand does not itself refuse writeback.
#[test]
fn graph_calls_report_each_refused_view_and_the_unwired_native() {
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
    let view = "a connection of `Quote` where `Quote?` is expected";
    let mut messages = errors.split("error[build/target.unsupported]").skip(1);
    for (reason, place) in [
        (view, "m.hgl:4:48"),
        (view, "m.hgl:4:51"),
        ("this call of connections", "m.hgl:6:55"),
        // CTRL-5: a returning argument stands as a statement, so only the
        // views of the continuing branch are refused.
        (view, "m.hgl:9:19"),
        (view, "m.hgl:9:55"),
        (view, "m.hgl:12:47"),
        (view, "m.hgl:12:55"),
        ("this call of connections", "m.hgl:17:12"),
        ("this call of connections", "m.hgl:23:5"),
        // CTRL-5: a returning argument after a call stays refused, between
        // its sibling views; so does one whose continuing value is ordinary,
        // before the view after it.
        (view, "m.hgl:28:19"),
        ("a `return` in an `if` over a connection", "m.hgl:28:28"),
        (view, "m.hgl:28:61"),
        ("a `return` in an `if` over a connection", "m.hgl:31:19"),
        (view, "m.hgl:31:70"),
    ] {
        let message = messages.next().expect(&errors);
        assert!(
            message.contains(reason) && message.contains(place),
            "{errors}"
        );
    }
    assert!(messages.next().is_none(), "{errors}");
}

/// ERR-7, ERR-12: a graph reads the first nullable port inside the
/// boundary. The reader runs once, in the child before the call (#1656).
#[test]
fn a_captured_reader_precedes_the_child_call() {
    let directory = scratch("capture_read");
    let source = write(
        &directory,
        "m.hgl",
        "module m
fn twice(n: i64, k: i64) -> i64 => n + k
fn bounded(k: i64, n: i64?) -> i64 => capture(twice, n, k).value
",
    );
    let out = directory.join("out");
    let output = hgl(&["emit", &source, "--out", &argument(&out)]);
    assert!(output.status.success(), "{}", text(&output.stderr));
    let code = std::fs::read_to_string(out.join("modules/mod-m.cpp")).unwrap();
    assert_eq!(code.matches("::hgraph::wire<read_").count(), 1);
    assert!(code.contains("const auto port_03_ = ::hgraph::wire<read_02_>(wiring_, input_00_);\n            return ::hgl::m_hgl::m_::w_::twice_hgl(wiring_, port_03_, input_01_);"));
}

fn graph_calls(scenario: &str) -> String {
    let out = scratch(scenario).join("out");
    let output = hgl(&[
        "emit",
        &fixture("demo.graph_calls.hgl"),
        "--out",
        &argument(&out),
    ]);
    assert!(output.status.success(), "{}", text(&output.stderr));
    std::fs::read_to_string(out.join("modules/mod-demo-graph_calls.cpp")).unwrap()
}

/// FN-17, EXPR-2, ERR-7: a lift and a capture with a static callback
/// both take the named port of the written argument.
#[test]
fn static_callbacks_preserve_argument_holding() {
    let code = graph_calls("graph_callbacks");
    assert!(code.contains("const auto port_01_ = ::hgraph::wire<lifted_00_>(wiring_, n_hgl,"));
    assert!(code.contains("return ::hgraph::wire<lifted_02_>(wiring_, port_01_);"));
    assert!(code.contains("const auto port_02_ = ::hgraph::wire<lifted_01_>(wiring_, n_hgl,"));
    assert!(
        code.contains("const auto port_05_ = ::hglrt::capture<captured_04_>(wiring_, port_02_);")
    );
    assert!(code.contains("return ::hglrt::captured_value(port_05_);"));
    assert!(!code.contains("[&] { const auto argument_"));
}

/// GEN-2, ERR-12: the same read of two specialized producers has two
/// distinct consumer variants, even when both have the same schema.
#[test]
fn contextual_readers_keep_specialized_operands_distinct() {
    let code = graph_calls("graph_variants");
    for number in [0, 1] {
        let call = format!("::take_hgl_read_{number}_(wiring_,");
        assert_eq!(code.matches(&call).count(), 1, "{call}");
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

/// ERR-7, CTRL-14: preserve the distinction between a direct declaration,
/// an assignment and a declaration initialized by a block.
#[test]
fn only_a_direct_capture_initializer_declares_the_boundary() {
    let code = graph_calls("graph_rebind");
    assert_eq!(code.matches("const auto seen_hgl =").count(), 1);
    assert!(code.lines().any(|line| {
        line.trim_start()
            .starts_with("seen_hgl = ::hglrt::capture<")
    }));
    check_input("6:9", &["a temporal value of `_`"]);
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
        "12:71",
        &[
            "a constant connection of `list<set<i64>>`",
            "a temporal value of `list<set<i64>>`",
        ],
    );
}

/// TYPE-14: an unsupported struct view takes precedence over its operand.
#[test]
fn a_refused_capture_does_not_hide_struct_widening() {
    check_input(
        "17:31",
        &["a connection of `Quote` where `Quote?` is expected"],
    );
}

/// ERR-12: a refused operand does not suppress a separate reader's schema.
#[test]
fn a_nullable_reader_keeps_its_refused_input() {
    check_input(
        "21:33",
        &[
            "a `capture` of a call of this",
            "a temporal value of `list<i64>?`",
        ],
    );
}

/// ERR-15: both result projections report the form after the schema.
#[test]
fn unsupported_projections_identify_the_result_read() {
    check_input(
        "26:27",
        &[
            "a temporal value of `list<i64>?`",
            "a result connection taken as its `T?`",
        ],
    );
    check_input(
        "31:33",
        &[
            "a temporal value of `list<set<i64>>`",
            "a call's result connection taken as its T",
        ],
    );
}

/// TYPE-14, NATIVE-7: only the local needs a schema once its producer fails.
#[test]
fn a_refused_native_call_stops_the_nullable_view() {
    check_input("39:28", &["this call of connections"]);
    check_input("39:9", &["a temporal value of `list<i64>?`"]);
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
    let write = "an assignment to this part of a connection";
    let mut messages = errors.split("error[build/target.unsupported]").skip(1);
    for (place, reason) in [
        ("graph_replacements.hgl:10:5", write),
        ("graph_replacements.hgl:17:5", write),
        (
            "graph_replacements.hgl:17:9",
            "a child of a connection at a connection",
        ),
    ] {
        let message = messages.next().expect(&errors);
        assert!(
            message.contains(place) && message.contains(reason),
            "{errors}"
        );
    }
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
#[test]
fn refused_maps_keep_the_declaration_diagnostic() {
    for (file, declaration, initializer, reason) in [
        (
            "demo.map_nullable_keys.hgl",
            "6:9",
            "6:43",
            "a keyed map with a nullable keys connection",
        ),
        (
            "demo.map_function_argument.hgl",
            "5:9",
            "5:54",
            "a keyed map passing a function argument to its child",
        ),
    ] {
        let out = scratch("map_declaration").join("out");
        let output = hgl(&["emit", &fixture(file), "--out", &argument(&out)]);
        let errors = text(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{errors}");
        let mut messages = errors.split("error[build/target.unsupported]").skip(1);
        for (place, reason) in [
            (declaration, "a temporal value of `dict<i64, any>`"),
            (initializer, reason),
        ] {
            let message = messages.next().expect(&errors);
            assert!(
                message.contains(&format!("{file}:{place}")) && message.contains(reason),
                "{errors}"
            );
        }
        assert!(messages.next().is_none(), "{errors}");
    }
}
