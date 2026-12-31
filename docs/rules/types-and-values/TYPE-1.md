## TYPE-1

analyser: partial

- An inferred key that always holds an `f64` rejects at the literal, even when another component is generic (GEN-7).
- Scalar type identities
- Source checking rejects `f64` and types holding `f64` at any depth as set elements or dictionary keys (`key.unstable`, #956). This includes window arrivals and whole atomic payloads in a struct delta (TYPE-16a,c, #3421).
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
- Whole abstract-struct keys are checked at collection operations, including lookups in empty collections. A concrete field holding an `f64` raises `key.unstable` and names the struct and the field. Subscription keys are checked on each valid publication before membership changes (SVC-42, #3878). [Quote basket example](../../../examples/generic-stats/README.md).
- Left: Ordinary types without a C++ representation are reported. Temporal
  `any` and the remaining TYPE-8 work are pending under TYPE-8.

hgl-rust: partial

- Value rules use distinct Unicode text and unsigned octet sequences. Shared
  cases check their length and order.
- The Rust engine distinguishes `bool`, `i64`, `f64` and UTF-8 `str`; written node inputs, settings and results use the first three. Its key metadata excludes `f64` even through nested parts.
- Engine storage and key operations for `bytes`, dynamic key checks and in-place append for both text and bytes remain open.
