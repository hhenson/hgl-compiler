# HGL cheat sheet

For somebody who has forgotten the spelling. The code is in [tested sources](cheat-sheet/).
**Not yet** is what the present release refuses, with its issue. **In hgraph** is the name there, in Python unless it says C++; "none" where it has no such form.

## Native commands

Use `hgl run . --optimise full` to build and run at the highest optimisation
level. See the [checked payments desk example](../examples/payments-desk/README.md).

## Which spelling

| Spelling | What it is | Why |
| --- | --- | --- |
| `(one_more)(3)` | A call with a grouped function name | It selects the same declaration as `one_more(3)` ([EXPR-1][expr], [FN-17][fn]) |
| `map{join: .outer}(sum, bids, asks)` | An option: braces after the name | It sets how the call works and is no input ([EXPR-10][expr], [FN-18][fn]) |
| `conflate(wire("go"))` | A form: it goes around the call | It changes how that call is received; `burst` is the other ([SVC-16][svc]) |
| `wire.status` | A property: after a dot | It reads what is there already, and has no arguments ([SVC-17][svc]) |

## Options in braces

| Write | Get | Default | Rule |
| --- | --- | --- | --- |
| `map{join: .outer}(sum, bids, asks)` | Keys in any; `.left` in the first | `.inner`: in all | [MAP-5][map] |
| `map{join: .outer}(first_of, bids, asks)` | `first_of(bid: i64?, ask: i64?)`, a `const fn`, takes null for a key it does not have | | [MAP-2][map], [MAP-8][map] |
| `map{keys: names}(sum, bids, asks)` | These keys, and no `join` | from `join` | [MAP-5][map] |
| `map{key: "name"}(label, bids)`, `map{key: "at"}(placed, items)` | The parameter that takes the key; over a list the position, which is an `i64` | `"key"` | [MAP-9][map] |
| `reduce{associative: true}(plus, items)`, `reduce(add_, items)` in `added<const N: i64>` | Any grouping for an associative reduction. A generic fixed-size list with `requires N != 0` can be reduced without a start value. For `list<T, 0>`, the result is the start value where given, else no value. Set and dictionary reductions permit any order and require the commutative law, which can come from the callback | the function's, as `add_` has | [RED-2][map], [RED-3][map], [RED-4][map], [GEN-7b][gen] |
| `reduce(digits, items, 0)` | In order, from a start value. For an exact member type, skip gaps and keep published nulls. Passing gaps as null to a nullable callback on a growing list of nonnullable elements awaits hgl_core#871 | | [RED-2][map], [RED-5][map] |
| `a +{invalid: .identity} b` | One side is enough; `-` too | both needed | [TADD-1][tadd] |
| `a /{zero: .error} b` | `.error` a `result`, `.fail` raises; for an `f64` result also `.ieee`, `.nan`; `//`, `%` too | `.ieee` for an `f64` result (`/` of two `i64` too), else `.fail` | [NUM-3][num], [NUM-12][num] |
| `a =={abs: 0.5} b`, `a =={rel: 0.01} b` | Equal within a tolerance; `!=` too | `0.0`: exact | [NUM-4][num] |
| `impl const fn and_{lenient: bool}(lhs: bool, rhs: bool) -> bool`, `live &&{lenient: true} (bid // size > 1)` | Configured `&&` and <code>&#124;&#124;</code> evaluate the left side, the settings, then the right side. The left side guards nothing. Use a plain `&&` or an `if` to guard the division. | a plain `&&` stops at a false left side in value code | [EXPR-20][expr], [EXPR-6][expr], [EXPR-13][expr] |
| `requires eq_{abs: f64}(T, T) -> bool` | A generic body may use `==` with `abs` | a warning at a use whose options it leaves out | [GEN-16][gen] |
| `requires convert{invalid: STRICT}(T) -> i64` | A module constant supplies a generic value option | The candidate’s default when omitted | [GEN-16][gen] |
| `london =={utc: true} utc` | The same instant, whatever the zone | `false` | [TYPE-2][types] |
| `convert<i64>{invalid: .fail}("12")` | `.error` a `result`, `.fail` raises | `.error` | [OPS-8][ops] |
| `convert<i64>{rounding: .half_even}(2.5)` | `.floor`, `.ceiling`, `.half_up`, `.half_down` | `.truncate` | [OPS-8][ops] |
| `convert<bytes>{size: 2, invalid: .fail}(258)` | An `i64` in that many octets; `signed: true` too. `convert<i64>` reads it back | `size` is needed | [OPS-7][ops] |
| `convert<i64>{order: .little, invalid: .fail}(data)` | The octet of least weight first | `.big` | [OPS-7][ops] |
| `convert<i64>{nan: 0}(0.0 / 0.0)` | What a NaN becomes | a NaN fails | [OPS-8][ops] |
| `join{separator: ", "}("a", "b")` | `"a, b"` | `" "` | [OPS-11][ops] |
| `day +{calendar: Weekdays()} 1B` | Which days are business days | `Weekdays()` | [TEN-5][ten] |
| `day +{rolling_rule: Rolling.modified_following} 1M` | `Rolling.following`, `Rolling.preceding`<br>or `Rolling.modified_...` of each | not moved | [TEN-8][ten], [TYPE-7][types] |
| `format{require_valid: false, not_valid: "-"}("{} {}", a, b)` | A missing value written, as this text | `true`, `"<not valid>"` | [FMT-8][fmt] |
| `format{ticked: "!"}("{*} {*}", a, b)` | The mark `{*}` puts on what ticked | `"*"` | [FMT-9][fmt] |
| `format{sample: 2}`, `format{trigger: beat}`, `format{sample: 1}("open {engine_time:%H:%M}")` | Each second line; one as `beat` ticks; with no inputs, one as the graph starts | `1`; when an argument ticks | [FMT-8][fmt] |
| `format{print_delta: false}("{}", book)` | Whole, not the change; **not yet** ([core 423][c423]) | `true` | [FMT-8][fmt] |
| `debug_print{trigger: beat, sample: 10, require_valid: true}("a is {}", a)` | As `format`, but it takes no `not_valid` or `ticked`. `hgl check --deny debug-print` [rejects each call](architecture/cli.md#checks-a-project-can-switch-on) | the same, but `require_valid: false` | [DBG-4][dbg], [DBG-5][dbg] |
| `price{path: "venue.b"}(symbol)` | That instance of the service | the unnamed one | [SVC-3][svc] |
| `approve{timeout: 5s}(cost)` | How long to wait for the reply | the declaration's | [SVC-7][svc] |
| `burst{max_burst: 2}(wire("go"))` | At most so many arrivals in a cycle | all that wait | [SVC-16][svc] |
| `venue{reset: again(venue.status)}(symbols)` | A tick restarts a failed native adaptor | never | [SVC-47][svc] |
| `bind{max_pending: 500, max_status_pending: 50} socket{host: "venue.example"}` | How much may wait; native adaptors only | `10_000` ([CSVC-10][csvc]), `100` | [SVC-20][svc], [SVC-44][svc] |
| `eval{length: 2s}`, `run{length: 500ms}`, `inject run_config{length: 3s}` | The run: `start`, `end` or `length`. An application injects | to the last event; `run` from now, until stopped | [CRUN-2][crun], [RUN-6][run] |
| `n //={zero: .fail} 2` | On an assignment; **not yet** ([core 187][c187]) | the operator's | [ASG-2][asg] |
| `log{base: 10}(value)` | For the standard library; **not yet** ([std 1][s1]) | | |
| `const fn scaled{by: i64 = 2}(n: i64) -> i64` | An option of your own | what you declare | [FN-18][fn] |

## Services

| Declare | Call | Adaptor reads; assigns | Rule |
| --- | --- | --- | --- |
| `export feed`<br>`fee() -> i64` | `fee()` (a file-level declaration can continue across one line break after `feed`) | nothing; `fee = 5` | [SVC-4][svc] |
| `export subscribe price(symbol: str) -> i64` | `price(symbol)` | `price.keys` supplies keys one step later when a service output depends on them. The selected wiring decides | [SVC-5][svc], [SVC-23][svc] |
| `export request approve{timeout: duration = 1s}(cost: i64) -> response<i64, i64>` | `approve(cost)`: a `response`, its `.request` and its `.outcome`, a `result` | `approve.requests`; a dictionary of results | [SVC-6][svc], [SVC-7][svc] |
| `export request place{timeout: duration = 1s}(order: atomic<Order>) -> response<atomic<Order>, i64>` | `place(order)`: a struct is sent whole, as an `atomic` | `place.requests`; a dictionary of results | [SVC-42][svc], [TYPE-9][types] |
| `export publish audit(event: Event)` | `audit(event)`, which gives nothing | `audit.event`, a dictionary by client; nothing | [SVC-9][svc] |
| `channel wire(command: str) -> i64` | `wire("go")`, only in an adaptor’s body itself, at most once per adaptor graph. An ordinary `if` or `switch` counts only the chosen branch. A temporal one counts every branch. | what was sent; the arrivals | [SVC-13][svc], [SVC-40][svc] |

| Write | Get | Rule |
| --- | --- | --- |
| `adaptor`<br>`desk{rate: i64} serves fee { fee = rate }` | An adaptor with options and a graph that assigns the feed. At file scope its name may follow one line break | [SVC-10][svc] |
| `serves fee, price, approve` | Several, served by that one graph, which assigns each | [SVC-10][svc] |
| `let number = applied(fn(base: i64) => base + members(price.keys), 10)`, `fee = number` | In an adaptor that serves `price`, a function given to a call can read `price.keys`. The call gives a connection, which a `let` can hold and an output can take | [SVC-9][svc], [FN-6][fn] |
| `channel maybe<T>(send: atomic<T>?)`, `adaptor numbers serves maybe<i64> { }` | `maybe<i64>` sends an `i64?`. For a struct, `?` marks an omittable argument. The compiler rejects that instance | [SVC-41][svc], [TYPE-9][types], [TYPE-14][types] |
| `channel venue(symbols: atomic<set<str>>) -> f64`, `native`<br>`adaptor`<br>`socket{host: str} serves venue` | At file scope one line break may follow each of `native` and `adaptor`. A channel served in C++ has no body here. It is sent a scalar, or a collection, a tuple or a struct of them, each as a C++ value. A token with an offer tells the C++ when the program is done with it ([example](../examples/venue-link/README.md)) | [SVC-30][svc] |
| `channel book(symbols: atomic<set<str>>) -> dict<str, f64>` | Of a dictionary, a set, a list, a struct or a nullable, the C++ offers what changed. Offers that wait and change different keys, members, positions or fields arrive as one | [SVC-16][svc], [SVC-30][svc] |
| `bind`<br>`services::office{prices: {"VOD.L": 71}} at "venue.b"` | At file scope the target may follow one line break. In a named test keep a bare `bind` and its target on the same line, as in `bind office{prices: {"VOD.L": 71}} at "venue.b"`. The path selects which calls use the adaptor | [SVC-11][svc] |
| `wire("go")` | One arrival a cycle, in order: 1, then 2, then 3 | [SVC-16][svc] |
| `burst(wire("go"))` | All that wait, as one list of deltas: 1, 2, 3 | [SVC-16][svc] |
| `conflate(wire("go"))` | All that wait, merged; of a scalar the newest: 3 | [SVC-16][svc] |

## Values

| Write | Get | Rule |
| --- | --- | --- |
| `const fn limits_by_rule() -> LimitsByRule => {if: 1, max: 2}` | Construct the expected struct by its field names. A field name may be a reserved word | [TYPE-5][types], [LEX-9][lex] |
| `struct Order { lots: i64 }` | A type of your own; `Quote` has two fields, `bid` and `ask`, a line each | [TYPE-4][types] |
| `eq_(order, {lots: 3})` | The same comparison as `order == ({lots: 3})`. The first argument gives the literal its `Order` type. | [EXPR-19][expr], [TYPE-5][types] |
| `abstract struct Shape { area: f64 }`, `struct Round : Shape { radius: f64 }` | A parent, which has no values of its own, and a struct that inherits its fields | [TYPE-3][types] |
| `struct Frame : values::Shape { inner: atomic<values::Shape?> = null }`<br>`struct Group : values::Shape { parts: dict<str, atomic<values::Shape>> = {:} }` | A struct that can hold its own kind by way of a parent in another module, which the field names inside an `atomic`. The field can be null or empty, so that the values end. On hgraph, connect one as `atomic<Group>` or `atomic<values::Shape>`, not as a plain `Group` | [TYPE-6][types] |
| `shape: atomic<Shape>` | Each tick carries a whole descendant. An `atomic<Round>` connection fits here. | [TYPE-3][types], [TYPE-9][types] |
| `shapes: dict<str, atomic<Shape>>`, `sample: atomic<ShapeSample>` with `shape: Shape` | On hgraph, a dictionary entry carries a whole descendant, and a whole sample carries its shape together with its other fields. Read the declared fields with `shapes["main"].area` or `sample.shape.area`. | [TYPE-3][types], [TYPE-9][types] |
| `const fn wider<T>(a: T, b: T) -> T requires T is Shape`, `a.area` | Any type that is a `Shape`: in the body `a.area` reads the field directly and a `T` goes where a `Shape` does; the result is still a `Round` | [GEN-3][gen], [GEN-7][gen] |
| `spread({1, 2})`, `Limits(sizes: {"a": 1})` | Braces write a set or a dictionary. Given to a `set<T>` or a `dict<K, T>`, their entries say what `T` and `K` are. In nested collections, nonempty entries or branches supply the types for an empty `[]`, `{:}` or `{,}` beside them | [EXPR-9][expr], [GEN-2][gen] |
| `limits == Limits(sizes: {"a": 1})`, `newer(limits, Limits(sizes: {"a": 1}))` | A constructor that writes no types takes those of the struct before it, as an operand or as the argument that decided the `T`: for a `limits: Limits<str, f64>` the `1` is an `f64`. Written first, `Limits(sizes: {"a": 1})` is a `Limits<str, i64>` and `==` takes no such pair | [GEN-2][gen] |
| `if T is Round { shape.radius } else { 0.0 }` | A test of a type: each type a `T` is given has one branch, and only that branch is checked | [CTRL-16][ctrl] |
| `if shape is Round { shape.radius } else { 0.0 }` | A test of the struct a value holds, which `shape` then is. In a graph it asks a connection. hgl-rust runs that one alone so far ([4056][i4056]) | [EXPR-34][expr] |
| `shape as Round` | The value as a `Round?`, null for another shape | [EXPR-34][expr] |
| `fn radius(shape: Shape) -> f64`, `radius(circle)` | A graph keeps the `Round` it is given for a `Shape`: `shape as Round` gives its connection back, known as the graph is built. A node has the fields of `Shape` alone | [TIME-9a][time], [EXPR-34][expr] |
| `if !(BID in arg_keys(Ps)) && name == BID { fallback = value }` | In a loop over a quote's fields, use its bid when the named pack omits that key | [CTRL-16][ctrl], [GEN-17][gen] |
| `priced<3>(5)`, `priced(5, rate: 3)` | With `operator priced<const rate: f64>(lots: f64) -> f64`, both spellings give the candidate `3` as an `f64` | [GEN-8][gen], [EXPR-5][expr] |
| `sized_by<twice_of(RUNGS)>(3)`, `stepped(3, step: twice_of(RUNGS))` | A `const fn` or an `if` of constants where a call needs a constant: a generic value argument, or a `const` parameter in value code or a hook | [GEN-8][gen], [FN-1][fn] |
| `flag<(!(LEFT == RIGHT))>()` | A Boolean generic argument negates the comparison of two `any?` values. If both calls return `null`, the comparison is true and the flag is false | [EXPR-6][expr], [GEN-8][gen], [TYPE-14][types] |
| `flag<(!(LEFT == RIGHT) && (LEFT != OTHER))>()` | `&&` and `\|\|` join such comparisons in a Boolean generic argument, and short-circuit as elsewhere | [EXPR-6][expr], [GEN-8][gen] |
| `has_limit<3>()`, `has_limit<null>()` | A generic parameter declared `const limit: i64?` takes a payload or `null`. A comparison with `null` distinguishes them | [GEN-8][gen], [TYPE-14][types] |
| `price_of<{"bid": 3, "ask": 4}>("ask")`, `levels<{1, 2}>()` | A dictionary or a set in braces is a constant for `const book: dict<str, i64>` or `const sizes: set<i64>`, by name too. `{1,}` is a set of one | [GEN-8][gen], [EXPR-9][expr] |
| `struct W<const A: i64 = B + 1, const B: i64 = C, const C: i64 = 2> { v: i64 }` | A default can name a later parameter. The bare type `W` resolves to `W<3, 2, 2>` | [GEN-2d][gen] |
| `struct Sized<const N: i64 = 2> requires any T in field_types(WeekRow) { T == list<i64, N> } { v: i64 }` | The bare type `Sized` takes N from the first field of `WeekRow` that fits, before the default. With a `marks: list<i64, 5>` it is `Sized<5>` | [GEN-2d][gen], [GEN-10b][gen] |
| `applied(fn(n: i64) => n + 1, lots)` | A function written where an operator takes one, in a `const fn` too: value code where the candidate declares `f: const fn(...{Ps}) -> R`. It holds no `state`, `cache` or hook: `node.in_value_function` there, `node.in_composition` where a `fn` is expected | [FN-17][fn] |
| `const fn(x: i64, x: i64) -> i64` | A callback signature with a repeated parameter name reports `name.duplicate` at the second `x`. Parameters may also be unnamed. | [FN-17][fn], [UNIT-5][unit] |
| `applied(apply_to_lots, lots, adjust: fn(n) => n + 1)` | The anonymous entry takes its input type, result type and kind from the callback parameter named `adjust` | [FN-8b][fn], [FN-17e][fn] |
| `transform(neg_, lots)` | A bare operator as a callback. The type of `lots` selects the candidate, even when a graph instance supplies that type | [FN-17][fn], [GEN-7][gen] |
| `read_lots(signed_lots, 5)` | A callback expecting `i64?` accepts an operator promising `i64?` whose integer implementation always returns `i64` | [FN-17][fn], [GEN-6][gen] |
| `passes(filled<i64, str>, (3, "east"))` | An operator as a callback with the types of its pack written. They stand where its input spreads the pack, here `cells: tuple<...Ts>` | [FN-17][fn], [GEN-8][gen], [GEN-10][gen] |
| `let adjusted = transform(fn(n) => n + 1, lots)` | The body supplies the open result type. A `return null` beside an `i64` return gives `i64?`. A part that still needs a type, such as `[]` in `fn(n) => ([], n)`, is rejected where written | [FN-17c][fn], [CTRL-10][ctrl], [GEN-2b][gen] |
| `enum Side { buy, sell }` | `Side.buy`, or `.buy` where a `Side` is expected | [TYPE-7][types] |
| `native type Symbol { text: str }`, `native const fn symbol_of(text: str) -> Symbol` | A type whose values, `==` and hash are C++; `symbol.text` reads a property | [NATIVE-6][native] |
| `valid(quote)`, `all_valid(quote)` | It has a value, for a struct in one field; every field has | [TIME-9][time] |
| `quote: Quote` | A connection per field: a reader of `quote.bid` wakes for it alone | [TYPE-9][types] |
| `fn optional_bid(quote: Quote?) -> i64 => quote.bid` | Forward a field of a nullable connection. The field is invalid while the quote holds null. Positions and slices of nullable tuples follow the same rule | [TIME-9][time], [GEN-21][gen] |
| `quote: atomic<Quote>` | Every tick carries a whole quote. A window in a struct field makes the payload invalid when the window is outside a `delta` argument. | [TYPE-9][types], [TYPE-12][types] |
| `count_one(r)`, `count_one(r.prices)`, `is_present<RecentPrices>(null)` | With `r: RecentPrices` and a window field `prices`, the generic value function rejects `r` with `type.not_ordinary`. It takes `r.prices` as a list. The type written with a `null` is rejected too. | [TYPE-11][types], [TYPE-12][types] |
| `sides: atomic<tuple<i64, i64>>?`, `sides[0]`, `sides[-1]` | The input may be omitted. A position of the tuple or of an `atomic<list<T>>` ticks with every whole publication. Negative positions count from the end | [TYPE-9][types], [TYPE-14][types], [EXPR-7][expr] |
| `lots: atomic<dict<str, Order>>`, `lots[name].lots` | An entry of an atomic dictionary, or a field of one, in a graph. The key may be a connection. It ticks with every whole publication and with the key. A key that is not there raises `value.missing_key` | [TYPE-9][types], [EXPR-7][expr], [GEN-21][gen] |
| `let order = lots[name]`, `order.lots` | The entry kept as a connection of its own, which follows the key. Its struct may have a field `atomic<S?>` or `atomic<S>?` | [TYPE-9][types], [EXPR-7][expr] |
| `struct Entry { part: tuple<i64, Boxed<atomic<Order>>> }` | A tuple field with a whole order in a generic struct: `entry.part[1].value` ticks with each order | [TYPE-9][types] |
| `sizes: atomic<list<i64>?>?`, `Depth(bid: bid, sizes: null)` | A field that may be left out. A written `null` leaves it with no value, as omission does. A connected null is a value of it | [TYPE-5][types], [TYPE-14][types] |
| `next: atomic<Step?> = null`, `struct Desks { parts: atomic<list<Desks>> = [] }` | A struct that holds its own kind. Each such field ticks whole | [TYPE-6][types], [TYPE-9][types] |
| `side.is_buy`, `getattr_(side, "is_buy")` | On an enum value, both spellings can select a program's member candidate | [GEN-19][gen] |
| `getitem_<list<i64>, i64, i64>(sizes, 0)`, `getattr_<Quote, i64>(quote, "bid")` | The reads `sizes[0]` and `quote.bid` check the types you write. The first type guides inference for literals, constructors and nested calls. The last type names the result of the read | [GEN-8][gen], [GEN-19][gen] |
| `const fn second<C>(xs: C) -> i64 => getitem_(xs, 1)` | A generic candidate can admit this call. When `C` is a list, the instance reads `xs[1]` even if that candidate would return zero. The same holds in a graph | [GEN-7][gen], [GEN-19][gen] |
| `word[0]`, `word[-1]`, `data[0]`, `held<GREETING[0]>()` | A character of a `str`, as a `str`, or an octet of a `bytes`, as an `i64`. Read-only. An index outside raises `value.index_out_of_range`. One of a constant may be a generic value argument. There the checker rejects one outside that it can work out, of a `convert<bytes>` of a text and of `+` of such constants too. Of a constant that a function such as `paired()` makes, it raises when the program runs ([1041][i1041]). In a graph the index may be a connection. An unguarded nullable or `result` connection rejects, including when a generic instance determines that it is a connection | [EXPR-7][expr], [GEN-7][gen], [GEN-19][gen] |
| `data.is_contiguous`<br>`eval single_block(GREETING + GREETING)` | Whether the octets of a `bytes` are in one block. True for a constant and for a constant expression that reads no parameter and supplies a `const` argument, including a default | [TYPE-24][types], [FN-1][fn] |
| `requires T in {bytes, Packed}`<br>`=> getattr_(x, "is_contiguous")` | The same read by name, where the types listed are `bytes` and structs that have the field | [GEN-19][gen], [TYPE-24][types] |
| `row[1:]`, `row[::-1]`, `pair[:1]`, `(slice)(pair, 0, 1)` | The tuple of the positions taken ([an audit row's cells](../examples/generic-stats/README.md)); of a `list<T, N>`, a fixed list where one is expected. The ends and the step are constants; an end outside is cut short, and a step of 0 rejects. In a graph, of a connection, `prices[-2:]` is the connections taken, a `list<T, M>`, and makes no node. A connection of a `result` has no children to select. | [EXPR-1][expr], [EXPR-35][expr], [GEN-19][gen], [GEN-21][gen] |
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
| `count(prices)`, `delta_value(prices).updated` | Of the whole value held; what this cycle changed | [TIME-1][time], [END-3][end] |
| `struct Slot<T> { value: delta<T> }` | `Slot<i64>` holds an integer. `Slot<set<str>>` holds the added and removed names | [TYPE-16a][types], [TYPE-3][types] |
| `struct Kept<T> { value: T }`, `kept: Kept<delta<set<str>>>` | A delta as the type argument. As a connection, `kept.value` carries each change whole | [TYPE-16][types], [TYPE-3][types] |
| `delta<Quote>(ask: 3)`<br>`const fn empty_change<T>() -> delta<T> => delta<T>()`<br>`empty_change<set<str>>()` | Write a change explicitly or construct it in a generic function. The type argument determines whether the delta has a constructor and which properties it takes. A window given as `T` in a generic `delta<T>` publishes its arriving value. | [TYPE-16][types], [GEN-1][gen] |
| `fn membership_change(members: set<str>) -> delta<set<str>>` | Pass each change whole between nodes and read its properties downstream | [TYPE-16][types] |
| `delta<Quote>(bid: 1, removed: {"ask",})`<br>`delta<tuple<i64, i64>>(updated: (1, null), removed: {1,})` | A change that also takes a field's or a position's value.<br>`delta_value(q).removed` is what lost its value | [TYPE-16][types], [END-3][end] |
| `delta_value(pair).updated[0]` | The change of a tuple's first position; null where it has none | [TYPE-16][types], [END-3][end] |
| `ok_value(r)`, `err_value(r)`, `not_null(p)` | Values, or errors, of a `result`; values of a `T?`; the rest do not tick | [FILT-1][filt] |
| `let tag: any = if chosen { value }` | A missing branch gives `any?` when `value` is `any`. Reading it as `any` raises `value.null` when `chosen` is false | [TYPE-8][types], [CTRL-10][ctrl], [ERR-12][err] |
| `let r: result<i64, error> = ok(3)`<br>`r == ok(3)` | Both `ok` and `err` need the complete result type. The comparison gets it from `r`. An `any` annotation leaves it unspecified | [ERR-2][err] |
| `if is_err(r) { return 0 }`<br>`return r.value` | The read is valid when every path reaching it proves success, including guards inside separate branches | [ERR-3][err] |
| `let n: i64 = lots(300)`, `let p: i64? = lots(250)` | A `result` in value code: a failure is raised for `T`, `null` for `T?` | [ERR-15][err] |
| `get(prices, "b", 0)` | The entry or `0`; without the `0`, a `result` | [IDX-4][idx] |
| `prices["b"]` | The entry; in value code, a missing one raises `value.missing_key` | [IDX-4][idx] |
| `when all_valid(prices) { let r: result<i64, error> = prices["b"]`<br>`let r: result<i64, error>? = prices["b"]` | In a hook, a missing entry gives an `err` in either result slot. A nullable payload gets `null`. A plain payload read fails with `value.unset_read`. | [ERR-14][err] |
| `book: dict<Side, i64>`, `book[Side.buy]` | The entry of an enum. A struct, a tuple, a list or a set may be a key too, as in `rates[pair]` for a `dict<set<str>, i64>`; a `subscribe` takes a struct as an `atomic` | [TYPE-1][types], [SVC-42][svc] |
| `outcomes: set<Outcome>` | A connection whose key is a struct with a `result` in it. The checker accepts it. Execution is **not yet** supported (#2873) | [TYPE-1][types] |
| `let held: set<Asset> = {asset,}` | An abstract key checks the concrete struct. If that struct holds an `f64`, the operation fails with `key.unstable`. A known unstable descendant also triggers a warning at the written key type | [TYPE-1][types] |
| `held: set<Bond with key {type, .id}>` | A key can select the actual struct and its identifier. The checker accepts this form. Execution is **not yet** supported (#3966) | [TYPE-25][types] |

## Time

| Write | Get | Rule |
| --- | --- | --- |
| `@2026-07-24`, `@12:00` | `date`, `time` | [LEX-11][lex] |
| `@2026-07-24T12:00Z`, `@2026-07-24T12:00+04:00` | `datetime`, an instant | [LEX-11][lex] |
| `@2026-07-24T12:00` | `civil_datetime`: no zone, no instant | [LEX-11][lex] |
| `@2026-07-24T12:00[Europe/London]`, `@1883-11-02T00:03:58[America/New_York]` | `zoned_datetime`: a repeated hour's first, a skipped one moved on. A historical offset can print seconds (such as `-04:56:02`). It is no compile-time constant, nor is one computed from it: `hour_of<zoned>()` rejects. Write the offset where one is needed | [LEX-12][lex], [TYPE-2][types] |
| `@2026-07-24T12:00 + 100s` | Add a duration. A sign immediately after an offsetless date-time begins an offset if at least two digits follow it | [LEX-18][lex] |
| `@2026-07-24T12:00+01:00[Europe/London]` | The same, its offset checked; a written offset stays whole minutes (`±HH:MM`) | [LEX-12][lex], [LEX-19][lex] |
| `day.year`, `noon.hour`, `getattr_(day, "month")` | A part, an `i64`: `year`, `month`, `day`; `hour`, `minute`, `second`, `microsecond`. Read-only. A `date` has the first three, a `time` or a `zoned_time` the last four, the others all seven | [TYPE-2][types], [IDX-8][idx] |
| `offset.hour`, `written.hour` | 8 and 12: a `datetime` is read in UTC, a `zoned_datetime` in its zone | [TYPE-2][types], [IDX-8][idx] |
| `fn month_of(trade: date) -> i64 => trade.month` | In a graph, a tick each time the date ticks, with an equal month too. Of a connection of a `date?` it rejects: test for `null`, or read it in a node | [EXPR-7][expr], [GEN-19][gen] |
| `1h30m`, `500ms` | `duration`: `d` `h` `m` `s` `ms` `us` | [LEX-13][lex] |
| `3M`, `1B` | `tenor`: `Y` `M` `W` `D`, or `B` business days | [LEX-28][lex] |
| `rolling_window<f64, 3>`, `rolling_window<f64, 3, 2>` | The last 3 ticks, read once it holds 3; read from 2 | [TYPE-11][types] |
| `rolling_window<f64, 2s, 0s>` | The last 2 seconds, read from the first tick | [TYPE-11][types] |
| `let window = convert<rolling_window<f64, 3>>(price)` | A window of the written sizes, by your own `impl fn convert<T, Max, Min>(value: T) -> rolling_window<T, Max, Min>` | [GEN-8][gen], [TYPE-11][types] |
| `rolling_window<f64?, 3, 1>`, `rolling_window<set<i64>, 3, 1>` | A price that can be null: a null takes its place and counts. A set, list, dictionary or tuple is held whole | [TYPE-11][types] |
| `struct Asks { prices: rolling_window<f64?, 3, 1> }` | The same window as a struct's field: `asks.prices` keeps each arrival, a null too | [TYPE-9][types], [TYPE-11][types] |
| `struct Recent<T> { fills: rolling_window<T, 3, 1> }`, `Recent<list<tuple<i64, i64>>>` | A type argument gives the element. Each list is held whole | [TYPE-9][types], [TYPE-11][types] |
| `prices: rolling_window<f64, 3, 1>?`, `Quoted(bid: bid)` | A window field that may be left out. It then has no value | [TYPE-5][types], [TYPE-14][types] |
| `fn count_held(prices: rolling_window<f64, 3, 2>?) -> i64 => len(prices)` | Count the held readings once the window reaches its minimum. An omitted window gives no count | [TYPE-11][types], [TYPE-14][types], [FN-12][fn] |
| `delta_value(xs).size_modified`, `eval length_change(xs: null)` | Of `xs: list<rolling_window<i64, 2>>?`: the list's new length where this cycle changed it (2 for a list cut from 3 to 2), otherwise null. In a test, a bare `null` leaves the input out, and `[null]` rejects. The same holds of a list of structs that have a window. A `list<i64>?` can publish a null: its delta has just `value`, and it takes `[null]` | [TYPE-14][types], [TYPE-16][types], [TST-5][tst] |
| `const fn sum_a(prices: dict<str, list<f64>>) -> f64 => total(prices["a"])` | Pass a dictionary of windows to a value function. Each valid window must reach its minimum before the function receives the lists | [TYPE-11][types], [FN-12][fn] |
| `fn sum_recent(price: f64) -> f64 => total(recent(price))` | Pass the window that an operator gives to a value function that takes a list. It waits for the window's minimum | [GEN-5c][gen], [FN-12][fn] |
| `from_two(price)[-1]` | The newest value of a window, in a graph too; `[0]` the oldest. Waits for its minimum. Read the same way of a `rolling_window<...>?` parameter, `prices[-1]`: never, if it is left out | [TYPE-11][types], [GEN-21][gen] |
| `fn previous(price: f64) -> f64 {`<br>&nbsp;&nbsp;`state held: f64? = null`<br>&nbsp;&nbsp;`when { let before = held`<br>&nbsp;&nbsp;&nbsp;&nbsp;`held = price`<br>&nbsp;&nbsp;&nbsp;&nbsp;`if before != null { return before } } }` | A node and its `state`, kept between ticks.<br>It gives the value before: there is no `lag` ([std 1][s1]) | [TIME-6][time] |
| `inject out`<br>`when modified(price) { out[name] = price }` | One entry of the result, and the others stay; `out[0] = price` a position of a list, `out.bid = price` a field, `out[name].bid = price` a field of an entry. On hgraph, and an entry of a dictionary or a field of one on hgl-rust | [TIME-7][time] |
| `out = price`<br>`if price < 0.0 { invalidate(out) }` | A node's result cleared, after a write or alone.<br>A write after `invalidate(out)` in one evaluation is an error | [TIME-7][time] |
| `out.bid = 1.0`<br>`invalidate(out.ask)` | One field's value cleared, as `invalidate(out[1])` does a position's. The others stay | [END-11][end] |
| `last_modified(out)` | When a node's result last changed, before this evaluation: its own writes do not move it.<br>`modified(out)` and `delta_value(out)` are errors | [TIME-9][time] |

## Branches

| Write | Get, and from a branch not taken | Rule |
| --- | --- | --- |
| `if c { a } else { b }` | In a graph, one branch runs, the other stops.<br>A change ticks with the value held | [CTRL-2][ctrl], [CTRL-13][ctrl] |
| `if c { scaled(a, by: 6 // d) } else { a }` | In a graph, `6 // d` is worked out once, before the run, though the branch may never run; so is a `get` or `put` there. A failure ends the run at startup | [FN-3][fn], [FN-9][fn] |
| `let marks: list<i64, 2> = [bid, ask]`<br>`if c { latest(marks) }` | A branch reads a list, struct or tuple made outside it of separate connections, with the values held as it starts | [CTRL-2][ctrl], [EXPR-9][expr], [EXPR-15][expr] |
| `if c { a }` | In a graph, no tick, and not valid | [CTRL-3][ctrl] |
| `if big { 100 }` | In value code, a `T?`: `null` | [CTRL-10][ctrl] |
| `if tier == 1 { 10 } else if tier == 2 { 20 }` | In value code, a `T?`: `null` where no condition holds | [CTRL-10][ctrl] |
| `let rate = if a { 1.5 } else if b { 2 } else { 3 }` | In value code, infers `f64` for the whole conditional and widens the integers in the nested arms | [CTRL-10][ctrl], [EXPR-5][expr] |
| `let kept = if size < 0 { return 0 } else { size }` | In value code, the other arm's value: `return` leaves the function | [CTRL-10][ctrl] |
| `let z = { if cond { return y }`<br>`x }`<br>`return z + 1` | The graph returns `y` while `cond` is true. Only the other branch binds `z` to `x` and adds one. | [CTRL-5][ctrl], [CTRL-10][ctrl] |
| `if q != null { q.bid } else { 0 }` | Of a `q: Quote?`, in a graph too: where it is not `null`, `q` is a `Quote` | [ERR-12][err], [TYPE-14][types] |
| `fn has_quote(q: Quote?) -> bool => q != null` | A graph publishes whether each nullable quote is present | [ERR-12][err], [TYPE-14][types] |
| `x != null && x > 3`<br><code>x == null &#124;&#124; x > 3</code><br>`q != null && ({ let current = q`<br>`current.bid > 3 })` | In a graph, a null test guards the remaining comparisons, including a field read through a block's `let` | [EXPR-6][expr], [ERR-12][err] |
| `(if gate { null } else { null }) == null` | In value code, evaluates the condition and tests the selected null. No payload type is needed | [ERR-12][err], [TYPE-14][types], [CTRL-10][ctrl] |
| `let leg = what.leg`<br>`if leg != null { return worth(leg, spot) }` | The guard narrows `atomic<Leg?>` to `atomic<Leg>` in the call. The graph takes the fallback on a null publication | [ERR-12][err], [TYPE-9][types] |
| `not_null(what.leg)` | Keeps the `atomic<Leg>` connection and skips null publications | [FILT-5][filt], [TYPE-9][types] |
| `fn ack(x: tuple<>?) -> bool => x != null` | A presence-only nullable connection: `()` is present, `null` is absent | [TYPE-14][types] |
| `if open { return }`<br>`return x` | In a graph with a result, a bare `return` publishes nothing while that path runs; reaching the end with no value is `return.missing` | [CTRL-14][ctrl], [FN-7][fn] |
| `switch side { case .buy: { return a } default: { return b } }` | The matching arm runs. If a temporal selector loses its value, the arm stops. Even the same value starts a fresh arm when it returns. | [CTRL-2][ctrl], [CTRL-6][ctrl] |
| `switch b { case true: return 1 case false: return -1 }` | An ordinary nullable or result selector reads its payload. | [CTRL-12][ctrl] |
| `switch muted { case true: return default: return x }` | The next label can follow a bare `return` on the same line. This graph publishes nothing while muted. | [LEX-6][lex], [CTRL-6][ctrl], [CTRL-14][ctrl] |
| `case .buy: { return a }` | One arm, for this constant | [CTRL-6][ctrl] |
| `default: { return b }` | Any other; with none, fails: `switch.unmatched` unless every enum member or both `bool` values have a `case` | [CTRL-6][ctrl] |
| `switch key { case 0: return x`<br>`default: let y = x + 1 }`<br>`return (fn(v: i64) => v + y)(x)` | The default binds `y` in the surrounding block. The anonymous call captures it on the path that reaches the call. | [CTRL-6][ctrl], [UNIT-12][unit], [FN-14][fn] |

## Loops

| Write | Get | Rule |
| --- | --- | --- |
| `for size in sizes { total += size }` | In value code, each member of a list or a set | [CTRL-12][ctrl] |
| `for name, size in book { total += size }` | Of a dictionary, its key and value | [CTRL-12][ctrl] |
| `for name in row { if T is i64 && name == "bid" { return row.bid } }` | The field name is constant in each pass. The instance checks only the branch selected for that field. | [CTRL-15][ctrl], [CTRL-16][ctrl], [GEN-7j][gen] |
| `[for name in row: name]`, `[for name, value in row: value]` | A list in field order. Every pass must give the same entry type. An empty struct needs a list context. A struct connection gives a fixed-size list. | [EXPR-17][expr], [EXPR-9][expr], [TYPE-10][types] |
| `each T in field_types(S) { each F in field_types(T) { F != bytes } }` | A helper called on each field can rely on its own fields excluding `bytes`. | [GEN-10][gen], [GEN-7][gen] |
| `for name in row { if name == Key { return row.bid } }` | Where `Key` is a generic value parameter of type `str`, the instance compares it with each field name and checks the selected branch. | [CTRL-16][ctrl], [GEN-7j][gen] |
| `for k in arg_keys(Ps) { total += position<k>() }` | Each positional pack key is a constant `i64` that can supply a generic value argument. | [CTRL-16][ctrl], [GEN-8][gen], [GEN-17][gen] |
| `for price in pair { total = total + price }`, `[for price in pair: twice(price)]` | In a graph, over a connection of a `list<T, N>`: the body `N` times, as the graph is built | [CTRL-7][ctrl], [CTRL-15][ctrl], [EXPR-17][expr] |
| `flag: bool, const route: i64`<br>`switch route { default: let saved = item + 1 }`<br>`if flag { saved } else { item }` | The case of the ordinary switch binds `saved` for the comprehension entry tail | [EXPR-17][expr], [UNIT-12][unit], [CTRL-15][ctrl] |
| `flag: bool, route: i64`<br>`switch route { default: let saved = item + 1 }`<br>`if flag { saved } else { item }` | Reading a temporal switch's case binding in the entry tail is **not yet** supported ([#1042][i1042]). The target reports `build/target.unsupported` at the switch | [EXPR-17][expr], [UNIT-12][unit], [CTRL-15][ctrl] |
| `[for size in sizes: size + offset]` | In a graph, over a `const sizes: list<T>`: an entry for each, as the graph is built | [EXPR-17][expr] |
| `width([for i in 0..<3: i])` | For a parameter `list<i64, N>`, the three passes give `N` its value. A runtime bound cannot supply `N` | [EXPR-17][expr], [GEN-5d][gen] |
| `const LOTS: dict<str, i64> = {"a": 1, "b": 2}`<br>`[for name, size in LOTS: size]` | In value code, the two entries of the constant make a `list<i64, 2>` where one is expected | [EXPR-17][expr], [UNIT-13][unit] |
| `[for i in 0..<n: offset + i]` | In a graph, `n` a `const` parameter or a local: a `list<T>` with no size.<br>With a compile-time constant for `n`, a `list<T, N>` | [EXPR-16][expr], [EXPR-17][expr] |
| `[for i in 0..<2: legs[i]]`<br>`for i in 0..<2 { if i == 0 { total = total + legs[i] } }`<br>`for i in 0..<5000 { if i < 2 { subtotal = subtotal + xs[i] } }` | In a graph, over a range of constant bounds, `i` is a constant in each unrolled pass. It indexes a tuple, and an `if` on it checks only the selected branch.<br>When a `for` statement needs more than 4096 passes, the compiler reads `i` as an ordinary `i64`. Here the runtime guard keeps the index within `xs: list<f64, 2>`. | [CTRL-16][ctrl], [EXPR-16][expr], [EXPR-7][expr] |
| `for name, price in prices { debug_print("{}: {}", name, price) }`, `[for price in prices: twice(price)]` | In a graph, over a connection of a `list<T>`, `set<T>`, `dict<K, V>` or tuple: refused, `for.sequence`.<br>Use `map`, for a list, a set or a dictionary | [CTRL-7][ctrl], [CTRL-15][ctrl] |
| `map(twice, prices)` | In a graph, of a list or a dictionary: a child for each member, started as it enters and stopped as it leaves | [MAP-1][map], [MAP-7][map] |
| `map(letters, names)` | Of a `set<str>`, where `letters` takes a `str`: a child for each member, and a dictionary by member. A dictionary or `keys` may stand beside the set | [MAP-2][map], [MAP-5][map] |
| `quote: atomic<Quote>?`, `map(bid_spread, quotes, reference: reference)` | Each child gets one quote and the whole reference connection. The atomic input's `?` allows omission. An ordinary `i64?` can publish `null` | [MAP-2][map], [TYPE-14][types], [UNIT-8][unit] |
| `quote: atomic<Quote>? = Quote(bid: 5)` | Left out, the input is a constant of its default, valid from the start | [UNIT-8][unit], [FN-3][fn] |
| `map(note, prices)` | Of a function that gives no result, over a list or a dictionary: a statement, with a child for each member too | [MAP-10][map] |

## When something fails

`let seen = capture(f, x)` is hgraph's `try_except_(f, x)`, `try_except` in Python. It wires `f(x)` in a child graph of its own.
`seen.value` is its normal output, hgraph's `out`. `seen.error` ticks each time an evaluation in it fails, hgraph's `exception` ([ERR-7][err]).

A failure stops the captured part and discards its state and pending wakes.
The next input tick starts a fresh part with the other inputs sampled.
Use `capture{restart: false}` to leave it stopped ([ERR-8][err], [spec 645][p645]).

As it runs on hgraph:

```hgl
const fn checked(value: i64, attempt: i64) -> result<i64, error> {
    if value < 0 { return err(error(message: "negative input", code: "lots.negative")) }
    return ok(attempt)
}

# A node that counts its evaluations. It fails where `checked` gives an `err`,
# as its own result is an `i64`.
fn attempt_number(value: i64) -> i64 {
    state attempt: i64 = 0
    when {
        attempt += 1
        return checked(value, attempt)
    }
}

fn values(value: i64) -> i64 {
    let seen = capture(attempt_number, value)
    return seen.value
}
fn failures(value: i64) -> error {
    let seen = capture(attempt_number, value)
    return seen.error
}

test a_captured_failure {
    let negative = error(message: "negative input", code: "lots.negative")
    assert eval values(value: [8, -1, _, 9]) == [1, _, _, 1]
    assert eval failures(value: [8, -1, _, 9]) == [_, negative, _, _]
}
```

| Cycle | 1 | 2 | 3 | 4 |
| --- | --- | --- | --- | --- |
| `value` | 8 | -1 | no tick | 9 |
| `seen.value` | 1 | no tick | no tick | 1 |
| `seen.error` | no tick | `"negative input"` | no tick | no tick |

The new instance counts from 1 again. After cycle 2 `seen.error` stays valid, with its last error.

| Not captured | What happens | Rule |
| --- | --- | --- |
| `start { share = 100 // divisor }` | A failure at start-up leaves every `capture` and ends the run | [ERR-8][err] |
| `stop {` | So does a failure at stop | [ERR-8][err] |
| `when { return checked(value, value) }` | In a node that gives a `result`, an `err(...)` is data: `seen.value` ticks it, `seen.error` does not | [ERR-7][err] |

| With a `map` | What a failure ends | What restarts | hgraph's form |
| --- | --- | --- | --- |
| `map(guarded, book)`, a `capture` in `guarded` | That member alone: the others go on, in the same cycle too | That member on its next input tick | `map_` of a graph with a `try_except` |
| `capture(map, attempt_number, book)` | The whole `map`, with the state of every member. One error, with no key | All current members on the next input tick | `try_except` round the `map_` |
| `map(guarded_error, book)` | As the first, and it gives the errors by key | As the first | `exception_time_series` of a `map_` |

| Write | Get | In hgraph | Rule |
| --- | --- | --- | --- |
| `let seen = capture(attempt_number, value)` | A failure as a tick, and the run goes on. In a graph only | `try_except_`; of one node, `exception_time_series` | [ERR-7][err] |
| `if show { code_seen(seen.error) } else { "hidden" }` | In a branch, either connection of a capture made outside it. The capture runs on while no branch reads it | `switch_` given that output | [ERR-7][err], [CTRL-2][ctrl] |
| `saved(take, seen.value)` | Where the captured call has a `ref` result, the connection it returned: `saved` keeps the bid after `best` moves to the ask | `out` keeps the value. A `REF[TS[int]]` beside it gives a `ref` reader the connection | [ERR-7][err], [FN-16][fn] |
| `capture{restart: false}(attempt_number, value)` | `restart` is `true` unless written. With `false` no new instance starts and `seen.error` ticks once. `seen.value` keeps following an outside endpoint returned by reference. Otherwise it keeps its last value without a tick. | none | [ERR-8][err] |
| `seen.error` | An `error`: its `.message`, its `.code` or null, and its `.context`, the node, the phase and the time | `NodeError` | [ERR-4][err] |
| `result<i64, error>` | A value or a failure, as data | none | [ERR-2][err] |
| `ok(attempt)`, `ok(quote)` | A success that holds the value. Of a connection, as `quote` is, it waits until the value is whole, each required field valid, and is cleared, with no failure, once it no longer is | none | [ERR-2][err], [ERR-15][err] |
| `err(error(message: "negative input", code: "lots.negative"))` | The failure of one. By itself it stops nothing | none | [ERR-2][err], [ERR-4][err] |
| `is_err(seen.value)` | Whether it is a failure; `is_ok` is the other | none | [ERR-3][err] |
| `lots_found(value) == null` | In a graph, of a `result<i64?, error>`: true for a failure and for a success that holds null. The failure ends nothing | none | [ERR-15][err] |
| `let checked_value: i64 = checked(value, value)` | How a failure is raised: an `err` taken where its value is expected. There is no `raise` to write | `raise` | [ERR-5][err], [ERR-15][err] |
| `expect lots > 0 raises "lots.negative"` | A check of each call, before the body, that raises this code. A call whose constants make it false is refused with the code where it is compiled | an `if` and a `raise` | [FN-20][fn] |
| `errors { "lots.negative" }` | Declare a module's own codes here. Use `"impl.unmatched"`, `"graph.instance_limit"`, `"struct.unknown"` and `"mesh.circle"` directly in `error(...)`. Declaring any of them gives `name/error_code.duplicate` | none | [ERR-16][err], [GEN-42][gen], [TIME-9a][time], [MESH-10][mesh] |
| `assert raises("lots.negative") { doubled(-1) }` | In a test, a failure that nothing captures | `pytest.raises` | [TST-10][tst] |
| `assert eval failures(value: [8, -1, _, 9]) == [_, negative, _, _]` | In a test, one that is captured: its message and code are compared, its `.context` is not | `eval_node` | [ERR-4][err] |

## Tests

| Write | Get | Rule |
| --- | --- | --- |
| `module sheet.tests` | [This manifest](cheat-sheet/hgl.toml) includes `tests.hgl` through `source = ["."]`. Each `source` or `tests` entry must resolve to a directory within the manifest's tree, even through links. For one file, use `hgl check tests.hgl`. | LIB-6, LIB-12 |
| `use curves.points::{basis_points, flat, points_of}`, `assert points_of(flat()) == 300` | A module of the [library](cheat-sheet/curves/hgl.toml) `curves`, which the manifest names by its `path`. A library's modules begin with its name, and a project adds none to those of a library it uses. A file has a `use` only of [libraries its own manifest names](architecture/cli.md#project-roots). `curves` brings the library [`units`](cheat-sheet/units/hgl.toml), and `flat` gives a type of it: that needs no entry, and a `use units.rate::{Rate}` here would be `import.undeclared_library`. A build fetches a missing `git` library at its locked commit unless `--offline` is given. [`hgl libraries`](architecture/cli.md#listing-libraries) lists them | LIB-7, LIB-11, LIB-12, LIB-16 |
| `test whole { assert 7 // 2 == 3 }` | A test can check values and `eval` a graph. An `assert` outside a test's own statements, in a helper say, is `assert.position`. The [JSON report](architecture/runner.md#case-results) identifies this case as `whole` in `sheet.tests`. | [TST-3][tst], [TST-15][tst] |
| `const fn costed() -> i64 => 1` inside `test imported_helper` | The helper reports `name.duplicate` if any part of the module imports `costed` or uses it as an import alias. | [UNIT-12][unit], [TST-2][tst] |
| `assert tick_label(100) == "regular"`, `assert eval tick_label([100, 102]) == ["regular", "high"]` | On hgraph and hgl-rust, check a value function directly or over a trace | [FN-6][fn], [TST-4][tst] |
| `assert eval doubled(value: [7, _, 9]) == [14, _, 18]` | One cell per microsecond. `_` is no tick. On `hgl-rust`, compare literal numeric, Boolean, text and calendar traces | [TST-6][tst] |
| `assert eval fee() == [7]` | On hgraph, evaluate the feed directly against the adaptor bound at the default path | [TST-5][tst], [SVC-3][svc] |
| `assert eval{length: 2s} doubled(value: [0s: 7, 3s: 9]) == [0s: 14]` | Times count from the start. The end is exclusive | [TST-7][tst], [TST-8][tst] |
| `assert eval doubled(value: [0us: 7]) != [@1970-01-01T00:00Z: 14]` | A timed expectation can name an absolute time before the run starts. This assertion passes because the timestamps differ | [TST-4][tst], [TST-7][tst] |
| `let seen = eval doubled(value: [7, _, 9])` | Compare the trace or pass it to a `const fn`, including a selected operator candidate such as `ticks(seen)`. Storing it in a collection reports `trace.escape`. Binding it with `var` reports `trace.variable` | [TST-3][tst] |
| `assert raises("numeric.division_by_zero") { eval divides([1, 0]) }` | The run fails with this code and cleanup succeeds on both targets | [TST-10][tst] |
| `run{length: 500ms} prices()` | Real time, in an `integration_test` only | [TST-17][tst] |
| `eval beats()` | An application's run, simulated; `run` is in real time | [RUN-3][run] |
| `eval paced(square, 3)` | An entry may take a function, named or written there. `--arg` replaces its other arguments only | [RUN-1][run], [FN-1][fn] |
| `eval replay(market::Side.buy)` | `--arg value=.sell` uses the enum inferred by the entry, even when the application names it only through the module alias `market`. | [RUN-2][run], [TYPE-7][types] |
| `eval third(value: [1.0]) =={abs: 0.01} [0.33]` | A trace within a tolerance; **not yet** ([core 718][c718]) | [TST-4][tst] |
| `eval pulse(beat: [true, _, true])` | A `signal`: `true` is a tick, and nothing else but `_` is a cell | [TST-5][tst] |
| `eval basket_seen(basket: [Basket(legs: {"x": Share(id: "A")})])` | A constructor in a trace takes ordinary field values. A field of type `dict<str, atomic<Share>>` takes a dictionary of `Share` values | [TYPE-9][types], [TST-5][tst] |

## Source documentation

| Write | Get | Rule |
| --- | --- | --- |
| `/** Evaluates an entry that takes a function. */` before `application sheet.chosen` | Documents the application file. | [SDOC-1][sdoc] |
| `Notes for display:` followed by an indented body | A standalone paragraph can introduce an authored heading. A continuation such as `follows:`, a list item such as `- modes:`, and a quote such as `> quote:` keep their Markdown structure. | [SDOC-3][sdoc], [SDOC-7][sdoc] |
| `Examples:`, `~~~hgl` | Indent the whole fence four spaces under `Examples:` to make it a test. An outdented fence ends the section: it and the `hgl` fences after it are display-only, and each `hgl` opener warns. Start a prose paragraph at the margin first to show a fence without a warning. | [SDOC-3][sdoc], [SDOC-9][sdoc] |
| `` /** Checks `whole_lots`. */ `` before `test documented_lots {` | In private HTML documentation, the code span links to `whole_lots` in that named test. | [SDOC-8][sdoc], [SDOC-10][sdoc] |
| `` /** Uses `double_lots`. */ `` | In HTML documentation, the code span links to both the value and temporal functions named `double_lots`. | [SDOC-8][sdoc], [FN-4][fn] |

## In a node

| Write | Get | In hgraph | Rule |
| --- | --- | --- | --- |
| `fn cost(price: i64, lots: i64) -> i64 => nodes::costed(price, lots)` | A graph: no `when`, `state` or `yield` | `@graph` | [FN-2][fn] |
| `when modified(price) && valid(lots) { return price * lots }` | A node: a tick of `price` alone wakes it | `@compute_node`, `active=`, `valid=` | [TIME-3][time] |
| `when { return price * lots + 1 }` | A scalar node calculates on each tick. On hgraph and hgl-rust, integer overflow and integer division by zero report the operator’s line | `@compute_node` | [FN-7][fn], [ERR-17][err] |
| `when modified(price) && valid(price, open) { if open { return price } }` | The open flag must be valid and true for a price tick to publish. The flag itself is passive. Works on hgraph and hgl-rust | `@compute_node`, `active=`, `valid=` | [TIME-3][time], [TIME-4][time] |
| `when valid([])` | Runs whatever is valid; with no `valid` there, each input must be | `valid=()` | [TIME-4][time] |
| `let now = price`, `if valid(now) { return now }` | Another name of the input `price`, read where it is used. `let held = book` then needs the guard of `held["a"]`, as `book["a"]` does. A null or tag test counts for the name it tests. `var now = price` and `let now: i64 = price` read the value there | `valid` on the input | [ERR-14][err], [TIME-4][time] |
| `let c = items[0].bid`, `if valid(c) { return c }` | Hold a pack entry's child and read it under its guard | `valid` on the child | [TIME-4][time], [ERR-14][err] |
| `let copy = items`, `if modified(copy[0]) { return delta_value(copy[0]) }` | Read the first packed input’s change under its own guard, through an alias | `modified` and `delta_value` on the entry | [FN-19][fn], [TIME-4][time], [END-3][end] |
| `last_modified(items[0])` | Read a packed input's last publication time. It is `null` before the input first publishes | Timestamp of the entry | [FN-19][fn], [TIME-9][time], [END-6][end] |
| `fn constrained_bid<T>(q: T) -> i64 requires T == Quote`, `when valid(q.bid) && valid([]) { return q.bid }` | Query and read a field of a constrained generic input under its own guard | `valid` on the child | [GEN-7][gen], [TIME-1][time], [TIME-9][time] |
| `fn named_bid<T, const f: str>(q: T) -> i64 requires T in {Quote}`, `when valid(getattr_(q, f)) && valid([]) { return getattr_(q, f) }` | Guard the child named by a generic constant and read it once valid | `valid` on the child | [GEN-8][gen], [GEN-19][gen], [TIME-9][time] |
| `when valid(book["a"].bid) { return book["a"].bid }` | Read one field of a dictionary’s entry under its own guard. On hgraph, the entry’s other fields and the other entries may have no value yet | `valid` on the child | [TIME-1][time], [TIME-9][time], [TYPE-9][types] |
| `let b = w.item.bid`, `if valid(b) {`<br>`let change = delta_value(w.item)` | The guard on an inferred child alias also admits its parent's delta | `valid` on the child | [ERR-14][err], [TIME-9][time] |
| `when valid(h.parts) {`<br>`let p = h.parts`<br>`return (fn() -> bool { return p == null })()` | A function called immediately can test a list through its child alias. The test returns true if the list has a gap | Check whether the whole list is available | [ERR-14][err], [FN-14][fn] |
| `fn told(price: i64)` | A node with no result (a sink). Stays live even in an unread branch, `capture` or `map`, where what a kept child returns also runs (and can fail), while an unread node with a result is wired out | `@sink_node` | [FN-2][fn], [FN-3][fn] |
| `fn retain<T>(input: T) { when modified([]) { } }` | A generic sink keeps its input live without waking. It works on hgl-rust for `i64`, `f64` and `bool`, including through a direct graph call whose result is unread | `@sink_node`, `active=()` | [GEN-2][gen], [FN-3][fn], [TIME-3][time] |
| `yield 1s: 1` | A source: a value, so long after the last | `@generator` | [SOURCE-1][ctrl], [SOURCE-2][ctrl] |
| `start { append(seen, 0) }`, `stop { write("done\n", .err) }` | Run once, as the node starts and as it stops | `@f.start`, `@f.stop` | [TIME-5][time] |
| `valid()`, `modified()` | Select every temporal input. In `start` they reject with `input.lifecycle` if the node has a temporal input. `valid([])` and `modified([])` select none | `valid`, `modified` | [TIME-3][time], [TIME-5][time] |
| `cache seen: list<i64> = []` | As `state`, but made anew at each start and never recorded | `STATE`; for `state`, `RECORDABLE_STATE` | [TIME-6][time] |
| `append(seen, price)`, `extend(seen, [price, price])` | One entry, or each of a list, put at the end of a `var`, `state` or `cache` | none | [LIST-1][list], [LIST-2][list] |
| `inject scheduler`, `schedule(scheduler, 2us, tag: "poll")` | A wake after a duration or at a `datetime`; the tag's last one replaces it | `SCHEDULER`, `.schedule` | [CAP-4][cap] |
| `when scheduled() { return "woken" }` | The handler for that wake | `.is_scheduled_now` | [TIME-9][time] |
| `un_schedule(scheduler)`, `un_schedule(scheduler, tag: null)`, `un_schedule(scheduler, tag: "poll")`, `reset(scheduler)` | An omitted or null tag cancels the earliest untagged pending wake, if any. A string cancels the wake under that tag. `reset` cancels all pending wakes. | `.un_schedule`, `.reset` | [CAP-4][cap], [CAP-8][cap] |
| `inject alarm` | A cheaper scheduler: the earliest wake alone, no tag and no cancelling | none; `SCHEDULER` | [CAP-5][cap], [TIME-11][time] |
| `inject clock`, `clock.evaluation_time` | This cycle's time; also `.now`, `.cycle_time` and `.next_cycle_evaluation_time` | `CLOCK`, `EvaluationClock` | [CAP-3][cap] |
| `inject logger`, `log_info(logger, format("price {}", price))` | The run's log; also `log_debug`, `log_warning`, `log_error` | `LOGGER` | [CAP-2][cap] |
| `log_message(logger, .warning, "seen")` | The same at a `LogLevel` you give | `LOGGER.log` | [CAP-2][cap] |
| `inject global_state`, `put(global_state, "count", 0)` | One store for the run. `get<i64>(global_state, "count")` gives a `result`, `has` asks | `GlobalState` | [CAP-6][cap], [TIME-12][time] |
| `activate(price)`, `passivate(price)`, `is_active(price)` | Whether an input's ticks wake the node | `.make_active()`, `.make_passive()`, `.active` | [TIME-9][time] |
| `when all_valid(quote) { return (quote.bid + quote.ask) / 2.0 }`, `return Level(bid: price - 1.0, ask: price + 1.0)`, `for size in sizes { sum += size }` | A node reads the parts of a struct, a tuple or a `list<f64, 3>` and gives one whole. On hgraph and hgl-rust, there for parts that are scalars, a struct in a struct, and a tuple or a list in either of those two. A node that writes one part, `out.bid = price`, runs on hgraph alone so far | `TSB`, `TSL` | [TYPE-5][types], [TIME-7][time], [TIME-9][time] |
| `when all_valid(prices) { return prices[-1] - prices[0] }` | Of a `rolling_window`, the newest value less the oldest, once it holds its minimum; `len(prices)` is how many it holds. On hgraph and hgl-rust, there for a window of a scalar that a node gives to a node | `all_valid=` | [TYPE-11][types], [TIME-9][time] |
| `removed_value(prices)` | Of a `rolling_window`, what left it in this cycle | `.removed_value` | [TYPE-11][types] |
| `fn chosen(ref low: i64, ref high: i64, first: bool) -> ref i64` | Passes on a connection. When a saved entry or list position leaves its collection, ordinary readers lose its value, including a valid empty collection, while a `ref` follower stays quiet | `REF[TS[int]]` | [FN-16][fn], [TIME-10][time], [END-10][end] |
| `fn present<T>(ref input: T) -> bool` | A call cannot bind a `ref` input to a signal or a window, or a `ref` result to a window | `REF` | [FN-16][fn], [TYPE-12][types] |
| `tick: signal` | Only that it ticked; any connection fits | `SIGNAL` | [TYPE-12][types] |
| `write("priced\n", .err, flush: true)` | Text to `.err`, or to `.out` by default, with no line end added | `print_` | [OUT-1][out], [OUT-2][out] |
| `keys(book)` | The keys of a dictionary as a `set`. It ticks as the keys change and loses its value when a saved dictionary position leaves its list, even when the keys were empty | `keys_`, `.key_set` | [SET-1][map], [END-10][end] |

## Other forms

| Write | Get | In hgraph | Rule |
| --- | --- | --- | --- |
| `module sheet.nodes part capabilities` | A second file of one module | none | [UNIT-1][unit] |
| `module sheet.nodes.test`, `application sheet.backtest.test`, `module sheet..nodes` | A reserved word or an empty segment gives a syntax error. The file joins no module and claims no application path | none | [UNIT-1][unit], [UNIT-14][unit] |
| `use sheet.tests::{beats}`, `use sheet.nodes as nodes` | Names marked `export` in another module: by themselves, or as `nodes::costed` | `import` | [UNIT-2][unit], [UNIT-3][unit] |
| `use sheet.nodes as scheduled` | The alias reports `name.duplicate`. | none | [UNIT-15][unit] |
| `application sheet.backtest` | Before the final run, use `bind`, `inject run_config`, `inject global_state` and `put` on the store. A `let`, an assignment or a call such as `bind<i64>{limit: 2}(1)` reports `application.statement`. | `evaluate_graph` | [UNIT-14][unit] |
| `mesh price(id: str) -> result<f64, error>`, `price{path: "b"}(id)` | Ask for a result by key in composition. Pass `price` to `map` or supply options in braces. The key may name its parts, `what: atomic<Contract> with key {type, .id}`. Without `type`, structs that share the parts share a result, so a candidate for one of them warns `mesh.key_struct` at the key. Bind services called by any implementation of a mesh the run asks. Execution is pending ([#3905][i3905]) | `mesh_` | [MESH-1][mesh], [MESH-8][mesh], [MESH-9][mesh], [GEN-40][gen] |
| `impl fn latest_of(id: str) -> result<f64, error>`, for `mesh latest_of<T>(id: str) -> result<T, error>` | An implementation of a mesh for one set of generic arguments. Each set that the program asks for needs exactly one, or the mesh's own body. A key that is the `atomic` of an abstract struct chooses by its struct, as a `dispatch` does. Execution is pending ([#3905][i3905]) | `mesh_` | [GEN-40][gen] |
| `dispatch label(what: atomic<Instrument>) -> str`, `impl fn label(what: atomic<Share>) -> str`, `depth(not_null(what.on)) + 1` | Each called dispatch needs one best candidate per concrete descendant. A default body covers gaps. On HGraph a concrete argument calls its implementation directly. An abstract argument keeps state until the implementation changes or the value is lost. An implementation may call its own dispatch on a part of its value. A window in the result of such a call is pending ([#4586][i4586]) | `dispatch_` | [GEN-39][gen] |
| `operator combined<T>(a: T, b: T) -> T`, `impl const fn combined(a: str, b: str) -> str` | An operator of your own, and a candidate for a type | `@operator`, `overloads=` | [GEN-4][gen], [GEN-5][gen] |
| `range_kind(Bounds(low: 1, high: 2))` or `range_kind(make_bounds(1, 2))` | Selects `Bounds<f64, f64>` by widening the high field or the corresponding argument | The selected candidate | [GEN-5h][gen] |
| `batch_precision([1, 2, 3])` | Selects `list<f64>` because the integer candidate requires a list of size 2 | The selected candidate | [GEN-5j][gen] |
| `kind(Square(name: "b", sides: 4))`, with candidates for `Flat` and `Shape` | When `Square` inherits from `Flat` and `Flat` inherits from `Shape`, the call takes the `Flat` candidate | The selected candidate | [GEN-41][gen] |
| `extent([1, 2])`, with candidates for `list<i64, 2>` and `list<i64, n>` | The call takes the candidate that writes the size. `n` takes a list of any other size. A struct’s written argument, `Sc<1>` beside `Sc<k>`, ranks so too | The selected candidate | [GEN-5][gen], [GEN-12][gen] |
| `fn measured(reading: f64) -> f64 => calibrated(reading)` | The lifted candidate takes the operator’s default `[1]` as a `list<f64>` for its omitted `factors: list<U>` | none | [GEN-6g][gen], [UNIT-8][unit], [EXPR-5][expr], [FN-6][fn] |
| `const offset: tuple<...Ts> = (0, 0)`, `origin(point)` | When `point` binds `Ts` to two `f64` types, the lifted call takes `(0.0, 0.0)` for `offset` | none | [GEN-10d][gen], [UNIT-8][unit], [EXPR-5][expr], [FN-6][fn] |
| `fixed_origin<Saved>((1, "east"))` | The point gives the receiving slot type `tuple<i64, str>`, which admits `Saved` declared with that type | none | [GEN-10][gen], [GEN-13a][gen], [EXPR-5][expr] |
| `properties<i64> { associative, commutative, identity = 0 }` | What `reduce` may rely on, for these types | `is_associative=` of a `reduce` | [GEN-9][gen] |
| `requires associative(f) && T in {i64, f64}`, `requires T in {strip_null(U), str}` | Conditions on a generic can also use `==`, `is`, `!` and <code>&#124;&#124;</code>. The second accepts `str` or any type the caller supplies for `U` without its outer `?` | `requires=` | [GEN-3][gen], [GEN-7][gen], [GEN-18][gen] |
| `requires T in {i64, Share} && T != Share => a < b`, `requires type(N) in {i64, f64} => N < 0` | The first comparison needs only the remaining type, `i64`. The second must work for both possible types of `N` when the function is declared | `requires=` | [GEN-3b][gen], [GEN-7b][gen], [GEN-13b][gen] |
| `requires T == delta<strip_null(bool?)>` | A candidate with this requirement accepts `bool` because stripping the outer `?` gives `bool`, whose delta is itself | none | [GEN-3d][gen], [TYPE-16a][types] |
| `requires N in {-1, -2}`, `from_end<-1>([3.0, 5.0])` | The negative numbers make `N` a value parameter. Here `-1` selects the last reading | none | [GEN-13a][gen], [EXPR-7][expr] |
| `type(U) == any`, `x: any = U`, `held<type(1)>()` | The query requires `U` itself to have type `any`, which conflicts with `U in {i64, f64}`. The default can box a descriptor while `U` still has type `Type` | none | [GEN-13b][gen], [GEN-5d][gen], [TYPE-8][types], [TYPE-18][types] |
| `const fn none<P>() -> P requires P == i64? => null` | `none()` returns a null `i64?`. A result bound by `P == T?` can also give `null` with T still open. For a membership, every remaining type must admit `null` and at least one must remain | none | [GEN-3b][gen], [GEN-7d][gen], [TYPE-14][types] |
| `const fn as_number<T>(x: T) -> i64 requires T is i64 => x`, `applied(s, stamp_of)`, `const fn present<P, T>(x: T) -> P requires P == T? => x`, `const fn singleton<P, T>(x: T) -> P requires P == list<T> => [x]` | A generic body gives a value or named function where every remaining type fits. An equality with another parameter can widen a result to `T?` or supply the element type of a list result | none | [GEN-3b][gen], [GEN-3e][gen], [GEN-7d][gen], [FN-17][fn] |
| `follows{k: true}(f, a, b, c)` | With `requires law == k`, giving `k` binds `law` before defaults. The default for `k` cannot supply an unstated law because both defaults are taken together | none | [GEN-2d][gen], [GEN-18b][gen] |
| `const k: bool = if m { true } else { false }`, `requires j == k` | The call can infer omitted `j` from `k` after taking the default, even when `m` is a generic Boolean of the caller | none | [GEN-2d][gen], [GEN-3c][gen], [GEN-7c][gen] |
| `requires posts == gaps + 1`, `list<i64, gaps + 1>`, `posts_for(widths)` | One size computed from another. In the body a `list<i64, posts>` is a `list<i64, gaps + 1>`. A call that gives only `gaps` binds `posts`; it does not work `gaps` out from `posts` | none | [GEN-3c][gen], [GEN-7][gen] |
| `const SLOTS: i64 = twice(2)`, `list<i64, SLOTS>`, `rolling_window<i64, SLOTS>` | A size names a constant that a call gives. The call written in the size itself is refused: `list<i64, twice(2)>` with `list.size`, and `rolling_window<i64, twice(2)>` with `rolling_window.size_kind`. So is an `if` | none | [UNIT-13][unit], [TYPE-10][types], [TYPE-11][types] |
| `list<i64, PACK_WIDTHS[FIRST_SLOT in arg_keys(Ps)]>` | A pack-key test can select a constant size | none | [GEN-17][gen], [UNIT-13][unit], [TYPE-10][types], [TYPE-11][types] |
| `instantiate same<i64>`, `instantiate same<_>` | The concrete instance is made without a call. `_` keeps its slot open. A fully specified request rejects with `requires.unmet` if the callable’s condition fails, or `operator.no_candidate` if no operator candidate admits it | none | [GEN-8][gen] |
| `values: ...i64`, `values[-1]`, `<...As{1:*}>(values: ...As)` | A pack: any number of arguments; here at least one, each of its own type. In a positional pack, below zero counts from the end | `*args` | [FN-8][fn], [FN-19][fn] |
| `requires each arg in arg_keys(As) { As[arg] in {i64, str} }`, `requires any p in arg_keys(Ts) { n == p }` | `each` checks every entry. A positive `any` can bind a value parameter by equality. `first_key(7)` gives 0. The first matching key also gives `defaulted_key(7, 8)` the value 0 even though its default 1 also matches | `requires=` | [GEN-2d][gen], [GEN-10][gen], [GEN-10b][gen], [GEN-17b][gen] |
| `tuple_keys((10,), 20)` | The tuple supplies the type. The operator candidate sees the unnamed entry `20` under key `0` | `*args` | [GEN-17a][gen], [GEN-32][gen] |
| `forward_named<...Us{1}>`, `requires "a" in arg_keys(Us)`, `read_named_pack(rest, ...named)` | The only key is `a`, so forwarding cannot supply `rest` twice | `requires=` | [GEN-17a][gen], [GEN-17c][gen] |
| `forward_to_operator((10,), a: 20)`, `has_a(rest, ...named)` | Forward the single named entry to an operator whose candidate requires key `a` | `**kwargs` | [FN-19][fn], [GEN-32][gen] |
| `requires A == list<P, 2>`, `requires tuple<...Ts> == tuple<i64, str>` | An equality supplies what the call leaves out, also when only the operator states it. Given a pair of integers, `empty_like(pair)` infers `P` as `i64`. `no_rows()` infers the pack `Ts` as `i64, str` | `requires=` | [GEN-3c][gen], [GEN-31][gen] |
| `requires associative(f) => folded(f, ...args)` | A function that gives its pack on states what the function it calls requires. Without the law, the call to `folded` rejects where it is written | `requires=` | [GEN-7c][gen], [GEN-18b][gen], [FN-19][fn] |
| `increment_entry` with two `each` alternatives | A generic body can pass a reflected member to an integer-only function when both alternatives restrict every member to `i64` | none | [GEN-7c][gen], [GEN-10][gen], [GEN-17][gen] |
| `requires any p in arg_keys(Ts) { n == p } && n != 0` | The first key must also pass the sibling test. `first_data_key("header", 7, 8)` skips 0 and returns 1 | `requires=` | [GEN-3c][gen], [GEN-10b][gen] |
| `apply_packed(regrouped<T>, combined, a, b)` under `requires T == i64` | The pack gives `combined` to `regrouped`, whose required law is checked at `i64` | none | [GEN-7][gen], [GEN-18][gen], [FN-17][fn] |
| `args: ...{As for f without skip}` | The positional and named arguments that `f` takes, less the one named. This pack occupies both slots | none | [FN-8][fn] |
| `values[1:]`, `counted(...values[1:])` | The pack of the entries taken, with constant ends: spread, index or loop over it, or `let` names it. Of a pack declared by position | none | [FN-19][fn] |
| `native fn paced(price: f64) -> f64`, `native const fn age<T>(input: endpoint<T>) -> duration` | A node or a function in C++. An `endpoint<T>` borrows the input or `out` itself. Both borrows are forbidden in `start`, and an endpoint parameter cannot be marked `const` | a C++ node | [NATIVE-1][native], [TYPE-12][types], [TIME-5][time], [TIME-7][time], [TIME-9][time] |
| `native const fn trim(value: str) -> str` | [`hgl prepare`](architecture/cli.md#preparing-providers) writes the module's header and creates its source once. It refuses to write inside `HGL_LIBRARY_CACHE` even before the directory exists and reports errors looking for old headers | a C++ function | [NATIVE-4][native], [NATIVE-7][native] |
| `native const fn spread<T, U, V>(bid: T, ask: U, last: V) -> i64 requires T == U && U == V`, `native const fn spread<A, B, C>(bid: A, ask: B, last: C) -> i64 requires C == B && B == A {}` | The part repeats the constraint. Generic positions match even when the names and the order of conjuncts and equality operands change. Omitting the constraint gives `native.signature` | checked only | [NATIVE-2][native], [GEN-3][gen], [GEN-8][gen] |
| `(fn() -> duration => age(price))()` | A hook lambda passes the endpoint to `age` even before the first price arrives. This example is checked only: a provider for the hgraph target cannot declare a native function that borrows an endpoint. The generic `age<T>` above is refused as generic. The same hook over `native const fn age(input: endpoint<f64>) -> duration` also checks only, since a provider's header has no C++ type for an endpoint parameter | a callback | [FN-14][fn], [TIME-9][time], [TIME-1][time] |
| `while left > 1 {` | In value code, a loop | `while` | [CTRL-12][ctrl] |
| `while v == null { return "absent" }` | After the loop, an immutable `v: i64?` is refined to `i64` | `while` | [ERR-12][err] |
| `2 <=> 3` | `CmpResult.less`, `.equivalent`, `.greater` or `.unordered`; the operator is `compare_` | `cmp_`, `CmpResult` | [EXPR-11][expr], [OPS-3][ops] |
| `map(sub_, sizes, by)` | A symbol by its name: `add_`, `sub_`, `mul_`, `div_`, `floordiv_`, `mod_`, `neg_`, `eq_`, `ne_`, `lt_`, `le_`, `gt_`, `ge_`, `and_`, `or_`, `not_`, `getitem_`, `getattr_` | the same names | [EXPR-19][expr], [EXPR-20][expr] |
| `all_(true, 1 < 2)`, `any_(false, true)` | `&&` or <code>&#124;&#124;</code> of any number | `all_`, `any_` | [EXPR-20][expr] |
| `and_(market_open, venue_ready)`, `not_(market_open)` | Lifted Boolean calls on hgraph and `hgl-rust`; `or_` also lifts | `and_`, `not_` | [OPS-5][ops], [FN-6][fn] |
| `convert<f64>(ticks)` | Lift an `i64` connection to `f64` on hgraph and `hgl-rust`. The infallible conversions between `i64`, `f64` and `bool` also lift | `float` | [OPS-6][ops], [FN-6][fn] |
| `format("{}={}", name, price)` | Text from a pattern that the compiler reads. In a value function it runs on hgraph and `hgl-rust`, there for `i64`, `f64`, `bool`, `str`, `date`, `time`, `datetime`, `duration` and a `?` of one. A graph can call that function on `hgl-rust`, but so far not with a `?` connection. Written in a graph itself, `format` takes only `date`, `time`, `datetime` and `duration` connections there so far | `format_` | [FMT-2][fmt], [FMT-4][fmt] |
| `make_set_(1, 2)`, `make_dict_(("a", 1))` | The set or the dictionary of its arguments, `{1, 2}` and `{"a": 1}` | none | [COLL-7][coll] |
| `len(sizes)` | How many a list, set, dictionary, `str` or `bytes` holds | `len_` | [COLL-1][coll] |
| `has(book, "a")`, `remove(next, "a")` | Of a dictionary or a set: whether it is there; taken out of a `var` or a `state` | `contains_`; none | [COLL-2][coll], [COLL-4][coll] |
| `sizes + more`, `sizes + 3`, `book + late`, `book - late`, `marks + gone`, `marks - gone` | Lists joined; an entry added at the end; dictionaries, the right one's entry kept for a key of both; the keys of `late` left out; sets, or a set and a member, together and apart | `add_`, `sub_` | [COLL-8][coll], [COLL-9][coll] |
| `pair + pair`, `pair * 2`, `-pair` | A tuple, part by part; `-`, `*`, `/`, `//` and `%` too, where each part has the operator and it gives the part's type | none | [OPS-15][ops] |
| `data += piece` | A `bytes`, as a `str`, built in place in a `var` | none | [TYPE-24][types] |
| `marks * {4,}`, `marks * {,}` | Your own `mul_` for a set and for a member: braces select the one for a set, as `mul_(marks, {4,})` does | none | [EXPR-9][expr], [EXPR-19][expr] |
| `point += ({x: 1.0})` | A keyed right operand takes its struct type from the operator candidate | none | [EXPR-10][expr], [EXPR-18][expr] |
| `items[0] += if late { return items } else { piece }` | An element of a list of them, built in place. The `return` leaves the function first, and the element as it was | none | [EXPR-18][expr], [CTRL-10][ctrl] |
| `map(mul_, sizes, 2)`, `reduce(add_, sizes, 0)` | In value code, the list or the value itself | none | [MAP-11][map], [RED-8][map] |
| `reduce{associative: true}(nullable_sum, sizes, 10)` | In value code, `nullable_sum` combines a growing `list<i64>` with `(i64?, i64?) -> i64?`. An empty list returns the seed `10` | none | [RED-8][map] |
| `contiguous(data + data)` | The same `bytes` in one block of memory | none | [OPS-16][ops] |
| `const FEEDS: BufferPool = make_buffer_pool{buffer_size: 65_536}()` | A pool of memory for each run, which `bind link{pool: FEEDS} at "a"` gives a native adaptor and a hook reads, `FEEDS.used_bytes`; `inject buffer_pool` is the run's own | none | [TIME-13][time], [CAP-9][cap] |
| `abs(-3)` | 3 | `abs_` | [NUM-13][num] |
| `sqrt(9.0)` | 3.0 | none | [NUM-14][num] |
| `let boxed: any = 3` | An owned value with its exact type. HGraph refuses boxes containing a struct with program-defined equality. | `object` | [TYPE-8][types] |
| `let kind: Type = type(42)` | A type as a value, as the source gives it | `type_`, of the value held | [TYPE-18][types] |
| `const fn type(x: i64) -> i64 => x`, `operator type(x: i64) -> i64` | A function or operator named `type` reports `name.reserved`. A callback parameter named `type` reports `name.duplicate`. An ordinary parameter such as `type: i64` is allowed. | none | [UNIT-10][unit], [UNIT-12][unit], [TYPE-18][types] |
| `@08:00[Europe/London]`, `@[Europe/London]` | `zoned_time`, `timezone` | `ZonedTime`, `ZoneId` | [LEX-11][lex], [TYPE-2][types] |
| `0xFF`, `1_000_000`, `"\u{e9}"` | A number in hexadecimal, `0b11` in binary; one with its digits in groups; a character by its number | as in Python, but `"\u00e9"` | [LEX-22][lex], [LEX-23][lex], [LEX-24][lex] |
| `const poem: str = """` | A text of several lines, less the indentation of the closing `"""` | `"""` | [LEX-25][lex] |
| `day_of_week(day)` | `DayOfWeek.friday` | `weekday`, a number | [TEN-11][ten], [TEN-12][ten] |
| `business_day(Weekdays(), day)` | Whether it is one; your own calendar has a candidate of this | none | [TEN-5][ten] |
| `roll(Rolling.following, Weekdays(), @2026-07-25)` | The day moved to a business day | none | [TEN-7][ten] |
| `earliest_start`, `latest_end`, `smallest_step` | A run's bounds, and the least time between two cycles; `never` and `forever` are just outside | `MIN_ST`, `MAX_ET`, `MIN_TD`; `MIN_DT`, `MAX_DT` | [CRUN-2][crun], [CRUN-3][crun] |
| `6.0 /{zero: ZeroPolicy.fail} 2.0` | An option's enum in full: `ZeroPolicy`, `Rounding`, `InvalidPolicy`, `InvalidInputPolicy`, `Join`; for `write`, `Stream` | `DivideByZero`, for `ZeroPolicy` | [NUM-3][num], [TYPE-7][types] |
| `Marked<i64>(value: 5, ticked: true)` | In value code, what `{*}` writes as `*5` | none | [FMT-9][fmt] |
| `status: channel_status`, `events: dict<requestor_id, Event>` | `.not_connected`, `.connecting`, `.connected` or `.failed`; the client that published. A `request_id` is one request | none | [CSVC-4][csvc], [CSVC-6][csvc] |
| `struct Asked { key: tuple<requestor_id, request_id> }`, `one: Asked?` | The request may be null. A present request carries both IDs | none | [CSVC-6][csvc], [TYPE-14][types] |
| `# expect-error(type, "for.sequence")` | The next line must be refused with this code, and the module still tests | none | [TST-12][tst] |
| `# expect-error(constraint, "lots.negative")` | The same with the code of an `expect` line, which your `errors` block may declare | none | [TST-12][tst], [FN-20][fn] |
| `null_sink(charge(x))` | Pass a result to a sink to keep the node. A bare `charge(x)` with no effect warns in a graph | none | [ERR-10][err], [FN-3][fn] |
| `@suppress_warning("name.hides_declaration")` | No such warning for this function | none | [ERR-10][err] |
| `test {` | With no name: functions, types and tests that no program has | none | [TST-2][tst] |
| `integration_test live {`, `@timeout(5s)` | A real-time test run on request, with a five-second limit. An interrupt of `hgl test --target hgraph` while test executables run stops them all and exits 130 | none | [TST-17][tst] |

## Also not yet

| Write | What is missing | Rule |
| --- | --- | --- |
| `first_price(pair)` | A connection of a `list<T, N>` given to a `list<T>` of a node or a graph: its run is **not yet** ([1045][i1045]). A `const fn` takes it, once every entry is there | [TYPE-10][types] |
| `return held` | Of a struct, tuple, list or dictionary that holds a window: **not yet** ([2417][i2417]); `return delta_value(held)` gives what changed | [TIME-7][time] |
| `reduce{associative: true, commutative: true}(plus, book)` | Of a dictionary, set or growing list; run **not yet** ([370][i370]) | [RED-4][map] |
| `3 in sizes` | Whether it is there; hgraph's `contains_`. **Not yet** ([1339][i1339]) | [COLL-6][coll] |
| `end_of_month(day)` | **Not yet** ([core 744][c744]) | [TEN-10][ten] |

[asg]: https://github.com/hhenson/hgl_core/blob/main/spec/compound-assignment.md
[cap]: https://github.com/hhenson/hgl_core/blob/main/spec/capabilities.md
[coll]: https://github.com/hhenson/hgl_core/blob/main/spec/collection-operations.md
[crun]: https://github.com/hhenson/hgl_core/blob/main/spec/execution.md
[csvc]: https://github.com/hhenson/hgl_core/blob/main/spec/services.md
[ctrl]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/control-flow-and-sources.md
[dbg]: https://github.com/hhenson/hgl_core/blob/main/spec/diagnostics.md
[end]: https://github.com/hhenson/hgl_core/blob/main/spec/temporal-endpoints.md
[err]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/errors-and-diagnostics.md
[expr]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/expressions-and-bindings.md
[filt]: https://github.com/hhenson/hgl_core/blob/main/spec/value-filters.md
[fmt]: https://github.com/hhenson/hgl_core/blob/main/spec/formatting.md
[fn]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/functions-and-phases.md
[gen]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/generics-and-operators.md
[idx]: https://github.com/hhenson/hgl_core/blob/main/spec/indexing-and-members.md
[lex]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/source-text.md
[list]: https://github.com/hhenson/hgl_core/blob/main/spec/list-operations.md
[map]: https://github.com/hhenson/hgl_core/blob/main/spec/mapping.md
[mesh]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/meshes.md
[num]: https://github.com/hhenson/hgl_core/blob/main/spec/numeric-operators.md
[ops]: https://github.com/hhenson/hgl_core/blob/main/spec/scalar-operators.md
[out]: https://github.com/hhenson/hgl_core/blob/main/spec/output.md
[run]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/program-execution.md
[svc]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/services-and-adaptors.md
[tadd]: https://github.com/hhenson/hgl_core/blob/main/spec/temporal-arithmetic.md
[ten]: https://github.com/hhenson/hgl_core/blob/main/spec/tenor-operations.md
[time]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/temporal-model.md
[tst]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/tests-and-eval.md
[sdoc]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/source-documentation.md
[native]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/native-boundaries.md
[unit]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/units-and-names.md
[types]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/types-and-values.md
[c187]: https://github.com/hhenson/hgl_core/issues/187
[c423]: https://github.com/hhenson/hgl_core/issues/423
[c718]: https://github.com/hhenson/hgl_core/issues/718
[c744]: https://github.com/hhenson/hgl_core/issues/744
[i370]: https://github.com/hhenson/hgl-compiler/issues/370
[i1041]: https://github.com/hhenson/hgl-compiler/issues/1041
[i1042]: https://github.com/hhenson/hgl-compiler/issues/1042
[i1045]: https://github.com/hhenson/hgl-compiler/issues/1045
[i1339]: https://github.com/hhenson/hgl-compiler/issues/1339
[i2417]: https://github.com/hhenson/hgl-compiler/issues/2417
[i4056]: https://github.com/hhenson/hgl-compiler/issues/4056
[i3905]: https://github.com/hhenson/hgl-compiler/issues/3905
[i4586]: https://github.com/hhenson/hgl-compiler/issues/4586
[p645]: https://github.com/hhenson/hgl_spec/issues/645
[s1]: https://github.com/hhenson/hgl_std/issues/1
