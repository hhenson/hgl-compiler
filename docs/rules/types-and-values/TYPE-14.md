## TYPE-14

parser: done

- `?` after a type. The parser rejects postfix expression `?`.

analyser: partial

- A generic hook reads the held value when substitution makes an input's `?` mark omission. An implicit read drops the omission marker and keeps any nullable atomic payload. A null test on a window below its minimum sees null (ERR-12, ERR-14, ERR-15, #3723).
- What `?` is applied to is an ordinary value type throughout, but on the whole type of a temporal input or a struct field; a set's element and a dictionary's key take none
- Whether a `?` marks omission is read from the whole shape of the type, the fields of a struct at any depth among them: `list<Recent>?`, with a window in a field of `Recent`, is left out by a bare `null`, publishes no null, and has the delta of a `list<Recent>`. A generic input is judged once the call's arguments are known, written or inferred (TYPE-9, TYPE-12, TYPE-16a, TST-5, UNIT-8, #2064). A graph gives such a connection to a place with or without the `?` as it is: no null is read and nothing is widened (ERR-12). A generic graph's own forwarding is settled in each instance (GEN-7), and a `list<Recent, 2>?` is given where a `list<Recent>` is taken (TYPE-10). Tests: `omission_shapes`, and `omitted` in `hgl_lower`.
- Left: a member, an index or a null test of an input whose `?` only a struct's fields show to mark omission still reads it as a nullable.
- A key or an element that a literal's values infer, or that a type argument or a call's instance substitutes, is held to that too (`nullable.key`, #2340), including through nested generic fields (#3422)
- A `U?` is a value of a `T?` where a U is a value of a T, its null included, with no read (TYPE-3, ERR-12, #2308)
- An atomic element that can normalize to an ordinary scalar leaves the enclosing nullable type intact until substitution. A hook reading such a list keeps its nullable value type, and a scalar-list connection widens where the concrete parameter asks for it. A finite membership, struct category or struct bound can prove that the suffix marks omission when reading a hook input, keying a dictionary or lifting a value call. A written null rejects where any admitted held shape of its inferred hook local is non-nullable (TYPE-9, GEN-3, GEN-7d, GEN-21a, FN-12, #3294).
- Reading or substituting a nullable type collapses an outer `?` when its payload is already nullable. For example, `atomic<i64?>?` has the same type descriptor and collection key as `i64?` (TYPE-9, TYPE-18, EXPR-9, #3150).
- A literal `null` needs a nullable place. A generic parameter can provide one when its finite choices are nonempty and all nullable (GEN-7d, #2743).
- `==` or `!=` of a `null` and a value that is never null, `i == null` for an `i64`, is no presence check: the `null` is an argument of `eq_` or `ne_` (`operator.no_candidate`, #2303). So is one beside an `x: T`, judged where it is declared: a generic parameter is no nullable, whatever a call gives it (UNIT-8, GEN-7). What an operator gives in a generic body is judged in each instance (GEN-7 I3). Tests: `nullable_comparisons`
- A conditional combines a null branch with an ordinary result to give `T?`,
  including when the binding leaves its type unwritten (CTRL-10). An `any` gives
  `any?` (#2073).
- A `null` is no value of an `any`, written alone or as what a block or an `if`
  comes to, whatever its other branch is (CTRL-10, TYPE-8, #2121, #1293).

lowering: partial

- A connection seen as nullable is a view step of the same publications; a graph call's input is widened from `T` to `T?` where its parameter asks (`hgl_lower::wire`, `wire::Builder::connection`), read from the analyser's `Expr::widened` mark.
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- Uses optionals for ordinary `T?`, preserves null in admitted collection types and
  compares a nullable value with its T. Writes nullable scalar and enum connections and
  lifts T to a supported `T?` connection. A refined read in a temporal branch
  uses a connection of the payload's type (ERR-12).
- Generic value arguments written as payload literals, null, or named payload
  constants have the concrete nullable representation inside the instance (GEN-8).
- A live map child can widen an input or a local node field from `T` to
  `T?`. Its output has the declared nullable schema (MAP-10).
- Writes a nullable of a bundled struct whose fields (at any depth) are
  scalars, enums, optional scalars or enums, nested structs or atomic structs as
  one endpoint, `TS<Optional<S>>`, that replays, records, reads, tests against
  null, applies partial field deltas and refines in a graph (ERR-12) and a hook; a replayed null
  between present values publishes nothing through a guarded read (#965,
  #1234, #1228).
- Writes `Asked?` with a required `requestor_id`, `request_id` or
  `tuple<requestor_id, request_id>` field as `TS<Optional<Asked>>`
  (TYPE-9, CSVC-6, #2854). The service fixture builds a present request
  from a delta and routes its reply by that key.
- Compares a nullable of an abstract struct with a struct that inherits from it, or a
  nullable of one, a recursive struct's among them, as the ancestor's nullable (TYPE-3, OPS-2, #2308).
- Widens a struct or its nullable to a recursive abstract parent's nullable
  in value call arguments, preserving null and evaluating each argument once
  (TYPE-3, TYPE-6, EXPR-2). Test `audit.recursive_parent_conversions`.
- An `i64?` given to a `delta<i64?>?`, a struct's delta's field, publishes its value, and nothing where it is null (TYPE-16g, #2308).
  The two are compared as the delta's nullable, on either side: a null `i64?` is no published null (OPS-2).
- Writes a nullable tuple — including `tuple<>?` and nested empty tuple
  positions such as `tuple<tuple<>, i64>?` (#2994) — whose positions (at any
  depth) are scalars other than `timezone`, `zoned_time` and `any`, enums,
  optional scalars or enums other than those three, bundled structs a nullable
  struct may hold, or tuples of these as one endpoint,
  `TS<Optional<std::tuple<...>>>`, that replays, records, tests against null in
  a graph, compares two whole by each position's selected `==` with the test
  candidates in view (OPS-2), and refines in a graph and a hook, and replays a
  recording kept in a `let`. Because `delta<tuple<>>` is `tuple<>` (TYPE-16),
  `tuple<>?` publishes whole and accepts `delta<tuple<>?>` as a publication and
  a trace cell. A nonempty nullable tuple is published whole or null: a delta a
  declaration or a user's generic instance publishes, or writes as a trace cell,
  to a nonempty nullable tuple or to a value that holds one at any depth (a
  tuple position, a list element, a dictionary value, a struct field), is
  reported; core's `replay` yields a test's cells, each whole or null, and the
  library publishes a delta that gives every position as the whole value, one
  that gives none as no tick, and fails on one that gives some (TYPE-16,
  #1777).
- A delta that removes a field of a nullable struct, or of a struct inside one, is reported where it
  is written out with a constant name (UNIT-13): the nullable is held whole, and keeps no field's
  validity, so an optional field with no value could not be told from a null one. The library fails
  without a code on one that only the run gives, where the nullable has a value. From a null it
  takes nothing (TYPE-16h, TYPE-16i).
- Left: a standalone nullable tuple with service ID positions, a nullable
  of a struct with a tuple field other than the request key,
  an optional struct field (deferred in
  `nullable_struct_field`; a struct with one is written, TYPE-9, #1894) or a list field (at any depth,
  including behind an atomic field), and a
  connection of a struct given where its `S?` is expected (hgraph widens only a
  `TS` source) are declined, as is a connection of a tuple given where its
  `T?` is expected. A tuple input with an atomic struct position can be
  omitted. Its `?` marks omission, and hgraph still declines a comparison
  of that input with null (OPS-2). A nullable of a tuple with a collection or an atomic
  position, a delta published to a nonempty nullable tuple or to a value that
  holds one, or written as a trace cell, even one that leaves the nonempty
  nullable tuple unchanged, and its `timezone`, `zoned_time` and `any`
  positions, optional or not, are declined. Lifting T to `T?` is for a scalar
  and an enum. See TYPE-3 for generic applications that would nest nullability.

hgl-rust: partial

- The Rust engine preserves null in ordinary values. Its type metadata excludes `T?` as a dictionary key or set element while allowing a nullable part of a key when `T` can be hashed (TYPE-1).
- Generated scalar handlers use ordinary nullable locals and test their presence.
- Left: nullable temporal interfaces, temporal widening and collection key checks.
