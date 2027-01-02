# Order validation

Checking orders on arrival, with refusals reported as data, as null, as a
failure, and across a `capture` boundary.

## Problem

An order desk checks every incoming order before it reaches the book: the
instrument must be one the desk trades, the quantity must be positive and a
whole number of lots for that instrument, and the limit price must be
positive. Different parts of the system want different behaviour on a
refusal: a log wants every outcome as data, an optional downstream view
wants `null`, a strict consumer wants the refusal to fail the node, and an
intake gate wants to keep the stream running while reporting every refusal
alongside the accepted orders.

## Features

- A struct, `Order` ([TYPE-3][types]), carried whole as `atomic<Order>`
  ([TYPE-9][types]), and a module constant lookup table ([UNIT-13][units]).
- A type that carries a desk's limit, or null, as a generic value. The
  limit's name and its fields written out give one type
  ([GEN-8][generics], [TYPE-14][types], [UNIT-13][units]).
- A fixed-size list made by a loop over that constant
  ([EXPR-17][expressions], [TYPE-10][types]).
- A value function returning `result<i64, error>` with `ok` and
  `err(error(message: ..., code: ...))` ([FN-1][functions],
  [ERR-2][errors], [ERR-4][errors]).
- Propagating a strict dictionary lookup failure (`get`, `value.missing_key`)
  as the caller's own refusal ([ERR-5][errors], [ERR-6][errors]).
- Choosing how to read a `result<T, error>` by the place it is given to: as
  data, as `T?`, or as `T` ([ERR-15][errors], [TYPE-14][types]), and carrying
  a payloadless acknowledgement as `tuple<>?` ([TYPE-14][types]).
- Core's filters `ok_value`, `err_value` and `not_null`, which keep one side
  of a stream and drop the other ([FILT-1][filters], [FILT-2][filters]).
- A line of text from a whole dictionary, with `format` in a graph
  ([FMT-5][formatting], [FMT-6][formatting]).
- Tag guards `is_ok` and `is_err` admitting `.value` and `.error`
  ([ERR-3][errors]), and nullable refinement on `error.code`
  ([ERR-4][errors], [ERR-12][errors]).
- A module's declared error codes, checked where an `error` is made
  ([ERR-16][errors]).
- `expect` lines, what a value function expects of each call, checked
  before its body each time its lifted call is evaluated
  ([FN-20][functions]), in each instance of a generic function with the
  instance's own operators ([GEN-2][generics], [GEN-7][generics]). A call
  whose constants break a line is rejected where it is compiled.
- A node with an optional cap in braces ([FN-18][functions], [UNIT-8][units]).
  Omitting the cap leaves the input silent and skips its `expect` check.
  An explicit null fails the check ([FN-20][functions]).
- A node whose setting is checked as it starts and whose input is checked at each
  wake ([FN-20][functions]).
- A Boolean policy over two checks: `&&` with an option that the module's own
  candidate of `and_` declares ([EXPR-10][expressions],
  [EXPR-20][expressions]).
- Error isolation with `capture(...)` and `.value` / `.error` read side by
  side ([ERR-7][errors], [ERR-8][errors], [TIME-3][temporal]).
- A `reduce` over a list written out from the `.value` of two captures
  ([RED-5][mapping], [EXPR-9][expressions]).
- Tests of value code ([TST-3][tests]), dense traces with `assert eval`
  ([TST-5][tests], [TST-6][tests]), and escaping failures with
  `assert raises` ([TST-10][tests]).
- A source ([SOURCE-1][sources], [SOURCE-2][sources]) and simulation
  application ([UNIT-14][units], [RUN-1][execution], [RUN-3][execution]).

## How it works

`order_validation.hgl` is the module `examples.order_validation`;
`intake.hgl` is an application that replays a batch of orders through it.

An order is a struct ([TYPE-3][types]), and the lot size for each traded
instrument is a constant dictionary ([UNIT-13][units]):

```hgl
export struct Order {
    id: str
    instrument: str
    quantity: i64
    limit: f64
}

/** The size of one lot of each instrument we trade. */
const lots: dict<str, i64> = {"AAPL": 100, "MSFT": 50}
```

A loop over the constant makes one entry for each instrument. The two
written keys give the count, so the list fits `list<i64, 2>`
([EXPR-17][expressions], [TYPE-10][types]). Trading a third instrument makes
that size wrong, and the compiler rejects it. A loop over a dictionary
promises no order ([CTRL-12][sources]), so the test adds the sizes:

```hgl
export const fn lot_sizes() -> list<i64, 2> => [for instrument, lot in lots: lot]
```

```hgl
test every_instrument_has_a_lot_size {
    let sizes = lot_sizes()
    assert sizes[0] + sizes[1] == 150
}
```

The codes of the module's own refusals are declared in one `errors` block
([ERR-16][errors]). A `code` written as a string literal that the module
does not accept is `error_code.unknown`; a second block, or a code declared
twice, is `error_code.duplicate`:

```hgl
errors {
    /** The quantity is not positive. */
    "order.quantity",
    /** The quantity is not a whole number of lots. */
    "order.lot",
    /** The limit price is not positive. */
    "order.limit",
    /** A quantity or a price is below the desk's minimum. */
    "order.minimum",
}
```

`checked` is a value function ([FN-1][functions]) that returns
`result<i64, error>`: either `ok` of the lot count or `err` of a structured
`error` with a message and a code ([ERR-2][errors], [ERR-4][errors]):

```hgl
export const fn checked(order: Order) -> result<i64, error> {
    let lot: i64 = get(lots, order.instrument)
    if order.quantity <= 0 {
        return err(error(message: "quantity must be positive", code: "order.quantity"))
    }
    if order.quantity % lot != 0 {
        return err(error(message: "quantity must be whole lots", code: "order.lot"))
    }
    if order.limit <= 0.0 {
        return err(error(message: "limit must be positive", code: "order.limit"))
    }
    return ok(order.quantity // lot)
}
```

`get(lots, order.instrument)` returns a `result<i64, error>` whose failure
carries the catalogued code `value.missing_key` ([ERR-6][errors]). Writing
`let lot: i64 = ...` asks for an `i64` rather than the result, so a missing
instrument raises its failure; inside a function returning
`result<i64, error>`, raising returns that failure as `checked`'s own
([ERR-5][errors], [ERR-15][errors]).

The desk can keep a refusal with the order that prompted it. The test
`a_refusal_is_a_value` builds a [CSVC-7][services] response directly
and reads both fields to explain the refusal.

```hgl
let reply = response<Order, i64>(request: odd, outcome: checked(odd))
assert describe(reply.request, reply.outcome) == "a2: refused: quantity must be whole lots"
```

In a graph ([FN-2][functions]), each `Order` arrives whole as
`atomic<Order>` ([TYPE-9][types]), and `checked(order)` is lifted onto that
connection ([FN-6][functions]). The call itself does not choose what
happens on a refusal; the place that receives it does ([ERR-15][errors]).
A connection gives its outcome whole or as a nullable. Only a node's
handler reads the lots themselves:

```hgl
/** Each outcome as data: a refusal is published as an `err` and fails nothing. */
export fn outcomes(order: atomic<Order>) -> result<i64, error> => checked(order)

/** The lots of each accepted order, and null for one refused. */
export fn lots_or_null(order: atomic<Order>) -> i64? => checked(order)

/** An acknowledgement with no payload: `()` for an accepted order, and null for one refused. */
export fn acknowledged(order: atomic<Order>) -> tuple<>? => ack_of(order)

/** Whether an acknowledgement arrived rather than a refusal. */
export fn was_acknowledged(ack: tuple<>?) -> bool => ack != null

/** The lots of each accepted order; a refusal fails the node. */
export fn accepted(order: atomic<Order>) -> i64 { when { return checked(order) } }
```

- `outcomes` expects `result<i64, error>`, so every `ok` and `err` is
  published as ordinary data and nothing fails.
- `lots_or_null` expects `i64?` ([TYPE-14][types]), so a refusal publishes
  `null` and discards the error.
- `acknowledged` publishes `tuple<>?` ([TYPE-14][types]): `()` for an
  accepted order and `null` for one refused, with no payload beyond presence;
  `was_acknowledged` tests a `tuple<>?` connection against `null`.
- `accepted` is a node. Its handler calls `checked` on the order's value and
  returns an `i64`, so a refusal raises its error and fails the node in that
  cycle ([ERR-5][errors]).

An order update can carry an order or hold null. A quantity revision writes
through the nullable field in a local copy. An update with no order fails
with `value.null` ([GEN-20g][generics]).

```hgl
const fn revised(update: OrderUpdate, quantity: i64) -> OrderUpdate {
    var amended = update
    amended.order.quantity = quantity
    return amended
}
```

A connection of a result does not go where one of a plain value is expected
([ERR-15][errors]). Core's filters give a reader one side of it, with no
`use` ([FILT-1][filters]):

```hgl
/** The lots of each accepted order; a refusal is dropped. */
export fn accepted_only(order: atomic<Order>) -> i64 => ok_value(outcomes(order))

/** The code of each refusal; an accepted order is dropped. */
export fn refused_only(order: atomic<Order>) -> str => code_of(err_value(outcomes(order)))

/** The lots of each accepted order, read from the stream that has null for a refusal. */
export fn lots_without_null(order: atomic<Order>) -> i64 => not_null(lots_or_null(order))
```

What a filter drops is no tick, and its output keeps the last value
([FILT-2][filters]). Here `odd` is the order that is refused:

```hgl
assert eval accepted_only(order: [good, odd, other]) == [3, _, 2]
assert eval refused_only(order: [good, odd, other]) == [_, "order.lot", _]
assert eval lots_without_null(order: [good, odd, other]) == [3, _, 2]
```

An update can carry an entire order or null. The guard lets `sized`
receive the whole order on the present path and publishes zero on the
null path ([ERR-12][errors], [TYPE-9][types]).

```hgl
struct OrderUpdate { order: Order? = null }

/** The lots in an order update, or zero when the update carries no order. */
fn updated_lots(update: atomic<OrderUpdate>) -> i64 {
    let order = update.order
    if order != null { return sized(order) }
    return 0
}
```

Reading a result's payload requires proving which side it holds.
`is_ok(outcome)` proves `outcome` is a success inside the `if`, admitting
`outcome.value`; because that branch returns, `outcome` is proved a failure
after it, admitting `outcome.error` ([ERR-3][errors]):

```hgl
const fn describe(order: Order, outcome: result<i64, error>) -> str {
    if is_ok(outcome) {
        return format("{}: accepted {} lots", order.id, outcome.value)
    }
    return format("{}: refused: {}", order.id, outcome.error.message)
}
```

`format` takes a whole collection too, and writes it as a program does, a
`str` in it in quotes ([FMT-5][formatting]). The desk logs what it holds:

```hgl
export fn position_line(lots_held: dict<str, i64>) -> str => format("lots held: {}", lots_held)
```

Holding three lots of `AAPL` gives `lots held: {"AAPL": 3}`.

Reading `.value` or `.error` without a dominating `is_ok` or `is_err` guard
is a source error (`type/result.required_variant`, [ERR-3][errors]). The
compiler rejects:

```hgl no-run
const fn unguarded(outcome: result<i64, error>) -> i64 => outcome.value
```

with:

```text
error[type/result.required_variant]: `.value` is read where `outcome` is a success, and nothing here proves it one
```

An `error`'s `.message` is a `str`, while its `.code` is a `str?`, `null`
when omitted ([ERR-4][errors]). Testing `code == null` and returning
refines `code` to `str` on the path that follows ([ERR-12][errors]):

```hgl
const fn code_of(refusal: error) -> str {
    let code = refusal.code
    if code == null { return "uncoded" }
    return code
}
```

When a refusal escapes a node such as `accepted` with no boundary around
it, the run fails. `assert raises("value.missing_key")` checks that an
escaping failure carries that catalogued code ([TST-10][tests]):

```hgl
test an_unknown_instrument_fails_the_run {
    assert raises("value.missing_key") {
        eval accepted(order: [Order(id: "a4", instrument: "TSLA", quantity: 100, limit: 2.5)])
    }
}
```

`assert raises` takes an accepted code of the test's module ([TST-10][tests],
[ERR-16][errors]): a catalogued execution code, as here, or one the module's
`errors` block declares, as `assert raises("order.lot")` could.

A function can state what it expects of a call in `expect` lines after its
signature ([FN-20][functions]). Each line is a guard, checked in the order
written before the body runs. The first whose condition is false raises an
`error` with the line's code, whose message is `expect` and the condition as
written. `lots_in` is for orders that should already have passed `checked`,
so a bad one is a failure of the call, not a refusal as data:

```hgl
export const fn lots_in(order: Order) -> i64
    expect order.quantity > 0 raises "order.quantity"
    expect order.limit > 0.0 raises "order.limit"
{
    let lot: i64 = get(lots, order.instrument)
    return order.quantity // lot
}

/** The lots of each order, each evaluation checked by the lines of `lots_in`. */
export fn sized(order: atomic<Order>) -> i64 => lots_in(order)
```

`sized` lifts `lots_in` onto the connection ([FN-6][functions]), so its lines
are checked each time the lifted call is evaluated. An order with a limit of
`0.0` fails the node with `order.limit`:

```hgl
test an_expect_line_fails_the_call {
    assert eval sized(order: [
        Order(id: "a1", instrument: "AAPL", quantity: 300, limit: 2.5),
        Order(id: "a3", instrument: "MSFT", quantity: 100, limit: 1.0),
    ]) == [3, 2]
    assert raises("order.limit") {
        eval sized(order: [Order(id: "a5", instrument: "MSFT", quantity: 100, limit: 0.0)])
    }
}
```

An order that passed under a desk's limit can say so in its type. The limit
is a generic value, null for a desk with none ([GEN-8][generics],
[TYPE-14][types]). `RETAIL` names a limit, and `book_retail` writes the same
limit out. Both are one type, so the order goes from one to the other
([UNIT-13][units]). An order passed under another limit, or under null, is
rejected there:

```hgl
/** The most lots and the highest price that a desk takes in one order. */
struct DeskLimit {
    lots: i64
    price: f64
}

/** An order passed under a desk's limit, or under none. */
struct Passed<const limit: DeskLimit?> { order: Order }

const RETAIL: DeskLimit = DeskLimit(lots: 10, price: 500.0)

/** Checks an order against `RETAIL` before stamping it with that limit. */
const fn retail(order: Order) -> Passed<RETAIL>? {
    let count: i64? = checked(order)
    if count == null { return null }
    if count > RETAIL.lots || order.limit > RETAIL.price { return null }
    return Passed<RETAIL>(order: order)
}

/** Books only what passed the limit written here, which `RETAIL` names. */
const fn book_retail(passed: Passed<DeskLimit(lots: 10, price: 500.0)>) -> str => passed.order.id
```

```hgl
test a_named_limit_is_its_value {
    let order = Order(id: "a1", instrument: "AAPL", quantity: 300, limit: 2.5)
    let too_big = Order(id: "a2", instrument: "AAPL", quantity: 1100, limit: 2.5)
    let passed = retail(order)
    assert passed != null && book_retail(passed) == "a1"
    assert retail(too_big) == null
    assert Passed<null>(order: order).order.id == "a1"
}
```

A node can have such lines too. One that reads no input is checked once, as the
node starts. One that reads an input is checked each time the node wakes, before
its handlers, where that input is valid. `desk_cap.hgl` has one of each, and
runs on both hgraph and hgl-rust:

```hgl
/** The lots of each order, and at most `most` of them. */
export fn capped_lots(count: i64, const most: i64) -> i64
    expect most > 0 raises "desk.cap"
    expect count >= 0 raises "desk.lots"
{
    when { return if count > most { most } else { count } }
}
```

```hgl
test a_desk_caps_each_order {
    assert eval desk(count: [3, _, 1], most: 2) == [2, _, 1]
    assert raises("desk.cap") { eval desk(count: [3], most: 0) }
    assert raises("desk.lots") { eval desk(count: [3, -1], most: 2) }
}
```

From this directory, `hgl test desk_cap.hgl --target hgl-rust --optimise full`
runs that test on the experimental hgl-rust as a release build, which takes
longer to compile and keeps the same checks. Without `--optimise` a test run
uses `none`.

A generic function's lines are checked in each instance of it
([GEN-2][generics]). `at_least` is written once for a quantity and a price;
the membership its `requires` states authorises `>=`, and each instance
selects its own candidate for it, `i64`'s or `f64`'s ([GEN-7][generics]):

```hgl
export const fn at_least<T>(value: T, least: T) -> T
    requires T in {i64, f64}
    expect value >= least raises "order.minimum"
    => value

/** An order's size and price, each at least the desk's minimum: a round lot of 100 and 0.5. */
export const fn ticket(order: Order) -> str =>
    format("{} x {}", at_least(order.quantity, 100), at_least(order.limit, 0.5))

/** The ticket of each order, each evaluation checked by both instances of `at_least`. */
export fn tickets(order: atomic<Order>) -> str => ticket(order)
```

An order below either minimum fails the node with `order.minimum`:

```hgl
test each_instance_checks_its_line {
    assert eval tickets(order: [
        Order(id: "a1", instrument: "AAPL", quantity: 300, limit: 2.5),
    ]) == ["300 x 2.5"]
    assert raises("order.minimum") {
        eval tickets(order: [Order(id: "a6", instrument: "MSFT", quantity: 50, limit: 2.5)])
    }
    assert raises("order.minimum") {
        eval tickets(order: [Order(id: "a7", instrument: "MSFT", quantity: 100, limit: 0.25)])
    }
}
```

Where a call gives a constant for everything a line reads, the line is
checked as the program is compiled, and a call that could never pass is
rejected there with the line's code ([FN-20][functions]). An
`# expect-error` annotation can name that code ([TST-12][tests]). A trial
order of 50 is below the minimum of 100:

```hgl
# expect-error(constraint, "order.minimum")
const fn trial_size() -> i64 => at_least(50, 100)
```

A trial lot table with a zero size also fails at compile time. The
condition calls a function that visits the dictionary entries
([FN-20][functions], [CTRL-12][sources]).

```hgl
const fn valid_sizes(book: dict<str, i64>) -> bool {
    for instrument, size in book {
        if size <= 0 { return false }
    }
    return true
}

const fn lot_for(book: dict<str, i64>, instrument: str) -> i64
    expect valid_sizes(book) raises "order.lot"
    => book[instrument]

# expect-error(constraint, "order.lot")
const fn trial_book() -> i64 => lot_for({"AAPL": 0}, "AAPL")
```

How two checks combine can be a policy of the desk. The module declares its
own candidate of `and_`, the operator of `&&`, with an option `lenient`, and
gives the option in braces after the symbol ([EXPR-10][expressions]):

```hgl
/** Both checks must pass, or one is enough where `lenient` is set. */
impl const fn and_{lenient: bool}(lhs: bool, rhs: bool) -> bool =>
    if lenient { lhs || rhs } else { lhs && rhs }

/** Whether an order is worth the desk's time: its size and its price, by the desk's policy. */
export const fn worthwhile{lenient: bool = false}(order: Order) -> bool =>
    order.quantity >= 100 &&{lenient: lenient} order.limit >= 0.5

# CTRL-6, UNIT-13: classify the result against the desk's one-check policy.
const ONE_CHECK: bool = true &&{lenient: true} false

const fn decision(passed: bool) -> str {
    switch passed {
        case ONE_CHECK: return "accept"
        case false: return "review"
    }
}

# EXPR-6, ERR-12: compare a lot count in the branch where it is present.
export fn fills_batch(count: i64?) -> bool => count != null && ({
    let lot_count = count
    lot_count >= 3
})
```

```hgl
test a_policy_combines_two_checks {
    let small = Order(id: "a6", instrument: "MSFT", quantity: 50, limit: 2.5)
    let small_and_cheap = Order(id: "a8", instrument: "MSFT", quantity: 50, limit: 0.25)
    assert decision(worthwhile(small)) == "review"
    assert decision(worthwhile{lenient: true}(small)) == "accept"
    assert !worthwhile(small)
    assert worthwhile{lenient: true}(small)
    assert !worthwhile{lenient: true}(small_and_cheap)
    assert eval fills_batch(count: [null, 3, 2]) == [false, true, false]
}
```

The lenient policy accepts one passing check. Its named result and `false`
cover both outcomes, so `decision` needs no default ([CTRL-6][sources]).

A link with an option evaluates both sides, since only the candidate says
what the option makes of the left one ([EXPR-20][expressions]). So these two
checks do not depend on each other. A check that protects the next one, such
as a test against `null`, takes a plain `&&` or an `if`.
In `fills_batch`, the guard also covers the comparison through `lot_count`,
which names the same connection as `count`
([EXPR-6][expressions], [ERR-12][errors]).

To keep the stream alive when `accepted` fails, wrap the call in `capture`
([ERR-7][errors]). A refusal stops the node and ticks `.error`. The next
order starts a new node. For a desk that suspends intake after a refusal,
`until_refusal` disables restart ([ERR-8][errors]).

```hgl
export fn accepted_lots(order: atomic<Order>) -> i64 {
    let gate = capture(accepted, order)
    return gate.value
}

/** Stop accepting orders after the first refusal (ERR-8). */
fn until_refusal(order: atomic<Order>) -> i64 {
    let gate = capture{restart: false}(accepted, order)
    return gate.value
}

/** The code of each refusal stopped at the capture boundary. */
export fn refusals(order: atomic<Order>) -> str {
    let gate = capture(accepted, order)
    return code_of(gate.error)
}
```

In `watched_market`, the first accepted order selects a market price by
reference. A refusal stops the selector, but the price comes from outside
the capture. The desk still sees it move from 2.0 to 2.2 ([ERR-8][errors]).

Before the first failure, `gate.error` is not valid; after a failure, a
later success ticks `gate.value` and leaves `gate.error` valid but
unmodified ([ERR-7][errors]). To read both sides of one `capture` boundary
together, `report` is a node ([FN-2][functions]) that handles each input
only when it ticks and requires only that input to be valid
([TIME-3][temporal]):

```hgl
fn report(lots: i64, refusal: error) -> str {
    when modified(lots) && valid(lots) { return format("accepted {} lots", lots) }
    when modified(refusal) && valid(refusal) { return format("refused: {}", code_of(refusal)) }
}

/** Both sides of one capture boundary read together: accepted lots and refusal codes. */
export fn gated(order: atomic<Order>) -> str {
    let gate = capture(accepted, order)
    return report(gate.value, gate.error)
}
```

A branch can read either side of a boundary made outside it. The boundary
goes on while the branch is closed ([CTRL-2][sources]):

```hgl
/** Refusal codes while `show` is true. The capture stays outside the branch,
    so a refusal from before is there as the branch opens. */
export fn shown_refusals(show: bool, order: atomic<Order>) -> str {
    let gate = capture(accepted, order)
    return if show { code_of(gate.error) } else { "hidden" }
}
```

The accepted side of a boundary is a connection like any other, so a list
written out can hold one from each of two desks. `reduce` folds the list in
order from 0 ([RED-5][mapping]). In the second cycle the first desk refuses an
odd lot. Its last accepted size of 3 stays, and the other desk goes on:

```hgl
/** The larger of two order sizes. */
const fn larger(a: i64, b: i64) -> i64 => if a > b { a } else { b }

/** The larger of the last orders that two desks had accepted. Each desk has a
    capture of its own, so a refusal at one leaves the other running. */
export fn largest_accepted(first: atomic<Order>, second: atomic<Order>) -> i64 {
    let first_gate = capture(accepted, first)
    let second_gate = capture(accepted, second)
    return reduce(larger, [first_gate.value, second_gate.value], 0)
}
```

```hgl
test a_refusal_at_one_desk_leaves_the_other {
    assert eval largest_accepted(
        first: [
            Order(id: "a1", instrument: "AAPL", quantity: 300, limit: 2.5),
            Order(id: "a2", instrument: "AAPL", quantity: 250, limit: 2.5),
            Order(id: "a3", instrument: "AAPL", quantity: 500, limit: 2.5),
        ],
        second: [
            Order(id: "b1", instrument: "MSFT", quantity: 100, limit: 1.0),
            Order(id: "b2", instrument: "MSFT", quantity: 200, limit: 1.0),
            _,
        ],
    ) == [3, 4, 5]
}
```

The tests verify value code directly ([TST-3][tests]) and check each graph
over dense traces with `assert eval`, where `_` marks a cycle with no
publication ([TST-5][tests], [TST-6][tests]):

```hgl
test a_capture_keeps_the_stream_alive {
    assert eval accepted_lots(order: [
        Order(id: "a1", instrument: "AAPL", quantity: 300, limit: 2.5),
        Order(id: "a2", instrument: "AAPL", quantity: 250, limit: 2.5),
        Order(id: "a3", instrument: "MSFT", quantity: 100, limit: 1.0),
    ]) == [3, _, 2]
    assert eval watched_market(
        order: [
            Order(id: "a1", instrument: "AAPL", quantity: 300, limit: 2.5),
            Order(id: "a2", instrument: "AAPL", quantity: 250, limit: 2.5),
            _,
        ],
        market: [2.0, _, 2.2],
    ) == [2.0, _, 2.2]
    assert eval until_refusal(order: [
        Order(id: "a1", instrument: "AAPL", quantity: 300, limit: 2.5),
        Order(id: "a2", instrument: "AAPL", quantity: 250, limit: 2.5),
        Order(id: "a3", instrument: "MSFT", quantity: 100, limit: 1.0),
    ]) == [3]
}

test a_capture_reports_each_refusal {
    assert eval refusals(order: [
        Order(id: "a1", instrument: "AAPL", quantity: 300, limit: 2.5),
        Order(id: "a2", instrument: "AAPL", quantity: 250, limit: 2.5),
        Order(id: "a3", instrument: "MSFT", quantity: 100, limit: 1.0),
        Order(id: "a4", instrument: "TSLA", quantity: 100, limit: 2.5),
    ]) == [_, "order.lot", _, "value.missing_key"]
}
```

Notice the `_` at the third cycle of `a_capture_reports_each_refusal`: when
`a3` succeeds after `a2` failed, `gate.error` does not tick again.

To run the gate as an application, `feed` yields one order per second
([SOURCE-1][sources], [SOURCE-2][sources]), `intake` wires it into `gated`
([RUN-1][execution]), and `intake.hgl` runs a simulation over four orders
([UNIT-14][units], [RUN-3][execution]):

```hgl
application examples.order_validation.intake

use examples.order_validation::{Order, intake}

eval intake(orders: [
    Order(id: "a1", instrument: "AAPL", quantity: 300, limit: 2.5),
    Order(id: "a2", instrument: "AAPL", quantity: 250, limit: 2.5),
    Order(id: "a3", instrument: "MSFT", quantity: 100, limit: 1.0),
    Order(id: "a4", instrument: "TSLA", quantity: 100, limit: 2.5),
])
```

## Run it

From this directory, run the tests on the hgraph target:

```console
$ hgl test . --target hgraph
...
passed   rejection   ./order_validation.hgl const fn trial_size
...
passed   executable  examples.order_validation::a_refusal_is_a_value
...
```

Run the intake application. Each publication is printed with its time
([CRUN-8][core-execution]); the odd-lot order and the unknown instrument
are reported as refusals without stopping the stream:

```console
$ hgl run .
1970-01-01T00:00:01.000001Z  "accepted 3 lots"
1970-01-01T00:00:02.000001Z  "refused: order.lot"
1970-01-01T00:00:03.000001Z  "accepted 2 lots"
1970-01-01T00:00:04.000001Z  "refused: value.missing_key"
ran examples.order_validation.intake on hgraph: 4 publications
```

[types]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/types-and-values.md
[units]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/units-and-names.md
[expressions]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/expressions-and-bindings.md
[functions]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/functions-and-phases.md
[temporal]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/temporal-model.md
[errors]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/errors-and-diagnostics.md
[generics]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/generics-and-operators.md
[sources]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/control-flow-and-sources.md
[tests]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/tests-and-eval.md
[execution]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/program-execution.md
[core-execution]: https://github.com/hhenson/hgl_core/blob/main/spec/execution.md
[services]: https://github.com/hhenson/hgl_core/blob/main/spec/services.md
[mapping]: https://github.com/hhenson/hgl_core/blob/main/spec/mapping.md
[formatting]: https://github.com/hhenson/hgl_core/blob/main/spec/formatting.md
[filters]: https://github.com/hhenson/hgl_core/blob/main/spec/value-filters.md
