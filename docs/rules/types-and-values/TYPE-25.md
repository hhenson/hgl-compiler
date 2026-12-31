## TYPE-25

parser: done

- Collection keys, nested holders, generic and materialization arguments, and the keys of a `subscribe` and a `mesh` accept `with key {type, .what.id}` (#3884).

analyser: partial

- Check repeated and overlapping parts, field paths, terminal field stability and collection identity. Loop bindings, dictionary indices and collection entries use ordinary values. Generic substitution carries parts through key positions (#3884).
- A struct argument that its struct uses in a key, the `Bond with key {.id}` of a `Bucket` with a field `items: set<T>`, gives a call's T its parts, after a plain argument too. A struct that does not use it is the plain one in an operator's result as in a function's (conditions 7 and 8, GEN-2b.8, #4432). A listed result whose key names a part that the type lacks is passed over (condition 3, GEN-1a.3, GEN-5c.5). Tests: `types::a_struct_holding_a_key_decides_its_parts`, `types::an_impossible_key_is_no_listed_result`.
- A call in the body of a generic function or a candidate gives its callee the key that the instance has, parts included, through any number of helpers, in core's `+`, `-` and `map` too. A `list<K>` in an instance has no parts, so a callee that takes K from one has the K that the declaration gives it (condition 7, GEN-2b.8, GEN-7, #4552). One case waits: a call without a spread, inside the arguments of a call with one, that takes K only from a `list<K>` can still lose the parts (#4595). Tests: `types::a_helper_of_an_instance_keeps_the_parts_of_its_key`, `types::a_list_of_keys_gives_a_helper_the_key_of_the_instance`, `types::each_field_gives_a_helper_its_own_type`, `types::a_pack_gives_a_selected_candidate_the_parts_of_its_key`, `types::core_joins_collections_by_the_parts_of_their_key`.
- EXPR-9, EXPR-22 and TYPE-16h compare constant keys by their declared parts, including nested fields, null paths, constructor defaults and the type that an `any` contains (TYPE-8). A mesh's key without `type` can warn `mesh.key_struct` (GEN-40).

hgraph: planned

- Compare and hash by the selected parts, retain the first value, and carry those rules through deltas, traces and subscriptions (#3966).
