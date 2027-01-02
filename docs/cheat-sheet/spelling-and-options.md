# Spelling and options

The [cheat sheet](../cheat-sheet.md) says what **not yet** and **In hgraph** mean.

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
| `map{join: .outer}(sum, bids, asks)` | Keys in any. `.left` takes the first. A written join runs once during wiring, even with one split or explicit keys | `.inner`: in all | [MAP-5][map] |
| `map{join: .left}(echo, bids)` | With one split, all three literal joins use the keys of `bids` | `.inner` | [MAP-5][map] |
| `map{join: .left}(sum, ask: asks, bid: bids)` | For growing lists, use the length of the first split parameter (`bid`). `.outer` uses the longest list. A missing position gives an invalid input | `.inner` uses the shortest list | [MAP-6][map], [MAP-8][map] |
| `map{join: .outer}(first_of, bids, asks)` | `first_of(bid: i64?, ask: i64?)`, a `const fn`, takes null for a missing key or list position | | [MAP-2][map], [MAP-8][map] |
| `map{keys: names}(sum, bids, asks)`, `map{keys: names, join: .left}(sum, bids, asks)` | These keys regardless of the join | from `join` | [MAP-5][map] |
| `map{key: "name"}(label, bids)`, `map{key: "at"}(placed, items)` | The parameter that takes the key; over a list the position, which is an `i64` | `"key"` | [MAP-9][map] |
| `reduce{associative: true}(plus, items)`, `reduce(add_, items)` in `added<const N: i64>` | Any grouping for an associative reduction. A generic fixed-size list with `requires N != 0` can be reduced without a start value. For `list<T, 0>`, the result is the start value where given, else no value. Set and dictionary reductions also require commutativity | the function's, as `add_` has | [RED-2][map], [RED-3][map], [RED-4][map], [GEN-7b][gen] |
| `reduce(add_, items)`, `reduce(mul_, items, 1)` over `set<i64>` | Sum or product in any order. An empty set gives the supplied identity | no value for an empty set without an identity | [RED-2][map], [RED-4][map], [RED-7][map] |
| `reduce(digits, items, 0)` | In order, from a start value. For an exact member type, skip gaps and keep published nulls. Passing gaps as null to a nullable callback on a growing list of nonnullable elements awaits hgl_core#871 | | [RED-2][map], [RED-5][map] |
| `a +{invalid: .identity} b` | One side is enough; `-` too | both needed | [TADD-1][tadd] |
| `flag<(@2024-02-29 < @2024-03-01)>()`, `flag<((7.0 // 0.0) == (1.0 / 0.0))>()` | Both pass `true` as a constant argument | Calendar order for dates and `.ieee` for floating division | [GEN-8][gen], [NUM-1][num] |
| `a /{zero: .error} b` | `.error` a `result`, `.fail` raises; for an `f64` result also `.ieee`, `.nan`. Applies to `//` and `%` too. In a constant, `.error` handles zero divisors but overflow still rejects | `.ieee` for an `f64` result (`/` of two `i64` too), else `.fail` | [NUM-3][num], [NUM-12][num] |
| `a /{zero: policy()} b`, `div_(a, b, zero: policy())` | With `const fn policy() -> ZeroPolicy => .fail`, a zero divisor raises `numeric.division_by_zero` | `.ieee` for an `f64` result | [GEN-8c][gen], [NUM-3][num] |
| `a =={abs: 0.5} b`, `a =={rel: 0.01} b` | Equal within a tolerance. Both `==` and `!=` reject negative or nonfinite tolerances in constants | `0.0`: exact | [NUM-4][num] |
| `impl const fn and_{lenient: bool}(lhs: bool, rhs: bool) -> bool`, `live &&{lenient: true} (bid // size > 1)` | Configured `&&` and <code>&#124;&#124;</code> evaluate the left side, the settings, then the right side. In a constant, `false &&{lenient: true} (1 // 0 > 1)` fails. Use a plain `&&` or an `if` to guard the division. | a plain `&&` stops at a false left side in value code | [EXPR-20][expr], [EXPR-6][expr], [EXPR-13][expr] |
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
| `format{sample: 2}`, `format{trigger: beat}`, `format{sample: 1}("open {engine_time:%H:%M}")`, `format("open {engine_time:%H:%M}")` | Each second line; one as `beat` ticks, also with no inputs; with no inputs and no `trigger`, one as the graph starts. `hgl-rust` refuses the last, which has no option | `1`; when an argument ticks | [FMT-6][fmt], [FMT-8][fmt], [FMT-9][fmt] |
| `format{print_delta: false}("{}", book)` | Whole, not the change; **not yet** ([core 423][c423]) | `true` | [FMT-8][fmt] |
| `debug_print{trigger: beat, sample: 10, require_valid: true}("a is {}", a)` | As `format`, but it takes no `not_valid` or `ticked`. Works on hgraph and `hgl-rust`. `hgl check --deny debug-print` [rejects each call](../architecture/cli.md#checks-a-project-can-switch-on) | the same, but `require_valid: false` | [DBG-4][dbg], [DBG-5][dbg] |
| `debug_print("plain")`, `debug_print{sample: 1}("plain")` | In a graph, with no connection: one line as the graph is built; one each time it starts | `1`, once an option is given | [DBG-2][dbg], [DBG-4][dbg] |
| `price{path: "venue.b"}(symbol)` | That instance of the service | the unnamed one | [SVC-3][svc] |
| `approve{timeout: 5s}(cost)` | How long to wait for the reply | the declaration's | [SVC-7][svc] |
| `burst{max_burst: burst}(wire("go"))` | At most so many arrivals in a cycle | all that wait | [SVC-16][svc] |
| `venue{reset: again(venue.status)}(symbols)` | A tick restarts a failed native adaptor | never | [SVC-47][svc] |
| `bind{max_pending: 500, max_status_pending: 50} socket{host: "venue.example"}`<br>`bind`<br>`{max_pending: 500, max_status_pending: 50} link::socket{host: "venue.example"}` | Native adaptor queue limits. The target may follow on the next line. At file scope the options may also start one line after `bind`, as in [venue-link](../../examples/venue-link/live.hgl) | `10_000` ([CSVC-10][csvc]), `100` | [SVC-20][svc], [SVC-44][svc] |
| `eval{length: 2s}`, `run{length: 500ms}`, `inject run_config{length: 3s}` | The run: `start`, `end` or `length`. An application injects | to the last event; `run` from now, until stopped | [CRUN-2][crun], [RUN-6][run] |
| `n = n //{zero: .fail} 2` | With `n` at 7, sets it to 3. A zero divisor raises `numeric.division_by_zero` | `.fail` for an `i64` result | [NUM-12][num] |
| `n //={zero: .fail} 2` | The same on the assignment. The policy must give the type that `n` holds, so `.error` needs a `result` there | the operator's | [EXPR-18][expr], [ASG-2][asg] |
| `log{base: 10}(value)` | For the standard library; **not yet** ([std 1][s1]) | | |
| `const fn scaled{by: i64 = 2}(n: i64) -> i64` | An option of your own | what you declare | [FN-18][fn] |

| Write | Get | In hgraph | Rule |
| --- | --- | --- | --- |
| `6.0 /{zero: ZeroPolicy.fail} 2.0` | An option's enum in full: `ZeroPolicy`, `Rounding`, `InvalidPolicy`, `InvalidInputPolicy`, `Join`; for `write`, `Stream` | `DivideByZero`, for `ZeroPolicy` | [NUM-3][num], [TYPE-7][types] |

## Limits of lowering

Options of `hgl check`, `test`, `emit`, `build` and `run`, the same
[with a target and with none](../architecture/cli.md#limits-of-lowering).
An instance is the copy of a function made for the functions it is given.

| Write | Get | Default | Rule |
| --- | --- | --- | --- |
| `hgl check --instance-size-limit 1` | No instance that copies more nodes than this | `200000` | [FN-17][fn] |
| `hgl check --instance-total-limit 10` | No instance that would take the nodes all of them copy above this. A later one that still fits is made: `applied`, and not `applied_four_times` | `2000000` | [FN-17][fn] |
| `hgl check --instance-depth-limit 512` | No instance whose body nests deeper | `512` | [FN-17][fn] |
| `hgl check --instance-growth-limit 64` | No instance where more than this many earlier calls of its chain ask for the same function, each given a shallower function for the same parameter | `64` | [FN-17][fn] |
| `hgl check --returning-passes-limit 2` | At most so many passes written out of a graph's loops that return, and so many extra copies of what follows its branches. A pass counts again for each path that writes it | `128` | [CTRL-5][ctrl] |

[asg]: https://github.com/hhenson/hgl_core/blob/main/spec/compound-assignment.md
[crun]: https://github.com/hhenson/hgl_core/blob/main/spec/execution.md
[csvc]: https://github.com/hhenson/hgl_core/blob/main/spec/services.md
[ctrl]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/control-flow-and-sources.md
[dbg]: https://github.com/hhenson/hgl_core/blob/main/spec/diagnostics.md
[expr]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/expressions-and-bindings.md
[fmt]: https://github.com/hhenson/hgl_core/blob/main/spec/formatting.md
[fn]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/functions-and-phases.md
[gen]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/generics-and-operators.md
[map]: https://github.com/hhenson/hgl_core/blob/main/spec/mapping.md
[num]: https://github.com/hhenson/hgl_core/blob/main/spec/numeric-operators.md
[ops]: https://github.com/hhenson/hgl_core/blob/main/spec/scalar-operators.md
[run]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/program-execution.md
[svc]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/services-and-adaptors.md
[tadd]: https://github.com/hhenson/hgl_core/blob/main/spec/temporal-arithmetic.md
[ten]: https://github.com/hhenson/hgl_core/blob/main/spec/tenor-operations.md
[types]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/types-and-values.md
[c423]: https://github.com/hhenson/hgl_core/issues/423
[s1]: https://github.com/hhenson/hgl_std/issues/1
