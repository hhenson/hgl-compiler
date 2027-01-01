//! Keyed output actions along evaluation paths in lowering (TIME-7, END-5).

use hgl_diagnostics::Diagnostics;

use crate::nodes::{Work, is_out};
use crate::writes::stages_writes;

use super::{LIMITS, PASSES, body, declaration, program};

fn stages(handlers: &str) -> bool {
    let source =
        format!("module m\nfn keyed(step: i64) -> set<i64> {{\n    inject out\n{handlers}\n}}\n");
    let [staged] = stages_each(&source, ["keyed"]);
    staged
}

/// Whether each node of `names` in the module `m` that `source` is stages its
/// writes. One program is lowered for all of them.
fn stages_each<const N: usize>(source: &str, names: [&str; N]) -> [bool; N] {
    let program = program(&[("m.hgl", source)]);
    let mut diagnostics = Diagnostics::new();
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut diagnostics);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let module = program.module_index("m").unwrap();
    names.map(|name| {
        let body = body(&program, "m", name);
        let out = (0..body.locals.len())
            .find(|&local| is_out(&body.locals, local))
            .expect("fixture injects out");
        let index = declaration(program.module("m").unwrap(), name);
        let nodes = lowered.nodes.declared((module, index), None);
        let [node] = nodes else {
            panic!("one lowered fixture node");
        };
        let Work::Handlers(handlers) = &node.work else {
            panic!("a node with handlers")
        };
        let selected = handlers.iter().map(|handler| {
            let when = handler.typed(body);
            (when.body, when.conditions)
        });
        stages_writes(selected, out)
    })
}

#[test]
fn two_writes_in_sequence_stage() {
    assert!(stages(
        "when {
            out = {1,}
            out = {2,}
        }"
    ));
}

#[test]
fn mutually_exclusive_writes_do_not_stage() {
    assert!(!stages(
        "when {
            if step > 0 { out = {1,} }
            else { out = {2,} }
        }"
    ));
}

#[test]
fn a_repeated_loop_write_stages() {
    assert!(stages(
        "when {
            for member in [step, step + 1] { out = {member,} }
        }"
    ));
}

#[test]
fn a_write_after_return_does_not_stage() {
    assert!(!stages(
        "when {
            return {1,}
            out = {2,}
        }"
    ));
}

#[test]
fn writes_in_two_handlers_stage() {
    assert!(stages(
        "when step > 0 { out = {1,} }
         when step < 2 { return {2,} }"
    ));
}

#[test]
fn a_write_on_the_right_of_short_circuit_and_counts() {
    assert!(stages(
        "when {
            out = {1,}
            let _checked = step > 0 && {
                out = {2,}
                true
            }
        }"
    ));
}

#[test]
fn a_condition_write_and_a_return_stage() {
    assert!(stages(
        "when (step > 0 && {
            out = [1]
            true
        }) {
            return [2]
        }"
    ));
}

#[test]
fn a_failed_condition_can_write_before_the_next_handler_invalidates() {
    assert!(stages(
        "when ({
            out = [1]
            false
        }) {}
        when { invalidate(out) }"
    ));
}

#[test]
fn a_read_in_stop_does_not_disqualify_staging() {
    assert!(stages(
        "when {
            out = [1]
            out = [2]
        }
        stop { let _final = out }"
    ));
}

/// TIME-7, TIME-9, GEN-20: a read of `out` counts nothing, by a native too, and
/// an assignment to an entry of it is a write.
#[test]
fn reads_of_out_and_writes_of_its_entries_are_counted() {
    let cases = [
        (
            "read_between",
            "out = {1: 1}\nif len(out) > 1 { return {2: 2} }",
            true,
        ),
        (
            "read_before",
            "if valid(out) && len(out) > 1 { return {2: 2} }",
            false,
        ),
        ("one_entry", "out[1] = step", false),
        ("two_entries", "out[1] = step\nout[2] = step", true),
        ("entry_and_clear", "out[1] = step\ninvalidate(out)", true),
        (
            "entries_in_a_loop",
            "for key in [1, 2] { out[key] = step }",
            true,
        ),
        // TIME-9, FN-15: a native only reads what it borrows.
        (
            "lent_to_read",
            "out = {1: 1}\nif peek(out) > 1 { return {2: 2} }",
            true,
        ),
    ];
    let mut source = "module m\n\
        native const fn peek(input: endpoint<dict<i64, i64>>) -> i64\n"
        .to_string();
    for (name, body, _) in cases {
        source.push_str(&format!(
            "fn {name}(step: i64) -> dict<i64, i64> {{\n    inject out\n    when {{ {body} }}\n}}\n"
        ));
    }
    let staged = stages_each(&source, cases.map(|(name, ..)| name));
    for ((name, _, expected), staged) in cases.into_iter().zip(staged) {
        assert_eq!(staged, expected, "{name}");
    }
}
