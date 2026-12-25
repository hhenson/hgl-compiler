# HGL cheat sheet

For somebody who has forgotten the spelling. The code is in [tested sources](cheat-sheet/).
**Not yet** is what the present release refuses, with its issue.

## Which spelling

| Spelling | What it is | Why |
| --- | --- | --- |
| `map{join: .outer}(sum, bids, asks)` | An option: braces after the name | It sets how the call works and is no input ([EXPR-10][expr], [FN-18][fn]) |
| `conflate(wire("go"))` | A form: it goes around the call | It changes how that call is received; `burst` is the other ([SVC-16][svc]) |
| `wire.status` | A property: after a dot | It reads what is there already, and has no arguments ([SVC-17][svc]) |

## Options in braces

| Write | Get | Default | Rule |
| --- | --- | --- | --- |
| `map{join: .outer}(sum, bids, asks)` | Keys in any; `.left` in the first | `.inner`: in all | [MAP-5][map] |
| `map{join: .outer}(first_of, bids, asks)` | `first_of(bid: i64?, ask: i64?)`, a `const fn`, takes null for a key it does not have | | [MAP-2][map], [MAP-8][map] |
| `map{keys: names}(sum, bids, asks)` | These keys, and no `join` | from `join` | [MAP-5][map] |
| `map{key: "name"}(label, bids)` | The parameter that takes the key | `"key"` | [MAP-9][map] |
| `reduce{associative: true}(plus, items)` | Any grouping; `commutative: true` any order, for a set or dictionary | the function's, as `add_` has | [RED-3][map], [RED-4][map] |
| `reduce(digits, items, 0)` | In order, from a start value | | [RED-5][map] |
| `a +{invalid: .identity} b` | One side is enough; `-` too | both needed | [TADD-1][tadd] |
| `a /{zero: .error} b` | `.error` a `result`, `.fail` raises; for an `f64` result also `.ieee`, `.nan`; `//`, `%` too | `.ieee` for an `f64` result (`/` of two `i64` too), else `.fail` | [NUM-3][num], [NUM-12][num] |
| `a =={abs: 0.5} b`, `a =={rel: 0.01} b` | Equal within a tolerance; `!=` too | `0.0`: exact | [NUM-4][num] |
| `requires eq_{abs: f64}(T, T) -> bool` | A generic body may use `==` with `abs` | a warning at a use whose options it leaves out | [GEN-16][gen] |
| `london =={utc: true} utc` | The same instant, whatever the zone | `false` | [TYPE-2][types] |
| `convert<i64>{invalid: .fail}("12")` | `.error` a `result`, `.fail` raises | `.error` | [OPS-8][ops] |
| `convert<i64>{rounding: .half_even}(2.5)` | `.floor`, `.ceiling`, `.half_up`, `.half_down` | `.truncate` | [OPS-8][ops] |
| `convert<i64>{nan: 0}(0.0 / 0.0)` | What a NaN becomes | a NaN fails | [OPS-8][ops] |
| `join{separator: ", "}("a", "b")` | `"a, b"` | `" "` | [OPS-11][ops] |
| `day +{calendar: Weekdays()} 1B` | Which days are business days | `Weekdays()` | [TEN-5][ten] |
| `day +{rolling_rule: Rolling.modified_following} 1M` | `Rolling.following`, `Rolling.preceding`<br>or `Rolling.modified_...` of each | not moved | [TEN-8][ten], [TYPE-7][types] |
| `format{require_valid: false, not_valid: "-"}("{} {}", a, b)` | A missing value written, as this text | `true`, `"<not valid>"` | [FMT-8][fmt] |
| `format{ticked: "!"}("{*} {*}", a, b)` | The mark `{*}` puts on what ticked | `"*"` | [FMT-9][fmt] |
| `format{sample: 2}`, `format{trigger: beat}` | Each second line; one as `beat` ticks | `1`; when an argument ticks | [FMT-8][fmt] |
| `format{print_delta: false}("{}", book)` | Whole, not the change; **not yet** ([core 423][c423]) | `true` | [FMT-8][fmt] |
| `debug_print{trigger: beat, sample: 10, require_valid: true}("a is {}", a)` | As `format`, but it takes no `not_valid` or `ticked` | the same, but `require_valid: false` | [DBG-4][dbg], [DBG-5][dbg] |
| `price{path: "venue.b"}(symbol)` | That instance of the service | the unnamed one | [SVC-3][svc] |
| `approve{timeout: 5s}(cost)` | How long to wait for the reply | the declaration's | [SVC-7][svc] |
| `burst{max_burst: 2}(wire("go"))` | At most so many arrivals in a cycle | all that wait | [SVC-16][svc] |
| `venue{reset: again(venue.status)}(symbols)` | A tick restarts a failed native adaptor | never | [SVC-47][svc] |
| `bind{max_pending: 500, max_status_pending: 50} socket{host: "venue.example"}` | How much may wait; native adaptors only | `10_000` ([CSVC-10][csvc]), `100` | [SVC-20][svc], [SVC-44][svc] |
| `eval{length: 2s}`, `run{length: 500ms}`, `inject run_config{length: 3s}` | The run: `start`, `end` or `length`. An application injects | to the last event; `run` from now, until stopped | [CRUN-2][crun], [RUN-6][run] |
| `if{tick_on_change: false} c { a }` | No tick for the change; **not yet** ([2279][i2279]) | `true` | [CTRL-13][ctrl] |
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
| `channel wire(command: str) -> i64` | `wire("go")`, in an adaptor only | what was sent; the arrivals | [SVC-13][svc] |

| Write | Get | Rule |
| --- | --- | --- |
| `adaptor desk{rate: i64} serves fee { fee = rate }` | An adaptor: its options, what it serves, and one graph that assigns it | [SVC-10][svc] |
| `serves fee, price, approve` | Several, served by that one graph, which assigns each | [SVC-10][svc] |
| `channel venue(symbols: atomic<set<str>>) -> f64`, `native adaptor socket{host: str} serves venue` | A channel served in C++: no body here. It is sent a scalar, or a collection, a tuple or a struct of them, each as a C++ value. A token with an offer tells the C++ when the program is done with it ([example](../examples/venue-link/README.md)) | [SVC-30][svc] |
| `bind office{prices: ["VOD.L": 71]} at "venue.b"` | The adaptor for that `path`; without `at`, for calls with none | [SVC-11][svc] |
| `wire("go")` | One arrival a cycle, in order: 1, then 2, then 3 | [SVC-16][svc] |
| `burst(wire("go"))` | All that wait, as one list of deltas: 1, 2, 3 | [SVC-16][svc] |
| `conflate(wire("go"))` | All that wait, merged; of a scalar the newest: 3 | [SVC-16][svc] |

## Values

| Write | Get | Rule |
| --- | --- | --- |
| `struct Order { lots: i64 }` | A type of your own; `Quote` has two fields, `bid` and `ask`, a line each | [TYPE-4][types] |
| `abstract struct Shape { area: f64 }`, `struct Round : Shape { radius: f64 }` | A parent, which has no values of its own, and a struct that inherits its fields | [TYPE-3][types] |
| `const fn wider<T>(a: T, b: T) -> T requires T is Shape`, `a.area` | Any type that is a `Shape`: in the body `a.area` reads the field directly and a `T` goes where a `Shape` does; the result is still a `Round` | [GEN-3][gen], [GEN-7][gen] |
| `spread([1, 2])`, `Limits(sizes: ["a": 1])` | Brackets are what the parameter or the field is, a `set<T>` or a `dict<K, T>`, and say what `T` and `K` are | [EXPR-9][expr], [GEN-2][gen] |
| `if T is Round { shape.radius } else { 0.0 }` | A test of a type: each type a `T` is given has one branch, and only that branch is checked | [CTRL-16][ctrl] |
| `priced<3>(5)`, `priced(5, rate: 3)` | A generic value of an operator, `operator priced<const rate: i64>(lots: i64) -> i64`, after the name or by name: its candidate has it either way | [GEN-8][gen] |
| `applied(fn(n: i64) => n + 1, lots)` | A function written where an operator takes one, in a `const fn` too: value code where the candidate declares `f: const fn(...{Ps}) -> R` | [FN-17][fn] |
| `enum Side { buy, sell }` | `Side.buy`, or `.buy` where a `Side` is expected | [TYPE-7][types] |
| `native type Symbol { text: str }`, `native const fn symbol_of(text: str) -> Symbol` | A type whose values, `==` and hash are C++; `symbol.text` reads a property | [NATIVE-6][native] |
| `valid(quote)`, `all_valid(quote)` | It has a value, for a struct in one field; every field has | [TIME-9][time] |
| `quote: Quote` | A connection per field: a reader of `quote.bid` wakes for it alone | [TYPE-9][types] |
| `quote: atomic<Quote>` | One connection: every tick is a whole quote | [TYPE-9][types] |
| `desk: Desk`, `map(twice, desk.sizes)` | A field may be a `dict` or a `set`, here `sizes: dict<str, i64>`: a connection of its own, which `map` takes | [TYPE-9][types] |
| `Quote(bid: bid, ask: 3)`, `(bid, ask)`, `[bid, ask]`, `{"bid": bid}` | In a graph, of a connection `bid`: one connection, each part the one it is given or a constant | [TYPE-5][types], [EXPR-9][expr] |
| `{bid, ask}`, `{name: bid}` | In a graph, members or keys that are connections: a node, once each has a value | [EXPR-33][expr] |
| `Side(n)`, `Side(name)` | In a graph, of a connection: the member with that number or name | [TYPE-7][types] |
| `next[1] = ask`, `next[1] += ask` | In a graph, of a `var next: list<T, N>`: the list with that position replaced. Not at a live index, nor in a `list<T>` or a `dict<K, V>` | [EXPR-15][expr] |
| `count(prices)`, `delta_value(prices).updated` | Of the whole value held; what this cycle changed | [TIME-1][time], [END-3][end] |
| `delta<Quote>(ask: 3)` | A change, written out | [TYPE-16][types] |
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
| `@2026-07-24T12:00[Europe/London]` | `zoned_datetime`: a repeated hour's first, a skipped one moved on | [LEX-12][lex] |
| `@2026-07-24T12:00+01:00[Europe/London]` | The same, its offset checked | [LEX-12][lex] |
| `1h30m`, `500ms` | `duration`: `d` `h` `m` `s` `ms` `us` | [LEX-13][lex] |
| `3M`, `1B` | `tenor`: `Y` `M` `W` `D`, or `B` business days | [LEX-28][lex] |
| `rolling_window<f64, 3>`, `rolling_window<f64, 3, 2>` | The last 3 ticks, read once it holds 3; read from 2 | [TYPE-11][types] |
| `rolling_window<f64, 2s, 0s>` | The last 2 seconds, read from the first tick | [TYPE-11][types] |
| `fn previous(price: f64) -> f64 {`<br>&nbsp;&nbsp;`state held: f64? = null`<br>&nbsp;&nbsp;`when { let before = held`<br>&nbsp;&nbsp;&nbsp;&nbsp;`held = price`<br>&nbsp;&nbsp;&nbsp;&nbsp;`if before != null { return before } } }` | A node and its `state`, kept between ticks.<br>It gives the value before: there is no `lag` ([std 1][s1]) | [TIME-6][time] |
| `inject out`<br>`when modified(price) { out[name] = price }` | One entry of the result, and the others stay; `out[0] = price` a position of a list, `out.bid = price` a field | [TIME-7][time] |
| `out = price`<br>`if price < 0.0 { invalidate(out) }` | A node's result cleared, after a write or alone.<br>A write after `invalidate(out)` in one evaluation is an error | [TIME-7][time] |
| `out.bid = 1.0`<br>`invalidate(out.ask)` | One field's value cleared, as `invalidate(out[1])` does a position's. The others stay | [END-11][end] |
| `last_modified(out)` | When a node's result last changed, before this evaluation: its own writes do not move it.<br>`modified(out)` and `delta_value(out)` are errors | [TIME-9][time] |
| `data.is_contiguous` | Of a `bytes`: its octets are in one block of memory, as a constant's are. No part of its value | [TYPE-1][types] |
| `day.year` | A part of a date; its run is **not yet** ([2499][i2499]) | [IDX-8][idx] |

## Branches

| Write | Get, and from a branch not taken | Rule |
| --- | --- | --- |
| `if c { a } else { b }` | In a graph, one branch runs, the other stops.<br>A change ticks with the value held | [CTRL-2][ctrl], [CTRL-13][ctrl] |
| `if c { a }` | In a graph, no tick, and not valid | [CTRL-3][ctrl] |
| `if big { 100 }` | In value code, a `T?`: `null` | [CTRL-10][ctrl] |
| `let kept = if size < 0 { return 0 } else { size }` | In value code, the other arm's value: `return` leaves the function | [CTRL-10][ctrl] |
| `if q != null { q.bid } else { 0 }` | Of a `q: Quote?`, in a graph too: where it is not `null`, `q` is a `Quote` | [ERR-12][err], [TYPE-14][types] |
| `if open { return }`<br>`return x` | In a graph with a result, a bare `return` publishes nothing while that path runs; reaching the end with no value is `return.missing` | [CTRL-14][ctrl], [FN-7][fn] |
| `switch side { case .buy: { return a } default: { return b } }` | A statement: the arm that matches runs.<br>There is no `match` | [CTRL-6][ctrl] |
| `case .buy: { return a }` | One arm, for this constant | [CTRL-6][ctrl] |
| `default: { return b }` | Any other; with none, fails: `switch.unmatched` unless every enum member or both `bool` values have a `case` | [CTRL-6][ctrl] |

## Loops

| Write | Get | Rule |
| --- | --- | --- |
| `for size in sizes { total += size }` | In value code, each member of a list or a set | [CTRL-12][ctrl] |
| `for name, size in book { total += size }` | Of a dictionary, its key and value | [CTRL-12][ctrl] |
| `for price in pair { total = total + price }`, `[for price in pair: twice(price)]` | In a graph, over a connection of a `list<T, N>`: the body `N` times, as the graph is built | [CTRL-7][ctrl], [CTRL-15][ctrl], [EXPR-17][expr] |
| `[for size in sizes: size + offset]` | In a graph, over a `const sizes: list<T>`: an entry for each, as the graph is built | [EXPR-17][expr] |
| `[for i in 0..<n: offset + i]` | In a graph, `n` a `const` parameter or a local: a `list<T>` with no size.<br>With a compile-time constant for `n`, a `list<T, N>` | [EXPR-16][expr], [EXPR-17][expr] |
| `for name, price in prices { debug_print("{}: {}", name, price) }`, `[for price in prices: twice(price)]` | In a graph, over a connection of a `list<T>`, `set<T>`, `dict<K, V>` or tuple: refused, `for.sequence`.<br>Use `map`, for a list or a dictionary | [CTRL-7][ctrl], [CTRL-15][ctrl] |
| `map(twice, prices)` | In a graph, of a list or a dictionary: a child for each member, started as it enters and stopped as it leaves | [MAP-1][map], [MAP-7][map] |

## Tests

| Write | Get | Rule |
| --- | --- | --- |
| `test whole { assert 7 // 2 == 3 }` | A test: value code, and the `eval` of a graph | [TST-3][tst] |
| `assert eval doubled(value: [7, _, 9]) == [14, _, 18]` | One cell a cycle, 1us apart; `_` is no tick | [TST-6][tst] |
| `eval doubled(value: [0s: 7, 2s: 9])` | The same by time from the start | [TST-5][tst] |
| `let seen = eval doubled(value: [7, _, 9])` | The trace, to compare or give to a `const fn` | [TST-3][tst] |
| `assert raises("numeric.division_by_zero") { let bad = 1 // 0 }` | The block fails with this code | [TST-10][tst] |
| `run{length: 500ms} prices()` | Real time, in an `integration_test` only | [TST-17][tst] |
| `eval beats()` | An application's run, simulated; `run` is in real time | [RUN-3][run] |
| `eval third(value: [1.0]) =={abs: 0.01} [0.33]` | A trace within a tolerance; **not yet** ([core 718][c718]) | [TST-4][tst] |
| `eval beats(beat: [true])` | A tick of a `signal`; **not yet** ([1286][i1286]) | [TST-5][tst] |

## Also not yet

| Write | What is missing | Rule |
| --- | --- | --- |
| `map(mul_, sizes, 2)`, `reduce(add_, sizes, 0)` | **Not yet** in value code ([core 752][c752]) | [MAP-11][map], [RED-8][map] |
| `first_price(pair)` | A connection of a `list<T, N>` given to a `list<T>` of a node or a graph: its run is **not yet** ([1045][i1045]). A `const fn` takes it, once every entry is there | [TYPE-10][types] |
| `if shape is Round { shape.radius } else { 0.0 }` | A test of the struct a value holds, which `shape` then is; its run is **not yet** ([2779][i2779]) | [ERR-12][err] |
| `const FEEDS: BufferPool = make_buffer_pool{buffer_size: 65_536}()` | A pool of memory for each run, which `bind link{pool: FEEDS} at "a"` gives a native adaptor and a hook reads, `FEEDS.used_bytes`; `inject buffer_pool` is the run's own. **Not yet** ([core 825][c825]) | [TIME-8][time] |
| `return held` | Of a struct, tuple, list or dictionary that holds a window: **not yet** ([2417][i2417]); `return delta_value(held)` gives what changed | [TIME-7][time] |
| `reduce{associative: true, commutative: true}(plus, book)` | Of a dictionary, set or growing list; run **not yet** ([370][i370]) | [RED-4][map] |

[asg]: https://github.com/hhenson/hgl_core/blob/main/spec/compound-assignment.md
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
[map]: https://github.com/hhenson/hgl_core/blob/main/spec/mapping.md
[num]: https://github.com/hhenson/hgl_core/blob/main/spec/numeric-operators.md
[ops]: https://github.com/hhenson/hgl_core/blob/main/spec/scalar-operators.md
[run]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/program-execution.md
[svc]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/services-and-adaptors.md
[tadd]: https://github.com/hhenson/hgl_core/blob/main/spec/temporal-arithmetic.md
[ten]: https://github.com/hhenson/hgl_core/blob/main/spec/tenor-operations.md
[time]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/temporal-model.md
[tst]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/tests-and-eval.md
[native]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/native-boundaries.md
[types]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/types-and-values.md
[c187]: https://github.com/hhenson/hgl_core/issues/187
[c423]: https://github.com/hhenson/hgl_core/issues/423
[c718]: https://github.com/hhenson/hgl_core/issues/718
[c752]: https://github.com/hhenson/hgl_core/issues/752
[c825]: https://github.com/hhenson/hgl_core/issues/825
[i370]: https://github.com/hhenson/hgl-compiler/issues/370
[i1045]: https://github.com/hhenson/hgl-compiler/issues/1045
[i1286]: https://github.com/hhenson/hgl-compiler/issues/1286
[i2417]: https://github.com/hhenson/hgl-compiler/issues/2417
[i2279]: https://github.com/hhenson/hgl-compiler/issues/2279
[i2499]: https://github.com/hhenson/hgl-compiler/issues/2499
[i2779]: https://github.com/hhenson/hgl-compiler/issues/2779
[s1]: https://github.com/hhenson/hgl_std/issues/1
