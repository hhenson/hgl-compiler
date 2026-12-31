//! Checks when hgraph emission stages writes to keyed outputs.

use std::fs;

use super::{argument, hgl_in, scratch, text, write};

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
