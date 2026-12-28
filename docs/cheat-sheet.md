# HGL cheat sheet

For somebody who has forgotten the spelling. The code is in [tested sources](cheat-sheet/).
**Not yet** is what the present release refuses, with its issue. **In hgraph** is the name there, in Python unless it says C++; "none" where it has no such form.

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
| `reduce{associative: true}(plus, items)` | Any grouping; `commutative: true` any order, for a set or dictionary. Of a `list<T, 0>`, the start value where given, else no value | the function's, as `add_` has | [RED-2][map], [RED-3][map], [RED-4][map] |
| `reduce(digits, items, 0)` | In order, from a start value | | [RED-5][map] |
| `a +{invalid: .identity} b` | One side is enough; `-` too | both needed | [TADD-1][tadd] |
| `a /{zero: .error} b` | `.error` a `result`, `.fail` raises; for an `f64` result also `.ieee`, `.nan`; `//`, `%` too | `.ieee` for an `f64` result (`/` of two `i64` too), else `.fail` | [NUM-3][num], [NUM-12][num] |
| `a =={abs: 0.5} b`, `a =={rel: 0.01} b` | Equal within a tolerance; `!=` too | `0.0`: exact | [NUM-4][num] |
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
| `debug_print{trigger: beat, sample: 10, require_valid: true}("a is {}", a)` | As `format`, but it takes no `not_valid` or `ticked` | the same, but `require_valid: false` | [DBG-4][dbg], [DBG-5][dbg] |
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
| `export feed fee() -> i64` | `fee()` | nothing; `fee = 5` | [SVC-4][svc] |
| `export subscribe price(symbol: str) -> i64` | `price(symbol)` | `price.keys`; by key | [SVC-5][svc] |
| `export request approve{timeout: duration = 1s}(cost: i64) -> response<i64, i64>` | `approve(cost)`: a `response`, its `.request` and its `.outcome`, a `result` | `approve.requests`; a dictionary of results | [SVC-6][svc], [SVC-7][svc] |
| `export request place{timeout: duration = 1s}(order: atomic<Order>) -> response<atomic<Order>, i64>` | `place(order)`: a struct is sent whole, as an `atomic` | `place.requests`; a dictionary of results | [SVC-42][svc], [TYPE-9][types] |
| `export publish audit(event: Event)` | `audit(event)`, which gives nothing | `audit.event`, a dictionary by client; nothing | [SVC-9][svc] |
| `channel wire(command: str) -> i64` | `wire("go")`, only in an adaptor’s body itself, at most once per adaptor graph. An ordinary `if` or `switch` counts only the chosen branch. A temporal one counts every branch. | what was sent; the arrivals | [SVC-13][svc], [SVC-40][svc] |

| Write | Get | Rule |
| --- | --- | --- |
| `adaptor desk{rate: i64} serves fee { fee = rate }` | An adaptor: its options, what it serves, and one graph that assigns it | [SVC-10][svc] |
| `serves fee, price, approve` | Several, served by that one graph, which assigns each | [SVC-10][svc] |
| `channel maybe<T>(send: atomic<T>?)`, `adaptor numbers serves maybe<i64> { }` | `maybe<i64>` sends an `i64?`. For a struct, `?` marks an omittable argument. The compiler rejects that instance | [SVC-41][svc], [TYPE-9][types], [TYPE-14][types] |
| `channel venue(symbols: atomic<set<str>>) -> f64`, `native adaptor socket{host: str} serves venue` | A channel served in C++: no body here. It is sent a scalar, or a collection, a tuple or a struct of them, each as a C++ value. A token with an offer tells the C++ when the program is done with it ([example](../examples/venue-link/README.md)) | [SVC-30][svc] |
| `channel book(symbols: atomic<set<str>>) -> dict<str, f64>` | Of a dictionary, a set, a list, a struct or a nullable, the C++ offers what changed. Offers that wait and change different keys, members, positions or fields arrive as one | [SVC-16][svc], [SVC-30][svc] |
| `bind office{prices: ["VOD.L": 71]} at "venue.b"` | The adaptor for that `path`; without `at`, for calls with none | [SVC-11][svc] |
| `wire("go")` | One arrival a cycle, in order: 1, then 2, then 3 | [SVC-16][svc] |
| `burst(wire("go"))` | All that wait, as one list of deltas: 1, 2, 3 | [SVC-16][svc] |
| `conflate(wire("go"))` | All that wait, merged; of a scalar the newest: 3 | [SVC-16][svc] |

## Values

| Write | Get | Rule |
| --- | --- | --- |
| `struct Order { lots: i64 }` | A type of your own; `Quote` has two fields, `bid` and `ask`, a line each | [TYPE-4][types] |
| `abstract struct Shape { area: f64 }`, `struct Round : Shape { radius: f64 }` | A parent, which has no values of its own, and a struct that inherits its fields | [TYPE-3][types] |
| `shape: atomic<Shape>` | Each tick carries a whole descendant. An `atomic<Round>` connection fits here. | [TYPE-3][types], [TYPE-9][types] |
| `const fn wider<T>(a: T, b: T) -> T requires T is Shape`, `a.area` | Any type that is a `Shape`: in the body `a.area` reads the field directly and a `T` goes where a `Shape` does; the result is still a `Round` | [GEN-3][gen], [GEN-7][gen] |
| `spread([1, 2])`, `Limits(sizes: ["a": 1])` | Brackets are what the parameter or the field is, a `set<T>` or a `dict<K, T>`, and say what `T` and `K` are. In nested collections, nonempty entries or branches supply the types for empty brackets beside them | [EXPR-9][expr], [GEN-2][gen] |
| `if T is Round { shape.radius } else { 0.0 }` | A test of a type: each type a `T` is given has one branch, and only that branch is checked | [CTRL-16][ctrl] |
| `if !(BID in arg_keys(Ps)) && name == BID { fallback = value }` | In a loop over a quote's fields, use its bid when the named pack omits that key | [CTRL-16][ctrl], [GEN-17][gen] |
| `priced<3>(5)`, `priced(5, rate: 3)` | A generic value of an operator, `operator priced<const rate: i64>(lots: i64) -> i64`, after the name or by name: its candidate has it either way | [GEN-8][gen] |
| `has_limit<3>()`, `has_limit<null>()` | A generic parameter declared `const limit: i64?` takes a payload or `null`. A comparison with `null` distinguishes them | [GEN-8][gen], [TYPE-14][types] |
| `applied(fn(n: i64) => n + 1, lots)` | A function written where an operator takes one, in a `const fn` too: value code where the candidate declares `f: const fn(...{Ps}) -> R` | [FN-17][fn] |
| `applied(apply_to_lots, lots, adjust: fn(n) => n + 1)` | The anonymous entry takes its input type, result type and kind from the callback parameter named `adjust` | [FN-8b][fn], [FN-17e][fn] |
| `transform(neg_, lots)` | A bare operator as a callback. The type of `lots` selects the candidate, even when a graph instance supplies that type | [FN-17][fn], [GEN-7][gen] |
| `enum Side { buy, sell }` | `Side.buy`, or `.buy` where a `Side` is expected | [TYPE-7][types] |
| `native type Symbol { text: str }`, `native const fn symbol_of(text: str) -> Symbol` | A type whose values, `==` and hash are C++; `symbol.text` reads a property | [NATIVE-6][native] |
| `valid(quote)`, `all_valid(quote)` | It has a value, for a struct in one field; every field has | [TIME-9][time] |
| `quote: Quote` | A connection per field: a reader of `quote.bid` wakes for it alone | [TYPE-9][types] |
| `quote: atomic<Quote>` | One connection: every tick is a whole quote | [TYPE-9][types] |
| `sides: atomic<tuple<i64, i64>>?`, `sides[0]`, `sides[-1]` | The input may be omitted. A position of the tuple or of an `atomic<list<T>>` ticks with every whole publication. Negative positions count from the end | [TYPE-9][types], [TYPE-14][types], [EXPR-7][expr] |
| `getitem_<list<i64>, i64, i64>(sizes, 0)`, `getattr_<Quote, i64>(quote, "bid")` | The reads `sizes[0]` and `quote.bid` check the types you write. The first type guides inference for literals, constructors and nested calls. The last type names the result of the read | [GEN-8][gen], [GEN-19][gen] |
| `const fn second<C>(xs: C) -> i64 => getitem_(xs, 1)` | A generic candidate can admit this call. When `C` is a list, the instance reads `xs[1]` even if that candidate would return zero. The same holds in a graph | [GEN-7][gen], [GEN-19][gen] |
| `word[0]`, `word[-1]`, `data[0]`, `held<GREETING[0]>()` | A character of a `str`, as a `str`, or an octet of a `bytes`, as an `i64`. Read-only. An index outside raises `value.index_out_of_range`. One of a constant may be a generic value argument. There the checker rejects one outside that it can work out, of a `convert<bytes>` of a text and of `+` of such constants too. Of a constant that a function such as `paired()` makes, it raises when the program runs ([1041][i1041]). In a graph the index may be a connection. An unguarded nullable or `result` connection rejects, including when a generic instance determines that it is a connection | [EXPR-7][expr], [GEN-7][gen], [GEN-19][gen] |
| `row[1:]`, `row[::-1]`, `pair[:1]`, `(slice)(pair, 0, 1)` | The tuple of the positions taken ([an audit row's cells](../examples/generic-stats/README.md)); of a `list<T, N>`, a fixed list where one is expected. The ends and the step are constants; an end outside is cut short, and a step of 0 rejects. In a graph, of a connection, `prices[-2:]` is the connections taken, a `list<T, M>`, and makes no node. A connection of a `result` has no children to select. | [EXPR-1][expr], [EXPR-35][expr], [GEN-19][gen], [GEN-21][gen] |
| `word[:2]`, `data[1:3]`, `sizes[-2:]`, `sizes[first::by]` | What Python's slice takes, of a `str`, a `bytes`, a list or a window, in a `const fn` or a node; `null` is an end left out. No end is outside. A constant step of 0 rejects; one known as the program runs raises `numeric.out_of_range` | [EXPR-35][expr], [GEN-19][gen] |
| `sizes[:count]`, `levels[:depth]` | In a graph, of a connected `list<T>`, or by a connected `count`: a call each time one ticks. Of a connected `levels: list<T, N>` by a `const depth`, it is the connections taken, a `list<T>`, and ticks when one of those does. The call waits for an end and a step that are connections; an end of `i64?` with no value is one left out, and a step of `i64?` rejects. Not of a connection of a `list<T>?` or a `result` | [GEN-21][gen] |
| `slice{closed: .both}(sizes, 1, 3)` | The entry at the end too, where the walk comes to it; `.end`, `.neither`. In a graph it waits for a begin of `i64`, and for an end of `i64` beside one; not for an end alone, an `i64?` or a step | [IDX-10][idx] |
| `desk: Desk`, `map(twice, desk.sizes)` | A field may be a `dict` or a `set`, here `sizes: dict<str, i64>`: a connection of its own, which `map` takes | [TYPE-9][types] |
| `Quote(bid: bid, ask: 3)`, `(bid, ask)`, `[bid, ask]`, `{"bid": bid}` | In a graph, of a connection `bid`: one connection, each part the one it is given or a constant | [TYPE-5][types], [EXPR-9][expr] |
| `{bid, ask}`, `{name: bid}` | In a graph, members or keys that are connections: a node, once each has a value | [EXPR-33][expr] |
| `Side(n)`, `Side(name)` | In a graph, of a connection: the member with that number or name | [TYPE-7][types] |
| `next[1] = ask`, `next[1] += ask` | In a graph, of a `var next: list<T, N>`: the list with that position replaced. Not at a live index, nor in a `list<T>` or a `dict<K, V>` | [EXPR-15][expr] |
| `count(prices)`, `delta_value(prices).updated` | Of the whole value held; what this cycle changed | [TIME-1][time], [END-3][end] |
| `delta<Quote>(ask: 3)` | A change, written out. A window given as `T` in a generic `delta<T>` publishes its arriving value | [TYPE-16][types], [GEN-1][gen] |
| `delta<Quote>(bid: 1, removed: ["ask"])`<br>`delta<tuple<i64, i64>>(updated: (1, null), removed: [1])` | A change that also takes a field's or a position's value.<br>`delta_value(q).removed` is what lost its value | [TYPE-16][types], [END-3][end] |
| `delta_value(pair).updated[0]` | The change of a tuple's first position; null where it has none | [TYPE-16][types], [END-3][end] |
| `ok_value(r)`, `err_value(r)`, `not_null(p)` | Values, or errors, of a `result`; values of a `T?`; the rest do not tick | [FILT-1][filt] |
| `result<i64, error>` | `ok(3)` or `err(error(message: "no"))`; `is_ok(r)` asks | [ERR-2][err] |
| `let n: i64 = lots(300)`, `let p: i64? = lots(250)` | A `result` in value code: a failure is raised for `T`, `null` for `T?` | [ERR-15][err] |
| `get(prices, "b", 0)` | The entry or `0`; without the `0`, a `result` | [IDX-4][idx] |
| `prices["b"]` | The entry; in value code, a missing one raises `value.missing_key` | [IDX-4][idx] |
| `when all_valid(prices) { let r: result<i64, error> = prices["b"]` | In a hook, a missing one is an `err`; for `T?`, `null`; for `T`, it fails with `value.unset_read` | [ERR-14][err] |
| `book: dict<Side, i64>`, `book[Side.buy]` | The entry of an enum. A struct, a tuple or a list may be a key too; a `subscribe` takes a struct as an `atomic` | [TYPE-1][types], [SVC-42][svc] |

## Time

| Write | Get | Rule |
| --- | --- | --- |
| `@2026-07-24`, `@12:00` | `date`, `time` | [LEX-11][lex] |
| `@2026-07-24T12:00Z`, `@2026-07-24T12:00+04:00` | `datetime`, an instant | [LEX-11][lex] |
| `@2026-07-24T12:00` | `civil_datetime`: no zone, no instant | [LEX-11][lex] |
| `@2026-07-24T12:00[Europe/London]`, `@1883-11-02T00:03:58[America/New_York]` | `zoned_datetime`: a repeated hour's first, a skipped one moved on. A historical offset can print seconds (such as `-04:56:02`) | [LEX-12][lex], [TYPE-2][types] |
| `@2026-07-24T12:00+01:00[Europe/London]` | The same, its offset checked; a written offset stays whole minutes (`±HH:MM`) | [LEX-12][lex], [LEX-19][lex] |
| `1h30m`, `500ms` | `duration`: `d` `h` `m` `s` `ms` `us` | [LEX-13][lex] |
| `3M`, `1B` | `tenor`: `Y` `M` `W` `D`, or `B` business days | [LEX-28][lex] |
| `rolling_window<f64, 3>`, `rolling_window<f64, 3, 2>` | The last 3 ticks, read once it holds 3; read from 2 | [TYPE-11][types] |
| `rolling_window<f64, 2s, 0s>` | The last 2 seconds, read from the first tick | [TYPE-11][types] |
| `fn count_held(prices: rolling_window<f64, 3, 2>?) -> i64 => len(prices)` | Count the held readings once the window reaches its minimum. An omitted window gives no count | [TYPE-11][types], [TYPE-14][types], [FN-12][fn] |
| `from_two(price)[-1]` | The newest value of a window, in a graph too; `[0]` the oldest. Waits for its minimum. Read the same way of a `rolling_window<...>?` parameter, `prices[-1]`: never, if it is left out | [TYPE-11][types], [GEN-21][gen] |
| `fn previous(price: f64) -> f64 {`<br>&nbsp;&nbsp;`state held: f64? = null`<br>&nbsp;&nbsp;`when { let before = held`<br>&nbsp;&nbsp;&nbsp;&nbsp;`held = price`<br>&nbsp;&nbsp;&nbsp;&nbsp;`if before != null { return before } } }` | A node and its `state`, kept between ticks.<br>It gives the value before: there is no `lag` ([std 1][s1]) | [TIME-6][time] |
| `inject out`<br>`when modified(price) { out[name] = price }` | One entry of the result, and the others stay; `out[0] = price` a position of a list, `out.bid = price` a field | [TIME-7][time] |
| `out = price`<br>`if price < 0.0 { invalidate(out) }` | A node's result cleared, after a write or alone.<br>A write after `invalidate(out)` in one evaluation is an error | [TIME-7][time] |
| `out.bid = 1.0`<br>`invalidate(out.ask)` | One field's value cleared, as `invalidate(out[1])` does a position's. The others stay | [END-11][end] |
| `last_modified(out)` | When a node's result last changed, before this evaluation: its own writes do not move it.<br>`modified(out)` and `delta_value(out)` are errors | [TIME-9][time] |
| `data.is_contiguous`<br>`eval single_block(GREETING + GREETING)` | Whether the octets of a `bytes` are in one block. True for a constant and for a constant expression that reads no parameter and supplies a `const` argument, including a default | [TYPE-24][types], [FN-1][fn] |
| `requires T in {bytes, Packed}`<br>`=> getattr_(x, "is_contiguous")` | The same read by name, where the types listed are `bytes` and structs that have the field | [GEN-19][gen], [TYPE-24][types] |
| `day.year` | A part of a date; its run is **not yet** ([2499][i2499]) | [IDX-8][idx] |

## Branches

| Write | Get, and from a branch not taken | Rule |
| --- | --- | --- |
| `if c { a } else { b }` | In a graph, one branch runs, the other stops.<br>A change ticks with the value held | [CTRL-2][ctrl], [CTRL-13][ctrl] |
| `if c { a }` | In a graph, no tick, and not valid | [CTRL-3][ctrl] |
| `if big { 100 }` | In value code, a `T?`: `null` | [CTRL-10][ctrl] |
| `let kept = if size < 0 { return 0 } else { size }` | In value code, the other arm's value: `return` leaves the function | [CTRL-10][ctrl] |
| `let z = { if cond { return y }`<br>`x }`<br>`return z + 1` | The graph returns `y` while `cond` is true. Only the other branch binds `z` to `x` and adds one. | [CTRL-5][ctrl], [CTRL-10][ctrl] |
| `if q != null { q.bid } else { 0 }` | Of a `q: Quote?`, in a graph too: where it is not `null`, `q` is a `Quote` | [ERR-12][err], [TYPE-14][types] |
| `(if gate { null } else { null }) == null` | In value code, evaluates the condition and tests the selected null. No payload type is needed | [ERR-12][err], [TYPE-14][types], [CTRL-10][ctrl] |
| `let leg = what.leg`<br>`if leg != null { return worth(leg, spot) }` | The guard narrows `atomic<Leg?>` to `atomic<Leg>` in the call. The graph takes the fallback on a null publication | [ERR-12][err], [TYPE-9][types] |
| `not_null(what.leg)` | Keeps the `atomic<Leg>` connection and skips null publications | [FILT-5][filt], [TYPE-9][types] |
