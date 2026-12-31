## EXPR-9

parser: done

- Brackets delimit a sequence whose entries are all values or all pairs. Braces delimit a set when an entry is followed by a comma, or a keyed literal when followed by a colon. `{,}` and `{:}` are the two empty collection forms. `{}` and `{a}` remain blocks.

analyser: partial

- An inferred struct keeps nested empty brackets until a sibling supplies the field type. A complete tuple key is checked at the literal even when a sibling waits for the graph instance. The instance checks newly inferred set and struct keys. A complete dictionary entry before or after a sibling can type a null inside that sibling’s nested tuples and collections. Without a place or such a sibling, the null needs a type (GEN-7, TYPE-1, TYPE-14, #3115).
- Brackets are always a list, and a set or a dictionary stands in braces. Left: the entries below that read brackets as a set or a dictionary are the earlier rule, which the compiler follows until #4062 and #4064 (hgl_spec#699).
- A sequence of values is a list or a set by the type expected, and with none a list of its values' one type, nullable when a `null` is among them; entries of two types, and entries that give no type, rejected
- A list inferred in composition with a connected entry keeps its fixed length through a binding, even when an entry becomes a connection only after generic selection. Ordinary entries in it count as constant connections (TYPE-10, GEN-7, #2087).
- An inferred list with unfinished entries keeps its element type open until graph specialization can join them and widen eligible literals (EXPR-5, GEN-7).
- Brackets given to a function's parameter or a struct's field of `set<T>` or `dict<K, V>`, at any depth of its type, are that set or dictionary, and their entries say what `T`, `K` and `V` are (GEN-2, #1317, #1318). Empty brackets, `{:}` and `{,}` leave nested collection types to nonempty entries or branches beside them, in either order (#3080, #4068). Brackets with no entries reject there too where the call is an operand, as in `in_list([]) == 1` (#729). In a generic graph brackets with an entry that settles late are read so in the instance (GEN-7, #2641). Left: an operator's candidate (#1316). Tests: `generic_arguments`, `late_arguments`.
- Bracketed colon entries in an ordinary list abbreviate ordered tuples, including repeated first elements. A dictionary context reads each key and value as its declared type.
- Braces give a set or dictionary its kind. Their contents and the surrounding type determine the member, key and value types. An empty set or dictionary requires these types from its context.
- A generic call reports an invalid collection key once, including when a nested brace literal already reported the same fault in its argument. Unary and binary operators wait for graph entries that determine a braced collection's type. Deferred calls and constructors identify the argument with the faulty key. Each report covers one matching literal, even when two literals in a tuple have the same key error. A braced dictionary in an incompatible pack position reports the type mismatch (ERR-9, GEN-7).
- A keyed brace can construct a known concrete struct with bare field names, with the same field defaults, validation and written evaluation order as a named construction. A dictionary evaluates bare keys as expressions.
- A named function's empty sequence argument takes the parameter type when another argument supplies the missing type in a graph instance (GEN-2, GEN-7).
- An inline operator argument uses a list reading before an admitted set reading (GEN-5). The public parameter can supply a set directly, including through a written type argument.
- A literal a dependent argument pack captures takes the one type the candidate's `each arg in arg_keys(As) { As[arg] in {...} }` admits that it is a value of (GEN-17, MAP-2).
- A dictionary key or set member already known to repeat when its source is checked reports at the later occurrence, with the first as a related location (`dict.duplicate_key`, `set.duplicate_member`, UNIT-13).
- In a trace, timed pairs have explicit publications. `_` is admitted in a dense
  trace and rejected in a timed trace or ordinary sequence (EXPR-8, TST-7).
- A connection of `signal` or `signal?` as an entry of a list of which no element type is expected, `[tick, tick]`, rejects at each such entry with `signal.position` (TYPE-12), and the entries are not judged against one another; where a `list<...>` is expected it is `type.mismatch` (EXPR-5). So does one as a key or a value in braces, `{tick: 1}` (#1584). From hgl_spec#359, ahead of the pin. An instance that binds an entry's type parameter to `signal` rejects at the call that makes it (GEN-7, I11).

lowering: done

- A list literal of connections wires each entry in order to its own list position, one with no size in its type too.
- A dictionary written with ordinary keys and a value that is a connection keeps each key beside the connection it holds (`Parts::Keyed`). A set with an entry that is a connection, and a dictionary with such a key, are EXPR-33's calls.

hgraph: done

- Writes list, set and dictionary literals, and sequence-of-pairs where a timed trace is
  expected.
- A set retains a member once if two value-dependent entries turn out to be equal.
- A dictionary literal whose keys the compiler cannot tell apart holds the value written
  last for a key (`dict_of`'s `insert_or_assign`).
- Writes a list of connections as a structural port where its type has a size (#1327). hgraph has no such port of a growing list or of a dictionary, so one node holds the children of each and gives each the changes of its connection in the same cycle (`hglrt::made_list`, `hglrt::made_dictionary`). The list has its elements from the first cycle in which one is valid or holds a key. The dictionary has every key from when the graph starts (#1584). A child with a dictionary in it is watched for its keys too, which change with no tick of it where they have no value (`hglrt::key_ticks`, SET-1), also as a sibling ticks and while the child has no value (#2919).
