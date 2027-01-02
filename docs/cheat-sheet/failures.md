# When something fails

The [cheat sheet](../cheat-sheet.md) says what **not yet** and **In hgraph** mean.

`hgl explain type.mismatch` prints what a code in a report means and the rule behind it.
[It takes a rule too](../architecture/cli.md#explaining-a-rule-or-a-code).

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
| `capture(step, 3).value` inside a directly called graph | Giving `step` an ordinary function rejects the call with `capture.phase`. The call has no connection to capture | [ERR-7][err] |
| `capture(increment, derived).value` in a callback | A captured local that settles to an ordinary value gives `capture.phase` when the graph is specialized | [ERR-7][err] |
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
| `reduce(larger, [seen.value, value], 0)`<br>`map(increment, [seen.value, value])` | A list written out can hold `seen.value` or `seen.error`, as it can any connection: the larger of the two, and one more than each | `reduce_` or `map_` over a `TSL` of the two outputs | [ERR-7][err], [RED-5][map], [MAP-1][map] |
| `saved(take, seen.value)` | Where the captured call has a `ref` result, the connection it returned: `saved` keeps the bid after `best` moves to the ask | `out` keeps the value. A `REF[TS[int]]` beside it gives a `ref` reader the connection | [ERR-7][err], [FN-16][fn] |
| `capture{restart: false}(attempt_number, value)` | `restart` is `true` unless written. With `false` no new instance starts and `seen.error` ticks once. `seen.value` keeps following an endpoint outside the part that the call returned: by `ref`, or from `return prices[key]` with a plain `i64` result. What a node of the part gave keeps its last value without a tick, and so does an ordinary argument given straight back, `return price`. | none | [ERR-8][err] |
| `switch key { case 1: return price }` in `capture{restart: false}(case_price, key, price)` | Key 2 matches no case: `seen.error` ticks once, with `switch.unmatched`. `seen.value` keeps the 7 that case 1 returned. By the rule it also goes on following the outside `price`, to a later 8: the `hgl-rust` runtime does, and hgraph stays at 7 ([#5887][i5887]). The `return` that [FN-7][fn] asks for after the `switch` is not reached | none | [ERR-8][err], [CTRL-6][ctrl], [FN-7][fn] |
| `seen.error` | An `error`: its `.message`, its `.code` or null, and its `.context`, the node, the phase and the time | `NodeError` | [ERR-4][err] |
| `result<i64, error>` | A value or a failure, as data | none | [ERR-2][err] |
| `ok(attempt)`, `ok(quote)` | A success that holds the value. Of a connection, as `quote` is, it waits until the value is whole, each required field valid, and is cleared, with no failure, once it no longer is | none | [ERR-2][err], [ERR-15][err] |
| `quoted(pulse, quote)` | In a graph, a connection given where its result is expected is made the success that `ok(quote)` is | none | [ERR-15][err], [GEN-5d][gen] |
| `known_price(attempt_price(value))` | In a graph, a result given where an `i64?` is expected: null for a failure. Where an `i64` is expected it is refused, as an `i64?` is: give it whole to a node, or to `ok_value` or `not_null` | none | [ERR-15][err], [ERR-12][err] |
| `err(error(message: "negative input", code: "lots.negative"))` | The failure of one. By itself it stops nothing | none | [ERR-2][err], [ERR-4][err] |
| `is_err(seen.value)` | Whether it is a failure; `is_ok` is the other | none | [ERR-3][err] |
| `lots_found(value) == null` | In a graph, of a `result<i64?, error>`: true for a failure and for a success that holds null. The failure ends nothing | none | [ERR-15][err] |
| `let checked_value: i64 = checked(value, value)` | How a failure is raised: an `err` taken where its value is expected. There is no `raise` to write | `raise` | [ERR-5][err], [ERR-15][err] |
| `fn sized{floor: i64?}(lots: i64)` with `expect floor != null` | `sized(lots)` skips the check because the omitted input never publishes. `sized{floor: null}(lots)` fails the check at compilation | none | [FN-18][fn], [FN-20][fn] |
| `expect lots > 0 raises "lots.negative"` | A failed check reports this code and `expect lots > 0` before the body runs. A call whose constants make it false is refused with the code where it is compiled | an `if` and a `raise` | [FN-20][fn] |
| `expect all_positive(sizes) raises "lots.negative"`<br>`check_sizes({0, 2})` | The compiler runs the loop over the constant set and refuses the call with `lots.negative`. A helper can also loop over dictionary keys and values. | an `if` and a `raise` | [FN-20][fn], [CTRL-12][ctrl] |
| `errors { "lots.negative", "lots\u{0}zero", "node.no_activation" }` | A module may declare a warning code for a user error. Only the error satisfies `assert raises`. Use `"impl.unmatched"`, `"graph.instance_limit"`, `"struct.unknown"` and `"mesh.circle"` directly in `error(...)`. Declaring any of them gives `name/error_code.duplicate` | none | [ERR-16][err], [GEN-42][gen], [TIME-9a][time], [MESH-10][mesh] |
| `assert raises("lots\u{0}zero") { eval nonzero(lots: [0]) }` | In hgraph, the whole guard code must match, including U+0000 | `pytest.raises` | [ERR-16][err], [FN-20][fn], [TST-10][tst] |
| `assert raises("lots.negative") { doubled(-1) }` | In a test, a failure that nothing captures | `pytest.raises` | [TST-10][tst] |
| `assert eval failures(value: [8, -1, _, 9]) == [_, negative, _, _]` | In a test, one that is captured: its message and code are compared, its `.context` is not | `eval_node` | [ERR-4][err] |
| `const fn lots_as_text() -> i64 => "ten"` | `error[type/type.mismatch]`. `hgl explain type.mismatch` prints the code's row in the catalogue and the rules it cites, and `hgl explain RULE`, with the ID in the last column, prints that rule. The output is text unless `--json` is given, which writes one record | none | [EXPR-5][expr] |

[ctrl]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/control-flow-and-sources.md
[err]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/errors-and-diagnostics.md
[expr]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/expressions-and-bindings.md
[fn]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/functions-and-phases.md
[gen]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/generics-and-operators.md
[map]: https://github.com/hhenson/hgl_core/blob/main/spec/mapping.md
[mesh]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/meshes.md
[time]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/temporal-model.md
[tst]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/tests-and-eval.md
[i5887]: https://github.com/hhenson/hgl-compiler/issues/5887
[p645]: https://github.com/hhenson/hgl_spec/issues/645
