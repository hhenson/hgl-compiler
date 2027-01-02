//! The text of a node with a `ref` input or a `ref` result (FN-16, TIME-10, END-10), and
//! the forms of one that are refused.

use super::module;

/// Holds `text` to each of `parts`.
fn holds(text: &str, parts: &[&str]) {
    for part in parts {
        assert!(text.contains(part), "{part}\n{text}");
    }
}

/// FN-16, TIME-10. A `ref` parameter is sampled from its one input. It is in no test of the
/// default admission, and a caller has an ordinary connection on both sides.
#[test]
fn a_reference_is_an_input_and_a_result() {
    let (text, said) = module(
        "module m
fn pick(first: bool, ref a: f64, ref b: f64) -> ref f64 {
    when modified(first) {
        let other = b
        if first { return a }
        return other
    }
}
fn present(probe: bool, ref x: str) -> bool {
    when modified(probe) { return valid(x) && !modified(x) }
}
fn picked(first: bool, a: f64, b: f64) -> f64 => pick(first, a, b)
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "a: Wire<f64>, b: Wire<f64>) -> Wire<f64>",
            "type In = (bool, ::hgl_engine::Named<f64>, ::hgl_engine::Named<f64>,);",
            "type Out = ::hgl_engine::Ref<f64>;",
            "const PASSIVE: u64 = 0b110;",
            "if !(first.valid()) { return Ok(()); }",
            "temp0.name(a.get());",
            "temp0.name(b.get());",
            "wiring.follow(temp0)",
            "::hgl_engine::Named<::hgl_engine::types::Str>",
            "x.valid()",
            "x.modified()",
        ],
    );
    assert!(!text.contains("_follows"), "{text}");
}

/// FN-16. An ordinary input that is named is an input of the node once more. The wake by its
/// designation runs no handler, and a result that is cleared follows nothing.
#[test]
fn a_named_input_is_followed() {
    let (text, said) = module(
        "module m
fn offer(action: i64, price: i64, other: i64) -> ref i64 {
    inject out
    when modified(action) && valid(action) {
        if action == 1 { return price }
        if action == 2 { out = other }
        if action == 3 { invalidate(out) }
    }
}
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "_follows: i64,",
            "_follows: 0,",
            "type In = (i64, i64, i64, ::hgl_engine::Named<i64>, ::hgl_engine::Named<i64>,);",
            "const PASSIVE: u64 = 0b110;",
            "if self._follows == 1 && ::hgl_engine::composite::Seen::changed(&follows_0) { temp0.name(follows_0.get()); }",
            "if !(::hgl_engine::composite::Seen::changed(&action)) { return Ok(()); }",
            "self._follows = 1;",
            "self._follows = 2;",
            "temp0.name(follows_1.get());",
            "self._follows = 0; temp0.invalidate()",
            "value.write_after_invalidate",
            "(action, price, other, price, other,), [action.node(), price.node(), other.node()]",
        ],
    );
}

/// FN-16, EXPR-7, TYPE-5. Each position of a fixed list is an input of its own, a field is
/// one, and a dictionary is one that wakes nothing, whose entry the engine follows.
#[test]
fn a_child_of_an_input_is_followed() {
    let (text, said) = module(
        "module m
fn nth(i: i64, xs: list<i64, 2>) -> ref i64 { when modified(i) { return xs[i] } }
fn second(xs: tuple<str, i64>) -> ref i64 { when { return xs[1] } }
fn entry(key: str, book: dict<str, i64>) -> ref i64 { when modified(key) { return book[key] } }
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "(i, xs, xs[0], xs[1],)",
            "::hgl_engine::composite::place_of(2, ",
            "self._follows = 1 + temp3 as i64;",
            "match temp3 { 0 => follows_0.get(), 1 => follows_1.get(), _ => unreachable!() }",
            "(xs, xs.rest.first,)",
            "::hgl_engine::Keyed<::hgl_engine::types::Str, i64>,);",
            "(key, book, book,)",
            "temp0.name(follows_0.at(temp3));",
        ],
    );
}

/// TIME-9, FN-16. A timer is another cause that runs the handlers.
#[test]
fn a_timer_runs_the_handlers_too() {
    let (text, said) = module(
        "module m
fn later(x: i64) -> ref i64 {
    inject alarm
    start { schedule(alarm, 1us) }
    when scheduled() { return x }
}
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &["if !(_input_woke || _timer_woke) { return Ok(()); }"],
    );
}

/// Each form that is not written is named where it stands.
#[test]
fn the_other_references_are_named() {
    let (_, said) = module(
        "module m
fn lists(go: bool, ref xs: list<i64, 2>) -> ref list<i64, 2> { when modified(go) { return xs } }
fn sets(go: bool, xs: set<i64>) -> ref set<i64> { when modified(go) { return xs } }
fn texts(go: bool, ref x: str?) -> ref str? { when modified(go) { return x } }
fn grows(i: i64, xs: list<i64>) -> ref i64 { when modified(i) { return xs[i] } }
fn many(i: i64, xs: list<i64, 11>) -> ref i64 { when modified(i) { return xs[i] } }
fn switched(on: bool, x: i64) -> ref i64 {
    when modified(on) {
        passivate(x)
        return x
    }
}
fn widened(ref x: i64) -> ref i64? { when { return x } }
",
    );
    assert_eq!(
        said,
        [
            "2: the `ref` input `xs` of the type `list<i64, 2>`",
            "3: a `ref` result of the type `set<i64>`",
            "4: the `ref` input `x` of the type `str?`",
            "5: a designation of a position of a list that grows",
            "6: a node with more than twelve inputs, those that it designates counted again",
            "10: a designated input beside one that is switched",
            "13: a designation of an endpoint of another type",
        ]
    );
}

/// EXPR-7, ERR-17.3. An index outside the list fails at the line of the index.
#[test]
fn an_index_fails_where_it_is_written() {
    let (text, said) = module(
        "module m
fn nth(i: i64, xs: list<i64, 2>) -> ref i64 {
    when modified(i) {
        return xs[
            i
        ]
    }
}
",
    );
    assert_eq!(said, [""; 0]);
    holds(&text, &["\"value.index_out_of_range\", crate::at(5)"]);
}

/// TIME-10, CTRL-13, ERR-8. The engine copies the value of what leads to another endpoint in
/// turn and leaves a branch, a member or a captured part. So no `ref` input takes that, through
/// whatever graphs it comes. An ordinary reader takes it, also from a `capture` (ERR-8.5).
#[test]
fn a_reference_that_left_a_graph_is_refused() {
    let (_, said) = module(
        "module m
fn noticed(ref x: i64) -> bool { when modified(x) { return valid(x) } }
fn offer(on: bool, price: i64) -> ref i64 { when modified(on) { return price } }
fn same(x: i64) -> i64 => x
fn quote(on: bool, a: i64, b: i64) -> i64 => if on { a } else { b }
fn early(on: bool, a: i64, b: i64) -> i64 {
    if on { return a }
    return b
}
fn passes(x: i64) -> bool => noticed(x)
fn members(d: dict<str, bool>, a: i64) -> dict<str, i64> => map(fn(on: bool) => offer(on, a), d)
fn direct(on: bool, a: i64, b: i64) -> bool => noticed(if on { a } else { b })
fn called(on: bool, a: i64, b: i64) -> bool => noticed(same(quote(on, a, b)))
fn through(on: bool, a: i64, b: i64) -> bool => passes(quote(on, a, b))
fn returned(on: bool, a: i64, b: i64) -> bool => noticed(early(on, a, b))
fn followed(on: bool, a: i64, b: i64) -> i64 => offer(on, quote(on, a, b))
fn entry(d: dict<str, bool>, a: i64) -> bool => noticed(members(d, a)[\"x\"])
fn captured(on: bool, a: i64) -> i64 {
    let seen = capture(offer, on, a)
    return seen.value
}
fn kept(on: bool, a: i64) -> bool => noticed(offer(on, same(a)))
fn inside(on: bool, a: i64) -> bool => if on { noticed(offer(on, a)) } else { on }
fn ordinary(on: bool, a: i64, b: i64) -> i64 => same(quote(on, offer(on, a), b))
",
    );
    let selected = "a `ref` input that is given what an `if` or a `switch` gives";
    let mut expected: Vec<_> = (12..17).map(|line| format!("{line}: {selected}")).collect();
    expected.push("17: a `ref` input that is given what a `map` makes of a reference".to_owned());
    assert_eq!(said, expected);
}

/// RED-2, ERR-7, TYPE-14. The same of a `reduce`, of the value of a `capture`, and of a
/// connection that a node of the engine gives on as another type.
#[test]
fn each_boundary_has_its_own_refusal() {
    let (_, said) = module(
        "module m
fn noticed(ref x: i64) -> bool { when modified(x) { return valid(x) } }
fn asked(ref x: i64?) -> bool { when modified(x) { return valid(x) } }
fn same(x: i64) -> i64 => x
fn folded(d: dict<str, i64>) -> bool => noticed(reduce(add_, d))
fn listed(xs: list<i64, 3>) -> bool => noticed(reduce(add_, xs))
fn captured(a: i64) -> bool {
    let seen = capture(same, a)
    return noticed(seen.value)
}
fn widened(a: i64) -> bool => asked(a)
fn offer(on: bool, price: i64) -> ref i64 { when modified(on) { return price } }
fn offered(on: bool, a: i64) -> bool {
    let seen = capture(offer, on, a)
    return noticed(seen.value)
}
",
    );
    assert_eq!(
        said,
        [
            "5: a `ref` input that is given what a `reduce` gives, or a side of its step",
            "6: a `ref` input that is given what a `reduce` gives, or a side of its step",
            "9: a `ref` input that is given the value of a `capture`",
            "11: a `ref` input that is given another form of a reference",
            "15: a `ref` input that is given the value of a `capture`",
        ]
    );
}

/// ERR-8.5. A `capture` of a reference goes on with what that leads to, also from a branch and
/// from another part. A `map` and a `reduce` do not say what it was (#5501), so a `capture`
/// takes no reference from behind one, also where a caller gives it.
#[test]
fn a_capture_takes_a_reference_that_it_can_follow() {
    let (_, said) = module(
        "module m
fn offer(on: bool, price: i64) -> ref i64 { when modified(on) { return price } }
fn branch(on: bool, a: i64) -> i64 => if on { offer(on, a) } else { a }
fn inner(on: bool, a: i64) -> i64 => capture(offer, on, a).value
fn members(d: dict<str, bool>, a: i64) -> dict<str, i64> => map(fn(on: bool) => offer(on, a), d)
fn total(on: bool, a: i64) -> i64 => reduce(add_, [offer(on, a), a])
fn summed(x: i64, a: i64) -> i64 => reduce(add_, [x, a])
fn of_branch(on: bool, a: i64) -> i64 => capture(branch, on, a).value
fn of_part(on: bool, a: i64) -> i64 => capture(inner, on, a).value
fn of_members(d: dict<str, bool>, a: i64) -> dict<str, i64> => capture(members, d, a).value
fn of_total(on: bool, a: i64) -> i64 => capture(total, on, a).value
fn of_sum(x: i64, a: i64) -> i64 => capture(summed, x, a).value
fn given(on: bool, a: i64) -> i64 => of_sum(offer(on, a), a)
",
    );
    let kept =
        "a `capture` of what a `map` or a `reduce` makes of a reference, or of another form of one";
    assert_eq!(said, [10, 11, 13].map(|line| format!("{line}: {kept}")));
}

/// MAP-7, RED-9, FN-14. What is done at a position of a fixed list is wired where the `map` or
/// the `reduce` is, with what it captures there.
#[test]
fn a_captured_selection_is_refused_at_a_position() {
    let (_, said) = module(
        "module m
fn live(ref q: i64, x: i64) -> bool { when modified(x) && valid(x) { return valid(q) } }
fn weighed(ref q: i64, l: i64, r: i64) -> i64 { when { return if valid(q) { l + r } else { l } } }
fn mapped(on: bool, a: i64, b: i64, xs: list<i64, 2>) -> list<bool, 2> {
    let t = if on { a } else { b }
    return map(fn(x: i64) => live(t, x), xs)
}
fn folded(on: bool, a: i64, b: i64, xs: list<i64, 2>) -> i64 {
    let t = if on { a } else { b }
    return reduce(fn(l: i64, r: i64) -> i64 => weighed(t, l, r), xs, 0)
}
fn direct(a: i64, xs: list<i64, 2>) -> list<bool, 2> => map(fn(x: i64) => live(a, x), xs)
",
    );
    let selected = "a `ref` input that is given what an `if` or a `switch` gives";
    assert_eq!(said, [format!("6: {selected}"), format!("10: {selected}")]);
}

/// ERR-7, TIME-10. A live key moves the designation, whatever dictionary it is in. The value of
/// the `capture` is an ordinary connection, which an ordinary reader takes.
#[test]
fn an_entry_that_left_a_capture_is_no_reference() {
    let (_, said) = module(
        "module m
fn noticed(ref x: i64) -> bool { when modified(x) { return valid(x) } }
fn table(x: i64) -> dict<str, i64> { when { return {\"a\": x} } }
fn entry(x: i64, key: str) -> i64 => table(x)[key]
fn followed(x: i64, key: str) -> bool {
    let seen = capture(entry, x, key)
    return noticed(seen.value)
}
fn inside(x: i64, key: str) -> bool => noticed(entry(x, key))
fn ordinary(x: i64, key: str) -> i64 {
    let seen = capture(entry, x, key)
    return seen.value
}
",
    );
    assert_eq!(
        said,
        ["7: a `ref` input that is given the value of a `capture`"]
    );
}

/// ERR-8.3. A designation starts a new part where a `ref` parameter takes the argument, also
/// through a graph. An ordinary input that a node in the part designates starts one by its value.
#[test]
fn a_capture_gives_no_argument_to_a_reference() {
    let (_, said) = module(
        "module m
fn noticed(ref x: i64) -> bool { when modified(x) { return valid(x) } }
fn offer(on: bool, price: i64) -> ref i64 { when modified(on) { return price } }
fn passes(x: i64) -> bool => noticed(x)
fn offers(on: bool, x: i64) -> bool => noticed(offer(on, x))
fn through(on: bool, a: i64) -> bool {
    let seen = capture(passes, offer(on, a))
    return seen.value
}
fn plain(a: i64) -> bool {
    let seen = capture(passes, a)
    return seen.value
}
fn ordinary(on: bool, a: i64) -> bool {
    let seen = capture(offers, on, a)
    return seen.value
}
",
    );
    let referred = "a `capture` that gives a connection to a `ref` parameter";
    assert_eq!(said, [format!("7: {referred}"), format!("11: {referred}")]);
}

/// CTRL-13, RED-2. Graphs that call each other and lose a reference for two reasons settle on
/// one of them. The reasons once took turns for ever (#5965).
/// The target writes no ordinary `if` in a graph yet, which it says beside that.
#[test]
fn graphs_that_call_each_other_settle_on_one_reason() {
    let (_, said) = module(
        "module m
fn sees(ref x: i64) -> i64 {
    state count: i64 = 0
    when valid([]) {
        count += 1
        return if valid(x) { count } else { -count }
    }
}
fn pick(on: bool) -> i64 => if on { 1 } else { 2 }
fn a(on: bool, d: dict<str, i64>, const n: i64) -> i64 {
    if n > 0 { return b(on, d, n - 1) }
    return pick(on)
}
fn b(on: bool, d: dict<str, i64>, const n: i64) -> i64 {
    if n > 0 { return c(on, d, n - 1) }
    return reduce(add_, d)
}
fn c(on: bool, d: dict<str, i64>, const n: i64) -> i64 => a(on, d, n)
fn all(on: bool, d: dict<str, i64>) -> i64 => sees(a(on, d, 1))
",
    );
    let reduced = "a `ref` input that is given what a `reduce` gives, or a side of its step";
    let chosen = "an `if` in a graph";
    assert_eq!(
        said,
        [
            format!("11: {chosen}"),
            format!("15: {chosen}"),
            format!("19: {reduced}"),
        ]
    );
}

/// MAP-5, MAP-8, TIME-10, END-10. A scalar split entry tracks entry presence (`NamedLink::Split`)
/// so a `ref` reader and an ordinary followed input work on explicit `keys`, outer joins and
/// non-first left joins (#5989, #6050). A composite split entry goes through `OwnLeaf` and is
/// still refused, and sampling a missing-capable scalar split into a `ref` result is refused so
/// it cannot survive removal.
#[test]
fn an_entry_that_a_member_can_lack_is_no_reference() {
    let (_, said) = module(
        "module m
struct Quote {
    bid: i64
    ask: i64
}
fn designations(ref data: i64) -> i64 {
    state count: i64 = 0
    when modified(data) && valid([]) {
        count += 1
        return count
    }
}
fn both(ref left: i64, right: i64) -> i64 { when modified(left) { return 1 } }
fn other(left: i64, ref right: i64) -> i64 { when modified(right) { return 1 } }
fn offers(on: bool, price: i64) -> ref i64 { when modified(on) { return price } }
fn wrap_offers(on: bool, price: i64) -> i64 => offers(on, price)
fn count_and_offer(ref data: i64, price: i64) -> ref i64 { when modified(data) { return price } }
fn saved(take: bool, ref x: i64) -> ref i64 { when modified(take) { return x } }
fn by_keys(ks: set<i64>, items: dict<i64, i64>) -> dict<i64, i64> => map{keys: ks}(designations, items)
fn own(items: dict<i64, i64>) -> dict<i64, i64> => map(designations, items)
fn inner(a: dict<i64, i64>, b: dict<i64, i64>) -> dict<i64, i64> => map{join: .inner}(other, a, b)
fn outer(a: dict<i64, i64>, b: dict<i64, i64>) -> dict<i64, i64> => map{join: .outer}(both, a, b)
fn first(a: dict<i64, i64>, b: dict<i64, i64>) -> dict<i64, i64> => map{join: .left}(both, a, b)
fn second(a: dict<i64, i64>, b: dict<i64, i64>) -> dict<i64, i64> => map{join: .left}(other, a, b)
fn followed(a: dict<i64, bool>, b: dict<i64, i64>) -> dict<i64, i64> => map{join: .left}(offers, a, b)
fn counted_not_sampled(ks: set<i64>, items: dict<i64, i64>, fixed: i64) -> dict<i64, i64> => map{keys: ks}(fn(x: i64) => count_and_offer(x, fixed), items)
fn composite_missing(ks: set<i64>, quotes: dict<i64, Quote>) -> dict<i64, i64> => map{keys: ks}(fn(q: Quote) => designations(q.bid), quotes)
fn sampled_missing(ks: set<i64>, take: bool, items: dict<i64, i64>) -> dict<i64, i64> => map{keys: ks}(fn(x: i64) => saved(take, x), items)
fn sampled_followed(a: dict<i64, bool>, b: dict<i64, i64>) -> dict<i64, i64> => map{join: .left}(fn(on: bool, price: i64) => saved(on, offers(on, price)), a, b)
fn sampled_wrapped(a: dict<i64, bool>, b: dict<i64, i64>) -> dict<i64, i64> => map{join: .left}(fn(on: bool, price: i64) => saved(on, wrap_offers(on, price)), a, b)
",
    );
    let missing = "a `ref` input that is given an entry that a member of a `map` can lack";
    let sampled = "a `ref` result that samples an entry that a member of a `map` can lack";
    assert_eq!(
        said,
        [
            format!("27: {missing}"),
            format!("28: {sampled}"),
            format!("29: {sampled}"),
            format!("30: {sampled}"),
        ]
    );
}

/// FN-16, END-10, TYPE-5. Each scalar or nullable leaf of a composite entry selected by key
/// (`book[k].bid`) keeps its entry reference (`Wiring::select_leaf`), and independent fields of
/// structs, tuples and fixed lists do not taint one another (#6048, #5989, #6050).
#[test]
fn a_part_of_a_selected_entry_is_no_reference() {
    let (_, said) = module(
        "module m
struct Quote {
    bid: i64
    ask: i64
}
fn follow(x: i64) -> i64 { when { return x } }
fn saved(take: bool, ref x: i64) -> ref i64 { when modified(take) { return x } }
fn offer(take: bool, x: i64) -> ref i64 { when modified(take) { return x } }
fn field_offer(take: bool, quote: Quote) -> ref i64 { when modified(take) { return quote.bid } }
fn first_bid(take: bool, k: str, book: dict<str, Quote>) -> i64 => follow(saved(take, book[k].bid))
fn offered(take: bool, k: str, book: dict<str, Quote>) -> i64 => follow(offer(take, book[k].bid))
fn bid(take: bool, quote: Quote) -> i64 => follow(saved(take, quote.bid))
fn through(take: bool, k: str, book: dict<str, Quote>) -> i64 => bid(take, book[k])
fn scalar(take: bool, k: str, book: dict<str, i64>) -> i64 => follow(saved(take, book[k]))
fn ordinary(k: str, book: dict<str, Quote>) -> i64 => follow(book[k].bid)
fn sibling_selected(take: bool, price: i64, k: str, book: dict<str, Quote>) -> i64 => bid(take, Quote(bid: price, ask: book[k].ask))
fn sibling_branch(take: bool, on: bool, price: i64, a: i64, b: i64) -> i64 => bid(take, Quote(bid: price, ask: if on { a } else { b }))
fn sibling_reduce(take: bool, price: i64, d: dict<str, i64>) -> i64 => bid(take, Quote(bid: price, ask: reduce(add_, d)))
fn sibling_node_field(take: bool, on: bool, price: i64, a: i64, b: i64) -> i64 => follow(field_offer(take, Quote(bid: price, ask: if on { a } else { b })))
fn bad_field_direct(take: bool, on: bool, price: i64, a: i64, b: i64) -> i64 => bid(take, Quote(bid: if on { a } else { b }, ask: price))
fn bad_node_field(take: bool, on: bool, price: i64, a: i64, b: i64) -> i64 => follow(field_offer(take, Quote(bid: if on { a } else { b }, ask: price)))
fn tuple_sibling(take: bool, on: bool, price: i64, a: i64, b: i64) -> i64 {
    let pair: tuple<i64, i64> = (price, if on { a } else { b })
    return follow(saved(take, pair[0]))
}
fn list_sibling(take: bool, on: bool, price: i64, a: i64, b: i64) -> i64 {
    let xs: list<i64, 2> = [price, if on { a } else { b }]
    return follow(saved(take, xs[0]))
}
fn map_bids(take: bool, xs: list<Quote, 2>) -> list<i64, 2> => map(fn(q: Quote) => follow(saved(take, q.bid)), xs)
fn map_bids_second_bad(take: bool, on: bool, price: i64, a: i64, b: i64) -> list<i64, 2> =>
    map_bids(take, [Quote(bid: price, ask: price), Quote(bid: if on { a } else { b }, ask: price)])
fn map_bids_ask_bad(take: bool, on: bool, price: i64, a: i64, b: i64) -> list<i64, 2> =>
    map_bids(take, [Quote(bid: price, ask: if on { a } else { b }), Quote(bid: price, ask: price)])
fn map_pairs_bad_second(take: bool, on: bool, xs: list<i64, 2>, a: i64, b: i64) -> i64 {
    let pairs: list<tuple<i64, i64>, 2> = map(fn(x: i64) => (x, if on { a } else { b }), xs)
    return follow(saved(take, pairs[0][1]))
}
fn map_pairs_good_first(take: bool, on: bool, xs: list<i64, 2>, a: i64, b: i64) -> i64 {
    let pairs: list<tuple<i64, i64>, 2> = map(fn(x: i64) => (x, if on { a } else { b }), xs)
    return follow(saved(take, pairs[0][0]))
}
fn loop_bids(take: bool, xs: list<Quote, 2>) -> i64 {
    var last = follow(saved(take, xs[0].bid))
    for q in xs { last = follow(saved(take, q.bid)) }
    return last
}
fn loop_bids_second_bad(take: bool, on: bool, price: i64, a: i64, b: i64) -> i64 =>
    loop_bids(take, [Quote(bid: price, ask: price), Quote(bid: if on { a } else { b }, ask: price)])
fn nonliteral_bid(take: bool, xs: list<Quote, 2>, const i: i64) -> i64 => follow(saved(take, xs[i].bid))
fn nonliteral_second_bad(take: bool, on: bool, price: i64, a: i64, b: i64) -> i64 =>
    nonliteral_bid(take, [Quote(bid: price, ask: price), Quote(bid: if on { a } else { b }, ask: price)], 1)
fn nonliteral_ask_bad(take: bool, on: bool, price: i64, a: i64, b: i64) -> i64 =>
    nonliteral_bid(take, [Quote(bid: price, ask: if on { a } else { b }), Quote(bid: price, ask: price)], 0)
",
    );
    let selected = "a `ref` input that is given what an `if` or a `switch` gives";
    assert_eq!(
        said,
        [20, 21, 32, 37, 49, 52].map(|line| format!("{line}: {selected}"))
    );
}

/// MAP-7, CTRL-13, CTRL-15, TYPE-5 (#6050): position-level tracking via `PathStep::Any` and
/// `Carried::of_elements` works past 64 elements (here 65 `Quote`s, fitting the 1024-leaf
/// limit) for `map`, `for`, and nonliteral indexing, and nested 64-position maps settle in a
/// single child walk rather than `64^5`.
#[test]
fn wide_fixed_lists_preserve_position_level_and_settle_quickly() {
    let clean = "Quote(bid: price, ask: price)";
    let bad_bid = "Quote(bid: if on { a } else { b }, ask: price)";
    let bad_ask = "Quote(bid: price, ask: if on { a } else { b })";
    let rest = vec![clean; 63].join(", ");
    let list_bad_bid = format!("[{clean}, {bad_bid}, {rest}]");
    let list_bad_ask = format!("[{clean}, {bad_ask}, {rest}]");
    let source = format!(
        "module m
struct Quote {{
    bid: i64
    ask: i64
}}
fn follow(x: i64) -> i64 {{ when {{ return x }} }}
fn saved(take: bool, ref x: i64) -> ref i64 {{ when modified(take) {{ return x }} }}
fn map_bids_65(take: bool, xs: list<Quote, 65>) -> list<i64, 65> => map(fn(q: Quote) => follow(saved(take, q.bid)), xs)
fn map_65_second_bad(take: bool, on: bool, price: i64, a: i64, b: i64) -> list<i64, 65> =>
    map_bids_65(take, {list_bad_bid})
fn map_65_ask_ok(take: bool, on: bool, price: i64, a: i64, b: i64) -> list<i64, 65> =>
    map_bids_65(take, {list_bad_ask})
fn loop_bids_65(take: bool, xs: list<Quote, 65>) -> i64 {{
    var last = follow(saved(take, xs[0].bid))
    for q in xs {{ last = follow(saved(take, q.bid)) }}
    return last
}}
fn loop_65_second_bad(take: bool, on: bool, price: i64, a: i64, b: i64) -> i64 =>
    loop_bids_65(take, {list_bad_bid})
fn nonliteral_65(take: bool, xs: list<Quote, 65>, const i: i64) -> i64 => follow(saved(take, xs[i].bid))
fn nonliteral_65_second_bad(take: bool, on: bool, price: i64, a: i64, b: i64) -> i64 =>
    nonliteral_65(take, {list_bad_bid}, 1)
fn nonliteral_65_ask_ok(take: bool, on: bool, price: i64, a: i64, b: i64) -> i64 =>
    nonliteral_65(take, {list_bad_ask}, 0)
fn map_identity_first_ok(take: bool, on: bool, price: i64, a: i64, b: i64) -> i64 {{
    let ys: list<i64, 2> = map(fn(x: i64) => x, [price, if on {{ a }} else {{ b }}])
    return follow(saved(take, ys[0]))
}}
fn map_identity_second_bad(take: bool, on: bool, price: i64, a: i64, b: i64) -> i64 {{
    let ys: list<i64, 2> = map(fn(x: i64) => x, [price, if on {{ a }} else {{ b }}])
    return follow(saved(take, ys[1]))
}}
fn nested_64(xs: list<i64, 64>) -> i64 =>
    map(fn(x1: i64) =>
        map(fn(x2: i64) =>
            map(fn(x3: i64) =>
                map(fn(x4: i64) =>
                    map(fn(x5: i64) => x5, xs)[0],
                xs)[0],
            xs)[0],
        xs)[0],
    xs)[0]
"
    );
    let (_, said) = module(&source);
    let selected = "a `ref` input that is given what an `if` or a `switch` gives";
    assert_eq!(
        said,
        [10, 19, 22, 31].map(|line| format!("{line}: {selected}"))
    );
}

/// FN-16c, CTRL-13 (#6050): wrapping a struct past [`MAX_DEPTH`] (9 levels) and unwrapping it
/// in a helper graph keeps flattened dependencies as whole-subtree checks (`PathStep::All`) so
/// later projections cannot narrow them to a clean sibling field.
#[test]
fn depth_truncation_keeps_whole_subtree_check_across_graph_call() {
    let (_, said) = module(
        "module m
struct Quote {
    bid: i64
    ask: i64
}
struct S1 { inner: Quote }
struct S2 { inner: S1 }
struct S3 { inner: S2 }
struct S4 { inner: S3 }
struct S5 { inner: S4 }
struct S6 { inner: S5 }
struct S7 { inner: S6 }
struct S8 { inner: S7 }
struct S9 { inner: S8 }
fn follow(x: i64) -> i64 { when { return x } }
fn saved(take: bool, ref x: i64) -> ref i64 { when modified(take) { return x } }
fn deep_ask(take: bool, q: Quote) -> i64 {
    let s9 = S9(inner: S8(inner: S7(inner: S6(inner: S5(inner: S4(inner: S3(inner: S2(inner: S1(inner: q)))))))))
    return follow(saved(take, s9.inner.inner.inner.inner.inner.inner.inner.inner.inner.ask))
}
fn caller_bad_ask(take: bool, on: bool, price: i64, a: i64, b: i64) -> i64 =>
    deep_ask(take, Quote(bid: price, ask: if on { a } else { b }))
",
    );
    let selected = "a `ref` input that is given what an `if` or a `switch` gives";
    assert_eq!(said, [format!("22: {selected}")]);
}

/// TYPE-3, FN-16c, CTRL-13 (#6050): struct fields are keyed by name so multiple inheritance
/// aligns the second parent's field (`Ask.ask`) with the subtype's field (`Quote.ask`) rather
/// than colliding with `Quote`'s slot 0 (`bid`), both in graph helpers and in node designations.
#[test]
fn multiple_inheritance_keys_struct_fields_by_name() {
    let (_, said) = module(
        "module m
abstract struct Bid { bid: i64 }
abstract struct Ask { ask: i64 }
struct Quote : Bid, Ask {}
fn follow(x: i64) -> i64 { when { return x } }
fn saved(take: bool, ref x: i64) -> ref i64 { when modified(take) { return x } }
fn ask_of(take: bool, q: Ask) -> i64 => follow(saved(take, q.ask))
fn ask_offer(take: bool, q: Quote) -> ref i64 { when modified(take) { return q.ask } }
fn bad_second_parent(take: bool, on: bool, price: i64, a: i64, b: i64) -> i64 =>
    ask_of(take, Quote(bid: price, ask: if on { a } else { b }))
fn ok_first_parent_branched(take: bool, on: bool, price: i64, a: i64, b: i64) -> i64 =>
    ask_of(take, Quote(bid: if on { a } else { b }, ask: price))
fn bad_node_second_parent(take: bool, on: bool, price: i64, a: i64, b: i64) -> i64 =>
    follow(ask_offer(take, Quote(bid: price, ask: if on { a } else { b })))
fn ok_node_first_parent_branched(take: bool, on: bool, price: i64, a: i64, b: i64) -> i64 =>
    follow(ask_offer(take, Quote(bid: if on { a } else { b }, ask: price)))
",
    );
    let selected = "a `ref` input that is given what an `if` or a `switch` gives";
    assert_eq!(said, [10, 14].map(|line| format!("{line}: {selected}")));
}
