## TYPE-12

parser: done

- `endpoint<T>` is a type of one argument; `ref` starts no type, so `ref<f64>` is a syntax error

analyser: partial

- Native value declarations accept an endpoint as the element of a positional or named endpoint pack under FN-8.
- A `signal` parameter marked `ref` is `ref.position` (FN-16)
- In a graph a temporal operator candidate's `signal` parameter, an option among them, takes a connection of any type, as a function's does: it is matched and bound so (GEN-5, GEN-6)
- `rolling_window`, `atomic` and `signal` kept out of keys, payloads, window values, constant configuration and value functions; `signal` only as a temporal function's input; `endpoint<T>` only as the whole type of a native value function's parameter without a `const` mark (`endpoint.position`)
- A borrowed endpoint default is checked as an endpoint binding and rejects an ordinary value (TIME-9, UNIT-8).
- An argument given to a `signal` is read with nothing expected of it, so an operator, a list or an `if` there is judged as written (EXPR-9, CTRL-13, #725)
- An instance that binds a type parameter, or an entry of a type pack, to `signal` rejects at the call with `signal.position` where the signature of a temporal function gives it another place than a whole input: a result, a part of another type or a `const` parameter. A temporal function type admits a signal as a fixed input or a member of its named input pack. A `const fn` type rejects both (FN-1, FN-17, GEN-10, #3193). Left: a value function given a `signal` for its T, which is `type.not_ordinary` (FN-1, #3113).
- A `signal` takes no default but `null` (`type.mismatch`). A hook gives it to an endpoint operation and reads its payload nowhere (`type.not_ordinary`), including from a constant-key pack entry whose type is supplied by an instance.
- A hook's value locals, a source's working `let`, `state` and `cache` reject a struct with a window in an own, inherited or nested field outside a `delta` (`type.not_ordinary`). This includes computed lets and instances whose input is a bare `T`. Inferred endpoint aliases keep the input or child, including a field selected through an alias of a homogeneous pack entry before fitting (ERR-14, FN-19, SOURCE-1, #2528, #3062).
- For a window given as a generic argument, the ordinary field `value: T` holds the list even when another field uses `delta<T>`. The latter keeps the window's arrival type (TYPE-11, TYPE-16, #3062).
- Written ordinary positions, including value signatures and atomic payloads, reject a named type with a window in an instantiated own, inherited or nested field outside a `delta` argument (#2066). So does what is under the `?` of a local's annotation in a graph or a test, and a type a call writes for a parameter of a value function, `is_present<Recent>(null)` (TYPE-14, FN-1, #4503). Tests: `window_values`, `window_generics`. Left: such an annotation or call whose type an instance supplies, and a `T?` inside a generic temporal signature.
- Value calls in graphs and hooks check the actual argument, including inferred packs and joins at an abstract parent or `any`. Ordinary hook literals, result payloads, atomic publications and `convert<list<Shape>>` also require whole values. A loop binds a child and checks it where a whole value is needed (TIME-9a). A dictionary, list or list comprehension published by `return` or `out =` writes each entry to its own place, including a constructed struct or a forwarded child (TIME-7). A graph wires struct, tuple, list, comprehension and ordinary-keyed dictionary entries as connections. Sets and dictionaries with connected keys take values whole (TYPE-5, EXPR-8, EXPR-9, EXPR-17, #4282). Tests: `window_values`.
- Left: checking remaining whole-value reads, including conversions and implicit reads deferred to candidate or pack selection.

lowering: partial

- A connection seen as a `signal` is a view step of the same publications (`hgl_lower::wire`).
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- Maps a mode-marked node parameter or result to reference wiring while preserving the
  parameter's payload type in ordinary code. Endpoint arguments are borrowed by
  supported natives.
- Maps a temporal parameter or configuration of `signal` or `signal?` to hgraph's
  `SIGNAL`. An omitted optional signal never ticks (UNIT-8, END-2).
- Writes a temporal dictionary with a window as its value type and the
  corresponding `delta<dict<K, rolling_window<...>>>` (#1325).
- Writes reference designations of struct fields, including nested fields, and of
  tuple positions, of an ordinary input or a `ref` parameter (FN-16, TIME-10).
- Left: Other reference targets follow FN-16. Borrowed endpoint call limits are under TIME-9.
