## TYPE-9

analyser: partial

- An atomic payload is an ordinary value type
- A node publishes a V to a result of `atomic<V>`
- `atomic<S>` of a non-composite S is S, where the type is written and where a generic parameter is replaced, and an `atomic<T>` given a value of such a type says what `T` is; a nullable is composite where its V is (`atomic<i64?>` normalizes to `i64?`, and `atomic<list<i64>?>` is kept)
- A graph instance fills inferred types inside a retained `atomic<V>` wrapper and normalizes a field from its settled payload (GEN-7, EXPR-7).
- A field of an `atomic<S>` struct is an atomic of the field's type
- A null guard on an immutable graph binding of `atomic<T?>` preserves the atomic boundary for a composite T. A lifted helper receives the held T (ERR-12, FN-12, #3815).
- In a hook an atomic input's payload is its V
- A value read whole in a hook, a loop's item and an ordinary struct's field hold each atomic inside them, at any depth, as its V, and each window as its `list<V>` (TYPE-11, TYPE-12, ERR-14): `v["a"]` after `var v = d`, for a `dict<str, atomic<Order>>`, is an `Order`. A child read as an endpoint keeps its temporal type
- Outside a graph, a place whose type holds an atomic takes the V: a result, a field, an annotated local. A window there takes no list (TIME-7): only a `return`, or an assignment to `out` or a place in it, passes on an input that holds one (#2528)
- A constructor in an eval trace cell takes ordinary values for fields that hold atomics, including literal and bound dictionaries and lists (TST-5, #3838, analyser `evals` tests).
- The hgraph target reads and assigns a struct's `atomic<S>` field as one endpoint of the whole S, and a part of it, `d.order.q`, as a member of the value read, through a `let` of the field or of a dictionary's entry too (TIME-1, TIME-7)
- Left: the hgraph target writes no assignment to a part of an atomic field of `out`, `out.order.q = x`, and no `atomic<S>?` field or atomic position in a tuple field of a struct
- A generic struct so read or written has its type arguments the same way: a `Box<atomic<Order>>` is a `Box<Order>`. The reading stops at the argument of a `delta`, so a struct with a `delta<T>` field keeps the argument it has for T; its fields are read as values
- A standalone tuple can hold an atomic struct position. Its child schema supplies the whole struct as its delta, and lifting reads the position as the struct (FN-12, TYPE-16).
- A lifted value helper's parameter that takes the complete ordinary V of an
  `atomic<V>` takes the atomic's payload read whole, one invocation per
  publication (FN-12, #962); in value code an atomic value is its payload.

lowering: partial

- A struct field or a tuple position of a connection is a child step (`hgl_lower::wire::children`).
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- A nullable struct field projected from an atomic struct publishes an atomic optional. A null guard projects the present payload as one whole struct endpoint (ERR-12, #3826).
- Writes structural temporal lists, tuples, structs, sets and dictionaries, including
  atomic struct connections, and maps supported children to endpoints. An atomic
  struct's whole value carries a list field, fixed or growing, across hgraph's value
  layer as the bundle's `list_value` schema, packed and read through the list's own
  value. It also carries set and dictionary fields as hgraph's `Set` and `Map`
  value schemas, with the keys a set or a dictionary has alone and each entry
  that a field may be. The same-module tests cover lifting over the three collection
  fields and a source-located diagnostic for an unsupported dictionary field.
- Writes an atomic of a list, a set or a dictionary, `atomic<list<i64>>`, as one
  endpoint of the whole collection (`emit/wholes.rs`), which a `burst` gives
  (SVC-16). hgraph registers it by its name, so a concrete struct in it is
  named (`hglrt::type_named`) whether or not it has a nominal bundle, and one
  that has none is a scalar of hgraph's, as a position of an atomic tuple
  must be (#2906).
- Writes an atomic of a tuple, and of a nullable composite, `atomic<Quote?>` and
  `atomic<list<i64>?>`, as one endpoint of the whole value or a null, whose
  delta is that optional (TYPE-16) (#2562).
- Writes a list or a dictionary whose member is such an atomic, a `result`, an
  `error` or a nullable of either (TYPE-13), and a list of sets and of
  dictionaries, each member published and read through its own form (#1396,
  #2320, #2587).
- Writes a set's element and a dictionary's key that is an enum, a bundled struct,
  a tuple or a growing list of supported keys, or a set of one (#4519), and a
  dictionary of enums (TYPE-1) (#2248, #2320). A graph reads a key's connection
  whole, and a key with a part that has no value yet selects no entry.
- Boolean membership reads typed SDK proxies as Boolean values, including temporal
  set inputs/results and a dictionary's Boolean key set (TIME-1, SET-1).
- Gives concrete struct applications with supported type and value arguments (`i64`,
  `bool`, finite `f64`, enum, and `Type`) their own nominal schemas and maps their
  substituted fields to child endpoints.
- Reuses a struct application's temporal schema across fields and declarations
  in one module, including where two fields share the same nested struct (#2821).
  Each consumer records the types and parent applications the schema needs.
  Large nominal schemas use a C++ alias so repeated child fields share one
  definition, including when the leaf has an optional field.
- Writes a generic struct applied to an atomic struct, `Box<atomic<S>>`, as
  hgraph's held form of the `Box<S>` that a value of it is, each field of `T` one
  endpoint `TS<S>`. A struct, a list or a tuple holds one too, beside a `Box<S>`
  in the same program (#2593). Left: a struct whose tuple field holds one,
  `part: tuple<i64, Box<atomic<S>>>`, is reported, as hgraph's `projected_bundle`
  takes no such field (#2732).
- Holds an `atomic<S?>` field of a struct with no parent, child or generic
  parameter as one value of the optional (`hglrt::whole_value`), so that struct is
  a connection too (#4542). `S` may be a leaf that only its abstract parent holds. Left: such a field of any other struct, whose bundle
  has it as one opaque value, and an optional or a collection atomic (#2871).
- Holds a delta that a generic struct's type argument gives, `Box<delta<set<str>>>`,
  or that a field takes of its parameter, `change: delta<T>`, as the one value its
  endpoint has (TYPE-16b, #4388).
- Reports a set's element or a dictionary's key that is a struct with a `result`
  at any depth, alone and in a struct's field: hgraph has no hash of one
  (TYPE-1, #2873).
- Writes an atomic growing list, `atomic<list<T>>`, as hgraph's `TS` of the whole list, of scalars, enums, bundled structs, a `result` of a scalar or an enum, or such lists: a `burst`'s result (SVC-16), a node's input and result, a constant and a trace.
- Writes a dictionary of atomic structs, `dict<K, atomic<S>>`, nested in a
  dictionary too, as hgraph's `TSD` of each entry's `TS<S>`; its delta holds each
  entry's struct whole (TYPE-16), and its writes in one evaluation are one change
  (TIME-7) (#1224). A field of an atomic struct value is the struct's.
- Writes a dictionary of structs and of lists, `dict<K, S>` and `dict<K, list<V>>`,
  nested in a dictionary too, as hgraph's `TSD` of each entry's own form. Each entry
  is published through that form, whole or by its delta, a window inside it by its
  arrivals (TIME-7, TYPE-11, TYPE-16) (#2708).
- Holds a struct's tuple field, of a concrete struct or a pack's (GEN-10), in its
  nominal bundle as hgraph's structural bundle of its positions
  (`hglrt::tuple_value`), the value of the field's `UnNamedTSB` child. Such a
  struct is a node's result and input, an eval's trace, an atomic struct's
  whole value and a window's held value (#1815). A window position of a
  generic struct's tuple, of a pack or a type parameter, keeps its extent
  in the bundle (TYPE-11).
- Holds a struct's field of an optional error or result, `outcome:
  result<i64, error>?`, as hgraph's `Optional` of the atomic it is (#1328).
- Holds a struct's field that is a `requestor_id` or a `request_id`, or a request's
  key (CSVC-6, CSVC-23). Each ID is a scalar endpoint and the key is a tuple
  of those endpoints. A nullable of the struct holds the required ID or key
  inside one optional value (TYPE-14, #2832, #2854).
- Writes a struct and a tuple with a set or a dictionary as a part, each a child
  of its own form, `TSS` or `TSD`: it ticks, is read, published by its own delta
  and wired alone, as `listener.streams` to a `map`. An entry may be what a
  struct's field may be, a struct or another dictionary among them (#2834). As a
  node's configuration a struct with a `result` at any depth is wrapped, as
  hgraph has no hash of one (FN-1).
  Left: a key removed and given again in one evaluation, its nested set or
  dictionary as it was, ticks there as in a list; alone it does not (TIME-7, #2026).
- Holds a struct's field of a nullable bundled struct, `working: Order?`, in
  its nominal bundle as hgraph's `Optional` of the struct's schema. Such a
  struct is an atomic struct's whole value, `atomic<Book>` (#1894), a
  struct connection whose field is a `TS<Optional<Order>>` child, an eval's
  trace, a dictionary's atomic entry, and a window's and a fixed list's
  element, and takes partial deltas, the nullable field's among them.
- Writes an atomic abstract struct, `atomic<Shape>`, alone, as `atomic<Shape?>`, in
  a dictionary or list, and as a field of an atomic struct (`atomic<Box>`), converting
  `atomic<Child>` connections to `atomic<Parent>` with HGraph's nominal
  `copy_value_from` and projecting fields in a graph with `hglrt::atomic_field`
  (#3854). A whole leaf can carry a recursive nullable or a `Type` field
  through a supported parent. Nested list and dictionary fields, atomic
  tuples (including fixed lists) and nullable atomic tuple entries in
  dictionaries preserve a field's concrete leaf.
- Left: Reports plain (non-atomic) abstract temporal structs (#2778 part 2), structs with unsupported generic value
  argument kinds (such as `str`, non-finite `f64`, or a pack beside a generic
  value), a tuple field with an atomic position, a tuple as a
  bundled list's element, or as that of a window inside a field's tuple, list or
  dictionary (a field that is the window holds it whole, TYPE-11),
  bundles with unsupported field or type argument schemas, atomic positions
  in tuple fields of structs, a nullable list, set or
  dictionary (#2351, #2587), nullable
  aggregate connections other than a bundled struct whose fields (at any depth)
  are scalars, enums, optional scalars or enums, nested structs or atomic
  structs, and a tuple (including `tuple<>` and nested empty tuple positions)
  whose positions (at any depth) are scalars other than `timezone`,
  `zoned_time` and `any`, enums, optional scalars or enums, such bundled
  structs, or tuples of these (TYPE-14, #965, #1234, #1777, #2994); a
  nullable tuple with a collection or an atomic position is reported, and so is
  a delta published to a nonempty nullable tuple (`tuple<>?` publishes whole,
  since `delta<tuple<>>` is `tuple<>`), a key that is a set, a dictionary, a
  fixed list or a nullable, or a tuple or list of one. The family dispatch
  reports unsupported schemas, reads, writes, deltas, constants and traces.

hgl-rust: partial

- An `atomic` struct or tuple is one value: an input and a result of a node, and a
  trace. A graph reads a part of it at each publication (#4543).
- Left: an `atomic` of any other type, and of a part that has parts itself in a graph.
