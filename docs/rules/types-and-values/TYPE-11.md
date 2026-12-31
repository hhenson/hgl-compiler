## TYPE-11

analyser: partial

- Size kind and bounds (`rolling_window.size_kind`, `rolling_window.size_bounds`) of sizes read by the one reader (`constant`): literals, generic value parameters, constants of a module and constant expressions of those, a duration and an `i64` multiplied in either order among them; a size of a type other than `i64` or `duration` is of the wrong kind. A graph local annotation's size read as a live connection has its resolved type's kind, so a runtime `i64` minimum under a duration maximum is rejected (`rolling_window.size_kind`; `values::sizes`), as is a live connection of neither kind, such as a `str` maximum or minimum. Constant size expressions whose operator pairing has no candidate (`duration // i64`, OPS-1) are diagnosed at the declaration (`operator.no_candidate`).
- A window inside a dictionary passed to a lifted function contributes its list and holds the call back while valid but below its minimum (FN-11, FN-12).
- `all_valid` takes a window (TIME-9), and a window's value read in a hook, of an input, of `out` or of a child of either, and given to a value function in composition, is a `list<V>` (FN-12, END-9); that list indexed is no child (TIME-9)
- Read where the place takes a `result<list<V>, error>`, returned, bound or given, it is of that result (`CheckedWindow`, or `CheckedChild` where it is a child known when the program runs), as ERR-14 has it
- Its delta is the V that arrived (TYPE-16), and of a nullable V `delta<atomic<V>>`, which its result takes as well (TIME-7). A duration window's delta rejects a plain place (`payload.unguarded`); a tick-count window's takes one. END-9 has its other places.
- END-9 has the places of `removed_value` (ERR-14).
- A window's result takes a V and nothing else (TIME-7); its trace's cells are V (TST-5), a generic target's once its arguments are known
- A size a generic value parameter gives is held to the same kind and bounds where the parameter is given, as TYPE-10's is (`values::sizes`): `Ticks<0>` for a `rolling_window<f64, N>` is `rolling_window.size_bounds`, and `Kinded<"x">` `rolling_window.size_kind`
- A window's size written in a generic callable's body is held in each instance as TYPE-10's is: `rolling_window<i64, N - 1>` in `probe<0>` is `rolling_window.size_bounds` at that call (GEN-7)
- A window's maximum or minimum whose evaluation fails is `constant.failure`, as a list's size is (ERR-9)
- A generic hook applies the duration-window delta restriction when its instance supplies that input shape (GEN-7).
- An omission-optional window parameter or field selects the list candidate
  of `len` in composition (TYPE-14, FN-12, GEN-5, #3257).
- A written call or `if` gives `rolling_window.size_kind` at either extent or `list.size` at a list size (UNIT-13). The other extent still gets its bounds check. Pack-key predicates can select either extent's constant value, in a struct's field too (GEN-17).
- Left: A size stays unevaluated when the reader cannot follow its named constant's call (#240). A live connection of the agreed kind is accepted and remains nonconstant.

lowering: partial

- A lifted call reads a window input through its ordinary view, the `list<V>` it holds (`hgl_lower::wire::lifting`).
  An omission-optional window uses the same view.
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- Writes tick-count and duration windows of a scalar, an enum or an ordinary struct that TYPE-9 holds as a bundle,
  with their analysed bounds, and emits their arrivals, reads and
  deltas. A struct window's trace is of `atomic_trace<S>`: each cell is the whole struct.
  A window of a nullable scalar or enum, a list, a fixed list, a set, a dictionary or a
  tuple holds each value whole, as an `atomic<V>` does. A published null is an
  arrival and counts, and the window's delta is the nullable's own (#4073). `timezone?`
  and `zoned_time?` are excepted: see Left.
  A lifted `len` on an optional window input waits for the minimum and
  gives no count when the input is omitted (#3257).
  A sampled window has no delta at branch entry (CTRL-2), including when
  that cycle also removes an old value, and no removed value either (#2040).
  A window of a `timezone` or a `zoned_time` records and replays its arrivals
  through TYPE-2's scalar connection representation (#957).
  A dictionary entry, struct field, tuple position or fixed or growing list
  position can hold a window endpoint. Parent deltas carry the arrival,
  and the child exposes its own validity, held samples, delta and removed value (#1325).
  A struct's field that is a window of a nullable, a collection or a tuple has
  its samples whole in the struct's bundle too (`hglrt::window_value`, #4092).
  Windows start afresh after the enclosing output is invalidated or a
  list position is removed, including in a map child (END-4, END-9, #2140).
  A keyed child that clears its own window restarts both count and
  duration history at the next arrival (END-4, END-9, #2161).
  A live map key switching to a fresh window retains only that window's
  samples, including when its first arrival is delayed (CTRL-2, #2177).
  A keyed map preserves each window's own arrival and omits sampled
  windows from updates, including in the first cycle (END-3, MAP-10,
  #2035, hgl_spec#521).
  A followed window copied into a fresh map entry keeps the value that leaves
  in that cycle, by displacement or by age (END-9, #2141).
  A generic struct's window field whose value type or tick count is a
  parameter of the struct writes its bundle schema in the struct's template,
  so a struct that holds an instance names it (#1504).
- Left: Windows of `timezone?` and `zoned_time?` are declined. Windows of nullable composites and nullable native
  types, of `any`, of structs whose TYPE-9 bundle is declined (an atomic tuple
  position, say) and of tuples and fixed lists that hold either are declined. So is a
  temporal struct with a window of a nullable, a collection or a tuple inside a
  tuple, a list or a dictionary of a field: its bundle has another form of the
  samples there (#4092). A generic
  struct's window maximum computed from its parameter (`N + 1`, `N * 1us`), in a
  field or a tuple position, has no spelling in its template: each application,
  and a struct that holds one, is declined as a temporal value (#1815).
  The target declines a window in a struct's type argument (`G<rolling_window<i64, 3>>`).
  Its C++ list type loses the window bounds and the arrival delta (#1831).
  A join of a `publish` and its feedback follow SVC-52 and SVC-53.
  The target also declines an omission-optional window field of a temporal
  struct. Endpoint restrictions are under END-9.

hgl-rust: partial

- Hand-wired count and duration endpoints carry both bounds in the wire
  type. Readers borrow the held list oldest first under `all_valid` and
  read arrivals and departures separately (#3628, #3798). Duration inputs
  require a stored value type.
- Writes a window of a scalar, by count or duration, as a node's result and
  input, with the analysed bounds. A graph passes one on. A node reads the
  held list whole, by index and by length, and fails with `value.unset_read`
  below the minimum (#4507).
- Left: windows of any other type, `CmpResult` among them, in a struct's field, given to a lifted call,
  as an input or a result of an `eval`, and their arrival and removed value.
