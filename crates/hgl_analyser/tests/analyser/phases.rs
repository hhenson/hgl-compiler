//! The analyser against the rules on what a temporal function's body
//! describes. Each test cites its rule.

use crate::common;

use common::{check, check_broken, marked};

/// MAP-9 gives the callback its key, or a growing list's position, as a
/// connection, which a `const` parameter cannot take (FN-1).
#[test]
fn keyed_maps_cannot_supply_the_key_to_a_constant_parameter() {
    let checked = check(&[(
        "m.hgl",
        r#"module m
fn const_key(member: i64, const key: i64) -> i64 => member + key
fn const_position(const position: i64, member: i64) -> i64 => member + position
fn connection_key(member: i64, key: i64, const offset: i64) -> i64 => member + key + offset

fn keyed(items: dict<i64, i64>) -> dict<i64, i64> =>
    map(const_key, items)
fn renamed(items: dict<i64, i64>) -> dict<i64, i64> =>
    map{key: "position"}(const_position, items)
fn with_constant(items: dict<i64, i64>) -> dict<i64, i64> =>
    map(connection_key, items, offset: 2)
fn fixed(items: list<i64, 2>) -> list<i64, 2> =>
    map(const_key, items)
fn growing(items: list<i64>) -> list<i64> =>
    map(const_key, items)
fn growing_renamed(items: list<i64>) -> list<i64> =>
    map{key: "position"}(const_position, items)

fn note_const_key(member: i64, const key: i64) { when { debug_print("{} {}", key, member) } }
fn note_const_position(const position: i64, member: i64) { when { debug_print("{} {}", position, member) } }
fn note_connection_key(member: i64, key: i64, const offset: i64) { when { debug_print("{} {}", key + offset, member) } }

fn noted(items: dict<i64, i64>) { map(note_const_key, items) }
fn noted_renamed(items: dict<i64, i64>) { map{key: "position"}(note_const_position, items) }
fn noted_with_constant(items: dict<i64, i64>) { map(note_connection_key, items, offset: 2) }
fn noted_fixed(items: list<i64, 2>) { map(note_const_key, items) }
fn noted_growing(items: list<i64>) { map(note_const_key, items) }
fn noted_growing_renamed(items: list<i64>) { map{key: "position"}(note_const_position, items) }
"#,
    )]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:7:9 phase/connection.as_constant MAP-9",
            "m.hgl:9:26 phase/connection.as_constant MAP-9",
            "m.hgl:15:9 phase/connection.as_constant MAP-9",
            "m.hgl:17:26 phase/connection.as_constant MAP-9",
            // MAP-10: a map with no result gives its key the same way.
            "m.hgl:23:39 phase/connection.as_constant MAP-9",
            "m.hgl:24:64 phase/connection.as_constant MAP-9",
            "m.hgl:27:42 phase/connection.as_constant MAP-9",
            "m.hgl:28:67 phase/connection.as_constant MAP-9",
        ],
        "{}",
        checked.report
    );
}

/// MAP-2, MAP-7, FN-1, FN-3 (#5323): a map over a dictionary, a set or a
/// growing list gives a callback's `const` parameter what is fixed when the
/// graph is built, as a fixed-size map does. A connection rejects, and so does
/// a collection that is split, also a fixed one: a child has its entry only
/// when it starts.
#[test]
fn keyed_maps_give_a_constant_parameter_no_connection() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
fn scaled(x: i64, const k: i64) -> i64 => x * k
fn note(x: i64, const k: i64) { when { debug_print("{} {}", x, k) } }
fn sized(x: i64, const sizes: dict<str, i64>) -> i64 => x + len(sizes)
fn kept<T>(x: T, const k: T) -> T { when { return x } }

fn keyed(d: dict<str, i64>, n: i64) -> dict<str, i64> => map(scaled, d, k: n) #! phase/connection.as_constant FN-3
fn by_place(d: dict<str, i64>, n: i64) -> dict<str, i64> => map(scaled, d, n + 1) #! phase/connection.as_constant FN-3
fn growing(xs: list<i64>, n: i64) -> list<i64> => map(scaled, xs, k: n) #! phase/connection.as_constant FN-3
fn of_set(s: set<i64>, n: i64) -> dict<i64, i64> => map(scaled, s, k: n) #! phase/connection.as_constant FN-3
fn noted(d: dict<str, i64>, n: i64) { map(note, d, n) } #! phase/connection.as_constant FN-3
fn noted_growing(xs: list<i64>, n: i64) { map(note, xs, n) } #! phase/connection.as_constant FN-3
fn generic<T>(d: dict<str, T>, n: T) -> dict<str, T> => map(kept<T>, d, n) #! phase/connection.as_constant FN-3

fn split(d: dict<str, i64>, n: dict<str, i64>) -> dict<str, i64> => map(scaled, d, k: n) #! phase/connection.as_constant FN-3
fn split_fixed(d: dict<str, i64>) -> dict<str, i64> => map(scaled, d, {"a": 3, "b": 4}) #! phase/connection.as_constant FN-3
fn split_const(xs: list<i64>, const ks: list<i64>) -> list<i64> => map(scaled, xs, ks) #! phase/connection.as_constant FN-3
fn split_set(d: dict<i64, i64>, const ks: set<i64>) -> dict<i64, i64> => map(scaled, d, ks) #! phase/connection.as_constant FN-3
fn whole_live(d: dict<str, i64>, n: dict<str, i64>) -> dict<str, i64> => map(sized, d, n) #! phase/connection.as_constant FN-3

fn literal(d: dict<str, i64>) -> dict<str, i64> => map(scaled, d, 3)
fn handed(xs: list<i64>, const n: i64) -> list<i64> => map(scaled, xs, k: n + 1)
fn member(s: set<i64>) -> dict<i64, i64> => map(scaled, s, 2)
fn noted_fixed(d: dict<str, i64>) { map(note, d, 2) }
fn whole(d: dict<str, i64>) -> dict<str, i64> => map(sized, d, {"a": 3, "b": 4})
fn generic_fixed<T>(d: dict<str, T>, const n: T) -> dict<str, T> => map(kept<T>, d, n)
fn called(d: dict<str, i64>) -> dict<str, i64> => generic_fixed(d, 3)
"#,
    )]);
    // Each report is at the argument, not at the callback or the call.
    let places: Vec<_> = checked
        .findings
        .iter()
        .map(|each| (each.at.as_str(), each.primary.as_str()))
        .collect();
    assert_eq!(
        places,
        [
            ("m.hgl:7:76", "n"),
            ("m.hgl:8:76", "n + 1"),
            ("m.hgl:9:70", "n"),
            ("m.hgl:10:71", "n"),
            ("m.hgl:11:52", "n"),
            ("m.hgl:12:57", "n"),
            ("m.hgl:13:73", "n"),
            ("m.hgl:15:87", "n"),
            ("m.hgl:16:71", r#"{"a": 3, "b": 4}"#),
            ("m.hgl:17:84", "ks"),
            ("m.hgl:18:89", "ks"),
            ("m.hgl:19:88", "n"),
        ],
        "{}",
        checked.report
    );
}

/// FN-1, FN-3, FN-19: an entry of a temporal pack is a connection, as a
/// temporal parameter is, and so is what a call gives that is given one.
/// A `const` parameter takes neither, whether or not anything calls the
/// graph. A value function's pack holds ordinary values, which are no
/// constant expression there (#1496).
#[test]
fn a_temporal_pack_cannot_supply_a_constant_parameter() {
    marked(&[(
        "m.hgl",
        r#"module m
const fn k(const x: i64) -> i64 => x
fn tp(rest: ...i64{2}) -> i64 { when { return 1 } }
fn h(x: i64) -> i64 => k(x) #! phase/connection.as_constant FN-3
fn m(a: i64, b: i64) -> i64 => k(tp(a, b)) #! phase/connection.as_constant FN-3
fn i(rest: ...i64{2}) -> i64 => k(rest[0]) #! phase/connection.as_constant FN-3
fn l(rest: ...i64{2}) -> i64 => k(tp(...rest)) #! phase/connection.as_constant FN-3
operator es<R>(rest: ...i64) -> R
impl fn es(rest: ...i64{2}) -> i64 { when { return 1 } }
fn j(rest: ...i64{2}) -> i64 => k(es(...rest)) #! phase/connection.as_constant FN-3
const fn s(rest: ...i64{1}) -> i64 => k(rest[0]) #! type/argument.constant FN-1
"#,
    )]);
}

/// FN-19, FN-19d: a `let`, a slice and a loop read the same entries. The
/// place is told once, where it is written, and not again for a call that
/// gives the pack its entries (ERR-9).
#[test]
fn a_bound_pack_entry_cannot_supply_a_constant_parameter() {
    marked(&[(
        "m.hgl",
        r#"module m
fn sized(value: i64, const size: i64) -> i64 => value
fn alias(rest: ...i64{2}) -> i64 {
    let again = rest
    return sized(1, again[1]) #! phase/connection.as_constant FN-3
}
fn entry(rest: ...i64{2}) -> i64 {
    let first = rest[0]
    return sized(1, first) #! phase/connection.as_constant FN-3
}
fn sliced(rest: ...i64{2}) -> i64 => sized(1, rest[1:][0]) #! phase/connection.as_constant FN-3
fn looped(rest: ...i64{2}) -> i64 {
    var last = rest[0]
    for item in rest { last = sized(1, item) } #! phase/connection.as_constant FN-3
    return last
}
fn called(a: i64, b: i64) -> i64 => entry(a, b)
"#,
    )]);
}

/// FN-3, FN-6, FN-17: a call that spreads a pack that may be empty gives a
/// connection all the same where an argument it writes is one, or where the
/// function parameter it calls composes a graph.
#[test]
fn a_call_given_a_connection_beside_a_pack_is_one() {
    marked(&[(
        "m.hgl",
        r#"module m
const fn k(const x: i64) -> i64 => x
const fn add(x: i64, tail: ...i64) -> i64 => x
operator total(x: i64, tail: ...i64) -> i64
impl const fn total(x: i64, tail: ...i64) -> i64 => x
fn by_operator(x: i64, rest: ...i64) -> i64 => k(total(x, ...rest)) #! phase/connection.as_constant FN-3
fn name(x: i64, rest: ...i64) -> i64 => k(add(x, ...rest)) #! phase/connection.as_constant FN-3
fn sum(x: i64, rest: ...i64) -> i64 => k(add(1 + x, ...rest)) #! phase/connection.as_constant FN-3
fn nested(x: i64, rest: ...i64) -> i64 => k(add(add(x), ...rest)) #! phase/connection.as_constant FN-3
fn entry(rest: ...i64{1:*}) -> i64 => k(add(rest[0], ...rest[1:])) #! phase/connection.as_constant FN-3
fn chosen(x: i64, open: bool, rest: ...i64) -> i64 => k(add(if open { x } else { x + 1 }, ...rest)) #! phase/connection.as_constant FN-3
fn asked(open: bool, rest: ...i64) -> i64 => k(add(if open { 1 } else { 2 }, ...rest)) #! phase/connection.as_constant FN-3
fn deep(x: i64, rest: ...i64) -> i64 => k(add(add(add(x, ...rest), ...rest), ...rest)) #! phase/connection.as_constant FN-3
fn made<...As>(x: i64, args: ...As) -> i64 => k(add(x, ...{for a in arg_keys(As): 1})) #! phase/connection.as_constant FN-3
fn composed(f: fn(i64) -> i64, rest: ...i64) -> i64 => k(f(...rest)) #! phase/connection.as_constant FN-3
fn fixed(const x: i64, rest: ...i64) -> i64 => k(add(x, ...rest))
fn left(const x: i64, rest: ...i64) -> i64 => k(add(-x, ...rest))
const LIMIT: i64 = 4
fn literal(rest: ...i64) -> i64 => k(add(1, ...rest)) + k(add((-1), ...rest)) + k(add(LIMIT, ...rest))
fn local(x: i64, rest: ...i64{1:*}) -> i64 {
    let plain = 2
    let live = x + 1
    let head = rest[0]
    let accepted = k(add(plain, ...rest[1:]))
    let one = k(add(live, ...rest[1:])) #! phase/connection.as_constant FN-3
    return k(add(head, ...rest[1:])) #! phase/connection.as_constant FN-3
}
"#,
    )]);
}

/// EXPR-13, FN-6: a configured `!` is a call, which a live option makes a
/// connection though its operand is a literal, beside a pack as alone.
#[test]
fn a_configured_literal_beside_a_pack_is_what_its_option_is() {
    marked(&[(
        "m.hgl",
        r#"module m
impl const fn not_{strict: bool}(value: bool) -> bool => value
const fn k(const x: bool) -> bool => x
const fn pick(x: bool, tail: ...i64) -> bool => x
fn alone(flag: bool) -> bool => k(!{strict: flag} true) #! phase/connection.as_constant EXPR-14; phase/connection.as_constant FN-3
fn live(flag: bool, rest: ...i64) -> bool => k(pick(!{strict: flag} true, ...rest)) #! phase/connection.as_constant FN-3
fn grouped(flag: bool, rest: ...i64) -> bool => k(pick((!{strict: flag} true), ...rest)) #! phase/connection.as_constant FN-3
fn fixed(rest: ...i64) -> bool => k(pick(!{strict: false} true, ...rest))
fn bare(rest: ...i64) -> bool => k(pick(!true, ...rest))
"#,
    )]);
}

/// EXPR-34.8, EXPR-34.9: what a graph asks of the shape of a connection is an
/// ordinary value, and a call given it beside a pack that may be empty is
/// left to the instance.
#[test]
fn a_shape_asked_beside_a_pack_is_an_ordinary_value() {
    marked(&[(
        "m.hgl",
        r#"module m
abstract struct Shape { name: str }
struct Round: Shape { radius: i64 }
const fn k(const x: i64) -> i64 => x
const fn pick(open: bool, tail: ...i64) -> i64 => 3
fn cast(shape: Shape, rest: ...i64) -> i64 {
    let round = shape as Round
    return k(pick(round != null, ...rest))
}
fn tested(shape: Shape, rest: ...i64) -> i64 => k(pick(shape is Round, ...rest))
fn compared(x: i64, rest: ...i64) -> i64 => k(pick(x != 1, ...rest)) #! phase/connection.as_constant FN-3
"#,
    )]);
}

/// FN-7, FN-19: a direct call of an anonymous function that spreads a pack is
/// a connection as a named call is, whatever entries the pack has: in
/// composition the function is a `fn`. In value code it is a `const fn`.
#[test]
fn a_direct_call_given_a_pack_is_a_connection() {
    marked(&[(
        "m.hgl",
        r#"module m
const fn k(const x: i64) -> i64 => x
fn spread(rest: ...i64{1}) -> i64 => k((fn(x: i64) -> i64 => x)(...rest)) #! phase/connection.as_constant FN-3
fn beside(x: i64, rest: ...i64{0:1}) -> i64 => k((fn(a: i64, b: i64) -> i64 => a)(x, ...rest)) #! phase/connection.as_constant FN-3
fn open(rest: ...i64{0:1}) -> i64 => k((fn(x: i64) -> i64 => 1)(2, ...rest)) #! phase/connection.as_constant FN-3
const fn plain(rest: ...i64{0:1}) -> i64 => (fn(x: i64) -> i64 => x)(...rest)
"#,
    )]);
}

/// FN-19d, GEN-10: a slice that takes an entry of every pack the
/// declaration admits gives a connection, and one that may be empty is left
/// to the instance.
#[test]
fn a_slice_that_takes_an_entry_gives_a_connection() {
    marked(&[(
        "m.hgl",
        r#"module m
const fn k(const x: i64) -> i64 => x
const fn count(values: ...i64) -> i64 => 3
fn turned(rest: ...i64{2}) -> i64 => k(count(...rest[::-1])) #! phase/connection.as_constant FN-3
fn later(rest: ...i64{2:*}) -> i64 => k(count(...rest[1:])) #! phase/connection.as_constant FN-3
fn twice(rest: ...i64{3}) -> i64 {
    let some = rest[1:]
    return k(count(...some[1:])) #! phase/connection.as_constant FN-3
}
fn far(rest: ...i64{2:*}) -> i64 => k(count(...rest[-1000:])) #! phase/connection.as_constant FN-3
fn far_empty(rest: ...i64{2:*}) -> i64 => k(count(...rest[:-1000]))
fn may_be_empty(rest: ...i64{1:*}) -> i64 => k(count(...rest[1:]))
fn empty(rest: ...i64{2}) -> i64 => k(count(...rest[2:]))
"#,
    )]);
}

/// CTRL-14: a `var` declared with no value is what it is first assigned.
#[test]
fn a_var_first_assigned_a_pack_entry_is_a_connection() {
    marked(&[(
        "m.hgl",
        r#"module m
const fn k(const x: i64) -> i64 => x
fn assigned(rest: ...i64{2}) -> i64 {
    var first: i64
    first = rest[0]
    return k(first) #! phase/connection.as_constant FN-3
}
# EXPR-3, EXPR-18, FN-19. The read precedes the pack assignment.
fn compound(rest: ...i64{2}) -> i64 {
    var count: i64
    count += { #! name/binding.unassigned EXPR-3
        count = rest[0]
        2
    }
    return count
}
fn ordinary(rest: ...i64{2}) -> i64 {
    var first: i64
    first = 1
    return k(first)
}
"#,
    )]);
}

/// CTRL-14, FN-19: a `var` whose first value is a pack entry is a connection
/// from there, and takes no ordinary value later, nor one that holds an
/// ordinary value a pack entry. It is told once, in the
/// declaration and not again for a call (ERR-9).
#[test]
fn a_var_keeps_the_category_of_its_first_value_beside_a_pack() {
    marked(&[(
        "m.hgl",
        r#"module m
fn initialized(rest: ...i64{2}) -> i64 {
    var held = rest[0]
    held = 1 #! type/binding.category CTRL-14
    return held
}
fn assigned(rest: ...i64{2}) -> i64 {
    var held: i64
    held = rest[0]
    held = 1 #! type/binding.category CTRL-14
    return held
}
fn kept(rest: ...i64{2}) -> i64 {
    var held = rest[0]
    held = rest[1]
    held = held + 1
    return held
}
fn replaced(rest: ...i64{2}) -> i64 {
    var plain = 1
    plain = rest[0] #! type/binding.category CTRL-14
    return plain
}
fn looped(rest: ...i64) -> i64 {
    var plain = 1
    for item in rest { plain = item } #! type/binding.category CTRL-14
    return plain
}
fn called(a: i64, b: i64) -> i64 => initialized(a, b) + assigned(a, b) + kept(a, b) + replaced(a, b) + looped(a, b)
"#,
    )]);
}

/// EXPR-34, CTRL-16: a test of a generic type selects its branch in the
/// instance, so what the `if` gives waits for one, beside a pack as alone.
#[test]
fn an_argument_read_beside_a_pack_is_left_to_the_instance() {
    marked(&[(
        "m.hgl",
        r#"module m
const fn k(const x: i64) -> i64 => x
const fn add(x: i64, tail: ...i64) -> i64 => x
fn chosen<T>(x: T, rest: ...i64) -> i64 => k(add(if T is i64 { x } else { 1 }, ...rest))
fn bare<T>(x: T) -> i64 => k(if T is i64 { x } else { 1 })
fn plain<T>(x: T, rest: ...i64) -> i64 => add(if T is i64 { x } else { 1 }, ...rest)
fn called(a: i64, b: str) -> i64 => plain(a, a) + plain(b, a)
"#,
    )]);
}

/// FN-1, FN-6: a `const` parameter beside a pack still takes an ordinary
/// value, and what a value function gives for a pack that may be empty is
/// left to the call that gives the entries.
#[test]
fn a_pack_beside_a_constant_argument_is_accepted() {
    marked(&[(
        "m.hgl",
        r#"module m
const fn count(values: ...i64) -> i64 => 3
fn sized(value: i64, const size: i64) -> i64 => value
fn fixed(const size: i64, rest: ...i64{2}) -> i64 => sized(rest[0], size)
fn literal(rest: ...i64{2}) -> i64 => sized(rest[1], 4)
fn open(rest: ...i64) -> i64 => sized(1, count(...rest))
fn used(a: i64, b: i64) -> i64 => fixed(2, a, b) + literal(a, b) + open()
"#,
    )]);
}

/// FN-7: "A direct call in composition gives the anonymous function kind
/// `fn`": where a connection reaches it, each of its parameters is one
/// (FN-3), an ordinary argument's too. In value code it stays `const fn`.
#[test]
fn a_direct_call_given_a_connection_makes_each_parameter_one() {
    let checked = check(&[(
        "m.hgl",
        r#"module m
fn scaled(x: i64, const k: i64) -> i64 => x * k
const fn plain(x: i64, k: i64) -> i64 => x * k
fn given(p: i64) -> i64 => (fn(x: i64) -> i64 => scaled(1, x))(p)
fn beside(p: i64) -> i64 => (fn(x, k) => scaled(x, k))(p, 3)
fn counted(p: i64) -> i64 => (fn(x, n) { var t = x
    for i in 0..<n { t = t + x }
    return t })(p, 3)
fn captured(p: i64, const k: i64) -> i64 => (fn(x) => scaled(x, k))(p)
const fn value(p: i64) -> i64 => (fn(x, k) => plain(x, k))(p, 3)
"#,
    )]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:60 phase/connection.as_constant FN-3",
            "m.hgl:5:52 phase/connection.as_constant FN-3",
            "m.hgl:7:18 phase/connection.as_constant EXPR-16",
        ],
        "{}",
        checked.report
    );
}

/// The graphs and the value function that the cases below call.
const DIRECT: &str = "module m
fn child(x: i64) -> i64 => x
fn configured(const n: i64) -> i64 => n
fn twice(f: fn(i64) -> i64, v: i64) -> i64 => f(v)
const fn apply(f: const fn(i64) -> i64, v: i64) -> i64 => f(v)
";

/// Checks `text` after [`DIRECT`], with its `#!` marks.
fn direct(text: &str) {
    marked(&[("m.hgl", &format!("{DIRECT}{text}"))]);
}

/// FN-7, FN-17a: "A direct call in composition gives the anonymous function
/// kind `fn`", given ordinary values alone too: each parameter is a
/// connection, and so is the result (FN-3).
#[test]
fn a_direct_call_in_a_graph_composes_ordinary_values() {
    direct(
        r#"fn graph_body() -> i64 => (fn(x: i64) -> i64 => child(x))(7)
fn graph_arg() -> i64 => configured((fn(x: i64) -> i64 => x)(7)) #! phase/connection.as_constant FN-3
fn inner_const() -> i64 => (fn(x: i64) -> i64 => configured(x))(7) #! phase/connection.as_constant FN-3
fn inner_const_temporal(p: i64) -> i64 => (fn(x: i64) -> i64 => configured(x))(p) #! phase/connection.as_constant FN-3
fn no_argument() -> i64 => configured((fn() -> i64 => 7)()) #! phase/connection.as_constant FN-3
fn through_a_local() -> i64 {
    let n = (fn(x: i64) => x + 1)(3)
    return configured(n) #! phase/connection.as_constant FN-3
}
fn captured(const n: i64) -> i64 => (fn(x: i64) -> i64 => x + configured(n))(7)
fn stored(const n: i64) {
    (fn(x: i64) {
        inject global_state
        put(global_state, "captured", n)
        put(global_state, "given", x) #! phase/connection.as_constant FN-9
    })(7)
}
"#,
    );
}

/// FN-7, FN-17a: a direct call in the body of an anonymous function takes
/// the kind of that function: `fn` in one given where `fn(...)` is
/// expected, and `const fn` in one given where `const fn(...)` is, though
/// both stand in a graph.
#[test]
fn a_nested_direct_call_takes_the_kind_of_the_function_it_stands_in() {
    direct(
        r#"fn nested_graph() -> i64 => twice(fn(y) => (fn(x: i64) -> i64 => child(x))(y), 7)
fn nested_value() -> i64 => apply(fn(y) => (fn(x: i64) -> i64 => child(x))(y), 7) #! function-kind/call.role FN-3
fn graph_result() -> i64 => twice(fn(y) => configured((fn(x: i64) -> i64 => x)(7)), 7) #! phase/connection.as_constant FN-3
fn in_a_direct_call() -> i64 => (fn(y: i64) => configured((fn() -> i64 => 1)()) + y)(7) #! phase/connection.as_constant FN-3
"#,
    );
}

/// FN-7: outside composition a direct call is a `const fn`: in a value
/// function, a node's hook and a test.
#[test]
fn a_direct_call_in_value_code_calls_no_graph() {
    direct(
        r#"const fn valued() -> i64 => (fn(x: i64) -> i64 => child(x))(7) #! function-kind/call.role FN-3
fn hooked(p: i64) -> i64 {
    when { return (fn(x: i64) -> i64 => child(x))(p) } #! function-kind/call.role FN-3
}
const fn added() -> i64 => (fn(x: i64) -> i64 => x + 1)(7)
test direct_calls { assert (fn(x) => x + 1)(7) == 8 }
"#,
    );
}

/// FN-7, UNIT-13, FN-20: an expression that must be a compile-time constant
/// is no composition, nor is a graph's condition, so a direct call in either
/// is a `const fn` and its result no connection. A generic value argument has
/// the value that the call gives (#5339). The reader of `switch` labels does
/// not follow such a call yet, which is the one report of the first label. As in
/// any `const fn`, a `return` gives a value.
#[test]
fn a_direct_call_in_a_constant_or_a_condition_is_no_composition() {
    direct(
        r#"fn sized<T, const n: i64>(x: T) -> i64 => n
fn argument() -> i64 => sized<i64, (fn(x: i64) => x + 1)(3)>(1)
fn guarded(x: i64, const n: i64) -> i64
    expect (fn(m: i64) -> bool => m > 0)(n) raises "numeric.out_of_range"
=> x
fn labelled(const n: i64) -> i64 {
    switch n {
        case (fn() => 1)(): return 1 #! type/switch.label_constant CTRL-12
        case child(2): return 2 #! phase/connection.as_constant FN-3
        default: return 3
    }
}
fn bare(x: i64) -> i64
    expect (fn() -> bool { return })() raises "numeric.out_of_range" #! type/type.mismatch FN-7
=> x
fn bare_inferred(x: i64, const n: i64) -> i64
    expect (fn(m: i64) {
        if m > 0 { return true }
        return #! type/type.mismatch FN-7
    })(n) raises "numeric.out_of_range"
=> x
"#,
    );
}

/// FN-2: "`state`, `cache`, `start`, `when`, `stop`, `yield`, or an
/// `inject` of any capability but `global_state` classifies that
/// complete body as runtime ... A graph may inject `global_state`
/// (FN-9)." FN-9: "A graph injects `global_state` and no other, and
/// uses it where the graph is built: each call on it is evaluated once
/// then ... and is given no connection (`connection.as_constant`)."
#[test]
fn a_graph_injects_the_store_and_sets_it_where_it_is_built() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "fn pass(value: i64) -> i64 {\n",
            "    when { return value }\n",
            "}\n",
            "fn scaled(value: i64, const factor: i64) -> i64 {\n",
            "    when { return value * factor }\n",
            "}\n",
            // A graph: it puts a value and reads one back, each where
            // it is built.
            "fn seeded(value: i64, const first: i64) -> i64 {\n",
            "    inject global_state\n",
            "    put(global_state, \"factor\", first)\n",
            "    let factor = get<i64>(global_state, \"factor\")\n",
            "    return scaled(value, factor)\n",
            "}\n",
            // A connection has no value where the graph is built.
            "fn connected(value: i64) -> i64 {\n",
            "    inject global_state\n",
            "    put(global_state, \"limit\", value)\n",
            "    return pass(value)\n",
            "}\n",
            // The store under another name is the store.
            "fn aliased(value: i64) -> i64 {\n",
            "    inject global_state\n",
            "    let store = global_state\n",
            "    put(store, \"limit\", value)\n",
            "    return pass(value)\n",
            "}\n",
            // Any other capability makes the body a node's.
            "fn clocked(value: i64) -> i64 {\n",
            "    inject clock\n",
            "    return pass(value)\n",
            "}\n",
            // So does the store beside one.
            "fn both(value: i64) -> i64 {\n",
            "    inject global_state, logger\n",
            "    return pass(value)\n",
            "}\n",
        ),
    )]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:16:32 phase/connection.as_constant FN-9",
            "m.hgl:22:25 phase/connection.as_constant FN-9",
            "m.hgl:27:5 phase/node.statement FN-2",
            "m.hgl:31:5 phase/node.statement FN-2",
        ],
        "{}",
        checked.report
    );
    let module = checked.program.module("m").unwrap();
    let phases: Vec<String> = module
        .declarations
        .iter()
        .zip(&module.phases)
        .map(|(declaration, phase)| format!("{}: {phase:?}", declaration.name))
        .collect();
    assert_eq!(
        phases,
        [
            "pass: Some(Node)",
            "scaled: Some(Node)",
            "seeded: Some(Graph)",
            "connected: Some(Graph)",
            "aliased: Some(Graph)",
            "clocked: Some(Node)",
            "both: Some(Node)",
        ]
    );
}

/// FN-9 and GEN-7: a graph's store still takes ordinary values after
/// each instance selects the operations that supply its arguments.
#[test]
fn graph_instances_recheck_store_arguments() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "operator helper<T>(input: T) -> i64\n",
            "impl const fn helper<T>(input: T) -> i64 => 5\n",
            "impl fn helper(input: i64) -> i64 { when { return input } }\n",
            "fn stash<T>(const input: T) -> i64 {\n",
            "    inject global_state\n",
            "    put(global_state, \"direct\", helper(input))\n",
            "    return 7\n",
            "}\n",
            "fn write_aliased<T>(const input: T) -> i64 {\n",
            "    inject global_state\n",
            "    let store = global_state\n",
            "    let given = helper(input)\n",
            "    put(store, \"alias\", given)\n",
            "    return 7\n",
            "}\n",
            "fn already_rejected<T>(const input: T, given: i64) -> i64 {\n",
            "    inject global_state\n",
            "    put(global_state, \"known\", given)\n",
            "    return helper(input)\n",
            "}\n",
            "fn temporal() -> i64 => stash(1)\n",
            "fn aliased_temporal() -> i64 => write_aliased(1)\n",
            "fn ordinary() -> i64 => stash(\"s\")\n",
            "fn aliased_ordinary() -> i64 => write_aliased(\"s\")\n",
            "fn check_once() -> i64 => already_rejected(\"s\", 1)\n",
        ),
    )]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:19:32 phase/connection.as_constant FN-9",
            "m.hgl:22:25 phase/connection.as_constant FN-9",
            "m.hgl:23:33 phase/connection.as_constant FN-9",
        ],
        "{}",
        checked.report
    );
}

/// FN-2: "An ordinary temporal body with no node-only construct
/// describes composition: the function is a graph. `state`, `cache`,
/// `start`, `when`, `stop`, `yield`, or an `inject` of any capability
/// but `global_state` classifies that complete body as runtime: the
/// function is a node ... Classification
/// precedes phase checking, even if the trigger occurs in an invalid
/// nested position." FN-3: "Iteration and conditionals follow the
/// containing phase. They do not alone classify a body as runtime."
/// GEN-4: "An `impl fn` is a temporal candidate", and is one or the
/// other as a function is.
#[test]
fn a_temporal_body_is_a_graph_or_a_node() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            // A value function is neither.
            "const fn scale(value: f64) -> f64 => value * 2.0\n",
            "fn doubled(value: f64) -> f64 => scale(value)\n",
            "fn chosen(flag: bool, left: i64, right: i64) -> i64 {\n",
            "    if flag { left } else { right }\n",
            "}\n",
            "fn forward(value: i64) -> i64 {\n",
            "    when { return value }\n",
            "}\n",
            "fn total(value: f64) -> f64 {\n",
            "    state sum: f64 = 0.0\n",
            "    when {\n",
            "        sum += value\n",
            "        return sum\n",
            "    }\n",
            "}\n",
            "fn injected(value: i64) -> i64 {\n",
            "    inject out\n",
            "}\n",
            "fn started(value: i64) {\n",
            "    start { }\n",
            "}\n",
            // A `when` in a block is rejected (TIME-3), and classifies
            // the body all the same.
            "fn nested(flag: bool, value: i64) -> i64 {\n",
            "    if flag {\n",
            "        when { return value }\n",
            "    }\n",
            "}\n",
            "operator pass<V>(value: V) -> V\n",
            "impl fn pass(value: i64) -> i64 {\n",
            "    when { return value }\n",
            "}\n",
            "impl fn pass(value: f64) -> f64 => value\n",
        ),
    )]);
    // TIME-3: the nested `when` is rejected, and so is the `if` it
    // stands in, a statement of a node's body that is no hook (FN-2).
    // It classifies its body all the same.
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:24:5 phase/node.statement FN-2",
            "m.hgl:25:9 phase/node.nested TIME-3",
        ]
    );
    let module = checked.program.module("m").expect("module m exists");
    let phases: Vec<String> = module
        .declarations
        .iter()
        .zip(&module.phases)
        .map(|(declaration, phase)| {
            format!(
                "{}: {}",
                declaration.name,
                phase.map_or("-", |phase| phase.as_str())
            )
        })
        .collect();
    assert_eq!(
        phases,
        [
            "scale: -",
            "doubled: graph",
            "chosen: graph",
            "forward: node",
            "total: node",
            "injected: node",
            "started: node",
            "nested: node",
            "pass: -",
            "pass: node",
            "pass: graph",
        ]
    );
}

/// FN-2: "A node's body is its `state`, `cache`, and `inject`
/// declarations and then its `start`, `when`, and `stop` hooks, and
/// nothing else: a local that every hook reads is a `cache`, and work
/// done once belongs in `start`." TIME-5: "State/cache/inject
/// declarations precede executable hooks. At most one start and one stop
/// are admitted." TIME-3: "A `when` nested in another block is
/// rejected." TIME-7: `inject out` "is rejected for outputless
/// functions."
#[test]
fn a_nodes_body_is_its_declarations_and_then_its_hooks() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "fn counted(value: i64) -> i64 {\n",
            "    state seen: i64 = 0\n",
            "    cache step: i64 = 1\n",
            "    inject out, scheduler\n",
            "    start { }\n",
            "    when modified() {\n",
            "        seen += step\n",
            "        return seen\n",
            "    }\n",
            "    when scheduled() { return seen }\n",
            "    stop { }\n",
            "}\n",
            "fn disordered(value: i64) -> i64 {\n",
            "    when { return value }\n",
            // A declaration after a hook.
            "    state late: i64 = 0\n",
            "    start { }\n",
            // A second `start`.
            "    start { }\n",
            "    stop { }\n",
            "    stop { }\n",
            "}\n",
            "fn mixed(value: i64) -> i64 {\n",
            // Neither a declaration nor a hook.
            "    let doubled = 2\n",
            "    when { return value }\n",
            "    announce(value)\n",
            "}\n",
            "fn nested(flag: bool, value: i64) -> i64 {\n",
            "    when {\n",
            "        state inner: i64 = 0\n",
            "        return value\n",
            "    }\n",
            "    start {\n",
            "        when { }\n",
            "    }\n",
            "}\n",
            // No result for `out` to be.
            "fn sink(value: i64) {\n",
            "    inject out, logger\n",
            "    when { }\n",
            "}\n",
            // An anonymous function is a function of its own (FN-14):
            // what it holds is no declaration of the node's inside a
            // block. In a node it is value code (FN-3), which has no
            // capability (FN-9), no state and no hooks.
            "fn helped(value: i64) -> i64 {\n",
            "    start {\n",
            "        let helper = fn() { inject logger }\n",
            "        let keeper = fn() { state seen: i64 = 0 }\n",
            "    }\n",
            "    when { return value }\n",
            "}\n",
        ),
    )]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:16:5 phase/node.declaration_order TIME-5",
            "m.hgl:18:5 phase/node.duplicate_hook TIME-5",
            "m.hgl:20:5 phase/node.duplicate_hook TIME-5",
            "m.hgl:23:5 phase/node.statement FN-2",
            "m.hgl:25:5 name/name.unknown UNIT-10",
            "m.hgl:25:5 phase/node.statement FN-2",
            "m.hgl:29:9 phase/node.nested TIME-5",
            "m.hgl:33:9 phase/node.nested TIME-3",
            "m.hgl:37:12 injectable/inject.out_without_result TIME-7",
            // FN-17: a local holds no function.
            "m.hgl:42:22 type/function.value FN-17",
            "m.hgl:42:29 phase/node.in_value_function FN-9",
            "m.hgl:43:22 type/function.value FN-17",
            "m.hgl:43:29 phase/node.in_value_function FN-3",
        ]
    );
}

/// FN-1: "A `const fn` is a value function": it has no state and no
/// hooks. FN-9: "Capabilities belong to nodes: a node declares each
/// with `inject` and uses it in its hooks ... A value function has
/// none. A value it needs from one, the evaluation time say, is its
/// argument". NATIVE-3: "A native const implementation stays
/// value-level and admits neither `inject` nor temporal lifecycle
/// hooks." NATIVE-5: "A native value function injects nothing".
#[test]
fn a_value_function_has_no_state_no_capability_and_no_hooks() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const fn total(value: i64) -> i64 {\n",
            "    state seen: i64 = 0\n",
            "    when { return value }\n",
            "    return value\n",
            "}\n",
            "operator pass<V>(value: V) -> V\n",
            "impl const fn pass(value: i64) -> i64 {\n",
            "    inject logger\n",
            "    start { }\n",
            "    return value\n",
            "}\n",
            // What it needs of a capability is its argument.
            "const fn stamped(at: datetime, value: f64) -> tuple<datetime, f64> => (at, value)\n",
            "fn stamp(value: f64) -> tuple<datetime, f64> {\n",
            "    inject clock\n",
            "    when { return stamped(clock.evaluation_time, value) }\n",
            "}\n",
            // A native value function's contract.
            "native const fn now() -> datetime\n",
            "native const fn now() -> datetime { inject clock }\n",
        ),
    )]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:5 phase/node.in_value_function FN-1",
            "m.hgl:4:5 phase/node.in_value_function FN-1",
            "m.hgl:9:5 phase/node.in_value_function FN-9",
            "m.hgl:10:5 phase/node.in_value_function FN-1",
            // NATIVE-3 gives a native const implementation's `inject`
            // its own code.
            "m.hgl:19:37 phase/native.const_inject NATIVE-3",
        ]
    );
}

/// FN-9: "A value function injects none", and FN-17 gives an anonymous
/// function its kind from the function type it is given to: where a
/// `const fn` is expected its body is value code. A value callback
/// written in a graph therefore injects no capability, as an anonymous
/// function written in a node injects none. The same callback without
/// the injection is admitted, and the program runs.
#[test]
fn a_value_callback_in_a_graph_injects_no_capability() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const fn run_now(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)\n",
            "fn call(x: i64) -> i64 => run_now(fn(v) { inject logger\nreturn v }, x)\n",
            "test selected { assert eval call([3]) == [3] }\n",
        ),
    )]);
    assert_eq!(
        checked.summary(),
        ["m.hgl:3:43 phase/node.in_value_function FN-9"],
        "{}",
        checked.report
    );
    // The control: the callback without the injection is an executable
    // value callback, and the program checks with nothing reported.
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const fn run_now(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)\n",
            "fn call(x: i64) -> i64 => run_now(fn(v) { return v }, x)\n",
            "test selected { assert eval call([3]) == [3] }\n",
        ),
    )]);
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

/// FN-9, FN-17: where a callback is written is its declaration's
/// phase, not the phase of the body that reads it. Reading a value
/// callback's body is not composition, so a value callback nested in
/// another value callback still stands in the graph, and its `inject`
/// rejects too.
#[test]
fn a_nested_value_callback_in_a_graph_injects_no_capability() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const fn run_now(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)\n",
            "fn call(x: i64) -> i64 => run_now(fn(v) { run_now(fn(u) { inject logger\nreturn u }, v) }, x)\n",
            "test selected { assert eval call([3]) == [3] }\n",
        ),
    )]);
    assert_eq!(
        checked.summary(),
        ["m.hgl:3:59 phase/node.in_value_function FN-9"],
        "{}",
        checked.report
    );
    // The control: the nested callback without the injection checks
    // clean.
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const fn run_now(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)\n",
            "fn call(x: i64) -> i64 => run_now(fn(v) { run_now(fn(u) { return u }, v) }, x)\n",
            "test selected { assert eval call([3]) == [3] }\n",
        ),
    )]);
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

/// FN-9, FN-17: the call an eval takes is read as composition is
/// (TST-5), so a value callback written inline in an eval target
/// stands in composition: it injects nothing, as one written in a
/// graph injects none. A test is no declaration, so the test's phase
/// says nothing of where the callback stands.
#[test]
fn a_value_callback_in_an_eval_target_injects_no_capability() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const fn run_now(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)\n",
            "test selected { assert eval run_now(fn(v) { inject logger\nreturn v }, [3]) == [3] }\n",
        ),
    )]);
    assert_eq!(
        checked.summary(),
        ["m.hgl:3:45 phase/node.in_value_function FN-9"],
        "{}",
        checked.report
    );
    // The control: the same callback without the injection checks
    // clean.
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const fn run_now(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)\n",
            "test selected { assert eval run_now(fn(v) { return v }, [3]) == [3] }\n",
        ),
    )]);
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

/// SOURCE-1, FN-1 and FN-2. An anonymous body cannot yield even where
/// its enclosing function is a source. A named value function cannot
/// yield either. A source's own yields are valid.
#[test]
fn yield_requires_a_source_body() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "fn source() -> i64 {\n",
            "    (fn() { yield 1s: 2 })()\n",
            "    yield 1s: 7\n",
            "}\n",
            "const fn value() -> i64 {\n",
            "    (fn() { yield 1s: 2 })()\n",
            "    return 0\n",
            "}\n",
            "fn hooked(input: i64) -> i64 {\n",
            "    when {\n",
            "        (fn() { yield 1s: 2 })()\n",
            "        return input\n",
            "    }\n",
            "}\n",
            "fn outputless() {\n",
            "    (fn() { yield 1s: 2 })()\n",
            "}\n",
            "const fn direct() -> i64 {\n",
            "    yield 1s: 2\n",
            "    return 0\n",
            "}\n",
            "fn valid_source() -> i64 {\n",
            "    yield 1s: 23\n",
            "}\n",
        ),
    )]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:13 phase/yield.outside_source SOURCE-1",
            "m.hgl:7:13 phase/yield.outside_source SOURCE-1",
            "m.hgl:12:17 phase/yield.outside_source SOURCE-1",
            "m.hgl:17:13 phase/yield.outside_source SOURCE-1",
            "m.hgl:20:5 phase/yield.outside_source FN-1",
        ]
    );
}

/// SOURCE-1: "A source declares a result, which is what it exists to
/// publish: one with no result arrow rejects."
#[test]
fn a_source_requires_a_result() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "fn ticking() {\n",
            "    yield 1s: 7\n",
            "    yield 1s: 9\n",
            "}\n",
            "fn repeating() { while { yield 1s: 7 } }\n",
            "fn source() -> i64 { yield 1s: 7 }\n",
            "fn sink(value: i64) { when { } }\n",
            "fn graph(value: i64) { sink(value) }\n",
        ),
    )]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:4 phase/source.result SOURCE-1",
            "m.hgl:6:4 phase/source.result SOURCE-1",
        ],
        "{}",
        checked.report
    );
}

/// SOURCE-1 checks the missing arrow. The parser reports a missing type
/// after a written arrow (ERR-9).
#[test]
fn a_source_with_a_malformed_result_has_only_its_parse_error() {
    let checked = check_broken(&[("m.hgl", "module m\nfn ticking() -> { yield 1s: 7 }\n")]);
    assert_eq!(checked.front_end_errors, 1, "{}", checked.report);
    assert!(checked.summary().is_empty(), "{}", checked.report);
}

/// SOURCE-1: "A temporal `fn` whose body has a `yield` is a source: a
/// node that produces its output and has no temporal parameters. It
/// injects `clock`, `logger`, and `global_state`, and not `out`,
/// `scheduler`, or `alarm` ... A source with no declaration and no hook
/// has a body of statements, `yield` among them. One with an `inject`,
/// a `cache`, a `state`, a `start`, or a `stop` has its declarations,
/// then `start`, then one block that holds every `yield`, then `stop`,
/// and nothing else; the block is `{ ... }`, a `while`, or a `for` ...
/// a source declares no `var`. A source has no `when`."
#[test]
fn a_source_has_its_own_shape() {
    // The chapter's `examples.source`, each of its four forms.
    let accepted = check(&[(
        "m.hgl",
        concat!("module m\n", include_str!("examples.source.inc")),
    )]);
    assert_eq!(accepted.summary(), [""; 0]);

    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            // With no declaration and no hook: a temporal parameter, a
            // `var` and a `when`.
            "fn plain(value: i64, const every: duration = 1s) -> i64 {\n",
            "    var seen = 0\n",
            "    yield every: 1\n",
            "    when { }\n",
            "}\n",
            "fn shaped(const every: duration = 1s) -> i64 {\n",
            "    inject logger, out, scheduler\n",
            // Outside the block, in a hook, and a statement of no
            // place.
            "    yield every: 0\n",
            "    start { yield every: 1 }\n",
            "    let loose = 1\n",
            "    {\n",
            "        var inner = 1\n",
            "        yield every: 2\n",
            "    }\n",
            // A second block, a late declaration, a second `start` and
            // a second `stop`.
            "    while true {\n",
            "        yield every: 3\n",
            "    }\n",
            "    cache late: i64 = 0\n",
            "    stop { }\n",
            "    start { }\n",
            "    stop { }\n",
            "}\n",
            // `stop` before the block and `start` after it; a
            // declaration inside the block.
            "fn disordered(const every: duration = 1s) -> i64 {\n",
            "    stop { }\n",
            "    for value in [1, 2] {\n",
            "        cache nested: i64 = 0\n",
            "        yield every: value\n",
            "    }\n",
            "    start { }\n",
            "}\n",
        ),
    )]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:10 phase/source.input SOURCE-1",
            "m.hgl:3:5 phase/source.statement SOURCE-1",
            "m.hgl:5:5 phase/source.when SOURCE-1",
            "m.hgl:8:5 phase/source.statement SOURCE-1",
            "m.hgl:9:5 phase/source.statement SOURCE-1",
            "m.hgl:10:13 phase/source.statement SOURCE-1",
            "m.hgl:11:5 phase/source.statement SOURCE-1",
            "m.hgl:13:9 phase/source.statement SOURCE-1",
            "m.hgl:16:5 phase/source.statement SOURCE-1",
            "m.hgl:19:5 phase/node.declaration_order TIME-5",
            "m.hgl:21:5 phase/node.duplicate_hook TIME-5",
            "m.hgl:22:5 phase/node.duplicate_hook TIME-5",
            "m.hgl:26:5 phase/source.statement SOURCE-1",
            "m.hgl:27:9 phase/node.nested TIME-5",
            "m.hgl:30:5 phase/source.statement SOURCE-1",
        ]
    );
    // Each is a node all the same (FN-2).
    let module = checked.program.module("m").expect("module m exists");
    assert!(
        module
            .phases
            .iter()
            .all(|phase| phase.map(|phase| phase.as_str()) == Some("node"))
    );
}

/// TST-3: "A test is a composition-phase block with assertions. It
/// cannot itself declare state/cache, inject, lifecycle hooks, when,
/// yield, or return." TST-10: "`assert raises(\"code\")` requires one
/// literal catalogued execution code."
#[test]
fn a_test_is_a_composition_block_with_assertions() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "fn forward(value: i64) -> i64 {\n",
            "    when { return value }\n",
            "}\n",
            // Assertions, bindings, and a block that is expected to fail.
            "test accepted {\n",
            "    let outcome = eval forward(value: [7, _, 9])\n",
            "    assert outcome == [7, _, 9]\n",
            "    assert raises(\"value.missing_key\") {\n",
            "        let inner = eval forward(value: [1])\n",
            "    }\n",
            "}\n",
            "test shaped {\n",
            "    state seen: i64 = 0\n",
            "    cache step: i64 = 1\n",
            "    inject logger\n",
            "    start { }\n",
            "    when { }\n",
            "    stop { }\n",
            "    yield 1s: 1\n",
            "    return\n",
            // In a block of the test, and in the block of a `raises`.
            "    if true { return }\n",
            "    assert raises(\"value.missing_key\") {\n",
            "        state inner: i64 = 0\n",
            "    }\n",
            "}\n",
            // The code: a source code, a name the catalogue has not, a
            // value that is no literal, and none.
            "test coded {\n",
            "    let code = \"value.missing_key\"\n",
            "    assert raises(\"type.mismatch\") { }\n",
            "    assert raises(\"value.banana\") { }\n",
            "    assert raises(code) { }\n",
            "    assert raises(1) { }\n",
            // TST-10: a block in the code position is no string literal.
            "    assert raises({ \"value.missing_key\" }) { assert true }\n",
            "    assert raises(\"value\\u{2e}missing_key\") { }\n",
            "}\n",
            // Each of these is an execution code of the catalogue, a
            // result out of range and an index outside a list (EXPR-3,
            // EXPR-7) among them, and is accepted.
            "test catalogued {\n",
            "    assert raises(\"numeric.division_by_zero\") { }\n",
            "    assert raises(\"numeric.out_of_range\") { }\n",
            "    assert raises(\"value.index_out_of_range\") { }\n",
            "}\n",
        ),
    )]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:13:5 phase/test.statement_phase TST-3",
            "m.hgl:14:5 phase/test.statement_phase TST-3",
            "m.hgl:15:5 phase/test.statement_phase TST-3",
            "m.hgl:16:5 phase/test.statement_phase TST-3",
            "m.hgl:17:5 phase/test.statement_phase TST-3",
            "m.hgl:18:5 phase/test.statement_phase TST-3",
            "m.hgl:19:5 phase/test.statement_phase TST-3",
            "m.hgl:20:5 phase/test.statement_phase TST-3",
            "m.hgl:21:15 phase/test.statement_phase TST-3",
            "m.hgl:23:9 phase/test.statement_phase TST-3",
            "m.hgl:28:19 type/test.raises_code TST-10",
            "m.hgl:29:19 type/test.raises_code TST-10",
            "m.hgl:30:19 type/test.raises_code TST-10",
            "m.hgl:31:19 type/test.raises_code TST-10",
            "m.hgl:32:19 type/test.raises_code TST-10",
        ]
    );
}

/// TST-3: what a test's local constant initializer or local struct field
/// default holds is the test's own, and a `return` there rejects. TST-1:
/// a named helper has a body of its own, and FN-14: so has an anonymous
/// function, so a `return` in either is accepted.
#[test]
fn a_tests_local_declarations_hold_the_tests_statements() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "test scoped {\n",
            "    const N: i64 = if true { return } else { 2 }\n",
            "    struct P {\n",
            "        x: i64 = if true { return } else { 3 }\n",
            "    }\n",
            "    assert true\n",
            "}\n",
            // Helper controls: a named helper and an anonymous function.
            "test helped {\n",
            "    fn helper() -> i64 {\n",
            "        return 1\n",
            "    }\n",
            "    const L: i64 = (fn() -> i64 { return 4 })()\n",
            "    struct Q {\n",
            "        y: i64 = (fn() -> i64 { return 5 })()\n",
            "    }\n",
            "    assert true\n",
            "}\n",
        ),
    )]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:30 phase/test.statement_phase TST-3",
            "m.hgl:5:28 phase/test.statement_phase TST-3",
        ]
    );
}

/// TST-1: a helper written after a test's statements is misplaced, and
/// the parser recovers it inside the test's block. It is still a named
/// function with a body of its own: what it holds is not the test's
/// (TST-3, RUN-6), and the test's own statements after it are.
#[test]
fn a_misplaced_helper_holds_no_statements_of_its_test() {
    let checked = check_broken(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "integration_test scoped {\n",
            "    assert true\n",
            "    fn helper() -> i64 {\n",
            "        inject run_config\n",
            "        return 1\n",
            "    }\n",
            "    return\n",
            "}\n",
        ),
    )]);
    // The parser's TST-1 report, then the test's own `return`, and
    // nothing from the helper's `inject` (5:16) or `return` (6:9).
    assert_eq!(checked.front_end_errors, 1, "{}", checked.report);
    let reported: Vec<(&str, &str)> = checked
        .report
        .match_indices("error[")
        .map(|(start, _)| {
            let rest = &checked.report[start..];
            let code = &rest[6..rest.find(']').unwrap()];
            let at = rest.split("m.hgl:").nth(1).unwrap();
            (code, &at[..at.find('\n').unwrap()])
        })
        .collect();
    assert_eq!(
        reported,
        [
            ("parse/syntax.expected_token", "4:5"),
            ("phase/test.statement_phase", "8:5"),
        ],
        "{}",
        checked.report
    );
    assert!(checked.report.contains("rule TST-1"), "{}", checked.report);
    assert_eq!(
        checked.summary(),
        ["m.hgl:8:5 phase/test.statement_phase TST-3"]
    );
}

/// RUN-6: an `inject run_config` in a test's local constant initializer
/// has no place in the enclosing test either: in an integration test it
/// stands inside a declaration, not among the leading statements, and
/// in a test that is no integration test it has none. Each is reported
/// after the function's own `inject.position` at the same name, in
/// written order.
#[test]
fn a_tests_local_constant_injects_no_run_config() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "integration_test configured {\n",
            "    const M: i64 = if true { inject run_config\n",
            "        1 } else { 2 }\n",
            "    inject run_config\n",
            "    assert M == 1\n",
            "}\n",
            "test plain {\n",
            "    const K: i64 = if true { inject run_config\n",
            "        1 } else { 2 }\n",
            "    inject run_config\n",
            "    assert K == 1\n",
            "}\n",
        ),
    )]);
    let placed: Vec<(String, String)> = checked
        .findings
        .iter()
        .filter(|finding| finding.code == "injectable/inject.position")
        .map(|finding| (finding.at.clone(), finding.message.clone()))
        .collect();
    let function = "a function does not inject `run_config`: it is an application's and an \
                    integration test's";
    assert_eq!(
        placed,
        [
            ("m.hgl:3:37", function),
            (
                "m.hgl:3:37",
                "an integration test injects `run_config` before its other statements"
            ),
            ("m.hgl:9:37", function),
            (
                "m.hgl:9:37",
                "a test that is no integration test does not inject `run_config`: its evals \
                 give their configuration in braces"
            ),
            (
                "m.hgl:11:12",
                "a test that is no integration test does not inject `run_config`: its evals \
                 give their configuration in braces"
            ),
        ]
        .map(|(at, message)| (at.to_string(), message.to_string()))
    );
}

/// TST-10: the parser reports an absent raises argument once. Analyser
/// validation applies to a supplied argument.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_missing_raises_argument_is_reported_once() {
    for (tail, expected) in [
        (" {\n    boom(3)\n}\n}", "expected `(`, found `{`"),
        (" }", "expected `(`, found `}`"),
        ("", "expected `(`, found end of file"),
        (" == 1 }", "expected `(`, found `==`"),
        ("() {} }", "expected an expression, found `)`"),
    ] {
        let source = format!("module m\nconst fn boom(n: i64) {{}}\ntest t {{ assert raises{tail}");
        let checked = check_broken(&[("m.hgl", &source)]);
        assert_eq!(checked.front_end_errors, 1, "{}", checked.report);
        assert!(checked.findings.is_empty(), "{}", checked.report);
        assert!(
            checked
                .report
                .contains(&format!("error[parse/syntax.expected_token]: {expected}")),
            "{}",
            checked.report
        );
    }
}

/// FN-4/17: a callback binding settles the role before the selected
/// definition checks its input. Only the caller with ordinary inputs fails.
#[test]
fn bound_callback_results_check_the_selected_pair_signature() {
    let checked = check(&[(
        "pair.hgl",
        r#"module pair
const fn phase(x: str) -> i64 => 2
fn phase(x: i64) -> i64 => 3
const fn inc(n: i64) -> i64 => n + 1
fn receive(f: const fn(i64) -> i64, tick: i64) -> i64 => tick + phase(f(1))
fn live(tick: i64) -> i64 => receive(fn(n) => n + tick, tick)
fn scalar(tick: i64) -> i64 => receive(inc, tick)
"#,
    )]);
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "type/type.mismatch");
    assert!(
        checked.findings[0].at.starts_with("pair.hgl:7:"),
        "{}",
        checked.report
    );
}

/// FN-4/17: an uncertain capture cannot excuse a declaration whose result
/// is incompatible with either role, or an error independent of the pair.
#[test]
fn open_callback_pairs_preserve_impossible_and_independent_errors() {
    let checked = check(&[(
        "errors.hgl",
        r#"module errors
const fn pick(x: i64) -> i64 => 7
fn pick(x: i64) -> str => "x"
const fn rate(x: i64) -> i64 => 1
fn rate(x: str) -> i64 => 2
fn impossible(f: const fn(i64) -> i64, t: i64) -> bool {
    let result_of_pair = pick(f(1))
    return result_of_pair
}
fn independent(f: const fn(i64) -> i64, t: i64) -> i64 {
    let amount = rate(f(1))
    let unrelated: bool = 17
    return t + amount
}
fn bad_operand(f: const fn(i64) -> i64, t: i64) -> i64 => t + pick(f("wrong"))
"#,
    )]);
    assert_eq!(checked.findings.len(), 3, "{}", checked.report);
    for line in [8, 12, 15] {
        assert!(
            checked
                .findings
                .iter()
                .any(|r| r.at.starts_with(&format!("errors.hgl:{line}:"))
                    && r.code == "type/type.mismatch"),
            "{}",
            checked.report
        );
    }
}

/// FN-4: a live capture checks the temporal signature at its making call.
#[test]
fn callback_result_mismatch_is_reported_at_the_actual_binding() {
    let checked = check(&[(
        "result.hgl",
        r#"module binding
const fn choose(x: i64) -> i64 => x
fn choose(x: i64) -> str => "x"
const fn inc(x: i64) -> i64 => x + 1
fn receive(f: const fn(i64) -> i64, t: i64) -> i64 => t + choose(f(1))
fn scalar_binding(t: i64) -> i64 => receive(inc, t)
fn live_binding(t: i64) -> i64 => receive(fn(n) => n + t, t)
"#,
    )]);
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert!(
        checked.findings[0].at.starts_with("result.hgl:7:"),
        "{}",
        checked.report
    );
    assert_eq!(checked.findings[0].code, "operator/operator.no_candidate");
}

/// FN-4/17: independent callback slots do not consume a mutable local's
/// reading allowance or replace its invariant source error.
#[test]
fn an_unrelated_mutable_local_keeps_its_type_error() {
    let callbacks = (0..32)
        .map(|i| format!("f{i}: const fn(i64) -> i64"))
        .collect::<Vec<_>>()
        .join(", ");
    let source = format!(
        r#"module independent
const fn pick(x: i64) -> i64 => x
fn pick(x: str) -> i64 => 99
fn subject({callbacks}, tick: i64) -> bool {{
    let ordinary = pick(f0(1))
    var fixed = 17
    return fixed
}}
"#
    );
    let checked = check(&[("independent.hgl", &source)]);
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "type/type.mismatch");
    assert!(
        checked.findings[0].at.starts_with("independent.hgl:7:"),
        "{}",
        checked.report
    );
}

/// FN-4/17: forwarding keeps the outer formal open, including when two
/// receiver slots share it. Bound slots and unrelated errors stay fixed.
#[test]
fn partial_callback_bindings_preserve_source_and_instance_errors() {
    let checked = check(&[(
        "relay.hgl",
        r#"module relay
const fn pair(n: i64) -> i64 => n
fn pair(n: i64) -> str => "live"
const fn need_number(n: i64) -> i64 => n
const fn need_text(s: str) -> i64 => 17
const fn inc(n: i64) -> i64 => n + 1
fn both(f: const fn(i64) -> i64, g: const fn(i64) -> i64, t: i64) -> i64 {
    let a = pair(f(1))
    let b = pair(g(1))
    return t + need_number(a) + need_text(b)
}
fn partly(f: const fn(i64) -> i64, t: i64) -> i64 => both(f, fn(n) => t + n, t)
fn again(t: i64, f: const fn(i64) -> i64) -> i64 => partly(f, t)
fn good(t: i64) -> i64 => again(t, inc)
fn bad(t: i64) -> i64 => again(t, fn(n) => t + n)
fn same(f: const fn(i64) -> i64, t: i64) -> i64 => both(f, fn(n) => f(n), t)
fn fixed(f: const fn(i64) -> i64, t: i64) -> i64 => both(f, inc, t)
fn wrong_local(f: const fn(i64) -> i64, t: i64) -> i64 {
    let wrong: bool = 17
    return again(t, f)
}
"#,
    )]);
    assert_eq!(checked.findings.len(), 4, "{}", checked.report);
    for line in [15, 16, 17, 19] {
        assert!(
            checked
                .findings
                .iter()
                .any(|r| r.at.starts_with(&format!("relay.hgl:{line}:"))
                    && r.code == "type/type.mismatch"),
            "{}",
            checked.report
        );
    }
}

/// FN-4: an invariant callback rejection is told once, at the inner
/// call that fixes the binding, and not again at a forwarding caller.
/// A rejection only a caller's binding makes is still told at the call.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn invariant_callback_rejections_stay_at_the_binding_site() {
    // The scalar counterpart: `pick`'s value definition takes `str`,
    // and a const callback gives `f(1)` as `i64`, whatever binds it.
    let checked = check(&[(
        "scalar.hgl",
        r#"module scalar
const fn pick(x: str) -> i64 => 2
fn pick(x: i64) -> i64 => 999
const fn inc(n: i64) -> i64 => n + 1
fn inner(f: const fn(i64) -> i64, tick: i64) -> i64 => tick + pick(f(1))
fn relay(f: const fn(i64) -> i64, tick: i64) -> i64 => inner(fn(n) => n, tick)
fn top(tick: i64) -> i64 => relay(inc, tick)
"#,
    )]);
    assert_eq!(
        checked.summary(),
        ["scalar.hgl:6:56 type/type.mismatch EXPR-5"],
        "{}",
        checked.report
    );
    assert!(
        checked.report.contains("the instance's body rejects here"),
        "{}",
        checked.report
    );

    // The live counterpart: the value definition takes `i64` and the
    // temporal one `str`; the forwarded capture of `tick` is live, so
    // `pick(f(1))` takes `str` again, whatever binds `f`.
    let checked = check(&[(
        "live.hgl",
        r#"module live
const fn pick(x: i64) -> i64 => 2
fn pick(x: str) -> i64 => 999
const fn inc(n: i64) -> i64 => n + 1
fn inner(f: const fn(i64) -> i64, tick: i64) -> i64 => tick + pick(f(1))
fn relay(f: const fn(i64) -> i64, tick: i64) -> i64 => inner(fn(n) => f(n) + tick, tick)
fn top(tick: i64) -> i64 => relay(inc, tick)
"#,
    )]);
    assert_eq!(
        checked.summary(),
        ["live.hgl:6:56 type/type.mismatch EXPR-5"],
        "{}",
        checked.report
    );

    // A forwarding caller that makes the error on its own keeps it at
    // its call: the relay forwards the open callback, and only the
    // const binding at `top` selects the rejecting definition.
    let checked = check(&[(
        "caller.hgl",
        r#"module caller
const fn pick(x: str) -> i64 => 2
fn pick(x: i64) -> i64 => 999
const fn inc(n: i64) -> i64 => n + 1
fn inner(f: const fn(i64) -> i64, tick: i64) -> i64 => tick + pick(f(1))
fn relay(f: const fn(i64) -> i64, tick: i64) -> i64 => inner(f, tick)
fn top(tick: i64) -> i64 => relay(inc, tick)
"#,
    )]);
    assert_eq!(
        checked.summary(),
        ["caller.hgl:7:29 type/type.mismatch EXPR-5"],
        "{}",
        checked.report
    );

    // The report stays at the inner call when the caller is declared
    // before the forwarding graph is checked.
    let checked = check(&[(
        "reversed.hgl",
        r#"module reversed
const fn pick(x: str) -> i64 => 2
fn pick(x: i64) -> i64 => 999
const fn inc(n: i64) -> i64 => n + 1
fn top(tick: i64) -> i64 => relay(inc, tick)
fn relay(f: const fn(i64) -> i64, tick: i64) -> i64 => inner(fn(n) => n, tick)
fn inner(f: const fn(i64) -> i64, tick: i64) -> i64 => tick + pick(f(1))
"#,
    )]);
    assert_eq!(
        checked.summary(),
        ["reversed.hgl:6:56 type/type.mismatch EXPR-5"],
        "{}",
        checked.report
    );
}

/// FN-4, GEN-3: the role is open, but a consumer at its written site
/// makes the same generic instance for either result.
#[test]
fn open_pairs_keep_their_common_result_for_independent_calls() {
    // Match the analyser stack used by `hgl`: 24 nested generic calls
    // are beyond the default Rust test thread's stack.
    std::thread::Builder::new()
        .stack_size(hgl_analyser::stack_size(hgl_parser::Limits::default()))
        .spawn(|| {
            let mut expression = "f(1)".to_string();
            for _ in 0..24 {
                expression = format!("same({expression})");
            }
            let source = format!(
                r#"module stable
struct Number<T> requires T == i64 {{ value: i64 }}
const fn check_type<T>(x: T) -> i64 requires T == i64 => Number<T>(value: 17).value
const fn fixed(x: str) -> str => x
fn fixed(x: str) -> str => x
const fn same<T>(x: T) -> T => x
fn same<U>(x: U) -> U => x
fn fixed_result(f: const fn(i64) -> str, t: i64) -> i64 => t + check_type(fixed(f(1)))
fn inferred_result(f: const fn(i64) -> str, t: i64) -> i64 => t + check_type({expression})
"#
            );
            let checked = check(&[("stable.hgl", &source)]);
            assert_eq!(checked.findings.len(), 2, "{}", checked.report);
            for (finding, line) in checked.findings.iter().zip([8, 9]) {
                assert_eq!(
                    finding.code, "constraint/requires.unmet",
                    "{}",
                    checked.report
                );
                assert!(
                    finding.at.starts_with(&format!("stable.hgl:{line}:")),
                    "{}",
                    checked.report
                );
            }
        })
        .expect("a thread starts")
        .join()
        .expect("the analyser fits its stack");
}

/// FN-9, FN-17: a value callback injects nothing. Each statement
/// receives one report even if it binds several capabilities.
#[test]
fn one_injection_with_two_names_gets_one_callback_error() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const fn run_now(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)\n",
            "fn call(x: i64) -> i64 => run_now(fn(v) { inject logger, clock\nreturn v }, x)\n",
            "test selected { assert eval call([3]) == [3] }\n",
        ),
    )]);
    assert_eq!(
        checked.summary(),
        ["m.hgl:3:43 phase/node.in_value_function FN-9"],
        "{}",
        checked.report
    );
    assert_eq!(checked.findings[0].primary, "inject");
}

/// EXPR-5, FN-4, FN-17: the open capture search spends the allowance
/// of the statement reporting a failed trial, including a later return
/// that reads the callbacks through their initializers.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn capture_search_exhaustion_points_to_the_failing_scope() {
    let join = |item: fn(usize) -> String| (0..14).map(item).collect::<Vec<_>>().join(", ");
    let parameters = join(|i| format!("f{i}: const fn(i64) -> i64"));
    let values = join(|i| format!("pick(f{i}(1))"));
    let names = join(|i| format!("a{i}"));
    let locals = (0..14)
        .map(|i| format!("    let a{i} = pick(f{i}(1))\n"))
        .collect::<String>();
    let arrow = format!("=> ({values})");
    let returned = format!("return ({names})");
    for (body, scope) in [
        (arrow.clone(), arrow),
        (format!("{{\n{locals}    {returned}\n}}"), returned),
    ] {
        let source = format!(
            "module m\n\
             const fn pick(x: i64) -> i64 => x\n\
             fn pick(x: i64) -> str => \"x\"\n\
             fn subject({parameters}, tick: i64) -> bool {body}\n"
        );
        let checked = check(&[("m.hgl", &source)]);
        let [limit] = checked.findings.as_slice() else {
            panic!("{}", checked.report);
        };
        assert_eq!(limit.code, "type/reading.limit");
        assert_eq!(limit.primary, scope);
    }
}

/// FN-7, FN-17: recovery can leave an identifier between a lambda's
/// parameters. It must not introduce another local or change the arity.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn recovered_words_do_not_add_lambda_parameters() {
    for (body, expected) in [
        (
            "(fn(x i64) -> i64 { let y = x + v\n return y })(v)",
            &[][..],
        ),
        ("apply(fn(x => ((fn(y) => y + x)(v)))", &[][..]),
        // The `y` that recovery skips is no second parameter.
        ("apply(fn(x) => ((fn(y => y + x)(v)))", &[][..]),
        ("(fn(x = y) -> i64 { let y = x\n return y })(v)", &[][..]),
        // UNIT-12: a parameter that was read still keeps its name.
        (
            "(fn(y = x) -> i64 { let y = 1\n return y })(v)",
            &[("name/name.duplicate", "y")][..],
        ),
    ] {
        let source = format!(
            "module m\n\
             const fn apply(cb: const fn(i64) -> i64) -> i64 => cb(0)\n\
             const fn f(v: i64) -> i64 => {body}\n"
        );
        let checked = check_broken(&[("m.hgl", &source)]);
        assert!(checked.front_end_errors > 0, "{body}");
        let findings: Vec<_> = checked
            .findings
            .iter()
            .map(|finding| (finding.code.as_str(), finding.primary.as_str()))
            .collect();
        assert_eq!(findings, expected, "{body}: {}", checked.report);
    }
}

/// FN-2, FN-7, FN-9, FN-17a: an anonymous function is no node, whichever
/// kind its place gives it. The body of a `fn` is composed where the graph
/// is built, and that of a `const fn` is value code: each node-only
/// construct rejects at its keyword, given as an argument or called where
/// it is written.
#[test]
fn an_anonymous_function_in_composition_is_no_node() {
    let source = concat!(
        "module m\n",
        "fn composed(f: fn(i64) -> i64, x: i64) -> i64 => f(x)\n",
        "const fn valued(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)\n",
    );
    let body = concat!(
        "fn(a) {\n",
        "inject clock, scheduler\n",
        "state s: i64 = \"text\"\n",
        "cache c: i64 = 0\n",
        "start { c = 1 }\n",
        "when a > \"x\" { s = \"y\" }\n",
        "stop { c = 2 }\n",
        "return missing }",
    );
    let mut text = source.to_string();
    let mut expected = Vec::new();
    for (case, (declaration, code)) in [
        ("fn cCASE(x: i64) -> i64 => composed(BODY, x)", COMPOSED),
        ("fn cCASE(x: i64) -> i64 => (BODY)(x)", COMPOSED),
        // FN-7: "A direct call in composition gives the anonymous function
        // kind `fn`", with ordinary arguments too.
        ("fn cCASE(x: i64) -> i64 => x + (BODY)(1)", COMPOSED),
        // The call an eval takes is composition (TST-5), and a test's own
        // statements are value code (TST-3).
        (
            "test tCASE { assert eval composed(BODY, [3]) == [3] }",
            COMPOSED,
        ),
        ("test tCASE { let y = (BODY)(1) }", VALUED),
        ("fn cCASE(x: i64) -> i64 => valued(BODY, x)", VALUED),
        // A callback in a callback has the kind of its own place.
        (
            "fn cCASE(x: i64) -> i64 => composed(fn(b) => valued(BODY, b), x)",
            VALUED,
        ),
        (
            "fn cCASE(x: i64) -> i64 => composed(fn(b) => composed(BODY, b), x)",
            COMPOSED,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let declaration = declaration.replace("CASE", &case.to_string());
        text.push_str(&declaration.replace("BODY", body));
        text.push('\n');
        for keyword in ["inject", "state", "cache", "start", "when", "stop"] {
            expected.push((code, keyword));
        }
        expected.push(("name/name.unknown", "missing"));
    }
    let checked = check(&[("m.hgl", &text)]);
    let found: Vec<_> = checked
        .findings
        .iter()
        .map(|finding| (finding.code.as_str(), finding.primary.as_str()))
        .collect();
    assert_eq!(found, expected, "{}", checked.report);
}

/// The code of a node's construct in an anonymous function of kind `fn`.
const COMPOSED: &str = "phase/node.in_composition";
/// The code of one in an anonymous function of kind `const fn`.
const VALUED: &str = "phase/node.in_value_function";

/// FN-9, FN-17a: a composed callback "injects `global_state` and no other
/// capability, as a graph does", and the store's rules hold in it
/// (TIME-12). A `yield` keeps its own code (SOURCE-1), and an instance
/// repeats no report (GEN-2).
#[test]
fn a_composed_callback_injects_the_global_state_alone() {
    let mut text = "fn composed<T>(f: fn(T) -> T, x: T) -> T => f(x)\n".to_string();
    let mut expected = Vec::new();
    for (case, (body, code)) in [
        ("inject global_state\nput(global_state, \"k\", 1)", None),
        ("inject global_state, clock", Some(COMPOSED)),
        ("inject run_config", Some(COMPOSED)),
        (
            "inject global_state\nput(global_state, \"run.output\", 1)",
            Some("injectable/store.reserved_key"),
        ),
        ("yield 1s: 1", Some("phase/yield.outside_source")),
    ]
    .into_iter()
    .enumerate()
    {
        text.push_str(&format!(
            "fn c{case}(x: i64) -> i64 => composed(fn(a) {{ {body}\nreturn a }}, x)\n"
        ));
        expected.extend(code);
    }
    let checked = common::module(&text);
    let found: Vec<_> = checked
        .findings
        .iter()
        .map(|finding| finding.code.as_str())
        .collect();
    assert_eq!(found, expected, "{}", checked.report);
}

/// EXPR-34.9, FN-19, CTRL-14: a null test of a cast of a pack's entry asks
/// the struct alone, by itself, through a `let` and in a loop over the pack. A
/// cast of a value the entry holds is still a connection.
#[test]
fn a_null_test_of_a_cast_of_a_pack_entry_is_an_ordinary_value() {
    marked(&[(
        "m.hgl",
        r#"module m
const fn kb(const x: bool) -> i64 => 1
abstract struct Shape { name: str }
struct Round: Shape { radius: i64 }
fn held(rest: ...Shape{2}) -> i64 {
    let r = rest[0] as Round
    return kb(r != null)
}
fn inline(rest: ...Shape{2}) -> i64 => kb((rest[0] as Round) != null)
fn turned(rest: ...Shape{2}) -> i64 => kb(null == (rest[0] as Round))
fn looped(rest: ...Shape{2}) -> i64 {
    var s = 0
    for x in rest {
        let r = x as Round
        s = s + kb(r != null)
    }
    return s
}
fn given(a: Shape, b: Shape) -> i64 => held(a, b) + inline(a, b) + turned(a, b) + looped(a, b)
fn compared(rest: ...i64{2}) -> i64 => kb(rest[0] != 1) #! phase/connection.as_constant FN-3
"#,
    )]);
}
