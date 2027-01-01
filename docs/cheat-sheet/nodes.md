# In a node

The [cheat sheet](../cheat-sheet.md) says what **not yet** and **In hgraph** mean.

| Write | Get | In hgraph | Rule |
| --- | --- | --- | --- |
| `fn cost(price: i64, lots: i64) -> i64 => nodes::costed(price, lots)` | A graph: no `when`, `state` or `yield` | `@graph` | [FN-2][fn] |
| `when modified(price) && valid(lots) { return price * lots }` | A node: a tick of `price` alone wakes it | `@compute_node`, `active=`, `valid=` | [TIME-3][time] |
| `when { return price * lots + 1 }` | A scalar node calculates on each tick. On hgraph and hgl-rust, integer overflow and integer division by zero report the operator’s line | `@compute_node` | [FN-7][fn], [ERR-17][err] |
| `when modified(price) && valid(price, open) { if open { return price } }` | The open flag must be valid and true for a price tick to publish. The flag itself is passive. Works on hgraph and hgl-rust | `@compute_node`, `active=`, `valid=` | [TIME-3][time], [TIME-4][time] |
| `when 12 // n > 0 && valid(out) { return 1 }` | All inputs must be valid by default. The division runs before the output check, even on the first tick. | ordered condition | [TIME-3][time], [EXPR-6][expr] |
| `when valid([])` | Runs whatever is valid; with no `valid` there, each input must be | `valid=()` | [TIME-4][time] |
| `let now = price`, `if valid(now) { return now }`<br>`let seen = tick`, `return modified(seen)`<br>`let same = quoted`, `if first { return same }` | Another name of the input `price`, read where it is used. `let held = book` then needs the guard of `held["a"]`, as `book["a"]` does. A null or tag test counts for the name it tests. A `signal` or a `ref` parameter takes another name so too. `var now = price` and `let now: i64 = price` read the value there | `valid` on the input | [ERR-14][err], [TIME-4][time] |
| `let v = items[0]`, `if valid(v) { return v }` | Another name of a pack entry, read where it is used. A guard on `items[0]` or on `v` counts for both | `valid` on the entry | [FN-19][fn], [ERR-14][err], [TIME-4][time] |
| `let c = items[0].bid`, `if valid(c) { return c }` | Hold a pack entry's child and read it under its guard | `valid` on the child | [TIME-4][time], [ERR-14][err] |
| `let best = prices[0]`, `return leading([best], null)` | Give a held child to an operator in a generic node, as `prices[0]` itself is given | `all_valid` on the list | [ERR-14][err], [GEN-7][gen] |
| `when { return items[0] }` | On hgraph, a fixed-list pack entry passes its current change to a matching result and stays silent on other wakes | Ordinary input validity by default | [FN-19][fn], [TIME-1][time], [TIME-7][time] |
| `let copy = items`, `if modified(copy[0]) { return delta_value(copy[0]) }` | Read the first packed input’s change under its own guard, through an alias | `modified` and `delta_value` on the entry | [FN-19][fn], [TIME-4][time], [END-3][end] |
| `when last_modified(out) == null { out = reading }` | A window node writes while its output has no publication timestamp. By default, `reading` must be valid. The timestamp starts at `null` | Guard uses the timestamp captured before the handlers run | [TIME-4][time], [TIME-9][time], [END-6][end] |
| `last_modified(items[0])` | Read a packed input's last publication time. It is `null` before the input first publishes | Timestamp of the entry | [FN-19][fn], [TIME-9][time], [END-6][end] |
| `when valid(getattr_(items["q"], "bid")) && valid([]) { return items["q"].bid }` | A pack entry's field, guarded by its name as a constant | `valid` on the child | [GEN-19][gen], [TIME-9][time] |
| `fn lot_at<...As>(at: i64, items: ...As) -> i64`, `when valid(at) { return items[0][at] }` | A pack entry's child at an index known when the program runs | none | [TIME-1][time] |
| `fn constrained_bid<T>(q: T) -> i64 requires T == Quote`, `when valid(q.bid) && valid([]) { return q.bid }` | Query and read a field of a constrained generic input under its own guard | `valid` on the child | [GEN-7][gen], [TIME-1][time], [TIME-9][time] |
| `fn named_bid<T, const f: str>(q: T) -> i64 requires T in {Quote}`, `when valid(getattr_(q, f)) && valid([]) { return getattr_(q, f) }` | Guard the child named by a generic constant or guard a nested field with `valid(getattr_(book.quote, "bid"))`. On a concrete receiver, `valid(getattr_(w, f).bid)` also proves the parent valid | `valid` on the child | [GEN-8][gen], [GEN-19][gen], [TIME-9][time] |
| `when valid(q.ask) { return q.ask }`, `when all_valid(q) && q != null {`<br>`let known: Quote = q` | Of a `q: Quote?`, read one field under its own guard, or the whole quote once each field has a value and it holds no null | `valid` on the child, `all_valid` on the whole | [ERR-12][err], [TIME-1][time], [TIME-9][time] |
| `when valid(book["a"].bid) { return book["a"].bid }` | Read one field of a dictionary’s entry under its own guard. On hgraph, the entry’s other fields and the other entries may have no value yet | `valid` on the child | [TIME-1][time], [TIME-9][time], [TYPE-9][types] |
| `let b = w.item.bid`, `if valid(b) {`<br>`let change = delta_value(w.item)` | The guard on an inferred child alias also admits its parent's delta | `valid` on the child | [ERR-14][err], [TIME-9][time] |
| `when valid(h.parts) {`<br>`let p = h.parts`<br>`return (fn() -> bool { return p == null })()` | A function called immediately can test a list through its child alias. The test returns true if the list has a gap | Check whether the whole list is available | [ERR-14][err], [FN-14][fn] |
| `fn told(price: i64)` | A node with no result (a sink). Stays live even in an unread branch, `capture` or `map`, where what a kept child returns also runs (and can fail), while an unread node with a result is wired out | `@sink_node` | [FN-2][fn], [FN-3][fn] |
| `month_noted(day.month)`<br>`month_noted(day.month)` | Two equal calls of a sink in one graph are one node, and equal reads of `day.month` are one input: the sink runs once each time `day` ticks. With the second call in a branch, `if on { month_noted(day.month) }`, a tick of `day` while `on` is true runs it twice, as a branch is a graph of its own | one `@sink_node` | [FN-3][fn], [IDX-8][idx] |
| `fn retain<T>(input: T) { when modified([]) { } }`, `retain(ids)`, `retain(quote)` | A generic sink keeps its input live without waking. It works on hgl-rust for each input type that the target writes, such as `i64`, a set or a struct, including through a direct graph call whose result is unread | `@sink_node`, `active=()` | [GEN-2][gen], [FN-3][fn], [TIME-3][time] |
| `yield 1s: 1` | A source: a value, so long after the last | `@generator` | [SOURCE-1][ctrl], [SOURCE-2][ctrl] |
| `inject clock`<br>`{ yield 1us: clock.evaluation_time }` | A source that reads the clock as its body runs, here one step before the value is out. It can also inject `logger` and `global_state`. With an `inject`, every yield belongs in one block. On both targets | `@generator` with `CLOCK` | [SOURCE-1][ctrl], [CAP-3][cap] |
| `requires T in {duration, i64} && T != i64`<br>`cache n: i64 = 7`<br>`{ yield t: n }` | Only `duration` remains for `t: T`. With a cache, every yield belongs in the generator block. | `@generator` | [SOURCE-1][ctrl], [SOURCE-2][ctrl], [GEN-7][gen] |
| `start { append(seen, 0) }`, `stop { write("done\n", .err) }` | Run once, as the node starts and as it stops | `@f.start`, `@f.stop` | [TIME-5][time] |
| `valid()`, `modified()` | Select every temporal input. In `start` they reject with `input.lifecycle` if the node has a temporal input. `valid([])` and `modified([])` select none. With no temporal inputs an alarm handler reads `modified()` as false and `modified([])` as true | `valid`, `modified` | [TIME-3][time], [TIME-5][time] |
| `cache seen: list<i64> = []` | As `state`, but made anew at each start and never recorded | `STATE`; for `state`, `RECORDABLE_STATE` | [TIME-6][time] |
| `append(seen, price)`, `extend(seen, [price, price])` | One entry, or each of a list, put at the end of a `var`, `state` or `cache` | none | [LIST-1][list], [LIST-2][list] |
| `append(steps, steps[0] + 1)`, `extend(steps, steps)` | The argument may read the list that grows. It is evaluated first: `[4]` becomes `[4, 5]`, then `[4, 5, 4, 5]` | none | [FN-15][fn], [LIST-1][list], [LIST-2][list] |
| `inject scheduler`, `schedule(scheduler, 2us, tag: "poll")` | A wake after a duration or at a `datetime`; the tag's last one replaces it | `SCHEDULER`, `.schedule` | [CAP-4][cap] |
| `schedule(scheduler, clock.evaluation_time, on_wall_clock: true)` | Outside `start`, drops the request and warns once per node start | `on_wall_clock` defaults to false | [TIME-8][time], [CAP-4][cap] |
| `when scheduled() { return "woken" }` | The handler for that wake. Bare `scheduled` without a binding gives `name.unknown`. | `.is_scheduled_now` | [TIME-9][time], [UNIT-10][unit] |
| `un_schedule(scheduler)`, `un_schedule(scheduler, tag: null)`, `un_schedule(scheduler, tag: "poll")`, `reset(scheduler)` | An omitted or null tag cancels the earliest untagged pending wake, if any. A string cancels the wake under that tag. `reset` cancels all pending wakes. | `.un_schedule`, `.reset` | [CAP-4][cap], [CAP-8][cap] |
| `inject alarm` | A cheaper scheduler: the earliest wake alone, no tag and no cancelling | none; `SCHEDULER` | [CAP-5][cap], [TIME-11][time] |
| `inject clock`, `clock.evaluation_time` | This cycle's time; also `.now`, `.cycle_time` and `.next_cycle_evaluation_time` | `CLOCK`, `EvaluationClock` | [CAP-3][cap] |
| `inject logger`, `log_info(logger, format("price {}", price))` | The run's log; also `log_debug`, `log_warning`, `log_error` | `LOGGER` | [CAP-2][cap] |
| `log_message(logger, .warning, "seen")` | The same at a `LogLevel` you give | `LOGGER.log` | [CAP-2][cap] |
| `inject global_state`, `put(global_state, "count", 0)` | One store for the run. `get<i64>(global_state, "count")` gives a `result`, `has` asks | `GlobalState` | [CAP-6][cap], [TIME-12][time] |
| `activate(price)`, `passivate(price)`, `is_active(price)` | Whether an input's ticks wake the node | `.make_active()`, `.make_passive()`, `.active` | [TIME-9][time] |
| `when all_valid(quote) { return (quote.bid + quote.ask) / 2.0 }`, `return Level(bid: price - 1.0, ask: price + 1.0)`, `for size in sizes { sum += size }` | A node reads the parts of a struct, a tuple or a `list<f64, 3>` and gives one whole. On hgraph and hgl-rust, there for parts that are scalars, enums, a `?` of one, structs, tuples and lists of a fixed length, in one another. On both targets `out.bid = price` writes only the bid. On hgraph, `out.ask = out.bid + 1.0` reads the bid just written. An unwritten ask starts unset and later keeps its value | `TSB`, `TSL` | [TYPE-5][types], [TIME-7][time], [TIME-9][time] |
| `when valid(depth.sizes[1]) { return depth.sizes[1] }`, `when all_valid(depth) { return depth.note }` | Read one position of a list in a struct as soon as it has a value, and an optional field. `all_valid` does not wait for a `?` field, which is null until it has a value | `TSB`, `TSL` | [TYPE-5][types], [TIME-1][time], [TIME-9][time] |
| `out.tags = tags` with `tags: atomic<list<i64>>?` in the result's struct | On hgraph, a list publishes the field and a null withdraws it: `valid` of the field is then false | The field starts unset | [TYPE-14][types], [TIME-7][time] |
| `when all_valid(q) { var saved = q`<br>`return saved }` | Read a whole two-price quote and publish both fields. A bid alone waits for the first ask. Later bid changes publish the held ask too | `all_valid=` | [TIME-1][time], [TIME-7][time] |
| `when { return q }`, `when { return delta_value(q) }`, `when { out.quote = q }`, `when valid(ladder.main) { return ladder.main }` | Forward the delta of an input, or of a child of one, to a matching result or output field, including a nullable field. A bid can publish before the ask arrives. An unchanged ask stays quiet. A struct, tuple, list, set or dictionary that did not tick writes nothing | `valid=` | [TIME-1][time], [TIME-7][time] |
| `when all_valid(r) && all_valid(r.prices) { return r }` | On hgraph and hgl-rust, the field is valid on the first arrival. The window defaults to a minimum of two for `rolling_window<i64, 2>`, so forwarding starts with the second arrival | `all_valid=` | [TIME-7][time], [TIME-9][time], [TYPE-11][types] |
| `let w = d["hall"]`<br>`return w` | An entry of a dictionary that is a window passes on what arrived in it, on hgraph and hgl-rust. An arrival in another entry, or a value that only leaves, writes nothing | `valid=` | [TIME-7][time], [TYPE-9][types], [ERR-14][err] |
| `when all_valid(prices) { return prices[-1] - prices[0] }` | Of a `rolling_window`, the newest value less the oldest, once it holds its minimum; `len(prices)` is how many it holds. On hgraph and hgl-rust, there for a window of a scalar that a node gives to a node | `all_valid=` | [TYPE-11][types], [TIME-9][time] |
| `when modified(d["a"]) { return delta_value(d["a"]) }` | With a duration window and an `i64?` result, get the arrival or `null` on departure alone. A plain `i64` is rejected even when a generic argument supplies the window size | `.delta_value` | [TYPE-11][types], [ERR-14][err], [GEN-7][gen] |
| `let gone: result<i64, error> = removed_value(prices)`, `delta_value(prices)` | A window gives the departure and arrival separately, even below its minimum. Test each result with `is_ok` before reading `.value`. Both work on hgraph and hgl-rust for scalar windows | `.removed_value`, `.delta_value` | [END-3][end], [END-9][end] |
| `let held: list<i64> = out` | Read the node's own window after a write, oldest first. A second write replaces this cycle's arrival | `_output` | [TIME-7][time] |
| `eval adjusted([2, 5, 6])` | A window result shows each arrival, here `[4, 9, 15]`. A departure alone adds no value | `eval_node` | [TST-16][tst] |
| `fn chosen(ref low: i64, ref high: i64, first: bool) -> ref i64` | Passes on a connection. When a saved entry or list position leaves its collection, ordinary readers lose its value, including a valid empty collection, while a `ref` follower stays quiet | `REF[TS[int]]` | [FN-16][fn], [TIME-10][time], [END-10][end] |
| `fn present<T>(ref input: T) -> bool` | A call cannot bind a `ref` input to a signal or a window, or a `ref` result to a window | `REF` | [FN-16][fn], [TYPE-12][types] |
| `tick: signal` | Only that it ticked; any connection fits. Works on hgraph and hgl-rust | `SIGNAL` | [TYPE-12][types] |
| `write("priced\n", .err, flush: true)` | Text to `.err`, or to `.out` by default, with no line end added. Works in a handler on hgraph and hgl-rust | `print_` | [OUT-1][out], [OUT-2][out] |
| `when {`<br>`{ let fee = price + 1`<br>`write(format("fee {}\n", fee), .err) }`<br>`return price }` | A block as a statement of a handler. Its names end with it and the value of its last line is dropped. Works on hgraph and hgl-rust | none | [CTRL-5][ctrl], [FN-7][fn] |
| `keys(book)` | The keys of a dictionary as a `set`. In a node, a held quote with a missing price makes the read fail with `value.unset_read`. The set ticks as the keys change and loses its value when a saved dictionary position leaves its list, even when the keys were empty | `keys_`, `.key_set` | [SET-1][map], [TIME-1][time], [END-10][end] |

[cap]: https://github.com/hhenson/hgl_core/blob/main/spec/capabilities.md
[ctrl]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/control-flow-and-sources.md
[end]: https://github.com/hhenson/hgl_core/blob/main/spec/temporal-endpoints.md
[err]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/errors-and-diagnostics.md
[expr]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/expressions-and-bindings.md
[fn]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/functions-and-phases.md
[gen]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/generics-and-operators.md
[idx]: https://github.com/hhenson/hgl_core/blob/main/spec/indexing-and-members.md
[list]: https://github.com/hhenson/hgl_core/blob/main/spec/list-operations.md
[map]: https://github.com/hhenson/hgl_core/blob/main/spec/mapping.md
[out]: https://github.com/hhenson/hgl_core/blob/main/spec/output.md
[unit]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/units-and-names.md
[time]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/temporal-model.md
[tst]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/tests-and-eval.md
[types]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/types-and-values.md
