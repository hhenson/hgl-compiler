## COLL-1

analyser: partial

- For FN-20, `len` counts characters of a `str`, list entries, distinct set members and dictionary keys (`known_constants.rs`, tested in `expected_calls.rs`). The same reader handles Core's private `_list_len`, `_set_len` and `_dict_len` (#5147). Projected keys and `bytes` remain unsupported.

hgraph: done

- `len` of a list, a list of a fixed size, a set, a dictionary, a `str` and a `bytes` (#1337).
- The three private collection lengths bind the same size providers, including
  the window view for lifted list length (#5147).
- `len` of a set or a dictionary input copies nothing (`hglrt::len_input`,
  #5348). A dictionary's entries with a value are counted in each call, as
  hgraph keeps no such number (#5368).

hgl-rust: partial

- The shared cases check `len` of text in Unicode code points and bytes in
  octets. Emission for these types waits.
- Value code reads the length of lists, windows, sets and dictionaries. The
  three private collection lengths use the same readers (#5147). List length
  lifts over windows, and that of a set, a dictionary (#5199) or a growing list (#5215) over
  its connection.
  Other lifted collection lengths still wait.

## COLL-2

hgraph: done

- `has` of a dictionary (#1337). For abstract children, check the parent and
  probe the requested entry for validity (TIME-9a.3, #4824).
- `has` of a dictionary input whose key is a scalar or an enum is one lookup
  (`hglrt::has_input`, #5348). Entries that are structs, tuples, lists or windows
  are each checked first, as a whole read checks them (TIME-1), with no copy of
  a position or a sample.

hgl-rust: partial

- Ordinary dictionaries use a key-to-position index for lookup, assignment
  and removal in locals, state and cache (#5363). TYPE-1 excludes `f64` keys.
  Projected keys remain unsupported (TYPE-25).

## COLL-3

hgraph: done

- `has` of a set (#1337), and of a set input with no copy of it where its
  members are scalars or enums (#5348).
- Core's private `_set_has` uses the same lookup, including for an `any`
  key passed by a value map (COLL-11, CORE-11, MAP-11, #5127).

hgl-rust: partial

- Ordinary sets keep a position index across reads, insertions and removals
  in locals, state and cache (#5363).
- Value code uses the same membership lookup for `has` and `_set_has`
  on a local set or through an input view (#5127), and a lifted `has` of a set or a
  dictionary (#5199). `any` keys remain unsupported.

## COLL-4

hgraph: done

- `remove` of a dictionary and of a set, through a `var` place as `append` (#1337).

hgl-rust: partial

- `remove` from a local (#5199) and from a place inside one (#5212). One that a nullable
  leads to remains unsupported.

## COLL-5

hgraph: done

- Lifted `len` and `has` in a graph, and `remove` rejected with a connection (#1337).

hgl-rust: partial

- Lifted `len` and `has` of a set or a dictionary of scalars, and of a dictionary of
  structs, tuples or fixed lists, which waits until each entry is whole (#5199).

## COLL-6

analyser: done

- Binds `entry in values` to `in_(entry, values)` for lists, sets, dictionary keys and dictionary entries (#1339).

hgraph: done

- Uses the selected core function in value code and lifted calls (EXPR-21, FN-6). The values cheat sheet tests collection membership and ticks from either operand.
- The pinned core scans the set in `in_` pending hgl_core#950.
- Of a set or a dictionary input, `key in x` is the lookup of `has`
  (`hglrt::in_input`, #5348). An entry, `(key, value) in x`, reads it whole.

hgl-rust: partial

- Value code asks a list, a set, and a dictionary by its key and by its entry. Tests:
  `a_dictionary_read_gives_a_result`, `a_set_is_asked_for_a_member`,
  `membership_calls_the_candidate_of_each_collection`.
- Left: a lifted `in_` (#5517).

## COLL-7

analyser: done

- Evaluates `make_set_` and `make_dict_` in value code and lifts them for connection entries or keys (#1597).

hgraph: partial

- Emits `make_set_` and `make_dict_` whole publications and set deltas (#1597).
- Left: a member or a key that is or holds a `list<T, N>`, a `timezone`, a `zoned_time`, an `any` or a `tuple<>` is declined (`emit/keyed.rs`, TYPE-1).
- Left: a dictionary whose values are a nullable struct, tuple, list, set or dictionary, `dict<str, list<i64>?>`, has no temporal value, whatever its key (`entry_form` in `emit/keyed.rs`, `entry` in `emit/nullables.rs`, TYPE-9).

## COLL-8

hgraph: planned

- `+` of two lists or dictionaries, and of a list and an entry, is core's HGL, which runs as any. So are two sets, and a set and a member. The cheat sheet's `collections_in_value_code` runs them.

hgraph and hgl-rust: partial

- Provide the private `_set_insert` value native ahead of the core pin (#4950).
  It inserts into the local set's own storage. The core candidate still uses
  its HGL implementation.

## COLL-9

hgraph: planned

- `-` of two dictionaries, of two sets, and of a set and a member is core's HGL, which runs as any. The cheat sheet's `collections_in_value_code` runs it.

## COLL-10

hgraph: planned

- Lifts the candidates of COLL-8 and COLL-9 (hgl_core#751).

## COLL-11

hgraph: partial

- A set and a dictionary keep the first value of a key and compare a key by its declared parts, in literals, `has`, `remove`, an index and an assignment (#3966). Tests: `demo.selected_keys`, `key_parts_tests.cpp`.
- Left: `+` and `-` of two collections, and `make_set_` and `make_dict_` called by name, are not tested with such keys.

hgraph and hgl-rust: partial

- The private insertion preserves the first equal member and leaves earlier
  snapshots unchanged (#4950). Runtime tests cover atomic list payloads and
  member types with equality on one field. None covers it with a key that goes
  by parts (TYPE-25, #3966), which hgl-rust does not write yet.

hgl-rust: partial

- In value code a key can be a tuple, a struct or a nullable or a list in one, compared by all its
  parts (#5199). A connection takes scalar keys alone.
