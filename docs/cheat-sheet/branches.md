# Branches

The [cheat sheet](../cheat-sheet.md) says what **not yet** and **In hgraph** mean.

| Write | Get, and from a branch not taken | Rule |
| --- | --- | --- |
| `if c { a } else { b }` | In a graph, one branch runs, the other stops.<br>A change ticks with the value held | [CTRL-2][ctrl], [CTRL-13][ctrl] |
| `if c { scaled(a, by: 6 // d) } else { a }` | In a graph, `6 // d` is worked out once, before the run, though the branch may never run; so is a `get` or `put` there. A failure ends the run at startup | [FN-3][fn], [FN-9][fn] |
| `let marks: list<i64, 2> = [bid, ask]`<br>`if c { latest(marks) }` | A branch reads a list, struct or tuple made outside it of separate connections, with the values held as it starts | [CTRL-2][ctrl], [EXPR-9][expr], [EXPR-15][expr] |
| `if c { a }` | In a graph, no tick, and not valid | [CTRL-3][ctrl] |
| `if big { 100 }` | In value code, a `T?`: `null` | [CTRL-10][ctrl] |
| `if tier == 1 { 10 } else if tier == 2 { 20 }` | In value code, a `T?`: `null` where no condition holds | [CTRL-10][ctrl] |
| `let rate = if a { 1.5 } else if b { 2 } else { 3 }` | In value code, infers `f64` for the whole conditional and widens the integers in the nested arms | [CTRL-10][ctrl], [EXPR-5][expr] |
| `let rate = if a { 1.5 } else if b { 2 } else { null }` | The inferred type is `f64?`. The middle arm gives `2.0` and the last gives `null` | [CTRL-10][ctrl], [EXPR-5][expr], [TYPE-14][types] |
| `let kept = if size < 0 { return 0 } else { size }` | In value code, the other arm's value: `return` leaves the function | [CTRL-10][ctrl] |
| `{ let fee = 2`<br>`if size < 0 { return fee }`<br>`total += fee }` | In value code, a block as a statement. It can assign an outer `var` and return from the function. `fee` ends with it. From a size of 5 the total is 7, and from -1 the result is 2 | [CTRL-10][ctrl], [CTRL-5][ctrl] |
| `let z = { if cond { return y }`<br>`x }`<br>`return z + 1` | The graph returns `y` while `cond` is true. Only the other branch binds `z` to `x` and adds one. | [CTRL-5][ctrl], [CTRL-10][ctrl] |
| `if key { if other { return 1 } }`<br>`return 0` | Two paths reach `return 0`, so lowering writes one extra copy. Repeating the guard doubles the paths each time. Each target refuses a graph with more extra copies than [`--returning-passes-limit`](../architecture/cli.md#limits-of-lowering) gives, 128 by default. | [CTRL-5][ctrl], [CTRL-14][ctrl] |
| `if q != null { q.bid } else { 0 }` | Of a `q: Quote?`, in a graph too: where it is not `null`, `q` is a `Quote` | [ERR-12][err], [TYPE-14][types] |
| `fn has_quote(q: Quote?) -> bool => q != null` | A graph publishes whether each nullable quote is present | [ERR-12][err], [TYPE-14][types] |
| `x != null && x > 3`<br><code>x == null &#124;&#124; x > 3</code><br>`q != null && ({ let current = q`<br>`current.bid > 3 })` | In a graph, a null test guards the remaining comparisons, including a field read through a block's `let` | [EXPR-6][expr], [ERR-12][err] |
| `(if gate { null } else { null }) == null` | In value code, evaluates the condition and tests the selected null. No payload type is needed. A graph accepts it with a `const gate`. A temporal `gate` rejects: the connection has no type | [ERR-12][err], [TYPE-14][types], [CTRL-10][ctrl] |
| `let leg = what.leg`<br>`if leg != null { return worth(leg, spot) }`<br>`when { return leg != null && leg.id != "" }` | The guard narrows `atomic<Leg?>` to `atomic<Leg>` in a graph call. The graph takes the fallback on a null publication. A hook reads the held `Leg` after the guard | [ERR-12][err], [TYPE-9][types] |
| `not_null(what.leg)` | Keeps the `atomic<Leg>` connection and skips null publications | [FILT-5][filt], [TYPE-9][types] |
| `fn ack(x: tuple<>?) -> bool => x != null` | A presence-only nullable connection: `()` is present, `null` is absent | [TYPE-14][types] |
| `if open { return }`<br>`return x` | In a graph with a result, a bare `return` publishes nothing while that path runs; reaching the end with no value is `return.missing` | [CTRL-14][ctrl], [FN-7][fn] |
| `switch side { case .buy: { return a } default: { return b } }` | The matching arm runs. If a temporal selector loses its value, the arm stops. Even the same value starts a fresh arm when it returns. | [CTRL-2][ctrl], [CTRL-6][ctrl] |
| `switch b { case true: return 1 case false: return -1 }` | An ordinary nullable or result selector reads its payload. | [CTRL-12][ctrl] |
| `const FIRST: bool = 0 =={forced: true} 0`<br>`switch b { case FIRST: return 1 case false: return 2 }` | With an `eq_` implementation that returns `forced`, `FIRST` is true. Both values return, so no default is needed. | [CTRL-6][ctrl] |
| `var case = 0`<br>`switch true { case true: case = 1 }` | The arm assigns 1 to the local named `case`. | [LEX-10][lex], [CTRL-6][ctrl] |
| `switch muted { case true: return default: return x }` | The next label can follow a bare `return` on the same line. This graph publishes nothing while muted. | [LEX-6][lex], [CTRL-6][ctrl], [CTRL-14][ctrl] |
| `switch x { case 1: return (case) default: return 0 }` | Returns the value named `case`. In parentheses a name is always a value. | [CTRL-6][ctrl], [LEX-10][lex] |
| `switch x { case 1: return case default: return 0 }` | Returns `case` too, and is warned of (`switch.return_value`). So is any name that a `return` takes with a label behind it on the same line. Parentheses, or the label on a line of its own, end the warning. | [CTRL-6][ctrl], [ERR-10][err] |
| `case .buy: { return a }` | One arm, for this constant | [CTRL-6][ctrl] |
| `switch side { case .buy: { return 1 } case .sell: { return -1 } default: {} }` | Both sides return. The compiler checks the default, but no side can select it. | [CTRL-6][ctrl], [CTRL-11][ctrl] |
| `default: switch choice { case 1: return x }` | A temporal switch wires even a default that no value selects. The ordinary switch inside it fails at wiring if `choice` is 2. With both named arms empty, execution continues in the parent graph. | [FN-3][fn], [CTRL-6][ctrl] |
| `default: { return b }` | Any other; with none, fails: `switch.unmatched` unless every enum member or both `bool` values have a `case`. A `capture` [takes that failure](failures.md) of a temporal `switch`, which comes as the graph is evaluated, and keeps the last value. It takes none at wiring: an ordinary `switch` in a graph that matches nothing ends the run before its first cycle | [CTRL-6][ctrl], [ERR-5][err], [ERR-8][err] |
| `switch key { case 0: return x`<br>`default: let y = x + 1 }`<br>`return (fn(v: i64) => v + y)(x)` | The default binds `y` in the surrounding block. The anonymous call captures it on the path that reaches the call. | [CTRL-6][ctrl], [UNIT-12][unit], [FN-14][fn] |

[ctrl]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/control-flow-and-sources.md
[err]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/errors-and-diagnostics.md
[expr]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/expressions-and-bindings.md
[filt]: https://github.com/hhenson/hgl_core/blob/main/spec/value-filters.md
[fn]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/functions-and-phases.md
[lex]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/source-text.md
[unit]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/units-and-names.md
[types]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/types-and-values.md
