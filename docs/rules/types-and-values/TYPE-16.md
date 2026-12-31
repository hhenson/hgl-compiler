## TYPE-16

analyser: partial

- `delta<T>` is what the table gives for T, where it is written and where a generic parameter is replaced: T itself, the V of a non-nullable atomic or a window (of a window of a nullable V, `delta<atomic<V>>`, which is `delta<V>` for a scalar V by TYPE-9), and a type of its own for a nullable, an `atomic<W?>`, a list, a set, a dictionary, a struct and a tuple with a position (`delta<tuple<>>` is `tuple<>`)
- Proposed: a `Type`, or a tuple, collection, nullable or struct that stores one, has no delta (`delta.unsupported_shape`, TYPE-19). Original delta operands are retained until fields resolve, including applications that atomic, result or window normalization erases. Generic function and struct instances project those operands through the existing bounded GEN-7 traversal and reject forbidden substituted payloads. Ordinary struct layouts omit their auxiliary delta layout.
- The `?` of an input that marks omission is no part of its `delta_value`, also where a struct's fields say so. A property of a generic `V?`'s delta is judged again in each instance, which may have no `value` (TYPE-14, GEN-7, #2064). Left: the `delta<V?>` that an instance forms from a written `delta<T?>` (#4197), which keeps the `?`. A property of a struct's own delta for a field `V?` leaves the `?` out too, where V is non-ordinary by a part of it or by a struct's fields (#4106). The hgraph target declines a generic struct whose argument makes a field's `?` such a mark, `Held<atomic<Quote>>` with a field `list<T>?`.
- A `signal` has none (`delta.unsupported_shape`); a `ref` parameter's `delta_value` is not read (`ref.read`, FN-16)
- Each delta that is a type of its own has its properties: a set's `added` and `removed`, a list's `updated`, `removed` and `size_modified`, a dictionary's `updated` and `removed`, a nullable's `value` (`delta<V>?`), an `atomic<W?>`'s `value` (`W?`), a struct's one for each field and `removed` (`set<str>`), but where a field has that name, a tuple's `updated` (a tuple of each position's delta under a `?`) and `removed` (`set<i64>`); none is assigned (`binding.immutable`)
- It is constructed by them, by name, each a value of the property's type; a name that is none and one given twice are rejected (`delta.argument_name`, `delta.duplicate_argument`)
- A constructor whose delta shape depends on a generic operand keeps its symbolic type in the declaration. Each instance checks the constructor against the substituted operand (TYPE-16d, GEN-7).
- A generic graph instance fills inferred types inside a retained `delta<T>` wrapper, derives a property's type from its settled base and fits a constructor's property value (GEN-7, EXPR-5, EXPR-7).
- A delta that is another type the language has, a scalar's, a non-nullable atomic's or a non-nullable window's, has no constructor: each property its constructor names, or the constructor where it names none, is `delta.argument_name`
- A `delta<V>` is a value where a `delta<V?>` is expected, and W where a `delta<atomic<W?>>` is expected, and null is neither (naming `delta<V?>()` or `delta<atomic<W?>>()` in the note)
- A set's, a dictionary's or a list's delta that names one constant entry both as added or updated and as removed is `delta.overlap`, constants read by the one reader (`constant`) as values of the key's type: `-1`, an enum's member however written, `60s` and `1m`, an integer literal as an `f64` key. Two are compared by the language's `==` (`ConstantValue::equals`), as TYPE-16 has it, "and not by their sameness as constants (UNIT-13)": `0.0` and `-0.0` are one key, and two NaNs two
- A constant position of a list's delta that is negative or past a fixed list's bounds is `delta.index_bounds`, and so is a constant `updated` position at or past the size a constant nonnegative `size_modified` of the same delta gives (TYPE-16f); a negative `size_modified` is a count to reduce by, whose new size the compiler does not see. A bound that names a generic value parameter is held in each instance, which reads the body with the parameter's argument in place (GEN-7)
- A set member, dictionary key or list position that a generic value parameter supplies is checked for overlap in each instance (TYPE-16h, GEN-7l).
- A tuple of the type of `updated`, written out or held, is taken where the tuple's delta is expected, with nothing removed: a widening (GEN-5d). A `tuple<A, B>` itself is not (TYPE-16d)
- A constant name in a struct's `removed` that is no field is `member.unknown`, a constant position in a tuple's outside it `delta.index_bounds`, and either beside a value that cannot be null `delta.overlap` (TYPE-16i). One that a generic value parameter gives is judged in each instance (GEN-7)

lowering: partial

- Gives construction and reads the same ordered properties, substituted types and omitted values for collection, tuple, struct, nullable and atomic-nullable deltas (`hgl_lower::types::delta_properties`). A field named `removed` keeps its slot and hides the removal property (TYPE-16i).
- Says which inputs a consumer reads directly, whole value and delta, and which need an endpoint of their own to track projected children and their deltas (`hgl_lower::wire::readers`).
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- Writes scalar, nullable, atomic-nullable (`delta<atomic<W?>>`), whole atomic, tuple, list, set, dictionary and struct deltas
  with the supported properties and temporal adapters.
- In an ordinary generic struct, a field `value: delta<T>` and its optional
  delta property use the same `hglrt::delta_t<T>`. For `i64` this is `i64`
  and for `set<str>` it is the set's change (TYPE-16a, #2489).
- A distinct delta value travels whole on one endpoint (TYPE-16b), including as a struct field or as the payload of a nullable connection. Its own delta is the value it holds.
- Publishing a struct's or a tuple's delta takes the value of each part in `removed`. A name that is no field fails with `value.no_field`, and a position outside the tuple with `value.index_out_of_range` (TYPE-16i). One that is not valid is left as it is (TYPE-16h). What a read of one names is under END-3.
- A list's or a dictionary's delta whose members are atomic, at any depth, holds each member's
  delta whole: V for `atomic<V>`, the optional `delta<atomic<W?>>` for `atomic<W?>` (#1137).
- The delta of a generic struct applied to an atomic holds the atomic's: `delta<Box<atomic<S>>>` has a whole S (`hglrt::applied_t`, #2593).
- Removing an invalid list position preserves the size held by an inner growing list, in publication and trace replay (TYPE-16h.6).
- List delta positions are absolute. Publication fails with `value.index_out_of_range` for a negative position, a position outside a fixed list, or an `updated` position at or past the size given by the same delta's `size_modified` (hgl_spec#341). A fixed-list size change alone fails without a code.
- Left: generic structs with a window in a type argument (TYPE-11, #1831) or a
  nullable substituted into an `atomic<T>` field are declined.
  Trace and publication support depend on TYPE-9.

hgl-rust: partial

- A node publishes a written change of a set or a dictionary of scalars, passes on
  the change of an input, and a trace gives and expects one (`collections`, #4599).
  So it does of a dictionary of structs, tuples or fixed lists, whose entries change by
  their parts (`composite::entries`, #4608).
  Left: reads of its properties, a change that names what a struct lost, and a change of
  a dictionary of anything else.
- The engine dictionary applies disjoint updates and removals and ignores absent removals. It reports whole entry values. Recursive child deltas remain open.
- Count window reads distinguish a null arrival or departure from none. Emitting
  window deltas and propagating them to parents remain open.
