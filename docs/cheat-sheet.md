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
| `map{join: .outer}(sum, bids, asks)` | Keys `.inner` in all, `.outer` in any, `.left` in the first | `.inner` | [MAP-5][map] |
| `map{keys: names}(sum, bids, asks)` | These keys, and no `join` | from `join` | [MAP-5][map] |
| `map{key: "name"}(label, bids)` | The parameter of `label` that takes the key | `"key"` | [MAP-9][map] |
| `reduce{associative: true}(plus, items)` | Any grouping; `commutative: true` any order, for a set or dictionary | what the function declares, as `add_` does | [RED-3][map], [RED-4][map] |
| `reduce(digits, items, 0)` | In order, from a start value | | [RED-5][map] |
| `a +{invalid: .identity} b` | One side is enough; `-` too | both needed | [TADD-1][tadd] |
| `a /{zero: .error} b` | `.ieee` infinity or NaN, `.nan`, `.error` a `result`, `.fail` raises; `//`, `%` too | `.ieee` for `f64`, else `.fail` | [NUM-3][num], [NUM-12][num] |
| `a =={abs: 0.5} b`, `a =={rel: 0.01} b` | Equal within a tolerance; `!=` too | `0.0`: exact | [NUM-4][num] |
| `london =={utc: true} utc` | The same instant, whatever the zone | `false` | [TYPE-2][types] |
| `convert<i64>{invalid: .fail}("12")` | `.error` a `result`, `.fail` raises | `.error` | [OPS-7][ops] |
| `join{separator: ", "}("a", "b")` | `"a, b"` | `" "` | [OPS-11][ops] |
| `day +{calendar: Weekdays()} 1B` | The calendar that says what a business day is | `Weekdays()` | [TEN-5][ten] |
| `day +{rolling_rule: Rolling.modified_following} 1M` | Moved to a business day: `.following`, `.preceding`, or `.modified_...` of each | not moved | [TEN-8][ten] |
| `format{require_valid: false, not_valid: "-"}("{} {}", a, b)` | A missing value written, as this text | `true`, `"<not valid>"` | [FMT-8][fmt] |
| `format{ticked: "!"}("{*} {*}", a, b)` | The mark `{*}` puts on what ticked | `"*"` | [FMT-9][fmt] |
| `format{sample: 2}`, `format{trigger: beat}` | One line in so many; a line when `beat` ticks | `1`; when an argument ticks | [FMT-8][fmt] |
| `format{print_delta: false}("{}", book)` | Whole, not the change; **not yet** ([core 423][c423]) | `true` | [FMT-8][fmt] |
| `debug_print{trigger: beat, sample: 10, require_valid: true}` | As `format` | the same, but `require_valid: false` | [DBG-4][dbg], [DBG-5][dbg] |
| `price{path: "venue.b"}(symbol)` | That instance of the service | the unnamed one | [SVC-3][svc] |
| `approve{timeout: 5s}(cost)` | How long to wait for the reply | the declaration's | [SVC-7][svc] |
| `burst{max_burst: 2}(wire("go"))` | At most so many arrivals in a cycle | all that wait | [SVC-16][svc] |
| `venue{reset: again(venue.status)}(symbol)` | Each tick starts a failed native adaptor again | never | [SVC-47][svc] |
| `bind{max_pending: 500, max_status_pending: 50} socket{host: "venue.example"}` | How much may wait; native adaptors only | `10_000`, `100` | [SVC-20][svc], [CSVC-10][csvc] |
| `eval{length: 2s}`, `run{length: 500ms}`, `inject run_config{length: 3s}` | The run: `start`, `end` or `length`. An application injects | to the last event; `run` from now, until stopped | [CRUN-2][crun], [RUN-6][run] |
| `if{tick_on_change: false} c { a }` | No tick for the change alone; **not yet** ([2279][i2279]) | `true` | [CTRL-13][ctrl] |
| `n //={zero: .fail} 2` | An operator's option on an assignment; **not yet** ([core 187][c187]) | the operator's | [EXPR-10][expr] |
| `log{base: 10}(value)` | For the standard library; **not yet** ([std 1][s1]) | | |
| `const fn quoted{places: i64 = 2}` | An option of your own | what you declare | [FN-18][fn] |

## Services

| Declare | Call | Adaptor reads; assigns | Rule |
| --- | --- | --- | --- |
| `export feed fee() -> i64` | `fee()` | nothing; `fee = 5` | [SVC-4][svc] |
| `export subscribe price(symbol: str) -> i64` | `price(symbol)` | `price.keys`; by key | [SVC-5][svc] |
| `export request approve{timeout: duration = 1s}(cost: i64) -> response<i64, i64>` | `approve(cost)`; read its `.outcome`, a `result` | `approve.requests`; a dictionary of results | [SVC-6][svc], [SVC-7][svc] |
| `export request place{timeout: duration = 1s}(order: atomic<Order>) -> response<atomic<Order>, i64>` | `place(order)`: a struct is sent whole, as an `atomic` | `place.requests`; a dictionary of results | [SVC-42][svc], [TYPE-9][types] |
| `export publish audit(event: str)` | `audit(event)`; its run **not yet** ([2012][i2012]) | `audit.event`; nothing | [SVC-9][svc] |
| `channel wire(command: str) -> i64` | `wire("go")`, in an adaptor only | what was sent; the arrivals | [SVC-13][svc] |

| Write | Get | Rule |
| --- | --- | --- |
| `serves fee, price, approve` | After `adaptor office{...}`: one graph that serves them all | [SVC-10][svc] |
| `native adaptor socket{host: str}` | A channel served in C++ | [SVC-30][svc] |
| `bind office{prices: ["VOD.L": 71]} at "venue.b"` | The adaptor for that `path`; without `at`, for calls with none | [SVC-11][svc] |
| `wire("go")` | One arrival a cycle, in order: 1, then 2, then 3 | [SVC-16][svc] |
| `burst(wire("go"))` | All that wait, as one list of deltas: 1, 2, 3 | [SVC-16][svc] |
| `conflate(wire("go"))` | All that wait, merged; of a scalar the newest: 3 | [SVC-16][svc] |

## Values

| Write | Get | Rule |
| --- | --- | --- |
| `valid(quote)`, `all_valid(quote)` | It has a value, for a struct in one field; every field has | [TIME-1][time] |
| `quote: Quote` | A connection for each field: a reader of `quote.bid` wakes for it alone | [TYPE-9][types] |
| `quote: atomic<Quote>` | One connection: every tick is a whole quote | [TYPE-9][types] |
| `count(prices)`, `delta_value(prices).updated` | `prices` is the whole value held; its `delta_value` is what this cycle changed | [TIME-1][time], [END-3][end] |
| `delta<Quote>(ask: 3)` | A change, written out | [TYPE-16][types] |
| `ok_value(r)`, `err_value(r)`, `not_null(p)` | The values, or errors, of a `result`; the values of a `T?`; the rest do not tick | [FILT-1][filt] |
| `result<i64, error>` | `ok(...)` or `err(error(message: "..."))`; ask with `is_ok(r)`, `is_err(r)` | [ERR-2][err] |
| `let n: i64 = lots(300)`, `let p: i64? = lots(250)` | A `result` in value code: a failure is raised for `T`, `null` for `T?` | [ERR-15][err] |
| `get(prices, "b", 0)` | The entry or `0`; without the `0`, a `result` | [IDX-4][idx] |
| `prices["b"]` | The entry; in value code, a missing one raises `value.missing_key` | [IDX-4][idx] |

## Time

| Write | Get | Rule |
| --- | --- | --- |
| `@2026-07-24`, `@12:00` | `date`, `time` | [LEX-11][lex] |
| `@2026-07-24T12:00Z`, `@2026-07-24T12:00+04:00` | `datetime`, an instant | [LEX-11][lex] |
| `@2026-07-24T12:00` | `civil_datetime`: no zone, no instant | [LEX-11][lex] |
| `@2026-07-24T12:00[Europe/London]` | `zoned_datetime`: of a repeated hour the first, a skipped one moved on | [LEX-12][lex] |
| `@2026-07-24T12:00+01:00[Europe/London]` | The same, its offset checked | [LEX-12][lex] |
| `1h30m`, `500ms` | `duration`: `d` `h` `m` `s` `ms` `us` | [LEX-13][lex] |
| `3M`, `1B` | `tenor`: `Y` `M` `W` `D`, or `B` business days | [LEX-28][lex] |
| `rolling_window<f64, 3>`, `rolling_window<f64, 3, 2>` | The last 3 ticks, read once it holds 3; read from 2 | [TYPE-11][types] |
| `rolling_window<f64, 2s, 0s>` | The last 2 seconds, read from the first tick | [TYPE-11][types] |
| `state held: f64? = null` | What a node remembers. There is no `lag` ([std 1][s1]): write [`previous`](cheat-sheet/instants.hgl) | [FN-2][fn] |
| `day.year` | A part of a date; its run is **not yet** ([2499][i2499]) | [IDX-8][idx] |

## Branches

| Write | Get, and from a branch not taken | Rule |
| --- | --- | --- |
| `if c { a } else { b }` | In a graph, the branch chosen runs and the other is stopped; a change ticks with the value held | [CTRL-2][ctrl], [CTRL-13][ctrl] |
| `if c { a }` | In a graph, no tick, and not valid | [CTRL-3][ctrl] |
| `if big { 100 }` | In value code, a `T?`: `null` | [CTRL-10][ctrl] |
| `case .buy: { return a }` | An arm of `switch side { ... }`, a statement. There is no `match` | [CTRL-6][ctrl] |
| `default: { return b }` | Any other value; with none, it fails with `switch.unmatched` | [CTRL-6][ctrl] |

## Tests

| Write | Get | Rule |
| --- | --- | --- |
| `assert eval doubled(value: [7, _, 9]) == [14, _, 18]` | One cell a cycle, 1us apart; `_` is no tick | [TST-6][tst] |
| `eval doubled(value: [0s: 7, 2s: 9])` | The same by time from the start | [TST-5][tst] |
| `let seen = eval doubled(value: [7, _, 9])` | The trace, to compare or give to a `const fn` | [TST-3][tst] |
| `assert raises("numeric.division_by_zero")` | The block after it fails with this code | [TST-10][tst] |
| `run{length: 500ms} prices()` | Real time, in an `integration_test` only | [TST-17][tst] |
| `eval beats()` | An application's run, simulated; `run beats()` is in real time | [RUN-3][run] |
| `eval third(value: [1.0]) =={abs: 0.01} [0.33]` | A trace within a tolerance; **not yet** ([core 718][c718]) | [TST-4][tst] |
| `eval beats(beat: [true])` | A tick of a `signal`; **not yet** ([1286][i1286]) | [TST-5][tst] |

## Also not yet

| Write | What is missing | Rule |
| --- | --- | --- |
| `map(mul_, sizes, 2)`, `reduce(add_, sizes, 0)` | **Not yet** in value code ([core 752][c752]) | [MAP-1][map], [RED-1][map] |
| `(bid: i64?, ask: i64?)` | A function of `T?` in a `map`: its run is **not yet** ([1562][i1562]) | [MAP-5][map] |
| `reduce{associative: true, commutative: true}(plus, book)` | Over a dictionary, set or growing list: its run is **not yet** ([370][i370]) | [RED-4][map] |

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
[types]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/types-and-values.md
[c187]: https://github.com/hhenson/hgl_core/issues/187
[c423]: https://github.com/hhenson/hgl_core/issues/423
[c718]: https://github.com/hhenson/hgl_core/issues/718
[c752]: https://github.com/hhenson/hgl_core/issues/752
[i370]: https://github.com/hhenson/hgl-compiler/issues/370
[i1286]: https://github.com/hhenson/hgl-compiler/issues/1286
[i1562]: https://github.com/hhenson/hgl-compiler/issues/1562
[i2012]: https://github.com/hhenson/hgl-compiler/issues/2012
[i2279]: https://github.com/hhenson/hgl-compiler/issues/2279
[i2499]: https://github.com/hhenson/hgl-compiler/issues/2499
[s1]: https://github.com/hhenson/hgl_std/issues/1
