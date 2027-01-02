## GEN-4

parser: partial

- An operator declaration can begin with `export` (UNIT-3). A candidate takes no `export`.
- An operator declaration and its candidates can declare configuration parameters (FN-18).

analyser: partial

- Left: Check the library or project that declares a candidate (GEN-4d, #5082).
- An `impl fn` binds a dispatch or mesh by the same lookup as an operator (GEN-4a, GEN-39b, GEN-40).
- An `impl fn` is a temporal candidate and an `impl const fn` a value candidate; each binds an operator its module declares, its file imports, or the prelude binds, and one that names no operator is `impl.unknown_operator`; a value candidate's body is read as a value function's
- An operator declared in a named test has that test in its identity. A test-declared candidate binds its operator in the test’s lexical scope and participates in selection throughout its module's test runs (TST-1).
- An operator's requirement `O in {...}` on its bare result parameter limits its candidates' results
- A typed call must satisfy the operator's public requirement: a candidate whose public `requires` demonstrably fails with the call's resolved inputs is no candidate for it, so the call is `operator.no_candidate` where none remains and not ambiguous where the requirement excluded its candidates. A written public generic value and an omitted default supply what the requirement reads (GEN-2, GEN-3, GEN-8, GEN-16): `pair(a, b)` under `requires A == B` rejects `i64` and `bool` and admits the same types; `fee(8, 13)` under `const allowed: bool = false` and `requires allowed` is excluded, and is ambiguous where the default is `true`. A type pack that one tuple parameter captures, `rest: tuple<...Ts>`, expands in place where the requirement spells it, in a tuple, a struct application or an `each` over it: with `Ts = (i64, bool)`, `requires marked(Grade, tuple<A, ...Ts>)` asks for `tuple<str, i64, bool>`. The GEN-6 tie check and a nullable tie (GEN-16) judge it the same way (GEN-10; #1841). The public `requires` is a condition of the candidate (GEN-5 A6): a candidate parameter that a public parameter the requirement names decides may be read (ERR-12), and a reading that keeps it whole is tried too, where none that reads it is admitted with fewer result reads (ERR-15); no more are tried once one is admitted with none, and a search past the compiler's bound reports local `reading.limit`. The requirement is told at each reading with the operator's generics as the call binds them, from its place, each argument and a later argument's widening (GEN-2): `requires A == str? && fallback(D)` holds with `a: str?` whole and `d: i64?` read alone (#1834). A pack that a variadic parameter takes, `items: ...Ts` or `named: ...{Ps}`, is supplied to it too, each entry of the type the candidate takes the argument as, with its name or position (GEN-17): under `each T in types(Ts) { T in {i64, f64} }`, a candidate with no `requires` is no candidate for `(1, "a")`. A type the call writes for an entry is the entry's, however wide the candidate takes it (GEN-2b, GEN-8b). Where only a quantifier of the public `requires` fails, the candidate still takes an integer literal as an `i64` and no candidate widens it (GEN-5i, GEN-5j). An operator that reflects a pack from a function argument is judged with the packs it reflects (#2469). A false public requirement reports `operator.no_candidate` at the operator name, with the failed condition as a related location (#2470). A pack that a later tuple parameter splits from another is supplied as one that an earlier tuple splits is: `t: tuple<...Us, ...Vs>, u: tuple<...Us>` tells `Vs` in either order (#1888)
- GEN-3, GEN-5 A6: a resolved candidate result supplies an open public type parameter for the admission check. Under `requires T == str`, a candidate yielding `list<T>` with `requires T == U` admits a string input of type `U` and refuses an integer input at the call (#2418). A candidate that supplies only the success value of a public fallible result also supplies its element type for this check (GEN-6d.4). Tests: `public_requirements`.
- Operator identity in selection is pending.
- A private operator is used only in its own module. Importing one rejects with `import.private` (UNIT-3). A candidate in another module needs a binding to an exported operator or reports `impl.unknown_operator`.
- A symbol call whose core identity is private rejects outside core with `operator.no_candidate`.

hgraph: done

- An HGL candidate has a separate name in its declaring module, using its declared parameter types and declaration identity (`emit::names::placed`). Its generic instances are named below that candidate's own namespace. The state of its node or source is registered with hgraph under that name too (`Placed::state_name`).

hgl-rust: partial

- An operator has no code of its own, and its declaration blocks nothing. Each temporal candidate with a body has a Rust name of its own in its module, and each instance one below that (#5303).
