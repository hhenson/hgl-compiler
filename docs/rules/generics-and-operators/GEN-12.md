## GEN-12

analyser: partial

- Among the candidates a named call admits in a value function, each of the operator's parameters is compared with the other candidate's part for part: a concrete type or a structure over a bare variable in the same place, and a sized list pattern (`list<T, N>`) over an unsized one (`list<T>`) (TYPE-10); a candidate as specific everywhere and more in one place outranks. Two different concrete types in one place prefer neither candidate, so another place can still decide (GEN-5e, #2168)
- A value written in a type, a list's or window's size or a struct's argument, outranks a generic value parameter in the same place, and a list that writes no size is less specific than either. A constant's name writes its value. Two that write one value tie (GEN-5n, GEN-12a, #2416)
- A candidate's generics are bound in declared parameter order
- A named function call preserves declared parameter order when an earlier graph argument settles in an instance (GEN-7).
- A callback result explicitly absent is more specific than one that can bind to none (GEN-1), except when GEN-5 prefers keeping the value of an anonymous callback's body. The inputs still take part in the comparison.
- Two function types of one kind and arity that both give a result, or both give none, are compared part for part, each input and then the result: `fn(i64) -> R` outranks `fn(T) -> R` (#851). One with a reflected pack is not
- A `ref` mark adds no priority: candidates are compared by their types, which hold none (FN-16)
- A repeated variable counts once: where two admitted candidates are as specific in every place and the earlier rank steps leave them, the one that writes one type variable in places where the other writes independent ones outranks it, at the top of a parameter or inside its type, in either declaration order and with no declaration tie warning; `rel<T>(a: T, b: T)` is selected over `rel<A, B>(a: A, b: B)` for `rel(1, 2)`, and the second alone takes `rel(1, "x")`. Different fixed arguments, sizes, window bounds or unrelated parents prevent sharing from deciding a tie. A concrete place still outranks a variable first. Where each shares variables the other does not, neither outranks (owner ruling `q-cfbf4330`, hgl_spec#393 GEN-12b; #1367)
- Left: temporal bodies; a type pack or a value parameter written twice is not counted as repeated
