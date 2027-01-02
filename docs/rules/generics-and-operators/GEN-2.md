## GEN-2

parser: done

analyser: partial

- A default can index a list with arithmetic on another generic parameter. An out-of-range read rejects the call taking that default (GEN-2d, ERR-9).
- A generic function rejects a `T?` connection at a parameter `T` or `atomic<T>` whose T is settled and not nullable (FN-11, ERR-15). Left: other parameters and operator candidates still read it when it runs (#2157).
- A positive `any T in field_types(Row) { T == list<i64, N> }` binds a list size in a bare struct application, before the defaults: the first field that fits where the `any` is the whole `requires`, and otherwise the one size that every fitting field gives. Left: fields that give different sizes beside another conjunct, a `Row` with parents or parameters, a binding of anything but a list size, and a view of a parameter.
- A later argument widens a parameter to an abstract struct the type decided inherits from. A `list<T>`, a set or a dictionary of it is not widened (TYPE-3, #2375).
- A struct's default that compares two struct constants, `const b: bool = (A == B)`, itself or beside others in a list, has the value that the candidates its declaration sees give it, also where a test declares a `compare_` of its own (GEN-2d, TST-1, #5543, `generic_defaults`).
- A struct named bare works out a default or an equality of its `requires` that compares by a `compare_` of the program, or holds a `type(e)`, after the parameters it names, in whatever order they stand (GEN-2d, OPS-12). A default that names a parameter and fails, or gives no constant, is reported at the struct's name (GEN-2d, item 7). Tests: `scalar_comparisons` (#5734).
- A bare generic struct type is accepted (and suggested by near-name resolution) only when all parameters have defaults or its sole parameter is a pack that admits none (GEN-2a, GEN-10c.4). Flat written applications of a struct with several packs check every pack against the flat split (first pack absorbs the remainder, each later pack takes 1), including ranged pack forwarding at declaration (GEN-10d, #6021). Tests: `near_names::a_bare_type_can_take_its_defaults`, `types::a_struct_with_several_packs_is_counted_across_all_of_them`.
- Left: a struct's default that gives another generic parameter to a value function, `const m: i64 = twice(n)`, has no value where the struct is named bare.
- Left: inferred pack splits for other generic call forms; temporal bodies

lowering: partial

- Left: a call, or a lifted call, of an instance that is not written is reported (`WIRE_INSTANCE`, `LIFT_INSTANCE`).

hgraph: partial

- A struct's value parameter can be a struct, a list, a tuple, a set or a dictionary, or the nullable of one, `Kept<C>` and `Listed<[C, null]>`, or have the type of another parameter, `Rated<T, const rate: T>`. Such a value is a tag of its type and fields or of its entries, so a constant's name and its fields written out give one C++ type (GEN-8, GEN-13, UNIT-13). A dependent value is written at the type given: `Rated<f64, 1>` is `Rated<f64, 1.0>` (GEN-13a, EXPR-5). Ordinary values only for a struct or a collection value: a temporal one is reported. Tests: `struct_templates`, `demo.struct_value_types` (#5353, #5835, #5962).
- Left: a literal for a dependent value inside a template that leaves its type open, `Rated<T, 1>`, and a struct value that names a parameter of the template, `Kept<Pair(a: N, b: 2.0)>`, are reported.
- Left: An unresolved or unavailable instance is reported. Generic struct template and
  argument limits are under TYPE-3. A native argument outside the supported type and
  constant representations is reported.

hgl-rust: partial

- Left: callable specialization and lifted user value functions.
