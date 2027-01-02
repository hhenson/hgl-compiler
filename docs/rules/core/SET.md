## SET-1

hgraph: partial

- The value candidate gives the dictionary's keys. The temporal candidate projects hgraph's key set, which publishes membership changes and is silent on a value-only update. Of a dictionary that can be given for another it is a set of its own, so a change to one with the same keys is silent too (TIME-7, TIME-10, #2060). A reader that is given another set is sampled.
- The keys of a map's result include those of children without a value, also while the result itself is invalid (MAP-10, #2043). A child that clears its value leaves them silent (#2192).
- A fixed read through a moving write follows key changes in the selected fields at every depth. An invalid mapped list keeps positions with silent keys. So does a copy of an invalid growing list inside another collection or struct (`demo.made_of_connections`, #2919). Switching to an absent entry clears even the keys whose children never published (`given.held`, #4054).
- Core's private `_dict_keys` binds to the value candidate's provider.
- In a hook, `keys` of a dictionary input copies the keys and no entry (`hglrt::keys_input`, #5348).
- Staged dictionaries of atomic structs keep keys silent when a whole write
  cancels or a clear restores the same membership (#1812).
- An invalidation is not restored in its evaluation (TIME-7). A dictionary
  published again in a later cycle is a fresh publication, its keys among it.
- Boolean-keyed dictionary cases cover both membership changes and silent value-only updates on the SDK.
- A captured key set, direct or through an HGL graph, publishes the same changes and is silent on a value-only update (ERR-7, #897).

hgl-rust: partial

- `keys` and `_dict_keys` in value code (#5199).
- `keys` of a connection is a node of the engine, for a dictionary with entries of any type (#5303). It ticks as a key comes or goes, also one of a mapped child with no value (MAP-10), and is silent on a change of a value. Left: a dictionary that the target does not write as a connection.

## SET-2

hgraph: planned

- #370.

## SET-3

hgraph: partial

- The runtime and the lowering have both candidates, ahead of the pinned core. Nobody can call `difference` until the pin declares it (hgl_core#282, #6066), and core's ten cases run from then. Until then `examples.collections` is a pending module of the analyser corpus.
- `difference` of two ordinary sets is a value, in a graph too. The temporal candidate evaluates once on a wake from either set, after both have settled, and compares with what it holds. The first wake publishes, even an empty set. An input that is not valid has no members, and an unchanged result is silent. The temporal result takes the value that the first set holds as a member enters.
- An ordinary set beside a connection is wired as a constant of the type that the call gives `set<T>`, also where the call is captured (FN-3, ERR-7).
- Left: which of two values of one key the result holds. No test covers entry after the second set loses an equal key with another value, nor silence as the first set switches to one. The target compares keys by their declared parts (TYPE-25, COLL-11), so both can be tested now (#6066).
- With that pin `difference` becomes a prelude name. A module that declares its own is then rejected (`name.duplicate`, UNIT-12) until it renames it.
