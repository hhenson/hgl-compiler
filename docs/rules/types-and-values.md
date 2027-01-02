# Types and values

`types-and-values.md`

## TYPE-1

analyser: partial

- In an `expect` condition, whole struct keys include the concrete type arguments even when a parameter names an abstract parent (GEN-2, FN-20, tested in `expected_calls.rs`).
- In an `expect` condition, inserting an `any` that holds an unstable type into a set or as a dictionary key fails the evaluation of that line. Later lines can still reject the call (FN-20, tested in `expected_calls.rs`).
- An inferred key that always holds an `f64` rejects at the literal, even when another component is generic (GEN-7).
- Scalar type identities
- Source checking rejects `f64` and types holding `f64` at any depth as set elements or dictionary keys (`key.unstable`, #956). This includes either side of a result, window arrivals and whole atomic payloads in a struct delta (TYPE-16a,c, #3421).
- A widened constructor checks the fields of its concrete type too, including a nested descendant in an optional atomic field (#4477).
- Written entries, dictionary indexes and subscription arguments check for a concrete descendant that holds an `f64` before widening (#3878). A written key type warns when a known unstable descendant can occupy an abstract part. This report and the rejection suggest the parts that the key can go by, `Instrument with key {.id}` (TYPE-25), in a tuple and through a field too. A key with parts is asked only for those. The run-time failure suggests no parts yet (#4408). The written parts that a key can go by stay. For each struct in the key, a search adds at most eight more fields, the nearest first, and leaves out one that no path can lead through, such as a list of the abstract struct. Tests: `types::a_part_with_no_path_onward_gives_way_to_other_fields`, `types::a_suggestion_is_small_where_paths_double_at_each_level`, `types::an_unstable_key_suggests_its_parts`, `types::stable_parts_of_an_abstract_key_accept_an_unstable_struct`.
- A generic field's set element or dictionary key is checked through nested applications, even when another argument is still free (TYPE-14, #3422).
- So is one inside an `atomic` or a window, in a field and in a call's parameter or result (#2195). A set or a dictionary whose key settles only in a graph instance is checked there, inside a tuple and a pack's capture too (GEN-7, #2115). Tests: `types`.
- A constant argument that selects a field's type, the `k` of `Pick<k, i64, f64>`, decides whether a key holds an `f64`, in a struct that passes it on and where the struct's type pack stands before it (GEN-10c, #3428, #3429). Two applications in one key are each checked, with a type parameter still free too. Tests: `types::a_constant_argument_selects_the_type_of_a_key`, `types::each_selected_member_of_a_tuple_key_is_checked`.
- `is_contiguous` is the one member of a `bytes`, a `bool` that is read and never assigned: of a value, a `T?` and a result, by `getattr_` too, and of a connection, where it lifts (TYPE-24, #2824). Tests: `bytes_members`.
- Left: Key, equality and ordering capabilities.

optimiser: done

- Splits a string append's `+` chain into ordered pieces where their reads are independent of the destination and evaluation order is preserved (EXPR-3).
- Plans `+=` of a `bytes` in place, in a `var`, a `state`, a `cache`, a `var` parameter or a part of one, and says which constant expressions may make a `bytes` (TYPE-24, #2824).

hgraph: partial

- Uses distinct C++ representations for bool, i64, f64, Unicode strings and byte
  sequences and the admitted ordinary collection types.
- `bytes` is the runtime library's own type, in one block or several that its copies share: equal, ordered and hashed by its octets, however they are cut (#2823).
- A declared `str` variable appends in place with `+=`, so each piece is copied amortised once as the destination grows. [Agreed TYPE-1 and EXPR-3 text](https://github.com/hhenson/hgl_spec/pull/243).
- `data += piece` of a `bytes` writes to the place where it is. A short piece is copied into its last block, which starts small and grows; a long one shares its blocks; a value taken before is unchanged (EXPR-3, #2824).
- The value of a constant, and each `bytes` it holds, is one block. While its expression is evaluated `is_contiguous` is true, in the functions it calls too (TYPE-24, conditions 3 and 5). See TYPE-24 for `const` arguments (FN-1). Tests include `bytes_in_blocks`, `demo.octets` and `constant_arguments`.
- The full blocks of `+=` are buffers of the run's own pool, and a value shorter than a buffer has memory of its own; a constant's come from no pool (TIME-13, core's CAP-9, #2825).
- Runtime `key_hash` rejects an `any` holding `f64` (statically, including through cyclic `recursive` payloads and set or dictionary deltas, or dynamically through nested `any` and abstract structs) as a set element or dictionary key with `key.unstable` (TYPE-8, #367).
- Whole abstract-struct keys are checked at collection operations, including lookups in empty collections. A concrete field holding an `f64` raises `key.unstable` and names the struct and the field. Subscription keys are checked on each valid publication before membership changes (SVC-42, #3878). [Quote basket example](../../examples/trades-and-quotes/README.md).
- Left: Ordinary types without a C++ representation are reported. Temporal
  `any` and the remaining TYPE-8 work are pending under TYPE-8.

hgl-rust: partial

- Value rules use distinct Unicode text and unsigned octet sequences. Shared
  cases check their length and order.
- The Rust engine distinguishes `bool`, `i64`, `f64` and UTF-8 `str`; written node inputs, settings and results use the first three. Its key metadata excludes `f64` even through nested parts.
- Engine storage and key operations for `bytes`, dynamic key checks and in-place append for both text and bytes remain open.

## TYPE-2

lexer: done

- Literal dates keep years 1 to 9999; literal durations fit signed 64-bit microseconds

analyser: partial

- Each temporal scalar a type of its own
- A temporal constant is the value it denotes: two `datetime`s are one where they are one UTC instant (UNIT-13: "`@2026-09-03T09:30Z` and `@2026-09-03T10:30+01:00`, one instant"), and two `zoned_datetime`s where they are one instant in one zone ("zone aliases are distinct names"); a `zoned_time` is its parts. A `zoned_datetime` written without its offset has no value here (LEX-12)
- Left: The cold reader can leave a date computed through a call unevaluated.
  Calendar arithmetic checks its result's domain when it executes (#240).
- The six types with date or clock properties have those of their row of the table and no other member, each an `i64`: of a value, a part, a `T?` and a result, by `getattr_` too, and of a connection, where it lifts (#2499). One of a constant is a constant: of a `datetime` in UTC, of a `zoned_datetime` on its own clock. None is known of one written without its offset (LEX-12). Tests: `date_parts`.

hgraph: partial

- Writes temporal scalar domains as distinct SDK value types, including civil time and
  zoned values, with provider-backed zone lookup. A supplied `timezone` or
  `zoned_time` connection replays and records as the value it is (#957).
- A date or clock property is `hglrt::year_of` and its like (`temporal.h`, #2499). Tests: `date_parts`, `demo.date_parts`.
- A `zoned_datetime`'s text keeps non-zero offset seconds (`-04:56:02`) and writes
  whole-minute offsets as `±HH:MM` (#2563).
- The runtime natives `zoned_at` and `zoned_from_local` fail with `numeric.out_of_range` where
  the result's UTC instant or wall clock is outside the years 1 to 9999. The pinned core does
  not declare them yet (hgl_core#1046). Tests: both ends of the range, in
  `runtime/hgraph/tests/temporal_tests.cpp`.
- Left: Unsupported
  literal forms and types are reported.

hgl-rust: partial

- The Rust engine checks date, time, datetime, civil datetime and duration layouts against their scalar domains. Zoned values remain open.
- The same datetime range applies to clock estimates and dated wall-clock
  wakes (CAP-3, CAP-4, CAP-8).

## TYPE-3

analyser: partial

- A child given for a generic value parameter of its parent's type is a value of the parent in the instance, its `expect` lines included, and keeps its own fields (GEN-13, FN-20, `expected_calls`, `emit/expectations`, SDK `demo.struct_arguments`, #5750).
- The constant reader takes a child struct, written out or named, where its abstract parent is expected: in a field, a list element and a generic argument (UNIT-13, GEN-8, `constant_comparisons`, #5275).
- Nominal identity by declaration and complete generic arguments, a value argument by its value (UNIT-13): `Scaled<1>` is `Scaled<1.00>`, and `Scaled<-0.0>` is not `Scaled<0.0>`; a parent is an abstract struct, listed once
- Abstract constructors reject in value functions, graph composition and node hooks.
- A nullable struct inside an atomic connection can widen to its nullable parent (TYPE-14, `dispatch`).
- An `atomic<...>` of a struct is taken where an `atomic<...>` of an abstract struct it inherits from is expected; a candidate for the exact atomic, or a lifted one for the struct itself, outranks one for its parent, and nothing else inside a payload widens (GEN-5, #2375). A `?` that marks omission, on the argument or a parameter, is no part of that comparison (TYPE-14, #2532).

lowering: partial

- Identifies declared abstract structs even without known descendants (TYPE-3, GEN-39f, tests in `tests/lower/types.rs`) and gives a struct's field by member for a value of its type (`hgl_lower::types::inherited`, `field_of`).
- Lowers a connection of `atomic<Child>` given where `atomic<Parent>` is expected as a `Wired::View` converting each whole publication (#2778).
- The same view converts an `atomic<Child?>` connection to `atomic<Parent?>`, a null staying one (TYPE-14, #5275, SDK `demo.atomic_abstract`).
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- Uses nominal C++ struct types and abstract bases, generating a template for supported
  generic arguments, a type pack among them, written last (`template <class... Ts_>`, #1689).
  A struct with a pack is a parent and has parents, and passes its pack on inside a
  parent's own pack (GEN-10).
- An abstract field whose name matches its type can be constructed and read through
  a concrete subtype.
- Writes `atomic<Shape>` (alone, as `atomic<Shape?>`, in a dictionary or list, and as
  a field of an atomic struct `atomic<Box>`). HGraph's nominal bundles record
  the nearest parents with schemas. A whole value retains its concrete type and fields
  through an upcast, even when the concrete type changes on the next tick (#3854).
  A null field can require a generic leaf before any constructor runs.
  Registration follows substituted fields. The analyser infers leaf arguments
  from the parent and checks pack bounds, repeated captures, sizes and requirements.
  Where the parent is reached through the fields of imported structs, the header of the
  module that uses them registers the leaf, for its tests and for an application (#5579).
  Tests: `whole_forms::a_leaf_behind_modules_of_types_is_registered_where_it_is_linked`,
  `demo.parent_nodes`.
- Writes a plain (non-atomic) abstract struct as a connection of the fields it declares,
  and takes a concrete child for it (TIME-9a). A child with a nullable struct or tuple
  field, its own or a parent's, is one too: its separate bundle names its parents
  (`hglrt::parted`, #5343, #5464). Tests: `fixtures/struct_connections`, `given.nullable_fields`.
- Left: Reports self-containing structs (TYPE-6), unsupported fields or bases, and
  template applications that lose window identity or would duplicate nullability.
  An argument that holds an atomic is declined where the struct has the parameter
  in a `delta<T>` field, or a list or a dictionary of a struct of it that holds
  itself (TYPE-6), and an atomic argument where it has a field of `T?` (#2593).
  Value parameters outside the supported constant kinds are not emitted, nor is a
  second pack of a struct, or one that fields name other than as a tuple's position,
  a whole argument list or a constant index (GEN-10, GEN-17).

hgl-rust: partial

- The Rust engine identifies concrete struct layouts by qualified declaration, version and ordered fields. Emission of generic instances and inheritance remain open.

## TYPE-4

analyser: partial

- TYPE-4, GEN-17: parent field agreements use the expanded arguments even through a wrapper or generic call (#4148).
- A field's type, and so its optionality, agrees between a struct and its parents, and between parents; `name = value` overrides a parent's field; one member to a name; a default of null only on an optional field
- A default is read as a value of what its field's type publishes: the field's type, an `atomic<...>` of a composite's whole payload (TYPE-9) or a window's arrival, or the delta of one for a window of nullable values (TYPE-11, TIME-7); `name = value` as one of the parent's field (`type.mismatch`). It is kept for the stages after, `Module::defaults`; each field a struct has says which default a construction takes
- Reading a composite `atomic<V>` or `atomic<V>?` field of an ordinary struct value yields its payload (`V` or `V?`), while a temporal connection and hook endpoint operations keep the field's `atomic<...>` boundary (TYPE-9, TIME-9).
- A generic struct's default that a construction leaves to stand is checked as its field's type in that application, and one that does not fit rejects at the construction (GEN-13).

## TYPE-5

analyser: partial

- Constructors in value functions, graph composition and node hooks name the
  supplied fields. A graph also rejects a positional constructor argument.
- Constructors and keyed literals take an ordinary value of `V` for a field of `atomic<V>` (and `null` for `atomic<W?>` or `atomic<V>?`), in value code, hooks and graphs (TYPE-4, TYPE-6, TYPE-9, FN-3). A non-optional `atomic<V>` field rejects `null` (TYPE-14), and in a graph a structural connection given to an `atomic<...>` field rejects with `type.mismatch` (EXPR-5).
- A known concrete struct type admits a nonempty keyed literal with bare field names, including reserved words (LEX-9). Required fields, defaults and source evaluation order follow the named constructor. Field names alone cannot select a schema.
- Constant evaluation uses the supplied values for reserved-word field labels in keyed literals, including in constant generic arguments (GEN-8c).
- A comparison's other whole operand supplies a keyed literal's struct when every admitted candidate that determines its place agrees. A candidate whose place still contains an unbound generic supplies no schema, including under core's OPS-12 defaults; a differing concrete struct still leaves the literal untyped (EXPR-10).
- Once an inferred graph construction has concrete field types, its implied enum members, empty collections and null literals use those types, including in block tails (GEN-2, CTRL-10, TYPE-7, TYPE-14, EXPR-9).
- A connection of `signal` or `signal?` given to a field of `T` or `T?` whose parameter it would decide, `Box(value: tick)`, rejects at that connection with `signal.position` (TYPE-12), in a keyed literal too; the parameter is then not known, and no other field is judged against it. Where the written generic arguments, the expected type or an earlier field decide the parameter, the signal is `type.mismatch` (EXPR-5). From hgl_spec#359, ahead of the pin. An instance that binds the parameter to `signal` rejects at the call that makes it (GEN-7, I11).

hgraph: partial

- Constructs concrete structs by name and in argument order, using inherited defaults
  and implicit nulls.
- A written null leaves an `atomic<V>?` or a window field with no value, as
  omission does, and a connected null of an `atomic<W?>?` is a value
  (`hglrt::omitted_value`, #2871). This includes fields declared on a generic
  struct and fields inherited from a generic parent. Fixture `demo.omitted_fields`.
  Without the outer mark, `levels: atomic<list<i64>?>` is still optional (TYPE-4):
  omission leaves it `null` as a value and invalid in a graph, while a written or
  connected `null` publishes a value in both forms. Fixture `demo.nullable_atomics`.
- Writes omitted field defaults in their defining scope, including statement blocks
  and defaults whose type is supplied by a generic struct application.
- A one-field aggregate receives its written argument or default as a field
  even when TYPE-9 erases a nested atomic argument to the aggregate's own C++
  type (TYPE-3, TYPE-4, TYPE-8, #3293).
- Recursive omission is diagnosed in source as `default.cycle` (UNIT-8).
- A constructor given a connection in a graph is a structural port of its fields,
  at any depth, and makes no node (`hglrt::made`, #1225). A field is the
  connection, or the constant of the ordinary value, `null` among them, that it
  is given. One left out is its default's constant, or a child that is never
  valid, where the default is null once evaluated too (`hglrt::left_out`). A connection of another type that the field takes (ERR-15) is adapted
  to it before the port is made (#1328).
- Left: Reports defaults whose specialization cannot be emitted (#2871), and a
  constructor whose struct has no temporal form here (TYPE-9). Cold evaluation
  of failures is tracked separately (#240).

hgl-rust: partial

- A struct that value code can hold as a whole is written there, though no connection of it
  is: one with a list, a nullable or a window field, the window as a list (TYPE-11). A
  connection of it is reported where it stands. A struct is reported at its declaration
  only where both checks fail: value code cannot hold it as a whole, and a connection of it
  cannot be written. An abstract struct with a list field fails both; one of scalars alone
  has a connection, and so has one of scalars past the size limits of a value (#5367).
  Tested in `every_other_struct_form_is_named` and `a_struct_is_held_as_a_whole`.
- A node puts a struct, a tuple or a fixed list together with every part
  written, and each part of the result is a connection of its own (#4543).
  The engine indexes fixed-list positions by the number of leaves per element
  when linking a result or following a dictionary field (#4825).
- Value code puts together and reads a struct or a tuple of any ordinary values, a
  generic struct too, and a node gives one that a function made (#4683).
- A field of a struct and a position of a tuple, in a local, can be assigned (#5199).
- A connection of a struct can be of a generic one, with its arguments in its identity, and
  have a field that is an enum, a nullable of a scalar or an enum, a tuple or a fixed
  list. A tuple or a list can hold structs. An optional field that a trace leaves
  out is null. The change of such a field in a record is that of the nullable (#5302).
- A construction in value code can leave a field out: it has its default, lowered in a scope
  of its own, or null, after the written fields (`hgl_lower::code::Omitted`, #5306). Supplied
  positions are marked in one pass, so a complete construction does no quadratic search for
  omissions (#6032). A call
  that gives a fixed list supplies a field default, with its ordinary value converted to the
  engine's rows, also where lists lie in lists or tuples. One outermost field default can take at most 1024 written-out defaults,
  including itself and every expansion of a nested default; siblings count too.
- Left: a default that can raise a failure in a function that gives a `result` (ERR-5), and
  in a connection an abstract struct in a tuple or a list, and a field that is a nullable struct, a list that grows,
  a set, a dictionary or a window.

## TYPE-6

analyser: done

- Cycle and growth checks follow the pack entries that can reach the selected index. Repeated expansions share one length (GEN-10d). A selected nullable field can end recursion inside `atomic` (TYPE-6). Pack arguments also undergo key, extent and arity checks (TYPE-1, TYPE-10, TYPE-11, GEN-10c, #4148).
- No struct inherits from itself; a struct holds itself only through a field that is optional, `Node?`, `atomic<Node?>` or `atomic<Node>?`, or that holds it only as elements of a collection that may be empty; the field's default is `null` or the empty collection, and the structs below keep a null one; the field passes each generic parameter on whole, type and constant arguments alike (`Link<N>`, not `Link<N + 1>`); an abstract-typed field holds each descendant
- A collection on the path is inside an `atomic<...>`, or is an unsized list or a dictionary whose elements are each an `atomic<...>`: `dict<str, atomic<Folder>>`.
- The recursive-default diagnostic names the field's EXPR-9 empty literal: `[]` for lists, `{,}` for sets and `{:}` for dictionaries. Tested in `analyser_declarations` (#4620).
- A recursive field names a struct of another module, by which it holds its own, inside an `atomic<...>` at every place. Such a field makes no field of another module recursive: each module's fields are judged without those of the others.

lowering: partial

- Follows the struct declarations named by field types, including generic
  arguments, to detect a path back to the starting declaration
  (`hgl_lower::types::holds_itself`).
- The walk stops at windows and omits descendants of abstract field types.
  The analyser checks those descendants. See hgraph below for layout limits.

hgraph: partial

- Emits abstract parent values and accesses inherited fields through the concrete
  struct's generated implementation.
- Writes a nullable recursive field that terminates in a null default: the
  payload is `hglrt::recursive<T>`, an indirect value that names the struct
  without needing it complete and copies, compares, hashes and writes as the
  optional it stands for. Its name in a generic application is `T?`.
  The library still names the struct (`hglrt::type_named`) and its
  nullable form (`hglrt::nullable_of`, used by result reads under ERR-15).
- Writes ordinary values even when a cycle prevents writing a delta
  (TYPE-16). For example, `struct Link { tail: Link? = null }` would need
  its own delta as a property. Neither `Link` nor a struct that requires
  its delta, such as `struct Holder { link: Link }`, gets a delta or
  temporal bundle. This also applies through a generic field such as
  `Box<Link>` when `Box<T>` stores a `T`. An ordinary field declared
  as `delta<Link>?` itself requires the missing delta and is reported.
  A result publishes whole, and set elements and dictionary keys need
  only values, so these uses of `Link` preserve the holder's delta.
- Holds a dictionary or a list that leads back to its own struct, such as
  `parts` of `struct Group: Shape { parts: dict<str, atomic<Shape>> = {:} }`, as
  one opaque value in the struct's nominal bundle. hgraph 0.9.41 cannot realize
  such a map, and then builds no graph that holds a `Shape`, nor read the
  elements of such a list (#4561). `atomic<Group>` and
  `atomic<Shape>` carry the struct whole. A plain `Group` connection is
  reported. Fixture `given.own_kind`.
- Writes an `atomic<Node?>`, an `atomic<Node>?` and an `atomic<list<Node>>` field
  of `Node`, the list as a `std::vector` of the incomplete struct. As a
  connection each is one endpoint of the whole value. A standalone struct's
  `atomic<Node>?` uses opaque storage for the link in the bundle and on the
  wire. Its trace leaves an omitted link invalid. An external dictionary
  of `atomic<Node>` reads and publishes each whole node as its entry and
  entry delta. An atomic tuple takes a position `Link?` (#1357). Another struct
  takes an `atomic<Node>?` or an `atomic<Node?>?` field of such a `Node`.
  Fixture `demo.recursive_atomics`.
- A generic `Tree<T>` holds `children: atomic<list<Tree<T>>> = []` as one
  endpoint. A trace carries a leaf with its default empty list and a parent
  with a child through the same connection. Fixture `demo.atomic_lists`.
- A generic `Node<T>` holds `next: atomic<Node<T>?> = null` indirectly.
  Its trace carries the default null or the whole next node without
  expanding the schema again. Fixture `demo.nullable_atomics`.
- Left: Reports uses of the missing delta or bundle, omitted recursive
  links such as `atomic<Node<T>>?` in generic layouts, and layouts that
  need the struct complete, such as `atomic<dict<str, Node>>` and
  `atomic<list<tuple<i64, Node>>>` fields of `Node` (#1357). A generic struct whose field is
  written `T?`, applied to a recursive struct, is reported as that
  application: its template writes the field as an optional of it, where
  the application's is the indirect value.

## TYPE-7

parser: done

- `.member` read as an expression where an operand is due

analyser: done

- Numbering starts at zero or the written number. No two members share a number. A non-integer, including `null`, a bare member or an ill-typed operation, gets `enum.value`. A failed evaluation gets `constant.failure` (ERR-9). An unnumbered member after the largest `i64` gets `enum.overflow`.
- A named Core zero policy participates in numbering, including implicit successors, duplicates and overflow (NUM-12). After call selection the analyser checks deferred numbers for invalid operands, unknown options, non-integer results and evaluation failures (OPS-1, ERR-9).
- The constant reader checks the operand of `!` (EXPR-6). Integer `//` and `%` fold with `.fail` or `ZeroPolicy.fail` as with the default policy. A floating-only policy gives `operator.no_candidate` at the symbol (NUM-12). Only an operator can await operator selection. A set literal gets `enum.value`.
- A member is of its enum, and `.member` is given its enum by the type its place expects
- A call of the enum's name constructs a member from an `i64` or a `str`, one argument by position; a constant that is no member's number or name is `member.unknown`
- An ordinary nullable or result argument reads its payload (ERR-12, ERR-15). Wrapped connections require an adaptor.
- A construction from a constant that names a member, including a present nullable number or name, is read as that member: a `switch` label, a `const` argument and a generic value argument take it as they take `Side.buy`
- Core's `convert` candidates select explicit conversions to a member's name or number and from its number (OPS-4, OPS-7).

lowering: done

- In a graph a constructor given a connection is a lifted value function of the number or the name (`wire::written`, FN-6) (#1584).

hgraph: done

- Emits enum members and constructs members from names or numbers. Supplies enum
  payload, constant and trace forms.
- Names the runtime library's enum only for one that core exports and the library declares for it.
  An enum of a program, or one private to core or to its tests, is written as its own, whatever its name (#5341).
- Supplies the enum's source names and numbers to Core's conversion natives.
- Writes scalar and nullable ports for empty enums. In a lifted conversion
  a number gives an Err in a checked result, raises `convert.invalid` with
  `invalid: .fail`, or gives null in a nullable result (OPS-7, proposed).
- A dynamic constructor whose number or name is no member's fails with
  `enum.no_member`.

hgl-rust: partial

- A member is its place and its name, on a connection and in value code. A node takes, keeps and
  gives one, a branch gives one, and a test's trace and record have one (#5200).
- A member is a part of a struct, a tuple or a fixed list on a connection too (#5302).
- A member converts from and to its number, and to its name, in value code and lifted
  (OPS-6, OPS-7). A lifted function takes a member as a setting.
- A construction from a number or a name is written in value code, and fails with
  `enum.no_member` (#5306). Only the `CmpResult` declared in core uses the comparison's Rust
  enum; a user's enum of that name uses the ordinary member representation.
- Left: a member as a key, and as a `const` argument of a node or a
  graph.

## TYPE-8

analyser: partial

- When looking up, counting or iterating entries in an `expect` condition, the reader compares boxed keys by payload type and contents, including boxes inside a struct. Projected keys still wait for the run (FN-20, TYPE-25, tested in `expected_calls.rs`).
- Equality in an `expect` line and native value constraints distinguishes boxed integers from boxed floats, including generic values. A required generic `any` retains a nullable payload’s type even when it holds null. At an `any?` parameter a null optional argument leaves the box absent (FN-20, NATIVE-2, #4477).
- A box widens no further to a concrete value (EXPR-5). A place expecting
  `any` reads `any?` with `NullRead`, including the result of an `if` with
  no `else` (CTRL-10, ERR-12). A different nullable such as `i64?` widens
  whole to `any` (GEN-5k). A written `null` needs a nullable place (TYPE-14).
- A box has a known type for iteration, result tests and error propagation
  (CTRL-12, ERR-3, ERR-5). Constant arguments cannot narrow a box. Reading
  an absent `any?` into a required box fails at the constant declaration,
  default or generic argument that reads it (UNIT-13, UNIT-8, GEN-8).
  Constant arithmetic and ordering cannot use a box's numeric payload.
  Constant equality distinguishes absence from a boxed typed null and
  compares contained types, as do duplicate key checks (EXPR-9). A box that
  a value function computes keeps its contained type through parameters,
  `let`s and results. A choice of boxes with different contained types that
  waits for an instance has no known comparison (GEN-8).
  An arm that always fails contributes no contained type. Only an instance
  that selects it reports the failure (CTRL-10, GEN-7l, ERR-9).
  List and tuple entries retain their boxes across projection. Dictionary
  lookups keep the fitted key, including its boxed type (EXPR-7).
  Generic constant arguments include the contained type in instance
  identity and reconstruct that type when read (GEN-5k, GEN-8).
  Lifting a present box to `any?` and reading it back preserves its
  instance identity, including when the box holds a nullable value.
  A call's field or entry keeps its declared nullability and box type
  through list and tuple conversions. Only a lift from a nullable source can yield
  an absent box (TYPE-14).
  Deferred comparisons keep each operand's required or optional read,
  including a call's fields and entries. Forwarding an absent optional
  box through a required parameter still raises `value.null` when read,
  even after forwarding to another optional parameter (ERR-12).
  Generic boxing waits for atomic and delta types to settle (GEN-7).
- A box is no `switch` selector, also where only an instance gives the
  selector its type and a `default` leaves no value out (CTRL-12, GEN-7).
  `delta<any>` is `any` and has no constructor (TYPE-16d). A box is refused
  where a concrete configuration, a packed `bool` or a bound of a run is
  expected (EXPR-5, RUN-6, #2082).
- Left: typing of `any` (`any? == any?`, `any? == any`,
  `list<any> == list<any>`, rejecting
  `any == null` and non-callable operations), and empty-box syntax and
  semantics (no spec form yet).

hgraph: partial

- Value-code `any` maps to `hglrt::any` (deep-copied owned value with its exact
  contained HGL type; signed C++ integer literals normalize to `i64`;
  `std::vector<bool>` bit proxies normalize to `bool`; equality across
  contained types is false; empty and populated boxes remain distinct; `any`
  excludes `null`, `std::optional` and `any` from its converting constructor
  so `any?` keeps `null`, empty and populated distinct) and `any?` maps to
  `std::optional<hglrt::any>`.
- Value-code `==` and `!=` where an operand is `any` (and neither is `null` or
  nullable) evaluate operands in source order (EXPR-2) and box the non-`any`
  operand as `hglrt::any`. `may_fail` treats non-empty set/dictionary literals
  whose keys may hold `any` as fallible so `key.unstable` preserves EXPR-2
  order.
- Boxed list deltas retain window bounds for equality and hashing, including
  inside lists and when a present nullable payload widens to `any?`. An
  omitted minimum equals the maximum (TYPE-11, TYPE-14, TYPE-16b).
- A whole nullable boxed as `any` keeps its exact nullable type. At an
  `any?` place a nullable widens its payload and preserves absence, including
  a recursive field. A value can publish as `delta<any?>` or
  `delta<any?>?` in one conversion (TYPE-14, TYPE-16g.3).
- A recursive nullable has the same representation in a box and in an
  atomic delta's `value` (TYPE-6, TYPE-16). An inherited named nullable
  constant keeps its type when boxed. A required `any` cannot inherit a
  literal `null` (GEN-6g, UNIT-8). Tests include `audit.boxed_places`.
- `key_hash` rejects an `any` holding `f64` (statically, including through
  cyclic `recursive` payloads, or dynamically) as a set element or dictionary
  key with `key.unstable` (TYPE-1). Missing equality or hash capabilities
  inside `any` (checked recursively across container and struct parts) fail
  only when the operation is requested instead of failing to compile.
  Equality of sets, dictionaries and their deltas requires hashable keys.
- Boxed struct text checks the values it renders across recursive fields
  (TYPE-3, TYPE-6). A generic argument used only in the name needs its
  type name alone. A struct or delta that names `result<T, E>` uses fallback
  text if either argument lacks a name. Tuples, collections, nullables and
  results check only the values they render, so a C++ void success prints
  as `ok()` both alone and inside a tuple (ERR-2).
- `any::get_if<T>` strips top-level cv-qualifiers before matching and casting.
- `value_form<type_value>` supplies `Type`'s name, hash and text (TYPE-18) so
  boxed `Type` values work with `any::text()`.
- `by_value` excludes `any`; `configuration::direct` excludes `any`;
  `nodes::holds_f64` treats `any` as potentially holding `f64`.
- Lists and tuples of abstract structs can be boxed when core compares the
  held values. Typed comparisons still call core's comparison (OPS-14, #5123).
- Boxing refuses a value when its type or a part selects a program's
  `eq_` or `compare_`, or equality selection fails. This includes collection
  keys, concrete descendants of an abstract struct, hoisted branch results
  and configuration arguments. Each test, application, project declaration
  and explicit instantiation checks boxes with the concrete leaves in its
  own body and the selected definitions it reaches. An imported instance
  uses the requesting application’s visible types and equality candidates
  (GEN-8, UNIT-14). Private leaf types, arguments and applications count
  only where visible. Distinct applications
  of the same abstract parent are expanded along a path until a type repeats
  or the compiler refuses excessive growth (GEN-13d, OPS-2, TST-1, UNIT-14,
  #2083, #4393).
- An ordered fold captures a box as configuration (FN-14, RED-5), and an
  entry's `any` boxes a `run_config` field whole (RUN-6). An eval or an
  application that needs a temporal box is refused by its type's name (#2082).
  Tests include `audit.boxed_captures`.
- Left: dispatch to custom `eq_` inside boxed values, `format` of `any`, and temporal
  `any` / `any?` / `atomic<any>` / `rolling_window<any>` / keyed `any`.

## TYPE-9

analyser: partial

- An atomic payload is an ordinary value type
- A node publishes a V to a result of `atomic<V>`
- `atomic<S>` of a non-composite S is S, where the type is written and where a generic parameter is replaced, and an `atomic<T>` given a value of such a type says what `T` is; a nullable is composite where its V is (`atomic<i64?>` normalizes to `i64?`, and `atomic<list<i64>?>` is kept). A raw `atomic(delta(window))` has the same identity and spelling as the form the constructors give, including `i64` for an `i64` window (TYPE-16, TYPE-18, #6032).
- A graph instance fills inferred types inside a retained `atomic<V>` wrapper and normalizes a field from its settled payload (GEN-7, EXPR-7).
- A field of an `atomic<S>` struct is an atomic of the field's type
- A null guard on an immutable graph binding of `atomic<T?>` preserves the atomic boundary for a composite T. A lifted helper receives the held T (ERR-12, FN-12, #3815).
- In a hook an atomic input's payload is its V
- A value read whole in a hook, a loop's item and an ordinary struct's field hold each atomic inside them, at any depth, as its V, and each window as its `list<V>` (TYPE-11, TYPE-12, ERR-14): `v["a"]` after `var v = d`, for a `dict<str, atomic<Order>>`, is an `Order`. A child read as an endpoint keeps its temporal type
- Outside a graph, a place whose type holds an atomic takes the V: a result, a field, an annotated local. A window there takes no list (TIME-7): only a `return`, or an assignment to `out` or a place in it, passes on an input that holds one (#2528)
- A constructor in an eval trace cell takes ordinary values for fields that hold atomics, including literal and bound dictionaries and lists (TST-5, #3838, analyser `evals` tests). Explicit generic arguments and annotated locals in the cell use the same ordinary types (#4139).
- The hgraph target reads and assigns a struct's `atomic<S>` field as one endpoint of the whole S, and a part of it, `d.order.q`, as a member of the value read, through a `let` of the field or of a dictionary's entry too (TIME-1, TIME-7)
- Left: the hgraph target writes no assignment to a part of an atomic field of `out`, `out.order.q = x`, and no atomic position in a tuple field of a struct
- A generic struct so read or written has its type arguments the same way: a `Box<atomic<Order>>` is a `Box<Order>`. The reading stops at the argument of a `delta`, so a struct with a `delta<T>` field keeps the argument it has for T; its fields are read as values
- A standalone tuple can hold an atomic struct position. Its child schema supplies the whole struct as its delta, and lifting reads the position as the struct (FN-12, TYPE-16).
- A lifted value helper's parameter that takes the complete ordinary V of an
  `atomic<V>` takes the atomic's payload read whole, one invocation per
  publication (FN-12, #962); in value code an atomic value is its payload.

lowering: partial

- A struct field or a tuple position of a connection is a child step (`hgl_lower::wire::children`).
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- A held schema names each applied parent once across shared inheritance paths (TYPE-3, TYPE-4, `shared_held_parents_have_bounded_output`, #4829).
- A nullable struct field projected from an atomic struct publishes an atomic optional. A null guard projects the present payload as one whole struct endpoint (ERR-12, #3826).
- An atomic struct's bundle holds a nullable service ID as an optional of its scalar schema. The native channel fixture checks both present and null fields (CSVC-6, TYPE-14, SVC-30, #2867).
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
- Writes a fixed or growing list of a nullable struct or tuple, `list<Quote?>`, each
  position with its own null mark and the children of its struct or tuple
  (TYPE-14, TIME-9, #1604). Fixture `demo.nullable_list_rows`. Left: a list of a
  nullable list, set or dictionary, and a dictionary whose value is a nullable
  with parts.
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
  in the same program (#2593), and so does a tuple field,
  `part: tuple<i64, Box<atomic<S>>>`, held as hgraph's `Tuple`, from which
  `projected_bundle` makes the held form (#2732). Fixture `demo.held_tuples`.
  Left: such a tuple field of a generic struct or of one with a generic parent,
  whose template cannot tell the atomic argument.
- Holds an `atomic<S?>` field of a struct with no parent, child or generic
  parameter as one value of the optional (`hglrt::whole_value`), so that struct is
  a connection too (#4542). `S` may be a leaf that only its abstract parent holds.
  An atomic collection or tuple field is held so too. Fields declared as
  `atomic<V>?` or optional windows keep their child form in generic and
  inherited bundles too (#2871). A declared `atomic<list<T>>` also holds
  the whole list without an outer `?` in both forms. Fixture `demo.atomic_lists`.
  A nullable list and a nullable recursive link also use one whole
  endpoint (`demo.nullable_atomics`).
  Left: atomic set, dictionary, tuple or other nullable fields without
  the outer mark on generic or inherited structs.
- Takes a type argument with a list of tuples in it where each field that uses it
  is a window, which holds each sample whole (TYPE-11, #4607). Fixture
  `demo.window_elements`.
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
  its nominal bundle: as hgraph's `Optional` of the struct's schema in an atomic
  whole, and as a child of the field's own form in a connection (#1605). Such a
  struct is an atomic struct's whole value, `atomic<Book>` (#1894), a
  struct connection, an eval's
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
- Writes a struct with a nullable tuple field, `cells: tuple<i64, str>?`, in two forms
  (TYPE-14, #5464). In a plain connection the field is a null mark beside an endpoint for
  each of the tuple's positions. An `atomic<S>` is one endpoint of the whole struct, whose
  value holds the tuple or nothing. Tests: `nullable_structs`, `given.nullable_fields`,
  `examples.pricing`.
- Writes nominal bundle schemas for generic structs with both a generic value and a type
  pack (`pack_arg_slot` in `hglrt::nominal_struct_name`, GEN-10, GEN-17), names atomic
  collection type arguments in `BundleArguments`, and uses `hglrt::parted` for temporal
  connections whose generic parameter supplies an atomic collection field (`Own<atomic<list<i64>>>?`,
  `Given<atomic<list<i64>>>?`, #5956, #5988, #6026). Tests: `struct_templates`, `struct_names`,
  `sheet.instants`, `examples.generic_stats`.
- Left: Reports plain connections of structs with a nullable tuple field that TYPE-14 does
  not write alone, structs with unsupported generic value
  argument kinds (such as `str`, a struct or non-finite `f64`), a tuple field with an
  atomic position, a tuple as a
  bundled list's element, or as that of a window inside a field's tuple, list or
  dictionary (a field that is the window holds it whole, TYPE-11),
  bundles with unsupported field or type argument schemas, atomic positions
  in tuple fields of structs, a nullable set,
  dictionary or list inside another value, crossing an interface, or
  holding a window or an atomic, nullable
  struct or tuple connections other than a bundled struct whose fields (at any depth)
  are scalars, enums, optional scalars or enums, nested structs, atomic
  structs or atomic lists, and a tuple (including `tuple<>` and nested empty tuple positions)
  whose positions (at any depth) are scalars other than `timezone`,
  `zoned_time` and `any`, enums, optional scalars or enums, such bundled
  structs, or tuples of these (TYPE-14, #965, #1234, #1777, #2994, #5956); a
  nullable tuple with a collection or an atomic position is reported, and so is
  a key that is a set, a dictionary, a
  fixed list or a nullable, or a tuple or list of one. The family dispatch
  reports unsupported schemas, reads, writes, deltas, constants and traces.

hgl-rust: partial

- An `atomic` struct or tuple is one value: an input and a result of a node, and a
  trace. A graph reads a part of it at each publication (#4543).
- An `atomic` of a struct, a tuple or a fixed list that holds a list that grows, a set or a
  dictionary is one too, in the form of value code, and so is one of a list that grows. A
  graph reads a list in it, and an element of a list at a literal index. A test gives one and
  records it, in any order of a set or a dictionary in it (#5302).
- A nullable struct has a leaf for its null beside its parts (`composite::nullable`), and a
  nullable set, dictionary or growing list of scalars is that collection with a mark
  (`collections::nullable`). A node takes, tests, reads and gives one, a branch gives one, and a
  trace and a record have one (`nullables.hgl`, #5215).
- A field of a struct, a position of a tuple and an entry of a dictionary can be a window of
  scalars, of enums or of the nullables of those, by count or by duration. It is a connection of
  its own, and lies in place in the result of a node (`composite::rolled`, #5316).
- Left: an `atomic` of any other type; of one that holds itself (TYPE-6); in a graph, a part
  of an `atomic` that is a set or a dictionary, and an index that is no literal; the
  nullable of a tuple, a fixed list or a dictionary of composites; and of any nullable
  composite a child or a test in a graph, a lifted call over it, its `delta_value`, a
  `delta<V?>` that a node writes, a write of a part, and one that a source gives.

## TYPE-10

analyser: partial

- A fixed size belongs to the list type. A delta cannot change it (TYPE-16e).
- Named collections of structs retain each list length for fixed-size checks, including nested rows of different lengths. Shared rows are checked once per expected type position (UNIT-13, `constant_values`, `shared_rows_are_checked_once_per_expected_position`).
- A present nullable named list checks its actual length at each fixed list dimension, including rows held by name. Null still fits a nullable list (TYPE-14, `constant_values`, `generic_arguments`, #5058).
- A comprehension over a struct connection has fixed size at the declaration. The instance supplies the field count. An unsized result rejects at the declaration (EXPR-17, GEN-7, #4359).
- An input whose type settles in a graph instance keeps its fixed size at a declared, written or expected unsized list parameter. Two branches of a conditional argument still need one size (CTRL-13). The exception stops at the parameter itself. An earlier argument, including a callback result, fixes the inferred size (GEN-2b, GEN-7, #3115).
- A list's extent is a value operand in its slot, `unbounded` included; an omitted extent has no edge, and a missing one is an empty gap in its slot (`values::sizes` skips both). A window's missing maximum leaves its minimum in its own slot.
- A value function computing a generic argument checks the size inside a struct type. A parameter of `Box<list<i64, unbounded>>` takes `Box<list<i64>>` and rejects `Box<list<i64, 2>>` (TYPE-10, GEN-8c, GEN-13). See `constant_parts::a_computed_call_keeps_a_boxed_list_size`.
- `list<T>` and `list<T, unbounded>` share one type, instance identity and API documentation type name. Fixed sizes are nonnegative counts and participate in list identity. Tuples have positional identity.
- A size is read by the one reader (`constant`) as an `i64`: a constant of a module, a field or an entry of one (FN-1), and a constant expression of those, is its value (UNIT-13); a list constant of another length than its place's size is of another type. A generic value parameter declared with no type is an `i64` in a size, so `N * 2` is one size wherever it is written
- A list written out in a call gives the size `N` of a parameter's `list<T, N>` the number of its entries, at any depth of lists and tuples written out, for a function, a struct and an operator's candidate alike (`values::inference::counted`, EXPR-9, GEN-2). A list by name, of type `list<T>`, gives none
- A list size that reads the name of a graph range over constant bounds is resolved in each pass (CTRL-16, `Typer::pass_size`, #3961). A negative count, a size of another kind or one that reads a connection is `list.size`, and one whose evaluation fails is `constant.failure`, each at the size (#5757). Where a bound names a generic value parameter, each instance has the passes. Tests: `range_passes`. Left: a loop with no constant passes, in value code, a test's statements among it, or past the pass limit, gives no size (`list.size`).
- A size a generic value parameter gives is held where the parameter is given (`values::sizes`): by a struct application written in any type, a construction's and a parent's included, its argument written, defaulted, or worked out from a size expression, through the fields of the structs it applies; and by a call of a generic function, in its parameters and result. A negative count, or no count, is `list.size` there
- A call or a construction written in a size, `list<i64, double(2)>`, is `list.size` at the size, and an `if` written in one is `list.size` at the `if` (UNIT-13, `read::no_size_form`). A constant may hold what either gives, `const D: i64 = double(2)` and `list<i64, D>`. A size can use `key in arg_keys(Ps)` as a predicate (GEN-17). The constant reader retains the predicate's pack binding and key while the pack is open, so repeated reads give the same size. The tests can also be the parts of a tuple key. A call or an `if` inside `type(e)` is unevaluated (TYPE-18)
- A struct field's size that tests for a key of the struct's pack is the one the application's types select, in the field's type and in the check where the application is written, through nested applications and a call's signature (`Program::placed`, `values::sizes`, GEN-17c, TYPE-4). A pack passed on, `Row<...Us>`, leaves the size open until it is supplied. An inherited field keeps what its parent's pack is given, `Base<...Us, ...Us>`, until the child's arguments tell the size (`PackPositions`). A pack passed on over a fixed parameter and the struct's own pack is judged in the instance (GEN-10d). An inherited field that such a parent leaves open is judged, and read, once the child's arguments apply the parent that has it again, on each path to the field (`Program::deferred_fields`). More than 512 applied parents on the paths to a size of one such field are `generic.instance_limit` (GEN-13). Each type that another path tells is judged too (`StructType::versions`). A size that the application tells before the pack is given is judged where the parent is written. A parameter behind a pack of an exact width takes the argument that stands there (`declared::Settled`). A call that settles one pack is held to that pack's sizes beside another that is still open
- Failed arithmetic in a size such as `list<i64, 10 // 0>` reports `constant.failure` at the size. This also covers a missing entry such as `XS[2]` for a one-element list. When generic arguments cause the failure, including through a field or dictionary entry of a named constant, the report points to the call or struct application that supplies them (ERR-9, GEN-7l, GEN-7p, #5827).
- A size written in a generic callable's body, a local's `list<i64, N - 3>`, is held in each instance, and one that does not hold is `list.size` at the call written outside every generic body that makes it, naming each instance on the way (GEN-7, `values::sizes::instance_sizes`)
- A literal for `list<T, N>` in a generic body needs a requirement that establishes its length, such as `requires N == 2` for two entries. Otherwise the literal gets `type.mismatch` at declaration (GEN-7 D1). A dependent parameter or field default is checked at the call or construction that omits it (UNIT-8).
- Ordinary and generic value functions, an operator's value candidates, and a
  temporal candidate's `const` parameter given a construction-time value accept
  a fixed-size list at an unsized `list<T>` parameter when the element type
  agrees. A value candidate does in a lifted call too, as Core's `join` of a
  `map` result. A `list<T>?` parameter takes it too, and so does either as
  a parameter's default (GEN-5d, #2376). A nullable fixed list fits a declared
  nullable unsized parameter whole, without widening (GEN-5d, #4821).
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
  connection until Core's reduction candidates allow it (#2995, hgl_core#748).
  An unsized pattern does not
  reach an element's type (`list<list<i64>>` given `list<list<i64, 2>, 3>`)
  (#1046). A fixed-size constant that a call gives to a node's or a graph's
  `list<T>` input is refused, where a default is taken (#5406). A live
  local list extent can pass source checking (#929).

lowering: partial

- A nullable fixed list given to an ordinary nullable unsized parameter keeps its nullability in `code::Pass::Entries` (GEN-5d, #2467).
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
  For a nullable fixed list in a value call, only a present payload is copied,
  including when the argument comes from a default (UNIT-8).
  Tested in `fixed_lists` and `examples.sized_batches` (GEN-5d, #2467).
- A fixed-size connection given to an unsized input of a node or a graph is the growing list of its positions (`wire::Wired::Unsized`,
  `hglrt::unsized_list`), each with its own validity and ticks, so a whole read needs
  `valid` only (FN-3, TIME-1). A nullable one keeps its null (TYPE-14). Tested in
  `fixed_lists`, `nullable_collections` and `probe.fixed_list_parameters` (#1045, #2587).
- Left: A zero-size fixed list in a form the target does not write yet follows
  that form's limit, and a live designation of a position of one is reported
  (it has no position). Temporal element forms follow TYPE-9.

hgl-rust: partial

- A fixed list of scalars, tuples or fixed lists is a connection for each element,
  up to 1024 values (#4543).
  In a hook's local it is an ordinary list, and so is the whole of an `atomic` one that is read.
- Value code makes, reads and compares a list of any length, of any ordinary value (#4683).
- A list of scalars that grows is the engine's dictionary of its positions, with its size and a
  stamp for each (`table::endpoint::positions`). It is an input and a result of a node, a result of a
  source, an argument and a result of a lifted call, and the result of a branch or a `capture`
  (`lists.hgl`, #5215).
- A gap in one read whole is NaN for an `f64` and fails the read for any other (TIME-1). A write
  past the end extends the list (IDX-7).
- A graph passes a growing one on, a test gives and expects one (`collections::listed`), and
  `map` splits and gives one (MAP-6, #5192).
- Left, as a connection: an empty fixed list, `len` of a fixed list, a fixed list given to an
  unsized input of a node or a graph, and a list held in a local as a node's result; and a
  growing one of anything but scalars, as an entry of a dictionary or among several results,
  and a position of it in a graph.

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
- A maximum or minimum that reads the name of a graph range over constant bounds is resolved in each pass, and held there to the kinds and bounds (CTRL-16, `Typer::pass_size`, #3961). One that also reads a connection stays live, of its type's kind, and the other size is held to that kind, in an instance too; a live size in a branch selected only by an instance is held to one kind there as well, without a second report where the declaration made one (GEN-7, ERR-9, #5719). A computed constant beside it has the kind of its type where its value is not worked out (#5757). Tests: `range_passes`, `windows`. Left: a loop with no constant passes, in value code or past the pass limit, gives no size (`rolling_window.size_kind`).
- A window's maximum or minimum whose evaluation fails is `constant.failure`, as a list's size is (ERR-9)
- A generic hook checks a plain delta read when the instance supplies the window type or its maximum, for a whole input or a child such as `d["a"]`. Nullable and result places admit the read (GEN-7, ERR-14, #4744).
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
  A direct input index checks the minimum and bounds, then copies only
  the selected sample (EXPR-7, #4824).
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
  The target declines a window in a struct's type argument (`G<rolling_window<i64, 3>>`)
  unless the struct has a parameter under `delta` (TYPE-16, #5241). Such an application
  is an ordinary value, and no temporal one (#1831).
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
- A window also holds nullable scalars, lists, sets and dictionaries of scalars,
  tuples and structs with supported fields. A scalar window supplies a lifted
  list reader and an arrival trace (#4524).
- A window that is a field or an entry is read as the list that it holds, by index and by length,
  from its minimum on. Those of a duration share one wake of the node that writes them (#5316).
- A window holds the members of an enum too. A test replays, records and compares arrivals that
  are scalars, members of an enum or the nullable of one, a null among them (TST-16, #5316).
- Left: a window in a fixed list, in a trace or a record of what holds it, in the result of a
  source, and in what a branch, a `capture` or a split `map` takes or gives. Also a window of a
  collection or a composite as a part, `CmpResult`, arbitrary nested payloads and traces of
  arrivals that are collections or composites.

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
- An instance that binds a type parameter, or an entry of a type pack, to `signal` rejects at the call with `signal.position` where the signature of a temporal function gives it another place than a whole input: a result, a part of another type or a `const` parameter. A temporal function type admits a signal as a fixed input or a member of its named input pack. A `const fn` type rejects both (FN-1, FN-17, GEN-10, #3193). A value function given a `signal` for its T is `type.not_ordinary`, also where its body never reads the input (FN-1). A default that puts the `signal` within another type rejects the call that leaves it out, and not one that gives it (UNIT-8, `instance_entries`). Left: one in the parts of a field's default that GEN-10 lists as left.
- A `signal` takes no default but `null` (`type.mismatch`). A hook gives it to an endpoint operation and reads its payload nowhere (`type.not_ordinary`), including from a constant-key pack entry whose type is supplied by an instance.
- A hook's value locals, a source's working `let`, `state` and `cache` reject a struct with a window in an own, inherited or nested field outside a `delta` (`type.not_ordinary`). This includes computed lets and instances whose input is a bare `T`. Inferred endpoint aliases keep the input or child, including a field selected through an alias of a homogeneous pack entry before fitting (ERR-14, FN-19, SOURCE-1, #2528, #3062).
- For a window given as a generic argument, the ordinary field `value: T` holds the list even when another field uses `delta<T>`. The latter keeps the window's arrival type (TYPE-11, TYPE-16, #3062).
- Written ordinary positions, including value signatures and atomic payloads, reject a named type with a window in an instantiated own, inherited or nested field outside a `delta` argument (#2066). So does what is under the `?` of a local's annotation in a graph or a test, and a type a call writes for a parameter of a value function, `is_present<Recent>(null)` (TYPE-14, FN-1, #4503). Tests: `window_values`, `window_generics`. An annotation whose type an instance supplies is checked at a `state`, a `cache` and a local of a hook, a source or a value function (#4614). Left: a nullable annotation in a generic graph, such a call whose type an instance supplies, and a `T?` inside a generic temporal signature.
- A test local outside the call of an `eval` or `run` rejects a struct with a window even when the annotation names its abstract parent. A graph can alias that connection. A nullable local in a runnable example or a test’s run configuration is checked once as a value (SDOC-9, RUN-6, TST-17). Locals inside `state` and `cache` initializers require ordinary values in each instance (TST-3, GEN-7, #4773). Test: `window_values::test_and_initializer_locals_require_ordinary_values`.
- Value calls in graphs and hooks check the actual argument, including inferred packs and joins at an abstract parent or `any`. Ordinary hook literals, result payloads, atomic publications and `convert<list<Shape>>` also require whole values. A loop binds a child and checks it where a whole value is needed (TIME-9a). A dictionary, list or list comprehension published by `return` or `out =` writes each entry to its own place, including a constructed struct or a forwarded child (TIME-7). A graph wires struct, tuple, list, comprehension and ordinary-keyed dictionary entries as connections. Sets and dictionaries with connected keys take values whole (TYPE-5, EXPR-8, EXPR-9, EXPR-17, #4282). Tests: `window_values`.
- A value function's locals, assignments and widened results, and the assignments of `start` and a source, reject a constructed struct with a window at its abstract parent. A `state`, a `cache` and a local of `start`, a source or a value function whose type names a type parameter is checked in each instance (GEN-7, #4614). Tests: `window_values::a_widened_construction_with_a_window_is_no_value`, `window_values::each_generic_value_local_is_checked_in_its_instance`.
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

hgl-rust: partial

- Any connection is taken as a `signal`, a struct, a tuple or a fixed list as one that ticks with each of its parts, and as one of them is lost while another has a value (END-3, END-4, #5868). It can be left out, packed, given on and chosen by an `if` (`hgl_engine::Signal`, #5311).
- Left: a `ref` parameter or result of a written node.

## TYPE-13

analyser: done

- A `result` and an `error` are their own atomic and their own delta; a result's payloads are ordinary value types; `null` is no result, and a nullable result is tag-tested only where proved present

## TYPE-14

parser: done

- `?` after a type. The parser rejects postfix expression `?`.

analyser: partial

- A written `null` that becomes omission in a generic caller takes the parameter’s default in lowering (UNIT-8). Tests in `omitted`.
- An operator infers and checks a fixed list without its omission mark even when a struct field supplies the window. Tests in `omission_shapes`.
- A generic hook reads the held value when substitution makes an input's `?` mark omission. An implicit read drops the omission marker and keeps any nullable atomic payload. A null test on a window below its minimum sees null (ERR-12, ERR-14, ERR-15, #3723).
- What `?` is applied to is an ordinary value type throughout, but on the whole type of a temporal input or a struct field; a set's element and a dictionary's key take none
- Whether a `?` marks omission is read from the whole shape of the type, the fields of a struct at any depth among them: `list<Recent>?`, with a window in a field of `Recent`, is left out by a bare `null`, publishes no null, and has the delta of a `list<Recent>`. A key in a field selects the type it shows, and each pack of each struct on the way is followed, so a wrapper changes nothing (GEN-10d, GEN-17, #5755, #5929). Under a finite `requires` each possible choice is asked, dropping choices that only survive on a contradictory alternative, before the type with its keys open (GEN-3b.5, GEN-7d, #6021). Left: where a field that is shown waits for a key or a pack's length, a struct with one type pack is read by the walk that a channel uses (SVC-41). In one with several no key is read, and an argument counts wherever a field could show it. A generic input is judged once the call's arguments are known, written or inferred (TYPE-9, TYPE-12, TYPE-16a, TST-5, UNIT-8, #2064). A graph gives such a connection to a place with or without the `?` as it is: no null is read and nothing is widened (ERR-12). A generic graph's own forwarding is settled in each instance (GEN-7), and a `list<Recent, 2>?` is given where a `list<Recent>` is taken (TYPE-10). Tests: `omission_shapes`, and `omitted` in `hgl_lower`.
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

- A connection seen as nullable is a view step of the same publications; a graph call's input is widened from `T` to `T?` where its parameter asks (`hgl_lower::wire`, `wire::Builder::connection`), read from the analyser's `Expr::widened` mark. That mark is for the same T. A connection of a struct that inherits from T has none, and `Builder::connection` finds it by the struct's parents: a `Round` given for a `Shape?` is the same view (TYPE-3, #5369). Its own fields neither hold back nor wake a reader of the parent's (TIME-9a, #5435). Tests: `a_composite_connection_is_widened_to_its_nullable` of `emit/nullable_structs.rs`, `given.nullables`.
- Left: a `Round` that a `map` gives to a child's `Shape?` is not tested.
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- In generic and inherited structs, a connected `atomic<list<i64>?>`
  field becomes valid on a null publication (`demo.nullable_atomics`).
- A fixed or growing list of structs with a window field keeps its list schema through omission. A bare `null` selects the default even in a generic call, or wires a silent input (UNIT-8, #4750). Tests in `left_out_inputs`.
- Uses optionals for ordinary `T?`, preserves null in admitted collection types and
  compares a nullable value with its T. Writes nullable scalar and enum connections and
  lifts T to a supported `T?` connection. A refined read in a temporal branch
  uses a connection of the payload's type (ERR-12).
- Generic value arguments written as payload literals, null, or named payload
  constants have the concrete nullable representation inside the instance (GEN-8).
- A live map child can widen an input or a local node field from `T` to
  `T?`. Its output has the declared nullable schema (MAP-10).
- Writes a nullable of a bundled struct whose fields (at any depth) are
  scalars, enums, optional scalars or enums, nested structs, atomic structs or
  atomic lists — including generic structs applied to atomic arguments, whose
  traces carry the application's delta (`Own<atomic<list<i64>>>?`, #5956, #6026)
  — as `hglrt::null_or<S>`: S's own form, an endpoint for each field, with a
  null mark beside it (TYPE-9, TIME-9, #1605). A partial delta makes the fields
  it names valid and no other, after a null too, and is recorded as it was
  published. It replays, records, reads, tests against null and refines in a
  graph (ERR-12) and a hook; a replayed null between present values publishes
  nothing through a guarded read (#965, #1234, #1228).
- Writes `set<T>?`, `dict<K, V>?` and both `list<T>?` and `list<T, N>?` as `hglrt::null_or<S>`, a
  mark that a null is held beside the collection's own form, whose parts stay
  endpoints (TYPE-9, TIME-9). They replay, record, take a value, a delta and a
  null, and refine and widen in a graph with no copy (ERR-12, #2587, #2351).
- A connection of a struct or a tuple given where its `T?` is expected is the same
  connection beside a null mark that is never valid, so each part keeps its validity
  and delta (TYPE-9, TIME-9, #2501). One given for the `S?` of an abstract struct
  has the fields that S declares, and a graph keeps the struct given (TIME-9a, #5243). Test:
  `demo.nullable_widened.hgl`. A value function's `T?` takes a struct or a tuple as it
  is (FN-11), also from a fixed-size `map` (MAP-2, #1564).
- Writes `Asked?` with a required `requestor_id`, `request_id` or
  `tuple<requestor_id, request_id>` field in the same form
  (TYPE-9, CSVC-6, #2854). The service fixture builds a present request
  from a delta and routes its reply by that key.
- Writes `Shape?`, `Shape` a plain abstract struct, in the same form, with the fields that
  `Shape` declares (TYPE-9, TIME-9a). A graph keeps the struct it was given, and a lifted call,
  a comparison and a lifted test read its whole value, or the null. It keeps the struct through a
  capture and an ordered `reduce`, and into a `dispatch`, whose result has the declared one. Tests: `given.nullables` (#5243), `given.crossings` (#5250).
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
  struct may hold, or tuples of these in the same form, `null_or`, that replays, records, tests against null in
  a graph, compares two whole by each position's selected `==` with the test
  candidates in view (OPS-2), and refines in a graph and a hook, and replays a
  recording kept in a `let`. Because `delta<tuple<>>` is `tuple<>` (TYPE-16),
  `tuple<>?` publishes whole and accepts `delta<tuple<>?>` as a publication and
  a trace cell. A delta of a nonempty one publishes the positions it gives
  (TYPE-16, #1605).
- A delta that removes a field or a position withdraws it alone, and the last one
  takes the value with it (TYPE-16i, END-7, #3908). Tests: `review.lost_children`.
- Left: a `Shape?` connection beside the selector of a `dispatch` on a round, or in a fold that
  gives gaps as null (#5387), and the nullable of an abstract struct with no field;
  a standalone nullable tuple with service ID positions, a nullable
  of a struct with a tuple field other than the request key, nullable or not,
  an optional struct field (deferred in
  `nullable_struct_field`; a struct with one is written, TYPE-9, #1894) or a plain list field
  (at any depth, including inside an atomic struct field) are declined, also where a connection of the
  struct or the tuple itself is given for one. A tuple input with an atomic struct position can be
  omitted. Its `?` marks omission, and hgraph still declines a comparison
  of that input with null (OPS-2). A nullable of a tuple with a collection or an atomic
  position, and its `timezone`, `zoned_time` and `any`
  positions, optional or not, are declined. A scalar, enum or supported collection can widen to `T?`. See TYPE-3 for generic applications that would nest nullability.

hgl-rust: partial

- The Rust engine preserves null in ordinary values. Its type metadata excludes `T?` as a dictionary key or set element while allowing a nullable part of a key when `T` can be hashed (TYPE-1).
- Generated scalar handlers use ordinary nullable locals and test their presence.
- Value code takes, gives, holds and compares a nullable of any ordinary value (#4683).
- Scalar wires and test traces carry nullable payloads, including a published null (#4692).
- A branch gives a nullable scalar or enum. A connection of a `T` given for a `T?` is seen as
  one, and a null written in a graph is published (TYPE-15, #5200).
- A graph tests a connection of a nullable scalar or enum against null and compares two of a
  nullable scalar whole. One that lost its value reads as null (OPS-2, FN-11, #5311).
- Left: what TYPE-9 names of nullable composites, `not_null` and collection key checks.

## TYPE-15

parser: done

- The suffix covers the whole preceding type.

analyser: partial

- `list<f64?>` and `list<f64>?` are two types
- A published scalar null takes the null branch. Invalidation, which reads
  as null (FN-11), and silence in `demo.nullable_branches` exercise separate
  observations (TIME-1, ERR-12).

lowering: partial

- A graph's `==` or `!=` of a nullable scalar, tuple or struct connection with null, or with a second connection of its type, is a read step of its own: the two are compared whole (`hgl_lower::wire::reads`).
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- Keeps null distinct from invalidity and silence in nullable scalar and enum
  connections. A supported bundle's absent optional field reads as null.
- A graph's comparison of a nullable scalar or tuple connection with null
  publishes a Boolean on each input publication, including a published null
  (#1777), and reads one that loses its value as null (FN-11, #2584).
- A graph's comparison of two connections of one nullable type compares them
  whole, as a lifted `eq_<T>` does. Of two nullable scalars it publishes a
  Boolean on each publication of either. Of two `Quote?` it publishes nothing
  while either is valid but not `all_valid`. A published null is `all_valid`
  (TIME-9). It is compared as null, and so is one that is not valid, as before
  its first publication (FN-11, #1605, #5189). Test: `demo.nullable_children.hgl`.
- A graph's comparison of a `Quote?` with null publishes on each publication,
  of a quote with only some fields valid too (ERR-12, #1605). Test:
  `demo.nullable_children.hgl`.
- Keeps a published null of a nullable struct, `Quote?`, or of a nullable
  tuple apart from silence: it replays and records a present value, a null,
  and a present value again (#1777).
- Publishing null clears a list, set or dictionary. Repeated nulls tick (ERR-15).
  An empty growing-list delta then gives a valid empty list. A fixed list
  regains only the positions that an update supplies (TIME-7, #2587, #2351).
- A partial delta published to an invalid or null nullable struct makes the fields
  it names valid, and one that sets no field leaves the endpoint unchanged
  (TYPE-16, TIME-7, TIME-9, #1605).
- The runtime reads a keyed nullable struct or tuple whole and packs its
  payload through hgraph's value adapter (TYPE-14, TIME-7, #3229). The emitter still declines these
  dictionary entries.
- Left: a nullable of a struct with an optional struct field or a list field
  (at any depth, including behind an atomic field) is declined (#965, #1234).
  Unsupported optional field forms follow TYPE-9.

## TYPE-16

analyser: partial

- A constant change of fixed size reports `delta.size_mismatch`, including a reduction. A position error in the same phase takes precedence (TYPE-16e, ERR-18).
- `delta<T>` is what the table gives for T, where it is written and where a generic parameter is replaced: T itself, the V of a non-nullable atomic or a window (of a window of a nullable V, `delta<atomic<V>>`, which is `delta<V>` for a scalar V by TYPE-9), and a type of its own for a nullable, an `atomic<W?>`, a list, a set, a dictionary, a struct and a tuple with a position (`delta<tuple<>>` is `tuple<>`). A raw `atomic` over a `delta` reduces the inner delta first, so window and atomic deltas cannot leave two identities for one type (#6032).
- Proposed: a `Type`, or a tuple, collection, nullable or struct that stores one, has no delta (`delta.unsupported_shape`, TYPE-19). Original delta operands are retained until fields resolve, including applications that atomic, result or window normalization erases. Generic function and struct instances project those operands through the existing bounded GEN-7 traversal and reject forbidden substituted payloads. Ordinary struct layouts omit their auxiliary delta layout.
- The `?` of an input that marks omission is no part of its `delta_value`, also where a struct's fields say so. A property of a generic `V?`'s delta is judged again in each instance, which may have no `value` (TYPE-14, GEN-7, #2064). Left: the `delta<V?>` that an instance forms from a written `delta<T?>` (#4197), which keeps the `?`. A property of a struct's own delta for a field `V?` leaves the `?` out too, where V is non-ordinary by a part of it or by a struct's fields (#4106). The hgraph target declines a generic struct whose argument makes a field's `?` such a mark, `Held<atomic<Quote>>` with a field `list<T>?`.
- A `signal` has none (`delta.unsupported_shape`); a `ref` parameter's `delta_value` is not read (`ref.read`, FN-16)
- Each delta that is a type of its own has its properties: a set's `added` and `removed`, a list's `updated`, `removed` and `size_modified`, a dictionary's `updated` and `removed`, a nullable's `value` (`delta<V>?`), an `atomic<W?>`'s `value` (`W?`), a struct's one for each field and `removed` (`set<str>`), but where a field has that name, a tuple's `updated` (a tuple of each position's delta under a `?`) and `removed` (`set<i64>`); none is assigned (`binding.immutable`)
- It is constructed by them, by name, each a value of the property's type; a name that is none and one given twice are rejected (`delta.argument_name`, `delta.duplicate_argument`)
- A constructor whose delta shape depends on a generic operand keeps its symbolic type in the declaration. Each instance checks the constructor against the substituted operand (TYPE-16d, GEN-7).
- A generic graph instance fills inferred types inside a retained `delta<T>` wrapper, derives a property's type from its settled base and fits a constructor's property value (GEN-7, EXPR-5, EXPR-7).
- A delta that is another type the language has, a scalar's, a non-nullable atomic's or a non-nullable window's, has no constructor: each property its constructor names, or the constructor where it names none, is `delta.argument_name`
- A generic body returning W under `P == delta<atomic<W?>>` must establish
  that W cannot be nullable. A struct with an open field type and a
  `delta<T>` both qualify. A `delta<T>?` can be null (TYPE-16, GEN-7d,
  #4823). Tests: `membership_conversions`.
- A `delta<V>` is a value where a `delta<V?>` is expected, and W where a `delta<atomic<W?>>` is expected, and null is neither (naming `delta<V?>()` or `delta<atomic<W?>>()` in the note)
- A set's, a dictionary's or a list's delta that names one constant entry both as added or updated and as removed is `delta.overlap`, constants read by the one reader (`constant`) as values of the key's type: `-1`, an enum's member however written, `60s` and `1m`, an integer literal as an `f64` key. Two are compared by the language's `==` (`ConstantValue::equals`), as TYPE-16 has it, "and not by their sameness as constants (UNIT-13)": `0.0` and `-0.0` are one key, and two NaNs two
- A constant position of a list's delta that is negative or past a fixed list's bounds is `delta.index_bounds`, and so is a constant `updated` position at or past the size a constant nonnegative `size_modified` of the same delta gives (TYPE-16f); a reduction checks updated positions at publication. A bound that names a generic value parameter is held in each instance, which reads the body with the parameter's argument in place (GEN-7)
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
- In an ordinary generic struct, a field `value: delta<T>` is `hglrt::delta_t<T>`, and its
  optional delta property `hglrt::delta_t` of that. For `i64` both are `i64`
  and for `set<str>` both are the set's change (TYPE-16a, #2489).
- A distinct delta value travels whole on one endpoint (TYPE-16b), including as a struct field or as the payload of a nullable connection. Its own delta is the value it holds.
- Publishing a struct's or a tuple's delta takes the value of each part in `removed`. A name that is no field fails with `value.no_field`, and a position outside the tuple with `value.index_out_of_range` (TYPE-16i). One that is not valid is left as it is (TYPE-16h). What a read of one names is under END-3.
- A list's or a dictionary's delta whose members are atomic, at any depth, holds each member's
  delta whole: V for `atomic<V>`, the optional `delta<atomic<W?>>` for `atomic<W?>` (#1137).
- The delta of a generic struct applied to an atomic holds the atomic's: `delta<Box<atomic<S>>>` has a whole S (`hglrt::applied_t`, #2593).
- Removing an invalid list position preserves the size held by an inner growing list, in publication and trace replay (TYPE-16h.6).
- Publishing a computed fixed size change raises `value.size_mismatch` after position checks (TYPE-16e, ERR-18).
- A list's `removed` names each position in bounds that held a value before the cycle and ends with none, and each that a shrink drops, with a value or not (TYPE-16e.1, TYPE-16e.6, #5346). See END-3 and TIME-7. Tests: `demo.resized_lists`, `list_endpoints_tests.cpp`.
- List delta positions are absolute. Publication fails with `value.index_out_of_range` for a negative position, a position outside a fixed list, or an `updated` position at or past the size given by the same delta's `size_modified` (hgl_spec#341). A fixed list checks updates against both its declared size and the resulting size, including reductions, before refusing a resize (TYPE-16e.3, TYPE-16f.3,7, END-3).
- A generic struct with a parameter under `delta` takes a window for it. `hglrt::windowed` keeps
  the window's identity, its samples for a field `value: T` and its arrival for `delta<T>`.
  A set, list or struct that arrives is held whole, and the field's own delta is its delta
  (GEN-1a, TYPE-11, #5241). Tests: `struct_templates`, `demo.tuple_fields`.
- Left: a window in a type argument of a struct with no parameter under `delta`, and a temporal
  value of any struct given a window (TYPE-11, #1831). A struct given a window is also declined
  where a field or parent has that parameter inside another type, `T?`, `list<T>`, `tuple<...Ts>`,
  `delta<list<T>>` or `Box<list<T>>`, or has it under `delta` and the arrival holds an atomic,
  such as a window of `Box<atomic<S>>`. Generic structs with a
  nullable substituted into an `atomic<T>` field are declined.
  Trace and publication support depend on TYPE-9.

hgl-rust: partial

- A test can expect the changed parts of a fixed list, tuple or concrete struct (#4692).
- A node publishes a written change of a set or a dictionary of scalars, passes on
  the change of an input, and a trace gives and expects one (`collections`, #4599).
  So it does of a dictionary of structs, tuples or fixed lists, whose entries change by
  their parts (`composite::entries`, #4608).
  A node reads `added`, `removed` and `updated` of such a change, and `updated` at a key.
  Of a dictionary of structs, tuples or fixed lists it reads `removed` (#5199), and where
  each part is a scalar `updated`, whose entries have the properties of their own change
  (#5212).
  A trace gives and expects a change of a list of scalars that grows, with its
  `size_modified` (`table::endpoint::positions`, #5192).
  A node reads and publishes one, `size_modified` too (#5215).
  A node writes a change of a struct, a tuple or a fixed list, with what it takes away and
  with computed positions and names. One that the type does not have fails the write
  (TYPE-16f, TYPE-16i), which for a `yield` is at its time (#5667). A change passed on removes
  whole a part that lost its last value (#5667). A trace takes parts away too, and its record names them
  (`replay_moves`, #5307). A `T?` given to a nullable field of a change sets it, and its null
  leaves it alone. A `T?` and a `delta<T?>?` are compared as the latter (TYPE-16g, OPS-2, #5732).
  Tests: `deltas.hgl`, which hgraph is held to as well.
  Left: `updated` of a dictionary whose entries have a part that has parts itself, and a
  change of a dictionary of anything else. A change of a composite is held in a local, and
  its properties are read, only where each part is a scalar. A computed position is refused
  in a change that is not written where it stands, and in one that lies in another change.
  A loss inside a part that has parts itself is not expected by a trace.
- The engine dictionary applies disjoint updates and removals and ignores absent removals. It reports whole entry values. Recursive child deltas remain open.
- Count window reads distinguish a null arrival or departure from none. A node passes a
  window input on by its arrival, a null too (TIME-7, #5252). An arrival in a window that
  is a part is in the change of its parent, and a value that only leaves one is not (#5316).
  Written deltas of a window of nullable values remain open.

## TYPE-17

analyser: done

- `tenor` is a scalar type of its own, and a tenor literal is one: its count of months and of days, or of business days, so `1Y` and `12M` are one value
- Its operators are core's (TEN-1)

hgraph: done

- Uses the shared SDK tenor scalar and preserves its two forms and checked counts in
  emitted values.

hgl-rust: partial

- The lexer, analyser and Rust value rules share `Tenor` and its two forms
  with signed 64-bit counts. Value code writes the literals, the values and core's
  operations on them (TEN-1), and a node keeps one in a cell.
- Left: a connection, a setting and a trace of a tenor.

## TYPE-18

parser: done

- `type(e)` contains one expression; the separate `requires type(N)` form is unchanged.

analyser: partial

- `Type` is an intrinsic ordinary type without generic parameters. A query retains the expression's checked type as a compiled constant, without its operand's calls, input payload reads or local flow effects. A declared but unassigned local supplies its type; a later ordinary read still requires assignment (EXPR-3). Generic instances project the queried type.
- Two applications of one struct that select different members of its pack are each checked for a stored `Type`, in either order, whatever stands before the selecting argument and with a type parameter still free (GEN-10c, TYPE-16, #4527). Test: `type_values::each_selected_member_of_a_tuple_delta_is_checked`.
- The spelling is reserved only for type declarations and type parameters (`name.reserved` at the declared name). Ordinary value, callable, parameter and member names remain valid. GEN-13 inferred value parameters remain valid; a deferred type instance rejects at its declared parameter name with making-call context.
- A cold operand retains the call-role rules of its source place (FN-3). A graph query of a temporal call retains its payload type and wires no call.
- Direct and deferred queries use the held type of an input read in a hook or node condition, including a non-null or proved struct type. An inferred alias uses the input's bounds and its own guards (FN-12, FN-20, ERR-12, ERR-14, EXPR-34, #4196).
- Generic cold queries use the existing instance source reread with concrete inputs, so a newly selected operator result replaces the provisional type (GEN-7). Operand diagnostics still reject at the making call; no operand calls enter runtime HIR, including recursive calls and node/graph queries.
- A membership trial resolves queries in tuple positions even when no signature contains a query. A constructor bound to a local keeps the types visible at the query, including the non-null type of a guarded local or parameter (ERR-12). Each member supplies its own generic arguments for these types (GEN-7 D2/D4, OPS-2, #1836).
- A query captures the types of the locals it reads, and a local's type can hold an earlier capture. The type-size bound charges each captured type, including one in a list, a tuple or a type value, and is checked before copying. A substitution charges only the arguments its type names (`a_field_is_not_charged_an_argument_it_does_not_name`). Past it, the query keeps only its generic arguments and the instance reads it again (GEN-13, `chained_query_captures_stay_within_the_type_size_bound`, #1861).
- A query can read a local whose type an operator selects in each instance. The capture marks that local for replay and keeps what its initializer reads. A membership trial or instance types the initializer with its bindings, its written types and generic arguments projected as the query's are, and does not evaluate it, at most once per read (`a_failed_replay_is_not_repeated`). The query waits for the instance where a null test may guard the local (its replayed type is nullable) or a binding its initializer reads is refined at the query. A capture that keeps only the generic arguments is marked, so no trial reads a guarded parameter unguarded (ERR-12; GEN-7 D2/D4, I3, `tuple_equality_types_a_provisional_local_read_by_a_query`, `a_query_does_not_replay_a_local_a_null_test_may_guard`, `a_deferred_capture_does_not_read_a_guarded_parameter_unguarded`, #1846). A capture looks each local up in the parameters it indexes once, and the parameters are typed without the replay markers, so neither grows with the parameters times the locals (`a_capture_indexes_the_parameters_once`, `parameters_are_typed_without_the_replay_markers`, #1895).
- A tuple that holds a call selected in each instance stays open in the declaration, read whole or by position, `type((1, describe(p))[1])`, so each member reads its own type, and a tuple type that holds such a query is admitted without recursing (GEN-7 D2/D4, ERR-12, OPS-2, `a_query_of_a_tuple_with_a_selected_call_is_read_for_each_member`, `a_position_of_a_tuple_with_a_selected_call_is_open_in_the_declaration`, #1885).
- An omitted generic parameter default containing a cold query is read again in its defining scope with the concrete generic arguments and bound type packs (UNIT-7, GEN-10). Written types and call arguments use the existing pack projection, and the default worklist distinguishes pack instances. It retains no operand calls and no formal argument in scope; explicit arguments bypass the default.
- Omitted generic value arguments specialize type descriptors inside lists and tuples after ordinary call inference. Forwarded calls retain the concrete descriptor identity and any ordinary constant elements (GEN-2, GEN-8).
- An inherited operator default reconstructs the public operator’s bound pack from its tuple argument, including for a selected candidate with no generic parameters (GEN-6). Its query agrees with a body query, and explicit configuration bypasses the default.
- Type constants compare and form collection keys by canonical type identity (GEN-13), independently of their text. The type of a value annotated `any` is `any`.
- A generic-type diagnostic writes a constant argument by its canonical value, the spelling a Type's conversion gives (FMT-5): `W<5m>` for `W<300s>` (a duration as FMT-5 writes it, in its largest units: `1h30m`, `1s500ms`, `-250ms`, `0s`), `Scaled<1.0>` for `Scaled<1>` of a `const k: f64`, and the source text where no value is known (#909).
- A `str` argument, alone or inside a list, a tuple, a set or a dictionary, is written as its literal with FMT-5's escapes, `Named<"\u{0}">`. Test `str_arguments_have_the_escapes_of_a_literal_in_type_text` (#1667).
- Constant set arguments use EXPR-9 braces in type text, including `Tab<{"a", "b"}>`, `Tab<{"a",}>` and `Tab<{,}>`. Tested in `hgl_program` (#4620).
- `Type`-valued generic arguments (in calls, written struct applications, signatures, struct fields and parents, native properties, and defaults) defer `type(...)` evaluation past `read` so same-module calls, constructors, annotated or inferred locals, declared unassigned locals, and module `Type` constants derived from them resolve with full lexical context while preserving operand diagnostics (GEN-8, GEN-13). Delayed declaration dependencies resolve to a fixed point. In a generic body, the concrete instance determines an overload-dependent query used as an argument.
- Cold `type(...)` queries of typed module constants (including self-referential `const SELF: Type = type(SELF)` and mutually queried constants) read the constant's declared type without evaluating its value or reporting `constant.cycle`, while expressions, sizes, and generic value arguments that read the constant's value still reject cycles (UNIT-13). A declared type that names a struct without generic arguments depends on the struct's omitted generic defaults (GEN-2), not its field types, the same as the spelled default (#1198).
- Proposed: an explicit delta of Type or a value that stores one rejects with `shape/delta.unsupported_shape` (TYPE-19).
- A cold query that reads a member of a constant, `type(L.items)`, also depends on the constants written in the type of each field it selects, through nested members and a parent's fields (TYPE-4), so a cycle through that field type rejects with `constant.cycle`. A list, dictionary or literal tuple index on the way selects the element type, so `type(L.boxes[0].items)` reads the type of `items` too (#1424). `type(L)` reads no field type (UNIT-13, #1415).
- Left: Type-containing connections lack the proposed source rejection (#907); nested forbidden-delta diagnostics may duplicate or cascade (#908).

hgraph: partial

- Emits ordinary Type values, equality, inequality, set elements and dictionary keys. Core's native conversion returns canonical diagnostic spelling (FMT-5). Queries in constants, parameter and field defaults, generic functions, node handlers and graph composition execute without evaluating the operand.
- Emits `Type`-valued generic struct parameters and applications as C++23 structural `hglrt::type_tag` non-type template arguments carrying canonical type identity, preserving distinct cross-module declaration identities and generic forwarding (GEN-13). A `str` or `duration` value parameter takes the same tag, its identity the value's key and its spelling FMT-5's, so a local of `Two<"x, y", "z">` or `Timed<5m>` is written and its type text is the one a direct `type(...)` gives (#1676). Scope: an ordinary value (a local, a `const fn` parameter or return, a field); the connection gate still declines a temporal value of a struct with such an argument (`the hgraph target does not write a temporal value of ...`). The text of a `str` has FMT-5's escapes; its key is not text and may differ. Tested in `demo.type_values`.
- Ordinary structs holding Type retain their value layout and omit auxiliary delta layouts under the proposed TYPE-16 rule. Storage dependencies are computed once after fields resolve and reused across emitted modules. Indexed dependencies retain their source keys and use concrete generic/pack projection at each application; unselected Type members do not count as stored. The existing GEN-13 instance/type-size bounds produce a checked limit result and a source diagnostic or clean target decline.
- Reflected types print key paths in declaration order and temporal arguments by value (TYPE-25.6, FMT-5, TEN-9). Tested in `demo.type_values`.
- Enum generic arguments use their declared enum name in text; qualified identity remains separate, including inside compound constant arguments.
- Left: Type-containing connections (#907) and unresolved anonymous-function query operands (#906)
  decline before native compilation. A query block with `return 5` can already
  reject at source against its enclosing `Type` result (#906).

## TYPE-19

analyser: unscheduled

- Added by the Spec pin raise (#1453). No stage cites or tests it yet.

## TYPE-20

analyser: unscheduled

- Added by the Spec pin raise (#1453). No stage cites or tests it yet.

## TYPE-21

analyser: unscheduled

- Added by the Spec pin raise (#1453). No stage cites or tests it yet.

## TYPE-22

analyser: unscheduled

- Added by the Spec pin raise (#1453). No stage cites or tests it yet.

## TYPE-23

analyser: unscheduled

- Added by the Spec pin raise (#1453). No stage cites or tests it yet.

## TYPE-24

analyser: done

- `is_contiguous` is the one member of a `bytes`, a `bool` that is read and never assigned (#2824). Tests: `bytes_members`.

optimiser: done

- Plans `+=` of a `bytes` in place, and says which constant expressions may make a `bytes` (#2824).

hgraph: partial

- One type of the runtime library in one block or several, compared and hashed by its octets (#2823).
- A constant, and each `bytes` made while its expression is evaluated, is one block. This includes explicit and defaulted `const` arguments that read no parameter in graphs, lifted calls, `capture`, `map`, `eval` and application entries (FN-1, #3005). Tests include `bytes_in_blocks`, `demo.octets` and `constant_arguments`.
- A value call still misses constant evaluation when a fixed-list default supplies an unsized list (#3005).

hgl-rust: partial

- The flat byte value helper preserves both the octets and their allocation
  through `contiguous`. The shared cases test both. `is_contiguous` of an
  ordinary value is true, as the octets are in one block (#5306). Segmented byte
  storage and constants still wait.

## TYPE-25

parser: done

- Collection keys, nested holders, generic and materialization arguments, and the keys of a `subscribe` and a `mesh` accept `with key {type, .what.id}` (#3884).

analyser: partial

- Check repeated and overlapping parts, field paths, terminal field stability and collection identity. Loop bindings, dictionary indices and collection entries use ordinary values. Generic substitution carries parts through key positions (#3884).
- A struct argument that its struct uses in a key, the `Bond with key {.id}` of a `Bucket` with a field `items: set<T>`, gives a call's T its parts, after a plain argument too. A struct that does not use it is the plain one in an operator's result as in a function's (conditions 7 and 8, GEN-2b.8, #4432). A listed result whose key names a part that the type lacks is passed over (condition 3, GEN-1a.3, GEN-5c.5). Tests: `types::a_struct_holding_a_key_decides_its_parts`, `types::an_impossible_key_is_no_listed_result`.
- A call in the body of a generic function or a candidate gives its callee the key that the instance has, parts included, through any number of helpers, in core's `+`, `-` and `map` too. A `list<K>` in an instance has no parts, so a callee that takes K from one has the K that the declaration gives it (condition 7, GEN-2b.8, GEN-7, #4552). This includes an ordinary call inside the arguments of a call with a spread (#4595). Tests: `types::a_helper_of_an_instance_keeps_the_parts_of_its_key`, `types::a_list_of_keys_gives_a_helper_the_key_of_the_instance`, `types::each_field_gives_a_helper_its_own_type`, `types::a_pack_gives_a_selected_candidate_the_parts_of_its_key`, `types::core_joins_collections_by_the_parts_of_their_key`.
- A pack that a struct passes on, `Inner<...Ts>`, gives each entry to the parameter that takes it: the entry keeps its parts where that parameter stands in a key (condition 8, GEN-10, GEN-17, #4614). An entry that `Ts[k]` does not select loses them where `k` is a literal, a parameter given a known integer, a constant that is one, or the minus of these. Left: where a struct passes on any other index, as the `k + 1` of `Indexed<k + 1, ...Ts>`, each entry that it could select keeps its parts, also one that reaches no key. Tests: `types::key_parts_follow_each_entry_of_a_forwarded_pack`, `types::key_parts_follow_a_pack_given_whole_inside_a_pattern`, `types::key_parts_follow_the_selected_entry_of_a_pack`, `types::key_parts_wait_for_a_pack_yet_to_be_expanded`.
- EXPR-9, EXPR-22 and TYPE-16h compare constant keys by their declared parts, including nested fields, null paths, constructor defaults and the type that an `any` contains (TYPE-8). A mesh's key without `type` can warn `mesh.key_struct` (GEN-40).

lowering: done

- Resolves the parts of a key to the places of their fields, through a tuple, a list, a nullable, a dictionary and a `result` (`hgl_lower::types::key_by`). A literal whose keys go by parts has no known number of members.

hgraph: partial

- A key with parts is the whole value, compared and hashed by those parts alone (`hglrt::keyed`, `key_parts.h`). The `==` of the struct does not change. A loop, a callback's key and a client's argument have the plain value.
- A key with parts that selects an entry of a temporal dictionary, to read or to write it, is asked for an `f64` in those parts before it is looked up, also in an empty dictionary (condition 3).
- Sets, dictionaries, their deltas and traces keep the first value of a key while it is there. An evaluation that takes a key out and brings it back leaves the value held before it, and of a key that it did not hold the value that last brought it (condition 5). So it is of a key without parts of its own that has such keys inside, a set of them, a struct with a field `items: set<Option with key {.id}>`, or an abstract struct that is such a struct (TYPE-1, TYPE-3). A value written whole leaves the value held of each key that is there and in it, whatever wrote it before (TIME-7, condition 4). A trace's change that sets no part of an absent entry brings no key. Tests: `demo.selected_keys`, `key_parts_tests.cpp`.
- A joined map takes the key of a child from the first split argument that has it as the child starts (core's MAP-5). Clients of a `subscribe` share a stream by the parts (SVC-5). Tests: `examples.key_parts`, `examples.key_places` and `demo.selected_keys` of the fixtures, `key_parts_tests.cpp`.
- Reflected text puts `type` first, then fields in declaration order at each level, including specialized fields (condition 6, TYPE-18).
- Left: a generic struct whose parameter comes with a key's parts (condition 8, #4433), and a dictionary with such a key whose values have a plain abstract struct in them (TIME-9a). Both are refused as a type that is not written.

hgl-rust: partial

- The engine's table keeps the value that brought a key whose equality leaves some of it out, as conditions 4 and 5 say.
- Left: emission. The target writes no set or dictionary with a key that goes by chosen fields. It refuses such a program at build time with its ordinary message, until the slice of `docs/design/hgl-rust/PLAN.md` that brings the parts of keys.
