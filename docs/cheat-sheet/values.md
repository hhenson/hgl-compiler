# Values

The [cheat sheet](../cheat-sheet.md) says what **not yet** and **In hgraph** mean.

| Write | Get | Rule |
| --- | --- | --- |
| `const fn limits_by_rule() -> LimitsByRule => {if: 1, max: 2}` | Construct the expected struct by its field names. A field name may be a reserved word | [TYPE-5][types], [LEX-9][lex] |
| `x: i64 = 1`<br>`is`<br>`: i64 = 2` | A second field named `is` defaults to 2. One line break may precede its colon | [LEX-5][lex], [LEX-9][lex] |
| `struct Order { lots: i64 }` | A type of your own; `Quote` has two fields, `bid` and `ask`, a line each | [TYPE-4][types] |
| `eq_(order, {lots: 3})` | The same comparison as `order == ({lots: 3})`. The first argument gives the literal its `Order` type, including when `order: atomic<Order>` in a graph. | [EXPR-19][expr], [TYPE-5][types], [GEN-5d][gen] |
| `order + ({lots: 2})`, `add_(order, {lots: 2})` | Both add two lots to the order. The overload taking a list cannot take field entries. | [EXPR-9][expr], [EXPR-19][expr], [TYPE-5][types] |
| `const fn paired(a: Leg, b: Leg) -> bool => (a, 1) == (b, 1)` | Tuple positions use their own equality. Two `Fee` values held as `Leg` match when their costs have the same amount because `Money` defines `compare_` on the amount alone. | [OPS-2][ops], [OPS-12][ops], [OPS-14][ops] |
| `impl const fn compare_{ordered: false}(a: Account, b: Account) -> CmpResult` | The type supports `<=>`, `==` and `!=`. It has no `<`, `<=`, `>` or `>=`. Omit the entry for an ordered type. | [GEN-44 and GEN-45][gen], [OPS-12][ops] |
| `account_match<(Account(id: 7) == Account(id: 7))>()` | The comparison supplies a Boolean generic value. Core's default equality uses the account's selected `compare_`. | [GEN-8c][gen], [OPS-12][ops] |
| `compare_<T>{ordered: requires lt_(T, T) -> bool}` | The type has an order in instances where the requirement holds. The requirement governs ordering. | [GEN-44 and GEN-45][gen] |
| `abstract struct Shape { area: f64 }`, `struct Round : Shape { radius: f64 }` | A parent, which has no values of its own, and a struct that inherits its fields | [TYPE-3][types] |
| `struct Frame : values::Shape { inner: atomic<values::Shape?> = null }`<br>`struct Group : values::Shape { parts: dict<str, atomic<values::Shape>> = {:} }` | A struct that can hold its own kind by way of a parent in another module, which the field names inside an `atomic`. The field can be null or empty, so that the values end. On hgraph, connect one as `atomic<Group>` or `atomic<values::Shape>`, not as a plain `Group` | [TYPE-6][types] |
| `shape: atomic<Shape>` | Each tick carries a whole descendant. An `atomic<Round>` connection fits here. | [TYPE-3][types], [TYPE-9][types] |
| `ShapePair(a: circle, b: shape)` | With fields of type `atomic<T>`, a round and a shape infer `ShapePair<Shape>` in either order | [GEN-1c][gen], [GEN-2e][gen], [TYPE-3][types] |
| `ShapeTrio(first: disc, second: if squared { Square(area: 4.0, side: 2.0) } else { disc }, third: later)` | Infers `ShapeTrio<Shape>` with no type argument written. In a generic graph, `later` settles as a `Shape` in the instance, and each branch of `second` must fit that. If `later` settles as a `Round`, the `Square` branch reports `type.mismatch` | [GEN-1c][gen], [GEN-7][gen], [CTRL-10][ctrl] |
| `second: {`<br>`let side = 3.0`<br>`Tagged(area: {`<br>`let half = side * side / 2.0`<br>`half + half`<br>`}, tag: 1)`<br>`}` | A `Tagged<i64>`, as without the blocks, where `first` is a `Tagged<f64>` and `third` settles as a `Shape`. | [GEN-2e][gen], [EXPR-5][expr], [CTRL-10][ctrl] |
| `count_shapes([circle, shape])` | A helper taking `list<Shape>` counts two shapes once both inputs are valid. The `atomic<Round>` and `atomic<Shape>` inputs can come in either order | [TYPE-3][types], [EXPR-9][expr], [FN-12][fn] |
| `shapes: dict<str, atomic<Shape>>`, `sample: atomic<ShapeSample>` with `shape: Shape` | On hgraph, a dictionary entry carries a whole descendant, and a whole sample carries its shape together with its other fields. Read the declared fields with `shapes["main"].area` or `sample.shape.area`. | [TYPE-3][types], [TYPE-9][types] |
| `const fn wider<T>(a: T, b: T) -> T requires T is Shape`, `a.area` | Any type that is a `Shape`: in the body `a.area` reads the field directly and a `T` goes where a `Shape` does; the result is still a `Round` | [GEN-3][gen], [GEN-7][gen] |
| `n in [1, 2]`, `n in {1, 2}`, `key in limits`, `(key, n) in limits` | Calls `in_`. Tests a list item, set member, dictionary key or complete entry. A graph checks again when either input ticks. Negate with `!(day in closed)` | [EXPR-21][expr], [COLL-6][coll], [GEN-5][gen], [FN-6][fn] |
| `spread({1, 2})`, `Limits(sizes: {"a": 1})` | Braces write a set or a dictionary. Given to a `set<T>` or a `dict<K, T>`, their entries say what `T` and `K` are. In nested collections, nonempty entries or branches supply the types for an empty `[]`, `{:}` or `{,}` beside them | [EXPR-9][expr], [GEN-2][gen] |
| `let rows: list<tuple<i64, i64?>> = [(1, { null }), (1, 1)]`<br>`takes_rows([(lots, null), (lots, 1)])` | The tuple's second position supplies the type of the block's `null`. An inferred list with no context for the null, as in the second line, reports `null.context_type`, also in a generic graph where `lots` settles in the instance. A written nonnullable position reports `type.mismatch` | [EXPR-9][expr], [TYPE-14][types], [GEN-7][gen] |
| `const FIRST_LADDER: Ladder = ladder_of(2 + 3)`<br>`ladder_of(5) == FIRST_LADDER` | A constant that a call gives. Two structs are equal where each field is, collections in them too | [UNIT-13][unit], [OPS-2][ops] |
| `limits == Limits(sizes: {"a": 1})`, `newer(limits, Limits(sizes: {"a": 1}))` | A constructor that writes no types takes those of the struct before it, as an operand or as the argument that decided the `T`: for a `limits: Limits<str, f64>` the `1` is an `f64`. Written first, `Limits(sizes: {"a": 1})` is a `Limits<str, i64>` and `==` takes no such pair | [GEN-2][gen] |
| `if T is Round { shape.radius } else { 0.0 }` | A test of a type: each type a `T` is given has one branch, and only that branch is checked. A default can test one too, `round: bool = T is Round` | [CTRL-16][ctrl] |
| `if shape is Round { shape.radius } else { 0.0 }` | A test of the struct a value holds, which `shape` then is. In a graph it asks a connection. hgl-rust runs that one alone so far ([4056][i4056]) | [EXPR-34][expr] |
| `fn hook_radius<T>(shape: atomic<T>?) -> f64 requires T is Shape`<br>`let held: Shape? = shape`<br>`if held is Round { return held.radius }` | In a hook the test of the binding typed as `Shape?` proves the held struct. The outer `?` allows omission. The hook returns the radius for a round shape and 0.0 for a square. | [EXPR-34][expr], [TYPE-14][types], [FN-12][fn] |
| `shape as Round` | The value as a `Round?`, null for another shape. In a graph a plain `Shape` gives a connection of `Round?`, and an `atomic<Shape>` one of `atomic<Round?>` | [EXPR-34][expr] |
| `fn radius(shape: Shape) -> f64`, `radius(circle)` | A graph keeps the `Round` it is given for a `Shape`: `shape as Round` gives its connection back, known as the graph is built. A node has the fields of `Shape` alone | [TIME-9a][time], [EXPR-34][expr] |
| `let rounds: dict<str, Shape> = {"left": left, "right": right}`<br>`map(radius, rounds)` | `{"left": 2.0, "right": 1.0}` for two of `Round`: each call has the struct that every entry has | [TIME-9a][time], [CTRL-7][ctrl] |
| `fn captured_radius(shape: Shape) -> f64 => capture(radius, shape).value` | `[2.0]` for a `Round` of radius `2.0`. The captured graph sees the extra field and restarts on the next argument tick after failure by default | [TIME-9a][time] |
| `let chosen = if side { xs } else { ys }`<br>`radius(chosen[0])` | `[2.0, 1.0]` for two lists of rounds as `side` changes from true to false | [TIME-9a][time] |
| `if side {`<br>`x = b`<br>`y = a`<br>`}`<br>`radius(x) - radius(y)` | `[-1.0, 1.0]` for radii 2 and 1. The two bindings keep their original order when false | [CTRL-14][ctrl] |
| `var row: list<Shape> = [a]`<br>`row[i] = b`<br>`sum_radii(row)` | `[3.0]` for rounds of radii 2 and 1 when `i` is 1. The write extends the list and the lifted call reads both rounds | [TIME-9a][time], [FN-11][fn] |
| `row[i] = b`<br>`let chosen = if side { row } else { original }`<br>`let final_row = if again { chosen } else { original }`<br>`radius(final_row[0])` | `[1.0, 2.0, 1.0]` when `i` is 0, `side` is true and `again` changes from true to false and back. Both possible first elements are rounds | [TIME-9a][time] |
| `radius(reduce(take_shape, row, seed))` | `[1.0]` for rounds of radii 2 and 1. The ordered fold starts with the seed and skips gaps | [RED-5][map] |
| `fn fixed_sample(const sample: ShapeSample) -> f64 => sample_radius(sample)` | `[2.0]` for a constant whose `shape` holds a round of radius 2 | [FN-3][fn], [TIME-9a][time] |
| `measure(ShapeSample(label: "a", shape: circle))` | `[2.0]` for radius 2. The lifted call waits for the whole round | [FN-11][fn] |
| `has_shape(circle as Shape)` | `[true]` once the round has an area. A `Shape?` has the fields of `Shape`, each valid on its own | [EXPR-34][expr] |
| `fn first_rounds(shapes: ...Shape{2}) -> i64 {`<br>`let round = shapes[0] as Round`<br>`return count_if(round != null)` | 1 for a round first and 0 for a square. The null test of a cast of a pack's entry is known as the graph is built, so a `const` parameter takes it | [EXPR-34][expr], [FN-19][fn] |
| `fn fixed_radius(const shape: Shape) -> f64 => radius(shape)` | `[2.0]` for a `Round` of radius `2.0`: a constant keeps the struct it holds | [TIME-9a][time], [FN-3][fn] |
| `if !(BID in arg_keys(Ps)) && name == BID { fallback = value }` | In a loop over a quote's fields, use its bid when the named pack omits that key | [CTRL-16][ctrl], [GEN-17][gen] |
| `priced<3>(5)`, `priced(5, rate: 3)` | With `operator priced<const rate: f64>(lots: f64) -> f64`, both spellings give the candidate `3` as an `f64` | [GEN-8][gen], [EXPR-5][expr] |
| `scaled<3>(2.5)`, `scaled(2.5, by: 3)` | With `operator scaled<const by: T, T>(x: T) -> T`, `7.5`: `2.5` makes `T` an `f64`, and `3` is one. A candidate with `by: f64` and `x: i64` reports `impl.parameter` at `by` | [GEN-8][gen], [GEN-2][gen] |
| `sized_by<twice_of(RUNGS)>(3)`, `stepped(3, step: twice_of(RUNGS))`, `fixed_success(ok(1))`, `keep_fixed(advance(a))` | A `const fn` call with constant inputs or an `if` of constants can supply a generic value argument or a `const` parameter. With `requires advance(T) -> T` and `const a: T`, `next_fixed(3)` returns 4. A result constructor with constant inputs also supplies a `const` parameter | [GEN-8][gen], [GEN-16b][gen], [FN-1][fn] |
| `flag<(!(LEFT == RIGHT))>()` | A Boolean generic argument negates the comparison of two `any?` values. If both calls return `null`, the comparison is true and the flag is false | [EXPR-6][expr], [GEN-8][gen], [TYPE-14][types] |
| `flag<(!(LEFT == RIGHT) && (LEFT != OTHER))>()` | `&&` and `\|\|` join such comparisons in a Boolean generic argument, and short-circuit as elsewhere | [EXPR-6][expr], [GEN-8][gen] |
| `has_limit<3>()`, `has_limit<null>()` | A generic parameter declared `const limit: i64?` takes a payload or `null`. A comparison with `null` distinguishes them | [GEN-8][gen], [TYPE-14][types] |
| `is_on<TIGHT<3>()`, `is_on<(TIGHT > 3)>()`, `flag_count<TIGHT<3>() + 1 >(1)` | A comparison of constants as a generic argument. The first `>` closes the list, so put a greater-than comparison in parentheses. After the call, `>(1)` compares the sum with one | [GEN-14][gen] |
| `price_of<{"bid": 3, "ask": 4}>("ask")`, `levels<{1, 2}>()` | A dictionary or a set in braces is a constant for `const book: dict<str, i64>` or `const sizes: set<i64>`, by name too. `{1,}` is a set of one | [GEN-8][gen], [EXPR-9][expr] |
| `struct W<const A: i64 = B + 1, const B: i64 = C, const C: i64 = 2> { v: i64 }` | A default can name a later parameter. The bare type `W` resolves to `W<3, 2, 2>` | [GEN-2d][gen] |
| `struct LadderLots<const N: i64 = twice_of(RUNGS)> { lots: list<i64, N> }` | A `const fn` call or an `if` can compute a default. With `RUNGS` 2, the bare type `LadderLots` is `LadderLots<4>` | [GEN-2d][gen], [GEN-8][gen] |
| `sized_by<BOOK.legs[0].lots>(3)` | A part of a constant behind an `atomic` is a constant too: 12 with four lots | [TYPE-9][types], [UNIT-13][unit] |
| `weight_is<(weight * (if wide { BOOK.legs[0].lots } else { RUNGS }))>()` | An `if` of two `i64`s, a part among them, can stand beside an `f64` in a generic argument | [NUM-1][num], [GEN-8][gen] |
| `const fn same_lots(x: SameLots<(ROUND_LOT == ODD_LOT)>) -> SameLots<false> => x` | `==` of two struct constants is worked out in a type. One of structs that hold an abstract struct, an `any` or an optional struct is not | [OPS-2][ops], [UNIT-13][unit] |
| `const x: Boxed<T> = Boxed(value: make())`, `const x: T = pass<T>(make())` | With `x` omitted, `boxed_default<i64>()` gives `1` and `passed_default<str>()` gives `"x"`. The result type selects `make` | [GEN-2d][gen], [GEN-5][gen] |
| `const fn boxed_venues(xs: list<Venue>) -> any => xs` | HGraph boxes the list as one value. Core compares the held exchanges by their fields. A user-defined comparison on a descendant still prevents boxing. | [TYPE-8][types], [OPS-14][ops] |
| `tag_present()`, `tag_present<null>()` | The default `whole_number()` gives a present box holding a null `i64?`, so the first call gives `true`. An explicit `null` gives `false` | [GEN-2d][gen], [GEN-5k][gen], [TYPE-8][types], [TYPE-14][types] |
| `run_callback(called)`, `run_callback(called<three()>)`, `run_callback(wrapped_default)` | The bare reference reports `generic.unresolved` for `x`. The explicit reference gives `3`. The wrapper calls `called()`, which defaults to `x = three()` and gives `3` | [FN-17d][fn], [GEN-2d][gen] |
| `run_picker(callback_pick)`, `run_picker(callback_pick<3>)` | The bare operator reference reports `generic.unresolved` for public argument `n` even with a declared default. The explicit reference gives `3` | [FN-17d][fn], [GEN-2d][gen] |
| `pick(0)`, `outer()` | Both give `3`. The implementation inherits `x = three()` from its operator. The default `y = called()` takes the same value through a nested call | [GEN-2d][gen], [GEN-6g][gen] |
| `const on: bool = true \|\| probe(nothing<T>())` | `enabled<i64>()` defaults to `true`. Even the skipped call needs a candidate, so `enabled<str>()` rejects. `enabled<str, false>()` supplies its own value. | [UNIT-8][unit], [GEN-8d][gen], [EXPR-6][expr] |
| `struct Sized<const N: i64 = 2> requires any T in field_types(WeekRow) { T == list<i64, N> } { v: i64 }` | The bare type `Sized` takes N from the first field of `WeekRow` that fits, before the default. With a `marks: list<i64, 5>` it is `Sized<5>` | [GEN-2d][gen], [GEN-10b][gen] |
| `one_order<ORDERS>()` | With `ORDERS: list<Order>` holding one order, `const X: list<Order, 1>` gives the instance that order in a fixed list. A different length gives `type.mismatch`, even under `?`. No default | [TYPE-10][types], [GEN-13][gen] |
| `missing_batch()` | Defaults to `NO_BATCH`, a null optional pair. Gives `true` | [UNIT-8][unit], [TYPE-10][types] |
| `missing_batch(pair)` | A `list<i64, 2>?` fits a `list<i64>?` parameter without widening. A present pair supplies both entries. A missing pair stays null | [TYPE-10][types], [GEN-5][gen] |
| `applied(fn(n: i64) => n + 1, lots)` | A function written where an operator takes one, in a `const fn` too: value code where the candidate declares `f: const fn(...{Ps}) -> R`. It holds no `state`, `cache` or hook: `node.in_value_function` there, `node.in_composition` where a `fn` is expected | [FN-17][fn] |
| `let f = fn(n: i64) => n + 1` | Rejected with `function.value`, with `var` too: a local holds no function | [FN-17][fn] |
| `const fn(x: i64, x: i64) -> i64` | A callback signature with a repeated parameter name reports `name.duplicate` at the second `x`. Parameters may also be unnamed. | [FN-17][fn], [UNIT-5][unit] |
| `applied(apply_to_lots, lots, adjust: fn(n) => n + 1)` | The anonymous entry takes its input type, result type and kind from the callback parameter named `adjust` | [FN-8b][fn], [FN-17e][fn] |
| `transform(neg_, lots)` | A bare operator as a callback. The type of `lots` selects the candidate, even when a graph instance supplies that type | [FN-17][fn], [GEN-7][gen] |
| `read_lots(signed_lots, 5)` | A callback expecting `i64?` accepts an operator promising `i64?` whose integer implementation always returns `i64` | [FN-17][fn], [GEN-6][gen] |
| `passes(filled<i64, str>, (3, "east"))` | An operator as a callback with the types of its pack written. They stand where its input spreads the pack, here `cells: tuple<...Ts>` | [FN-17][fn], [GEN-8][gen], [GEN-10][gen] |
| `let adjusted = transform(fn(n) => n + 1, lots)` | The body supplies the open result type. A `return null` beside an `i64` return gives `i64?`. A part that still needs a type, such as `[]` in `fn(n) => ([], n)`, is rejected where written | [FN-17c][fn], [CTRL-10][ctrl], [GEN-2b][gen] |
| `enum Side { buy, sell }` | `Side.buy`, or `.buy` where a `Side` is expected | [TYPE-7][types] |
| `enum Code { first = 6 //{zero: policy} 2 }` | Integer division defaults to `.fail`. A named `ZeroPolicy` constant equal to `.nan` gives `operator.no_candidate` even when the divisor is nonzero | [TYPE-7][types], [NUM-12][num], [OPS-1][ops] |
| `native type Symbol { text: str }`, `native const fn symbol_of(text: str) -> Symbol` | A type whose values, `==` and hash are C++; `symbol.text` reads a property | [NATIVE-6][native] |
| `valid(quote)`, `all_valid(quote)` | It has a value, for a struct in one field; every field has | [TIME-9][time] |
| `fn all_there<T>(value: T) -> bool requires T in struct` | `all_valid(value)` of a generic input: the `requires` makes `T` a type with children | [TIME-9][time], [GEN-7][gen] |
| `all_valid(q.bid)` in `bids_there` | Each arm of `requires` leaves a bid with children. In the first, `V != Quote` leaves only `i64` for `V`, so `U != V` leaves `Order` for `U` | [TIME-9][time], [GEN-7][gen] |
| `quote: Quote` | A connection per field: a reader of `quote.bid` wakes for it alone | [TYPE-9][types] |
| `rows[0]` for `rows: list<i64>?`, `book["bid"]` for `book: dict<str, i64>?` | In a graph the selected position or entry has no value while its collection holds null. It ticks again when that child publishes | [TIME-9][time], [TYPE-9][types] |
| `quotes: list<Quote?>`, `quotes: list<Quote?, 2>`, `quotes[0].ask` | Each position holds a quote or its own null. A field of one ticks alone, and has no value while that position is null. As each position is optional, `all_valid(quotes)` is true while the list is valid: some position holds a value or a null, or it is a published empty `list<Quote?>` | [TYPE-9][types], [TIME-9][time] |
| `fn optional_bid(quote: Quote?) -> i64 => quote.bid` | Forward a field of a nullable connection. The field ticks alone, and is invalid while the quote holds null. Positions and slices of nullable tuples follow the same rule | [TIME-9][time], [GEN-21][gen] |
| `optional_bid(quote)` for `quote: Quote` | A connection of a struct or a tuple is taken where its nullable is expected. Each field keeps its own ticks, and the quote is never null | [TYPE-14][types], [TYPE-9][types] |
| `fn quotes_match(a: Quote?, b: Quote?) -> bool => a == b` | In a graph, compares two nullable structs whole each time either publishes. `true` for equal quotes and for two nulls, `false` for a null and a quote. It waits while a quote has only some of its fields. An input with no value counts as null. `!=` gives the opposite. | [OPS-2][ops], [FN-11][fn], [TIME-9][time] |
| `quote: atomic<Quote>` | Every tick carries a whole quote. A window in a struct field makes the payload invalid when the window is outside a `delta` argument. | [TYPE-9][types], [TYPE-12][types] |
| `count_one(r)`, `count_one(r.prices)`, `is_present<RecentPrices>(null)` | With `r: RecentPrices` and a window field `prices`, the generic value function rejects `r` with `type.not_ordinary`. It takes `r.prices` as a list. The type written with a `null` is rejected too. | [TYPE-11][types], [TYPE-12][types] |
| `let b: Base = Rows(n: 7, rows: [])` | A test local requires a whole value. The window in `Rows` gives `type.not_ordinary` even through its abstract parent `Base`. A graph can wire the connection. | [TYPE-12][types] |
| `sides: atomic<tuple<i64, i64>>?`, `sides[0]`, `sides[-1]` | The input may be omitted. A position of the tuple or of an `atomic<list<T>>` ticks with every whole publication. Negative positions count from the end | [TYPE-9][types], [TYPE-14][types], [EXPR-7][expr] |
| `lots: atomic<dict<str, Order>>`, `lots[name].lots` | An entry of an atomic dictionary, or a field of one, in a graph. The key may be a connection. It ticks with every whole publication and with the key. A key that is not there raises `value.missing_key` | [TYPE-9][types], [EXPR-7][expr], [GEN-21][gen] |
| `let order = lots[name]`, `order.lots` | The entry kept as a connection of its own, which follows the key. Its struct may have a field `atomic<S?>` or `atomic<S>?` | [TYPE-9][types], [EXPR-7][expr] |
| `Boxed<list<i64, unbounded>>`, `Boxed<list<i64>>` | Both give the same type. A list grows by default when you omit its size | [TYPE-10][types] |
| `struct Entry { part: tuple<i64, Boxed<atomic<Order>>> }` | `entry.part[1].value` is a whole order | [TYPE-9][types] |
| `sizes: atomic<list<i64>?>?`, `Depth<i64>(bid: bid, levels: null, sizes: null)` | A generic struct field with no value if left out or written `null`. A connected null is a value | [TYPE-5][types], [TYPE-14][types] |
| `levels: atomic<list<i64>?>`, `Depth<i64>(bid: bid, levels: null)` | The field is required. A written `null` makes it valid from the start | [TYPE-5][types], [TYPE-9][types], [TYPE-14][types] |
| `next: atomic<Node<T>?> = null` | One tick carries the rest of the chain. The default `null` marks its end | [TYPE-5][types], [TYPE-6][types], [TYPE-9][types] |
| `next: atomic<Chain>? = null`, `fn echo(c: Chain) -> Chain => c` | The next link is invalid by default. A supplied link carries the whole remaining chain | [TYPE-5][types], [TYPE-6][types], [TYPE-9][types] |
| `book: dict<str, atomic<Chain>>` | Each updated key carries a whole chain. An omitted link defaults to `null` | [TYPE-6][types], [TYPE-9][types], [TYPE-16][types] |
| `struct BidLevels<T> { levels: atomic<list<T>> }` | Each update supplies the whole list, even when empty. The field is required | [TYPE-5][types], [TYPE-9][types] |
| `next: atomic<Step?> = null` | A link to another step defaults to `null` | [TYPE-6][types], [TYPE-9][types] |
| `parts: atomic<list<Desks<T>>> = []` | One update carries all child desks. A leaf defaults to an empty list | [TYPE-5][types], [TYPE-6][types], [TYPE-9][types] |
| `side.is_buy`, `getattr_(side, "is_buy")` | On an enum value, both spellings can select a program's member candidate | [GEN-19][gen] |
| `getitem_<list<i64>, i64, i64>(sizes, 0)`, `getattr_<Quote, i64>(quote, "bid")` | The reads `sizes[0]` and `quote.bid` check the types you write. The first type guides inference for literals, constructors and nested calls. The last type names the result of the read | [GEN-8][gen], [GEN-19][gen] |
| `const fn second<C>(xs: C) -> i64 => getitem_(xs, 1)` | A generic candidate can admit this call. When `C` is a list, the instance reads `xs[1]` even if that candidate would return zero. The same holds in a graph | [GEN-7][gen], [GEN-19][gen] |
| `const fn first_lot<T>(xs: T) -> i64 requires T in {list<i64>, tuple<i64, str>} => xs[0]`<br>`const fn code_of<T>(x: T) -> str requires T in {Exchange, Depot} => x.code`<br>`const fn routing_code<T>(x: T) -> str requires !(T != Exchange && T != Depot) => x.code` | `first_lot` returns the first element. Both code readers return the supplied `code`, such as `"X"` for `Exchange(code: "X")`. Both requirements admit only `Exchange` and `Depot`. No default | [GEN-7b][gen], [GEN-19][gen] |
| `const fn depot_code<T>(x: T) -> str`<br>`requires !(T != Depot && T != Order) && T != Order => x.code`<br>`depot_code(Depot(code: "V"))` | Returns `"V"`. The last condition excludes `Order`, so only `Depot` needs a `code` field. No default | [GEN-3b][gen], [GEN-7b][gen], [GEN-19][gen] |
| `const fn opening_lot<...As{1:*}>(xs: tuple<...As>) -> i64`<br>`requires each A in types(As) { !(A != list<i64>) } => xs[0][0]`<br>`opening_lot(([4, 5], [6]))` | Returns `4`, the first lot in the first list. The pack needs at least one list. No default | [GEN-7b][gen], [GEN-10][gen], [GEN-19][gen] |
| `const fn with_first<T>(xs: T, lot: i64) -> T requires T in {list<i64>, tuple<i64, str>}`<br>`var next = xs`, `next[0] = lot` | A part of a generic value assigned. Each type that the `requires` lists has to take the assignment: with a `str` listed it rejects, as an element of one is read-only | [GEN-7b][gen], [GEN-20][gen] |
| `word[0]`, `word[-1]`, `data[0]`, `held<GREETING[0]>()` | A character of a `str`, as a `str`, or an octet of a `bytes`, as an `i64`. Read-only. An index outside raises `value.index_out_of_range`. One of a constant may be a generic value argument. There the checker rejects one outside that it can work out, of a `convert<bytes>` of a text and of `+` of such constants too. Of a constant that a function such as `paired()` makes, it raises when the program runs ([1041][i1041]). In a graph the index may be a connection. An unguarded nullable or `result` connection rejects, including when a generic instance determines that it is a connection | [EXPR-7][expr], [GEN-7][gen], [GEN-19][gen] |
| `data.is_contiguous`<br>`eval single_block(GREETING + GREETING)` | Whether the octets of a `bytes` are in one block. True for a constant and for a constant expression that reads no parameter and supplies a `const` argument, including a default | [TYPE-24][types], [FN-1][fn] |
| `requires T in {bytes, Packed}`<br>`=> getattr_(x, "is_contiguous")` | The same read by name, where the types listed are `bytes` and structs that have the field | [GEN-19][gen], [TYPE-24][types] |
| `const fn one() -> i64 => 1`<br>`row[one()]`, `xs[one()]` | For `row: tuple<i64, str>`, the second cell is a `str`. For `xs: list<i64, 1>`, position 1 is out of bounds and gives `list.index` | [EXPR-7][expr], [GEN-33][gen] |
| `{one(): 7, 1: 9}`, `{1, one()}` | The repeated 1 gives `dict.duplicate_key` in the dictionary and `set.duplicate_member` in the set | [EXPR-9][expr], [GEN-8c][gen] |
| `row[1:]`, `row[::-1]`, `pair[:one()]`, `(slice)(pair, 0, 1)` | The tuple of the positions taken ([an audit row's cells](../../examples/generic-stats/README.md)); of a `list<T, N>`, a fixed list where one is expected. The ends and the step are constants; an end outside is cut short, and a step of 0 rejects. In a graph, of a connection, `prices[-2:]` is the connections taken, a `list<T, M>`, and makes no node. A connection of a `result` has no children to select. | [EXPR-1][expr], [EXPR-35][expr], [GEN-19][gen], [GEN-21][gen] |
| `pair[1:]` for `pair: list<i64, 2>?` | A graph selects the second position as a `list<i64, 1>`. It has no value while the pair holds null. The omitted end is the list length | [GEN-21][gen], [TIME-9][time] |
| `entry: atomic<tuple<i64, str>?>`, `entry[1:]`, `slice(entry, 1)` | In a graph, both slices are `type.mismatch`, as the atomic may hold null. Read the tuple in a node, after a null test. The fields of a plain `tuple<i64, str>?` connection can be sliced | [GEN-21][gen], [EXPR-35][expr] |
| `word[:2]`, `data[1:3]`, `sizes[-2:]`, `sizes[first::by]` | What Python's slice takes, of a `str`, a `bytes`, a list or a window, in a `const fn` or a node; `null` is an end left out. No end is outside. A constant step of 0 rejects; one known as the program runs raises `numeric.out_of_range` | [EXPR-35][expr], [GEN-19][gen] |
| `sizes[:count]`, `levels[:depth]` | In a graph, of a connected `list<T>`, or by a connected `count`: a call each time one ticks. Of a connected `levels: list<T, N>` by a `const depth`, it is the connections taken, a `list<T>`, and ticks when one of those does. The call waits for an end and a step that are connections; an end of `i64?` with no value is one left out, and a step of `i64?` rejects. Not of a connection of a `list<T>?` or a `result` | [GEN-21][gen] |
| `slice{closed: .both}(sizes, 1, 3)` | The entry at the end too, where the walk comes to it; `.end`, `.neither`. In a graph it waits for a begin of `i64`, and for an end of `i64` beside one; not for an end alone, an `i64?` or a step | [IDX-10][idx] |
| `desk: Desk`, `map(twice, desk.sizes)` | A field may be a `dict` or a `set`, here `sizes: dict<str, i64>`: a connection of its own, which `map` takes | [TYPE-9][types] |
| `Quote(bid: bid, ask: 3)`, `(bid, ask)`, `[bid, ask]`, `{"bid": bid}` | In a graph, of a connection `bid`: one connection, each part the one it is given or a constant | [TYPE-5][types], [EXPR-9][expr] |
| `{bid, ask}`, `{name: bid}` | In a graph, members or keys that are connections: a node, once each has a value | [EXPR-33][expr] |
| `Side(n)`, `Side(name)` | The member with that number or name. An ordinary nullable or result argument reads its payload. | [TYPE-7][types] |
| `levels[at]`, `levels[-1]` | In a graph, of a connection `levels: list<T>`: the connection at that position, which moves with a connected `at` and with the length. Below zero counts from the end. Outside the list it has no value; of a `list<T, N>` that raises `value.index_out_of_range` | [EXPR-7][expr], [GEN-21][gen] |
| `quote.bid = price`, `bump(quote.bid)` | With an ordinary `var quote: Quote?`, writes the bid of the quote it holds. A null raises `value.null` after evaluating the right side or the call's arguments | [GEN-20g][gen], [FN-15][fn] |
| `next[1] = ask`, `next[1] += ask` | In a graph, of a `var next: list<T, N>`: the list with that position replaced. The index is ordinary | [EXPR-15][expr] |
| `next[symbol] = price`, `next[0] = price` | In a graph, replace a dictionary entry or a position of a growing list. When the key moves, the old entry returns to what the original holds | [GEN-21g][gen] |
| `next[level].lots = lots` | In a graph, of a `var next: dict<Level, Queue>` and a key `level: atomic<Level>` or `level: Level`: that entry with the field replaced | [GEN-21e][gen] |
| `count(prices)`, `delta_value(prices).updated` | Of the whole value held; what this cycle changed | [TIME-1][time], [END-3][end] |
| `first: Ts[FIRST]`, `change: delta<Ts[SECOND]>` in `Changes<...Ts>`<br>`has_change<rolling_window<f64, 3>>(null)` | With indices 0 and 1, `Changes<i64, rolling_window<f64, 3>>` holds an integer and a single arrival. The window occurs only under `delta`. Passing `null` gives `false` | [GEN-1a][gen], [GEN-17][gen], [TYPE-16][types] |
| `struct Ending<...Ts> { change: delta<Ts[LAST]> }`<br>`Ending<i64, rolling_window<f64, 3>>(change: 2.5)` | With `LAST` as -1, the last type of the pack: the field holds one arrival, `2.5` | [GEN-17][gen], [TYPE-16][types] |
| `samples: T`, `newest: delta<T>` in `struct Sampled<T>`<br>`delta<Sampled<rolling_window<f64, 3>>>(samples: 1.5, newest: 2.5)` | For a window `T`, `samples` holds its list and `newest` one arrival. The delta of each is an arrival. A connection of `Sampled<rolling_window<f64, 3>>` is **not yet** supported on hgraph ([1831][i1831]) | [TYPE-11][types], [TYPE-16][types] |
| `struct Slot<T> { value: delta<T> }` | `Slot<i64>` holds an integer. `Slot<set<str>>` holds the added and removed names | [TYPE-16a][types], [TYPE-3][types] |
| `struct Kept<T> { value: T }`, `kept: Kept<delta<set<str>>>` | A delta as the type argument. As a connection, `kept.value` carries each change whole | [TYPE-16][types], [TYPE-3][types] |
| `delta<Quote>(ask: 3)`<br>`const fn empty_change<T>() -> delta<T> => delta<T>()`<br>`empty_change<set<str>>()` | Write a change explicitly or construct it in a generic function. The type argument determines whether the delta has a constructor and which properties it takes. A window given as `T` in a generic `delta<T>` publishes its arriving value. | [TYPE-16][types], [GEN-1][gen] |
| `const fn kept_change() -> delta<atomic<Kept<f64>?>> => Kept(value: 1)` | The change holds a whole `Kept<f64>`. The expected payload makes `1` an `f64`. Without that context it defaults to `i64` | [GEN-2e][gen], [TYPE-16][types] |
| `fn membership_change(members: set<str>) -> delta<set<str>>` | Pass each change whole between nodes and read its properties downstream | [TYPE-16][types] |
| `delta<Quote>(bid: 1, removed: {"ask",})`<br>`delta<tuple<i64, i64>>(updated: (1, null), removed: {1,})` | A change that also takes a field's or a position's value.<br>`delta_value(q).removed` is what lost its value | [TYPE-16][types], [END-3][end] |
| `delta_value(pair).updated[0]` | The change of a tuple's first position; null where it has none | [TYPE-16][types], [END-3][end] |
| `ok_value(r)`, `err_value(r)`, `not_null(p)` | Values, or errors, of a `result`; values of a `T?`. The rest do not tick | [FILT-1][filt] |
| `not_null(rows)` for `rows: dict<str, i64>?`, `set<i64>?`, `list<i64>?` or `list<i64, 2>?` | Publishes the collection and skips null. No default value | [FILT-5][filt], [TYPE-9][types] |
| `let tag: any = if chosen { value }` | A missing branch gives `any?` when `value` is `any`. Reading it as `any` raises `value.null` when `chosen` is false | [TYPE-8][types], [CTRL-10][ctrl], [ERR-12][err] |
| `let r: result<i64, error> = ok(3)`<br>`r == ok(3)` | Both `ok` and `err` need the complete result type. The comparison gets it from `r`. An `any` annotation leaves it unspecified | [ERR-2][err] |
| `if is_err(r) { return 0 }`<br>`return r.value` | The read is valid when every path reaching it proves success, including guards inside separate branches | [ERR-3][err] |
| `let n: i64 = lots(300)`, `let p: i64? = lots(250)` | A `result` in value code: a failure is raised for `T`, `null` for `T?` | [ERR-15][err] |
| `get(prices, "b", 0)` | The entry or `0`; without the `0`, a `result` | [IDX-4][idx] |
| `prices["b"]` | The entry; in value code, a missing one raises `value.missing_key` | [IDX-4][idx] |
| `when all_valid(prices) { let r: result<i64, error> = prices["b"]`<br>`let r: result<i64, error>? = prices["b"]` | In a hook, a missing entry gives an `err` in either result slot. A nullable payload gets `null`. A plain payload read fails with `value.unset_read`. | [ERR-14][err] |
| `book: dict<Side, i64>`, `book[Side.buy]` | The entry of an enum. A struct, a tuple, a list or a set may be a key too, as in `rates[pair]` for a `dict<set<str>, i64>`; a `subscribe` takes a struct as an `atomic` | [TYPE-1][types], [SVC-42][svc] |
| `resting[level]` for `resting: dict<Level, i64>`, `level: atomic<Level>` | In a graph, the entry of the whole struct that the key holds. It moves with the key. A key `level: Level` selects the same entry | [GEN-21a][gen] |
| `outcomes: set<Outcome>` | A connection whose key is a struct with a `result` in it. The checker accepts it. Execution is **not yet** supported (#2873) | [TYPE-1][types] |
| `let held: set<Asset> = {asset,}` | An abstract key checks the concrete struct. If that struct holds an `f64`, the operation fails with `key.unstable`. A known unstable descendant also triggers a warning at the written key type | [TYPE-1][types] |
| `held: set<Bond with key {type, .id}>` | A key can select the actual struct and its identifier. The checker accepts this form. Execution is **not yet** supported (#3966) | [TYPE-25][types] |

| Write | Get | In hgraph | Rule |
| --- | --- | --- | --- |
| `convert<f64>(ticks)` | Lift an `i64` connection to `f64` on hgraph and `hgl-rust`. The infallible conversions between `i64`, `f64` and `bool` also lift | `float` | [OPS-6][ops], [FN-6][fn] |
| `format("{}={}", name, price)`, `format("{}", sizes)` | Text from a pattern that the compiler reads. In a value function and a hook, hgraph and `hgl-rust` take `i64`, `f64`, `bool`, `str`, `date`, `time`, `datetime`, `duration`, an enum, a type with a `convert` of its own, and a `?`, list, set, dictionary or tuple of these. In a graph, `hgl-rust` takes connections of these scalars, of an enum, of a set, of a dictionary of scalars or of structs, and of a struct, tuple or fixed list. There it refuses a `?` connection, a list that grows, a dictionary whose entries are or hold a fixed list, a `trigger`, or a call with no connection. `debug_print` there refuses a type with a `convert` of its own; `write(format(..))` does | `format_` | [FMT-2][fmt], [FMT-4][fmt], [FMT-5][fmt] |
| `make_set_(1, 2)`, `make_dict_(("a", 1))` | The set or the dictionary of its arguments, `{1, 2}` and `{"a": 1}` | none | [COLL-7][coll] |
| `len(sizes)` | How many a list, set, dictionary, `str` or `bytes` holds | `len_` | [COLL-1][coll] |
| `has(book, "a")`, `remove(next, "a")`, `remove(lots, len(lots))` | Of a dictionary or a set: whether it is there; taken out of a `var` or a `state`. The key may read what it is taken out of, and is evaluated first | `contains_`; none | [COLL-2][coll], [COLL-4][coll] |
| `sizes + more`, `sizes + 3`, `book + late`, `book - late`, `marks + gone`, `marks - gone` | Lists joined; an entry added at the end; dictionaries, the right one's entry kept for a key of both; the keys of `late` left out; sets, or a set and a member, together and apart | `add_`, `sub_` | [COLL-8][coll], [COLL-9][coll] |
| `pair + pair`, `pair * 2`, `-pair` | A tuple, part by part; `-`, `*`, `/`, `//` and `%` too, where each part has the operator and it gives the part's type | none | [OPS-15][ops] |
| `data += piece` | A `bytes`, as a `str`, built in place in a `var` | none | [TYPE-24][types] |
| `marks * {4,}`, `marks * {,}` | Your own `mul_` for a set and for a member: braces select the one for a set, as `mul_(marks, {4,})` does | none | [EXPR-9][expr], [EXPR-19][expr] |
| `quotes = 2`, `quotes += 3` | A mesh name is immutable. Either write gives `binding.immutable` | none | [EXPR-3][expr] |
| `var count: i64`<br>`count += {`<br>`    count = input`<br>`    2`<br>`}` | For a connection, the read precedes the assignment and gives `binding.unassigned`. An ordinary value can be initialized in the right operand. The same read order applies to a captured `seed` in `nested_count` once the call determines its category | none | [EXPR-3][expr], [EXPR-18][expr] |
| `point += ({x: 1.0})` | A keyed right operand takes its struct type from the operator candidate | none | [EXPR-10][expr], [EXPR-18][expr] |
| `items[0] += if late { return items } else { piece }` | An element of a list of them, built in place. The `return` leaves the function first, and the element as it was | none | [EXPR-18][expr], [CTRL-10][ctrl] |
| `contiguous(data + data)` | The same `bytes` in one block of memory | none | [OPS-16][ops] |
| `const fn diff(n: i64) -> f64 => n - 9007199254740992.0` | `diff(9007199254740993)` gives `1.0`. Mixed `i64` and `f64` addition, subtraction, multiplication and division round the result once to `f64`, ties to even | division defaults to `.ieee` | [NUM-1][num], [NUM-2][num], [NUM-3][num] |
| `abs(-3)` | 3 | `abs_` | [NUM-13][num] |
| `sqrt(9.0)` | 3.0 | none | [NUM-14][num] |
| `let boxed: any = 3` | An owned value with its exact type, including window bounds in a list of deltas. HGraph refuses boxes containing a struct with program-defined equality. | `object` | [TYPE-8][types] |
| `let kind: Type = type(42)` | A type as a value. Its text lists key fields in declaration order and uses value text for dates, times, datetimes and tenors. A `str` argument is written as `{:?}` writes it: `type(Coded<"a\u{0}">(value: 1))` gives `Coded<"a\u{0}">`. | `type_`, of the value held | [TYPE-18][types] |
| `let seen = shape`<br>`type(tag_of(key, seen))` | In a hook with `shape: atomic<T>?` and `T in {Round}`, the query uses the held `Round` through its alias. An `i64` key selects the candidate returning `i64`. | `type_` of the selected result | [TYPE-18][types], [FN-12][fn], [ERR-14][err] |
| `0xFF`, `1_000_000`, `"\u{e9}"` | A number in hexadecimal, `0b11` in binary; one with its digits in groups; a character by its number | as in Python, but `"\u00e9"` | [LEX-22][lex], [LEX-23][lex], [LEX-24][lex] |
| `const poem: str = """` | A text of several lines, less the indentation of the closing `"""` | `"""` | [LEX-25][lex] |
| `Marked<i64>(value: 5, ticked: true)` | In value code, what `{*}` writes as `*5` | none | [FMT-9][fmt] |

## Also not yet

| Write | What is missing | Rule |
| --- | --- | --- |
| `first_price(pair)` | A connection of a `list<T, N>` given to a `list<T>` of a node or a graph: its run is **not yet** ([1045][i1045]). A `const fn` takes it, once every entry is there | [TYPE-10][types] |

[coll]: https://github.com/hhenson/hgl_core/blob/main/spec/collection-operations.md
[ctrl]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/control-flow-and-sources.md
[end]: https://github.com/hhenson/hgl_core/blob/main/spec/temporal-endpoints.md
[err]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/errors-and-diagnostics.md
[expr]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/expressions-and-bindings.md
[filt]: https://github.com/hhenson/hgl_core/blob/main/spec/value-filters.md
[fmt]: https://github.com/hhenson/hgl_core/blob/main/spec/formatting.md
[map]: https://github.com/hhenson/hgl_core/blob/main/spec/mapping.md
[fn]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/functions-and-phases.md
[gen]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/generics-and-operators.md
[idx]: https://github.com/hhenson/hgl_core/blob/main/spec/indexing-and-members.md
[lex]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/source-text.md
[num]: https://github.com/hhenson/hgl_core/blob/main/spec/numeric-operators.md
[ops]: https://github.com/hhenson/hgl_core/blob/main/spec/scalar-operators.md
[svc]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/services-and-adaptors.md
[time]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/temporal-model.md
[native]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/native-boundaries.md
[unit]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/units-and-names.md
[types]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/types-and-values.md
[i1041]: https://github.com/hhenson/hgl-compiler/issues/1041
[i1045]: https://github.com/hhenson/hgl-compiler/issues/1045
[i4056]: https://github.com/hhenson/hgl-compiler/issues/4056
[i1831]: https://github.com/hhenson/hgl-compiler/issues/1831
