## EXPR-17

parser: done

- Reads `[for pattern in iterable: expression]`, where the pattern is one name or two, as a `for` statement's (CTRL-12).

analyser: partial

- A loop passed to a function or operator with a `list<T, N>` input supplies `N` from its constant pass count. A fixed iterable can forward its generic size. A runtime bound supplies no count. Written lists inside a loop entry or a connected list supply their own counts independently (GEN-2, GEN-5d, #2466, #2087).
- Types each entry in the iteration scope. A fixed result gets the range's constant length or its fixed iterable's extent, which must agree with the destination after selection.
- When the iterable is missing, the body tree keeps the entry after the colon in the iterator's scope for name resolution. When the entry is missing, the iterable is read in the enclosing scope, so `[for item in item: ]` has no `item` there.
- In an operator's public input pattern, a comprehension entry can keep a fixed list extent where the pattern omits it. The candidate still checks its own extent (TYPE-10, GEN-8).
- A range in a forwarded body uses its enclosing instance's fitted bounds when the body is read again (GEN-7).
- In composition, a range, an ordinary fixed-size list or a constant collection binds ordinary values. Ordinary entries then make an ordinary list, fixed where its place asks for one. A connection in the entries or a fixed-list connection as the iterable makes a fixed list connection.
- Takes the pass count from a fixed list type, a constant range, a constant literal or a module constant with written entries (UNIT-13). Counts set members and dictionary keys where EXPR-9 can establish their identities. Checks generic keys for duplicates and determines the count in each instance (GEN-7 I6).
- Expands a struct comprehension in field order, with one constant name and an optional value per pass. The layout supplies the fixed count. Entries share a type, and an empty layout needs an element type from its place, which `any` cannot supply (EXPR-9, CTRL-12, #2485, #4359).
- Binds one name over a list, a set or a range, and two over a dictionary, as a `for` statement does. The wrong number of names is `type.mismatch` (CTRL-12) at the iterable.
- In value code, a dictionary literal with constant keys gives the loop form its fixed extent. So does a module constant read by its name, directly or through constants that only name it, where its value is a written list, or a written set or dictionary whose members or keys have identities EXPR-9 can establish (UNIT-13, #1734). A constant whose type is a `list<T, N>` gives its N. A list, set or dictionary constant with neither gives no count: the loop makes a list with no size, and a place that takes `list<T, N>` rejects it (TYPE-10). In composition the values must also be compile-time constants (GEN-8c).
- In composition, over a range with a bound that is no compile-time constant (#2605), a `const` parameter of a list, set or dictionary, a call of a value function that gives one, or a literal with an entry known only when building the graph, the count is known only when the graph is built. The loop gives `list<T>` with no size: a connection where an entry is one, else the ordinary list. A place that takes `list<T, N>` rejects it with `type.mismatch` (TYPE-10). An iterable that awaits selection, or a nullable one, is counted, its names checked (CTRL-12) and a fixed result fitted in the instance (GEN-7).
- Over a connection whose members change, or of a tuple, the loop is `for.sequence`, whatever its place expects (CTRL-15).
- Over a constant range whose entry needs the name as a constant, the entry is typed in each pass, and the list is the one its entries make written out (CTRL-16, #1277). A range bounded by the name of an enclosing pass, `[for j in 0..<i: ...]` in `for i in 0..<3`, has its count in each pass.
- Left: constants the constant reader cannot evaluate keep `list.size`.

lowering: partial

- Where the count is known only when building the graph, the step's entry has none, and gives the connected `list<T>` (#1327).
- Lowering makes an `Each` step with an entry for fixed lists of connections over ranges, fixed list connections and ordinary collections of known size. The source runs once and the pass supplies one connection per entry. At every nesting level the return check visits the source and skips the entry when the extent is zero (CTRL-5, #3833).
- Reads in the entry tail and in ordinary branches count when checking whether a binding escapes a temporal `switch`. This includes nested case declarations, captured reduction inputs and store injections (UNIT-12, CTRL-15, FN-14, RED-5, CAP-6). A refused branch keeps its `CASE_BINDING` diagnostic and skips its result expression (CTRL-13, #3489).
- Left: a composed comprehension without a supported fixed size, and one over a connection without a fixed size, are reported (`COMPOSED_LIST_SIZE`, `COMPOSED_SOURCE_SIZE`).
- Left: a return to the enclosing graph needs the remaining passes and graph continuation (CTRL-5). Lowering reports `COMPREHENSION_RETURN` (#3833).

hgraph: partial

- Builds growing and fixed ordinary lists (`emit/lists.rs`).
- In a hook, a comprehension over a list or dictionary containing plain abstract children binds each child as a statement loop does. It checks the selected source before iteration and reads fields on demand (TIME-1, TIME-9a.3, `given.iteration`, #4412).
- Writes the ordinary `list<T>` a loop gives over a count known only when building the graph, built while the graph is built, and the connected one, whose elements are the connections the passes give (`hglrt::made_list`, EXPR-9). With no pass it is the constant empty list.
- Visits a stable list or dictionary place in place and holds a snapshot where its entry changes the place (CTRL-17). A dictionary binds its key and value by one structured binding.
- Temporal conditionals and switches in an entry capture that pass's range binding or list child.
- Cold constant initializers and field defaults keep their comprehension bindings. The target visits the source's extent and checks the count before constructing a fixed result.
- At zero passes a constant publishes the empty temporal list once (TIME-7).
- Left: the forms the `lowering` entry reports.
