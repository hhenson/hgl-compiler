//! Keyed output actions along evaluation paths in lowering (TIME-7, END-5).

use hgl_diagnostics::Diagnostics;

use crate::nodes::{Work, is_out};
use crate::writes::stages_writes;

use super::{LIMITS, PASSES, body, declaration, program};

fn stages(handlers: &str) -> bool {
    let source =
        format!("module m\nfn keyed(step: i64) -> set<i64> {{\n    inject out\n{handlers}\n}}\n");
    let program = program(&[("m.hgl", &source)]);
    let body = body(&program, "m", "keyed");
    let out = (0..body.locals.len())
        .find(|&local| is_out(&body.locals, local))
        .expect("fixture injects out");
    let mut diagnostics = Diagnostics::new();
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut diagnostics);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let module = program.module_index("m").unwrap();
    let index = declaration(program.module("m").unwrap(), "keyed");
    let nodes = lowered.nodes.declared((module, index), None);
    let [node] = nodes else {
        panic!("one lowered fixture node");
    };
    let Work::Handlers(handlers) = &node.work;
    let selected = handlers.iter().map(|handler| {
        let when = handler.typed(body);
        (when.body, when.conditions)
    });
    stages_writes(selected, out)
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
