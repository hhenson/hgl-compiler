//! FN-20's `expect` lines as guards as the program runs, on the C++
//! SDK (hgl-compiler#1332): FN-20's table of observations that are a
//! result as the program runs, each with a parameter where the
//! specification's call gives a constant, which hgl-compiler#1333 makes a
//! rejection where the call is compiled.

use super::{hgl_in, scratch, sdk_named, text, write};

/// The cases. `rounded`, `clipped`, `floored` and `stepped` are FN-20's
/// own. `sized`'s `allowed` is a value function of HGL here, not a
/// native one, which `providers.rs` tests: the guard is the same. `same`
/// is a generic
/// callee of a condition, whose instance the condition asks for.
/// `ordered` has two lines of two codes, the second of which would
/// divide by zero were it evaluated. `checked` and `divided` give a
/// `result<i64, error>`: a contextual failure in a condition is their
/// `err` (ERR-5), and an execution failure stays one. `floored_by`'s
/// condition passes a callback with a capture (FN-14, FN-17); `copied`'s
/// block keeps a copy (EXPR-3); `priced` reads a struct whose child is
/// valid and not all valid (core's LIFT-11). `counted` is a source, `spread`
/// reads a struct input, and `built` is a graph.
const SOURCE: &str = r#"module audit.expect_guards

errors { "order.floor", "order.price", "order.lot" }

const fn rounded{places: i64 = 2}(value: f64) -> f64
    expect places >= 0 raises "numeric.out_of_range"
    expect places <= 15 raises "numeric.out_of_range"
{
    return value
}

fn clipped(price: f64, floor: f64, const scale: f64 = 1.0) -> f64
    expect scale > 0.0 raises "numeric.out_of_range"
    expect floor >= 0.0 raises "order.floor"
    expect price >= 0.0 raises "order.price"
{
    when modified(price) {
        if price < floor { return floor * scale }
        return price * scale
    }
}

fn floored(price: f64, floor: f64?) -> f64
    expect floor != null raises "order.floor"
{
    when modified(price) && valid(price) { return price }
}

const fn stepped(step: i64) -> result<i64, error>
    expect step > 0 raises "numeric.out_of_range"
{
    return ok(step)
}

const fn allowed(lot: i64) -> bool => lot % 2 == 0

const fn same<T>(value: T) -> T => value

const fn sized(lot: i64) -> i64
    expect same(lot) > 0 raises "numeric.out_of_range"
    expect allowed(lot) raises "order.lot"
{
    return lot
}

const fn ordered(x: i64) -> i64
    expect x > 0 raises "order.price"
    expect 10 // x > 0 raises "order.floor"
=> x

fn halved(price: i64) -> i64
    expect {
        let half = price // 2
        half > 0
    } raises "order.price"
{
    when modified(price) { return price }
}

fn counted(const limit: i64) -> i64
    expect limit > 0 raises "numeric.out_of_range"
{
    yield 1us: limit
}

struct Quote {
    bid: f64
    ask: f64
}

fn spread(quote: Quote) -> f64
    expect quote.ask >= quote.bid raises "order.price"
{
    when modified(quote) && all_valid(quote) { return quote.ask - quote.bid }
}

fn built(price: f64, const n: f64) -> f64
    expect n > 0.0 raises "numeric.out_of_range"
=> price * n

const fn round_n(x: f64, n: i64) -> f64 => rounded{places: n}(x)
fn lifted_round(x: f64, const n: i64) -> f64 => rounded{places: n}(x)
fn clipped_by(price: f64, floor: f64, const n: f64) -> f64 => clipped(price, floor, scale: n)
fn floored_alone(price: f64) -> f64 => floored(price)
fn counted_by(const n: i64) -> i64 => counted(limit: n)
fn built_by(price: f64, const n: f64) -> f64 => built(price, n)
fn built_when(open: bool, x: f64, const n: f64) -> f64 {
    if open { return built(x, n) }
    return x
}
const fn is_stepped_err(n: i64) -> bool => is_err(stepped(n))
const fn step_message(n: i64) -> str {
    let r = stepped(n)
    if is_err(r) { return r.error.message }
    return ""
}
const fn forced(n: i64) -> i64 {
    let s: i64 = stepped(n)
    return s
}
const fn sized_of(n: i64) -> i64 => sized(n)
const fn ordered_of(n: i64) -> i64 => ordered(n)

test a_value_function_checks_each_call {
    assert round_n(1.5, 2) == 1.5
    assert raises("numeric.out_of_range") { round_n(1.5, -1) }
    assert raises("numeric.out_of_range") { round_n(1.5, 16) }
}

test a_lifted_value_function_checks_each_evaluation {
    assert eval lifted_round(x: [1.0, 2.0], n: 2) == [1.0, 2.0]
    assert raises("numeric.out_of_range") { eval lifted_round(x: [1.0], n: -1) }
}

test a_node_checks_a_configuration_line_as_it_starts {
    assert raises("numeric.out_of_range") { eval clipped_by(price: [1.0], floor: [0.5], n: 0.0) }
    assert eval clipped_by(price: [1.0], floor: [0.5], n: 2.0) == [2.0]
}

test an_input_line_is_passed_over_while_its_input_is_not_valid {
    assert eval clipped_by(price: [1.0, 2.0, 3.0], floor: [_, _, 0.5], n: 1.0) == [_, _, 3.0]
}

test an_input_line_is_checked_where_the_handler_does_not_run {
    assert raises("order.price") { eval clipped_by(price: [-2.0], floor: [_, 1.0], n: 1.0) }
}

test a_line_is_checked_before_the_first_when {
    assert raises("order.floor") { eval clipped_by(price: [_, 1.0], floor: [-1.0], n: 1.0) }
}

test a_line_is_checked_only_when_the_node_is_woken {
    assert eval clipped_by(price: [1.0, _], floor: [0.5, -1.0], n: 1.0) == [1.0]
    assert raises("order.floor") { eval clipped_by(price: [1.0, _, 2.0], floor: [0.5, -1.0], n: 1.0) }
}

test an_input_left_out_is_never_valid {
    assert eval floored_alone(price: [1.0, 2.0]) == [1.0, 2.0]
}

test a_result_function_gives_the_error {
    assert is_stepped_err(0)
    assert !is_stepped_err(2)
    assert step_message(0) == "expect step > 0"
    assert raises("numeric.out_of_range") { forced(0) }
    assert forced(3) == 3
}

test a_condition_may_call_a_value_function {
    assert sized_of(4) == 4
    assert raises("numeric.out_of_range") { sized_of(0) }
    assert raises("order.lot") { sized_of(5) }
}

test only_the_first_false_line_raises {
    assert ordered_of(3) == 3
    assert raises("order.price") { ordered_of(0) }
}

test a_condition_binds_its_own_locals {
    assert eval halved(price: [4]) == [4]
    assert raises("order.price") { eval halved(price: [4, 1]) }
}

const fn checked(r: result<bool, error>) -> result<i64, error>
    expect r raises "order.price"
=> ok(1)

const fn give(ok_: bool, fails: bool) -> result<bool, error> {
    if fails { return err(error(message: "given", code: "numeric.division_by_zero")) }
    return ok(ok_)
}
const fn outcome(ok_: bool, fails: bool) -> str {
    let r = checked(give(ok_, fails))
    if is_ok(r) { return "ok" }
    let code = r.error.code
    if code == null { return "uncoded" }
    return code
}

const fn divided(n: i64) -> result<i64, error>
    expect 10 // n > 0 raises "order.price"
=> ok(n)
const fn divided_of(n: i64) -> bool => is_ok(divided(n))

test a_result_condition_returns_its_own_err {
    assert outcome(true, false) == "ok"
    assert outcome(false, false) == "order.price"
    assert outcome(true, true) == "numeric.division_by_zero"
    assert divided_of(2)
    assert raises("numeric.division_by_zero") { divided_of(0) }
}

const fn apply(f: const fn(i64) -> bool, x: i64) -> bool => f(x)
const fn floored_by(x: i64, floor: i64) -> i64
    expect apply(fn(y) => y > floor, x) raises "numeric.out_of_range"
=> x
const fn floored_of(x: i64, floor: i64) -> i64 => floored_by(x, floor)

test a_callback_capture_is_an_argument {
    assert floored_of(3, 1) == 3
    assert raises("numeric.out_of_range") { floored_of(1, 3) }
}

const fn copied(n: i64) -> i64
    expect {
        var xs: list<i64> = [n]
        let before = xs
        xs[0] = 9
        before[0] == n
    } raises "order.price"
=> n
const fn copied_of(n: i64) -> i64 => copied(n)

test a_condition_follows_the_copy_rule {
    assert copied_of(1) == 1
}

struct Inner {
    bid: f64
    ask: f64
}
struct Outer {
    price: f64
    inner: Inner
}

fn write_outer(step: i64) -> Outer {
    when {
        if step == 0 { return delta<Outer>(price: -1.0, inner: delta<Inner>(bid: 1.0)) }
        return delta<Outer>(price: 2.0, inner: delta<Inner>(ask: 3.0))
    }
}

fn priced(outer: Outer) -> f64
    expect outer.price >= 0.0 raises "order.price"
{
    when modified(outer) && valid(outer.price) { return outer.price }
}

fn nested_price(step: i64) -> f64 => priced(write_outer(step))

test a_nested_struct_holds_the_line_back {
    assert eval nested_price(step: [0, 1]) == [-1.0, 2.0]
}

fn write_list(step: i64) -> list<i64> {
    when {
        if step == 0 { return delta<list<i64>>(size_modified: 2, updated: [1: 7]) }
        return delta<list<i64>>(size_modified: 2, updated: [0: 5, 1: 7])
    }
}

fn second(xs: list<i64>) -> i64
    expect xs[0] >= 0 raises "order.price"
{
    when modified(xs) && valid(xs[1]) { return xs[1] }
}

fn unset_second(step: i64) -> i64 => second(write_list(step))

test an_unset_position_is_read_by_the_line {
    assert raises("value.unset_read") { eval unset_second(step: [0]) }
    assert eval unset_second(step: [1]) == [7]
}

fn sibling(xs: list<i64>) -> i64
    expect xs[1] >= 0 raises "order.price"
{
    when modified(xs) && valid(xs[1]) { return xs[1] }
}

fn unset_sibling(step: i64) -> i64 => sibling(write_list(step))

test an_unset_sibling_fails_the_line {
    assert raises("value.unset_read") { eval unset_sibling(step: [0]) }
    assert eval unset_sibling(step: [1]) == [7]
}

fn write_prices(step: i64) -> list<f64> {
    when {
        if step == 0 { return delta<list<f64>>(size_modified: 2, updated: [1: 7.0]) }
        return delta<list<f64>>(size_modified: 2, updated: [0: 1.0, 1: 7.0])
    }
}

fn unpriced(xs: list<f64>) -> f64
    expect xs[0] != xs[0] raises "order.price"
{
    when modified(xs) && valid(xs[1]) { return xs[1] }
}

fn unpriced_of(step: i64) -> f64 => unpriced(write_prices(step))

test an_unset_f64_position_is_read_as_nan {
    assert eval unpriced_of(step: [0]) == [7.0]
    assert raises("order.price") { eval unpriced_of(step: [1]) }
}

fn via_result(r: result<i64, error>) -> i64 => halved(r)
fn via_nullable(p: i64?) -> i64 => halved(p)

test a_result_input_is_read_through_its_reader {
    assert eval via_result(r: [ok(4)]) == [4]
    assert raises("order.price") { eval via_result(r: [ok(1)]) }
    assert raises("numeric.division_by_zero") {
        eval via_result(r: [err(error(message: "given", code: "numeric.division_by_zero"))])
    }
}

test a_nullable_input_is_read_through_its_reader {
    assert eval via_nullable(p: [4]) == [4]
    assert raises("order.price") { eval via_nullable(p: [1]) }
    assert raises("value.null") { eval via_nullable(p: [null]) }
}

fn write_book(step: i64) -> dict<i64, i64> {
    when {
        if step == 0 { return [1: 4] }
        if step == 2 { return [2: 4] }
        return [1: -1]
    }
}

fn booked(book: dict<i64, i64>) -> i64
    expect book[1] >= 0 raises "order.price"
{
    when modified(book) && valid(book[1]) { return book[1] }
}

fn booked_of(step: i64) -> i64 => booked(write_book(step))

test a_dictionary_input_is_read_by_the_line {
    assert eval booked_of(step: [0]) == [4]
    assert raises("order.price") { eval booked_of(step: [1]) }
    assert raises("value.missing_key") { eval booked_of(step: [2]) }
}

fn cached(const n: i64) -> i64
    expect n > 0 raises "numeric.out_of_range"
{
    cache q: i64 = 1 // n
    {
        yield 1us: q
    }
}

fn cached_by(const n: i64) -> i64 => cached(n: n)

test a_source_initialises_its_caches_before_its_lines {
    assert eval cached_by(n: 1) == [_, 1]
    assert raises("numeric.division_by_zero") { eval cached_by(n: 0) }
}

test a_source_checks_its_lines_as_it_starts {
    assert eval counted_by(n: 2) == [_, 2]
    assert raises("numeric.out_of_range") { eval counted_by(n: 0) }
}

test a_struct_input_is_read_where_all_valid {
    assert eval spread(quote: [Quote(bid: 1.0, ask: 2.0)]) == [1.0]
    assert raises("order.price") { eval spread(quote: [Quote(bid: 2.0, ask: 1.0)]) }
}

test a_graph_checks_its_lines_where_it_is_built {
    assert eval built_by(price: [1.0], n: 2.0) == [2.0]
    assert raises("numeric.out_of_range") { eval built_by(price: [1.0], n: 0.0) }
}

test a_graph_in_a_branch_checks_its_lines_where_selected {
    assert eval built_when(open: [false], x: [2.0], n: 0.0) == [2.0]
    assert raises("numeric.out_of_range") {
        eval built_when(open: [true], x: [2.0], n: 0.0)
    }
}
"#;

/// FN-20: "As the program runs the lines are guards, checked in the
/// order written: the first whose condition is false raises an `error`
/// of its code", in a value function, its lifted call, a graph, a node
/// as it starts and as it evaluates, and a source.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn expect_lines_are_guards_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("expect-guards");
    let file = write(&root, "audit.expect_guards.hgl", SOURCE);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.ends_with("executable cases: 27 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

/// FN-20, GEN-2: the lines of an instance of a generic declaration,
/// and of one written by instance for its function or pack parameter
/// (FN-17, FN-8), with its arguments in place (hgl-compiler#1871).
/// `positive` selects `>` by a membership for each instance (GEN-7),
/// `above` by the answer to a requirement (GEN-16), and `summed`'s
/// requirement, which writes no arrow, is read with the instance's types
/// (GEN-7); `under` reads its generic value (GEN-13); `floored` is a node, `scaled` a graph and
/// `counted` a source; `applied` is given a function, one with a
/// capture among them, and `firsts` a pack, its condition binding a
/// local of its own. `read_rest` reads a pack's entry and `forward_rest`
/// gives the pack on, though neither body reads it (FN-8, FN-19);
/// `guarded`'s `result<i64, E>` returns the line's error where E is
/// `error` (ERR-5); `shown` formats with each instance's type
/// (FMT-3); and `check_named`'s line gives a function its own named
/// entry in each instance, `a` or `b` (FN-17, FN-19). `checked_by`, a
/// node, is given a function that captures a passive input: its line
/// is passed over while that input is not valid, and reads its later
/// value when the node is next woken.
const INSTANCES: &str = r#"module audit.expect_instances

errors { "order.floor", "order.price", "order.lot" }

const fn positive<T>(value: T, zero: T) -> T
    requires T in {i64, f64}
    expect value > zero raises "order.price"
=> value

const fn above<T>(value: T, zero: T) -> T
    requires gt_(T, T) -> bool
    expect value > zero raises "order.price"
=> value

const fn summed<T>(value: T, zero: T) -> T
    requires add_(T, T)
    expect value + zero == value raises "order.price"
=> value

const fn under<const N: i64>(value: i64) -> i64
    expect value < N raises "order.lot"
=> value

fn floored<T>(price: T, floor: T) -> T
    requires T in {i64, f64}
    expect floor <= price raises "order.floor"
{
    when modified(price) { return price }
}

fn scaled<T>(price: T, const n: T, const zero: T) -> T
    requires T in {i64, f64}
    expect n > zero raises "numeric.out_of_range"
=> price

fn counted<T>(const limit: T, const zero: T) -> T
    requires T in {i64, f64}
    expect limit > zero raises "numeric.out_of_range"
{
    yield 1us: limit
}

const fn applied(f: const fn(i64) -> i64, x: i64) -> i64
    expect f(x) > 0 raises "order.lot"
=> f(x)

const fn inc(x: i64) -> i64 => x + 1

const fn total(items: ...i64) -> i64 => 3

const fn read_rest(first: i64, rest: ...i64) -> i64
    expect rest[0] > 0 raises "order.lot"
=> first

const fn forward_rest(first: i64, rest: ...i64) -> i64
    expect total(...rest) > first raises "order.lot"
=> first

const fn guarded<E>(value: i64, failure: E) -> result<i64, E>
    expect value > 0 raises "order.price"
=> ok(value)

const fn shown<T>(value: T) -> T
    requires T in {i64, f64}
    expect format("{}", value) != "" raises "order.price"
=> value

const fn apply_to(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)

const fn score(a: i64 = 0, b: i64 = 0) -> i64 => a - b

const fn check_named<...Fs>(first: i64, rest: ...{Fs}) -> i64
    expect apply_to(fn(x) => x + score(...rest), first) > 0 raises "order.lot"
=> first

const fn firsts(first: i64, rest: ...i64) -> i64
    expect {
        let held = first
        held > 0
    } raises "order.lot"
=> first

fn checked_by(f: const fn(i64) -> i64, tick: i64) -> i64
    expect f(0) > 0 raises "order.lot"
{
    when modified(tick) { return tick }
}

const fn positive_i(n: i64) -> i64 => positive(n, 0)
const fn positive_f(x: f64) -> f64 => positive(x, 0.0)
const fn above_i(n: i64) -> i64 => above(n, 0)
const fn summed_i(n: i64, zero: i64) -> i64 => summed(n, zero)
const fn under_3(n: i64) -> i64 => under<3>(n)
fn floored_i(price: i64, floor: i64) -> i64 => floored(price, floor)
fn floored_f(price: f64, floor: f64) -> f64 => floored(price, floor)
fn scaled_by(price: f64, const n: f64) -> f64 => scaled(price, n, 0.0)
fn counted_by(const n: i64) -> i64 => counted(n, 0)
const fn applied_inc(n: i64) -> i64 => applied(inc, n)
const fn applied_by(n: i64, k: i64) -> i64 => applied(fn(x) => x + k, n)
const fn firsts_of(n: i64) -> i64 => firsts(n, 1, 2)
const fn rests(n: i64) -> i64 => read_rest(1, n, 2)
const fn forwards(n: i64) -> i64 => forward_rest(n, 1, 2)
const fn guarded_err(n: i64) -> bool => is_err(guarded(n, error(message: "unused")))
const fn shown_i(n: i64) -> i64 => shown(n)
const fn shown_f(x: f64) -> f64 => shown(x)
const fn named_a(n: i64) -> i64 => check_named(1, a: n)
const fn named_b(n: i64) -> i64 => check_named(1, b: n)
fn checked_bias(tick: i64, bias: i64) -> i64 => checked_by(fn(x) => x + bias, tick)

test a_membership_selects_per_instance {
    assert positive_i(1) == 1
    assert positive_f(1.5) == 1.5
    assert raises("order.price") { positive_i(0) }
    assert raises("order.price") { positive_f(-0.5) }
}

test a_requirement_answers_per_instance {
    assert above_i(2) == 2
    assert raises("order.price") { above_i(0) }
}

test a_requirement_with_no_arrow_reads_in_its_instance {
    assert summed_i(2, 0) == 2
    assert raises("order.price") { summed_i(2, 1) }
}

test a_generic_value_is_its_constant {
    assert under_3(2) == 2
    assert raises("order.lot") { under_3(3) }
}

test a_generic_node_checks_its_lines {
    assert eval floored_i(price: [2, 3], floor: [1]) == [2, 3]
    assert raises("order.floor") { eval floored_i(price: [2], floor: [5]) }
    assert raises("order.floor") { eval floored_f(price: [2.0], floor: [5.0]) }
}

test a_generic_graph_checks_where_built {
    assert eval scaled_by(price: [1.0], n: 2.0) == [1.0]
    assert raises("numeric.out_of_range") { eval scaled_by(price: [1.0], n: 0.0) }
}

test a_generic_source_checks_as_it_starts {
    assert eval counted_by(n: 2) == [_, 2]
    assert raises("numeric.out_of_range") { eval counted_by(n: 0) }
}

test a_function_parameter_instance_checks_its_lines {
    assert applied_inc(1) == 2
    assert raises("order.lot") { applied_inc(-1) }
    assert applied_by(1, 2) == 3
    assert raises("order.lot") { applied_by(1, -5) }
}

test a_pack_instance_checks_its_lines {
    assert firsts_of(4) == 4
    assert raises("order.lot") { firsts_of(0) }
}

test a_line_reads_and_forwards_a_pack {
    assert rests(1) == 1
    assert raises("order.lot") { rests(0) }
    assert forwards(1) == 1
    assert raises("order.lot") { forwards(5) }
}

test a_generic_result_gives_the_line_error {
    assert guarded_err(0)
    assert !guarded_err(1)
}

test a_line_carries_its_named_entries {
    assert named_a(5) == 1
    assert named_b(0) == 1
    assert raises("order.lot") { named_b(5) }
}

test a_line_reads_the_inputs_an_argument_captures {
    assert eval checked_bias(tick: [1, _, 3], bias: [_, 1]) == [1, _, 3]
    assert raises("order.lot") { eval checked_bias(tick: [1, _, 3], bias: [_, -1]) }
}

test a_pattern_is_read_in_each_instance {
    assert shown_i(2) == 2
    assert shown_f(2.5) == 2.5
}
"#;

/// FN-20, GEN-2: an instance checks its lines as its declaration does,
/// with the instance's arguments in place.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn expect_lines_of_instances_are_guards_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("expect-instances");
    let file = write(&root, "audit.expect_instances.hgl", INSTANCES);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.ends_with("executable cases: 14 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

/// FN-20: the error's "message is `expect` and the condition as
/// written", its grouping kept (EXPR-1), and the failure names the line
/// that states it: in a value
/// function, where it was raised, and in a node, the node, its phase and
/// the evaluation time hgraph gives it (ERR-4).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_false_line_is_reported_with_its_condition_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("expect-reported");
    let file = write(
        &root,
        "src/audit.expect_reported.hgl",
        concat!(
            "module audit.expect_reported\n",
            "\n",
            "errors { \"order.price\" }\n",
            "\n",
            "const fn ordered(x: i64) -> i64\n",
            "    expect (x > 0) raises \"order.price\"\n",
            "=> x\n",
            "\n",
            "const fn ordered_of(n: i64) -> i64 => ordered(n)\n",
            "\n",
            "fn clipped(price: f64) -> f64\n",
            "    expect price >= 0.0 raises \"order.price\"\n",
            "{\n",
            "    when modified(price) { return price }\n",
            "}\n",
            "\n",
            "test in_a_value_function {\n",
            "    assert ordered_of(0) == 0\n",
            "}\n",
            "\n",
            "test in_a_node {\n",
            "    assert eval clipped(price: [-1.0]) == [-1.0]\n",
            "}\n",
        ),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    let rows: Vec<&str> = stdout.lines().collect();
    assert_eq!(
        rows[..3],
        [
            "FAILED   executable  audit.expect_reported::in_a_value_function",
            &format!(
                "    {file}:18:5: order.price: expect (x > 0), raised at {file}:9, expect at {file}:6"
            ),
            "FAILED   executable  audit.expect_reported::in_a_node",
        ],
        "{stdout}"
    );
    // The node's identity is hgraph's.
    assert!(
        rows[3].starts_with(&format!(
            "    {file}:22:5: order.price: expect price >= 0.0 (in audit.expect_reported::clipped@"
        )) && rows[3].ends_with(&format!(
            ", evaluate, at 1970-01-01T00:00:00.000001), raised at {file}:22, expect at {file}:12"
        )),
        "{stdout}"
    );
}
