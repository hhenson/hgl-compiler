//! Keyed output actions along evaluation paths in lowering (TIME-7, END-5).

use hgl_analyser::hir::Stmt;

use crate::nodes::is_out;
use crate::writes::stages_writes;

use super::{body, program};

fn stages(handlers: &str) -> bool {
    let source =
        format!("module m\nfn keyed(step: i64) -> set<i64> {{\n    inject out\n{handlers}\n}}\n");
    let program = program(&[("m.hgl", &source)]);
    let body = body(&program, "m", "keyed");
    let out = (0..body.locals.len())
        .find(|&local| is_out(&body.locals, local))
        .expect("fixture injects out");
    let selected = body.statements.iter().filter_map(|statement| {
        let Stmt::Hook {
            body, condition, ..
        } = statement
        else {
            return None;
        };
        Some((body.as_slice(), condition.as_ref()))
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
