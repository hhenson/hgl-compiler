//! A nullable tuple compared with a tuple literal, run on the SDK.

use super::super::{hgl_in, scratch, sdk_named, text, write};

/// TYPE-14, TYPE-16, OPS-2: a delta's tuple property (`tuple<str?, i64?>?`)
/// and a nullable tuple compare with a tuple literal on either side, and
/// with an explicitly typed `tuple<str?, i64?>` operand (#1742).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_nullable_tuple_compares_with_a_tuple_literal_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("delta-tuple-comparison");
    let file = write(
        &root,
        "demo.delta_tuple_comparison.hgl",
        include_str!("../../../hgl_hgraph/tests/fixtures/demo.delta_tuple_comparison.hgl"),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert!(stdout.contains("rejection cases: 1 passed, 0 failed\n"));
    assert!(
        stdout.ends_with("executable cases: 14 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

/// OPS-2: a nullable tuple that holds a type with a program's `eq_` is not
/// compared by C++ equality, which would not call it, for `==` and `!=`
/// alike (#1748); one that holds none still is.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_declared_equality_is_not_bypassed_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("declared-equality");
    let file = write(
        &root,
        "demo.declared_equality.hgl",
        include_str!("../../../hgl_hgraph/tests/fixtures/demo.declared_equality.hgl"),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(output.status.code(), Some(2), "{stdout}");
    for case in [
        "declined_equal",
        "declined_not_equal",
        "declined_through_a_field_equal",
        "declined_through_a_field_not_equal",
    ] {
        assert!(
            stdout.contains(&format!(
                "not run  executable  demo.declared_equality::{case}\n"
            )),
            "{stdout}"
        );
    }
    assert!(
        stdout.contains("a declared `eq_` or `compare_` yet\n"),
        "{stdout}"
    );
    for case in ["written", "written_beside_an_eq_of_two_types"] {
        assert!(
            stdout.contains(&format!(
                "passed   executable  demo.declared_equality::{case}\n"
            )),
            "{stdout}"
        );
    }
    assert!(
        stdout.ends_with("executable cases: 2 passed, 0 failed, 4 not run\n"),
        "{stdout}"
    );
}

/// OPS-2, OPS-12, GEN-5: a candidate is an equality of a held type once its
/// generic parameters are bound to what it is compared with, and not where
/// another type argument is (#1742, #1748).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_declared_equality_is_judged_with_its_parameters_bound_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("declared-equality-bound");
    let file = write(
        &root,
        "demo.declared_equality_bound.hgl",
        include_str!("../../../hgl_hgraph/tests/fixtures/demo.declared_equality_bound.hgl"),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(output.status.code(), Some(2), "{stdout}");
    for case in ["bound_equal", "bound_not_equal"] {
        assert!(
            stdout.contains(&format!(
                "not run  executable  demo.declared_equality_bound::{case}\n"
            )),
            "{stdout}"
        );
    }
    assert!(
        stdout.contains(
            "passed   executable  demo.declared_equality_bound::another_type_argument_is_written\n"
        ),
        "{stdout}"
    );
    assert!(
        stdout.ends_with("executable cases: 1 passed, 0 failed, 2 not run\n"),
        "{stdout}"
    );
}

/// OPS-2, OPS-12, GEN-5: a candidate of a list, one over `Wrapper<list<T>>`
/// and one whose `requires` fails are judged by their parameters' shape and
/// condition with the generic parameters bound (#1742, #1748).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_declared_equality_is_judged_by_shape_and_requirement_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("declared-equality-shapes");
    let file = write(
        &root,
        "demo.declared_equality_shapes.hgl",
        include_str!("../../../hgl_hgraph/tests/fixtures/demo.declared_equality_shapes.hgl"),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(output.status.code(), Some(2), "{stdout}");
    for case in [
        "a_list_position_is_declined_equal",
        "a_list_position_is_declined_not_equal",
        "a_wrapper_of_a_list_is_declined_equal",
        "a_wrapper_of_a_list_is_declined_not_equal",
    ] {
        assert!(
            stdout.contains(&format!(
                "not run  executable  demo.declared_equality_shapes::{case}\n"
            )),
            "{stdout}"
        );
    }
    assert!(
        stdout.contains(
            "passed   executable  demo.declared_equality_shapes::a_failed_requirement_is_written\n"
        ),
        "{stdout}"
    );
    assert!(
        stdout.ends_with("executable cases: 1 passed, 0 failed, 4 not run\n"),
        "{stdout}"
    );
}

/// OPS-2, OPS-12, GEN-5, TYPE-4, TYPE-10: a fixed list is taken by an
/// unsized parameter and binds a generic extent, a struct holds only the
/// arguments its fields use, and an option's default decides a candidate's
/// `requires` (#1742, #1748).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_declared_equality_binds_extents_arguments_and_defaults_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("declared-equality-arguments");
    let file = write(
        &root,
        "demo.declared_equality_arguments.hgl",
        include_str!("../../../hgl_hgraph/tests/fixtures/demo.declared_equality_arguments.hgl"),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(output.status.code(), Some(2), "{stdout}");
    for case in [
        "a_fixed_list_is_declined_equal",
        "a_fixed_list_is_declined_not_equal",
        "a_generic_extent_is_declined_equal",
        "a_generic_extent_is_declined_not_equal",
        "a_default_that_meets_the_requirement_is_declined_equal",
        "a_default_that_meets_the_requirement_is_declined_not_equal",
    ] {
        assert!(
            stdout.contains(&format!(
                "not run  executable  demo.declared_equality_arguments::{case}\n"
            )),
            "{stdout}"
        );
    }
    for case in [
        "an_unused_argument_is_not_held",
        "a_default_that_fails_the_requirement_is_written",
    ] {
        assert!(
            stdout.contains(&format!(
                "passed   executable  demo.declared_equality_arguments::{case}\n"
            )),
            "{stdout}"
        );
    }
    assert!(
        stdout.ends_with("executable cases: 2 passed, 0 failed, 6 not run\n"),
        "{stdout}"
    );
}

/// OPS-2, OPS-12, GEN-2d, GEN-3c, TYPE-3, TYPE-10: a `requires` equality
/// binds an option before its default is taken, and a struct's type
/// argument is held exactly, so a fixed list in it is no unsized list
/// (#1742, #1748).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_declared_equality_binds_options_and_holds_arguments_exactly_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("declared-equality-exact");
    let file = write(
        &root,
        "demo.declared_equality_exact.hgl",
        include_str!("../../../hgl_hgraph/tests/fixtures/demo.declared_equality_exact.hgl"),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(output.status.code(), Some(2), "{stdout}");
    for case in [
        "an_equality_binds_the_option_before_its_default_equal",
        "an_equality_binds_the_option_before_its_default_not_equal",
    ] {
        assert!(
            stdout.contains(&format!(
                "not run  executable  demo.declared_equality_exact::{case}\n"
            )),
            "{stdout}"
        );
    }
    assert!(
        stdout.contains(
            "passed   executable  demo.declared_equality_exact::a_struct_argument_is_held_exactly\n"
        ),
        "{stdout}"
    );
    assert!(
        stdout.ends_with("executable cases: 1 passed, 0 failed, 2 not run\n"),
        "{stdout}"
    );
}

/// OPS-2, OPS-12, GEN-2d, GEN-3c, GEN-5: an option a `requires` equality
/// fixes is bound from a module constant on its left, two unresolved
/// options equal to each other keep their defaults, and a symbolic equality
/// does not hide a concrete one (#1742, #1748).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_declared_equality_binds_an_option_beside_a_constant_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("declared-equality-symbols");
    let file = write(
        &root,
        "demo.declared_equality_symbols.hgl",
        include_str!("../../../hgl_hgraph/tests/fixtures/demo.declared_equality_symbols.hgl"),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(output.status.code(), Some(2), "{stdout}");
    assert!(
        stdout.contains(
            "not run  executable  demo.declared_equality_symbols::a_constant_on_the_left_binds_the_option\n"
        ),
        "{stdout}"
    );
    assert!(
        stdout.contains(
            "not run  executable  demo.declared_equality_symbols::a_symbolic_equality_does_not_hide_a_concrete_one\n"
        ),
        "{stdout}"
    );
    assert!(
        stdout.contains(
            "passed   executable  demo.declared_equality_symbols::two_unresolved_options_keep_their_defaults\n"
        ),
        "{stdout}"
    );
    assert!(
        stdout.ends_with("executable cases: 1 passed, 0 failed, 2 not run\n"),
        "{stdout}"
    );
}
