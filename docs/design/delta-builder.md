# The delta builder of the hgraph target

How a node that can write its result more than once in one evaluation gives hgraph one net change (TIME-7, END-5). The design and its parts A1 to A4 are [#2026](https://github.com/hhenson/hgl-compiler/issues/2026). This page says what the code of A1 to A3 is, and of A4's first half, a `ref` result. The rules are in the [ledger](../rules/temporal-model/TIME-7.md).

A node that writes once in an evaluation, or writes fields and tuple positions that no two writes share, has no builder and publishes at the write. In any other node the handlers run with a builder in the place of `out_`. They write to it and read from it. When they have ended, or one has failed (ERR-8), it writes hgraph's output once. A write that fails for what its delta names, a position outside a fixed list, is refused before any of it is recorded (`detail::delta_check`), so the writes before it stand.

| The result | The builder | What it holds |
| --- | --- | --- |
| One endpoint: a scalar, an enum, a nullable of one, an atomic | `hglrt::WholeEvaluation` | The last value, or that it was cleared |
| A set, a dictionary | `hglrt::KeyedEvaluation` | The writes of each member or key |
| A struct, a tuple, a fixed list, a nullable of one or of a collection | `hglrt::PartsEvaluation` | For each part with one endpoint or with keys, its writes, or that it was cleared |
| A `ref` result, of any type | `hglrt::ReferenceEvaluation` | The last designation, or that it was cleared |

A dictionary's entry that is a struct, a tuple or a fixed list is held by `KeyedEvaluation` with the same record of its parts. A result with a growing list or a window in it still writes directly (A4).

## A `ref` result

A designation is two facts, kept apart (FN-16, TIME-10).

- **Which input the result follows** is the node's state. Each write sets it in order, so the last one stands also where nothing is published. Two inputs can lead to one endpoint: writing the other one is a repeat to the reader, and a later rebinding of that input moves it.
- **Which endpoint that is now** is what the builder holds and gives hgraph once. It compares the last one with the designation the result held: a repeat gives hgraph no write, and the first write after a live target expired is one. A node that writes once has no builder, and hgraph makes the comparison.

Where no handler wrote or cleared the result (`hglrt::FollowedInput`), the node refreshes the designation of the input it follows as the evaluation ends (`hglrt::after_eval`). The refresh makes the same comparison (`hglrt::publish_designation`), so a cancelled write gives hgraph none there either. A failure is passed on after both, so a captured part that fails ends with the designation it would have had.

## Where validity and losses are kept

Two facts are needed for each immediate child: whether it held a value before the cycle, and whether the cycle took it. They are kept in two places, and no reader keeps either.

1. **During the evaluation: in the builder.** The first write or clear of a part records whether the part was valid as the evaluation began. At the end a part that was written is set once. A part that was cleared is invalidated once, and only where that record says it was valid. A part that had no value and is written and cleared reaches hgraph in no form.
2. **After it: in the data of the child's own output.** hgraph stamps the child it invalidates with the cycle (`tracking().cleared_at`). Since a builder invalidates a child only where it was valid, and never after setting it, that stamp is the child's loss. It needs no copy, goes stale by itself in the next cycle, and no read consumes it. What a stamp cannot say, hglrt's record of the cycle does (`ListGrowth`, one for each run): that a part held nothing before its first write (kept by the address of the part's tracking record, as the parts of one output can share `data()`), and the validity of a growing list, whose slots a clear discards.

`removed` is then read and not stored: child `i` is in it where it is not valid now and held a value before the cycle (`detail::lost`). A composite child held one where any of its parts did (END-7).

- **A passive reader** reads the producer's data, as an active one does. When it last looked does not matter.
- **A parent assembled from connections** has no writer and no data of its own. It asks each child through that child's own link, and so finds the stamp in the output that the child comes from.
- **A reader that moved or entered in the cycle** is answered by its link first (`detail::before_cycle`, CTRL-2, CTRL-13). It never held what its new source lost.

## One program

```hgl
struct Quote {
    bid: i64
    ask: i64
}
struct Row {
    tag: i64
    quote: Quote
}

fn row(cmd: i64) -> Row {
    inject out
    when {
        if cmd == 1 { out = Row(tag: 7, quote: Quote(bid: 1, ask: 2)) }
        if cmd == 2 {
            out.tag = 6
            out.quote.bid = 3
            invalidate(out.quote)
            out.tag = 7
        }
    }
}
```

For `cmd` 1 then 2, the second evaluation ends with this in the builder:

| Part | Valid as it began | Held at the end | Given to hgraph |
| --- | --- | --- | --- |
| `tag` | yes | 7 | set to 7 |
| `quote.bid` | yes | cleared | with `quote` |
| `quote.ask` | yes | cleared | with `quote` |
| `quote` | yes | no valid part | invalidated once |

The net change is `delta<Row>(tag: 7, removed: {"quote",})`. For `cmd` 2 alone on a fresh output it is `delta<Row>(tag: 7)`: `quote` held nothing, so nothing is lost.
