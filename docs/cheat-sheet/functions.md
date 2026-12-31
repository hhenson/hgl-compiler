# Functions and modules

The [cheat sheet](../cheat-sheet.md) says what **not yet** and **In hgraph** mean.

| Write | Get | In hgraph | Rule |
| --- | --- | --- | --- |
| `module sheet.nodes part capabilities` | A second file of one module | none | [UNIT-1][unit] |
| `module sheet.nodes.test`, `application sheet.backtest.test`, `module sheet..nodes` | A reserved word or an empty segment gives a syntax error. The file joins no module and claims no application path | none | [UNIT-1][unit], [UNIT-14][unit] |
| `use sheet.tests::{beats}`, `use sheet.nodes as nodes` | Names marked `export` in another module: by themselves, or as `nodes::costed` | `import` | [UNIT-2][unit], [UNIT-3][unit] |
| `use sheet.nodes as scheduled` | The alias reports `name.duplicate`. | none | [UNIT-15][unit] |
| `application sheet.backtest` | Before the final run, use `bind`, `inject run_config`, `inject global_state` and `put` on the store. A `let`, an assignment or a call such as `bind<i64>{limit: 2}(1)` reports `application.statement`. | `evaluate_graph` | [UNIT-14][unit] |
| `dispatch label(what: atomic<Instrument>) -> str`, `impl fn label(what: atomic<Share>) -> str`, `depth(not_null(what.on)) + 1` | Each called dispatch needs one best candidate per concrete descendant. A default body covers gaps. On HGraph a concrete argument calls its implementation directly. An abstract argument keeps state until the implementation changes or the value is lost. An implementation may call its own dispatch on a part of its value. A window in the result of such a call is pending ([#4586][i4586]) | `dispatch_` | [GEN-39][gen] |
| `operator combined<T>(a: T, b: T) -> T`, `impl const fn combined(a: str, b: str) -> str` | An operator of your own, and a candidate for a type | `@operator`, `overloads=` | [GEN-4][gen], [GEN-5][gen] |
| `range_kind(Bounds(low: 1, high: 2))` or `range_kind(make_bounds(1, 2))` | Selects `Bounds<f64, f64>` by widening the high field or the corresponding argument | The selected candidate | [GEN-5h][gen] |
| `batch_precision([1, 2, 3])` | Selects `list<f64>` because the integer candidate requires a list of size 2 | The selected candidate | [GEN-5j][gen] |
| `kind(Square(name: "b", sides: 4))`, with candidates for `Flat` and `Shape` | When `Square` inherits from `Flat` and `Flat` inherits from `Shape`, the call takes the `Flat` candidate | The selected candidate | [GEN-41][gen] |
| `extent([1, 2])`, with candidates for `list<i64, 2>` and `list<i64, n>` | The call takes the candidate that writes the size. `n` takes a list of any other size. A struct’s written argument, `Sc<1>` beside `Sc<k>`, ranks so too | The selected candidate | [GEN-5][gen], [GEN-12][gen] |
| `fn measured(reading: f64) -> f64 => calibrated(reading)` | The lifted candidate takes the operator’s default `[1]` as a `list<f64>` for its omitted `factors: list<U>` | none | [GEN-6g][gen], [UNIT-8][unit], [EXPR-5][expr], [FN-6][fn] |
| `const offset: tuple<...Ts> = (0, 0)`, `origin(point)` | When `point` binds `Ts` to two `f64` types, the lifted call takes `(0.0, 0.0)` for `offset` | none | [GEN-10d][gen], [UNIT-8][unit], [EXPR-5][expr], [FN-6][fn] |
| `fixed_origin<Saved>((1, "east"))` | The point gives the receiving slot type `tuple<i64, str>`, which admits `Saved` declared with that type | none | [GEN-10][gen], [GEN-13a][gen], [EXPR-5][expr] |
| `properties<i64> { associative, commutative, identity = 0 }` | What `reduce` may rely on, for these types | `is_associative=` of a `reduce` | [GEN-9][gen] |
| `requires associative(f) && T in {i64, f64}`, `requires T in {strip_null(U), str}` | Conditions on a generic can also use `==`, `is`, `!` and <code>&#124;&#124;</code>. The second accepts `str` or any type the caller supplies for `U` without its outer `?` | `requires=` | [GEN-3][gen], [GEN-7][gen], [GEN-18][gen] |
| `requires T in {i64, Share} && T != Share => a < b`, `requires type(N) in {i64, f64} => N < 0` | The first comparison needs only the remaining type, `i64`. The second must work for both possible types of `N` when the function is declared | `requires=` | [GEN-3b][gen], [GEN-7b][gen], [GEN-13b][gen] |
| `requires T == delta<strip_null(bool?)>` | A candidate with this requirement accepts `bool` because stripping the outer `?` gives `bool`, whose delta is itself | none | [GEN-3d][gen], [TYPE-16a][types] |
| `requires N in {-1, -2}`, `from_end<-1>([3.0, 5.0])` | The negative numbers make `N` a value parameter. Here `-1` selects the last reading | none | [GEN-13a][gen], [EXPR-7][expr] |
| `type(U) == any`, `x: any = U`, `held<type(1)>()` | The query requires `U` itself to have type `any`, which conflicts with `U in {i64, f64}`. The default can box a descriptor while `U` still has type `Type` | none | [GEN-13b][gen], [GEN-5d][gen], [TYPE-8][types], [TYPE-18][types] |
| `const fn none<P>() -> P requires P == i64? => null` | `none()` returns a null `i64?`. A result bound by `P == T?` can also give `null` with T still open. For a membership, every remaining type must admit `null` and at least one must remain | none | [GEN-3b][gen], [GEN-7d][gen], [TYPE-14][types] |
| `const fn as_number<T>(x: T) -> i64 requires T is i64 => x`, `applied(s, stamp_of)`, `const fn present<P, T>(x: T) -> P requires P == T? => x`, `const fn singleton<P, T>(x: T) -> P requires P == list<T> => [x]` | A generic body gives a value or named function where every remaining type fits. An equality with another parameter can widen a result to `T?` or supply the element type of a list result | none | [GEN-3b][gen], [GEN-3e][gen], [GEN-7d][gen], [FN-17][fn] |
| `follows{k: true}(f, a, b, c)` | With `requires law == k`, giving `k` binds `law` before defaults. The default for `k` cannot supply an unstated law because both defaults are taken together | none | [GEN-2d][gen], [GEN-18b][gen] |
| `const k: bool = if m { true } else { false }`, `requires j == k` | The call can infer omitted `j` from `k` after taking the default, even when `m` is a generic Boolean of the caller | none | [GEN-2d][gen], [GEN-3c][gen], [GEN-7c][gen] |
| `requires posts == gaps + 1`, `list<i64, gaps + 1>`, `posts_for(widths)` | One size computed from another. In the body a `list<i64, posts>` is a `list<i64, gaps + 1>`. A call that gives only `gaps` binds `posts`; it does not work `gaps` out from `posts` | none | [GEN-3c][gen], [GEN-7][gen] |
| `const SLOTS: i64 = twice(2)`, `list<i64, SLOTS>`, `rolling_window<i64, SLOTS>` | A size names a constant that a call gives. The call written in the size itself is refused: `list<i64, twice(2)>` with `list.size`, and `rolling_window<i64, twice(2)>` with `rolling_window.size_kind`. So is an `if` | none | [UNIT-13][unit], [TYPE-10][types], [TYPE-11][types] |
| `list<i64, PACK_WIDTHS[FIRST_SLOT in arg_keys(Ps)]>` | A pack-key test can select a constant size | none | [GEN-17][gen], [UNIT-13][unit], [TYPE-10][types], [TYPE-11][types] |
| `instantiate same<i64>`, `instantiate same<_>` | The concrete instance is made without a call. `_` keeps its slot open. A fully specified request rejects with `requires.unmet` if the callable’s condition fails, or `operator.no_candidate` if no operator candidate admits it | none | [GEN-8][gen] |
| `values: ...i64`, `values[-1]`, `<...As{1:*}>(values: ...As)` | A pack: any number of arguments; here at least one, each of its own type. In a positional pack, below zero counts from the end | `*args` | [FN-8][fn], [FN-19][fn] |
| `requires each arg in arg_keys(As) { As[arg] in {i64, str} }`, `requires any p in arg_keys(Ts) { n == p }` | `each` checks every entry. A positive `any` can bind a value parameter by equality. `first_key(7)` gives 0. The first matching key also gives `defaulted_key(7, 8)` the value 0 even though its default 1 also matches | `requires=` | [GEN-2d][gen], [GEN-10][gen], [GEN-10b][gen], [GEN-17b][gen] |
| `tuple_keys((10,), 20)` | The tuple supplies the type. The operator candidate sees the unnamed entry `20` under key `0` | `*args` | [GEN-17a][gen], [GEN-32][gen] |
| `forward_named<...Us{1}>`, `requires "a" in arg_keys(Us)`, `read_named_pack(rest, ...named)` | The only key is `a`, so forwarding cannot supply `rest` twice | `requires=` | [GEN-17a][gen], [GEN-17c][gen] |
| `forward_to_operator((10,), a: 20)`, `has_a(rest, ...named)` | Forward the single named entry to an operator whose candidate requires key `a` | `**kwargs` | [FN-19][fn], [GEN-32][gen] |
| `requires A == list<P, 2>`, `requires tuple<...Ts> == tuple<i64, str>` | An equality supplies what the call leaves out, also when only the operator states it. Given a pair of integers, `empty_like(pair)` infers `P` as `i64`. `no_rows()` infers the pack `Ts` as `i64, str` | `requires=` | [GEN-3c][gen], [GEN-31][gen] |
| `requires associative(f) => folded(f, ...args)` | A function that gives its pack on states what the function it calls requires. Without the law, the call to `folded` rejects where it is written | `requires=` | [GEN-7c][gen], [GEN-18b][gen], [FN-19][fn] |
| `increment_entry` with two `each` alternatives | A generic body can pass a reflected member to an integer-only function when both alternatives restrict every member to `i64` | none | [GEN-7c][gen], [GEN-10][gen], [GEN-17][gen] |
| `requires any p in arg_keys(Ts) { n == p } && n != 0` | The first key must also pass the sibling test. `first_data_key("header", 7, 8)` skips 0 and returns 1 | `requires=` | [GEN-3c][gen], [GEN-10b][gen] |
| `apply_packed(regrouped<T>, combined, a, b)` under `requires T == i64` | The pack gives `combined` to `regrouped`, whose required law is checked at `i64` | none | [GEN-7][gen], [GEN-18][gen], [FN-17][fn] |
| `args: ...{As for f without skip}` | The positional and named arguments that `f` takes, less the one named. This pack occupies both slots | none | [FN-8][fn] |
| `values[1:]`, `counted(...values[1:])` | The pack of the entries taken, with constant ends: spread, index or loop over it, or `let` names it. Of a pack declared by position | none | [FN-19][fn] |
| `const fn type(x: i64) -> i64 => x`, `operator type(x: i64) -> i64` | A function or operator named `type` reports `name.reserved`. A callback parameter named `type` reports `name.duplicate`. An ordinary parameter such as `type: i64` is allowed. | none | [UNIT-10][unit], [UNIT-12][unit], [TYPE-18][types] |

[expr]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/expressions-and-bindings.md
[fn]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/functions-and-phases.md
[gen]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/generics-and-operators.md
[unit]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/units-and-names.md
[types]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/types-and-values.md
[i4586]: https://github.com/hhenson/hgl-compiler/issues/4586
