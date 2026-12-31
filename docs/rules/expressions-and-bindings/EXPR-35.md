## EXPR-35

parser: done

- `x[a:b:c]` in an index is a slice, each part of which may be left out. A slice is no place to assign to. In its step `a::b` is a qualified name, whatever `a` is (UNIT-2, #3212). Tests: `slices`.

analyser: partial

- In value code and in a hook, a slice of a `str`, a `bytes` or a list is the call of core's `slice`, and one of a type of a program the call of its candidate (GEN-19f). A tuple's slice is written out as the elements taken, and a fixed list's, where a fixed list is expected, is the loop form over the positions taken (EXPR-17): its ends and its step are constants, and `x` is evaluated once. A fixed list's is a `list<T, M>` too for an operator's candidate whose parameter is one (GEN-5), a branch of an `if` among them, whatever stands in its other branch: each is held to the place (CTRL-10). So is an entry of a tuple, a list or a loop form, `pick((xs[:2], 0))` (EXPR-8, EXPR-9, EXPR-17), and what `ok` or `err` takes (ERR-2). A generic function's parameter written `list<T, 2>` is such a place too, and the list sliced says what T is (GEN-2). Units: `values/slices`, `values/slice_constants`, `values/sliced_operands`, `values/slice_walks`. Tests: `slices`.
- A constant step of 0 is `slice.step`, whatever the row's length, in an instance too where a generic argument gives it. A constant of a `T?` is read as its value, and a null one is `constant.failure` (ERR-9). A part that decides a tuple's elements and is no constant is `tuple.index`, or `connection.as_constant`.
- An end or a step that is rejected itself, as a name nothing binds or one used before its declaration, is the only report of its slice: no candidate is judged by it (ERR-9, #4631).
- Left: a slice of a tuple whose type is past the bound of a type's size (GEN-10) is `slice.unsupported`.
- A slice of a connection, or by one, is as GEN-21 has it (#3720).

hgraph: partial

- Tuple slices, slices of a fixed list as a fixed list, and slices of a pack run, in value code and in a node: they are the elements read one by one. Tests: the cheat sheet's `slices`.
- A slice of a `str`, a `bytes`, a window or any other list, and of a type of a program, runs as the call of its candidate, in value code, in a constant and in a node (#3720). Tests: `elements::called_slices_run_on_the_sdk`, which runs core's `slices` in brackets, 9,360 of them compared with Python's, `demo.called_slices` and `examples.slices`.
- A slice of a connection, or by one, runs (GEN-21h, #3720). A nullable tuple slice forwards invalid children while the tuple holds null (#3771). Tests: `elements::called_slices_run_on_the_sdk`, which runs `demo.graph_slices` and `examples.composition_slices`.
- Left: a slice of a connection of a `list<T, N>?`, a temporal value the target does not write (#2351), and wiring a nullable tuple slice without a runtime projection (#3935).
