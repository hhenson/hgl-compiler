## MAP-1

lowering: partial

- Turns the selected callback of a map into a child graph for each key or position (`hgl_lower::wire::mapping`). A map of a function that gives no result is a statement (#3149).
- Gives each child a function passed whole as an argument that is no input of the child, with what it captures as inputs or configuration (FN-14, FN-17, #2720). A child written in place takes none, as only a declared parameter has a function type (FN-17a). Left: a function that the checker still defers is reported (`MAP_DEFERRED`).

hgraph: partial

- Fixed-size list `map` runs its HGL candidates. C++ wires a keyed map over one or more split dictionaries and sets, and a positional map over one or more split growing lists, each of a function with a result or with none (#3149).
- Left: a function still deferred by the checker (`MAP_DEFERRED`). Named children take whole functions and their captures (#2720, `demo.given_functions.hgl`).

hgl-rust: partial

- Generated code has the keyed form, over dictionaries and sets, and the form by position, over lists of scalars that grow, of a function with a result or with none: one child graph, wired once (`hgl_rust`'s `graphs::maps` and `graphs::map_forms`, #4736, #5192). Tests: `tests::maps` and `generated::maps`.
- Left: a list whose elements are no scalars.

## MAP-2

analyser: done

- A bare operator or generic function prefers the collection member when its type fits the call. A known type can require a less specific whole-collection reading. The candidate's declared membership supplies both possibilities, and the call still splits an input (GEN-3, FN-17, MAP-3).
- An inline list or dictionary argument takes the one type its candidate's `each` membership admits that it is a value of: whole where it is its parameter's type, split where it is a `dict<K, P>` or `list<P>`. An empty literal takes its callback parameter's type, and an integer literal can widen to an `f64` member (EXPR-5, EXPR-9, GEN-17).
- Over lists of one fixed size, in the form with a result and the form with none (MAP-7), the body's `at_position<Ps[arg]>(args[arg], i)` is core's private selection, which the compiler reads: a whole argument, a function included, is given to every child, and a split one gives its entry at `i` (FN-17, hgl_core#322). The instance is written with the function in place, and what it captures as parameters (#2720).

lowering: partial

- A `set<K>` splits for a parameter that is a K, an `atomic<K>` or the `T?` of one (#4519).
- Gives each map child's inputs after splitting, and the whole inputs every child takes (`hgl_lower::wire::mapping`).
- Tracks which split dictionary arguments feed reference readers through the callback, including nested keyed maps and a reader of just a projected dictionary entry or tuple position (EXPR-7, FN-16).
- A callback's parameter of `T?` takes a whole `T`, and splits a `dict<K, T>` or a `list<T>`. An ordinary `T` widens on the child's call (#1562). An omission-only input binds directly when its built-in shape or the fields of a struct in it, as in `Box<atomic<Quote>>?`, establish that it is non-ordinary (TYPE-12, TYPE-14, #3294, #4107).
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- A fixed-size map binds positional and named inputs, splits the fitted list inputs, and supplies whole inputs to each child. An explicitly specialized operator can supply the callback's member types (FN-17). An omitted callback input uses the callback's default (FN-8, UNIT-8).
- The native keyed map binds the callback's checked arguments, passes the selected entry from each split dictionary, and gives each whole input to every child.
- A split set is the dictionary of its members, a node's own (`map_members`). A member ticks as its child starts or as it enters, and not where the same member stays as the set comes to be another one (#4519). Tests: `demo.map_over_sets.hgl`, `keyed_tests.cpp`.
- A set whose members are sets splits alike, each set the key of its child (TYPE-1, #4519).
- Switching a split dictionary samples its held entries once, including equal values. Ordinary writes reach only the changed entries (END-2, END-5, TIME-10, #2061).
- After a switch a child reads the keys that the new set or dictionary holds, also in a set or a dictionary inside a member or an entry whose keys go by parts, with a value or without (the language's TYPE-25, SET-1, #3966). Test: `demo.selected_keys`.
- Left: after a switch of a growing list, a child reads the first value of such a key at a position, not the one that the new list holds (#5040).
- A split given to a `ref` reader carries the selected dictionary entry's designation into the child (END-10, #2061).
- A positional map binds each split list's element at the child's position and passes whole inputs unchanged.
- A callback reads a part of a struct, tuple or fixed list made of separate connections, captured or given whole, also in a branch that takes one made outside it (EXPR-7, EXPR-9, EXPR-15, #2617, #2049).
- A fixed-size map gives a whole tuple, struct or fixed list, or an entry of a list of them, to a value function's parameter of `T?`, which waits for its parts as FN-11 says (TYPE-14, #1564). Tests: `demo.map_nullable_wholes.hgl`, `whole_forms::a_fixed_map_gives_a_whole_composite_to_a_value_function_unwidened`.
- A keyed child is given a function whole, with what it captures (FN-14, FN-17, #2720). Test: `demo.given_functions.hgl`.
- Given to a node's or a graph's `T?`, such a whole value or entry keeps each part's validity and delta (TYPE-9, #2351, #2501). Test: `demo.nullable_widened.hgl`.
- Left: a function given to a keyed child that the checker still defers (`MAP_DEFERRED`). Bare operator selection is tracked in #776.

hgl-rust: partial

- Up to four arguments are split, `keys` counted with them. The others are given whole, as any connection that a graph has (#4524, #5192) or as an ordinary scalar (#4736). The callback is named or written in place.
- An entry is a scalar, a struct, a tuple, a fixed list, or a set or a dictionary of scalars. Each part of an entry ticks alone (TIME-1, #5192).
- A split set is the dictionary of its members, a node's own (`Wiring::members`, #5192). Tests: `graph::map_forms`, the golden `map_forms`.
- Left: more than four splits, and other types of an entry.

## MAP-3

analyser: done

- A call with only whole arguments reports `operator.no_candidate`.

## MAP-4

analyser: done

- An explicit key set supplies K. Otherwise the first split dictionary or set in callback parameter order supplies K, shared by the other split ones. The keyed candidate requires an injected parameter to have type K. The selected result carries the key type (`call_inputs`). A map with no result has that of its first split dictionary or set (#3149).

hgraph: done

- The child takes its key as a K, and a map whose children give an R is a `dict<K, R>`. One whose children give nothing but hold a client is keyed by the K of its first split dictionary or set. Tests: `no_result_maps::a_map_has_the_key_type_of_its_split_dictionary`.

## MAP-5

lowering: partial

- Keeps supplied keys and every written join in source order (EXPR-2, #4818) (`hgl_lower::wire::mapping`).
- Left: nullable `keys` connections, which need nullable set publications to switch the key set (#370).

hgraph: partial

- When `keys` is omitted or written as `null`, an inner join uses the intersection, an outer join uses the union, and a left join uses the first split dictionary in callback parameter order. An explicit nonnullable set takes precedence and has no children before it becomes valid.
- A written join runs once during wiring even with explicit keys or a single split (DBG-3, #4818).
- A split set takes part in the join as its own key set (#4519).
- A change of explicit set or split dictionary reconciles membership by key, independent of insertion order (#2061).
- Where the key goes by parts of a struct, or has or can have such a key in it, as a set of them, an abstract struct or an `any` does (the language's TYPE-25), a child of a join has the value that the first split argument to have the key holds as the child starts, also after a switch of that argument. It keeps it (#3966). A split set does the same. Where the set comes to be another one that holds another value of the key, a child that lives keeps its key, and each child reads the member that the set holds now (MAP-2). Test: `demo.selected_keys`.
- Left: the forms the `lowering` entry reports.

hgl-rust: partial

- All three literal joins of one dictionary use its keys (#4818). Several dictionaries and sets support each of them (#4736, #5192).
- Explicit `keys` are the first split of a left join, which no child reads. There are no children before they have a value (#5192).
- Left: a join that only wiring knows. It is refused over a fixed list too, where it changes nothing, as it is still evaluated once (EXPR-2, #5192).

## MAP-6

lowering: done

- Keeps split lists in parameter order and carries the join for multiple splits (`hgl_lower::wire::mapping`).

hgraph: done

- Fixed-size maps compose positions `0..<N`. One split growing list gives positions `0..<n` for its length n, as hgraph's list map does.
- A growing list returned by a keyed child keeps its positions on entry, loss of the last value and size-only changes, even while invalid. A positional map of a selected list observes the designation as well as the list (TIME-7, TIME-10, #4818).
- The result over positions is a copy that HGL's own node writes (`published_map_positions` for one split, `position_list` for several), as the result over keys is, so a dropped position is cleared as it leaves (END-10, #2342).
- For several growing lists, `position_entries` gives each split an integer key per position, including holes. `joined_map_keys` takes the intersection for `.inner`, the union for `.outer`, or the first split’s positions for `.left`. The `positional_joins` test in `docs/cheat-sheet/options.hgl` covers all three over both `list<i64>` and `list<i64?>`.

hgl-rust: partial

- The engine has a list that grows as the dictionary of its positions, and `Wiring::map_positions` splits one to four of them, with each join. A change of size alone ticks a result that has a value (TYPE-16, #5192). Tests: `graph::map_forms`, the golden `map_lists`.
- Left: lists of nullables and of what is no scalar.

## MAP-7

analyser: done

- Fixed-size calls preserve ordinary arguments for the callback's `const` parameters and reject connections there. Known values reach the child instance when specialization needs them (MAP-2, FN-1, FN-3, #4712). Tests: `position_selection`.
- A map over a dictionary, a set or a growing list rejects a connection given to a `const` parameter (`connection.as_constant`). It also rejects a collection split for one, even a fixed collection, as a child has its entry only when it starts (#5323). Test: `phases::keyed_maps_give_a_constant_parameter_no_connection`.

hgraph: partial

- A fixed-size map composes each position in the caller’s graph. Equal calls share one node (FN-3, #4818). A live map wires its function once, before the run, with its store calls and other ordinary work, also where no child is ever made (FN-3, FN-9, #2429). A child starts from that wiring on entry. Updating a key keeps its child. Removal runs the child’s `stop` hook. Re-entry in a later cycle starts a fresh child.
- A key enters the keyed map's result as its child starts, and leaves as it stops, whether or not the child ever published (SET-1, #2043).
- Common keys keep their children across switches. Changing only the explicit key set leaves those children idle unless another input wakes them (#2061).
- A split compares the selected dictionary with its own slots. A key lost by the old arm in the switch cycle stops its child then (`demo.map_child_changes.hgl`, #5359).
- A reference split loses validity when its source is invalid and has no
  keys. A valid empty source gives a valid empty split (SET-1, TIME-7, #3229).
- The joined length starts and stops children. A position that returns starts a new child.
- A stopping child sees the current value of a longer split when the join shrinks (TIME-5). A nested list keeps its positions while all are invalid (TYPE-16). Tests in `demo.map_no_result.hgl` cover both. A dictionary in a split list sends key-only changes through `KeyTicks` (SET-1, `demo.map_boundaries.hgl`).
- A direct scalar split in `stop` reads the current dictionary entry or list
  position, including a first arrival before gather. A continuing binding
  keeps the child's own sample time (MAP-8, TIME-5, END-6, #2151, #4998).
  A switch to another dictionary in that cycle changes the designation
  even when the price is equal (END-10, `probe.engine_order::equal_switch`).
- First arrivals of composite entries in `stop` remain unchecked.

hgl-rust: partial

- Dictionary members see current splits in stop, including a key that
  arrived before a failure prevented the host from running (TIME-5, #3796).
- Over lists of one fixed size it is wiring: a call of the function for each position, in the caller's graph. Lowering says what core's candidate gives each (`hgl_lower`'s `FixedMap`), and `hgl_rust`'s `graphs::fixed_maps` writes the calls (#5192). After a failure at one position the later ones wire nothing and do no ordinary work (ERR-17, #5310). Tests: `tests::maps`, `graph_code::a_position_after_a_failure_does_nothing`, the golden `map_lists`.
- Left: one that gives structs.
- In generated code a key that comes starts a fresh child, one that goes stops it, and one that goes and comes back in one cycle keeps it. A cycle evaluates the children with something new only (TIME-3, #4736). Tests: `generated::maps`.

## MAP-8

hgraph: partial

- A keyed map with an outer join, left join, or explicit keys leaves a split input invalid while its selected key has no entry. A `ref` reader also sees an invalid input until the entry appears (FN-16, END-10, #2061).
- A split set that lacks the key gives an invalid input in the same way, until the member enters (#4519).
- A lifted child takes null for a missing entry at a parameter of `T?` (FN-11, #1562).
- For `.outer` and `.left`, a shorter split supplies invalid positions until it grows.
- A left join keeps child state when a peer position leaves and returns, including a switch to a shorter list (`demo.map_no_result.hgl`, `demo.map_boundaries.hgl`).

hgl-rust: partial

- With an outer join, a left join or explicit keys a child sees an entry that is not there as invalid (#4736, #5192). A scalar split entry tracks presence for `ref` readers and followed ordinary inputs (`NamedLink::Split`, #6050). Tests: the goldens `maps`, `map_forms` and `map_lists`, `graph::refs::split_refs`, and `generated::references`.
- Left: a composite split entry that a member can lack (goes through `OwnLeaf`), and a `ref` result that samples a missing-capable scalar split entry (would not expire on removal); each is refused with its place (`hgl_rust::designations`, #6050).

## MAP-9

analyser: partial

- A keyed map, or a native map over a growing list, rejects a callback whose selected key parameter is `const`, because the child's key or position is a connection (`connection.as_constant`, FN-1).
- Over a list the selected parameter is an `i64`, the position: core's candidates require it, and a callback with another type there has none (`operator.no_candidate`).

lowering: done

- Gives the callback's slots in parameter order, the key's among them (`hgl_lower::wire::mapping`).

hgraph: partial

- A fixed-size map supplies each child's position to the default `key` parameter or the renamed parameter. The supported keyed map supplies a key connection when the child starts, regardless of the parameter's position.
- The positional map over a growing list supplies the position as an `i64` connection when the child starts.
- Left: Key injection in the remaining native forms remains in #370.

hgl-rust: partial

- The parameter that `key` names has the key, a scalar (#4736), or the position, an `i64` (#5192).

## MAP-10

hgraph: partial

- Fixed-size results hold the children's publications. A callback with no result runs at each fixed position, and the map gives no result. A failure that leaves a child leaves either form. A fixed list of size zero has no child to run, and both fixed-size forms give the empty list (#829).
- A native map of a function that gives no result, by key or by position, gives none: hgraph's `map_sink_` runs its children. Its joins, `keys`, captures and child lifetimes are those of a map with a result (MAP-5 to MAP-9, #3149).
- The native keyed map holds an entry for each live child. The entry has no value until the child first publishes, and that publication fills the entry a reader may already follow (TIME-10, END-9, hgl_core#640, #2043). `all_valid` counts it unless it is optional (END-7), and a whole read leaves it out.
- The result is valid while it is empty or a child has a value (TIME-9). A start or stop of a child without a value does not tick a valid result (TIME-7). A result whose last value leaves while a child stays becomes invalid, which wakes its readers without a tick (TIME-3). When the last child stops it publishes the valid empty dictionary.
- A key without a value that comes or goes in a row, or in a dictionary inside a child's list, struct or tuple, reaches each copy of it in that cycle, also where a map splits what a switch or a `ref` result gives (#2507). It ticks no reader of the rows (END-5).
- The entries without a value pass through nested maps, a second map, a `ref` reader and a switch. A branch of a switch starts without the keys of the branch before it, in a struct, a tuple or a list too, and where it gives a part of a node's output (CTRL-2, CTRL-3).
- A child failure propagates.
- A live child can return a field of a local node or the value of a growing-list element (EXPR-7, EXPR-9).
- A child that clears its value keeps its key and its entry, which is invalid until the child publishes again. The dictionary's delta names the key in `removed` while another entry has a value (TIME-7). With none left the result is invalid (TIME-9). A second map, a join and a `ref` reader over the key keep their children, and a held window reader sees the next arrival (TIME-10, hgl_core#678, #2192). Under explicit keys, a pass-through child whose split entry leaves clears in the same way (MAP-8).
- On first publication or republication, the dictionary holds the child's
  window history and carries any arrival of the child's own. A change of
  binding samples the new collection's windows. A forwarded window loses
  its history on withdrawal, including in a list position or dictionary
  entry that stays live. A gap in a sampled collection cancels the old
  window's expiry. When a whole row leaves, the enclosing list's delta
  reports its position (CTRL-2, END-3, END-4, END-9, TIME-7, TYPE-16c, #2035).
- Switching a live key to a fresh window discards the old history and
  expiry, even an exit due in that cycle. A continuing window keeps its
  departures and arrivals (CTRL-2, TYPE-11, END-9, #2177).
- A positional map over growing lists gives a list entry for each child. A forwarding node publishes a pass-through child's in-place removals and later updates without changing the size (TYPE-16c, hgraph#2194). The result is valid and empty from an empty input, silent on a repeat, and a child's growing-list result is an element. The tick, validity and value rules are checked in core's `tests/conformance/runtime/growing_list_map.hgl`.
- Left: other native result shapes (#370).

hgl-rust: partial

- The hand-wired dictionary tracks membership separately from value publication and loss. The hand-wired `map` publishes its result in it, for keys of `i64`, `str` and a struct. Tests: `host::tests`, `graph::keys`, and `keys.hgl` against hgraph's record.
- Generated code gives an entry for each child, with no value until the child gives one (#4736). A child that gives on an input as it is has a node that copies it. A result with parts is put together by a node, and its parts tick and lose their values alone (`Wiring::owned_parts`, #5192).
- A function with no result runs in each child, and the map gives nothing (#5192).
- Left: a trace of a dictionary of sets or dictionaries.

## MAP-11

hgraph: partial

- Value `map` runs core's HGL (#2513). The fixture
  `private_natives::private_calls_bind_the_value_providers` passes an `any`
  dictionary key to the callback and checks emission of the private set
  lookup (#5127).
- This fixture leaves positional maps, joins across inputs and missing
  entries untested.

## MAP-12

hgraph: partial

- The members of a `map` run in the order hgraph has them, which is one of those the rule leaves open.
- A member that fails under a `capture` ends the part (ERR-8). The case `members_in_the_part` of the golden `captures`, which `records::captures_on_the_sdk` runs, gives no other member an input in that cycle, so it holds whether or not the others run.
- Members that print in one cycle each give whole lines, in either order (`child_sinks`).
- Left: no test has two members that fail in one cycle.
