//! CTRL-7: a child graph takes each connection it reads that has a value
//! where it is written: one bound in the arm around it, by the header of the
//! loop around it, or by the operand before it (#1657). One it did not take
//! would be a name its C++ has not.

use super::{Emitted, emit};

/// Writes `demo.NAME.hgl`. In a debug build this also runs `hgl_lower::check`.
fn written(name: &str, text: &str) -> Emitted {
    let emitted = emit(&[(name, text)]);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    emitted
}

/// The graphs of the arms, loops and operands of the first fixture.
fn in_place() -> Emitted {
    written(
        "demo.bound_in_place.hgl",
        include_str!("../fixtures/demo.bound_in_place.hgl"),
    )
}

/// Asserts that graph `function` gives one of its selections `taken`, the key
/// and then what every branch takes.
fn assert_takes(emitted: &Emitted, function: &str, taken: &[&str]) {
    let (start, end) = (
        format!("\nnamespace n_::{function}_hgl\n"),
        format!("\n}}  // namespace n_::{function}_hgl"),
    );
    let body = emitted
        .output
        .files
        .iter()
        .find_map(|file| {
            let (_, body) = file.text.split_once(&start)?;
            Some(body.split_once(&end)?.0)
        })
        .unwrap_or_else(|| panic!("no graph `{function}`"));
    let taken: String = taken.iter().map(|name| format!(", {name}_hgl")).collect();
    assert!(
        body.contains(&format!("::wire_(wiring_{taken})")),
        "`{function}` gives no selection{taken}: {body}"
    );
}

/// CTRL-5, CTRL-6, CTRL-10, CTRL-15: the list of a loop over positions, in an
/// arm, a case, a block, a continuation and a pass.
#[test]
fn a_list_of_positions_takes_what_is_bound_around_its_loop() {
    let emitted = in_place();
    for function in [
        "in_arm",
        "in_else",
        "in_value_arm",
        "in_case",
        "in_block",
        "in_continuation",
        "in_branch",
        "in_pass",
    ] {
        assert_takes(&emitted, function, &["c", "xs", "ys"]);
    }
    assert_takes(&emitted, "rebinding_in_arm", &["c", "xs", "q", "x"]);
}

/// EXPR-2, CTRL-12, CTRL-15, EXPR-17: a pass follows the header of its loop.
#[test]
fn a_pass_takes_what_the_header_of_its_loop_binds() {
    let emitted = in_place();
    for function in [
        "from_lower",
        "from_upper",
        "from_values",
        "from_positions",
        "from_selected_positions",
        "from_condition",
        "from_entry_values",
        "from_entry_positions",
    ] {
        assert_takes(&emitted, function, &["c", "x"]);
    }
    assert_takes(&emitted, "ordinary_from_upper", &["c", "p", "k"]);
}

/// EXPR-2, TYPE-14: the left operand of a comparison is evaluated first,
/// whether the right one is a selection or holds one.
#[test]
fn a_right_operand_takes_what_the_left_one_binds() {
    let selected = written(
        "demo.bound_by_left_operand.hgl",
        include_str!("../fixtures/demo.bound_by_left_operand.hgl"),
    );
    for emitted in [in_place(), selected] {
        for function in ["equal", "unequal"] {
            assert_takes(&emitted, function, &["flag", "other", "current"]);
        }
    }
}
