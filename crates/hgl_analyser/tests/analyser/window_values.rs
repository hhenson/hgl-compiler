//! What admits the read of a window's value, and where that read is a
//! `list<V>` (TYPE-11, TIME-4, TIME-5, TIME-1, END-9).

use crate::common;

use common::module;

/// TYPE-11: "A read of a window's value before it is `all_valid`
/// fails", a failure when it runs (`value.unset_read`). TIME-4: "A
/// payload read under manual admission must be dominated by a successful
/// guard", and TIME-5 holds `stop` to it: a read of a window's value that
/// nothing admits rejects (`payload.unguarded`), as any input's does. A
/// `valid` guard admits it, as of any input, and so does `all_valid`, in
/// the body and in the header; the default header requires the window
/// valid (TIME-3). TIME-1: a window that is a struct's field is a child,
/// read where `valid` of it or `all_valid` of the struct admits it.
#[test]
fn a_windows_value_is_read_where_it_is_admitted() {
    let checked = module(concat!(
        "const fn total(values: list<i64>) -> i64 => 0\n",
        "fn plain(held: rolling_window<i64, 3, 2>) -> i64 {\n",
        "    when { return total(held) }\n",
        "}\n",
        "fn manual(held: rolling_window<i64, 3, 2>, probe: bool) -> i64 {\n",
        "    when valid([]) { return total(held) }\n",
        "}\n",
        "fn by_valid(held: rolling_window<i64, 3, 2>, probe: bool) -> i64 {\n",
        "    when valid([]) {\n",
        "        if valid(held) { return total(held) }\n",
        "        return 0\n",
        "    }\n",
        "}\n",
        "fn by_all_valid(held: rolling_window<i64, 3, 2>, probe: bool) -> i64 {\n",
        "    when valid([]) {\n",
        "        if all_valid(held) { return total(held) }\n",
        "        return 0\n",
        "    }\n",
        "}\n",
        "fn in_header(held: rolling_window<f64, 3s, 0s>) -> list<f64> {\n",
        "    when all_valid(held) { return held }\n",
        "}\n",
        "fn stopped(held: rolling_window<i64, 3, 2>) -> i64 {\n",
        "    state last: i64 = 0\n",
        "    when { return 1 }\n",
        "    stop { last = total(held) }\n",
        "}\n",
        "fn stopped_guarded(held: rolling_window<i64, 3, 2>) -> i64 {\n",
        "    state last: i64 = 0\n",
        "    when { return 1 }\n",
        "    stop {\n",
        "        if valid(held) { last = total(held) }\n",
        "    }\n",
        "}\n",
        "struct Book {\n",
        "    prices: rolling_window<i64, 3, 2>\n",
        "    last: i64\n",
        "}\n",
        "fn field_unadmitted(book: Book) -> list<i64> {\n",
        "    when valid(book.last) { return book.prices }\n",
        "}\n",
        "fn field_by_valid(book: Book) -> list<i64> {\n",
        "    when valid(book.prices) { return book.prices }\n",
        "}\n",
        "fn field_by_all_valid(book: Book) -> list<i64> {\n",
        "    when all_valid(book) { return book.prices }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:7:35 phase/payload.unguarded TIME-4",
            "m.hgl:27:25 phase/payload.unguarded TIME-5",
            "m.hgl:41:36 phase/payload.unguarded TIME-1",
        ]
    );
}

/// TYPE-11: "That value, read in a hook ... is a `list<V>` of the values
/// held, oldest first": compared with a list, iterated, indexed, given to
/// a generic value function's `list<T>`, and of a generic window, whose
/// V is the instance's. It is no window: a window's value is not given
/// where a window is expected.
#[test]
fn a_windows_value_is_a_list_wherever_it_is_read() {
    let checked = module(concat!(
        "const fn count<T>(values: list<T>) -> i64 => 0\n",
        "fn compared(held: rolling_window<i64, 3, 2>) -> bool {\n",
        "    when all_valid(held) { return held == [1, 2] }\n",
        "}\n",
        "fn iterated(held: rolling_window<i64, 3, 2>) -> i64 {\n",
        "    when all_valid(held) {\n",
        "        var sum: i64 = 0\n",
        "        for value in held { sum += value }\n",
        "        return sum\n",
        "    }\n",
        "}\n",
        "fn indexed(held: rolling_window<i64, 3, 2>) -> i64 {\n",
        "    when all_valid(held) { return held[0] }\n",
        "}\n",
        "fn counted(held: rolling_window<str, 5s, 1s>) -> i64 {\n",
        "    when all_valid(held) { return count(held) }\n",
        "}\n",
        "fn generic<T, const N: i64>(held: rolling_window<T, N, 1>) -> list<T> {\n",
        "    when all_valid(held) { return held }\n",
        "}\n",
        "fn not_a_window(held: rolling_window<i64, 3, 2>) -> rolling_window<i64, 4, 2> {\n",
        "    inject out\n",
        "    when all_valid(held) { out = held }\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), ["m.hgl:24:34 type/type.mismatch EXPR-5"]);
}

/// TIME-7, TYPE-11: a window, or a child that is one, is passed on to a place of
/// its own type. Its admission is that of any other input. A copy holds a list, and
/// a `ref` input has no value to pass on (FN-16).
#[test]
fn a_window_is_passed_on_to_its_own_type() {
    let checked = module(concat!(
        "struct Recent { prices: rolling_window<i64, 3> }\n",
        "fn returned(w: rolling_window<i64, 3>) -> rolling_window<i64, 3> { when { return w } }\n",
        "fn assigned(w: rolling_window<i64, 3s>) -> rolling_window<i64, 3s> { inject out\n    when { out = w } }\n",
        "fn named(w: rolling_window<i64?, 3>) -> rolling_window<i64?, 3> { when { let same = w\n    return same } }\n",
        "fn child(r: Recent) -> rolling_window<i64, 3> { when valid(r.prices) { return r.prices } }\n",
        "fn entry(d: dict<str, rolling_window<i64, 3>>, k: str) -> rolling_window<i64, 3> { when { return d[k] } }\n",
        "fn held(d: list<rolling_window<i64, 3>>) -> rolling_window<i64, 3> { when valid(d[0]) { let w = d[0]\n    return w } }\n",
        "fn placed(w: rolling_window<i64, 3>) -> Recent { inject out\n    when { out.prices = w } }\n",
        "fn generic<T>(w: rolling_window<T, 3>) -> rolling_window<T, 3> { when { return w } }\n",
    ));
    assert_eq!(checked.summary(), [""; 0], "{}", checked.report);
    let checked = module(concat!(
        "fn copied(w: rolling_window<i64, 3>) -> rolling_window<i64, 3> { when { var v = w\n    return v } }\n",
        "fn itself(x: i64) -> rolling_window<i64, 3> { inject out\n    when valid(out) { return out } }\n",
        "fn unguarded(w: rolling_window<i64, 3>) -> rolling_window<i64, 3> { when valid([]) { return w } }\n",
        "fn referred(ref w: dict<str, rolling_window<i64, 3>>) -> rolling_window<i64, 3> { when { return w[\"a\"] } }\n",
    ));
    let codes: Vec<_> = checked.findings.iter().map(|found| &*found.code).collect();
    assert_eq!(
        codes,
        [
            "type/type.mismatch",
            "type/type.mismatch",
            "phase/payload.unguarded",
            "phase/ref.read",
        ],
        "{}",
        checked.report
    );
}

/// TIME-1, TYPE-9, TYPE-11: in a hook a loop's item is a value, an
/// atomic's payload or the list a window holds, and no endpoint.
#[test]
fn a_loop_in_a_hook_binds_what_an_atomic_or_a_window_holds() {
    let checked = module(concat!(
        "struct Order { q: i64 }\nstruct Sent { order: Order }\n",
        "const fn size(o: Order) -> i64 => o.q\n",
        "fn whole(os: dict<str, atomic<Order>>) -> Order { when { for k, o in os { return o } } }\n",
        "fn atom(os: list<atomic<Order>>) -> atomic<Order> { when { for o in os { return o } } }\n",
        "fn sent(os: dict<str, atomic<Order>>) -> Sent { when { for k, o in os { return Sent(order: o) } } }\n",
        "fn all(os: dict<str, atomic<Order>>) -> list<Order> { when { return [for k, o in os: o] } }\n",
        "fn equal(os: list<atomic<Order>>) -> bool { when { for o in os { return o == Order(q: 1) } } }\n",
        "fn nullable(os: dict<str, atomic<Order?>>) -> Order? { when { for k, o in os { return o } } }\n",
        "fn window(ws: dict<str, rolling_window<i64, 3>>) -> list<i64> { when { for k, w in ws { return w } } }\n",
        "fn control(os: dict<str, atomic<Order>>) -> i64 { when { for k, o in os { return size(o) + size(os[k]) + o.q } } }\n",
    ));
    assert_eq!(checked.summary(), [""; 0]);
    let checked = module(concat!(
        "struct Order { q: i64 }\n",
        "fn tested(os: dict<str, atomic<Order>>) -> bool { when { for k, o in os { return modified(o) } } }\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:3:91 phase/endpoint.argument TIME-9"]
    );
}

/// TYPE-9, TYPE-11, TYPE-12, ERR-14: a value read whole in a hook holds
/// each atomic inside it as its V and each window as its list, at any
/// depth (#2402).
#[test]
fn a_value_read_whole_holds_no_atomic_and_no_window() {
    let checked = module(concat!(
        "struct Order { q: i64 }\nstruct Held { tag: i64\n    order: atomic<Order>\n",
        "    w: rolling_window<i64, 3>\n    book: dict<str, atomic<Order>> }\nstruct Box<T> { v: T }\nstruct Book { book: dict<str, atomic<Order>> }\n",
        "const fn size(o: Order) -> i64 => o.q\nconst fn sum(xs: list<i64>) -> i64 => xs[0]\n",
        "fn entry(d: dict<str, atomic<Order>>) -> Order { when { var v = d\n    return v[\"a\"] } }\n",
        "fn typed(d: dict<str, atomic<Order>>) -> i64 { when { var v = d\n    let o: Order = v[\"a\"]\n    return size(v[\"a\"]) + o.q + v[\"a\"].q } }\n",
        "fn equal(d: dict<str, atomic<Order>>) -> bool { when { var v = d\n    return v[\"a\"] == Order(q: 1) } }\n",
        "fn whole(d: dict<str, atomic<Order>>) -> dict<str, Order> { when { return d } }\n",
        "fn position(d: tuple<i64, atomic<Order>>) -> Order { when all_valid(d) { var v = d\n    return v[1] } }\n",
        "fn element(d: list<atomic<Order>>) -> Order { when { var v = d\n    return v[0] } }\n",
        "fn field(d: Book) -> Order { when all_valid(d) { var v = d\n    return v.book[\"a\"] } }\n",
        "fn optional(d: tuple<i64, atomic<Order?>>) -> Order? { when all_valid(d) { var v = d\n    return v[1] } }\n",
        "fn deep(d: dict<str, tuple<i64, atomic<Order>>>) -> Order { when { var v = d\n    return v[\"a\"][1] } }\n",
        "fn item(d: dict<str, tuple<i64, atomic<Order>>>) -> Order { when { for k, v in d { return v[1] } } }\n",
        "fn child(d: dict<str, dict<str, atomic<Order>>>, k: str) -> Order { when { var v = d[k]\n    return v[\"a\"] } }\n",
        "fn generic(d: Box<atomic<Order>>) -> Order { when all_valid(d) { var v = d\n    return v.v } }\n",
        "fn w_entry(d: dict<str, rolling_window<i64, 3>>) -> i64 { when { var v = d\n    for x in v[\"a\"] { return x + v[\"a\"][0] + sum(v[\"a\"]) } } }\n",
        "fn w_list(d: dict<str, rolling_window<i64, 3>>) -> list<i64> { when { var v = d\n    return v[\"a\"] } }\n",
        "fn w_whole(d: list<rolling_window<i64, 3>>) -> list<list<i64>> { when { return d } }\n",
        "fn w_position(d: tuple<i64, rolling_window<i64, 3>>) -> i64 { when all_valid(d) { var v = d\n    return v[1][0] } }\n",
        "fn w_field(d: Held) -> i64 { when all_valid(d) { var v = d.w\n    return v[0] + d.w[0] } }\n",
    ));
    assert_eq!(checked.summary(), [""; 0]);
}

/// TYPE-9, TIME-7: a place that holds an atomic takes the value it holds,
/// and what a node relays is still what its result publishes (#2402).
#[test]
fn a_place_that_holds_an_atomic_takes_its_value() {
    let checked = module(concat!(
        "struct Order { q: i64 }\nstruct Book { orders: dict<str, atomic<Order>> }\n",
        "fn same(d: dict<str, atomic<Order>>) -> dict<str, atomic<Order>> { when { return d } }\n",
        "fn copied(d: dict<str, atomic<Order>>) -> dict<str, atomic<Order>> { when { var v = d\n    v[\"b\"] = Order(q: 1)\n    return v } }\n",
        "fn written(x: i64) -> dict<str, atomic<Order>> { when { return {\"a\": Order(q: x)} } }\n",
        "fn assigned(x: i64) -> dict<str, tuple<i64, atomic<Order>>> { inject out\n    when { out[\"a\"] = (x, Order(q: x)) } }\n",
        "fn built(d: dict<str, atomic<Order>>, x: i64) -> list<Book> { when { return [Book(orders: d), Book(orders: {\"a\": Order(q: x)})] } }\n",
        "fn noted(d: dict<str, atomic<Order>>) -> Order { when { let v: dict<str, atomic<Order>> = d\n    return v[\"a\"] } }\n",
        "fn change(d: dict<str, atomic<list<i64>>>) -> list<i64> { when modified(d[\"a\"]) { return delta_value(d[\"a\"]) } }\n",
        "fn windows(d: dict<str, rolling_window<i64, 3>>) -> dict<str, rolling_window<i64, 3>> { when { return d } }\n",
        "fn placed(d: tuple<i64, dict<str, rolling_window<i64, 3>>>) -> dict<str, rolling_window<i64, 3>> { when valid(d[1]) { return d[1] } }\n",
        "fn keyed(d: dict<str, dict<str, rolling_window<i64, 3>>>, k: str) -> dict<str, rolling_window<i64, 3>> { when { return d[k] } }\n",
    ));
    assert_eq!(checked.summary(), [""; 0]);
    let checked = module(concat!(
        "struct Order { q: i64 }\n",
        "fn listed(d: dict<str, rolling_window<i64, 3>>) -> dict<str, rolling_window<i64, 3>> { when { var v = d\n    return v } }\n",
        "fn literal(x: i64) -> dict<str, rolling_window<i64, 3>> { when { return {\"a\": [x]} } }\n",
        "fn named(d: dict<str, atomic<Order>>) -> ref dict<str, Order> { when { return d } }\n",
        "fn ended(o: Order) -> ref atomic<Order> { when { return o } }\n",
        "fn graph(d: dict<str, Order>) -> dict<str, atomic<Order>> => d\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:12 type/type.mismatch EXPR-5",
            "m.hgl:5:79 type/type.mismatch EXPR-5",
            "m.hgl:6:79 type/type.mismatch EXPR-5",
            "m.hgl:7:57 type/type.mismatch EXPR-5",
            "m.hgl:8:62 type/type.mismatch EXPR-5",
        ]
    );
}

/// TYPE-9, TYPE-12, TYPE-3: a generic struct read or written whole in a
/// hook has each of its type arguments as the value held, so a
/// `Box<atomic<Order>>` is a `Box<Order>`. The reading stops at the
/// argument of a `delta`, and connections stay distinct (#2402).
#[test]
fn a_generic_struct_read_or_written_whole_holds_ordinary_arguments() {
    let declared = concat!(
        "struct Order { q: i64 }\nstruct Box<T> { value: T }\nstruct Outer<T> { inner: Box<T>? }\n",
        "struct Tree<A, B> { a: A\n    next: Tree<B, A>? }\nstruct Two<A, B> { a: A\n    b: delta<B> }\n",
        "struct Packed<...Ts, U> { xs: tuple<...Ts>\n    u: U }\nstruct Both<T> { value: T\n    change: delta<T> }\n",
        "struct Wrap<T> { both: Both<T> }\nstruct Swap<A, B> { a: delta<A>\n    b: B\n    next: Swap<B, A>? }\n",
        "const fn boxed(b: Box<Order>) -> i64 => b.value.q\nconst fn recent(b: Box<list<i64>>) -> i64 => b.value[0]\n",
        "const fn outer(b: Outer<Order>) -> i64 => 1\nconst fn tree(b: Tree<Order, i64>) -> i64 => b.a.q\n",
        "const fn two<B>(b: Two<Order, B>) -> i64 => b.a.q\nconst fn packed(b: Packed<i64, Order, Order>) -> i64 => b.u.q\n",
        "const fn both(b: Both<Order>) -> i64 => b.value.q\nconst fn wrap(b: Wrap<Order>) -> i64 => 1\n",
        "const fn swap(b: Swap<i64, Order>) -> i64 => b.b.q\n",
    );
    let checked = module(&format!(
        "{declared}{}",
        concat!(
            "fn a(b: Box<atomic<Order>>) -> i64 { when all_valid(b) { var v = b\n    return boxed(v) + boxed(b) + v.value.q } }\n",
            "fn c(b: Box<rolling_window<i64, 3>>) -> i64 { when all_valid(b) { var v = b\n    return recent(v) } }\n",
            "fn d(b: Outer<atomic<Order>>) -> i64 { when all_valid(b) { var v = b\n    return outer(v) } }\n",
            "fn e(b: Tree<atomic<Order>, i64>) -> i64 { when all_valid(b) { var v = b\n    return tree(v) } }\n",
            "fn f(b: Two<atomic<Order>, atomic<Order>>) -> i64 { when all_valid(b) { var v = b\n    return two(v) } }\n",
            "fn g(b: Packed<i64, atomic<Order>, atomic<Order>>) -> i64 { when all_valid(b) { var v = b\n    return packed(v) } }\n",
            "fn h(b: Box<atomic<Order>>) -> Box<atomic<Order>> { when all_valid(b) { var v: Box<Order> = b\n    return v } }\n",
            "fn i(x: i64) -> Box<atomic<Order>> { when { return Box(value: Order(q: x)) } }\n",
            "fn j(x: i64) -> Box<atomic<Order>> { inject out\n    when { out = Box<atomic<Order>>(value: Order(q: x)) } }\n",
            "fn k(x: i64) -> i64 { when { var v: Box<atomic<Order>> = Box<atomic<Order>>(value: Order(q: x))\n    return boxed(v) } }\n",
            "fn l(b: dict<str, Box<atomic<Order>>>) -> i64 { when { for k, v in b { return boxed(v) } } }\n",
            "fn m(b: Both<atomic<Order>>) -> Both<atomic<Order>> { when all_valid(b) { var v = b\n    return v } }\n",
            "fn n(b: Both<atomic<Order>>) -> Order { when all_valid(b) { var v = b\n    return v.value } }\n",
            "fn o(b: Box<rolling_window<i64, 3>>) -> Box<rolling_window<i64, 3>> { when all_valid(b) { return b } }\n",
            "test t { assert eval i(x: [1]) == [Box<atomic<Order>>(value: Order(q: 1))] }\n",
        )
    ));
    assert_eq!(checked.summary(), [""; 0]);
    let checked = module(&format!(
        "{declared}{}",
        concat!(
            "fn a(b: Both<atomic<Order>>) -> i64 { when all_valid(b) { return both(b) } }\n",
            "fn c(b: Wrap<atomic<Order>>) -> i64 { when all_valid(b) { return wrap(b) } }\n",
            "fn d(b: Swap<i64, atomic<Order>>) -> i64 { when all_valid(b) { return swap(b) } }\n",
            "fn e(b: Box<rolling_window<i64, 3>>) -> Box<rolling_window<i64, 3>> { when all_valid(b) { var v = b\n    return v } }\n",
            "fn f(b: Box<atomic<Order>>) -> ref Box<Order> { when all_valid(b) { return b } }\n",
            "fn g(b: Box<atomic<Order>>) -> Box<Order> => b\n",
        )
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:26:71 type/type.mismatch EXPR-5",
            "m.hgl:27:71 type/type.mismatch EXPR-5",
            "m.hgl:28:76 type/type.mismatch EXPR-5",
            "m.hgl:30:12 type/type.mismatch EXPR-5",
            "m.hgl:31:76 type/type.mismatch EXPR-5",
            "m.hgl:32:46 type/type.mismatch EXPR-5",
        ]
    );
}

/// TIME-7, TYPE-11: a local's written type makes no window of a held list
/// it reads, so what the local gives is not published as one (#2528). Nor
/// does a value written with the input inside it. An input and a child of
/// one, named, are still passed on.
#[test]
fn a_typed_hook_local_publishes_no_held_list_as_a_window() {
    let checked = module(concat!(
        "struct Outer { books: dict<str, rolling_window<i64, 3>> }\n",
        "fn returned(d: dict<str, rolling_window<i64, 3>>) -> dict<str, rolling_window<i64, 3>> { when { return d } }\n",
        "fn assigned(d: dict<str, rolling_window<i64, 3>>) -> dict<str, rolling_window<i64, 3>> { inject out\n    when { out = d } }\n",
        "fn placed(d: dict<str, rolling_window<i64, 3>>) -> Outer { inject out\n    when { out.books = d } }\n",
        "fn child(d: Outer) -> Outer { inject out\n    when valid(d.books) { out.books = d.books } }\n",
        "fn read(d: dict<str, rolling_window<i64, 3>>) -> i64 { when { var v: dict<str, list<i64>> = d\n    return v[\"a\"][0] } }\n",
    ));
    assert_eq!(checked.summary(), [""; 0]);
    let checked = module(concat!(
        "struct Outer { books: dict<str, rolling_window<i64, 3>> }\n",
        "fn typed(d: dict<str, rolling_window<i64, 3>>) -> dict<str, rolling_window<i64, 3>> { when { var v: dict<str, rolling_window<i64, 3>> = d\n    return v } }\n",
        "fn fixed(d: dict<str, rolling_window<i64, 3>>) -> dict<str, rolling_window<i64, 3>> { when { let v: dict<str, rolling_window<i64, 3>> = d\n    return v } }\n",
        "fn later(d: dict<str, rolling_window<i64, 3>>) -> dict<str, rolling_window<i64, 3>> { when { var v: dict<str, rolling_window<i64, 3>>\n    v = d\n    return v } }\n",
        "fn child(d: list<dict<str, rolling_window<i64, 3>>>) -> dict<str, rolling_window<i64, 3>> { when valid(d[0]) { var v: dict<str, rolling_window<i64, 3>> = d[0]\n    return v } }\n",
        "fn listed(d: dict<str, rolling_window<i64, 3>>) -> dict<str, rolling_window<i64, 3>> { when { var v: dict<str, list<i64>> = d\n    return v } }\n",
        "fn field(d: dict<str, rolling_window<i64, 3>>) -> Outer { when { return Outer(books: d) } }\n",
        "fn element(d: list<rolling_window<i64, 3>>) -> tuple<i64, list<rolling_window<i64, 3>>> { when { return (1, d) } }\n",
        "fn entry(d: list<rolling_window<i64, 3>>) -> dict<str, list<rolling_window<i64, 3>>> { when { return {\"a\": d} } }\n",
        "fn branch(d: list<rolling_window<i64, 3>>, c: bool) -> list<rolling_window<i64, 3>> { when { return if c { d } else { [] } } }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:137 type/type.mismatch EXPR-5",
            "m.hgl:5:137 type/type.mismatch EXPR-5",
            "m.hgl:8:9 type/type.mismatch EXPR-5",
            "m.hgl:10:155 type/type.mismatch EXPR-5",
            "m.hgl:13:12 type/type.mismatch EXPR-5",
            "m.hgl:14:86 type/type.mismatch EXPR-5",
            "m.hgl:15:109 type/type.mismatch EXPR-5",
            "m.hgl:16:108 type/type.mismatch EXPR-5",
            "m.hgl:17:108 type/type.mismatch EXPR-5",
        ]
    );
}

/// TYPE-12: a struct with a window in a field, its own, a parent's or that
/// of a struct inside it, holds no ordinary value, so "`var held = recent`
/// in a hook" rejects (#2528). A window inside a `delta`, or given as a
/// generic argument, makes a struct none.
#[test]
fn a_hook_local_holds_no_struct_with_a_window() {
    let declared = concat!(
        "struct Recent { tag: i64\n    w: rolling_window<i64, 3> }\n",
        "abstract struct Base { w: rolling_window<i64, 3> }\nstruct Own: Base { tag: i64 }\n",
        "struct Outer { inner: dict<str, Recent> }\nstruct Box<T> { value: T }\n",
        "struct Saved { change: delta<Recent> }\nstruct Link { q: i64\n    next: Link? }\n",
    );
    let checked = module(&format!(
        "{declared}{}",
        concat!(
            "fn a(d: Recent) -> Recent { when all_valid(d) { return d } }\n",
            "fn b(d: Recent) -> Recent { inject out\n    when all_valid(d) { out = d } }\n",
            "fn c(d: Recent) -> i64 { when all_valid(d) { var v = d.w\n    return v[0] + d.w[0] } }\n",
            "fn e(d: Box<rolling_window<i64, 3>>) -> i64 { when all_valid(d) { var v = d\n    return v.value[0] } }\n",
            "fn f(d: Saved) -> i64 { when all_valid(d) { var v = d\n    return 1 } }\n",
            "fn g(d: Link) -> i64 { when all_valid(d) { var v = d\n    return v.q } }\n",
            "fn h(d: Recent) -> i64 { when { var v = delta_value(d)\n    return 1 } }\n",
        )
    ));
    assert_eq!(checked.summary(), [""; 0]);
    let checked = module(&format!(
        "{declared}{}",
        concat!(
            "fn a(d: Recent) -> Recent { when all_valid(d) { var v = d\n    return v } }\n",
            "fn b(d: Recent) -> Recent { when all_valid(d) { var v: Recent = d\n    return v } }\n",
            "fn c(d: Recent) -> Recent { when all_valid(d) { let v: Recent = d\n    return v } }\n",
            "fn e(d: list<Recent>) -> list<Recent> { when { var v = d\n    return v } }\n",
            "fn f(d: Own) -> Own { when all_valid(d) { var v = d\n    return v } }\n",
            "fn g(d: Outer) -> Outer { when all_valid(d) { var v = d\n    return v } }\n",
            "fn h(d: Box<Recent>) -> Box<Recent> { when all_valid(d) { var v = d\n    return v } }\n",
            "fn i(d: Recent) -> Recent { when all_valid(d) { var v: Recent\n    v = d\n    return v } }\n",
        )
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:11:57 type/type.not_ordinary TYPE-12",
            "m.hgl:13:56 type/type.not_ordinary TYPE-12",
            "m.hgl:15:56 type/type.not_ordinary TYPE-12",
            "m.hgl:17:56 type/type.not_ordinary TYPE-12",
            "m.hgl:19:51 type/type.not_ordinary TYPE-12",
            "m.hgl:21:55 type/type.not_ordinary TYPE-12",
            "m.hgl:23:67 type/type.not_ordinary TYPE-12",
            "m.hgl:25:56 type/type.not_ordinary TYPE-12",
        ]
    );
}

/// GEN-7: an instance holds its own types to TIME-7, TYPE-11 and TYPE-12.
#[test]
fn a_generic_hook_local_publishes_no_window() {
    let checked = module(concat!(
        "struct Recent { tag: i64\n    w: rolling_window<i64, 3> }\n",
        "fn pass<T>(a: T) -> T { when { return a } }\n",
        "fn hold<T>(a: T) -> T { when { var v = a\n    return v } }\n",
        "fn typed<T>(a: T) -> T { when { var v: T = a\n    return v } }\n",
        "fn a(d: dict<str, rolling_window<i64, 3>>) -> dict<str, rolling_window<i64, 3>> => pass(d)\n",
        "fn b(d: dict<str, rolling_window<i64, 3>>) -> dict<str, rolling_window<i64, 3>> => hold(d)\n",
        "fn c(d: dict<str, rolling_window<i64, 3>>) -> dict<str, rolling_window<i64, 3>> => typed(d)\n",
        "fn e(d: list<Recent>) -> list<Recent> => hold(d)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:10:84 type/type.mismatch EXPR-5",
            "m.hgl:11:84 type/type.mismatch EXPR-5",
            "m.hgl:12:42 type/type.not_ordinary TYPE-12",
        ]
    );
}

/// GEN-7, TIME-7, TYPE-11, TYPE-12: an instance checks a local that holds a
/// `list<T>` as one that holds a T. A list handed on without a value local
/// reads nothing (#2992).
#[test]
fn a_generic_hook_local_of_a_list_publishes_no_window() {
    common::marked(&[(
        "m.hgl",
        r#"module m
struct Recent { tag: i64
    w: rolling_window<i64, 3> }
fn hold<T>(xs: list<T>) -> list<T> { when { var v = xs
    return v } }
fn pass<T>(xs: list<T>) -> list<T> { when { return xs } }
fn alias<T>(xs: list<T>) -> list<T> { when { let v = xs
    return v } }
fn a(d: list<rolling_window<i64, 3>>) -> list<rolling_window<i64, 3>> => hold(d) #! type/type.mismatch EXPR-5
fn b(d: list<Recent>) -> list<Recent> => hold(d) #! type/type.not_ordinary TYPE-12
fn c(d: list<i64>) -> list<i64> => hold(d)
fn e(d: list<rolling_window<i64, 3>>) -> list<rolling_window<i64, 3>> => pass(d)
fn f(d: list<Recent>) -> list<Recent> => pass(d)
fn g(d: list<Recent>) -> list<Recent> => alias(d)
"#,
    )]);
}

/// TYPE-12, TYPE-14: a `?` in a local's annotation follows an ordinary value
/// type, in a graph and a test as in a hook and a source. Each annotation is
/// reported once (#4503).
#[test]
fn a_nullable_local_is_of_an_ordinary_type() {
    common::marked(&[(
        "m.hgl",
        r#"module m
struct RecentPrices { prices: rolling_window<i64, 2> }
struct Order { q: i64 }
struct Box<T> { value: T }
struct Saved { change: delta<RecentPrices> }
fn graph() -> i64 {
    let v: RecentPrices? = null #! type/type.not_ordinary TYPE-14
    let xs: list<RecentPrices>? = null #! type/type.not_ordinary TYPE-14
    let b: Box<atomic<Order>>? = null #! type/type.not_ordinary TYPE-14
    let saved: Saved? = null
    let plain: Box<Order>? = null
    return 1
}
fn hook(d: i64) -> i64 {
    when {
        let v: RecentPrices? = null #! type/type.not_ordinary TYPE-12
        let xs: list<RecentPrices>? = null #! type/type.not_ordinary TYPE-12
        let b: Box<atomic<Order>>? = null #! type/type.not_ordinary TYPE-14
        let change: delta<list<RecentPrices>?>? = null #! type/type.not_ordinary TYPE-14
        let saved: Saved? = null
        return d
    }
}
fn initialized(d: i64) -> i64 {
    state level: i64 = if 1 < 2 {
        let xs: list<RecentPrices>? = null #! type/type.not_ordinary TYPE-12
        1
    } else { 0 }
    when { return d }
}
fn source_initialized() -> i64 {
    cache level: i64 = if 1 < 2 {
        let xs: list<RecentPrices>? = null #! type/type.not_ordinary TYPE-12
        1
    } else { 0 }
    for x in [1] { yield 1us: x }
}
fn sourced() -> i64 {
    let v: RecentPrices? = null #! type/type.not_ordinary TYPE-12
    yield 1s: 1
}
test in_a_test {
    let v: RecentPrices? = null #! type/type.not_ordinary TYPE-12
    assert true
}
"#,
    )]);
}

/// TYPE-12, TIME-5, TIME-6: a `state` and a `cache` stand outside the hooks
/// and hold values too, in a node and in a source (#2528).
#[test]
fn a_state_and_a_cache_hold_no_struct_with_a_window() {
    let checked = module(concat!(
        "struct Recent { tag: i64\n    w: rolling_window<i64, 3> }\n",
        "fn a(d: Recent) -> Recent {\n    state kept: Recent? = null\n    when all_valid(d) { kept = d\n    return kept } }\n",
        "fn b(d: Recent) -> Recent {\n    cache kept: list<Recent> = []\n    when all_valid(d) { kept = [d]\n    return kept[0] } }\n",
        "fn c(const n: i64) -> i64 {\n    state kept: Recent? = null\n    cache more: list<Recent> = []\n    for x in [n] { yield 1us: x } }\n",
        "fn e(d: Recent) -> i64 {\n    state kept: list<i64> = []\n    cache more: delta<Recent>? = null\n    when all_valid(d) { kept = d.w\n    return kept[0] } }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:17 type/type.not_ordinary TYPE-12",
            "m.hgl:9:17 type/type.not_ordinary TYPE-12",
            "m.hgl:10:33 type/type.not_ordinary TYPE-12",
            "m.hgl:13:17 type/type.not_ordinary TYPE-12",
            "m.hgl:14:17 type/type.not_ordinary TYPE-12",
        ]
    );
}

/// TYPE-12, CTRL-11: a refused `T?` local declared with no value is null as
/// another is, so its read reports nothing more.
#[test]
fn a_refused_nullable_local_is_reported_once() {
    let checked = module(concat!(
        "struct Recent { tag: i64\n    w: rolling_window<i64, 3> }\n",
        "fn a(d: Recent) -> bool { when all_valid(d) { var v: Recent?\n    return v == null } }\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:54 type/type.not_ordinary TYPE-12"]
    );
}

/// TYPE-12, FN-12: a value function reads the actual connection, even
/// when a generic or an abstract parameter accepts its type (#4282).
#[test]
fn value_calls_require_whole_values_at_the_argument() {
    let checked = module(concat!(
        "abstract struct Shape { id: i64 }\n",
        "struct Recent: Shape { prices: rolling_window<i64, 2> }\n",
        "struct Box<T> { value: T }\n",
        "const fn one<T>(x: T) -> i64 => 1\n",
        "const fn id(x: Shape) -> i64 => x.id\n",
        "fn graph(r: Recent) -> i64 => one(r)\n",
        "fn hook(r: Recent) -> i64 { when all_valid(r) { return one(r) } }\n",
        "fn base(r: Recent) -> i64 => id(r)\n",
        "fn nested(r: Box<Recent>) -> i64 => one(r)\n",
        "fn alias(r: Recent) -> i64 { when all_valid(r) { let v = r\n    return one(v) } }\n",
        "fn generic<T>(x: T) -> i64 => one(x)\n",
        "fn instance(r: Recent) -> i64 => generic(r)\n",
        "fn base_hook(r: Recent) -> i64 { when all_valid(r) { return id(r) } }\n",
        "fn keyed(r: dict<str, Recent>) -> i64 => one(r)\n",
        "fn child(r: Box<Recent>) -> i64 => one(r.value)\n",
        "const fn same<T>(x: T) -> T => x\n",
        "fn identity(r: Recent) -> Recent => same(r)\n",
        "fn inferred(r: Recent) -> i64 { when all_valid(r) { let xs = [r, r]\n    return 1 } }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:7:35 type/type.not_ordinary TYPE-12",
            "m.hgl:8:60 type/type.not_ordinary TYPE-12",
            "m.hgl:9:33 type/type.not_ordinary TYPE-12",
            "m.hgl:10:41 type/type.not_ordinary TYPE-12",
            "m.hgl:12:16 type/type.not_ordinary TYPE-12",
            "m.hgl:14:34 type/type.not_ordinary TYPE-12",
            "m.hgl:15:64 type/type.not_ordinary TYPE-12",
            "m.hgl:16:46 type/type.not_ordinary TYPE-12",
            "m.hgl:17:40 type/type.not_ordinary TYPE-12",
            "m.hgl:19:42 type/type.not_ordinary TYPE-12",
            "m.hgl:20:63 type/type.not_ordinary TYPE-12",
            "m.hgl:20:66 type/type.not_ordinary TYPE-12",
        ]
    );
}

/// TYPE-5, EXPR-8, EXPR-9, EXPR-17: a graph wires its children
/// directly. A connected dictionary key instead lifts make_dict_.
#[test]
fn structural_literals_wire_connections_in_composition() {
    let checked = module(concat!(
        "struct Recent { prices: rolling_window<i64, 2> }\n",
        "struct Box<T> { value: T }\n",
        "fn as_list(r: Recent) -> list<Recent> => [r]\n",
        "fn pair(r: Recent) -> tuple<i64, Recent> => (1, r)\n",
        "fn as_dict(r: Recent) -> dict<str, Recent> => {\"a\": r}\n",
        "fn field(r: Recent) -> Box<Recent> => Box(value: r)\n",
        "fn looped(r: Recent) -> list<Recent, 1> => [for i in [1]: r]\n",
        "fn keyed(k: str, r: Recent) -> dict<str, Recent> => {k: r}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:9:57 type/type.not_ordinary TYPE-12"],
        "{}",
        checked.report
    );
}

/// TYPE-12: literal entries and hook iteration bindings hold values.
#[test]
fn entries_and_items_require_whole_values() {
    let checked = module(concat!(
        "struct Recent { prices: rolling_window<i64, 2> }\n",
        "struct Box<T> { value: T }\n",
        "fn as_list(r: Recent) -> i64 { when all_valid(r) { let xs = [r]\n    return 1 } }\n",
        "fn pair(r: Recent) -> tuple<i64, Recent> { when all_valid(r) { return (1, r) } }\n",
        "fn as_dict(r: Recent) -> i64 { when all_valid(r) { let d = {\"a\": r}\n    return 1 } }\n",
        "fn field(r: Recent) -> Box<Recent> { when all_valid(r) { return Box(value: r) } }\n",
        "fn items(xs: list<Recent>) -> i64 { when { for x in xs { return one(x) }\n    return 0 } }\n",
        "fn pairs(xs: dict<str, Recent>) -> i64 { when { for k, x in xs { return one(x) }\n    return 0 } }\n",
        "fn fields(b: Box<Recent>) -> i64 { when all_valid(b) { for name, item in b { return one(item) }\n    return 0 } }\n",
        "fn looped(r: Recent) -> i64 { when all_valid(r) { let xs = [for i in [1]: r]\n    return 1 } }\n",
        "fn expanded(r: Recent) -> i64 { when all_valid(r) { let xs = [for name in r: r]\n    return 1 } }\n",
        "struct Pair { a: i64\n    b: i64 }\n",
        "fn repeated(p: Pair, r: Recent) -> i64 { when all_valid(p) && all_valid(r) { let xs = [for name in p: r]\n    return 1 } }\n",
        "const fn one<T>(x: T) -> i64 => 1\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:62 type/type.not_ordinary TYPE-12",
            "m.hgl:6:75 type/type.not_ordinary TYPE-12",
            "m.hgl:7:66 type/type.not_ordinary TYPE-12",
            "m.hgl:9:76 type/type.not_ordinary TYPE-12",
            "m.hgl:10:69 type/type.not_ordinary TYPE-12",
            "m.hgl:12:77 type/type.not_ordinary TYPE-12",
            "m.hgl:14:89 type/type.not_ordinary TYPE-12",
            "m.hgl:16:75 type/type.not_ordinary TYPE-12",
            "m.hgl:18:78 type/type.not_ordinary TYPE-12",
            "m.hgl:22:103 type/type.not_ordinary TYPE-12",
        ],
        "{}",
        checked.report
    );
}

/// TYPE-12, TYPE-11, TYPE-16 and TIME-7: a named window field is
/// structural, while a window supplied as a type argument holds a list.
#[test]
fn forwarding_and_held_arguments_keep_their_own_types() {
    let checked = module(concat!(
        "struct Recent { prices: rolling_window<i64, 2> }\n",
        "struct Box<T> { value: T }\n",
        "struct Saved { change: delta<Recent> }\n",
        "const fn one<T>(x: T) -> i64 => 1\n",
        "const fn total(x: Box<list<i64>>) -> i64 => x.value[0]\n",
        "fn wire(r: Recent) -> Recent => r\n",
        "fn pass(r: Recent) -> Recent => wire(r)\n",
        "fn alias(r: Recent) -> Recent { when all_valid(r) { let v = r\n    return v } }\n",
        "fn field(r: Recent) -> i64 => one(r.prices)\n",
        "fn saved(s: Saved) -> i64 => one(s)\n",
        "fn held(b: Box<rolling_window<i64, 2>>) -> i64 => total(b)\n",
        "fn hook(b: Box<rolling_window<i64, 2>>) -> i64 { when all_valid(b) { return total(b) } }\n",
        "fn names(b: Box<Recent>) -> i64 { when all_valid(b) { for name in b { return 1 }\n    return 0 } }\n",
        "fn count(xs: list<Recent>) -> i64 => len(xs)\n",
        "fn contains(xs: dict<str, Recent>) -> bool => has(xs, \"a\")\n",
    ));
    assert_eq!(checked.summary(), [""; 0], "{}", checked.report);
}

/// TYPE-12, GEN-7: a value candidate needs a whole value, even
/// through a generic field or an inherited member.
#[test]
fn selected_and_inherited_reads_are_checked_at_their_use() {
    let checked = module(concat!(
        "abstract struct Base<T> { value: T }\n",
        "struct Live: Base<rolling_window<i64, 2>> { id: i64 }\n",
        "struct Recent { prices: rolling_window<i64, 2> }\n",
        "struct Outer<T> { inner: T }\n",
        "operator count_one<T>(x: T) -> i64\n",
        "impl const fn count_one<T>(x: T) -> i64 => 1\n",
        "fn chosen(r: Recent) -> i64 => count_one(r)\n",
        "fn inherited(r: Live) -> i64 => count_one(r)\n",
        "fn nested(r: Outer<Recent>) -> i64 => count_one(r.inner)\n",
        "fn opened<T>(x: T) -> i64 requires T in struct { when all_valid(x) { return count_one(x) } }\n",
        "fn instance(r: Recent) -> i64 => opened(r)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:8:42 type/type.not_ordinary TYPE-12",
            "m.hgl:9:43 type/type.not_ordinary TYPE-12",
            "m.hgl:10:49 type/type.not_ordinary TYPE-12",
            "m.hgl:12:34 type/type.not_ordinary TYPE-12",
        ],
        "{}",
        checked.report
    );
}

/// TYPE-12: the actual child still has its window when an ordinary
/// local is declared or assigned through its abstract base.
#[test]
fn ordinary_storage_checks_the_actual_child() {
    let checked = module(concat!(
        "abstract struct Shape { id: i64 }\n",
        "struct Recent: Shape { prices: rolling_window<i64, 2> }\n",
        "fn typed(r: Recent) -> i64 { when all_valid(r) { let s: Shape = r\n    return 1 } }\n",
        "fn assigned(r: Recent) -> i64 { when all_valid(r) { var s: Shape\n    s = r\n    return 1 } }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:65 type/type.not_ordinary TYPE-12",
            "m.hgl:7:9 type/type.not_ordinary TYPE-12",
        ],
        "{}",
        checked.report
    );
}

/// TYPE-12, FN-1, FN-7, GEN-10: a value call reads even an argument
/// without a written type or an inferred pack member with no place.
#[test]
fn unplaced_arguments_require_whole_values() {
    let checked = module(concat!(
        "abstract struct Shape { id: i64 }\n",
        "struct Recent: Shape { prices: rolling_window<i64, 2> }\n",
        "const fn packed<...Ts>(items: ...Ts) -> i64 => 1\n",
        "const fn named<...Ks>(items: ...{Ks}) -> i64 => 1\n",
        "fn graph(r: Recent) -> i64 => packed(1, r)\n",
        "fn hook(r: Recent) -> i64 { when all_valid(r) { return packed(r) } }\n",
        "fn key(r: Recent) -> i64 => named(item: r)\n",
        "fn named_hook(r: Recent) -> i64 { when all_valid(r) { return named(item: r) } }\n",
        "fn direct(r: Recent) -> i64 { when all_valid(r) { return (fn(x: Shape) -> i64 => x.id)(r) } }\n",
        "fn inferred(r: Recent) -> i64 { when all_valid(r) { return (fn(x) => 1)(r) } }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:41 type/type.not_ordinary TYPE-12",
            "m.hgl:7:63 type/type.not_ordinary TYPE-12",
            "m.hgl:8:41 type/type.not_ordinary TYPE-12",
            "m.hgl:9:74 type/type.not_ordinary TYPE-12",
            "m.hgl:10:88 type/type.not_ordinary TYPE-12",
            "m.hgl:11:73 type/type.not_ordinary TYPE-12",
        ],
        "{}",
        checked.report
    );
}

/// CTRL-10, TYPE-8, TYPE-12: a join or box does not supply a whole
/// value for the child of an abstract parent.
#[test]
fn joined_reads_follow_result_paths() {
    let checked = module(concat!(
        "abstract struct Shape { id: i64 }\n",
        "struct Recent: Shape { prices: rolling_window<i64, 2> }\n",
        "struct Plain: Shape { text: str }\n",
        "const fn id(x: Shape) -> i64 => x.id\n",
        "const fn take(x: any) -> i64 => 1\n",
        "fn call(c: bool, r: Recent, p: Plain) -> i64 => id(if c { r } else { p })\n",
        "fn hook(c: bool, r: Recent, p: Plain) -> i64 { when all_valid(r) && all_valid(p) { let s: Shape = if c { r } else { p }\n    return 1 } }\n",
        "fn assigned(c: bool, r: Recent, p: Plain) -> i64 { when all_valid(r) && all_valid(p) { var s: Shape\n    s = if c { r } else { p }\n    return 1 } }\n",
        "fn literal(c: bool, r: Recent, p: Plain) -> list<Shape> { when all_valid(r) && all_valid(p) { return [if c { r } else { p }] } }\n",
        "fn boxed(r: Recent?) -> i64 => take(r)\n",
        "fn block(r: Recent) -> i64 => id({ let k = 1\n    r })\n",
        "fn only_guard(r: Recent) -> i64 => id({ let v = r\n    Plain(id: 1, text: \"x\") })\n",
        "const fn count_all(xs: list<Shape>) -> i64 => 1\n",
        "fn wrapped(r: Recent) -> i64 => count_all([r])\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:7:52 type/type.not_ordinary TYPE-12",
            "m.hgl:8:99 type/type.not_ordinary TYPE-12",
            "m.hgl:11:9 type/type.not_ordinary TYPE-12",
            "m.hgl:13:103 type/type.not_ordinary TYPE-12",
            "m.hgl:14:37 type/type.not_ordinary TYPE-12",
            "m.hgl:15:34 type/type.not_ordinary TYPE-12",
            "m.hgl:20:43 type/type.not_ordinary TYPE-12",
        ],
        "{}",
        checked.report
    );
}

/// TYPE-12, TIME-7, ERR-2, OPS-6: publishing an ordinary payload
/// or converting a list to its parent type reads the actual value.
#[test]
fn whole_publications_and_conversions_require_values() {
    let checked = module(concat!(
        "abstract struct Shape { id: i64 }\n",
        "struct Recent: Shape { prices: rolling_window<i64, 2> }\n",
        "struct Holder { item: atomic<Shape> }\n",
        "fn publish(r: Recent) -> atomic<Shape> { when all_valid(r) { return r } }\n",
        "fn publish_out(r: Recent) -> atomic<Shape> { inject out\n    when all_valid(r) { out = r } }\n",
        "fn publish_item(r: Recent) -> Holder { inject out\n    when all_valid(r) { out.item = r } }\n",
        "fn boxed(r: Recent) -> any => r\n",
        "fn success(r: Recent) -> result<Shape, error> => ok(r)\n",
        "fn failure(r: Recent) -> result<i64, Shape> => err(r)\n",
        "fn converted(xs: list<Recent>) -> list<Shape> => convert<list<Shape>>(xs)\n",
        "fn boxed_hook(r: Recent) -> any { when all_valid(r) { return r } }\n",
        "fn parent(r: Recent) -> Shape { when all_valid(r) { return r } }\n",
        "fn forward(r: Recent) -> Recent { when all_valid(r) { return r } }\n",
        "fn forward_graph(r: Recent) -> Shape => r\n",
        "fn boxed_opt(r: Recent) -> any? => r\n",
        "fn boxed_both(r: Recent?) -> any? => r\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:69 type/type.not_ordinary TYPE-12",
            "m.hgl:7:31 type/type.not_ordinary TYPE-12",
            "m.hgl:9:36 type/type.not_ordinary TYPE-12",
            "m.hgl:10:31 type/type.not_ordinary TYPE-12",
            "m.hgl:11:53 type/type.not_ordinary TYPE-12",
            "m.hgl:12:52 type/type.not_ordinary TYPE-12",
            "m.hgl:13:71 type/type.not_ordinary TYPE-12",
            "m.hgl:14:62 type/type.not_ordinary TYPE-12",
            "m.hgl:15:60 type/type.not_ordinary TYPE-12",
            "m.hgl:18:36 type/type.not_ordinary TYPE-12",
            "m.hgl:19:38 type/type.not_ordinary TYPE-12",
        ],
        "{}",
        checked.report
    );
}

/// TYPE-9, TYPE-12, TIME-7: a hook sees an atomic sibling's payload,
/// but the endpoint still has the declared type when passed on.
#[test]
fn forwarding_keeps_atomic_siblings_of_window_structs() {
    let checked = module(concat!(
        "struct Order { qty: i64 }\n",
        "struct Recent { prices: rolling_window<i64, 2> }\n",
        "struct Pair<A, B> { a: A\n    b: B }\n",
        "fn tupled(d: tuple<atomic<Order>, Recent>) -> tuple<atomic<Order>, Recent> { when all_valid(d) { return d } }\n",
        "fn paired(d: Pair<atomic<Order>, Recent>) -> Pair<atomic<Order>, Recent> { when all_valid(d) { return d } }\n",
        "fn assigned(d: tuple<atomic<Order>, Recent>) -> tuple<atomic<Order>, Recent> { inject out\n    when all_valid(d) { out = d } }\n",
        "fn alias(d: Pair<atomic<Order>, Recent>) -> Pair<atomic<Order>, Recent> { when all_valid(d) { let v = d\n    return v } }\n",
    ));
    assert_eq!(checked.summary(), [""; 0], "{}", checked.report);
}

/// TIME-7, TYPE-12: a published dictionary writes each entry to its
/// own place. The same constructor or child can be written at any depth.
#[test]
fn published_dictionary_entries_can_construct_and_forward_window_structs() {
    let checked = module(concat!(
        "struct Rows { n: i64\n    rows: list<rolling_window<i64, 3, 1>> }\n",
        "struct Held { last: i64\n    held: rolling_window<i64, 3, 1> }\n",
        "fn made(x: i64) -> dict<str, Rows> { when { return {\"a\": Rows(n: x, rows: [])} } }\n",
        "fn passed(b: dict<str, Held>) -> dict<str, Held> { when all_valid(b[\"a\"]) { return {\"a\": b[\"a\"]} } }\n",
        "fn nested(x: i64) -> dict<str, dict<str, Rows>> { when { return {\"a\": {\"b\": Rows(n: x, rows: [])}} } }\n",
        "fn write_out(b: dict<str, Held>) -> dict<str, dict<str, Held>> { inject out\n    when all_valid(b[\"a\"]) { out = {\"a\": {\"b\": b[\"a\"]}} } }\n",
        "fn collect(b: dict<str, Rows>) -> list<Rows> { when { return [for k, r in b: r] } }\n",
        "fn single(r: Held) -> list<Held> { when all_valid(r) { return [r] } }\n",
        "fn by_name(r: Held) -> list<Held> { when all_valid(r) { return [for name in r: r] } }\n",
        "fn fields(book: dict<str, Held>) -> i64 { when { for k, held in book { return held.last }\n    return 0 } }\n",
    ));
    assert_eq!(checked.summary(), [""; 0], "{}", checked.report);
}

/// TYPE-12, GEN-7 (#4614): a `state`, a `cache`, and a local of `start`, of a
/// source and of a value function wait for the instance as one of a `when`
/// does. An `i64`, and a window given for T, which holds its list, pass.
#[test]
fn each_generic_value_local_is_checked_in_its_instance() {
    common::marked(&[(
        "m.hgl",
        r#"module m
struct Recent { w: rolling_window<i64, 3> }
struct Box<T> { value: T }
fn stated<T>(x: T) -> i64 {
    state kept: list<T> = []
    when { return 1 }
}
fn boxed<T>(x: T) -> i64 {
    state kept: Box<T>? = null
    when { return 1 }
}
fn cached<T>(x: T) -> i64 {
    cache kept: list<T> = []
    when { return 1 }
}
fn started<T>(x: T) -> i64 {
    start { let kept: list<T> = [] }
    when { return 1 }
}
fn sourced<T>() -> i64 {
    let kept: list<T> = []
    yield 1us: 1
}
const fn valued<T>() -> i64 {
    let kept: list<T> = []
    return 1
}
fn a(r: Recent) -> i64 => stated(r) #! type/type.not_ordinary TYPE-12
fn b(r: Recent) -> i64 => boxed(r) #! type/type.not_ordinary TYPE-12
fn c(r: Recent) -> i64 => cached(r) #! type/type.not_ordinary TYPE-12
fn d(r: Recent) -> i64 => started(r) #! type/type.not_ordinary TYPE-12
fn e() -> i64 => sourced<Recent>() #! type/type.not_ordinary TYPE-12
fn f() -> i64 => valued<Recent>() #! type/type.not_ordinary TYPE-12
fn g(r: i64) -> i64 => stated(r)
fn h(r: rolling_window<i64, 3>) -> i64 => stated(r)
fn i() -> i64 => sourced<i64>()
"#,
    )]);
}

/// TYPE-12, FN-1, SOURCE-1 (#4614): a struct with a window is no value where
/// its abstract parent is, in a value function, `start` and a source as in a
/// `when`. A graph still wires one, and a hook and a source publish one.
#[test]
fn a_widened_construction_with_a_window_is_no_value() {
    common::marked(&[(
        "m.hgl",
        r#"module m
abstract struct Base { n: i64 }
struct Rows : Base { rows: list<rolling_window<i64, 3, 1>> }
struct Plain : Base { size: i64 }
const fn local() -> i64 {
    let b: Base = Rows(n: 7, rows: []) #! type/type.not_ordinary TYPE-12
    return b.n
}
const fn assigned(a: Base) -> i64 {
    var b = a
    b = Rows(n: 7, rows: []) #! type/type.not_ordinary TYPE-12
    return b.n
}
const fn placed(a: Base) -> i64 {
    var b: list<Base> = [a]
    b[0] = Rows(n: 7, rows: []) #! type/type.not_ordinary TYPE-12
    b += [Rows(n: 7, rows: [])] #! type/type.not_ordinary TYPE-12
    return len(b)
}
const fn given() -> Base => Rows(n: 7, rows: []) #! type/type.not_ordinary TYPE-12
const fn joined(a: Base, c: bool) -> i64 {
    let b: Base = if c { a } else { Rows(n: 7, rows: []) } #! type/type.not_ordinary TYPE-12
    return b.n
}
const fn nothing() -> i64 {
    let b: Rows? = null #! type/type.not_ordinary TYPE-12
    return 1
}
const fn plain() -> Base {
    var b: Base = Plain(n: 7, size: 1)
    b = Plain(n: 8, size: 2)
    return b
}
fn started(x: i64) -> i64 {
    state kept: Base? = null
    state all: list<Base> = []
    start {
        kept = Rows(n: 7, rows: []) #! type/type.not_ordinary TYPE-12
        all += [Rows(n: 7, rows: [])] #! type/type.not_ordinary TYPE-12
    }
    when { return x }
}
fn sourced() -> i64 {
    let b: Base = Rows(n: 7, rows: []) #! type/type.not_ordinary TYPE-12
    yield 1us: 1
}
fn source_assigned() -> i64 {
    state kept: Base? = null
    {
        kept = Rows(n: 7, rows: []) #! type/type.not_ordinary TYPE-12
        yield 1us: 1
    }
}
fn wired() -> i64 {
    let b: Base = Rows(n: 7, rows: [])
    return b.n
}
fn published(x: i64) -> Rows { when { return Rows(n: x, rows: []) } }
fn yielded() -> Rows { yield 1us: Rows(n: 7, rows: []) }
"#,
    )]);
}

/// TYPE-12, TST-3, GEN-7 (#4773): a test and a nested initializer need
/// whole values. A graph can still alias the same connection.
/// UNIT-12: keep the local b distinct from the module functions.
#[test]
fn test_and_initializer_locals_require_ordinary_values() {
    common::marked(&[(
        "m.hgl",
        r#"module m
abstract struct Base { n: i64 }
struct Rows : Base { rows: list<rolling_window<i64, 3, 1>> }
struct Plain : Base { size: i64 }
struct Recent { w: rolling_window<i64, 3> }
test hidden {
    let b: Base = Rows(n: 7, rows: []) #! type/type.not_ordinary TYPE-12
    assert b.n == 7
}
test ordinary {
    let b: Base = Plain(n: 7, size: 1)
    assert b.n == 7
}
fn alias(r: Rows) -> i64 {
    let b: Base = r
    return b.n
}
fn stated<T>(x: T) -> i64 {
    state s: i64 = if 1 < 2 {
        let q: list<T> = []
        1
    } else { 0 }
    when { return s }
}
fn cached<T>(x: T) -> i64 {
    cache s: i64 = if 1 < 2 {
        let q: list<T> = []
        1
    } else { 0 }
    when { return s }
}
fn a(r: Recent) -> i64 => stated(r) #! type/type.not_ordinary TYPE-12
fn read_cached(r: Recent) -> i64 => cached(r) #! type/type.not_ordinary TYPE-12
fn c(x: i64) -> i64 => stated(x)
fn d(x: i64) -> i64 => cached(x)
"#,
    )]);
}

/// TYPE-12, TYPE-14, TST-3, TST-17, RUN-6: configuration locals take
/// values. Only the target call is composition. Report each local once.
#[test]
fn run_configuration_locals_are_checked_once() {
    common::marked(&[(
        "m.hgl",
        r#"module m
struct Recent { w: rolling_window<i64, 3> }
fn pass(value: i64) -> i64 => value
test configured {
    assert eval{length: {
        let v: Recent? = null #! type/type.not_ordinary TYPE-12
        1us
    }} pass(value: [7]) == [7]
}
test target {
    assert eval pass(value: [{
        let v: Recent? = null #! type/type.not_ordinary TYPE-14
        7
    }]) == [7]
}
integration_test injected {
    inject run_config{length: {
        let v: Recent? = null #! type/type.not_ordinary TYPE-12
        1us
    }}
    assert run{length: {
        let v: Recent? = null #! type/type.not_ordinary TYPE-12
        1us
    }} pass(value: [7]) == [7]
}
integration_test mixed {
    inject run_config{length: { #! phase/test.statement_phase TST-3
        let v: Recent? = null #! type/type.not_ordinary TYPE-12
        1us
    }}, clock
}
"#,
    )]);
}
