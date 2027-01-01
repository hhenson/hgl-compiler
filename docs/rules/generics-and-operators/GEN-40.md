## GEN-40

parser: done

- A mesh's key may name its parts, `atomic<Instrument> with key {type, .id}`. A candidate's may not (#3884).

analyser: done

- A key or result pairs size parameters by declaration, even when an implementation swaps the names. Only independent options bind by name. A concrete `T is Leaf` bound leaves one type when checking whether a candidate replaces a block (GEN-3e.3, `meshes`).
- Check the parts as those of a `subscribe`'s key (SVC-42). The body, the callers and the candidates have the plain `atomic` (TYPE-25.7, #3884). The parts do not change which implementation a struct takes.
- `mesh.key_struct` warns once at a key that names parts without `type`, and names each candidate for a struct below the key's (tests in `meshes.rs`).
- A mesh's candidates are checked where they are declared, with the key in the selector's place. A key that is the `atomic` of an abstract struct is narrowed as a selector is. Any other key is taken as the mesh declares it, and beside a block a candidate that restricts no generic argument is `impl.default` at its name. To repeat what the mesh requires, or to require what every argument meets, as `N == N` or `on in {true, false}`, restricts none. A node that repeats an operator requirement of a graph does restrict, as only value candidates answer it (GEN-16b). No candidate declares `path` (MESH-9, tests in `meshes.rs`).
- Each program has a table for each set of generic arguments that it asks with, the one that a `dispatch` has. By struct it holds a choice for each concrete descendant, and the block for a struct that the program does not know. For any other key it holds one implementation, whose key is the very type of that set and no parent of it. `impl.missing` and `operator.ambiguous` name that set at the program's entry. An ask in an implementation counts as a call and ends the search for rounds (GEN-39d, GEN-39g, tests in `meshes.rs`).

lowering: partial

- `hgl_lower::meshes` reads the table of each program, with the graph of each implementation that it can choose. Of a call of a dispatch it follows only the implementations that the argument's struct allows (GEN-39e.7). The monomorphisation pass makes a generic block or candidate for the arguments that take it, and for no others.
- Left: the instances that wiring lays out, and their bound (#3905).

hgl-rust: planned

- Fail the member with `impl.unmatched` for an unknown struct without a block, and bound the instances (#3905).
