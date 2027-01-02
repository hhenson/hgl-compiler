//! TYPE-10, GEN-5d: a fixed-size list given to an unsized parameter
//! (hgl-compiler#2376). The two lists have different C++ types.
//! A connection of one reaches a lifted value function (hgl-compiler#1047),
//! and a graph's or a node's input as a growing list (hgl-compiler#1045).

use super::emit;

/// UNIT-8, TYPE-10, GEN-5d: a `list<T>` or `list<T>?` parameter given a fixed-size
/// list, by a call or by its default, is given an unsized list of its
/// entries: the C++ types of the two lists differ.
#[test]
fn a_fixed_list_reaches_an_unsized_parameter_as_its_entries() {
    let emitted = emit(&[(
        "m.hgl",
        "module m
const L: list<i64, 2> = [4, 5]
const PRESENT: list<i64, 2>? = [4, 5]
const ABSENT: list<i64, 2>? = null
const fn defaults(xs: list<i64>? = PRESENT, ys: list<i64>? = ABSENT) -> i64 =>
    if xs == null || ys != null { 0 } else { xs[1] }
const fn use_defaults() -> i64 => defaults()
const fn plain(xs: list<i64> = L) -> i64 => xs[1]
const fn maybe(xs: list<i64>? = L) -> i64 => if xs == null { 0 } else { xs[1] }
const fn given(v: list<i64, 2>) -> i64 => maybe(v)
const fn optional(v: list<i64, 2>?) -> i64 => maybe(v)
const fn left_out() -> i64 => plain()
const fn left_out_nullable() -> i64 => maybe()
fn lifted(a: i64, const v: list<i64, 2>) -> i64 => a + maybe(v)
",
    )]);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let module = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    let body = |function: &str| {
        let start = module
            .find(&format!("::hgraph::Int {function}_hgl("))
            .unwrap_or_else(|| panic!("no `{function}`: {module}"));
        let text = &module[start..];
        &text[..text.find("\n}\n").unwrap()]
    };
    let list = "::hglrt::list<::hgraph::Int>";
    assert!(
        body("given").contains(&format!("return {list}(entries_.begin(), entries_.end());")),
        "{}",
        body("given")
    );
    let defaults = body("use_defaults");
    assert_eq!(
        defaults
            .matches("if (!entries_) return ::std::nullopt;")
            .count(),
        2,
        "{defaults}"
    );
    assert_eq!(
        defaults
            .matches("entries_->begin(), entries_->end()")
            .count(),
        2,
        "{defaults}"
    );
    let optional = body("optional");
    assert!(
        optional.contains("if (!entries_) return ::std::nullopt;"),
        "{optional}"
    );
    assert!(
        optional.contains(&format!(
            "::std::optional<{list}>(::std::in_place, entries_->begin(), entries_->end());"
        )),
        "{optional}"
    );
    for function in ["left_out", "left_out_nullable"] {
        let body = body(function);
        assert!(body.contains(&format!("-> {list} {{")), "{body}");
        assert!(body.contains(".emplace_back(entry_hgl);"), "{body}");
    }
}

/// TYPE-10, FN-12: a lifted value function takes a fixed-size list's
/// connection as it is. A graph's or a node's unsized input is given the
/// growing list of its positions.
#[test]
fn a_fixed_list_connection_reaches_an_unsized_temporal_input() {
    let lifted = emit(&[(
        "m.hgl",
        "module m
const fn value(xs: list<f64>) -> f64 => xs[0]
fn to_value(p: list<f64, 2>) -> f64 => value(p)
const fn count<T>(x: T) -> i64 => 1
const fn count_all<...Ts>(xs: ...Ts) -> i64 => 1
fn to_written(p: list<f64, 2>) -> i64 => count<list<f64>>(p)
fn to_pack(p: list<f64, 2>) -> i64 => count_all<list<f64>>(p)
",
    )]);
    assert!(lifted.reported.is_empty(), "{:?}", lifted.reported);
    assert!(!lifted.module_cpp("m").contains("unsized_list"));
    let temporal = emit(&[(
        "m.hgl",
        "module m
fn first(xs: list<f64>) -> f64 => xs[0]
fn node(xs: list<f64>) -> f64 { when { if valid(xs[0]) { return xs[0] } } }
fn to_graph(p: list<f64, 2>) -> f64 => first(p)
fn to_node(p: list<f64, 2>) -> f64 => node(p)
fn same<T>(x: T) -> i64 => 1
fn all<...Ts>(xs: ...Ts) -> i64 => 1
fn to_written(p: list<f64, 2>) -> i64 => same<list<f64>>(p)
fn to_pack(p: list<f64, 2>) -> i64 => all<list<f64>>(p)
",
    )]);
    assert!(temporal.reported.is_empty(), "{:?}", temporal.reported);
    let text = temporal.module_cpp("m");
    let element = "::hgraph::TS<::hgraph::Float>";
    let grown = format!(
        "::hglrt::unsized_list<::hgraph::TSL<{element}>, ::hgraph::TSL<{element}, 2>>(wiring_, "
    );
    assert_eq!(text.matches(&grown).count(), 4, "{text}");
}

/// EXPR-9, TYPE-10: a list of connections has a fixed length through
/// a local and when observed only for its ticks (#2087).
#[test]
fn inferred_connections_wire_as_a_fixed_list() {
    let emitted = super::emit_with(
        &[(
            "m.hgl",
            "module m
fn sized(v: list<i64, 2>) -> i64 {
    when valid([]) {
        if all_valid(v) { return v[0] + v[1] }
        return 0
    }
}
fn couple(a: i64, b: i64) -> i64 {
    let v = [a, b]
    sized(v)
}
fn mixed(a: i64) -> i64 {
    let v = [a, 4]
    sized(v)
}
fn count(t: signal) -> i64 {
    state n: i64 = 0
    when modified(t) {
        n += 1
        return n
    }
}
fn observed(a: i64, b: i64) -> i64 => count([a, b])
fn bound(a: i64, b: i64) -> i64 {
    let v = [a, b]
    count(v)
}
test stage { assert eval couple([1, _, 3], [_, 2, 4]) == [0, 3, 7] }
test fixed { assert eval mixed([_, 1, 2]) == [0, 5, 6] }
test ticks { assert eval observed([1, _, 3], [_, 2, 4]) == [1, 2, 3] }
test named { assert eval bound([1, _, 3], [_, 2, 4]) == [1, 2, 3] }
",
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    for name in ["stage", "fixed", "ticks", "named"] {
        assert_eq!(emitted.blocked(name), None, "{name}");
    }
}

/// The C++ unit for module `m` when the module declares a native helper
/// (NATIVE-1, NATIVE-7) whose provider is available.
#[track_caller]
fn module_with_provider(text: &str) -> String {
    let (told, output) =
        super::services::with_providers(&[("m.hgl", text)], &|_| Ok("/lib".to_string()));
    assert!(told.is_empty(), "{told:?}");
    output
        .files
        .into_iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .expect("the module is written")
        .text
}

/// GEN-13, TYPE-10, UNIT-13: use the proved extent at the instance
/// while keeping the module constant's original storage and single read
/// when its element value stays unknown at compile time (NATIVE-1).
#[test]
fn a_named_open_list_supplies_the_fixed_array() {
    let text = module_with_provider(
        "module m
struct Money { minor: i64 }
native const fn seed() -> i64
const OPENING: list<Money> = [Money(minor: seed())]
const fn batch<const X: list<Money, 1>>() -> list<Money, 1> => X
const fn opening() -> list<Money, 1> => batch<OPENING>()
",
    );
    assert!(
        text.contains("::hglrt::sized_constant<::std::array<")
            && text.contains("Money_hgl, 1>>(::hgl::m_hgl::m_::OPENING_hgl())"),
        "{text}"
    );
}

/// EXPR-7, GEN-13, TYPE-10: a projection may resolve to the same named
/// list. Use separate programs so a prior instance cannot mask a failure.
#[test]
fn a_projected_list_supplies_a_fixed_array() {
    for (declaration, projection) in [
        ("const PAIR: tuple<i64, list<Row>> = (0, ROWS)", "PAIR[1]"),
        ("const BOX: Box = Box(rows: ROWS)", "BOX.rows"),
        ("const BOOK: dict<i64, list<Row>> = {7: ROWS}", "BOOK[7]"),
    ] {
        let text = module_with_provider(&format!(
            "module m
struct Row {{ n: i64 }}
struct Box {{ rows: list<Row> }}
native const fn seed() -> i64
const ROWS: list<Row> = [Row(n: seed())]
{declaration}
const fn take<const X: list<Row, 1>>() -> list<Row, 1> => X
const fn read() -> list<Row, 1> => take<{projection}>()
"
        ));
        assert!(
            text.contains("::hglrt::sized_constant<::std::array<"),
            "{projection}\n{text}"
        );
    }
}

/// TYPE-10, TYPE-14: the fixed dimension can be below an open list
/// and an optional row.
#[test]
fn a_named_list_can_refine_only_the_present_rows() {
    let text = module_with_provider(
        "module m
struct Row { n: i64 }
native const fn seed() -> i64
const ROWS: list<list<Row>?> = [null, [Row(n: seed())]]
const fn take<const X: list<list<Row, 1>?>>() -> list<list<Row, 1>?> => X
const fn read() -> list<list<Row, 1>?> => take<ROWS>()
",
    );
    assert!(
        text.contains("::hglrt::sized_constant<::hglrt::list<::std::optional<::std::array<"),
        "{text}"
    );
}

/// GEN-14c, EXPR-1, TST-4: keep the comparison after the generic call,
/// including the sum before it, in the executable test.
#[test]
fn a_venue_count_comparison_emits_all_four_assertions() {
    let source = include_str!("../../../../examples/sized-batches/sized_batches.hgl");
    let start = source.find("const fn report_label<").unwrap();
    let end = source[start..].find("\n}").unwrap() + start + 2;
    let program = format!("module m\nconst VENUES: i64 = 2\n{}\n", &source[start..end]);
    let emitted = super::emit_with(&[("m.hgl", &program)], &hgl_hgraph::runtime::provides);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    assert_eq!(
        emitted.blocked("a_report_is_labelled_by_its_venue_count"),
        None
    );
    let text = emitted.module_cpp("m");
    assert_eq!(text.matches("::testing::check(").count(), 4, "{text}");
}
