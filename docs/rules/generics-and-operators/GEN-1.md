## GEN-1

analyser: partial

- Generic scope covers the whole declaration; a repeated type parameter is one type at a call of a value function
- GEN-1c, GEN-5, TYPE-10, TYPE-14: a bare null takes the nullable input type fixed by a written generic argument before candidate selection. A candidate that only takes a different nullable type is excluded. A null of type `list<i64>?` has no entries to supply a fixed extent (#4703). Tests: `written_selection`.
- A repeated generic value parameter is one constant (UNIT-13) at a call of a value function and of a temporal one: `Scaled<1>` and `Scaled<1.00>` given to two `Scaled<k>` are one, and so are two NaNs, and `Scaled<0.0>` beside `Scaled<-0.0>`, or `list<i64, 2>` beside `list<i64, 3>`, is `type.mismatch`
- A generic used only as a complete, unqualified result can bind to no result from a supplied callback (FN-17). A nested type, ordinary input, `ref` result or constraint still needs a type.
- An instance with no result is called as a statement. A call in a value position and a written type in the body that needs the absent generic report `type.mismatch` (FN-7, GEN-7).
- GEN-1a, TYPE-16: in a struct with one type pack, an index used only under `delta` can hold a connection even when another index supplies an ordinary field (#4148).
- A type argument that stands in an ordinary position is an ordinary value type, `type.not_ordinary` for a window and an `atomic`: the parameters and the result of a value function, including substituted type pack entries, and those of a `const fn` a temporal function takes. A known constant key selects the pack member checked in such a position (GEN-1a, #1359, #1360, #3080). A `delta<T>`, including in a struct's field, still takes a window or an `atomic` under TYPE-16. An `atomic<U?>` or `atomic<delta<U>>` of a caller's own U is not judged where it is written, as it can be an ordinary type (TYPE-9). Tests: `generic_arguments`.
- A connection given to a lifted function says its parameter by the value passed, an `atomic<S>` as its S and a window as its list at any depth but in a `delta`: `kept(q)` of an `atomic<Quote>` is a `Quote`, and a `dict<str, atomic<Quote>>` fits a `dict<str, Quote>` (GEN-5d, FN-6). Tests: `generic_arguments`.
- A generic temporal call checks resolved types at ordinary signature positions, including const inputs and atomic payloads. A resolved window at a ref input or result, or a signal at a ref input, reports `ref.position` (GEN-1a, FN-16). A `T?` that is the whole type of a temporal callback's input, or the argument of a `delta`, admits a window or an `atomic` (TYPE-14, TYPE-16a, FN-17, #4444). Tests: `generic_arguments`.
- Left: the other occurrence requirements in temporal bodies
