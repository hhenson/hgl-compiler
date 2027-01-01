# The delta builder of the hgraph target

How a node that can write its result more than once in one evaluation gives hgraph one net change (TIME-7, END-5). The design and its parts A1 to A4 are [#2026](https://github.com/hhenson/hgl-compiler/issues/2026). This page says what the code of the four parts is. The rules are in the [ledger](../rules/temporal-model/TIME-7.md).

A node that writes once in an evaluation, or writes fields and tuple positions that no two writes share, has no builder and publishes at the write. In any other node the handlers run with a builder in the place of `out_`. They write to it and read from it. When they have ended, or one has failed (ERR-8), it writes hgraph's output once. A write that fails for what its delta names, a position outside a list, is refused before any of it is recorded (`detail::delta_check`), so the writes before it stand. Two writes of positions of a list that grows are always held, as each can move its length.

| The result | The builder | What it holds |
| --- | --- | --- |
| One endpoint: a scalar, an enum, a nullable of one, an atomic | `hglrt::WholeEvaluation` | The last value, or that it was cleared |
| A set, a dictionary | `hglrt::KeyedEvaluation` | The writes of each member or key |
| A struct, a tuple, a list, a nullable of one or of a collection | `hglrt::PartsEvaluation` | For each part with one endpoint or with keys, its writes, or that it was cleared. For a list that grows, its length too |
| A window | `hglrt::WindowArrival` | The last value that arrives |
| A `ref` result, of any type | `hglrt::ReferenceEvaluation` | The last designation, or that it was cleared |

A dictionary's entry that is a struct, a tuple, a list or a window is held by `KeyedEvaluation` with the same record of it.

## A list that grows

The record has three lengths and a record of each position written (`KeyedWrites` of such a list in `part_writes.h`).

- `began`, the length as the evaluation began, which a list with no value has too (TYPE-16h).
- `size`, the length so far. Each relative resize applies to it (TYPE-16e).
- `kept`, the least length so far. What the list held from there on was dropped, also where the length came back.

At the end hgraph is given `size` once, where it is not `began`. That holds of a list that began and ends with no value: later writes and a map over the list need the length, and no reader is woken. Then each position written is set once, and each position from `kept` on that was not given again is cleared. So `[10, 20]` extended and cut back is no write, cut and given 20 again is one update of position 1, and cut and regrown is one removal of it.

A position past the end is added by the write, not by naming the place: a write that fails leaves the length as it was (ERR-8). The record follows the positions written and not the length.

What holds a list that keeps positions is not invalidated whole when its last value goes, as that would take the length. `invalidate` of the list or of what holds it does take it (END-4).

## A window in a part

The record has the last value that arrives (TYPE-11), and whether the evaluation dropped what the window held: by a removal, a shrink, a clear or the removal of its entry. A dropped window that is filled again is cleared, with every exit to come, in the one mutation that gives it its arrival: hgraph takes one change of a window in a cycle. A value that leaves by age is hgraph's own change: a cancelled write neither makes nor hides it (END-9).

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
