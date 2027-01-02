//! The hooks of an ordinary node and the `expect` lines of a node or a source, as text
//! (`nodes::capabilities`, `nodes::checks`). The driver's `generated::hooks` compiles and
//! runs a program of them.

use hgl_diagnostics::Diagnostics;
use hgl_lower::sized_stack::on_stack;
use hgl_parser::Limits;

use crate::tests::{lowering, module};
use crate::transpile;

/// The Rust function of `name` in `text`.
fn function<'a>(text: &'a str, name: &str) -> &'a str {
    let from = text.find(&format!("fn {name}(")).expect(name);
    let text = &text[from..];
    &text[..text.find("\n}\n").unwrap()]
}

/// TIME-5: each hook is written where the node has it, and only then, also for a state
/// that cannot be copied.
#[test]
fn a_node_has_the_hooks_that_are_written() {
    let (text, said) = module(
        "module m
fn plain(x: i64) -> i64 { when { return x } }
fn starts(x: i64) -> str {
    state seen: str = \"a\"
    start { seen = \"b\" }
    when { return seen }
}
fn stops(x: i64) {
    when { }
    stop { if valid(x) { let checked = 1 // x } }
}
fn both(x: i64) -> i64 {
    state n: i64 = 0
    inject out
    start { n = 1 }
    when { return n }
    stop { if valid(out) { let checked = 1 // out } }
}
",
    );
    assert_eq!(said, [""; 0]);
    for (name, marks) in [
        ("plain", [false, false]),
        ("starts", [true, false]),
        ("stops", [false, true]),
        ("both", [true, true]),
    ] {
        let node = function(&text, name);
        let has = ["STARTS", "STOPS"].map(|mark| node.contains(mark));
        assert_eq!(has, marks, "{node}");
    }
    assert!(function(&text, "both").contains("temp0.value()"), "{text}");
}

/// FN-20, ERR-17.3: a line that reads no input stands in `start`, before the hook, and
/// another in `run`, before the handler. Each fails at the call, which gives its place.
#[test]
fn an_expect_line_fails_at_the_call_of_its_node() {
    let (text, said) = module(
        "module m
fn bounded(x: i64, const least: i64, limit: i64?) -> i64
    expect least > 0 raises \"numeric.out_of_range\"
    expect limit != null raises \"numeric.out_of_range\"
{
    state n: i64 = 0
    start { n = 7 }
    when modified(x) && valid(x) { return x + least + n }
}
fn ticks(const n: i64) -> i64
    expect n > 0 raises \"numeric.out_of_range\"
{ yield 1us: n }
fn calls(x: i64, const n: i64, limit: i64?) -> i64 => bounded(x, n, limit)
fn starts(const n: i64) -> i64 => ticks(n)
",
    );
    assert_eq!(said, [""; 0]);
    let node = function(&text, "bounded");
    let (start, run) = node.split_once("fn run(").unwrap();
    let fault = |line: usize, code: &str, written: &str| {
        format!(
            "return Err(::hgl_engine::Fault::new(\"{code}\", crate::at({line}))\
             .with_message(&\"expect {written}\").called_at(temp1._called));"
        )
    };
    let check = start
        .find(&fault(3, "numeric.out_of_range", "least > 0"))
        .expect(node);
    assert!(check < start.find("self.n = 7_i64;").unwrap(), "{node}");
    let check = run
        .find(&fault(4, "numeric.out_of_range", "limit != null"))
        .expect(node);
    let admitted = run.find("if limit.valid() {").expect(node);
    assert!(
        admitted < check && check < run.find("x.modified()").unwrap(),
        "{node}"
    );
    let source = function(&text, "ticks");
    assert!(
        source.contains(&fault(11, "numeric.out_of_range", "n > 0")),
        "{source}"
    );
    for call in [
        "bounded(wiring, x, n, limit, crate::at(13))",
        "ticks(wiring, n, crate::at(14))",
    ] {
        assert!(text.contains(call), "{call}\n{text}");
    }
}

/// FN-12, FN-20, TYPE-10: a line reads a list that grows whole, as a value function takes it,
/// and is checked before the handler.
#[test]
fn an_expect_line_reads_a_list_that_grows() {
    let (text, said) = module(
        "module m
fn counted(xs: list<i64>) -> i64
    expect len(xs) > 0 raises \"numeric.out_of_range\"
{
    when { return len(xs) }
}
",
    );
    assert_eq!(said, [""; 0]);
    let node = function(&text, "counted");
    let (_, run) = node.split_once("fn run(").unwrap();
    let found = |part: &str| {
        run.find(part)
            .unwrap_or_else(|| panic!("no `{part}` in\n{node}"))
    };
    let steps = [
        "xs.valid()",
        "let xs: ::std::vec::Vec<i64> = (xs.value().and_then(|temp3| temp3.listed(None))).ok_or_else(",
        "return Err(::hgl_engine::Fault::new(\"numeric.out_of_range\", crate::at(3))\
         .with_message(&\"expect len(xs) > 0\").called_at(temp1._called));",
        "temp0.write(temp2);",
    ];
    assert!(steps.map(found).is_sorted(), "{node}");
}

/// FN-12, FN-20: an input with parts is read only where all of them are valid, which is not
/// written yet. Nor is a line that reads a nullable collection.
#[test]
fn an_expect_line_of_an_input_with_parts_is_named() {
    let (_, said) = module(
        "module m
struct Quote {
    bid: i64
    ask: i64
}
fn spread(quote: Quote) -> i64
    expect quote.ask >= quote.bid raises \"numeric.out_of_range\"
{
    when valid(quote.bid) { return quote.bid }
}
fn known(row: list<i64>?) -> bool
    expect row != null raises \"numeric.out_of_range\"
{
    when { return true }
}
",
    );
    assert_eq!(
        said,
        [
            "7: an `expect` check of an input of the type `Quote`",
            "12: an `expect` check of an input of the type `list<i64>?`",
        ]
    );
}

/// What the target does not write of each test of `files`, by the name of the test. It works on
/// a thread with the stack that `hgl` has: core nests some expressions deeply, and a test's own
/// thread has 2 MiB.
pub(super) fn blocked(files: &[(&str, &str)]) -> Vec<(String, Option<String>)> {
    on_stack(hgl_analyser::stack_size(Limits::default()), || {
        // Some of core's runs fail admission on purpose, so what lowering says is left.
        let (output, _) = lowering(files, |lowered| transpile(lowered, &mut Diagnostics::new()));
        let tests = output.tests.into_iter();
        tests
            .map(|test| (test.name, test.blocked.map(|report| report.message)))
            .collect()
    })
}

/// TIME-5: each of core's cases that needs a hook is written whole, or names the next form
/// that it needs. `core_cases_that_pass` of the driver runs those that are written.
#[test]
fn core_cases_with_hooks_are_written_or_name_what_is_left() {
    macro_rules! core {
        ($($name:literal),*) => {
            [$(($name, include_str!(concat!(
                "../../../../spec/hgl_core/tests/conformance/runtime/", $name
            )))),*]
        };
    }
    let found = blocked(&core![
        "endpoint_hooks.hgl",
        "failure_eval.hgl",
        "run_lifecycle.hgl",
        "scalar_endpoints.hgl",
        "scalar_eval.hgl",
        "scalar_transitions.hgl",
        "unused_nodes.hgl"
    ]);
    let expected = [
        ("branch_sink_keeps_the_charge", None),
        ("branch_sink_keeps_the_other_branch_result", None),
        ("direct_call_keeps_only_the_receipt", None),
        ("map_keeps_the_child_with_a_sink", None),
        ("null_sink_keeps_the_charge", None),
        ("scalar_out_reads_the_staged_or_retained_value", None),
        (
            "stop_can_distinguish_input_and_output_publication_times",
            Some("the hgl-rust target does not write the `last_modified` endpoint question yet"),
        ),
        ("stop_reads_the_final_input_of_an_outputless_node", None),
        ("unused_charge_is_wired_out", None),
        ("unused_conditional_is_wired_out", None),
    ];
    let made = expected.map(|(name, _)| {
        let case = found.iter().find(|(test, _)| test == name);
        (name, case.expect(name).1.as_deref())
    });
    assert_eq!(made, expected);
}

/// FN-20, #1216: the example of a node with checks is written whole.
#[test]
fn the_desk_cap_example_is_written() {
    let source = include_str!("../../../../examples/order-validation/desk_cap.hgl");
    assert_eq!(
        blocked(&[("desk_cap.hgl", source)]),
        [("a_desk_caps_each_order".to_owned(), None)]
    );
}

/// TYPE-5, TYPE-7, EXPR-17, #1216: the example with fields left out, a list made by a loop
/// and a member made from a number is written whole.
#[test]
fn the_batch_reports_example_is_written() {
    let source = include_str!("../../../../examples/sized-batches/batch_reports.hgl");
    assert_eq!(
        blocked(&[("batch_reports.hgl", source)]),
        [("a_report_has_its_defaults".to_owned(), None)]
    );
}

/// CTRL-15, CTRL-16, #1216: the example that loops over fields and names is written whole.
#[test]
fn the_audit_fields_example_is_written() {
    let source = include_str!("../../../../examples/audit-records/audit_fields.hgl");
    assert_eq!(
        blocked(&[("audit_fields.hgl", source)]),
        [("an_audit_row_has_each_field_of_the_trade".to_owned(), None)]
    );
}
