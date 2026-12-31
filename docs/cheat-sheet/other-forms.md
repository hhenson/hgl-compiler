# Other forms

The [cheat sheet](../cheat-sheet.md) says what **not yet** and **In hgraph** mean.

| Write | Get | In hgraph | Rule |
| --- | --- | --- | --- |
| `mesh price(id: str) -> result<f64, error>`, `price{path: "b"}(id)` | Ask for a result by key in composition. Pass `price` to `map` or supply options in braces. The key may name its parts, `what: atomic<Contract> with key {type, .id}`. Without `type`, structs that share the parts share a result, so a candidate for one of them warns `mesh.key_struct` at the key. Bind services called by any implementation of a mesh the run asks. Execution is pending ([#3905][i3905]) | `mesh_` | [MESH-1][mesh], [MESH-8][mesh], [MESH-9][mesh], [GEN-40][gen] |
| `impl fn latest_of(id: str) -> result<f64, error>`, for `mesh latest_of<T>(id: str) -> result<T, error>` | An implementation of a mesh for one set of generic arguments. Each set that the program asks for needs exactly one, or the mesh's own body. A key that is the `atomic` of an abstract struct chooses by its struct, as a `dispatch` does. Execution is pending ([#3905][i3905]) | `mesh_` | [GEN-40][gen] |
| `native fn paced(price: f64) -> f64`, `native const fn age<T>(input: endpoint<T>) -> duration` | A node or a function in C++. An `endpoint<T>` borrows the input or `out` itself. Both borrows are forbidden in `start`, and an endpoint parameter cannot be marked `const` | a C++ node | [NATIVE-1][native], [TYPE-12][types], [TIME-5][time], [TIME-7][time], [TIME-9][time] |
| `native const fn trim(value: str) -> str` | [`hgl prepare`](../architecture/cli.md#preparing-providers) writes the module's header and creates its source once. It refuses to write inside `HGL_LIBRARY_CACHE` even before the directory exists and reports errors looking for old headers | a C++ function | [NATIVE-4][native], [NATIVE-7][native] |
| `native const fn spread<T, U, V>(bid: T, ask: U, last: V) -> i64 requires T == U && U == V`, `native const fn spread<A, B, C>(bid: A, ask: B, last: C) -> i64 requires C == B && B == A {}` | The part repeats the constraint. Generic positions match even when the names and the order of conjuncts and equality operands change. Omitting the constraint gives `native.signature` | checked only | [NATIVE-2][native], [GEN-3][gen], [GEN-8][gen] |
| `(fn() -> duration => age(price))()` | A hook lambda passes the endpoint to `age` even before the first price arrives. This example is checked only: a provider for the hgraph target cannot declare a native function that borrows an endpoint. The generic `age<T>` above is refused as generic. The same hook over `native const fn age(input: endpoint<f64>) -> duration` also checks only, since a provider's header has no C++ type for an endpoint parameter | a callback | [FN-14][fn], [TIME-9][time], [TIME-1][time] |
| `2 <=> 3` | `CmpResult.less`, `.equivalent`, `.greater` or `.unordered`; the operator is `compare_` | `cmp_`, `CmpResult` | [EXPR-11][expr], [OPS-3][ops] |
| `map(sub_, sizes, by)` | A symbol by its name: `add_`, `sub_`, `mul_`, `div_`, `floordiv_`, `mod_`, `neg_`, `eq_`, `ne_`, `lt_`, `le_`, `gt_`, `ge_`, `and_`, `or_`, `not_`, `getitem_`, `getattr_` | the same names | [EXPR-19][expr], [EXPR-20][expr] |
| `all_(true, 1 < 2)`, `any_(false, true)` | `&&` or <code>&#124;&#124;</code> of any number | `all_`, `any_` | [EXPR-20][expr] |
| `and_(market_open, venue_ready)`, `not_(market_open)` | Lifted Boolean calls on hgraph and `hgl-rust`; `or_` also lifts | `and_`, `not_` | [OPS-5][ops], [FN-6][fn] |
| `marks * {4,}`, `marks * {,}` | Your own `mul_` for a set and for a member: braces select the one for a set, as `mul_(marks, {4,})` does | none | [EXPR-9][expr], [EXPR-19][expr] |
| `point += ({x: 1.0})` | A keyed right operand takes its struct type from the operator candidate | none | [EXPR-10][expr], [EXPR-18][expr] |
| `const FEEDS: BufferPool = make_buffer_pool{buffer_size: 65_536}()` | A pool of memory for each run, which `bind link{pool: FEEDS} at "a"` gives a native adaptor and a hook reads, `FEEDS.used_bytes`; `inject buffer_pool` is the run's own | none | [TIME-13][time], [CAP-9][cap] |
| `null_sink(charge(x))` | Pass a result to a sink to keep the node. A bare `charge(x)` with no effect warns in a graph | none | [ERR-10][err], [FN-3][fn] |
| `@suppress_warning("name.hides_declaration")` | No such warning for this function | none | [ERR-10][err] |

[cap]: https://github.com/hhenson/hgl_core/blob/main/spec/capabilities.md
[err]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/errors-and-diagnostics.md
[expr]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/expressions-and-bindings.md
[fn]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/functions-and-phases.md
[gen]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/generics-and-operators.md
[mesh]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/meshes.md
[ops]: https://github.com/hhenson/hgl_core/blob/main/spec/scalar-operators.md
[time]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/temporal-model.md
[native]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/native-boundaries.md
[types]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/types-and-values.md
[i3905]: https://github.com/hhenson/hgl-compiler/issues/3905
