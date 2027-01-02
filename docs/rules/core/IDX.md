## IDX-1

analyser: partial

- The written `getitem_` and constant-name `getattr_` calls use the same reads as brackets and dots on built-in collections and structs. The owner gives a literal its schema (GEN-19, #3120). Tested in `element_reads` and `value_code`.
- Bracket and dot reads of a program's own types select its candidates (GEN-19, #1283). Tested in `bracket_candidates` and `value_code`.
- Left: binding the writes (#1283).

hgraph: unscheduled

## IDX-2

analyser: partial

- Hook child reads keep their endpoint paths, guards and bindings. A result owns `value` and `error`, including after graph selection (TIME-9, ERR-3, #3120). Tested in `element_reads` and `value_code`.
- Excluding every language property from candidate selection through wrappers still needs coverage (#2157). Nullable date properties have it (`date_parts`, #2499).

hgraph: partial

- A hook evaluates nested selectors in written order, both at a read and when binding a child (EXPR-2, TIME-9, #3120). Tested in `emit/elements.rs`.
- Collection entries of `out` and the remaining capability and property forms still need support.

## IDX-3

analyser: partial

- Checks list indices, fixed bounds and constant tuple positions. The written container type supplies tuple element types, and a fixed list keeps its bounds when passed as an unsized list (EXPR-7, EXPR-8, #3120). Tested in `element_reads` and `negative_indices`.
- List and tuple indexing still uses the language read directly. Binding the corresponding core candidates remains open (#1283).

hgraph: unscheduled

## IDX-4

analyser: partial

- Checks a supplied fallback against the dictionary's exact value type (`lookup.default_type`). The supplied form gives that type directly. A written `null` selects the plain two-argument read.
- Left: Bind `book[key]` to Core's dictionary `getitem_` candidate (#1283). Core declares no such candidate yet.

hgraph: partial

- Emits strict dictionary reads and the result forms in ERR-6. The private `_dict_get` binding uses the two-argument read's result provider, preserving a held null. The three-argument `get` is Core's body, which calls `_dict_get`.
- Left: Emit the dictionary `getitem_` call for brackets (#1283).

hgl-rust: partial

- Value code reads an ordinary dictionary: a success with the value, a held null too, or
  `value.missing_key` as data. Any value that value code holds can be the success. Tests:
  `a_dictionary_read_gives_a_result`.
- Left: a lifted read without a fallback (#5517).

## IDX-5

analyser: partial

- An assignment to a field of an `error` rejects with `binding.immutable` (GEN-20), however the error is held.
- Left: core's value candidate of `getattr_` for a struct or an `error` is not selected by reads yet.

hgraph: unscheduled

## IDX-6

analyser: partial

- A written `getitem_` can select a program candidate for a struct. Built-in collections keep their own reads. Graph instances check the settled owner, key and result types (GEN-7, GEN-19, #3120). Tested in `element_reads` and `generic_instances`.
- Brackets select the same candidate as the written call, a temporal one before a lifted value one (GEN-19a, #1283). Tested in `bracket_candidates`.
- Left: the reads of built-in types do not select Core's candidates.

hgraph: partial

- A structural dictionary read follows its key connection through loss and
  recovery, including a key selected from another dictionary (TIME-10, #2170).
  A forwarding entry is watched by key through slot reuse and released on
  deselection (TIME-10, #3225).
- A growing list read follows its index connection in the same way. An index
  that is not valid or is outside the list selects no child (TIME-10, #2171).
- A live read before the beginning of a growing list stays invalid, including when following concrete fields through earlier writes. An out-of-range negative write still fails (IDX-7, `given.held`, #4054).
- Left: the remaining candidate and projection cases.

hgl-rust: partial

- Hand-wired selections follow keys of any type through loss and recovery.
  A node can read a missing child as an invalid input (#3860).
- Generated selection remains open.

## IDX-7

analyser: unscheduled

lowering: partial

- A graph assignment to a struct field or a tuple position, at any depth, saves each parent at the read and writes back innermost first (GEN-21e.2, `hgl_lower::wire::children`).
- Plain indexed writes retain each key and its source set in `Position::Indexed` (GEN-21g, TIME-9a).
- A connection of a `V?` in the path is `Position::Payload`, which reads nothing (GEN-21c.7).
- Left are compound indexed writes through dynamic collections, atomic member writes and the list-write option.

hgraph: partial

- A graph can replace a dictionary entry or a growing list position, including a nested structural write. A new dictionary key lasts only while its assigned child is valid (SET-1). The node restores the previous selection, follows a negative offset and withdraws temporary extensions (`hglrt::replaced_index`, `demo.rebind_place`).
- Fixed lists support an ordinary index and, in a plain write, a live one.
- A place in a connection of a `T?` is written as one in the T. The null stays while the original holds one and nothing under it is valid (`hglrt::replaced_held`, `demo.nullable_rebind`).
- Live indices of fixed lists of abstract structs, compound writes through dynamic collections, atomic parents and the list-write option remain.

## IDX-8

analyser: done

- The date and clock properties, each an `i64`, by `getattr_` too; the read of a connection lifts. None is assigned (#2499). Tests: `date_parts`.

hgraph: done

- Reads each property in UTC, in the value's zone or as written, and ticks with the input (#2499). Tests: `date_parts`, `demo.date_parts`.

hgl-rust: partial

- A property of a connection is read at each tick, a `datetime` in UTC, and equal reads are one node (FN-3, #5311).
- One of an ordinary value is read in value code (#5306).
- Left: a value with a zone.

## IDX-9

analyser: done

- Reads `is_contiguous` of a `bytes`, by `getattr_` too, and lifts it for a connection; it is never assigned (#2824). Tests: `bytes_members`.

hgl-rust: partial

- Reads `is_contiguous` of an ordinary `bytes`; the core conformance cases pass.
- Left: a connection of `bytes` and so the lifted read.

## IDX-10

analyser: partial

- A slice of a `str`, a `bytes`, a list or a window selects core's candidate of `slice`, and one of a tuple is written out (EXPR-35, GEN-19f). A call by name on connections waits as FN-11 says. Tests: `slices`, and core's `slices`.
- Brackets on connections wait for each begin, end or step written as a connection of a type with no `?`. A begin or an end of `i64?` that is not valid is a null, and does not hold the call back (GEN-21h, condition 4, #3720).
- Left: a slice of a connection of an `atomic<list<T, N>>` finds no candidate, as any call of a function of a `list<T>` with one does not (#2455).

hgraph: done

- Calls the natives of `slices.h` through core's candidates. Tests: `slices_tests.cpp`, `demo.called_slices`, `demo.graph_slices`.

hgl-rust: partial

- Value code slices a `str` and a `bytes`. Over a connection `slice(text, 0, 1)` takes its
  ends, its step and `closed` as settings. Tests: `hgl_value_rules` against the cases of
  `slices_tests.cpp`, `a_slice_takes_its_ends`.
- A slice of a list is core's own, which takes the entries by a list comprehension (#5306).
- Left: a lifted slice with an end of `i64?` (#5517).
