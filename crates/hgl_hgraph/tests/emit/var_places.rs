//! Places lent to `var` parameters, and the order in which arguments are
//! evaluated beside them (FN-15, EXPR-2).

use super::{emit, module};

/// FN-15, TYPE-4: an element of a `list<bool>` (`std::vector<bool>`, whose
/// element is a bit proxy) given to a `var` parameter is staged in a local
/// `bool`, passed by reference, and written back on normal return and failure.
#[test]
fn a_bit_given_to_a_var_parameter_copies_in_and_out() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const fn set_flag(var flag: bool) {\n",
            "    flag = true\n",
            "}\n",
            "const fn flags_set() -> list<bool> {\n",
            "    var flags = [false, false]\n",
            "    set_flag(flags[1])\n",
            "    return flags\n",
            "}\n",
        ),
    )]);
    assert_eq!(emitted.reported, Vec::<String>::new());
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    assert!(
        unit.contains("const ::hgraph::Int index_00_ = 1;")
            && unit.contains("::hgraph::Bool argument_01_ = ::hglrt::item(flags_hgl, index_00_);")
            && unit.contains("::hglrt::item(flags_hgl, index_00_) = ::std::move(argument_01_);")
            && unit.contains("try { ::hgl::m_hgl::m_::set_flag_hgl(argument_01_); } catch (...)"),
        "{unit}"
    );
}

/// FN-15: two `var` parameters bound to the same place run on distinct local
/// copies and write each place back in parameter order, even when named
/// arguments are written in reverse order.
#[test]
fn shared_var_places_write_back_in_parameter_order() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const fn both(var a: i64, var b: i64) {\n",
            "    b = 22\n",
            "    a = 11\n",
            "}\n",
            "const fn changed() -> i64 {\n",
            "    var x = 0\n",
            "    both(b: x, a: x)\n",
            "    return x\n",
            "}\n",
        ),
    )]);
    assert_eq!(emitted.reported, Vec::<String>::new());
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    // Named arguments evaluate in written order (`b` -> argument_00_, `a` -> argument_01_),
    // pass in parameter order `(argument_01_, argument_00_)`, and write back in parameter order.
    assert!(
        unit.contains("::hgraph::Int argument_00_ = x_hgl; ::hgraph::Int argument_01_ = x_hgl;")
            && unit
                .contains("x_hgl = ::std::move(argument_01_); x_hgl = ::std::move(argument_00_);")
            && unit.contains(
                "try { ::hgl::m_hgl::m_::both_hgl(argument_01_, argument_00_); } catch (...)"
            ),
        "{unit}"
    );
}

/// EXPR-2, EXPR-13, FN-15, UNIT-8: a list, or an element of one, given to a
/// call whose later argument changes it is held as a value of its own; named
/// arguments are given by parameter, with the defaults of those left out; and
/// a call that copies back, its result dropped, writes each copy back.
#[test]
fn arguments_keep_what_a_later_one_changes() {
    let source = r#"module m
const fn first_and(items: list<i64>, more: i64) -> i64 => items[0] + more
const fn sum(a: i64, b: i64) -> i64 => a + b
const fn less(a: i64, b: i64 = 2, c: i64? = null) -> i64 => a - b
const fn both(var a: i64, var b: i64) -> i64 {
    a = 11
    b = 22
    return a + b
}
fn lent(x: i64) -> i64 {
    when {
        var items: list<i64> = [x, 2]
        return first_and(items, {
            items = [5]
            5
        })
    }
}
fn element(x: i64) -> i64 {
    when {
        var items: list<i64> = [x, 2]
        return sum(items[0], {
            items = [5]
            5
        })
    }
}
fn named(x: i64, y: i64) -> i64 {
    when {
        let all = less(c: y, b: x, a: 1)
        return all - less(x)
    }
}
fn shared(x: i64) -> i64 {
    when {
        var n = x
        both(b: n, a: n)
        return n
    }
}
"#;
    let unit = module(source);
    let read = "::hglrt::checked_whole(x_hgl)";
    for part in [
        "const ::hglrt::list<::hgraph::Int> argument_00_ = items_hgl; ",
        "const ::hgraph::Int argument_00_ = ::hglrt::item(items_hgl, 0); ",
        "m_::first_and_hgl(argument_00_, argument_01_); }()",
        "m_::sum_hgl(argument_00_, argument_01_); }()",
        &format!("m_::less_hgl(1, {read}, ::hglrt::checked_whole(y_hgl))"),
        &format!("m_::less_hgl({read}, 2, ::std::nullopt)"),
        "static_cast<void>([&] { ::hgraph::Int argument_00_ = n_hgl; \
         ::hgraph::Int argument_01_ = n_hgl; ",
        "n_hgl = ::std::move(argument_01_); n_hgl = ::std::move(argument_00_); };",
    ] {
        assert!(unit.contains(part), "{part}\n{unit}");
    }
}

/// FN-15, EXPR-2: a shared place receives both copies before the call
/// gives its result to the enclosing expression.
#[test]
fn a_call_writes_back_before_yielding_its_result() {
    let unit = module(
        "module m
const fn both(var a: i64, var b: i64) -> i64 {
    a = 11
    b = 22
    return a + b
}
const fn changed() -> i64 {
    var n = 0
    return both(n, n) + n
}",
    );
    super::in_order(
        &unit,
        &[
            "n_hgl = ::std::move(argument_00_); n_hgl = ::std::move(argument_01_);",
            "try { return ::hgl::m_hgl::m_::both_hgl(",
            "catch (...) { writeback_02_(); throw; }",
            "writeback_02_(); return result_04_; }()",
            " = n_hgl;",
        ],
    );
}

/// FN-15, EXPR-7: the read and write share the resolved index.
#[test]
fn a_shared_list_place_keeps_its_position() {
    let unit = module(
        r#"module m
const fn grow(var xs: list<i64>, var elem: i64) {
    append(xs, 99)
    elem = 42
}
const fn changed() -> list<i64> {
    var xs: list<i64> = [1, 2]
    grow(xs, xs[-1])
    return xs
}
"#,
    );
    assert!(unit.contains("::hglrt::PlaceIndex index_"), "{unit}");
    assert_eq!(
        unit.matches("::hglrt::item(xs_hgl, index_").count(),
        2,
        "{unit}"
    );
}

/// EXPR-2, EXPR-13: of two named arguments that can fail, the one written
/// first is evaluated first, the index before the division, and each is given
/// to its own parameter. FN-14: a call of a function written in place assigns
/// no place, so one argument that can fail stays nested in its call.
#[test]
fn named_arguments_are_evaluated_as_written() {
    let unit = module(
        r#"module m
const fn diff(x: i64, y: i64) -> i64 => x - y
const fn three(a: i64, b: i64, c: i64) -> i64 => a - b * c
const fn id(v: i64) -> i64 => v
fn first_failure(xs: list<i64>, z: i64) -> i64 {
    when all_valid(xs) { return diff(y: xs[0], x: 1 // z) }
}
const fn turned(xs: list<i64>, z: i64) -> i64 => three(c: xs[0], a: 1 // z, b: 2 // z)
fn in_place(x: i64) -> i64 {
    when {
        var n = x
        return id((fn(v: i64) => v)(n))
    }
}
"#,
    );
    let divided = |by: &str, value: u8| {
        format!("::hglrt::floordiv__i64_i64<::hglrt::ZeroPolicy::fail>({value}, {by}); ")
    };
    for part in [
        &format!(
            "const ::hgraph::Int argument_00_ = ::hglrt::checked_whole(::hglrt::child(xs_hgl, 0)); \
             const ::hgraph::Int argument_01_ = {}\
             return ::hgl::m_hgl::m_::diff_hgl(argument_01_, argument_00_); }}()",
            divided("::hglrt::checked_whole(z_hgl)", 1)
        ),
        &format!(
            "const ::hgraph::Int& argument_00_ = ::hglrt::item(xs_hgl, 0); \
             const ::hgraph::Int argument_01_ = {}const ::hgraph::Int argument_02_ = {}\
             return ::hgl::m_hgl::m_::three_hgl(argument_01_, argument_02_, argument_00_); }}()",
            divided("z_hgl", 1),
            divided("z_hgl", 2)
        ),
        "::hglrt::publish(out_, ::hgl::m_hgl::m_::id_hgl(anonymous_00_(n_hgl)));",
    ] {
        assert!(unit.contains(part), "{part}\n{unit}");
    }
}

/// FN-15, EXPR-2: a place held for a `var` parameter could be one that a
/// later argument, running statements of its own, replaces or grows: the
/// place's index is held in turn, and the place is taken where the call
/// is made.
#[test]
fn a_place_beside_an_argument_that_runs_statements_is_taken_at_the_call() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const fn bump(var count: i64, by: i64) {\n",
            "    count = by\n",
            "}\n",
            "const fn grown() -> i64 {\n",
            "    var items = [10]\n",
            "    bump(items[0], {\n",
            "        items = [20, 30]\n",
            "        1\n",
            "    })\n",
            "    return 0\n",
            "}\n",
        ),
    )]);
    assert_eq!(emitted.reported, Vec::<String>::new());
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    assert!(
        unit.contains(
            "[&] { const ::hgraph::Int index_00_ = 0; const ::hgraph::Int argument_02_ = "
        ) && unit.contains(
            "auto& argument_01_ = ::hglrt::item(items_hgl, index_00_); \
             return ::hgl::m_hgl::m_::bump_hgl(argument_01_, argument_02_); }();"
        ),
        "{unit}"
    );
}
