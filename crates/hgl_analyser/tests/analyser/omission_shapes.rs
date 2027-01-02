//! Where the `?` of an input only marks that it may be left out, by the whole
//! shape of its type: a window or an atomic inside a collection, or in a field
//! of a struct inside one. What an eval's null then is, and what the input's
//! delta is (TYPE-12, TYPE-14, TYPE-16a, TST-5, UNIT-8, #2064).

use crate::common;

use common::marked;

/// Structs whose fields decide what they are (TYPE-12). A delta is ordinary
/// whatever it is of, and so is a struct that writes an `atomic` itself.
const SHARED: &str = r#"module m
struct Quote { w: rolling_window<i64, 2> }
struct Box<T> { member: T }
struct Receipt { w: delta<dict<i64, rolling_window<i64, 2>>> }
struct Live<T> { levels: dict<i64, rolling_window<T, 2>> }
struct Saved<T> { levels: delta<dict<i64, rolling_window<T, 2>>> }
abstract struct Base<T> { levels: dict<i64, rolling_window<T, 2>> }
struct Child<T> : Base<T> { more: i64 }
struct Link<T> { value: T
    next: atomic<Link<T>>? }
struct LiveLink<T> { value: rolling_window<T, 2>
    next: LiveLink<T>? }
"#;

/// What a written null may be for an input.
#[derive(Clone, Copy)]
enum Null {
    /// A published null, `[null]`: the type is an ordinary `V?`.
    Published,
    /// The input left out, a bare `null`.
    LeftOut,
    /// Either: an `atomic<W?>?` publishes a null and may be left out.
    Either,
}

impl Null {
    /// The marks of an eval given `[null]`, and of one given `null`.
    fn marks(self) -> [&'static str; 2] {
        const REJECTED: &str = " #! type/type.mismatch TYPE-14";
        match self {
            Null::Published => ["", REJECTED],
            Null::LeftOut => [REJECTED, ""],
            Null::Either => ["", ""],
        }
    }
}

/// Checks an input of each type in `cases`, after the module `shared`, given a
/// published null and given a bare one.
#[track_caller]
fn inputs_take(shared: &str, cases: &[(&str, Null)]) {
    let mut source = shared.to_string();
    for (index, (ty, null)) in cases.iter().enumerate() {
        let [cell, bare] = null.marks();
        source.push_str(&format!(
            "fn seen{index}(xs: {ty}) -> bool {{ when valid([]) {{ return valid(xs) }} }}\n\
             test cell{index} {{\n    assert eval seen{index}(xs: [null]) == [true]{cell}\n}}\n\
             test bare{index} {{\n    assert eval seen{index}(xs: null) == [_]{bare}\n}}\n"
        ));
    }
    marked(&[("m.hgl", &source)]);
}

/// TYPE-12, TYPE-14, TST-5: only an ordinary `V?` publishes a null, and only
/// a `?` that marks omission takes a bare one.
#[test]
fn the_shape_of_an_input_says_what_its_null_is() {
    use Null::{Either, LeftOut, Published};

    inputs_take(
        SHARED,
        &[
            ("list<rolling_window<i64, 2>>?", LeftOut),
            ("dict<i64, rolling_window<i64, 2>>?", LeftOut),
            ("tuple<i64, rolling_window<i64, 2>>?", LeftOut),
            ("list<atomic<list<i64>>>?", LeftOut),
            ("list<i64>?", Published),
            ("list<delta<dict<i64, rolling_window<i64, 2>>>>?", Published),
            ("atomic<list<i64>?>?", Either),
            ("Quote?", LeftOut),
            ("list<Box<Quote>>?", LeftOut),
            ("list<Box<i64>>?", Published),
            ("list<Box<Receipt>>?", Published),
            ("Box<rolling_window<i64, 2>>?", LeftOut),
            ("Box<atomic<list<i64>>>?", LeftOut),
            ("list<Live<i64>>?", LeftOut),
            ("list<Saved<i64>>?", Published),
            ("list<Child<i64>>?", LeftOut),
            ("list<Link<i64>>?", Published),
            ("list<LiveLink<i64>>?", LeftOut),
            ("tuple<Box<i64>, Box<Quote>>?", LeftOut),
            ("tuple<Box<Quote>, Box<i64>>?", LeftOut),
            ("tuple<Box<i64>, Box<str>>?", Published),
        ],
    );
}

/// UNIT-8, TYPE-12, TYPE-14, GEN-17: a key says which type a struct shows, at
/// any depth. Where it selects the `atomic` that a struct writes itself, the
/// argument beside it is not shown, and a null is a value of the input.
#[test]
fn a_key_in_a_struct_says_what_a_null_is() {
    use Null::{LeftOut, Published};

    inputs_take(
        r#"module m
struct Pick<const k: i64, ...Us> { value: Us[k] }
struct First<const k: i64, ...Us> { inner: Pick<k, atomic<list<i64>>, ...Us> }
struct Own<T> { held: First<0, T> }
struct Given<T> { held: First<1, T> }
struct Keyed<const k: i64, T> { held: First<k, T> }
struct Nested<T> { held: Own<T> }
"#,
        &[
            ("First<0, atomic<list<i64>>>?", Published),
            ("First<1, atomic<list<i64>>>?", LeftOut),
            ("Own<atomic<list<i64>>>?", Published),
            ("Given<atomic<list<i64>>>?", LeftOut),
            ("Keyed<0, atomic<list<i64>>>?", Published),
            ("Keyed<1, atomic<list<i64>>>?", LeftOut),
            ("Nested<atomic<list<i64>>>?", Published),
            ("list<Own<atomic<list<i64>>>>?", Published),
            ("list<Given<atomic<list<i64>>>>?", LeftOut),
        ],
    );
}

/// GEN-10d, GEN-17, TYPE-12, TYPE-14: each pack of a struct is followed, in
/// the struct itself and under one wrapper and two, so a wrapper changes
/// nothing about what a null is. Every pack after the first takes one argument
/// of a written application.
#[test]
fn each_pack_of_a_struct_says_what_a_null_is() {
    use Null::{LeftOut, Published};

    let shared = r#"module m
struct S<const k: i64, ...As, ...Ps> { left: tuple<...As>
    right: Ps[k] }
struct Right<...As, ...Ps> { left: delta<tuple<...As>>
    right: tuple<...Ps> }
struct Left<...As, ...Ps> { left: tuple<...As>
    right: delta<tuple<...Ps>> }
struct Third<const k: i64, ...As, ...Bs, ...Cs> { first: As[k]
    last: tuple<...Cs> }
struct Passed<const k: i64, ...As, ...Ps> { inner: S<k, ...As, ...Ps> }
struct Own<...As, ...Ps> { inner: S<0, ...As, atomic<list<i64>>>
    right: delta<tuple<...Ps>> }
struct Box<T> { member: T }
"#;
    let cases = [
        ("S<0, i64, atomic<list<i64>>>", LeftOut),
        ("S<0, atomic<list<i64>>, i64>", LeftOut),
        ("S<0, i64, list<i64>>", Published),
        ("Right<i64, atomic<list<i64>>>", LeftOut),
        ("Right<atomic<list<i64>>, i64>", Published),
        ("Left<i64, atomic<list<i64>>>", Published),
        ("Left<atomic<list<i64>>, i64>", LeftOut),
        ("Third<0, i64, str, i64, atomic<list<i64>>>", LeftOut),
        ("Third<0, i64, str, atomic<list<i64>>, i64>", Published),
        ("Third<0, i64, atomic<list<i64>>, i64, i64>", Published),
        ("Third<1, i64, atomic<list<i64>>, i64, i64>", LeftOut),
        ("Passed<0, i64, atomic<list<i64>>>", LeftOut),
        ("Passed<0, i64, list<i64>>", Published),
        ("Own<i64, atomic<list<i64>>>", Published),
        ("Own<atomic<list<i64>>, i64>", LeftOut),
    ];
    for wrap in [
        |ty: &str| format!("{ty}?"),
        |ty: &str| format!("Box<{ty}>?"),
        |ty: &str| format!("Box<Box<{ty}>>?"),
    ] {
        let wrapped = cases.map(|(ty, null)| (wrap(ty), null));
        let wrapped: Vec<_> = (wrapped.iter())
            .map(|(ty, null)| (ty.as_str(), *null))
            .collect();
        inputs_take(shared, &wrapped);
    }
}

/// GEN-7d, GEN-10d, GEN-17, TYPE-14: what the `?` of a generic input is, is
/// asked of each choice that the `requires` leaves, through the fields of a
/// struct too. A null is no value of the local that holds the input where one
/// choice makes the `?` a mark of omission. A connection that no choice of the
/// key selects marks nothing, and a constant that selects nothing hides none.
#[test]
fn each_choice_of_a_requirement_says_what_a_null_is() {
    let mut source = r#"module m
struct Quote { bid: f64 }
struct Trade { size: i64 }
struct Pick<const k: i64, ...Us> { value: Us[k] }
struct First<const k: i64, ...Us> { inner: Pick<k, atomic<list<i64>>, ...Us> }
struct Given<T> { held: First<1, T> }
struct Own<T> { held: First<0, T> }
struct Two<const k: i64, ...As, ...Ps> { left: tuple<...As>
    right: Ps[k] }
struct Third<const k: i64, ...As, ...Bs, ...Cs> { first: As[k]
    last: tuple<...Cs> }
struct Tag<const n: i64> { value: i64 }
struct Box<T> { member: T }
"#
    .to_string();
    let rejected = " #! type/type.mismatch TYPE-14";
    for (index, (generics, ty, requires, mark)) in [
        ("T", "Given<atomic<T>>?", "T in {Quote, Trade}", rejected),
        (
            "T",
            "Box<Given<atomic<T>>>?",
            "T in {Quote, Trade}",
            rejected,
        ),
        ("T", "Own<atomic<T>>?", "T in {Quote, Trade}", ""),
        ("T", "Given<atomic<T>>?", "T in {i64, str}", ""),
        ("T", "Given<atomic<T>>?", "T in {Quote, i64}", rejected),
        (
            "T",
            "Box<Two<0, i64, atomic<T>>>?",
            "T in {Quote, Trade}",
            rejected,
        ),
        ("T", "Box<Two<0, i64, atomic<T>>>?", "T in {i64, str}", ""),
        (
            "const k: i64",
            "First<k, atomic<Quote>>?",
            "k in {0, 1}",
            rejected,
        ),
        (
            "const k: i64, N",
            "First<k, atomic<Quote>>?",
            "k in {0, 1} && (k == 0 || (type(N) == i64 && type(N) == bool))",
            "",
        ),
        (
            "const k: i64, N, K",
            "First<k, atomic<Quote>>?",
            "k in {0, 1} && (k == 0 || (type(N) == type(K) && type(N) == i64 && type(K) == bool))",
            "",
        ),
        (
            "const k: i64, N",
            "First<k, atomic<Quote>>?",
            "k in {0, 1} && (k == 0 || !(type(N) != i64 || type(N) != bool))",
            "",
        ),
        (
            "const k: i64, N",
            "First<k, atomic<Quote>>?",
            "k in {0, 1} && (k == 0 || (type(N) == i64 && type(N) != i64))",
            "",
        ),
        (
            "const k: i64, N",
            "First<k, atomic<Quote>>?",
            "k in {0, 1} && (k == 0 || (type(N) in {i64, bool} && type(N) != i64 && type(N) != bool))",
            "",
        ),
        (
            "const k: i64, N",
            "First<k, atomic<Quote>>?",
            "k in {0, 1} && (k == 0 || (type(N) in {i64, bool} && type(N) != i64))",
            rejected,
        ),
        (
            "const k: i64, N",
            "First<k, atomic<Quote>>?",
            "k in {0, 1} && (k == 0 || (type(N) in {i64, bool} && type(N) == bool))",
            rejected,
        ),
        (
            "const k: i64, N",
            "First<k, atomic<Quote>>?",
            "k in {0, 1} && (k == 1 || (type(N) == i64 && type(N) == bool))",
            rejected,
        ),
        ("const k: i64", "First<k, atomic<i64>>?", "k in {0, 1}", ""),
        (
            "const k: i64",
            "Third<k, i64, str, atomic<list<i64>>, i64, i64>?",
            "k in {0, 1}",
            "",
        ),
        (
            "const k: i64",
            "Third<k, i64, str, atomic<list<i64>>, i64, i64>?",
            "k in {1, 2}",
            rejected,
        ),
        (
            "const n: i64, T",
            "Box<Two<0, Tag<n>, atomic<T>>>?",
            "T in {Quote, Trade}",
            rejected,
        ),
        (
            "const n: i64, T",
            "Box<Two<0, Tag<n>, atomic<T>>>?",
            "T in {i64, str}",
            "",
        ),
        (
            "const n: i64, T",
            "Box<Third<0, Tag<n>, atomic<T>, i64, i64>>?",
            "T in {Quote, Trade}",
            "",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        source.push_str(&format!(
            "fn clear{index}<{generics}>(x: {ty}) -> bool requires {requires} {{\n    \
             when all_valid(x) {{\n        var held = x\n        \
             held = null{mark}\n        return true\n    }}\n}}\n"
        ));
    }
    marked(&[("m.hgl", &source)]);
}

/// TYPE-9, TYPE-14, GEN-2b: a generic input's null is read once the call's
/// generic arguments are known, written or inferred, in either order.
#[test]
fn a_generic_input_takes_the_null_of_its_instance() {
    use Null::{Either, LeftOut, Published};

    let mut source = SHARED.to_string();
    for (index, (shape, argument, null)) in [
        ("list<T>?", "i64", Published),
        ("list<T>?", "rolling_window<i64, 2>", LeftOut),
        ("T?", "i64", Published),
        ("T?", "rolling_window<i64, 2>", LeftOut),
        ("atomic<T>?", "i64", Published),
        ("atomic<T>?", "list<i64>", LeftOut),
        ("atomic<T>?", "list<i64>?", Either),
        ("list<T>?", "Live<i64>", LeftOut),
        ("list<T>?", "Saved<i64>", Published),
    ]
    .into_iter()
    .enumerate()
    {
        let [cell, bare] = null.marks();
        source.push_str(&format!(
            "fn seen{index}<T>(p: i64, a: {shape}) -> bool {{ when valid([]) {{ return valid(a) }} }}\n\
             test cell{index} {{\n    assert eval seen{index}<{argument}>([_, 1], [null, _]) == [true, true]{cell}\n}}\n\
             test bare{index} {{\n    assert eval seen{index}<{argument}>([_, 1], null) == [_, false]{bare}\n}}\n"
        ));
    }
    source.push_str(
        "fn inferred<T>(p: i64, const sample: T, a: atomic<T>?) -> bool { when valid([]) { return valid(a) } }\n",
    );
    for (index, (sample, null)) in [("1", Published), ("[7, 8]", LeftOut)]
        .into_iter()
        .enumerate()
    {
        let [cell, bare] = null.marks();
        for (order, (given, mark)) in [("[null, _]", cell), ("null", bare)]
            .into_iter()
            .enumerate()
        {
            source.push_str(&format!(
                "test placed{index}{order} {{\n    assert eval inferred([_, 1], {sample}, {given}) == [true]{mark}\n}}\n\
                 test named{index}{order} {{\n    assert eval inferred(a: {given}, sample: {sample}, p: [_, 1]) == [true]{mark}\n}}\n"
            ));
        }
    }
    marked(&[("m.hgl", &source)]);
}

/// TYPE-16a, TYPE-16e: a `?` that marks omission is no part of the delta, so
/// a list's keeps its size. An ordinary
/// list's `?` stays, and its delta has the one property `value`.
#[test]
fn a_mark_of_omission_is_no_part_of_the_delta() {
    let source = format!(
        "{SHARED}{}",
        r#"struct Held { count: i64
    xs: list<Live<i64>>? }
fn windows(xs: list<rolling_window<i64, 2>>?) -> i64? {
    when modified(xs) {
        let change: delta<list<rolling_window<i64, 2>>> = delta_value(xs)
        return change.size_modified
    }
}
fn atomics(xs: list<atomic<list<i64>>>?) -> i64? {
    when modified(xs) { return delta_value(xs).size_modified }
}
fn structs(xs: list<Box<Quote>>?) -> i64? {
    when modified(xs) {
        let change: delta<list<Box<Quote>>> = delta_value(xs)
        return change.size_modified
    }
}
fn field(held: Held) -> i64? {
    when modified(held.xs) { return delta_value(held.xs).size_modified }
}
fn ordinary(xs: list<Box<i64>>?) -> i64? {
    when modified(xs) {
        return delta_value(xs).size_modified #! name/member.unknown TYPE-16
    }
}
fn saved(xs: list<Saved<i64>>?) -> i64? {
    when modified(xs) {
        return delta_value(xs).size_modified #! name/member.unknown TYPE-16
    }
}
"#
    );
    marked(&[("m.hgl", &source)]);
}

/// TYPE-14, TYPE-16a, TYPE-16c: the `?` of an optional field that is no
/// ordinary value is no part of the field's change, so a struct's delta gives
/// the delta of the list itself. An ordinary field's keeps its `value`. The
/// `?` is rejected where such a delta is written (#4106).
#[test]
fn an_optional_field_changes_as_what_it_holds() {
    let source = format!(
        "{SHARED}{}",
        r#"struct Held { count: i64
    xs: list<Live<i64>>?
    boxed: Box<atomic<list<i64>>>?
    plain: list<i64>? }
const fn listed(d: delta<Held>) -> delta<list<Live<i64>>>? => d.xs
const fn boxed(d: delta<Held>) -> delta<Box<atomic<list<i64>>>>? => d.boxed
const fn plain(d: delta<Held>) -> delta<list<i64>?>? => d.plain
const fn resized(d: delta<Held>) -> i64? {
    let xs = d.xs
    if xs == null { return null }
    return xs.size_modified
}
const fn made() -> delta<Held> => delta<Held>(xs: delta<list<Live<i64>>>(size_modified: 1))
const fn written(d: delta<list<Live<i64>>?>) -> bool => true #! type/type.not_ordinary TYPE-14
"#
    );
    marked(&[("m.hgl", &source)]);
}

/// TYPE-9, TYPE-16a: an `atomic<T>?` is an `i64?` where T is an `i64`, whose
/// delta may hold a null, so it is no `atomic<T>` to publish. A struct stays
/// atomic, and its `?` marks omission.
#[test]
fn the_delta_of_an_optional_atomic_waits_for_its_payload() {
    marked(&[(
        "m.hgl",
        r#"module m
abstract struct Shape { id: i64 }
fn open<T>(a: atomic<T>?) -> atomic<T> {
    when {
        return delta_value(a) #! type/type.mismatch EXPR-5
    }
}
fn bounded<T>(a: atomic<T>?) -> atomic<T> requires T is Shape {
    when { return delta_value(a) }
}
"#,
    )]);
}

/// GEN-7, TYPE-16a: where the instance makes the `?` a mark of omission, the
/// delta has the properties of what is under it, and no `value`.
#[test]
fn an_instance_judges_a_property_of_an_optional_delta() {
    let source = format!(
        "{SHARED}{}",
        r#"fn listed<T>(xs: list<T>?) -> bool {
    when modified(xs) { return delta_value(xs).value != null }
}
fn whole<T>(xs: atomic<T>?) -> bool {
    when modified(xs) { return delta_value(xs).value != null }
}
const fn built<T>(x: list<T>) -> i64 {
    let change = delta<list<T>?>()
    return 1
}
fn ordinary(a: list<i64>, b: list<Box<i64>>, c: i64) -> bool => listed(a) && listed(b) && whole<i64>(c)
fn published(a: atomic<list<i64>?>) -> bool => whole<list<i64>?>(a)
fn windows(a: list<rolling_window<i64, 2>>) -> bool => listed(a) #! name/member.unknown TYPE-16
fn structs(a: list<Live<i64>>) -> bool => listed(a) #! name/member.unknown TYPE-16
fn atomics(a: atomic<Saved<i64>>) -> bool => whole<Saved<i64>>(a) #! name/member.unknown EXPR-7
fn lists(a: atomic<list<i64>>) -> bool => whole<list<i64>>(a) #! name/member.unknown EXPR-7
fn sets(a: atomic<set<i64>>) -> bool => whole<set<i64>>(a) #! name/member.unknown EXPR-7
fn dicts(a: atomic<dict<i64, i64>>) -> bool => whole(a) #! name/member.unknown EXPR-7
fn tuples(a: atomic<tuple<i64, i64>>) -> bool => whole(a) #! name/member.unknown EXPR-7
"#
    );
    marked(&[("m.hgl", &source)]);
}

/// EXPR-2: an argument given twice is reported, whatever its null is.
#[test]
fn a_repeated_null_is_reported() {
    let source = format!(
        "{SHARED}{}",
        r#"fn seen(xs: list<Box<Quote>>?) -> bool { when valid([]) { return valid(xs) } }
test twice {
    assert eval seen(xs: null, xs: null) == [_] #! name/argument.duplicate EXPR-2
}
"#
    );
    marked(&[("m.hgl", &source)]);
}

/// TYPE-10, TYPE-14: a list of a fixed size is given where one of any size is
/// taken, also where its `?` marks omission. The element type still has to be
/// the same, and a list of any size has no size to give.
#[test]
fn an_optional_fixed_list_is_given_as_an_unsized_one() {
    let mut source = SHARED.to_string();
    for (index, ty) in ["rolling_window<i64, 2>", "Quote", "Box<Quote>"]
        .into_iter()
        .enumerate()
    {
        source.push_str(&format!(
            r#"fn need{index}(xs: list<{ty}>) -> bool {{ when {{ return true }} }}
fn may{index}(xs: list<{ty}>?) -> bool {{ when {{ return true }} }}
fn open{index}<T>(xs: list<T>) -> bool {{ when {{ return true }} }}
fn sized{index}(xs: list<{ty}, 2>) -> bool {{ when {{ return true }} }}
fn a{index}(xs: list<{ty}, 2>?) -> bool => need{index}(xs)
fn b{index}(xs: list<{ty}, 2>?) -> bool => may{index}(xs)
fn c{index}(xs: list<{ty}, 2>?) -> bool => open{index}(xs)
fn d{index}(xs: list<{ty}, 2>) -> bool => may{index}(xs)
fn e{index}(xs: list<{ty}>?) -> bool => sized{index}(xs) #! type/type.mismatch EXPR-5
fn f{index}(xs: list<atomic<Saved<i64>>, 2>?) -> bool => need{index}(xs) #! type/type.mismatch EXPR-5
"#
        ));
    }
    marked(&[("m.hgl", &source)]);
}

/// GEN-7, TYPE-16a: `.value` of a written `delta<T?>` outside a hook is judged
/// again where T makes the `?` a mark of omission.
#[test]
fn an_instance_judges_the_value_of_a_written_delta() {
    let source = r#"module m
const fn body<T>(c: delta<T?>) -> bool => c.value != null
const fn plain(x: delta<list<i64>?>) -> bool => body(x)
const fn number(x: delta<i64?>) -> bool => body(x)
const fn arrival(x: i64) -> bool => body<rolling_window<i64, 2>>(x) #! name/member.unknown EXPR-7
const fn whole(x: list<i64>) -> bool => body<atomic<list<i64>>>(x) #! name/member.unknown EXPR-7
"#;
    marked(&[("m.hgl", source)]);
}

/// FMT-5, #1137: the text of a delta whose members are deltas of a list of
/// atomics or windows.
#[test]
fn the_text_of_a_nested_delta_of_connections_checks() {
    let source = r#"module m
const fn atomics(x: delta<list<list<atomic<list<i64>>>>>) -> str => convert<str>(x)
const fn windows(x: delta<dict<str, list<rolling_window<i64, 2>>>>) -> str => convert<str>(x)
"#;
    marked(&[("m.hgl", source)]);
}

/// TYPE-14, GEN-5, TYPE-10: len infers its element from the published list.
#[test]
fn len_of_an_optional_list_of_window_structs() {
    marked(&[(
        "m.hgl",
        r#"module m
struct Live { w: rolling_window<i64, 2> }
fn read(xs: list<Live, 2>?) -> i64 => len(xs)
fn plain(xs: list<Live, 2>) -> i64 => len(xs)
"#,
    )]);
}
