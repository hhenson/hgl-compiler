//! Core's native value candidates for `len`, `has` of a dictionary and of a
//! set, and `remove` (`COLL-1` to `COLL-5`, hgl-compiler#1337).
//!
//! These tests verify the exact C++ symbols emitted for all nine candidates,
//! lifted `len`/`has`, and `remove` on a `var` local and a node `state`.
//! Core's `join`, an HGL candidate over a list or a pack, is here too
//! (`OPS-11`), with the configuration it takes (`FN-18`).

use crate::{emit_with, in_order, module as written};

/// `snippet` appears in `unit` exactly `times` times.
#[track_caller]
fn has(unit: &str, snippet: &str, times: usize) {
    assert_eq!(
        unit.matches(snippet).count(),
        times,
        "`{snippet}` in:\n{unit}"
    );
}

/// TYPE-11, TYPE-14, FN-12, GEN-5: the selected list candidate reads the
/// available window, including when the window may be omitted.
#[test]
fn lifted_len_reads_optional_windows_as_lists() {
    let unit = written(
        "module m
struct Feed { prices: rolling_window<f64, 3, 2> }
fn required(prices: rolling_window<f64, 3, 2>) -> i64 => len(prices)
fn optional(prices: rolling_window<f64, 3, 2>?) -> i64 => len(prices)
fn field(feed: Feed) -> i64 => len(feed.prices)
",
    );
    has(&unit, "::hglrt::len_list_T_<::hgraph::Float>(", 3);
    has(&unit, "::hglrt::borrow_window(", 3);
}

/// FN-12, TYPE-11: reading through a second helper still borrows the
/// samples. Returning the entire list must take an independent snapshot.
#[test]
fn window_readers_and_owned_results() {
    let unit = written(
        "module m
const fn first(xs: list<i64>) -> i64 => xs[0]
const fn score(xs: list<i64>) -> i64 => first(xs) + len(xs)
const fn keep(xs: list<i64>) -> list<i64> => xs
fn scored(w: rolling_window<i64, 3, 1>) -> i64 => score(w)
fn saved(w: rolling_window<i64, 3, 1>) -> list<i64> => keep(w)
",
    );
    has(&unit, "score_hgl(::hglrt::borrow_window(", 1);
    has(&unit, "const ::hglrt::window_samples<::hgraph::Int>&", 3);
    has(&unit, "keep_hgl(::hglrt::borrow_window(", 1);
    has(&unit, "return xs_hgl;", 2);
}

/// FN-12, FN-14, CTRL-6, CTRL-10: borrow through a callback and through
/// branch selection. Only a branch giving the source list owns it.
#[test]
fn window_captures_and_selected_results_borrow_on_entry() {
    let unit = written(
        "module m
const fn apply(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)
const fn captured(xs: list<i64>) -> i64 => apply(fn(x) => x + xs[0] + len(xs), 0)
const fn selected(xs: list<i64>) -> list<i64> {
    switch len(xs) {
        case 1: return xs
        default: return if xs[0] == 2 { xs } else { [10] }
    }
}
fn capture_reads(w: rolling_window<i64, 2, 1>) -> i64 => captured(w)
fn branch(w: rolling_window<i64, 2, 1>) -> list<i64> => selected(w)
",
    );
    has(&unit, "captured_hgl(::hglrt::borrow_window(", 1);
    has(&unit, "selected_hgl(::hglrt::borrow_window(", 1);
    assert!(
        unit.lines()
            .any(|line| { line.contains("anonymous_") && line.contains("const auto&") })
    );
    has(&unit, "return xs_hgl;", 2);
    has(&unit, "::hglrt::checked_whole(", 0);
}

/// CTRL-17: an entry that changes its source visits the original values.
#[test]
fn list_comprehension_snapshots_a_mutated_source() {
    let unit = written(
        "module m
const fn changed() -> list<i64> {
    var xs: list<i64> = [1, 2]
    return [for x in xs: {
        append(xs, 3)
        x
    }]
}
",
    );
    has(&unit, "const auto comprehension_source_", 1);
    has(&unit, "= xs_hgl;", 1);
}

/// FN-12, FN-18, EXPR-3, EXPR-17: a scalar beside the list, a forwarded
/// alias and a comprehension all retain the view. Only the output list
/// of the comprehension is built in its borrowed overload.
#[test]
fn window_arguments_follow_their_parameter_and_aliases() {
    let unit = written(
        "module m
const fn pick(xs: list<i64>, i: i64) -> i64 => xs[i]
const fn oldest(xs: list<i64>) -> i64 {
    let ys = xs
    return pick(i: 0, xs: ys)
}
const fn squares(xs: list<i64>) -> list<i64> => [for x in xs: x * x]
fn direct(w: rolling_window<i64, 3, 1>) -> i64 => pick(w, 0)
fn forwarded(w: rolling_window<i64, 3, 1>) -> i64 => oldest(w)
fn squared(w: rolling_window<i64, 3, 1>) -> list<i64> => squares(w)
",
    );
    has(&unit, "::hglrt::borrow_window(", 3);
    has(&unit, "::hglrt::checked_whole(", 0);
    has(&unit, "const ::hglrt::window_samples<::hgraph::Int>&", 3);
    has(&unit, "const auto& ys_hgl = xs_hgl;", 2);
    has(&unit, "pick_hgl(ys_hgl, 0)", 2);
    let (_, overload) = unit
        .split_once("squares_hgl([[maybe_unused]] const ::hglrt::window_samples")
        .expect("borrowed comprehension");
    let body = overload.split("}()").next().unwrap();
    has(body, "comprehension_source_", 0);
    has(body, "const auto& x_hgl : xs_hgl", 1);
    has(body, "::hglrt::list<::hgraph::Int> comprehension_items_", 1);
}

/// FN-12, EXPR-3: an unrelated local list in the same reader keeps its
/// ordinary type even when the window reaches the call through two aliases.
#[test]
fn only_aliases_of_window_parameters_follow_the_view_type() {
    let unit = written(
        "module m
const fn offset(xs: list<i64>) -> i64 {
    let ys = xs
    let zs = ys
    var items: list<i64> = [1]
    append(items, 2)
    let view = items
    return zs[0] + view[0]
}
fn shifted(w: rolling_window<i64, 3, 1>) -> i64 => offset(w)
",
    );
    has(&unit, "offset_hgl(::hglrt::borrow_window(", 1);
    has(&unit, "const auto& zs_hgl = ys_hgl;", 2);
    let ordinary = "const ::hglrt::list<::hgraph::Int>& view_hgl = items_hgl;";
    has(&unit, ordinary, 2);
}

/// FN-12: the same callee can borrow two windows together or just one.
#[test]
fn window_overloads_are_selected_by_the_borrowed_slots() {
    let unit = written(
        "module m
const fn pair(a: list<i64>, b: list<i64>) -> i64 => a[0] + b[0]
const fn both(xs: list<i64>) -> i64 => pair(xs, xs) + pair(xs, [1])
fn read(w: rolling_window<i64, 3, 1>) -> i64 => both(w)
",
    );
    has(&unit, "both_hgl(::hglrt::borrow_window(", 1);
    has(&unit, "window_samples<::hgraph::Int>& a_hgl", 2);
    has(&unit, "window_samples<::hgraph::Int>& b_hgl", 1);
}

/// FN-12: rotating seven borrowed lists and replacing the last one can
/// reach 127 nonempty subsets. Only the seven single-slot overloads needed
/// by the second caller should survive, alongside the ordinary definition.
#[test]
fn recursive_window_overloads_are_bounded_per_call() {
    let unit = written(
        "module m
const fn rotate(a: list<i64>, b: list<i64>, c: list<i64>, d: list<i64>,
                e: list<i64>, f: list<i64>, g: list<i64>, n: i64) -> i64 {
    if n == 0 { return a[0] }
    if a[0] > 0 { return rotate(b, c, d, e, f, g, a, n - 1) }
    return rotate(b, c, d, e, f, g, [0], n - 1)
}
const fn many(xs: list<i64>) -> i64 => rotate(xs, xs, xs, xs, xs, xs, xs, 7)
const fn few(xs: list<i64>) -> i64 => rotate(xs, [0], [0], [0], [0], [0], [0], 7)
fn wide(w: rolling_window<i64, 3, 1>) -> i64 => many(w)
fn narrow(w: rolling_window<i64, 3, 1>) -> i64 => few(w)
",
    );
    has(&unit, "many_hgl(::hglrt::checked_whole(", 1);
    has(&unit, "few_hgl(::hglrt::borrow_window(", 1);
    has(&unit, "::hgraph::Int rotate_hgl(", 8);
    has(&unit, "const ::hglrt::window_samples<::hgraph::Int>&", 8);
}

/// COLL-1 to COLL-4: all nine native value candidates emit their exact
/// `hglrt::` provider names and template arguments, including fixed-size
/// `list<T, N>` passed to `len<T>(values: list<T>)`.
#[test]
fn all_nine_collection_operation_candidates_emit_their_runtime_symbols() {
    let unit = written(
        r#"module m

const fn list_len(xs: list<i64>) -> i64 => len(xs)
const fn fixed_len(xs: list<i64, 3>) -> i64 => len(xs)
const fn set_len(xs: set<str>) -> i64 => len(xs)
const fn dict_len(xs: dict<str, i64>) -> i64 => len(xs)
const fn str_len(xs: str) -> i64 => len(xs)
const fn bytes_len(xs: bytes) -> i64 => len(xs)

const fn dict_has(book: dict<str, i64?>, key: str) -> bool => has(book, key)
const fn set_has(days: set<str>, key: str) -> bool => has(days, key)

const fn dict_remove(book: dict<str, i64>, key: str) -> dict<str, i64> {
    var rest = book
    remove(rest, key)
    return rest
}

const fn set_remove(days: set<str>, key: str) -> set<str> {
    var rest = days
    remove(rest, key)
    return rest
}
"#,
    );
    has(&unit, "::hglrt::len_list_T_<::hgraph::Int>(xs_hgl)", 1);
    has(&unit, "::hglrt::len_list_T_<::hgraph::Int>(", 2);
    has(&unit, "::hglrt::len_set_T_<::hgraph::Str>(xs_hgl)", 1);
    has(
        &unit,
        "::hglrt::len_dict_K__V_<::hgraph::Str, ::hgraph::Int>(xs_hgl)",
        1,
    );
    has(&unit, "::hglrt::len_str(xs_hgl)", 1);
    has(&unit, "::hglrt::len_bytes(xs_hgl)", 1);
    has(
        &unit,
        "::hglrt::has_dict_K__V__K<::hgraph::Str, ::std::optional<::hgraph::Int>>(book_hgl, key_hgl)",
        1,
    );
    has(
        &unit,
        "::hglrt::has_set_T__T<::hgraph::Str>(days_hgl, key_hgl)",
        1,
    );
    has(
        &unit,
        "::hglrt::remove_dict_K__V__K<::hgraph::Str, ::hgraph::Int>(rest_hgl, key_hgl);",
        1,
    );
    has(
        &unit,
        "::hglrt::remove_set_T__T<::hgraph::Str>(rest_hgl, key_hgl);",
        1,
    );
}

/// COLL-4, COLL-5, FN-6: `len` and `has` lift into graph nodes, and `remove`
/// mutates a node's `state` place inside `when`.
#[test]
fn lifted_len_and_has_and_state_remove_emit_without_refusals() {
    let unit = written(
        r#"module m

fn dict_count(limits: dict<str, i64>) -> i64 => len(limits)
fn bytes_count(data: bytes) -> i64 => len(data)
fn listed(limits: dict<str, i64>, name: str) -> bool => has(limits, name)
fn member(days: set<str>, day: str) -> bool => has(days, day)

fn drop_seen(key: str) -> i64 {
    state held: dict<str, i64> = {"a": 1, "b": 2}
    when {
        remove(held, key)
        return len(held)
    }
}
"#,
    );
    has(
        &unit,
        "::hglrt::len_dict_K__V_<::hgraph::Str, ::hgraph::Int>(held_hgl)",
        1,
    );
    has(&unit, "::hglrt::len_input(::hglrt::readable_input(", 1);
    has(&unit, "::hglrt::len_bytes(", 1);
    has(&unit, "::hglrt::has_input(", 2);
    has(
        &unit,
        "::hglrt::remove_dict_K__V__K<::hgraph::Str, ::hgraph::Int>(held_hgl, ",
        1,
    );
}

/// OPS-11, FN-8, FN-18: `join` visits its list, or its pack's entries in
/// argument order, and puts the separator before each piece but the first.
/// The separator is the first argument, one space where it is left out.
#[test]
fn join_visits_its_pieces_in_order() {
    let source = r#"module m
const fn listed(parts: list<str>) -> str => join{separator: "/"}(parts)
const fn packed(a: str, b: str, c: str) -> str => join{separator: "/"}(a, b, c)
const fn spaced(a: str, b: str, c: str) -> str => join(a, b, c)
"#;
    let emitted = emit_with(&[("m.hgl", source)], &hgl_hgraph::runtime::provides);
    assert_eq!(emitted.reported, Vec::<String>::new());
    let text = |path: &str| {
        let mut files = emitted.output.files.iter();
        let file = files.find(|file| file.path == path);
        &file.unwrap_or_else(|| panic!("{path} is written")).text
    };
    let unit = text("modules/mod-m.cpp");
    has(unit, "(::hgraph::Str{\"/\"}, parts_hgl)", 1);
    has(unit, "(::hgraph::Str{\"/\"}, a_hgl, b_hgl, c_hgl)", 1);
    has(unit, "(::hgraph::Str{\" \"}, a_hgl, b_hgl, c_hgl)", 1);

    let core = text("modules/mod-core.cpp");
    // The whole of what follows the two empty texts: the list itself is
    // visited, or the pack's entries in the order given, and all three steps
    // are inside the loop.
    let visits = |pieces: &str| {
        format!(
            "    for (const ::hgraph::Str& piece_hgl : {pieces})
    {{
        text_hgl.append(prefix_hgl);
        text_hgl.append(piece_hgl);
        prefix_hgl = separator_hgl;
    }}
    return text_hgl;
}}
"
        )
    };
    let empty = "prefix_hgl = ::hgraph::Str{\"\"};\n";
    let list = "::hglrt::list<::hgraph::Str>";
    has(core, &format!("{empty}{}", visits("pack_1_0_hgl")), 1);
    let entries = format!(
        "    const {list} items_00_ = {list}{{pack_1_0_hgl, pack_1_1_hgl, pack_1_2_hgl}};\n"
    );
    has(core, &format!("{empty}{entries}{}", visits("items_00_")), 1);
}

/// FN-18, UNIT-8: a value function and a node take the parameters of their
/// braces first, as declared. A call gives each its own, and a default to one
/// left out, whatever the order written.
#[test]
fn configuration_stands_in_its_parameters_slots() {
    let unit = written(
        "module m
const fn adjusted{offset: i64 = 2, base: i64}(value: i64) -> i64 => value + base + offset
const fn defaulted(x: i64) -> i64 => adjusted{base: 3}(x)
const fn swapped(x: i64) -> i64 => adjusted{base: 3, offset: 4}(x)
fn shifted{offset: i64, const width: i64 = 10}(value: i64) -> i64 {
    when valid(value) && valid(offset) { return value + offset * width }
}
",
    );
    has(&unit, "::adjusted_hgl(2, 3, x_hgl)", 1);
    has(&unit, "::adjusted_hgl(4, 3, x_hgl)", 1);
    let (_, node) = unit.split_once("// shifted{").expect("the node `shifted`");
    let (_, node) = node.split_once("static void eval(").unwrap();
    in_order(
        node,
        &[
            "::hgraph::In<\"offset\", ",
            "::hgraph::Scalar<\"width\", ::hgraph::Int> ",
            "::hgraph::In<\"value\", ",
        ],
    );
}

/// COLL-2, TIME-9a.3, ERR-14: each probe checks the dictionary and
/// looks up just one child, even inside a comprehension.
#[test]
fn structural_has_looks_up_one_entry() {
    let unit = written(
        "module m
abstract struct Shape { name: str }
struct Round : Shape { radius: f64 }
fn hits(book: dict<str, Shape>, probes: list<str>) -> list<bool> {
    when { return [for k in probes: has(book, k)] }
}
",
    );
    has(&unit, "::hglrt::checked_structure_view(book_hgl, ", 1);
    has(&unit, "::hglrt::structural_has(", 1);
    has(&unit, "::hglrt::structure(", 0);
}

/// EXPR-2, EXPR-3, COLL-2, TIME-9a.3, CTRL-13: `structural_has` evaluates
/// `store` at its turn in written argument order rather than ahead of `key`,
/// and nested fallible selectors block hoisting an outer selector's return.
#[test]
fn structural_has_preserves_named_argument_order() {
    let key_first = emit_with(
        &[(
            "m.hgl",
            "module m
abstract struct Shape { id: i64 }
struct Leaf : Shape { extra: i64 }
fn key_early(book: dict<str, Shape>, quit: bool) -> i64 {
    when {
        let hit = has(
            key: if quit { return 0 } else { \"k\" },
            store: book,
        )
        return if hit { 1 } else { 2 }
    }
}
fn store_first(books: list<dict<str, Shape>>, quit: bool) -> i64 {
    when {
        let hit = has(
            books[if quit { return 0 } else { 0 }],
            \"k\",
        )
        return if hit { 1 } else { 2 }
    }
}
fn nested_shown_key_first(
    outer: list<list<list<dict<str, Shape>>>>,
    const i: i64,
    quit: bool,
) -> i64 {
    when {
        for nested in outer {
            let hit = has(
                getitem_(key: if quit { return 7 } else { 0 }, container: nested[i]),
                \"k\",
            )
            if hit {
                return 1
            }
        }
        return 2
    }
}
",
        )],
        &|_| true,
    );
    assert!(key_first.reported.is_empty(), "{:?}", key_first.reported);
    let unit = key_first
        .output
        .files
        .iter()
        .find(|file| file.path.ends_with(".cpp"))
        .expect("a module unit");
    has(&unit.text, "::hglrt::structural_has(", 3);

    // An early-returning `if` must not hoist ahead of an earlier `key` with
    // side effects or ahead of an earlier fallible selector (input or `for`).
    for source in [
        "module m
abstract struct Shape { id: i64 }
struct Leaf : Shape { extra: i64 }
fn probe(books: list<dict<str, Shape>>) -> i64 {
    state seen: i64 = 0
    when {
        let hit = has(
            key: {
                seen = 1
                \"k\"
            },
            store: books[if seen == 0 { return seen } else { 0 }],
        )
        return if hit { seen } else { seen }
    }
}
",
        "module m
abstract struct Shape { id: i64 }
struct Leaf : Shape { extra: i64 }
fn probe(groups: list<list<dict<str, Shape>>>) -> i64 {
    state seen: i64 = 0
    when {
        for books in groups {
            let hit = has(
                key: {
                    seen = 1
                    \"k\"
                },
                store: books[if seen == 0 { return seen } else { 0 }],
            )
            if hit {
                seen += 0
            }
        }
        return seen
    }
}
",
        "module m
abstract struct Shape { id: i64 }
struct Leaf : Shape { extra: i64 }
fn nested_input(groups: list<list<dict<str, Shape>>>, const i: i64, quit: bool) -> i64 {
    when {
        let hit = has(groups[i][if quit { return 7 } else { 0 }], \"k\")
        return if hit { 1 } else { 2 }
    }
}
",
        "module m
abstract struct Shape { id: i64 }
struct Leaf : Shape { extra: i64 }
fn nested_shown(outer: list<list<list<dict<str, Shape>>>>, const i: i64, quit: bool) -> i64 {
    when {
        for nested in outer {
            let hit = has(nested[i][if quit { return 7 } else { 0 }], \"k\")
            if hit {
                return 1
            }
        }
        return 2
    }
}
",
    ] {
        let emitted = emit_with(&[("m.hgl", source)], &|_| true);
        assert!(
            emitted
                .reported
                .iter()
                .any(|message| message.contains("a block or an `if` that returns, as a value")),
            "{:?}",
            emitted.reported
        );
    }
}

/// COLL-1 to COLL-3, COLL-6, SET-1, TIME-1 (#5348): a question about a set or
/// a dictionary input asks the input, and no value is made of it.
#[test]
fn questions_about_an_input_copy_nothing() {
    let unit = written(
        "module m
fn sizes(book: dict<str, i64>, days: set<str>) -> i64 { when { return len(book) + len(days) } }
fn empty(book: dict<str, i64>) -> bool { when { return len(book) == 0 } }
fn held(book: dict<str, i64>, days: set<str>, key: str) -> bool {
    when { return has(book, key) && has(days, key) }
}
fn within(book: dict<str, i64>, days: set<str>, key: str) -> bool {
    when { return key in book || key in days }
}
fn names(book: dict<str, i64>) -> i64 { when { return len(keys(book)) } }
",
    );
    has(&unit, "::hglrt::len_input(::hglrt::readable_input(", 3);
    has(&unit, "::hglrt::has_input(", 2);
    has(&unit, "::hglrt::in_input(", 2);
    has(&unit, "::hglrt::keys_input(::hglrt::readable_input(", 1);
    for whole in ["book_hgl", "days_hgl"] {
        has(&unit, &format!("checked_whole({whole})"), 0);
    }
}

/// COLL-6, COLL-11, TIME-1: a dictionary's entry, and a key whose type can
/// declare its `==`, are still looked up in the value read whole.
#[test]
fn an_entry_or_a_struct_key_reads_the_input_whole() {
    let unit = written(
        "module m
struct Id { name: str }
fn entry(book: dict<str, i64>, key: str) -> bool { when { return (key, 1) in book } }
fn known(ids: set<Id>, id: atomic<Id>) -> bool { when { return has(ids, id) } }
",
    );
    has(&unit, "::hglrt::in_input(", 0);
    has(&unit, "::hglrt::has_input(", 0);
    has(&unit, "checked_whole(book_hgl)", 1);
    has(&unit, "checked_whole(ids_hgl)", 1);
}
