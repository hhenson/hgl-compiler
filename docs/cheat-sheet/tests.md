# Tests and source documentation

The [cheat sheet](../cheat-sheet.md) says what **not yet** and **In hgraph** mean.

## Tests

| Write | Get | Rule |
| --- | --- | --- |
| `module sheet.tests` | [This manifest](hgl.toml) includes `tests.hgl` through `source = ["."]`. Each `source` or `tests` entry must resolve to a directory within the manifest's tree, even through links. For one file, use `hgl check tests.hgl`. | LIB-6, LIB-12 |
| `use curves.points::{basis_points, flat, points_of}`, `assert points_of(flat()) == 300` | A module of the [library](curves/hgl.toml) `curves`, which the manifest names by its `path`. A library's modules begin with its name, and a project adds none to those of a library it uses. A file has a `use` only of [libraries its own manifest names](../architecture/cli.md#project-roots). `curves` brings the library [`units`](units/hgl.toml), and `flat` gives a type of it: that needs no entry, and a `use units.rate::{Rate}` here would be `import.undeclared_library`. A build fetches a missing `git` library at its locked commit unless `--offline` is given. [`hgl libraries`](../architecture/cli.md#listing-libraries) lists them | LIB-7, LIB-11, LIB-12, LIB-16 |
| `test whole { assert 7 // 2 == 3 }` | A test can check values and `eval` a graph. An `assert` outside a test's own statements, in a helper say, is `assert.position`. The [JSON report](../architecture/runner.md#case-results) identifies this case as `whole` in `sheet.tests`. | [TST-3][tst], [TST-15][tst] |
| `var lots: list<i64> = [1, 2]`<br>`lots[0] += 4`<br>`var total = 0`<br>`for size in lots { total += size }`<br>`order.size = 3`<br>`order.size += 1`<br>`bounds[1] = total` | `lots` is `[5, 2]` and `total` is `7`. Of `var order = Order(item: "tea", size: 1)` and `var bounds = (1, 2)`, `order.size` is then `4` and `bounds` is `(1, 7)`. A test takes `let`, `var`, assignments, `if`, `for`, `while` and `switch`, on hgraph and `hgl-rust` | [TST-3][tst], [EXPR-3][expr] |
| `impl const fn lot_size(item: str) -> i64 => 10`, `assert filled(3) == 30` inside one test | The omitted `size: i64 = lot_size("tea")` takes the test's candidate, 10. That is today's behaviour: the language gives the default its value without the test's candidate, 100, and so 300 ([#5706][i5706]). The constant `TEA_LOT` keeps 100 | [TST-1][tst], [TST-26][tst], [UNIT-8][unit] |
| `impl const fn graded<const mode: i64 = 3>(item: i64) -> i64 => mode`, and `impl const fn graded{mode: i64 = 4}(item: str) -> i64 => mode` inside one test | `impl.option_kind`: an option is one kind in all candidates that a test sees. Without its `expect-error`, this rejects every command that checks the program, plain `hgl build` and `hgl run` among them, though neither runs the test | [GEN-6][gen], [TST-24][tst] |
| `const fn costed() -> i64 => 1`, `assert costed() == 1` inside `test imported_helper` | The helper reports `name.duplicate` if any part of the module imports `costed` or uses it as an import alias. The declaration alone is reported, not its uses. | [UNIT-12][unit], [TST-2][tst], [ERR-9][err] |
| `assert tick_label(100) == "regular"`, `assert eval tick_label([100, 102]) == ["regular", "high"]` | On hgraph and hgl-rust, check a value function directly or over a trace | [FN-6][fn], [TST-4][tst] |
| `assert eval doubled(value: [7, _, 9]) == [14, _, 18]` | One cell per microsecond. `_` is no tick | [TST-6][tst] |
| `let lots = 7`<br>`assert eval doubled(value: [lots, _, lots + 2]) == [14, _, 18]` | A cell can be any ordinary value, on both targets. Each is worked out once, in the order written | [TST-5][tst], [EXPR-2][expr] |
| `let kept = eval doubled(value: [lots])`<br>`assert eval doubled(value: kept) == [28]` | On both targets, a kept run is an input of another at its recorded instants | [TST-16][tst], [CEVAL-2][ceval] |
| `assert eval price([null, _, 7]) == [null, _, 7]` | On both targets, a nullable scalar publishes null, skips a tick, then publishes 7 | [TST-5][tst], [TYPE-14][types] |
| `assert eval pair([1, _], [2, 3]) == [(1, 2), delta<tuple<i64, i64>>(updated: (null, 3))]` | On both targets, a whole tuple, fixed list or struct checks the held value. A delta checks the exact change, here only the second position | [TST-5][tst], [TYPE-16][types] |
| `assert eval fee() == [7]` | On hgraph, evaluate the feed directly against the adaptor bound at the default path | [TST-5][tst], [SVC-3][svc] |
| `assert eval{start: @2300-01-01T00:00Z} doubled(value: [7]) == []` | With no end given, a start at or after `latest_end` gives an empty trace | [RUN-5][run], [CRUN-3][crun] |
| `eval doubled([keep(1us): 7, 1us: 9])` | The generic function `keep(1us)` returns `1us`, so the second key gives `trace.key_order`. Constant keys must increase in both inputs and expectations | [TST-7][tst] |
| `assert eval doubled([7]) == eval doubled([0s: 7])` | On both targets both runs publish 14 at the first tick. Runs compare exact deltas by default, even when one returns the delta itself. A written expectation shares its run's notation | [TST-4][tst], [TST-7][tst], [TST-16][tst] |
| `eval{length: delay_start(t), start: t} doubled([0s: 7])` | The timed input at `0s` gives 14 one second after the original `t`. The length call updates `t` before the start is read. Both fields are explicit | [EXPR-13][expr], [RUN-6][run], [FN-15][fn], [TST-7][tst] |
| `assert eval{length: 2s} doubled(value: [0s: 7, 3s: 9]) == [0s: 14]` | Times count from the start. The end is exclusive | [TST-7][tst], [TST-8][tst] |
| `eval doubled(value: [@1970-01-01T00:00Z: 7])` | An input before the default start, one microsecond after the epoch, raises `trace.before_start` during construction | [TST-7][tst] |
| `assert eval doubled(value: [0us: 7]) != [@1970-01-01T00:00Z: 14]` | A timed expectation can name an absolute time before the run starts. This assertion passes because the timestamps differ | [TST-4][tst], [TST-7][tst] |
| `let seen = eval doubled(value: [7, _, 9])` | Compare the trace or pass it to a `const fn`, including a selected operator candidate such as `ticks(seen)`. Storing it in a collection reports `trace.escape`. Binding it with `var` reports `trace.variable` | [TST-3][tst] |
| `assert morning != tomorrow` | On both targets, identical values at different recorded instants differ. Comparison is exact by default. | [TST-4][tst], [TST-16][tst] |
| `assert (if first { seen } else { other }) == [14, _]` | On hgraph, compare the selected recording. The comparison is exact by default | [TST-4][tst], [CTRL-10][ctrl] |
| `let picked = if first { seen } else { other }`<br>`assert eval doubled(value: picked) == [28, _]` | On hgraph, replay the selected recording through `doubled`. With `first` true, the recorded 14 produces 28 | [TST-5][tst], [CTRL-10][ctrl], [CEVAL-2][ceval] |
| `let counted = eval level_count(levels: quotes)` | `type.mismatch` where `quotes` is a trace of `atomic<list<i64>>` and `levels` a `list<i64>?` | [TYPE-9][types], [TYPE-14][types] |
| `assert raises("numeric.division_by_zero") { eval divides([1, 0]) }` | The run fails with this code and cleanup succeeds on both targets | [TST-10][tst] |
| `assert raises({ "value.missing_key" }) { assert true }` | The code must be a string literal. A block gives `test.raises_code` | [TST-10][tst] |
| `assert eval item_seen([stock]) == { [stock] }` | A concrete input can supply an abstract parameter. Expecting its whole value gives `type.mismatch` even in a block. Use a delta or a placeholder | [TST-5][tst] |
| `run{length: 500ms} prices()` | Real time, in an `integration_test` only | [TST-17][tst] |
| `eval beats()` | An application's run, simulated; `run` is in real time | [RUN-3][run] |
| `eval paced(square, 3)` | An entry may take a function, named or written there. `--arg` replaces its other arguments only | [RUN-1][run], [FN-1][fn] |
| `eval second<i64>(1, 2.5, N: 4)` | The default value is `2.5`. With `--arg value=3` the tick is `3.0`. The inferred second type stays `f64` and the named `N` stays 4 | [RUN-2][run], [GEN-8][gen], [GEN-8c][gen] |
| `eval replay{lot_size: 10}(market::Side.buy)` | `--arg value=.sell` uses the enum inferred by the entry, even when the application names it only through the module alias `market`. | [RUN-2][run], [TYPE-7][types] |
| `assert eval third(value: [1.0]) =={abs: 0.01} [0.33]`<br>`assert eval third(value: [1.0]) !={rel: 0.001} [0.33]` | Each number of the data is compared within the tolerance, `abs`, `rel` or both. Times, gaps, keys and sizes are exact. Each option is `0.0` where it is left out, and a negative or nonfinite one raises `numeric.invalid_tolerance` | [TST-4][tst], [NUM-4][num] |
| `let close = seen =={abs: 0.01} [0.33]`<br>`assert close && seen != [0.33]` | On both targets, a comparison of traces is a `bool`. Here `seen` is the recording that `let seen = eval third(value: [1.0])` binds. Comparison is exact where no tolerance is given | [TST-3][tst], [TST-4][tst] |
| `eval pulse(beat: [true, _, true])` | A `signal`: `true` is a tick, and nothing else but `_` is a cell | [TST-5][tst] |
| `eval present_at_start<signal>(null)` | The optional signal is omitted, just as when left out. No input is connected, so nothing wakes the handler and the trace is `[_]` | [TST-5][tst], [UNIT-8][unit], [TIME-3][time] |
| `eval present_with_price<signal>(price: [_, 1], beat: null)` | The tick of `price` wakes the handler, which sees no `beat`: `[_, false]` | [TST-5][tst], [TIME-3][time] |
| `eval relay_ticks(pulse, [true, _, true])` | The pack takes the signal trace of `pulse`. It publishes `[1, _, 1]`, with no tick in the middle. | [FN-8][fn], [TST-5][tst] |
| `eval basket_seen(basket: [Basket(legs: {"x": Share(id: "A")})])` | A trace cell takes ordinary values even with explicit type arguments, as in `Crate<atomic<Share>>(legs: {"x": Share(id: "A")})`. A field of type `dict<str, atomic<Share>>` takes a dictionary of `Share` values | [TYPE-9][types], [TST-5][tst] |

| Write | Get | In hgraph | Rule |
| --- | --- | --- | --- |
| `# expect-error(type, "for.sequence")` | The next line must be refused with this code, and the module still tests | none | [TST-12][tst] |
| `# expect-error(constraint, "lots.negative")` | The same with the code of an `expect` line, which your `errors` block may declare | none | [TST-12][tst], [FN-20][fn] |
| `test {` | With no name: functions, types and tests that no program has | none | [TST-2][tst] |
| `integration_test live {`, `@timeout(5s)` | A real-time test run on request, with a five-second limit. An interrupt of `hgl test --target hgraph` while test executables run stops them all and exits 130 | none | [TST-17][tst] |

## Source documentation

| Write | Get | Rule |
| --- | --- | --- |
| `/** Evaluates an entry that takes a function. */` before `application sheet.chosen` | Documents the application file. | [SDOC-1][sdoc] |
| `Requires:` with `T == i64:`, `Properties:` with `associative:` | Use the requirement as written and a declared operator property name. Descriptions are optional. Give a field its own comment, such as `/** Best bid. */`, outside the struct’s `Args:` | [SDOC-3][sdoc] |
| `Notes for display:` followed by an indented body | A standalone paragraph can introduce an authored heading. A continuation such as `follows:`, a list item such as `- modes:`, and a quote such as `> quote:` keep their Markdown structure. | [SDOC-3][sdoc], [SDOC-7][sdoc] |
| `Examples:`, `~~~hgl` | Indent the whole fence four spaces under `Examples:` to make it a test. An outdented fence ends the section: it and the `hgl` fences after it are display-only, and each `hgl` opener warns. Start a prose paragraph at the margin first to show a fence without a warning. | [SDOC-3][sdoc], [SDOC-9][sdoc] |
| `assert matched(1, "tea") == "first"` in an example, beside a rejected `impl const fn matched<T>(a: T, b: i64) -> str => 2` | The rejected candidate is checked beside the example, and does not fit this call. It would make `matched(1, 1)` there `operator.ambiguous`, which fails its case for `hgl check`, `hgl test` and `hgl doc`. `hgl emit`, `hgl build` and `hgl run` report no error of an example | [TST-24][tst], [SDOC-6][sdoc] |
| `` /** Checks `whole_lots`. */ `` before `test documented_lots {` | In private HTML documentation, the code span links to `whole_lots` in that named test. | [SDOC-8][sdoc], [SDOC-10][sdoc] |
| `` /** Uses `double_lots`. */ `` | In HTML documentation, the code span links to both the value and temporal functions named `double_lots`. | [SDOC-8][sdoc], [FN-4][fn] |

| Write | Get | Default | Rule |
| --- | --- | --- | --- |
| `hgl check --deny missing-docs`, with `/** The lots of one block trade. */` before `export const BLOCK_LOTS: i64 = 100` | Accepted. An export without a comment is [`denied.missing_docs`](../architecture/cli.md#checks-a-project-can-switch-on), and so is its field, enum member or native property without one | off: no comment is needed | [SDOC-1][sdoc], [SDOC-10][sdoc] |

[ctrl]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/control-flow-and-sources.md
[err]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/errors-and-diagnostics.md
[expr]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/expressions-and-bindings.md
[fn]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/functions-and-phases.md
[run]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/program-execution.md
[svc]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/services-and-adaptors.md
[time]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/temporal-model.md
[num]: https://github.com/hhenson/hgl_core/blob/main/spec/numeric-operators.md
[tst]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/tests-and-eval.md
[sdoc]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/source-documentation.md
[unit]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/units-and-names.md
[types]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/types-and-values.md
[i5706]: https://github.com/hhenson/hgl-compiler/issues/5706
[ceval]: https://github.com/hhenson/hgl_core/blob/main/spec/testing-and-eval.md
[crun]: https://github.com/hhenson/hgl_core/blob/main/spec/execution.md
[gen]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/generics-and-operators.md
