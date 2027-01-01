## GEN-7

analyser: partial

- GEN-7a, EXPR-9. A dictionary entry can supply a fixed tuple position while another position waits for a graph instance.
- Left: a `T?` or a `result<T, error>` read where a T is expected (#2223), a type equated with one that holds it, `P == T && P == list<T>`, which is not found to leave nothing, an equality of two types neither of which is a parameter, `list<T> == list<U>`, equal sizes or value arguments that are both computed, `N + 1` and `M + 1`, or are an `f64`, a conversion whose own parameters have more than 4096 combinations of equal types, which is refused, a bound stated only of a pack member, and an operator's candidate, which GEN-7b judges.
- In an undecided run (a call whose argument types settle only after an earlier operator selects), an unqualified named call whose constructor arm supplies its name is selected, and its result typed, once its arguments settle; one with no constructor arm stays deferred.
- A part of a callee's `requires` fails where the caller's `requires` states its opposite: `requires N != 0` proves `!(N == 0 && M == 0)` of a function it calls. Left: an opposite stated only inside an `each` over a struct's fields is not read so (GEN-7c, GEN-15, #5244).
- A universal condition that exempts one key by equality and otherwise states a predicate proves the corresponding `any` over types when at least two entries are guaranteed. A single positional spread can also guarantee a witness after filling the fixed inputs. General tail predicates remain open (GEN-7c, GEN-10a–b, FN-19b, #4716). The tail is what the spread leaves after the fixed inputs. Its guaranteed entry is a witness only where the callee's `any` asks just that an entry of the tail, or its key, equals the generic parameter, `any k in arg_keys(Ts) { n == k }`. That an entry is there does not prove an `any` that asks more of it.
- GEN-7c, GEN-13b. Non-scalar and `any` declared bounds stay open (#1700).
- Left: a literal-call result used as another call's argument, or multiplied by another literal-call result, can still reject where the generic body is declared although each admitted instance has fitting candidates (#734).
- Left of GEN-7r: a statement loop over a range that has no pass in an instance is still judged (condition 1).
- Left: a part of a type parameter's value given to a `var` parameter, and the setter that a compound assignment needs beside a stated `getitem_` or `getattr_` (GEN-20d). Each instance judges these.
- Left: an entry's operator use in a graph or a hook, through a `let`, or at a key that a pass or a generic argument gives; a bracket or a member of an entry; and a part read of a field that a loop gives. Each instance judges these.
- Left: a requirement met by widening an argument, and remaining checks on size-parameter reads.
