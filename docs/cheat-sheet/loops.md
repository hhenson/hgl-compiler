# Loops

The [cheat sheet](../cheat-sheet.md) says what **not yet** and **In hgraph** mean.

| Write | Get | Rule |
| --- | --- | --- |
| `for size in sizes { total += size }` | In value code, each member of a list or a set | [CTRL-12][ctrl] |
| `for name, size in book { total += size }` | Of a dictionary, its key and value | [CTRL-12][ctrl] |
| `for name, value in row { total += value }` | In value code, one pass for each field of a struct, inherited fields first, with its name and its value. A bid of 1 and an ask of 2 give 3 | [CTRL-12][ctrl], [CTRL-15][ctrl], [CTRL-16][ctrl] |
| `for name in row { if T is i64 && name == "bid" { return row.bid } }` | The field name is constant in each pass. The instance checks only the branch selected for that field. | [CTRL-15][ctrl], [CTRL-16][ctrl], [GEN-7j][gen] |
| `for i in 0..<1`<br>`[for name in row: if i == 0 && name == "bid" { x } else { x + 1 }]` | A constant range index and a field name select one arm together. An ordinary list element leaves both arms to check. | [CTRL-16][ctrl], [EXPR-17][expr] |
| `for name, value in held { total = total + value }` | In a graph, visit inherited fields first, then declared fields. Each value comes from the original struct or atomic struct connection even if the body rebinds `held`. For `held: atomic<Prices>?`, the input may be omitted. Its fields keep their published types. | [CTRL-15][ctrl], [CTRL-17][ctrl], [TYPE-14][types] |
| `[for name in row: name]`, `[for name, value in row: value]` | A list in field order. Every pass must give the same entry type. An empty struct needs a list context. A struct connection gives a fixed-size list. | [EXPR-17][expr], [EXPR-9][expr], [TYPE-10][types] |
| `each T in field_types(S) { compare_(T, T) -> CmpResult }` | The list held by an `atomic<list<i64>>` field compares `[10, 20]` as `.less` than `[10, 25]`. | [GEN-10][gen], [GEN-16][gen], [TYPE-12][types] |
| `each T in field_types(S) { each F in field_types(T) { F != bytes } }` | A helper called on each field can rely on its own fields excluding `bytes`. | [GEN-10][gen], [GEN-7][gen] |
| `for name in row { if name == Key { return row.bid } }` | Where `Key` is a generic value parameter of type `str`, the instance compares it with each field name and checks the selected branch. | [CTRL-16][ctrl], [GEN-7j][gen] |
| `key_count(1.5)`, `key_count("x", true)` | An empty pack gives zero passes, so the loop never checks `set<f64>`. One entry gives one pass with `set<str>`. | [CTRL-16][ctrl], [GEN-7j][gen] |
| `for name in row { if name == Keys[0] { return row.bid } }` | A constant index into a generic list can choose the field in each instance | [CTRL-16][ctrl], [GEN-7j][gen] |
| `if SECOND in arg_keys(Ps)`<br>`let pending: Duo<...Ps>? = null` | With one argument the arm is skipped. With two, `Duo<i64, str>?` can hold null and its `pair` field has type `Pair<i64, str>`. No default argument is supplied. | [CTRL-16][ctrl], [GEN-10c][gen] |
| `for k in arg_keys(Ps) { total += position<k>() }` | Each positional key is a constant `i64` you can pass as a generic argument. A later `let arg_keys = total` leaves the loop unchanged. | [CTRL-16][ctrl], [GEN-8][gen], [GEN-17b][gen], [UNIT-10][unit] |
| `for price in pair { total = total + price }`, `[for price in pair: twice(price)]` | In a graph, over a connection of a `list<T, N>`: the body `N` times, as the graph is built. hgl-rust refuses the comprehension | [CTRL-7][ctrl], [CTRL-15][ctrl], [EXPR-17][expr] |
| `for size in sizes { total = total + size }`<br>`for name, size in book { total = total + size }`<br>`while left > 0 {` | In a graph, over a `const sizes: list<i64>`, a `const book: dict<str, i64>` and an ordinary condition: each pass is wired as the graph is built, on hgraph and hgl-rust. With a base of 10, sizes of 1 and 2 give 13 | [CTRL-15][ctrl], [CTRL-17][ctrl] |
| `flag: bool, const route: i64`<br>`switch route { default: let saved = item + 1 }`<br>`if flag { saved } else { item }` | The case of the ordinary switch binds `saved` for the comprehension entry tail | [EXPR-17][expr], [UNIT-12][unit], [CTRL-15][ctrl] |
| `flag: bool, route: i64`<br>`switch route { default: let saved = item + 1 }`<br>`if flag { saved } else { item }` | Reading a temporal switch's case binding in the entry tail is **not yet** supported ([#1042][i1042]). The target reports `build/target.unsupported` at the switch | [EXPR-17][expr], [UNIT-12][unit], [CTRL-15][ctrl] |
| `const fn sizes{n: i64 = 1}() -> list<i64> => [n, 2]`<br>`[for size in sizes{n: 3}(): size + offset]` | With a connected offset, the configured call gives a fixed `list<i64, 2>`. Omitting the braces defaults `n` to 1. | [GEN-8c][gen], [EXPR-17][expr] |
| `[for size in sizes: size + offset]` | In a graph, over a `const sizes: list<T>`: an entry for each, as the graph is built | [EXPR-17][expr] |
| `width([for i in 0..<3: i])` | For a parameter `list<i64, N>`, the three passes give `N` its value. A runtime bound cannot supply `N` | [EXPR-17][expr], [GEN-5d][gen] |
| `const LOTS: dict<str, i64> = {"a": 1, "b": 2}`<br>`[for name, size in LOTS: size]` | In value code, the two entries of the constant make a `list<i64, 2>` where one is expected. On hgraph and hgl-rust | [EXPR-17][expr], [UNIT-13][unit] |
| `[for i in 0..<n: offset + i]` | In a graph, `n` a `const` parameter or a local: a `list<T>` with no size.<br>With a compile-time constant for `n`, a `list<T, N>`. So has `0..<(EAST + WEST)` with an `add_` of the program's own on two constants | [EXPR-16][expr], [EXPR-17][expr] |
| `const fn leg_count() -> i64 => 2`<br>`[for i in 0..<leg_count(): legs[i]]` gives `list<i64, 2>`<br>`for i in 0..<2 { if i == 0 { total = total + legs[i] } }`<br>`for i in 0..<5000 { if i < 2 { subtotal = subtotal + xs[i] } }` | In a graph, over a range of constant bounds, `i` is a constant in each unrolled pass. It indexes a tuple, and an `if` on it checks only the selected branch.<br>When a `for` statement needs more than 4096 passes, the compiler reads `i` as an ordinary `i64`. Here the runtime guard keeps the index within `xs: list<f64, 2>`. | [CTRL-16][ctrl], [EXPR-16][expr], [EXPR-7][expr] |
| `for i in 1..<3 {`<br>`let row: list<f64, i> = [for j in 0..<i: weighted<i>(price)]` | In a graph, over a range of constant bounds, `i` is the size of a written list and a generic argument, of an operator too. The passes have `list<f64, 1>` and `list<f64, 2>` | [CTRL-16][ctrl], [TYPE-10][types], [GEN-8][gen] |
| `for i in 1..<3 {`<br>`let recent: rolling_window<i64, i> = recent_of<i>(price)` | In a graph, over a range of constant bounds, `i` is the size of a written window. The passes have windows of one and two prices. The minimum defaults to the size, so the second is valid from its second price | [CTRL-16][ctrl], [TYPE-11][types] |
| `for name, price in prices { debug_print("{}: {}", name, price) }`, `[for price in prices: twice(price)]` | In a graph, over a connection of a `list<T>`, `set<T>`, `dict<K, V>` or tuple: refused, `for.sequence`.<br>Use `map`, for a list, a set or a dictionary | [CTRL-7][ctrl], [CTRL-15][ctrl] |
| `map(twice, prices)` | A child starts when a dictionary key or growing list position enters and stops when it leaves, even if vacant. Fixed positions share equal calls in the enclosing graph | [MAP-1][map], [MAP-7][map], [FN-3][fn] |
| `map(fn(price) => price + 1, prices)` | `price` has the type of an entry of `prices`, here `i64`: `[1, 2]` gives `[2, 3]`. An argument that is not split gives its whole type. A parameter for the key or position needs its type written, as does one over the members of a set | Proposed [GEN-34][gen], [FN-17][fn], [MAP-2][map] |
| `fn add_fee(price: i64, const fee: i64) -> i64`<br>`map(add_fee, prices, fee: 3)` | For `prices: list<i64, 2>`, each call adds the same fee. `[1, 2]` gives `[4, 5]`. The fee is required here. Over a dictionary, a set or a growing list, a `fee` that is a connection is refused, `connection.as_constant`. So is one to split, such as `fee: {"a": 3}`, even where it is fixed | [MAP-2][map], [MAP-7][map], [FN-1][fn] |
| `map(add_oldest, lots, recent_price(price))` | Each child gets one lot and the same rolling window. With lots of 1 and 2 and an oldest price of 5, the results are 6 and 7 | [MAP-2][map], [TYPE-11][types] |
| `map(letters, names)` | Of a `set<str>`, where `letters` takes a `str`: a child for each member, and a dictionary by member. A dictionary or `keys` may stand beside the set | [MAP-2][map], [MAP-5][map] |
| `quote: atomic<Quote>?`, `map(bid_spread, quotes, reference: reference)` | Each child gets one quote and the whole reference connection. The atomic input's `?` allows omission. An ordinary `i64?` can publish `null` | [MAP-2][map], [TYPE-14][types], [UNIT-8][unit] |
| `quote: atomic<Quote>? = Quote(bid: 5)` | Left out, the input is a constant of its default, valid from the start | [UNIT-8][unit], [FN-3][fn] |
| `pair: tuple<i64, i64>?`, `map(plus_pair, lots, pair)` | In a graph, each child gets the whole pair: lots `[10, 20]` with the pair `(1, 2)` give `[13, 23]` | [MAP-2][map], [TYPE-14][types] |
| `map(charged, prices, fn(price) => price + fee)` | Each child gets one price and the whole function | [MAP-2][map], [FN-17][fn] |
| `map(note, prices)` | Of a function that gives no result, over a list or a dictionary: a statement, with a child for each member too | [MAP-10][map] |

| Write | Get | In hgraph | Rule |
| --- | --- | --- | --- |
| `while left > 1 {` | In value code, a loop | `while` | [CTRL-12][ctrl] |
| `while v == null { return "absent" }` | After the loop, an immutable `v: i64?` is refined to `i64` | `while` | [ERR-12][err] |
| `map(mul_, sizes, 2)`, `reduce(add_, sizes, 0)` | In value code, the list or the value itself | none | [MAP-11][map], [RED-8][map] |
| `reduce{associative: true}(nullable_sum, sizes, 10)` | In value code, `nullable_sum` combines a growing `list<i64>` with `(i64?, i64?) -> i64?`. An empty list returns the seed `10` | none | [RED-8][map] |

## Also not yet

| Write | What is missing | Rule |
| --- | --- | --- |
| `reduce{associative: true, commutative: true}(plus, book)` | Running this dictionary reduction on hgraph is **not yet** supported ([370][i370]). `hgl-rust` runs it over scalars | [RED-4][map] |

[ctrl]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/control-flow-and-sources.md
[err]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/errors-and-diagnostics.md
[expr]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/expressions-and-bindings.md
[gen]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/generics-and-operators.md
[map]: https://github.com/hhenson/hgl_core/blob/main/spec/mapping.md
[unit]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/units-and-names.md
[types]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/types-and-values.md
[i370]: https://github.com/hhenson/hgl-compiler/issues/370
[i1042]: https://github.com/hhenson/hgl-compiler/issues/1042
[fn]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/functions-and-phases.md
