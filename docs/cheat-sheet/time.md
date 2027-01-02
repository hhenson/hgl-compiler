# Time

The [cheat sheet](../cheat-sheet.md) says what **not yet** and **In hgraph** mean.

| Write | Get | Rule |
| --- | --- | --- |
| `@2026-07-24`, `@12:00` | `date`, `time` | [LEX-11][lex] |
| `@2026-07-24T12:00Z`, `@2026-07-24T12:00+04:00` | `datetime`, an instant | [LEX-11][lex] |
| `@2026-07-24T12:00` | `civil_datetime`: no zone, no instant | [LEX-11][lex] |
| `@2026-07-24T12:00[Europe/London]`, `@1883-11-02T00:03:58[America/New_York]` | `zoned_datetime`: a repeated hour's first, a skipped one moved on. A historical offset can print seconds (such as `-04:56:02`). Write the offset for a compile-time constant. `hour_of<zoned>()` rejects. `flag<false && !wide(@2026-07-24T12:00[Europe/London])>()` gives `false` because it skips the call. `flag<true && !wide(@2026-07-24T12:00[Europe/London])>()` reads the time and rejects | [LEX-12][lex], [TYPE-2][types], [EXPR-6][expr] |
| `const first: civil_datetime = @0001-01-01 - 0us` | A date shifts from civil midnight. Subtracting `1us` here fails at the constant declaration | [OPS-10][ops], [ERR-9][err] |
| `@2026-07-24T12:00 + 100s` | Add a duration. A sign immediately after an offsetless date-time begins an offset if at least two digits follow it | [LEX-18][lex] |
| `@2026-07-24T12:00+01:00[Europe/London]` | The same, its offset checked; a written offset stays whole minutes (`±HH:MM`) | [LEX-12][lex], [LEX-19][lex] |
| `day.year`, `noon.hour`, `getattr_(day, "month")` | A part, an `i64`: `year`, `month`, `day`; `hour`, `minute`, `second`, `microsecond`. Read-only. A `date` has the first three, a `time` or a `zoned_time` the last four, the others all seven | [TYPE-2][types], [IDX-8][idx] |
| `offset.hour`, `written.hour` | 8 and 12: a `datetime` is read in UTC, a `zoned_datetime` in its zone | [TYPE-2][types], [IDX-8][idx] |
| `fn month_of(trade: date) -> i64 => trade.month` | In a graph, a tick each time the date ticks, with an equal month too. Works on hgraph and `hgl-rust`, of a type with no zone, and of an ordinary date too. Of a connection of a `date?` it rejects: test for `null`, or read it in a node | [EXPR-7][expr], [GEN-19][gen] |
| `1h30m`, `500ms`, `0.0000000003125d` (= `27us`) | `duration`: `d` `h` `m` `s` `ms` `us` | [LEX-13][lex] |
| `end_of_month(day)` | `@2026-07-31`, the last date of the month | [TEN-10][ten] |
| `end_of_month(@2026-09-06T00:30)` | `@2026-09-30T00:30`, keeping the civil time | [TEN-10][ten] |
| `end_of_month(@2026-09-06T00:30+01:00)` | `@2026-09-30T23:30Z`, keeping the time in UTC | [TEN-10][ten] |
| `3M`, `1B` | `tenor`: `Y` `M` `W` `D`, or `B` business days | [LEX-28][lex] |
| `rolling_window<f64, 3>`, `rolling_window<f64, 3, 2>` | The last 3 ticks, read once it holds 3; read from 2 | [TYPE-11][types] |
| `rolling_window<f64, 2s, 0s>` | The last 2 seconds, read from the first tick | [TYPE-11][types] |
| `let window = convert<rolling_window<f64, 3>>(price)` | Core collects the last three prices. The minimum defaults to the maximum | [OPS-17][ops], [GEN-8][gen], [TYPE-11][types] |
| `rolling_window<f64?, 3, 1>`, `rolling_window<set<i64>, 3, 1>` | A price that can be null: a null takes its place and counts. A set, list, dictionary or tuple is held whole | [TYPE-11][types] |
| `struct Asks { prices: rolling_window<f64?, 3, 1> }` | The same window as a struct's field: `asks.prices` keeps each arrival, a null too | [TYPE-9][types], [TYPE-11][types] |
| `struct Recent<T> { fills: rolling_window<T, 3, 1> }`, `Recent<list<tuple<i64, i64>>>` | A window of whole lists | [TYPE-9][types], [TYPE-11][types] |
| `prices: rolling_window<f64, 3, 1>?`, `Quoted(bid: bid)` | A window field, with no value if left out | [TYPE-5][types], [TYPE-14][types] |
| `fn count_held(prices: rolling_window<f64, 3, 2>?) -> i64 => len(prices)` | Count the held readings once the window reaches its minimum. An omitted window gives no count | [TYPE-11][types], [TYPE-14][types], [FN-12][fn] |
| `fn relay<T>(f: fn(T?) -> i64, x: T)`, `fn watch<T>(x: T, change: delta<T?>)` | A generic graph or node that takes a window: `relay(count_held, from_two(price))`, `watch(from_two(price), price)` | [FN-17][fn], [TYPE-14][types], [TYPE-16a][types] |
| `xs: list<Recent, 2>?`, `eval recent_count(xs: null)` | A window field makes `?` mark omission. With no default, a bare `null` leaves the list invalid and `len(xs)` gives no ticks (`[]`) | [TYPE-14][types], [TYPE-10][types] |
| `delta_value(xs).size_modified`, `eval length_change(xs: null)` | Of `xs: list<rolling_window<i64, 2>>?`: the list's new length where this cycle changed it (2 for a list cut from 3 to 2), otherwise null. In a test, a bare `null` leaves the input out, and `[null]` rejects. A `list<i64>?` can publish a null: its delta has just `value`, and it takes `[null]` | [TYPE-14][types], [TYPE-16][types], [TST-5][tst] |
| `xs: Own<atomic<list<i64>>>?`, `eval own_is_null(xs: [null])`<br>`xs: Given<atomic<list<i64>>>?`, `eval given_arrives(xs: null)`<br>`xs: Split<0, i64, atomic<list<i64>>>?`, `eval split_arrives(xs: null)`<br>`fn clear_choice<const k: i64>(x: ChoiceLed<k, atomic<list<i64>>>?)` with `requires k in {0, 1}` | With `struct Nth<const k: i64, ...Us> { value: Us[k] }` and `struct Led<const k: i64, ...Us> { inner: Nth<k, atomic<list<i64>>, ...Us> }`: `struct Own<T> { held: Led<0, T> }` holds the `atomic` that `Led` writes itself, so its null is a value, `[null]`. `struct Given<T> { held: Led<1, T> }` holds the `atomic` given as an argument, so `?` marks omission and takes a bare `null`. Each rejects the other form. A struct with two packs, `struct Split<const k: i64, ...As, ...Ps> {`<br>`left: tuple<...As>`<br>`right: Ps[k] }`, also marks omission when `Ps[0]` exposes the given `atomic`. With `struct ChoicePick<const k: i64, ...Us> { value: Us[k] }` and `struct ChoiceLed<const k: i64, ...Us> { inner: ChoicePick<k, atomic<list<i64>>, ...Us> }`, under a finite `requires` such as `k in {0, 1}` any possible choice that makes `?` mark omission makes<br>`var held = x`<br>`held = null`<br>in a hook reject with `type.mismatch`; if an impossible alternative leaves only choice 0, `held = null` is accepted. Running `Own`, `Given` or `Split` on hgraph is **not yet** supported (`Own` [#5956][i5956], `Given`/`Split` [#5988][i5988]) | [TYPE-14][types], [TYPE-12][types], [GEN-7d][gen], [GEN-10d][gen], [GEN-17][gen], [TST-5][tst] |
| `const fn sum_a(prices: dict<str, list<f64>>) -> f64 => total(prices["a"])` | Pass a dictionary of windows to a value function. Each valid window must reach its minimum before the function receives the lists | [TYPE-11][types], [FN-12][fn] |
| `fn sum_recent(price: f64) -> f64 => total(recent(price))`, `sum_a({"a": recent(price)})` | A value function takes the window as a list, even inside a dictionary. It waits for the window's minimum | [GEN-5c][gen], [FN-12][fn] |
| `operator sum_prices_in(prices: list<f64>) -> f64`, `impl const fn sum_prices_in(prices: list<f64>) -> f64 => total(prices)`, `sum_prices_in(recent(price))` | The value candidate receives the list once the window holds three prices. For `[1.0, 2.0, 3.0, 4.0]` it gives `[_, _, 6.0, 9.0]` | [GEN-5c][gen], [FN-12][fn] |
| `from_two(price)[-1]` | The newest value of a window, in a graph too; `[0]` the oldest. Waits for its minimum. Read the same way of a `rolling_window<...>?` parameter, `prices[-1]`: never, if it is left out | [TYPE-11][types], [GEN-21][gen] |
| `fn previous(price: f64) -> f64 {`<br>&nbsp;&nbsp;`state held: f64? = null`<br>&nbsp;&nbsp;`when { let before = held`<br>&nbsp;&nbsp;&nbsp;&nbsp;`held = price`<br>&nbsp;&nbsp;&nbsp;&nbsp;`if before != null { return before } } }` | A node and its `state`, kept between ticks.<br>It gives the value before: there is no `lag` ([std 1][s1]) | [TIME-6][time] |
| `fn passed_on(held: dict<str, rolling_window<f64, 2, 1>>)`<br>`when { return held }`<br>`fn window_passed_on(held: rolling_window<f64, 2, 1>) -> rolling_window<f64, 2, 1> { when { return held } }` | An input passed on. The result gets what `held` received in this cycle, here the price that arrived in a window. A window by itself is passed on to a window of the same type. On hgraph and hgl-rust, a struct or a dictionary that holds windows passes on what arrived in them. On both, any other struct, tuple, list or dictionary that holds a window is refused when published whole ([2417][i2417]). Publish what changed with `delta_value(held)` on hgraph; hgl-rust refuses that read of what holds a window, and takes `return held` | [TIME-7][time] |
| `inject out`<br>`when modified(price) { out[name] = price }` | One entry of the result, and the others stay; `out[0] = price` a position of a list, `out.bid = price` a field, `out[name].bid = price` a field of an entry. On both targets for positions of a fixed or a growing list, fields, dictionary entries and fields of entries. A growing list is extended by a write at its end or past it | [TIME-7][time] |
| `delta<list<i64, 2>>(size_modified: n)` | The size stays 2 by default. A constant change reports `delta.size_mismatch`. Publishing a computed change raises `value.size_mismatch` | [TYPE-16e][types] |
| `out[0] = delta<list<i64>>(size_modified: 2)` | In a `dict<i64, list<i64>>` result, the list at key 0 shrinks from `[1, 2, 3]` to `[1, 2]`. Other entries stay unchanged. Omitting `size_modified` here leaves the size unchanged | [TIME-7][time], [TYPE-16e][types] |
| `out = delta<set<str>>(added: {name,})`<br>`if valid(out) && len(out) > 2 { out = delta<set<str>>(removed: {name,}) }` | A result read between its writes: `len(out)` counts the name just added | [TIME-1][time], [TIME-7][time], [END-5][end] |
| `out[name] = price`<br>`out["double"] = out[name] * 2.0` | One entry of a dictionary read after its write: `out[name]` is `price` | [TIME-1][time], [TIME-7][time] |
| `out[name].bid = bid`<br>`if valid(out[name].bid) { out["copy"].bid = out[name].bid }` | On hgraph, the read gives the bid just written even when the ask is unset. The guard admits the bid alone | [TIME-1][time], [TIME-7][time] |
| `out[name][0] = price`<br>`if valid(out[name][0]) { out["copy"][0] = out[name][0] }` | On hgraph, a position of a list in an entry gives the price just written | [TIME-1][time], [TIME-7][time] |
| `out[name] = Sides(bid: bid, ask: ask)`<br>`if all_valid(out[name]) {`<br>`let sides = out[name]` | On hgraph, the whole entry read gives both prices just written. It requires `all_valid` of the entry | [TIME-1][time], [TIME-7][time] |
| `out = price`<br>`if price < 0.0 { invalidate(out) }` | A negative price clears the result. On hgraph a reader wakes only if the result held a price on entry.<br>A write after `invalidate(out)` in one evaluation is an error | [TIME-7][time], [END-4][end] |
| `out = price`<br>`if out == null { invalidate(out) }` | On hgraph the test sees the price just written. A null normally publishes a value. This handler clears it instead. | [TIME-1][time], [TIME-7][time], [END-4][end], [TYPE-15][types] |
| `invalidate(out[0])`<br>`out[0] = price` | Writing the same constant dictionary key after clearing it in one handler is an error, including through a delta update | [TIME-7][time] |
| `for side in arg_keys(Ps) {`<br>`if Ps[side] is str { invalidate(out[side]) } else { out[side] = price }` | With `bid: note, ask: price`, clears `bid` and writes `ask`. Each pass has its own key, so only a write to a key that was cleared is an error | [TIME-7][time], [CTRL-16][ctrl] |
| `out.bid = 1.0`<br>`invalidate(out.ask)` | On both targets a field, or a position of a fixed or a growing list, `invalidate(out[0])`, loses its value. The others stay, and so does the size. Clearing an absent field or position wakes nobody | [END-11][end] |
| `fn first_only(x: i64) -> Pair? {`<br>&nbsp;&nbsp;`if x > 1 { out = Pair(a: x, b: x) } else { invalidate(out.b) }` | On hgraph only, a field or position of a nullable result loses its value alone. After `Pair(a: 2, b: 2)` it publishes `delta<Pair>(removed: {"b",})` | [END-11][end], [TYPE-9][types] |
| `if !valid(out.ask) { out.ask = bid + 1.0 }` | A field, position or entry of the result is asked as the result is: `valid(out.ask)`, `all_valid(out[name])`. It sees the writes so far | [TIME-9][time] |
| `last_modified(out)` | When a node's result last changed, before this evaluation: its own writes do not move it. `null` before it first publishes.<br>`modified(out)` and `delta_value(out)` are errors | [TIME-9][time], [END-6][end] |
| `last_modified(out.bid)` | The same for one part: `null` before that part first publishes. A field or a fixed position, and a part of an entry, on hgraph only; an entry of a dictionary, `last_modified(out[name])`, and a position of a growing list, `last_modified(out[0])`, on both targets.<br>On hgraph a part of a `ref` result gives when the reference was last published before this evaluation, an empty one too, and `null` while the result holds no reference. | [TIME-9][time], [TIME-10][time], [END-6][end] |

| Write | Get | In hgraph | Rule |
| --- | --- | --- | --- |
| `@08:00[Europe/London]`, `@[Europe/London]` | `zoned_time`, `timezone` | `ZonedTime`, `ZoneId` | [LEX-11][lex], [TYPE-2][types] |
| `day_of_week(day)` | `DayOfWeek.friday` | `weekday`, a number | [TEN-11][ten], [TEN-12][ten] |
| `day_of_week(@2026-09-06T00:30+01:00[Europe/London])` | `DayOfWeek.sunday` in London, while UTC is still on Saturday | `weekday`, a number | [TEN-11][ten], [TEN-12][ten] |
| `business_day(Weekdays(), day)` | Whether it is one; your own calendar has a candidate of this | none | [TEN-5][ten] |
| `roll(Rolling.following, Weekdays(), @2026-07-25)` | The day moved to a business day | none | [TEN-7][ten] |
| `earliest_start`, `latest_end`, `smallest_step` | A run's bounds, and the least time between two cycles; `never` and `forever` are just outside | `MIN_ST`, `MAX_ET`, `MIN_TD`; `MIN_DT`, `MAX_DT` | [CRUN-2][crun], [CRUN-3][crun] |

[crun]: https://github.com/hhenson/hgl_core/blob/main/spec/execution.md
[ctrl]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/control-flow-and-sources.md
[end]: https://github.com/hhenson/hgl_core/blob/main/spec/temporal-endpoints.md
[expr]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/expressions-and-bindings.md
[fn]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/functions-and-phases.md
[gen]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/generics-and-operators.md
[idx]: https://github.com/hhenson/hgl_core/blob/main/spec/indexing-and-members.md
[lex]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/source-text.md
[ten]: https://github.com/hhenson/hgl_core/blob/main/spec/tenor-operations.md
[time]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/temporal-model.md
[tst]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/tests-and-eval.md
[types]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/types-and-values.md
[ops]: https://github.com/hhenson/hgl_core/blob/main/spec/scalar-operators.md
[i2417]: https://github.com/hhenson/hgl-compiler/issues/2417
[i5956]: https://github.com/hhenson/hgl-compiler/issues/5956
[i5988]: https://github.com/hhenson/hgl-compiler/issues/5988
[s1]: https://github.com/hhenson/hgl_std/issues/1
[err]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/errors-and-diagnostics.md
