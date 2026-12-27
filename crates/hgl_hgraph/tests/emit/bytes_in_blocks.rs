//! `bytes` in blocks as they are written: `+=` where the place is (TYPE-1,
//! EXPR-3), `is_contiguous`, and a constant in one block (TYPE-24).

use hgl_diagnostics::render;

use crate::{read_bundled_program, transpile_for};

/// The C++ of module `m`, whose text is `source`.
#[track_caller]
fn written(source: &str) -> String {
    let (sources, program, mut diagnostics) = read_bundled_program(&[("m.hgl", source)]);
    assert!(
        !diagnostics.has_errors(),
        "{}",
        render::to_string(&sources, &diagnostics)
    );
    let before = diagnostics.len();
    let lowered = hgl_lower::lower(
        &program,
        crate::CALLABLE_LIMITS,
        hgl_hgraph::RETURNING_PASSES,
        &mut diagnostics,
    );
    let provides = &hgl_hgraph::runtime::provides;
    let output = transpile_for(&lowered, provides, None, &mut diagnostics);
    assert_eq!(
        diagnostics.len(),
        before,
        "{}",
        render::to_string(&sources, &diagnostics)
    );
    let unit = output.files.iter().find(|f| f.path == "modules/mod-m.cpp");
    unit.expect("the module's unit").text.clone()
}

/// `line` is written, and as often as `times`.
#[track_caller]
fn has(unit: &str, line: &str, times: usize) {
    assert_eq!(unit.matches(line).count(), times, "`{line}` in:\n{unit}");
}

/// TYPE-1, EXPR-3, EXPR-18: a variable, a `var` parameter, a `state`, a
/// `cache` and a part of one are written where they are.
#[test]
fn a_bytes_is_appended_to_where_it_is() {
    let unit = written(
        r#"module m
struct Held { data: bytes }
const fn places(more: bytes) -> bytes {
    var data = more
    data += more
    data += data + more
    var held = Held(data: more)
    held.data += more
    var items = [more]
    items[0] += more
    var keyed = {"k": more}
    keyed["k"] += more
    var two = (1, more)
    two[1] += more
    return data
}
const fn add_to(var target: bytes, more: bytes) { target += more }
fn node(piece: bytes) -> bytes {
    state waiting: bytes = convert<bytes>("")
    cache seen: Held = Held(data: convert<bytes>(""))
    when {
        waiting += piece
        seen.data += piece
        return waiting
    }
}
"#,
    );
    has(&unit, " data_hgl += more_hgl;", 1);
    has(
        &unit,
        " data_hgl += ::hglrt::add__bytes_bytes(data_hgl, more_hgl);",
        1,
    );
    has(&unit, " held_hgl.data_hgl += more_hgl;", 1);
    has(&unit, " ::hglrt::item(items_hgl, 0) += more_hgl;", 1);
    has(&unit, " ::std::get<1>(two_hgl) += more_hgl;", 1);
    has(
        &unit,
        " ::hglrt::entry_at(keyed_hgl, ::hgraph::Str{\"k\"}) += more_hgl;",
        1,
    );
    has(&unit, " target_hgl += more_hgl;", 1);
    has(
        &unit,
        " waiting_hgl += ::hglrt::checked_value(piece_hgl);",
        1,
    );
    has(
        &unit,
        " seen_hgl.data_hgl += ::hglrt::checked_value(piece_hgl);",
        1,
    );
    // The sum that is a value of its own, and no other.
    has(&unit, "add__bytes_bytes(", 1);
}

/// ERR-12: a `bytes?` is appended to where it is, and a null fails the read
/// once the value is evaluated (EXPR-18). Where the failure is the function's
/// own result (ERR-5), the sum is written as before.
#[test]
fn a_nullable_bytes_is_appended_to_where_it_is() {
    let unit = written(
        r#"module m
struct Held { data: bytes? }
const fn local(first: bytes, more: bytes) -> bytes? {
    var data: bytes? = first
    if data != null { data += more }
    return data
}
const fn field(first: Held, more: bytes) -> Held {
    var held = first
    held.data += more
    return held
}
const fn returned(first: bytes, more: bytes) -> result<bytes, error> {
    var data: bytes? = first
    data += more
    return ok(more)
}
"#,
    );
    let at = "::std::source_location::current()";
    has(
        &unit,
        &format!(" ::hglrt::non_null_place(data_hgl, {at}) += more_hgl;"),
        1,
    );
    has(
        &unit,
        &format!(" ::hglrt::non_null_place(held_hgl.data_hgl, {at}) += more_hgl;"),
        1,
    );
    has(&unit, "+=", 2);
    has(&unit, "propagate_non_null", 1);
}

/// ERR-5, ERR-12, EXPR-18: a test does not prove what the place holds once
/// the value is evaluated, which can write the place. Its null is then the
/// function's own failure, and not one that is thrown.
#[test]
fn a_null_of_a_tested_place_is_the_functions_failure() {
    let unit = written(
        r#"module m
const fn propagate(first: bytes, more: bytes) -> result<bytes, error> {
    var data: bytes? = first
    if data != null {
        data += {
            data = null
            more
        }
    }
    return ok(more)
}
"#,
    );
    has(&unit, "propagate_non_null", 1);
    has(&unit, "catch (const ::hglrt::return_error<", 1);
    has(&unit, "non_null_place(", 0);
}

/// CTRL-10, EXPR-18: a branch of the value can return, as the element is
/// looked up after the value.
#[test]
fn a_value_that_returns_stands_before_the_element() {
    let unit = written(
        r#"module m
const fn append_or_return(flag: bool, first: bytes, more: bytes) -> list<bytes> {
    var items = [first]
    items[0] += if flag { return items } else { more }
    return items
}
"#,
    );
    let returned = unit.find("return items_hgl;").expect("the branch returns");
    let appended = unit
        .find(" ::hglrt::item(items_hgl, 0) += ")
        .expect("the element is appended to where it is");
    assert!(returned < appended, "{unit}");
}

/// TYPE-24, conditions 3 and 5: the expression of a constant that makes or
/// may read a `bytes` runs in `constant_value`, and no other does. So does
/// one given to a `const` parameter that reads no parameter (FN-1).
#[test]
fn a_constant_with_bytes_is_made_in_one_block() {
    let unit = written(
        r#"module m
const A: bytes = convert<bytes>("a")
const SUM: bytes = A + A
const ONE: bool = (A + A).is_contiguous
const fn asks() -> bool => (A + A).is_contiguous
const ASKED: bool = asks()
const LISTED: list<bytes> = [A + A, A]
const SAME: bytes = A
const COUNT: i64 = 1 + 2
const TEXT: str = "a" + "b"
const fn takes(const data: bytes, x: i64) -> bool => data.is_contiguous
fn given(x: i64, const own: bytes) -> bool {
    when { return takes(A + A, x) && takes(own + A, x) && takes(A, x) }
}
"#,
    );
    let made = |ty: &str| format!("static const {ty} value_ = ::hglrt::constant_value<{ty}>(");
    has(&unit, &made("::hglrt::bytes"), 2);
    has(&unit, &made("::hgraph::Bool"), 2);
    has(&unit, &made("::hglrt::list<::hglrt::bytes>"), 1);
    has(
        &unit,
        "takes_hgl(::hglrt::constant_value<::hglrt::bytes>(",
        1,
    );
    has(&unit, "constant_value<", 6);
}

/// TYPE-24, condition 2, FN-6: the member is read of a value, and of what a
/// connection has.
#[test]
fn is_contiguous_is_read_of_the_value() {
    let unit = written(
        r#"module m
const fn value(x: bytes) -> bool => x.is_contiguous
fn lifted(x: bytes) -> bool => x.is_contiguous
fn hook(x: bytes) -> bool {
    when modified(x) { return x.is_contiguous }
}
"#,
    );
    has(&unit, "return (x_hgl).is_contiguous();", 1);
    has(&unit, "(::hglrt::checked_value(input_)).is_contiguous()", 1);
    has(&unit, "(::hglrt::checked_value(x_hgl)).is_contiguous()", 1);
}
