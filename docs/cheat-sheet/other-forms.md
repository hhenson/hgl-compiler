# Other forms

The [cheat sheet](../cheat-sheet.md) says what **not yet** and **In hgraph** mean.

| Write | Get | In hgraph | Rule |
| --- | --- | --- | --- |
| `mesh`<br>`price(id: str) -> result<f64, error>`, `price{path: "b"}(id)` | Ask for a result by key in composition. Pass `price` to `map` or supply options in braces. The key may name its parts, `what: atomic<Contract> with key {type, .id}`. Without `type`, structs that share the parts share a result, so a candidate for one of them warns `mesh.key_struct` at the key. Bind services called by any implementation of a mesh the run asks. Execution is pending ([#3905][i3905]) | `mesh_` | [LEX-5][lex], [MESH-1][mesh], [MESH-8][mesh], [MESH-9][mesh], [GEN-40][gen] |
| `impl fn latest_of(id: str) -> result<f64, error>`, for `mesh latest_of<T>(id: str) -> result<T, error>` | An implementation of a mesh for one set of generic arguments. A size inferred from the key can change names from `list<i64, N>` to `list<i64, M>` in the implementation. Each set that the program asks for needs exactly one, or the mesh's own body. A key that is the `atomic` of an abstract struct chooses by its struct, as a `dispatch` does. Execution is pending ([#3905][i3905]) | `mesh_` | [GEN-40][gen] |
| `2 <=> 3` | `CmpResult.less`, `.equivalent`, `.greater` or `.unordered`; the operator is `compare_` | `cmp_`, `CmpResult` | [EXPR-11][expr], [OPS-3][ops] |
| `impl const fn compare_(lhs: Ranked, rhs: Ranked) -> CmpResult => lhs.score <=> rhs.score` | Core derives `==`, `!=`, `<`, `<=`, `>` and `>=` from the score comparison | `cmp_` | [OPS-12][ops] |
| `[9] <=> [1, 2]` | `CmpResult.less` because lists compare by length first, then by position | `cmp_` | [OPS-14][ops] |
| `{1, 2} <=> {1, 3}` | `CmpResult.unordered` because the sets have equal sizes and different members | `cmp_` | [OPS-14][ops] |
| `map(sub_, sizes, by)` | A symbol by its name: `add_`, `sub_`, `mul_`, `div_`, `floordiv_`, `mod_`, `neg_`, `eq_`, `ne_`, `lt_`, `le_`, `gt_`, `ge_`, `and_`, `or_`, `not_`, `getitem_`, `getattr_` | the same names | [EXPR-19][expr], [EXPR-20][expr] |
| `all_(true, 1 < 2)`, `any_(false, true)` | `&&` or <code>&#124;&#124;</code> of any number | `all_`, `any_` | [EXPR-20][expr] |
| `and_(market_open, venue_ready)`, `not_(market_open)` | Lifted Boolean calls on hgraph and `hgl-rust`; `or_` also lifts | `and_`, `not_` | [OPS-5][ops], [FN-6][fn] |
| `const EMPTY: BufferPool = make_buffer_pool{buffer_size: zero()}()` | `zero()` returns 0. A buffer size below 1 gives `constant.failure` even if the pool is unused | none | [CAP-9][cap] |
| `const FEEDS: BufferPool = make_buffer_pool{buffer_size: 65_536}()` | A pool of memory for each run, which `bind link{pool: FEEDS} at "a"` gives a native adaptor and a hook reads, `FEEDS.used_bytes`; `inject buffer_pool` is the run's own, in a node. In a source it gives `source.statement`, even if the pool is unused | none | [TIME-13][time], [SOURCE-1][ctrl], [CAP-9][cap] |
| `null_sink(charge(x))` | Pass a result to a sink to keep the node. A bare `charge(x)` with no effect warns in a graph | none | [ERR-10][err], [FN-3][fn] |
| `@suppress_warning("name.hides_declaration")` | No such warning for this function. Refused for the compiler's own `sequence.braces_expected` and `operator.sequence_reading` | none | [ERR-10][err] |
| `# format: off` | `hgl format` leaves the next statement, member or declaration as it is written | none | [SDOC-5][sdoc] |
| `[format] width = 100` | In `hgl.toml`, the columns that `hgl format` lays lines out for, from 40 to 400; 120 by default. A long name, string or comment stays longer, and deep code keeps 40 columns of its own. `--width` replaces it for one run | none | [SDOC-5][sdoc] |
| `source = ["."]` | In `hgl.toml`. `hgl format` with no path formats the files under `source` and `tests` of the nearest one, here or above. It visits no `path` library and no fetched one, also where they lie inside | none | [SDOC-5][sdoc] |

[cap]: https://github.com/hhenson/hgl_core/blob/main/spec/capabilities.md
[ctrl]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/control-flow-and-sources.md
[err]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/errors-and-diagnostics.md
[expr]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/expressions-and-bindings.md
[fn]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/functions-and-phases.md
[lex]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/source-text.md
[gen]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/generics-and-operators.md
[mesh]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/meshes.md
[ops]: https://github.com/hhenson/hgl_core/blob/main/spec/scalar-operators.md
[sdoc]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/source-documentation.md
[time]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/temporal-model.md
[i3905]: https://github.com/hhenson/hgl-compiler/issues/3905
