## TYPE-10

analyser: partial

- A comprehension over a struct connection has fixed size at the declaration. The instance supplies the field count. An unsized result rejects at the declaration (EXPR-17, GEN-7, #4359).
- An input whose type settles in a graph instance keeps its fixed size at a declared, written or expected unsized list parameter. Two branches of a conditional argument still need one size (CTRL-13). The exception stops at the parameter itself. An earlier argument, including a callback result, fixes the inferred size (GEN-2b, GEN-7, #3115).
- A list's extent is a value operand in its slot, `unbounded` included; an omitted extent has no edge, and a missing one is an empty gap in its slot (`values::sizes` skips both). A window's missing maximum leaves its minimum in its own slot.
- `list<T>` and `list<T, unbounded>` share one type, instance identity and API documentation type name. Fixed sizes are nonnegative counts and participate in list identity. Tuples have positional identity.
- A size is read by the one reader (`constant`) as an `i64`: a constant of a module, a field or an entry of one (FN-1), and a constant expression of those, is its value (UNIT-13); a list constant of another length than its place's size is of another type. A generic value parameter declared with no type is an `i64` in a size, so `N * 2` is one size wherever it is written
- A list written out in a call gives the size `N` of a parameter's `list<T, N>` the number of its entries, at any depth of lists and tuples written out, for a function, a struct and an operator's candidate alike (`values::inference::counted`, EXPR-9, GEN-2). A list by name, of type `list<T>`, gives none
- A size a generic value parameter gives is held where the parameter is given (`values::sizes`): by a struct application written in any type, a construction's and a parent's included, its argument written, defaulted, or worked out from a size expression, through the fields of the structs it applies; and by a call of a generic function, in its parameters and result. A negative count, or no count, is `list.size` there
- A call or a construction written in a size, `list<i64, double(2)>`, is `list.size` at the size, and an `if` written in one is `list.size` at the `if` (UNIT-13, `read::no_size_form`). A constant may hold what either gives, `const D: i64 = double(2)` and `list<i64, D>`. A size can use `key in arg_keys(Ps)` as a predicate (GEN-17). The constant reader retains the predicate's pack binding and key while the pack is open, so repeated reads give the same size. The tests can also be the parts of a tuple key. A call or an `if` inside `type(e)` is unevaluated (TYPE-18)
- A struct field's size that tests for a key of the struct's pack is the one the application's types select, in the field's type and in the check where the application is written, through nested applications and a call's signature (`Program::placed`, `values::sizes`, GEN-17c, TYPE-4). A pack passed on, `Row<...Us>`, leaves the size open until it is supplied. An inherited field keeps what its parent's pack is given, `Base<...Us, ...Us>`, until the child's arguments tell the size (`PackPositions`). A pack passed on over a fixed parameter and the struct's own pack is judged in the instance (GEN-10d). An inherited field that such a parent leaves open is judged, and read, once the child's arguments apply the parent that has it again, on each path to the field (`Program::deferred_fields`). More than 512 applied parents on the paths to a size of one such field are `generic.instance_limit` (GEN-13). Each type that another path tells is judged too (`StructType::versions`). A size that the application tells before the pack is given is judged where the parent is written. A parameter behind a pack of an exact width takes the argument that stands there (`declared::Settled`). A call that settles one pack is held to that pack's sizes beside another that is still open
- Failed arithmetic in a size such as `list<i64, 10 // 0>` reports `constant.failure` at the size. This also covers a missing entry such as `XS[2]` for a one-element list. When generic arguments cause the failure, including through a field of a named constant, the report points to the call or struct application that supplies them (ERR-9, GEN-7l, GEN-7p).
- A size written in a generic callable's body, a local's `list<i64, N - 3>`, is held in each instance, and one that does not hold is `list.size` at the call written outside every generic body that makes it, naming each instance on the way (GEN-7, `values::sizes::instance_sizes`)
- A literal for `list<T, N>` in a generic body needs a requirement that establishes its length, such as `requires N == 2` for two entries. Otherwise the literal gets `type.mismatch` at declaration (GEN-7 D1). A dependent parameter or field default is checked at the call or construction that omits it (UNIT-8).
- Ordinary and generic value functions, an operator's value candidates, and a
  temporal candidate's `const` parameter given a construction-time value accept
  a fixed-size list at an unsized `list<T>` parameter when the element type
  agrees. A value candidate does in a lifted call too, as Core's `join` of a
  `map` result. A `list<T>?` parameter takes it too, and so does either as
  a parameter's default (GEN-5d, #2376).
- A fixed-size connection does at an input declared `list<T>` or `list<T>?` of
  a node, a graph or a lifted value function, and at a `T` or `T?` that the
  call writes, its place expects, or a function type gives as such a list. An
  input an earlier argument decided takes no other size (GEN-2b), and a result
  and a typed `let` are held to their own type.
- A sized pattern `list<T, N>` never binds `unbounded`: passing `list<T>` or
  `list<T, unbounded>` to a sized plain-function parameter reports
  `type.mismatch` at the argument (value, temporal and lifted calls), and an
  operator candidate over `list<T, N>` is not admitted for an unsized list.
  Outside a written list size, a generic argument spelled `unbounded` uses
  ordinary name lookup.
- Left: A temporal candidate over `list<T>` does not take a fixed-size
  connection until Core's reduction candidates allow it (#1045, hgl_core#748).
  An unsized pattern does not
  reach an element's type (`list<list<i64>>` given `list<list<i64, 2>, 3>`)
  (#1046). A live
  local list extent can pass source checking (#929).

lowering: partial

- A fixed list given to an unsized ordinary parameter, or to a nullable of one, by the call or by a default, gives its entries, and a composition loop gives the extent its result needs, zero included (`hgl_lower::wire`, `each`).
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- Writes growing lists (`list<T>` and `list<T, unbounded>`) and fixed-size
  lists from size zero up, in value code and as connections. A zero-size fixed
  list uses hgraph's native `TSL<S, 0>` and an empty `std::array`. Its bundle
  field keeps the zero extent. A comprehension or map whose fixed result has
  no position is wired as a constant.
- A size worked out from a struct's own generic value parameter, `list<i64, N + 1>`
  or the argument of `Box<N + 1>`, by `+`, `-`, `*`, `//`, `%` and negation, is a C++
  constant expression of the struct's template (#2459).
- A fixed-size list given to an unsized parameter is copied into a growing
  list (`emit::calls`), in a lifted call with a default too (`emit::lifting`).
  A lifted call waits until every position of its connection is valid (FN-12).
- Left: a fixed-size connection given to an unsized input of a node or a graph
  is reported (`WIRE_FIXED_LIST`, #1045).
- Left: A zero-size fixed list in a form the target does not write yet follows
  that form's limit, and a live designation of a position of one is reported
  (it has no position). Temporal element forms follow TYPE-9.

hgl-rust: partial

- A fixed list of scalars, tuples or fixed lists is a connection for each element,
  up to 1024 values (#4543).
  In a hook's local it is an ordinary list, and so is the whole of an `atomic` one that is read.
- Left: an empty fixed list, a growing one and one of structs, `len` of a fixed list, and
  a list held in a local as a node's result.
