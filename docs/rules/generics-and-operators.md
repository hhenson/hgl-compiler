# Generics and operators

`generics-and-operators.md`

## GEN-1

analyser: partial

- Generic scope covers the whole declaration; a repeated type parameter is one type at a call of a value function
- A repeated generic value parameter is one constant (UNIT-13) at a call of a value function and of a temporal one: `Scaled<1>` and `Scaled<1.00>` given to two `Scaled<k>` are one, and so are two NaNs, and `Scaled<0.0>` beside `Scaled<-0.0>`, or `list<i64, 2>` beside `list<i64, 3>`, is `type.mismatch`
- A generic used only as a complete, unqualified result can bind to no result from a supplied callback (FN-17). A nested type, ordinary input, `ref` result or constraint still needs a type.
- An instance with no result is called as a statement. A call in a value position and a written type in the body that needs the absent generic report `type.mismatch` (FN-7, GEN-7).
- A type argument that stands in an ordinary position is an ordinary value type, `type.not_ordinary` for a window and an `atomic`: the parameters and the result of a value function, and those of a `const fn` a temporal function takes (GEN-1a, #1359, #1360). A `delta<T>`, a struct's field among them, still takes an `atomic`. An `atomic<U?>` or `atomic<delta<U>>` of a caller's own U is not judged where it is written, as it can be an ordinary type (TYPE-9). Tests: `generic_arguments`.
- A connection given to a lifted function says its parameter by the value passed, an `atomic<S>` as its S at any depth but in a `delta`: `kept(q)` of an `atomic<Quote>` is a `Quote`, and a `dict<str, atomic<Quote>>` fits a `dict<str, Quote>` (GEN-5d, FN-6). Tests: `generic_arguments`.
- Left: the other occurrence requirements in temporal bodies

## GEN-2

parser: done

- A default on a generic value parameter

analyser: partial

- A generic type in a type position or constructor is given all its arguments; a type pack is no single type; a value function's generics resolved at a call from what the call writes, then the type its place expects, then its arguments in declared parameter order; an abstract struct a later argument has widens what an earlier argument decided. A constructor's fields decide its generics in the same way, in the order the struct declares them, whatever order they are written in (GEN-2e)
- A graph instance fills unresolved inferred struct type arguments from settled fields in the order the struct declares them and checks the concrete application (GEN-2e, GEN-3, GEN-7). An unsettled field defers the binding of a field declared after it, and of one declared before it whose struct it can still widen (GEN-1c); the other fields are read as the struct decided so far, and again in the instance, but for a block with statements, whose value the instance fits (CTRL-10). A call's arguments do so too, a `T?` or an `atomic<T>` included (GEN-2). Explicit and expected type arguments and types needed to read a contextual field or generic default keep their source treatment.
- A graph instance can infer a named function's type arguments from settled operands and use the resulting parameter types to read context-dependent arguments (EXPR-9, ERR-2).
- An argument that settles in a graph instance leaves the call read as the direct call is (GEN-2, GEN-12, EXPR-5, EXPR-9). A tuple beside it decides none of the types an earlier one does. A later tuple, collection, `if`, block or generic call of a value function is kept with the type it has alone and read again in the settled place, through the result of that call too. A list of two types that fit the first decides only what no other argument does. Left: a generic call in a field of a constructor, whose place settles late.
- A nullable type the call writes for an operator's result that is a type parameter is given whole to a generic candidate whose result is one: `get<i64?>(...)` gives core's candidate an `i64?`
- A nullable place leaves a bare result parameter for the inputs, a written type, or a solvable equality to decide (GEN-3, GEN-8). A fallible dictionary read resolves its success type from the dictionary. A plain value place can decide a store read's success type (CAP-6, ERR-15).
- A nullable temporal result preserves an unresolved bare call result when checking a publication. A call whose declared result has a delta shape can still take the publication's delta context (TIME-7).
- A plain result place can resolve the success type of a fallible generic call and let a bare parameter read the success of a result argument (ERR-15).
- A generic value parameter takes its default where nothing else says what it is: a function's and a candidate's at a call, a struct's where it is named bare or constructed, an operator's in the output requested
- Defaults of generic value parameters are taken together and last of all: each parameter that what is written, the place, the arguments and the `requires` equalities leave unresolved takes its default, and declared order never changes whether a call is admitted or what it resolves (GEN-2; hgl_spec#309)
- A default whose evaluation fails with what the call gives rejects the call, `generic.argument_constant`, only where its value is required: by a `requires` or a type the call is fitted to that reads it, or because the candidate that takes it is selected. A candidate that loses without its default being read does not reject the call. A side of `&&` or `||` that is skipped reads nothing, and one that an enclosing parameter decides is judged in each instance (EXPR-6). A default constructed as an enum member that the enum lacks fails too (TYPE-7), and one whose type the call decides is judged in that type (EXPR-5). An operator's own default is held to the same, and one a candidate inherits may name a parameter only the operator declares. A candidate whose default fails is no callback and meets no requirement (FN-17, GEN-16). An equality of the candidate's `requires` comes before a default that fails (GEN-2d, GEN-6g, GEN-8c, ERR-9). Left: a call does not bind from an equality of the operator's own `requires` ([#2435](https://github.com/hhenson/hgl-compiler/issues/2435))
- Discarding a call leaves a generic result unresolved if nothing else supplies it (GEN-1).
- A value parameter's value that the arguments or the place give is held to the parameter's type, as a written one is: a window's `3s`, or its `d * 2` of a `const d: duration`, is no `const n: i64` (`type.mismatch`), and an operator's candidate that declares one is not admitted (GEN-5, #2339). Tests: `sizes_given`.
- A later argument widens a parameter to an abstract struct the type decided inherits from whatever is written around it, in either order: a `T`, a `T?`, an `atomic<T>` or a `delta<atomic<T>>`, and a bare `T` given two atomic connections. A `list<T>`, a set or a dictionary of it is not widened (TYPE-3, #2375).
- Left: packs; temporal bodies

lowering: partial

- Reads each instance the analyser made by its position and gives a target its name (`Instance::suffix`); a piece reaches the instances it calls (`hgl_lower::pieces`).
- Left: a call, or a lifted call, of an instance that is not written is reported (`WIRE_INSTANCE`, `LIFT_INSTANCE`).

hgraph: partial

- Writes each demanded concrete value or temporal function instance and ordinary generic
  struct templates. Keeps references to instances in the declaring module.
- An instance whose value parameter is a constant held by its name, a struct or what a
  call computes, or a field of one, reads that constant (UNIT-13, #2476). Two names of
  equal values are two instances. One declared `T` and given to a `T?` parameter is
  reported (TYPE-14).
- Left: An unresolved or unavailable instance is reported. Generic struct template and
  argument limits are under TYPE-3. A native argument outside the supported type and
  constant representations is reported.

## GEN-3

parser: done

- Category keywords `struct`, `abstract struct` and `enum` occur only after a membership's `in`. LEX-5 governs continuation after `in` and between `abstract` and `struct`.

analyser: partial

- An equality or a membership of a computed or grouped operand, `n + 1 == 3`, `n == m * 2`, `(T) == i64` or a pack's key in a set, is worked out with the call's arguments in place by the constant reader (`constant::equal`). A condition not told though every generic argument is known, `s == F` with `F` a constant it does not work out, is `requires.unmet`, "not known to hold"; one rejected where it is written is not reported again at a call. A struct's `requires` over its type pack is not checked (#2101)
- The same of a candidate: where the call leaves nothing in its condition open and this compiler still cannot judge it, `w == F` with `F` a constant it does not work out, a call that could take that candidate is `requires.unmet`, "not known to hold" (GEN-5). A candidate the ranking passes over, an option given at run time and a generic parameter of the caller are not reported so
- A parameter named in a `requires`, marked `const` or not, alone or inside an expression, `y == 1` or `quote.size == 1`, of a candidate too, rejects where it is written (`type.not_a_type`); a `const` one is fixed when the graph is built (FN-1), and the note gives the generic value parameter to declare instead. `type(x)` reads its type alone (GEN-13)
- A struct applied in the generic arguments of a call or of a function given by name, `none_of<Price<str>>()`, is held to its `requires` at that argument, and for each instance where it names the body's own parameter
- Category membership tests the nominal kind, including generic structs, and excludes nullable types, other composites, native types and ordinary constants. Stated category facts are preserved through generic calls; negation and disjunction do not invent positive category evidence. The complete `examples.categories` illustration executes all three selections, with the separate `i64` call rejected.
- `struct` holds for a concrete struct alone and `abstract struct` for an abstract one alone, tested on the static type during candidate selection: two parameters typed as an abstract parent select only an `abstract struct` candidate, whatever the values given. `S in struct || S in abstract struct` and an `each` over `field_types(S)` state a struct of either kind; a forwarded or quantified requirement proves only the categories it states, and a field loop reads a parameter of either kind (GEN-10, CTRL-15). `examples.abstract_category` is accepted, OPS-14's two `compare_` constraints select as it states, and `(Timed, Timed)` is `operator.no_candidate` (#1071).
- A category stated for a reflected pack member applies to that pack and key (GEN-7, GEN-17).
- `T is S` (GEN-3e, `requirements/stated.rs`, `fit::is_or_inherits`) is judged where the types are known: at a call, for a candidate, a struct's `requires`, a pack, the fields of a struct and `impl.requires`. It holds where T is S, or a struct that inherits from S through any number of parents, their arguments counted. Each side is read as written, so `strip_null(T) is S` is what takes a nullable, and it binds nothing. An S that is not abstract means that type alone.
- A positive conjunctive `any` equality binds one unresolved generic from the first matching pack entry, and so may its membership in a set of types that each name the unresolved generic: the first matching entry's alternatives are taken in the order written, and the first alternative that can hold binds it (GEN-10). An alternative binds only where every other part of it is resolved, the T of a `strip_null(T)` it names included, and the unresolved generic stands inside no `strip_null`. Tentative bindings are discarded on a failed trial and conjuncts revisited to a fixed point. Negation and disjunction only test supplied bindings. The same binding holds where the `requires` stands on the operator declaration, read with the call's reflected packs, as it does on a candidate; the result the binding completes is then the output the call requests, so `keyed(scaled, prices, two)` in an unannotated `let` is a `dict<str, f64>`.
- `strip_null(T)` is a type a `requires` reads, and nowhere else: written where a type is written there, as `Ps[arg]` is (GEN-17), it is the resolved T without its outer `?`, and binds nothing; a `?` within a part of T is untouched. An `atomic<...>` around it is formed again with what it resolves to, so `atomic<strip_null(bool?)>` is `bool`, as TYPE-9 normalizes `atomic<bool>`, at a call and as evidence in the body (GEN-7, #1830); other wrappers are not re-normalized. Where T is not resolved the form supplies no type, so an alternative that names it is left out of the set, and a function given bare resolves through the alternatives that remain (FN-17). Written elsewhere it is no type (`type.not_a_type`).
- Proposed. A positive membership or equality of a dependent pack member supplies an unresolved input type to a bare callback, including inside `each` over the pack's keys (FN-17, GEN-17). Compare complete interpretations under GEN-12 after checking known input and result types, sibling equalities, and shared bindings. A less specific choice can fit where a more specific one conflicts. Distinct equally specific or incomparable best readings reject as ambiguous. Apply enclosing defaults and positive equalities to the callback and membership patterns. Each enclosing operator trial uses its candidate's template and checks both the public and candidate requirements (GEN-5, GEN-6). A bare operator callback also checks its own candidate signatures before choosing an interpretation. A winning alternative that binds nothing lets sibling arguments, callbacks or a required result settle the input.
- Bare bool generic terms and their negations are checked at calls and candidates; positive terms also state a bool bound in a generic body.
- Inequality constraints parse and test resolved operands, including named module constants, without binding.
- An operator declaration may name a capability type as a member of a type set, as in `requires C in {Scheduler, Alarm}` (TIME-8).

- A generic value parameter compared in a constraint is compared with values of its type; a `const` option named there is rejected, as any parameter is (#2255). Each constant is a value of the parameter's type (`type.mismatch`, `member.unknown`, `enum.context_type`, at the declaration); a constant of a module among those is its value (UNIT-13)
- At a named operator call in a value function, a candidate's `T in {types}` and `T == type` are checked against what `T` stands for, and a named operator requirement is tested with the call's types (GEN-16)
- Where `T` stands for a generic parameter of the declaration the call is written in, which is not given there, such a condition is not told, but that the parameter is one type with itself: `A == B` holds of `(x, y)` where both are a `U` (GEN-7c, #2212), and that it is told false of a type that no instance makes the other: no `list<U>` is an `i64`, where a `delta<U>` may be one (`requirements/identity.rs`, `types_may_meet`, #2783) ("under negation/disjunction it only tests already-resolved data"; `declared::same_type`: `U` is not known to be `i64` or not, where it was taken to differ). GEN-7: "A generic body is checked under its stated requirements", so no candidate is known to admit the call, which is `operator.no_candidate` where the body is declared, by name and by symbol, in a value function and a graph (`const fn wrap<U>(value: U) -> i64 => kind_of(value)`); under `requires kind_of(U) -> i64` it is the operation the body requires (GEN-16)
- A positive conjunctive equality of a generic value parameter with a constant, `requires M == .slow`, binds it (`Typer::bound`): an option it gives is that constant where the body's calls select their candidates. At a call, the same equality supplies an unresolved generic value after explicit arguments and before defaults; conjuncts are revisited, so `N == M && M == 3` resolves both. Defaults used as known data in a chain remain fallback-derived and can be replaced by non-default evidence. Dependent defaults are recomputed after each equality pass, including a default that only becomes evaluable then. Contextual argument checking, including generic list sizes across sibling arguments, uses the resulting values. Negation and disjunction bind nothing. A fallback-derived binding that consumed a dependent default before it was recomputed remains a Left case below.
- A singleton positive type bound checks values in the declaration's body as that type: `fixed<T>() -> T requires T == i64 => 7` is admitted, and its inferred call returns an `i64` (GEN-7).
- A membership of a type parameter, `T in {i64, f64}` (`T == i64` as one of one type), alone or joined by `&&`, "authorizes in the body (GEN-7) an operation that each listed type has a candidate for": a call that names the parameter is tried for every member, and with independent parameters every combination, with what a call is held to once selected; each instance then selects its own candidate (`values::Selecting`, the instance walk, `Program::instance`), and "An operation that a listed type lacks rejects at the declaration", with a note naming it: the fragments `less` under `T in {i64, f64}` and, rejected, under `T in {i64, Point}`
- A membership of a generic value parameter, `M in {.fast, .slow}`, authorizes a call that gives it as an option where each listed value has a candidate that admits it, built as written: the fragment `ratio_in` under `z in {.ieee, .nan}`, and rejected under `z in {.ieee, .error}` and with no `requires`
- A call of a function, a construction of a struct, and a type written that applies one, whose `requires` does not hold with its generic arguments, is `requires.unmet`: a membership or an equality of a type, told in three answers (`declared::same_type`: `FBox<X>` is not known to be `FBox<2.0>` while `X` is not given), and a generic value parameter compared with constants and with another such parameter (`N == M`, `N in {M, 5}`) as the language's `==` compares them (`ConstantValue::equals`), not by their sameness (UNIT-13): `requires k == 0.0` admits `reciprocal<0.0>()` and `reciprocal<-0.0>()`; its value read as one of the parameter's type however it is written, after the callee's name, by name, in a type, or left to its default
- A call in a generic body of another generic function that passes on the body's own generic parameters, `one_only<Y>(v)` in `outer<const Y: f64>`, is judged where the body is declared, by what the body states (GEN-7: "It is judged once, where it is declared, by what its `requires` states"; hhenson/hgl_spec#144): it holds where a binding equality (`requires Y == 1.0`) or every member, and every combination of members, of a membership the body states makes the callee's `requires` hold (a single written zero is tried as both signed identities, which language equality admits while the body can tell them apart: `positive<1.0 / M>` under `M in {0.0}` rejects for `M = -0.0`; NUM-5, UNIT-13); what the callee asks of an operator is left to each instance (GEN-7c, condition 6); otherwise `requires.unmet` at the call in the body, naming the member that fails, and `generic.argument_constant` there where a generic argument worked out for a member fails. A call of the body is held to the body's own `requires`. Not told is never taken to hold: a constant this compiler does not work out is `requires.unmet` at a call that gives every argument. The instance walk (`instances_hold`) keeps what only an instance decides: a struct a type in the declaration applies (a field's `Only<FBox<X>>`), a generic argument worked out from the body's parameters, the candidate a membership selects, and the bound below. Only the calls that reach a `requires`, or a generic argument worked out from the body's own parameters are followed, each instance once however many calls make it, by its arguments' values, and no more than `hgl_analyser::INSTANCES` (4096) instances of one declaration from one call, with arguments no longer than 65536 characters written out: a call past that is `generic.instance_limit` (GEN-13: "Where the instances of one declaration never end when the program is compiled, the program rejects"), at the call that makes the first of them, which says the instances of that declaration do not end within the bound, as `grow<N * 2>` in `grow<const N: i64>` and `climb<N + 1>` in `climb<const N: i64>` make
- At a call of a function with a type pack, a false requirement or one the analyser cannot judge is `requires.unmet`. The diagnostic distinguishes the two (GEN-10).
- A known outer-type mismatch settles a binding `any` as false even when a nested generic remains unresolved; the call reports `requires.unmet` before the missing result binding (GEN-10). Negation and disjunction still contribute no binding.
- Left: every other form `requires` admits; a membership of a generic parameter of the declaration a call is written in, which is not told (GEN-7); a call settled by a membership whose argument is read as its place's type and is no constant (`[x]`); a default that names a parameter an equality resolves, where a fallback-derived equality binding must be revisited after the default changes (#1119)

## GEN-4

parser: partial

- An operator declaration can begin with `export` (UNIT-3). A candidate takes no `export`.
- An operator declaration and its candidates can declare configuration parameters (FN-18).

analyser: partial

- An `impl fn` is a temporal candidate and an `impl const fn` a value candidate; each binds an operator its module declares, its file imports, or the prelude binds, and one that names no operator is `impl.unknown_operator`; a value candidate's body is read as a value function's
- An operator declared in a named test has that test in its identity. A test-declared candidate binds its operator in the test’s lexical scope and participates in selection throughout its module's test runs (TST-1).
- An operator's requirement `O in {...}` on its bare result parameter limits its candidates' results
- A typed call must satisfy the operator's public requirement: a candidate whose public `requires` demonstrably fails with the call's resolved inputs is no candidate for it, so the call is `operator.no_candidate` where none remains and not ambiguous where the requirement excluded its candidates. A written public generic value and an omitted default supply what the requirement reads (GEN-2, GEN-3, GEN-8, GEN-16): `pair(a, b)` under `requires A == B` rejects `i64` and `bool` and admits the same types; `fee(8, 13)` under `const allowed: bool = false` and `requires allowed` is excluded, and is ambiguous where the default is `true`. A type pack that one tuple parameter captures, `rest: tuple<...Ts>`, expands in place where the requirement spells it, in a tuple, a struct application or an `each` over it: with `Ts = (i64, bool)`, `requires marked(Grade, tuple<A, ...Ts>)` asks for `tuple<str, i64, bool>`. The GEN-6 tie check and a nullable tie (GEN-16) judge it the same way (GEN-10; #1841). The public `requires` is a condition of the candidate (GEN-5 A6): a candidate parameter that a public parameter the requirement names decides may be read (ERR-12), and a reading that keeps it whole is tried too, where none that reads it is admitted with fewer result reads (ERR-15); no more are tried once one is admitted with none, and a search past the compiler's bound reports local `reading.limit`. The requirement is told at each reading with the operator's generics as the call binds them, from its place, each argument and a later argument's widening (GEN-2): `requires A == str? && fallback(D)` holds with `a: str?` whole and `d: i64?` read alone (#1834). A pack that a variadic parameter takes, `items: ...Ts` or `named: ...{Ps}`, is supplied to it too, each entry of the type the candidate takes the argument as, with its name or position (GEN-17): under `each T in types(Ts) { T in {i64, f64} }`, a candidate with no `requires` is no candidate for `(1, "a")`. A type the call writes for an entry is the entry's, however wide the candidate takes it (GEN-2b, GEN-8b). Where only a quantifier of the public `requires` fails, the candidate still takes an integer literal as an `i64` and no candidate widens it (GEN-5i, GEN-5j). An operator that reflects a pack from a function argument is judged with the packs it reflects instead (#2469). Left: a pack split by a later tuple parameter is not supplied, so the requirement is not told (#1888)
- Operator identity in selection is pending.
- A private operator is used only in its own module. Importing one rejects with `import.private` (UNIT-3). A candidate in another module needs a binding to an exported operator or reports `impl.unknown_operator`.
- A symbol call whose core identity is private rejects outside core with `operator.no_candidate`.

hgraph: done

- An HGL candidate has a separate name in its declaring module, using its declared parameter types and declaration identity (`emit::names::placed`). Its generic instances are named below that candidate's own namespace. The state of its node or source is registered with hgraph under that name too (`Placed::state_name`).

## GEN-5

analyser: partial

- In composition, a value candidate and a temporal one that take the same values select the temporal one for a connection: its `atomic` parameter is compared as the payload, and its window as the list, that lifting passes (FN-4, FN-12, #2474).
- A function parameter's kind, `const fn(...)` beside `fn(...)`, does not make two candidates' parameter types differ, for written and generic types and for a reflected pack, `...{Ps}`, which is compared by the inputs the call gives it (GEN-5o, GEN-6j, FN-17b, #2513). Left: in a value function, a temporal function given to a lone value candidate reports `type.mismatch`, where GEN-6j has `operator.no_candidate` (#2627).
- Under a membership, the analyser resolves queries in the requested result as well as the operands before selecting a candidate. The request can come from the context or an explicit output argument (GEN-7 D2, TYPE-18, #1836).
- When list and set candidates admit the same inline sequence, or list and dictionary candidates the same pairs, select among the list candidates. Nothing orders a set and a dictionary, which empty brackets can both be (GEN-5g, #1315). A fixed list takes the literal's written extent. A parameter of type `any` expects no collection, so brackets that make a list are read as one there too (#2387). A failed extent or requirement can leave only the set reading. After ERR-15 chooses the fewest result payload reads, compare all ambiguous literal positions together. Crossed surviving readings and a tie within one reading are ambiguous. Within the selected reading, parameter and result type matches settle numeric literal precision before conditions, including when an exact match fails its condition. A candidate its condition alone excludes counts there only where it can read each sequence as the selected ones do, the literals a dependent pack captures included (GEN-5i, #2912).

- In a value function, a call of an operator, by name or by the symbol that stands for it, selects among its value candidates: the requested output first, then the inputs; an integer literal selects as an `i64` before it is widened, which the candidates' types settle before their conditions, and candidates that tie in which literals they widen give way to the one that widens every one; no candidate and a tie rejected
- A generic candidate is admitted with its parameters resolved from the call, and the most specific admitted one is selected (GEN-12). A fallible candidate can meet a T or `T?` place. The selected candidate determines the result before its form is taken (ERR-15).
- A fixed-size list given to an unsized list candidate (`list<T>` or
  `list<T, unbounded>`) is an exact match (TYPE-10). A sized one (`list<T, N>`)
  that also admits it outranks it (GEN-12), with no tie in either declaration
  order.
- A fixed-length tuple pattern outranks a tuple pattern with a pack that admits it. The comparison also applies inside nested and nullable tuple types.
- After the fewest result reads, a candidate that takes every `T?` operand whole outranks one that reads the T of one, before exact matches are compared. Two that each read one are not compared there, however many each reads (GEN-5k, #2327).
- Exact parameter matches are compared before structural specificity (GEN-12). A candidate that widens fewer arguments in this comparison beats one that widens those same arguments and another. Opposite widenings leave the call ambiguous. Widenings include `T?`, `delta<V?>` (TYPE-16), an inherited parent struct, the nullable of one for a nullable struct (#1319), and `any`.
- A tuple or collection written in the call participates in exact matching (GEN-5l, EXPR-8, EXPR-9). Both sized and unsized list patterns take a sequence without widening, so an exact match on another argument can decide the call before size breaks a tie (GEN-12).
- An `if` or a block with a literal in it is compared by the one type of its branches' values (CTRL-10), a `.member` as its enum (TYPE-7), and an `atomic<S>` or window connection as the S or the list that lifting passes (GEN-5d, GEN-5l, #2328).
- For structural specificity, a `delta<atomic<W?>>` candidate beside a collection or other concrete pattern is compared as its twin `W` (TYPE-16), as `T?` is compared as `T` (#1165).
- Keeping the value of an anonymous callback body with no written result counts as an exact match (GEN-5m, FN-17). An inferred callback input `R` beats its nullable widening `R?`, including when both candidates take the supplying argument as `R?` (#879, `values.rs`).
- For a reflected callback, compare each written argument using the key it binds in each candidate's own pack. Omitted options contribute nothing. Different exact readings tie for that argument and preserve preferences at other arguments (GEN-5e, GEN-5m, GEN-6f, GEN-17, #1695, `candidates.rs`, `category_packs.rs`).
- In a call that reads a `result`, the fewest result reads are found over both readings of an integer literal, and the literal is settled among the candidates that have them; one its condition alone excludes counts there where it reads no more (GEN-5f, GEN-5h, GEN-5i, #1300).
- Operand forms are tried at integer precision before widening literals. A literal taken as `f64` is compared as `f64` for exact matching (EXPR-5). A nullable candidate result can meet a place for its payload under ERR-12. [Specification decision #182](https://github.com/hhenson/hgl_spec/pull/182)
- Under OPS-12, a mixed candidate whose `compare_` or `eq_` requirement fails does not fix integer-literal precision; widening still reaches same-type container and concrete comparison candidates. A failed generic-value option guard continues to fix precision before conditions select. The mixed `ne_` candidate keeps unlike parent/child argument types where that avoids widening (GEN-2, EXPR-5).
- In a graph a call selects among temporal and value candidates. With the same parameter types, a temporal candidate is preferred for a call with a connection and a value candidate is preferred for an all-scalar call (FN-4, FN-6).
- In value code, a test's outside an `eval` or a `run` and an application's statements, a call selects among both too, a value candidate outranking a temporal one of the same parameter types; a temporal candidate it selects is `call.role`, the code proposed (TST-3, UNIT-14)
- A packed candidate matches each captured argument and checks the pack's bounds. Equally specific candidates stay tied when their admitted cardinalities overlap.
- Candidates take "the same parameter types" where each parameter the operator declares, supplied or omitted, and each pack's element types at the bound cardinality, an empty pack included, are the same, so the phase preference above applies to them, those that each declare their own generic pack too. An option only candidates declare, one two share by name included, is no parameter of the operator and is not compared (#434).
- A generic argument the call writes types an integer literal before the candidates are ranked, a block's or an `if`'s value included: `pick<f64>(7)` selects as an `f64` does (EXPR-5, GEN-8, #974). It types only a parameter that names that generic, so the `7` of `tag<bool>(true, 7)` stays a literal (GEN-5h), and a conditional with a nullable value stays nullable (GEN-5k).
- Left: an argument that is itself a call only its requested output selects

hgraph: done

- Named and symbol calls use the selected candidate's module, declaration and instance to name its value function or temporal wiring. C++ sees the selected candidate's own name (`emit::names::placed`).

## GEN-6

analyser: partial

- In a value function a named call is matched against each value candidate's own signature
- Outside a generic body, literals in named and symbolic operator calls are fitted independently by each candidate, with or without a selecting option. A typed argument still fixes its generic in a requested result; another literal argument does not erase that type. Public generic defaults, result requirements and reflected-pack checks keep their complete inference; inherited configuration defaults use the fitted input type (GEN-2, GEN-8, GEN-13, UNIT-8). Generic-dependent literals use the selected instance's type (GEN-7); fully concrete calls lexically inside a generic declaration and generic configuration-default metadata retain their existing handling.
- A call of an operator that gives an argument whose own result only its place says, such as a nested `chosen()` of `operator chosen<R>() -> R`, reads that argument as the selected candidate's input type: a fixed `i64` input selects `chosen() -> i64` (GEN-2, GEN-5, #1016). Where two candidates tie or none fits the result, the call is rejected under GEN-5. Left: nested consumers inside membership-dependent generic bodies (#734).
- A brace parameter the call leaves out takes the default the selected candidate writes, and the operator's only where that candidate writes none (GEN-6g, #1361).
- Each value or temporal candidate supplies the function type of a fixed callback, including its phase (FN-17).
- An option that selects is a generic value parameter, given by name or by its default, and the candidate's `requires` is checked against its value; one that does not select is a parameter, by name or position
- An option's name is one kind across the operator's candidates in each view
  (TST-1). `check`, `test` and `build --tests` report `impl.option_kind` for
  conflicts in a module's test view. Plain `build` and `run` still diagnose
  test bodies. Their option-kind check uses the released candidate set,
  which excludes test-declared candidates.
- A candidate that writes no default for a parameter in the parentheses takes its operator's, with the call's generic arguments in place, but not for a `var` and not a `null` for a type written with no `?` other than a `signal` (GEN-4c, GEN-6g, `Program::inherited_default`, #1298). Left: a default that does not fit the candidate's type still admits it (#2243).
- A candidate declares its operator's configuration parameters. Named and symbolic calls bind those parameters in braces, and a candidate may use the operator's default (FN-18, EXPR-10).
- Candidate-only options participate in candidate selection after the operator's public packs are reflected. A candidate whose required input narrows the operator's nullable input cannot inherit a written null default (UNIT-8).
- A value candidate may mark a parameter `var`, which takes no part in selecting it (FN-15)
- Candidates keep the operator's written parameter modifiers. Omitting `const` on a parameter or its callback type reports the proposed `impl.parameter` code where the candidate declares it. A candidate can add `const` to a parameter, and a value candidate can take `fn(...)` as `const fn(...)`.
- An option given a generic value parameter of the enclosing function, `step(v, mode: M)` in `go<const M: Mode>`, admits a candidate where the function's `requires` binds the parameter, `requires M == .slow` (GEN-3); where it states nothing of it, a default of it included, no candidate is known to admit the call, which is `operator.no_candidate` where the function is declared (GEN-7)
- A fixed parameter in an operator pack's place reports the proposed `impl.pack` code at the candidate parameter name. A pack with cardinality one is accepted. Bare Boolean requirements await #367.
- A candidate's own result or callback result can be absent when the operator permits a result-only generic to bind to none (GEN-1). A candidate whose result disagrees with its operator reports `impl.result` at the result type or at the candidate's name when it has no result.
- A fixed public result rejects a candidate that adds null or failure. A candidate may guarantee the value of a nullable or fallible result. A complete fallible place takes that value as a success. An independent output parameter can bind to the candidate's own result.
- The types and values bound by a candidate's declared parameters can show that the operator's `requires` does not hold. The candidate's name then reports `impl.requires`.
- The declaration check warns at each candidate when a call with a common concrete result leaves several candidates equally preferred. It tries typed positional slots, shared ordinary configuration by name (trying the boundary subsets and searching deeper optional subsets between the required and shared names through a bounded clause-guided search), and omissions with candidate or operator defaults through the ordinary candidate matcher. Concrete scalars, named types, collections and tuples can supply a witness. In slots where both declarations use bare type parameters, each trial uses one common type from `i64`, `f64`, `bool` and `str`. Each admitted candidate's defaults supply omitted input types. Public generic defaults and unbound generic parameters constrained by the operator's `requires` (such as `convert`'s result relationship) are resolved before checking the public requirement. Requirement resolution uses the same production or test candidate view as the call (TST-1). A value and a temporal candidate whose operator parameters differ at a call tie in composition, and a pack the witness leaves empty is tried (GEN-5). A temporal candidate's `ref` parameter takes the witness's ordinary connection and gives no priority (FN-16, GEN-12). A declaration may acknowledge its own warning (ERR-10).
- Left: other checks of a candidate's shape against its operator, the names and types of the operator's parameters and its generic relationships; tie witnesses that need named ordinary inputs, unresolved structured patterns, packs given arguments or dependent results, or test candidate views that reach the operator only through a selected candidate body; temporal candidate selection

## GEN-7

analyser: partial

- A generic declaration records what it leaves to its instances: GEN-7's instance entries I1 to I6 and I8 to I11, each with its place and the instance input that makes it need a reading (`obligations`). An instance reads its body again only where a recorded obligation needs a reading with its inputs (hgl-compiler#1040).
- A use of a result each instance's selected candidate gives is judged in the instance (I3): a struct's `requires` that the generic candidate's provisional result fails is recorded at the construction and not rejected where the declaration is written; each instance reads it with the selected type and rejects at the call that makes it (hgl-compiler#681). An `expect` line's use of such a result is left to the instances too, which read their lines again (FN-20, `values/expectations.rs`, hgl-compiler#1882). A membership trial types an operator call's result given to another call or operator as the member's instance selects it, a literal in it read as that candidate's parameter (EXPR-5, hgl-compiler#734); a use no member admits still rejects where it is declared, with no call (D2).
- An instance that binds a type parameter to `signal` reads its body again: `delta<T>` or the delta of a T is `delta.unsupported_shape` (I9, TYPE-16, #1276), and a tuple's or list's entry, a field's type, a written type naming T or a local of it is `signal.position` (I11, TYPE-12, #1329).
- A struct applied to a bare pack, `Pair<...Ts>`, is counted in each instance: another number of types than it takes is `generic.argument_count` at the call (I10, GEN-14, `values/instance_types.rs`, #1291). Left: one written in a branch that a test of a type selects only in the instance (GEN-7j).
- A member read `p.x` of a parameter stated to be a struct is read in each instance, `member.unknown` at the call where its struct has none (I9, #1452).
- A call whose argument's type an instance's selection settles is held to its callee's `requires` in that instance (I3, GEN-3, #2765).
- A `switch` label that repeats another only in an instance reports at the call that makes the instance, the label as a note (GEN-7p, CTRL-6, #1355).
- A structurally admitted fallback can prove a call in a generic body. A condition on an exact candidate can select that candidate when the instance provides the needed type.
- In a body, a generic value parameter that the `requires` equates with a constant or with another parameter, or leaves one choice in a membership (`n in {3}`), alone or under `&&`, is that one in every type compared: under `requires n == 3` a `list<i64, n>` is a `list<i64, 3>` (D1, `Typer::admits`). An equality with a floating zero equates nothing (GEN-3).
- I5 checks fixed-list brackets when a generic value parameter determines the size or index. An out-of-range constant reports `list.index` at the call and names the instance (GEN-7i, EXPR-7).
- A composition loop over a generic collection records an I6 obligation. Each instance checks the count against its destination and keeps the loop bindings ordinary (EXPR-17). For a module constant passed by name the analyser follows its initializer.
- Inline pack-key passes are checked when an instance supplies its keys. Only the branch a constant condition selects is read. A failing pass reports at the call that made the instance and names the failing body and any nested instances (FN-19, CTRL-16). A standalone `for key in arg_keys(Ps)` composes its body once per key, in the pack's order, only in the instance that supplies the pack; each pass is its own body, an outer `var` carries across passes, and the key reads as its constant there (GEN-17).

- In a body with generic parameters, a call of an operator, by name or by symbol, with an argument whose type names one of them is admitted where a requirement of the declaration names that operator with those types, each given by its position or by the operator's parameter name, and is of the type its arrow states. A candidate that takes every admitted type can also admit the body.
- Under OPS-12, a generic `a == b` states `eq_(T, T) -> bool`: Core's native fallback requires no `compare_`, its default requires `compare_`, and neither condition is known for an otherwise unconstrained `T`. The declaration records the required call and each concrete instance selects its candidate.
- The call records the position of the requirement it is (`Callee::Required`), so that a call of the declaration says which candidate it calls
- "It is judged once, where it is declared, by what its `requires` states, and never again for the generic arguments a call of it gives": a call of an operator in it is admitted where a candidate takes every generic argument the requirements admit, where a named operator requirement states it, or under a membership where each listed type has one (GEN-3), and otherwise the declaration rejects (`operator.no_candidate`, with a note), by name and by symbol, in a value function and a graph: the fragments `less` and `wrap` with no `requires`
- Each instance selects again for an operator call whose operand types use the enclosing declaration's generic parameters, including when a generic candidate admitted the body. The new selection uses the instance's operands and the operator binding at the call (GEN-5), including private operators, symbols, and calls in nodes and graphs. In an undecided run (a call whose argument types settle only after an earlier operator selects), an unqualified named call whose constructor arm supplies its name is selected, and its result typed, once its arguments settle; one with no constructor arm stays deferred (partial, tested: `undecided_operator_is_selected_after_its_argument_settles`).
- An instance with no result reads an arrow body as a statement. An explicit `return` with a value reports `type.mismatch` at the call and names the instance (FN-7).
- The instance projects reflected pack-member types in operator operands and written generic arguments before checking and emitting the selected candidate (GEN-8, GEN-17).
- A positive equality or finite membership for a reflected member can prove an operator call at the declaration (GEN-3, GEN-7, GEN-17). An equality can use the finite types stated for the member or the type parameter it names. Explicitly equated keys take the same trial type. Independent keys take independent trial types. Each instance selects using the actual reflected member.
- Under a finite membership of a type parameter, an argument written as a sequence, `score([value])`, is read as each alternative's candidate parameter, with the parameter's locals and name reads seeing the alternative. An alternative without a candidate rejects the declaration (GEN-3, GEN-7, `a_membership_authorises_a_dependent_inline_list_argument`).
- A tuple literal used as an operator operand takes each member's candidate parameter type. The analyser checks each position under that membership, including a local or a written type argument in a cold query. One incompatible member rejects the declaration (D2, D4, EXPR-8, TYPE-18, #1836).
- A nullable's delta retains the identity of an inner collection delta in reflected membership bounds. A list and `delta<delta<list<i64>>?>` are disjoint (TYPE-16).
- The same finite evidence proves a callee's `requires` at a generic function call, including membership stated with `each` over a reflected pack's keys. Positive bounds on the same reflected key intersect regardless of conjunction order. A reflected member and all type parameters equated to that key must satisfy their finite memberships, including when the callee uses only one of the parameters. Each common type must admit the call. Empty overlap supplies no proof. An existential, an inequality, an equality between unknown members, or evidence that holds on only one side of `||` does not by itself prove the member type. A condition the callee states as the caller does, by what its names, types and constants stand for, holds whatever its form, and a member that another conjunct of the caller excludes is not tried (GEN-7c, #2209). An unproved callee requirement reports `requires.unmet` at the declaration (GEN-7, GEN-10, GEN-17).
- GEN-7c function calls can prove a callee's requirement from a direct `type(N) == V` or `type(N) in {...}` bound on a forwarded value at the top level of the caller's conjunction, or from a plain non-nullable scalar or enum type declared for that value parameter (`const N: i64`) without a written `requires` clause. Every alternative in a bound must be a written non-nullable scalar or enum with a single ordinary type. A list containing a parameter or type function supplies no bound. Multiple direct bounds intersect, and a plain source mark can exclude alternatives. A marked receiving slot must match each remaining type exactly. Concrete calls and struct applications use their existing type rules (GEN-13). Non-scalar and `any` declared bounds stay open (#1700).
- A named operator checks written arguments in their function slots beside a computed spread. Pack cardinality and candidate selection, including a braced selecting option, use the completed entries in each instance (FN-17, FN-19, GEN-6).
- Repeated positive memberships and concrete equalities on an ordinary parameter intersect. Positive equality chains between parameters and specific reflected keys share one finite set of types. A trial gives the same choice to all equated slots used by the call. An empty domain supplies no evidence for a call using that parameter or member. Other calls can use their own finite domains.
- A positive `key in arg_keys(Ps)` supplies a member to which the declaration’s universal bounds for `Ps` apply. Those bounds can narrow an equated ordinary parameter. A universal alone also admits an empty pack.
- When a reflected member belongs to both `{T, str}` and `{T, f64}`, it has type `T`. Every alternative outside the shared type is disjoint. This identity proves a same-type operator or a generic callee’s equality without fixing `T` to a concrete type. Other keys, a shared extra type or unresolved alternatives cannot establish that identity.
- An ordinary type parameter in a finite set contributes the types its own domain admits. For `U in {i64, f64} && T in {U, f64}`, both numeric types are possible for `T`. A call that uses both parameters is checked for each permitted pair. If the other alternatives cannot match, `T` and `U` must agree. An unbounded alternative alone gives no concrete type bound. When a call omits an intermediate ordinary parameter, a pair must extend to a common choice for that parameter. The extra finite choices count against the existing proof limit.
- Left: an ordinary set containing a structured alternative such as `list<U>` can still lose the finite types of `U` (#618).
- The covered function, node and graph calls fit integer, float and negative literals to each selected instance's candidate, with or without an operator option. Membership admission records a provisional result type; instance rechecks reach consumers that the declaration already admits with the literal's provisional `i64`. The supplied sum of calls using a typed seed and a literal seed gives `4.5` in its `f64` instance. Literal-free membership-admitted operator chains retain their result consumers too. A contextual result precedes input inference (GEN-2, EXPR-5). Unsupported or unstated memberships still reject the declaration.
- Left: a literal-call result used as another call's argument, or multiplied by another literal-call result, can still reject where the generic body is declared although each admitted instance has fitting candidates (#734).
- Instance checks reach named function references, calls in anonymous bodies, and concrete calls produced by pack forwarding, including forwarding reached through a reference. A forwarding instance is read with the ordinary const inputs its body reads at compile time as well as its entries, so a const pattern given beside packs is checked there (FN-1, FMT-3, #706). A concrete body given const inputs it reads is followed as an instance of its own, and so is a candidate a deferred operator call in a walked instance can select. A call given a pack entry not yet read makes no instance where the forwarding body is declared; each instance finds it with the entry's type. An instance two calls make, one through another instance, is reported once at each. Where one of the calls is the direct call and the rejection does not depend on the forwarding caller (the direct read alone rejects, FN-4), the direct call tells it at the site that fixes the binding, and the forwarding caller does not repeat it. They enforce a selected candidate's `var` place (FN-15), `const` argument (FN-1, FN-3), and configuration (EXPR-14). A rejection keeps its ordinary code at the call that makes the instance, with the instance and failing body call named in related sites. Nested instances report at each outermost making call and name each instance in the chain.
- An instance selects with the call's written or contextual output request. It rechecks uses when the selected result changes type, including inferred locals, calls, indexing and loops. Reflected results use the instance's concrete pack members before checking their consumers. A failed use retains its ordinary diagnostic code and gives the selected operator call as the failing site in its body (GEN-7).
- "In the instance the call is of the type its selected candidate gives": a required call takes its answering candidate's result where its requirement writes no arrow or a wider one, `requires pick(T)` with `let ignored = pick(value)` (#615, #939). Where it is declared the call has the result the operator declares, as `Point` for `operator as_point<T>(value: T) -> Point`, where every candidate gives it for the types the requirement supplies. It has no known type where a candidate may give another: for a declared `R?` or `result<R, error>`, for a generic no input decides, and for one that an input decides as it stands, `listed<V>(value: V) -> list<V>`, which a candidate may take widened (GEN-6d, GEN-7a, GEN-16c; #2767). The instance's body is read again with that type, and a use the type does not fit rejects at the call that makes the instance, naming it.
- A generic body reads a fixed list's inferred size `N` as an `i64` constant (GEN-13, TYPE-10). The hgraph target executes it in arithmetic, range bounds, subscripts and local initializers in value code, node handlers and graph composition.
- What a callee's `requires`, a function's or a struct's, asks of an operator, a conjunct at a time and under a `!` too, is left to each instance, whatever the body states or lists (GEN-7c, condition 6). One that does not hold there is `requires.unmet` at the call that makes the instance (GEN-7r, #2785). A listed type that every call rejects so is warned of (GEN-16i).
- Left of GEN-7r: a statement loop over a range that has no pass in an instance is still judged (condition 1).
- A requirement states a use of its operator whatever options either names (GEN-7b, conditions 4 to 7): the use has the type of the result written by those that name its options, or else by all, and an unknown one where they write several or none. Each instance selects its candidate with the options given (GEN-7e). An option that no candidate of either kind declares is `argument.unknown`. A configuration option that neither a requirement names nor a membership makes known is held to the operator's own parameter where the body is declared (FN-18).
- One candidate known to take all that the body admits also admits a use where another candidate's `requires` is not told (GEN-7b, #2318). Each instance selects between them, and one that two equally specific candidates take is `operator.ambiguous` at the call that makes it (GEN-7e). It meets a callee's operator requirement so too, but not one under a `!`, and the instance answers with its own candidate (GEN-16, #2771).
- Under `requires T is S` a T, or an `atomic<T>`, is given where S or a parent of S is expected (GEN-7d), and so is a T of `T in {Round}` or `T == Round` (#2743), the `Ps[k]` of a pack that has the key, and a field in a loop over a struct whose `each` over `field_types` states it. It proves a callee's `requires` only where that holds of S and of every struct that may inherit from it, one not seen included (GEN-7c), and admits an operator call by a candidate that takes S (GEN-7b); each instance selects its own (GEN-7e). An `each` that may be over nothing states nothing of a type parameter of the declaration.
- A member read through a type parameter or pack member (`value.name`, including through `atomic<T>`, `T?`, `result<T, E>` and `delta<T>`) records an instance obligation (`Entry::ResultUse`), so each instance resolves the field of its own concrete type with that field's type and rejects a missing or mismatched field at the making call (GEN-7, EXPR-7, #2777). In an `expect` line alone it records `Need::Lines` without forcing a body reread.
- Left: a requirement met by widening an argument, and remaining checks on size-parameter reads.

## GEN-8

parser: done

- `_` as an `instantiate` argument

analyser: partial

- An instance whose body or `expect` lines are read again keeps what the declaration settled for a call's bare result parameter, also where the instance's type is nullable (GEN-2, GEN-7)
- A call's generic arguments, all or the first of them, for a value function and for the output requested of an operator's candidates; a call that leaves a parameter unresolved rejected
- An `instantiate` request must name a callable (or a value/temporal pair, FN-4). Written generic argument kinds, arity (including bounded positional pack cardinalities and rejecting written named packs, GEN-10), and dependent value-parameter types (including nested `list<T>`, `list<T, N>`, `tuple<...>`, `T?`, and later-declared parameters, GEN-13, EXPR-5) are checked; `_`, and an omitted trailing slot with no default (including an omitted zero-minimum trailing pack), remain open. An omitted value parameter takes the default a call takes, the function's, the candidate's or the operator's, worked out from the parameters before it; one that fails rejects the request with `generic.argument_constant`, and an operator's that is not of the type the request gives with `type.mismatch` (GEN-2d, GEN-6g, GEN-8c, GEN-13). What the operator's `requires` binds comes before a default, the output requested before the inputs, and that `requires` is judged with every argument of the operator, a default included (GEN-5, GEN-8d, GEN-15). Valid concrete requests materialize matching generic functions (without runtime parameter packs or static function parameters) and non-test operator candidates (without generic packs, runtime parameter packs, or static function parameters) in lowering and C++ without emitting calls or exports.
- A standalone `instantiate` evaluates the complete deferred value argument in the scope where it was written, using the checked types of its cold operands (TYPE-18). Grouped and ungrouped `type(e)` give the same descriptor and deduplicate the specialization request (EXPR-1, GEN-13).
- When a written generic argument fixes an ordinary public input type, the call checks the argument in that type before trying candidates. A mismatch is reported at the argument (`type.mismatch`, EXPR-5 or FN-17). Candidate-only options and inferred arguments still take part in the normal candidate selection.
- A checked child used in a result input, directly or as a component of a compound argument, keeps its fixed list extent when the public pattern omits it (ERR-14, TYPE-10).
- A generic value parameter given by name or after the callee's name, and one a type gives, read as a value of the parameter's type (EXPR-5, `type.mismatch`): a literal, an enum member however it is written (TYPE-7), a constant, a generic value parameter in scope, a field or an entry at a constant index of either (FN-1), and a constant expression of those, of numbers, durations, tenors, strings, bools, lists and tuples (`constant`); one that is no compile-time constant, and one whose value this compiler does not work out, is `generic.argument_constant`. Its declared type can come from a later written or inferred type argument (GEN-8, GEN-13).
- An operator's generics are resolved from what the call writes, then its place, then its arguments, then a default, and the output so requested is matched as far as it is known
- A value written after an operator's name is given to the candidate's parameter of that name, before the candidate's default, as one given by name is (GEN-8c, GEN-8d, #1362), with the type the operator declares for it: the `1` of `score<1>(true)` is an `f64` where that is one (EXPR-5).
- A known `set<str>` supplies a generic value from a declaration default, a call's configuration, or a named constant (FN-8). Its members give it one canonical identity in any written order (UNIT-13).
- The arguments a call or an `instantiate` writes are for every generic parameter but a named pack, in order, wherever the named pack is declared (GEN-8b, condition 4). A call writes the types of a pack that only the result, the `requires` or the body uses. One that a function parameter's keys give is still not written (GEN-17). An operator's `requires` is tested with the arguments its call or its reference writes, those no parameter or result names included, and a pack's bounds hold of the types written (GEN-3, GEN-10c). In a generic body, an operator whose written type arguments alone name the body's parameters is not tested again in the instance.
- A call that writes a positional type pack supplies its whole type sequence. An unwritten positional or named pack infers each type from its own argument or eval trace. A graph instance completes its deferred inferred types in capture order (GEN-7, GEN-10). An unresolved type rejects, or a sequence that requires context gives `sequence.context_type` (EXPR-9).
- One a generic body works out from its own generic parameters is worked out for each instance, and where its evaluation fails there (NUM-2: an `i64` out of range; a division of two `i64` by zero) or is not worked out, the call that makes the instance is `generic.argument_constant` (ERR-9)
- Two generic value arguments are one where they are the same constant (`ConstantValue::same`), which for an `f64` is not `==`: `Scaled<-0.0>` is not `Scaled<0.0>`, and any two NaNs are one constant (UNIT-13, GEN-13); hgraph writes each as an instance of its own. A comparison of a NaN constant is the language's: false, but `!=` (NUM-5)
- Left: an operator's own generic value parameter given by name; materializing `instantiate` targets with operator generic packs, runtime parameter packs, or static function parameters; unresolved and reflected public input types; temporal bodies; an operation the reader does not work out, a symbol given configuration and a date moved by a tenor

## GEN-9

analyser: done

- Property domains are ordinary concrete value types. A generic domain rejects with `property.domain`.
- Each domain in a clause gets its laws and expects its own identity type (EXPR-5). A repeated domain in one or more clauses, or a repeated property in one clause, rejects at the later domain or property (`property.duplicate`).
- Law queries read the public operator's metadata for the concrete operand type; an ordinary or anonymous function declares no guarantee. Metadata performs no arithmetic transformation.

optimiser: planned

- A recorded law licenses no reassociation across overflow or float effects

## GEN-10

parser: partial

- `type_expansion` accepts a type after `...` in tuples and generic argument lists, including calls and callable references. The parser keeps the pattern and its ellipsis together.
- A cardinality after a pack parameter or a generic pack parameter; `each` and `any` quantifiers. `any` remains a scalar type outside the quantifier form.

analyser: partial

- A type pack stands among type arguments, a tuple's types and the generic arguments of a struct, a call and a reference, only as an expansion, `...Ts` or a pattern that names it (GEN-30), beside fixed arguments. Its bare name there is `pack.unexpanded` at the name (GEN-28); `list<Ts>` and `value: Ts` are `type.not_a_type`, and so is `Ts` as an operand of a `requires` relation, a member of its set or an argument of an operator requirement. An operand of `types` or `arg_keys` in a `requires` that is no type pack is `type.mismatch` where it is written. A struct applied to an expansion whose pack admits no length that fits rejects with `generic.argument_count`, and so does one whose expansions of one pack give a multiple of its length that no count it takes is (`Three<...list<Ts>, ...Ts>`, condition 4). A call's result that writes a struct application of the pack, `Row<...Ts>`, has the pack's types in place.
- The search for lengths that fit a struct's application stops at 10,000 failed tries, and the application is refused with local `generic.length_limit` at the struct's name. Only a list made for it gets there.
- A graph can settle a tuple member or a whole tuple, including one in a struct. Tuple equations bind packs and scalars in declaration order, even when the first tuple settles after the next. Once a sibling fixes a width, a tuple containing a contextual hole can still decide a whole pack or a scalar on either side of the split. The captured width must fit the declared bounds and the count of any shared values, which supply the keys. A generic graph instance reads contextual arguments in written order once their types settle. This includes value pack entries and anonymous callbacks whose inputs come from a pack, even in a graph with no operator selections (FN-17). A literal `null`, an implied member or an empty collection supplies no tuple evidence, even inside a collection or constructor. Whole fields in nested constructors, keys, elements and the selected result payload can supply types and tuple equations once their graph expressions settle. A field waiting for context leaves the other fields’ bindings intact (TYPE-5). Without a tuple, shared values can decide the pack (GEN-2b, GEN-10c, FN-8, TYPE-7, TYPE-14, EXPR-9, #1909).
- A tuple that is not whole decides no pack: in declared order, a later whole tuple, a callback's written input or the values that share the pack does, and the tuple is held to it. A callback decides each pack it names on its own. What the tuple said of a type is a place for another argument only where the graph values it waits for make it whole, a part that another argument gave a type deciding nothing either, nor a later part of it where the first that says anything of the pack lacks a type, and the bounds judge the width of the first tuple that will be whole, a constructor's too. Where nothing decides it, each `null`, empty sequence, `.member` or result form without a type reports the context it lacks, in a block, an `if`, a list, a set, a side of a dictionary or a field of a nested constructor too, the payload of an `ok` or an `err` included, the parts beside the pack keep their own places, and the call's `requires` is not judged. A generic graph reports this at its declaration where no instance can repair it, and otherwise in the instance. The fields of a constructor that share a pack settle together in the same way, each without a type of its own read again in its place as an argument is, and the entries of a written tuple, of a list, a set or a dictionary in it, and the last value of a block or a branch, are then fitted one by one. Each argument of a pack that settles in the graph, a constructor too, says what its own type is once its values settle, an `if` that of its branches and a list or a set of two types nothing, and is then read again in the settled type, so all its entries and branches are judged; a constructor whose place names a pack that nothing before it decides takes its type from its fields, which have no other place, and one at a position beside the pack is read in the type written there; the first entry of a list with a type gives it to those after it, in a generic graph too; a whole tuple that spreads a pack beside no other settles it though a part beside it has no type, and is the place of a list that spreads it beside another pack, in the same argument too; each pack settled so splits the tuples that spread it beside another, in declared order; a field of a construction that stays open is fitted to the types written or settled there (EXPR-5, GEN-2b.4, GEN-7, GEN-8, GEN-10, FN-8, CTRL-10, TYPE-5, TYPE-7, TYPE-14, EXPR-8, EXPR-9, ERR-2, ERR-9, #2076). Left: an operator candidate with no `requires` is admitted with such a pack (GEN-5, #2092); a callback does not decide a pack beside another it names that is settled (#2100); an instance does not hold a named callback to a pack that settles late (#2103); a struct's `requires` over its pack is not checked (GEN-3, #2101).
- For a pack settled in the graph, a positive `any` uses the first matching member and can supply the type of a contextual argument. Value equalities, quantified bindings and dependent defaults are revisited until no more bind. A written constant waits for its type from an ordinary argument or a witness in a tuple or value pack. The instance fits the constant before equalities or defaults copy it, including calls with explicit generic arguments. Independent parts of a written tuple can still give sibling arguments their types. A sized constant can decide a size before a default applies. A list literal takes its size from the resolved place and is checked against it (TYPE-10). An empty collection can wait for a binding through a value equality. Membership cannot bind its unresolved subject. A default waiting for a missing type is not itself a missing argument (GEN-8, GEN-13). A failed binding `any` takes precedence over `generic.unresolved`, which still applies without a requirement (GEN-2d, GEN-3c, GEN-8, GEN-10b, ERR-9, #1909). Left: on an already typed tuple a default can preempt the binding from `any` (#1297).
- `tuple<...Ts>` captures and expands a type pack in element order, including nested types, explicit arguments, cardinalities and repeated captures. Ordinary type parameters remain one element even when their type is itself a tuple. Tuple captures share the existing specialization path with ordinary calls and independently typed callbacks. Forwarded sequences retain their splice position among fixed tuple elements, and must prove the callee's category requirements under the wrapper's stated bounds. Every independent source pack survives specialization. A decisive existential witness or false conjunction needs a guaranteed element: declared bounds and a written cardinality can supply that minimum; an exact `tuple<...Us>` parameter admits the empty pack (EXPR-8) and supplies none, and a pack beside fixed tuple elements cannot. Ordinary value-pack forwarding remains checked in the concrete instance (GEN-7). Tuple indices select a guaranteed member by its pack key, never a sequence marker; positions whose member cannot be determined for every admitted length reject at the declaration. The same effective minimum proves call cardinality. Tuple partition equations reuse settled argument types to a fixed point, tuple operands expand in requirements, and a pack cannot stand beneath an element's `?`. When the pack is empty `tuple<...Ts>` is `tuple<>`, and passing `()` to a parameter of that type binds `Ts` to the empty pack. A pack that a function given in the call reflects (`f: const fn(...{Ps}) -> R`) and `tuple<...Ps>` are bound by the first of the two in declared parameter order, whole; the other is held to it and a mismatch is `type.mismatch` at that argument. A function first keeps its reflected pack, also against a forwarded tuple, so a one-element `tuple<...Us>` of a `Us{1}` cannot stand for two parameters; a tuple first keeps its own types, so `(2, 3)` is `tuple<i64, i64>` and a function taking `f64` rejects, while a function that matches keeps the names it gave the pack. A pack written in the call or settled by a result place comes before both, also where a tuple is read to decide another generic (#1770). Every function argument naming the pack is held to it, and a tuple the function completes (`[]` for a `list<i64>`) reports the element that disagrees. A function type reflects an input it does not name by position. Each source of the pack, tuple or function, forwarded or not, is held to every source before it in declared order, once at its own argument: the lengths they admit (including a function type's own bound, `...{Us}{1}`) must overlap, and the types both settle at a position must agree, so two functions that forward packs of their own and disagree after a forwarded tuple reject. A type counted from the start and one counted from the end are held at each length where they meet, and the source rejects where that leaves no length (#1769). Nothing is known of the types a forwarded tuple holds, so a function that settles every type rejects after one, whatever its width (GEN-7a.1, #1776). The first tuple that settles every type binds the pack where an earlier one left a type open, at its own place in declared order, nested (`tuple<tuple<...Ps>>`), written twice (`tuple<...Ps, ...Ps>`) or beside fixed types (`tuple<bool, ...Ps>`) (#1768). Only a pack of several widths ends the types a tuple settles, and the types after it count from the end; a pack of one width (`Vs{1}`) moves the types after it by that width, so `str` in `tuple<...Vs, str, ...Ws>` with `Vs{1}` and `Ws{1}` is the second type (#1772), and an ordinary parameter is one type. The first source that settles every type binds the pack: a function that forwards a pack settles its leading inputs and the tuple after it is fitted to them, while a concrete function after it binds the whole. Every forwarding function settles its leading inputs, the first to settle a position winning; a function whose forwarded pack must be empty (`Us{0}`) binds the pack whole with its names. Positions both sources settle, at the front or from the end, compare in place, ordinary type parameters included, and a message names the fixed suffix. Another pack's settled width is left out when a tuple is read for the pack, and a pack written in the call or given by a result place is not replaced after a mismatch. A forwarded pack bounded to no type (`Ws{0}`) is no place in a tuple, nested tuples of the pack's types and of a function's inputs included, so the tuple is read without it and keeps a matching function's names (#1771); a forwarded tuple after a function that binds the pack is held to that function's types. A function before the tuple settles the leading types the tuple is fitted to, whatever function follows, and only positions either source settles are compared. Bounds that share no length are reported as admitting none. The value pack's count keeps the reflected keys and points at the closing parenthesis, or at the first argument in excess. A declared bound the reflection reports is not reported again at the call, nor at another function that breaks it, while the bound a function type writes is reported at each (#1766); a function that forwards a pack of its own reflects no count, so the width the call settles, the one every source not reported admits together, is held to the generic's and the function type's bounds once, a forwarded tuple whose packs each have one width (`tuple<...Vs>` with `Vs{2}`) included (GEN-10c.2, #1774). A function argument that is not read as a function reflects no pack, so the reflected pack's `pack.cardinality` is not reported for it; a function that reads and reflects no input is still checked against the pack's bound (GEN-2, GEN-7, GEN-8, GEN-17, GEN-10, FN-8, FN-17, ERR-9). Left: a sibling parameter typed `Ps[key]` can still report a follow-on `pack.name` (#713).
- A cardinality bounds the arguments a generic type's pack takes, and has its upper bound at least its lower. A function type's pack input keeps its written bound on the input, beside the pack (`fn(fixed: i64, ...{Ps}{1:*})`)
- Function and operator calls check the cardinality of captured arguments against the value parameter and its generic type pack. Explicit positional type sequences also constrain the argument count. The HIR records the resolved sequence of types for each captured type pack.
- A function's `each T in types(Ts)` checks its condition for every resolved type in the pack. An empty capture satisfies it. Equality and membership can test the bound type by name. A verdict the analyser cannot give rejects as untold (GEN-3).
- GEN-17 adds quantification over pack keys. `any` succeeds for at least one entry and rejects an empty pack. Type and key bindings project within nested type expressions.
- An `any` equality can infer a const generic nested in a type, such as a fixed list length, from either equality operand; an explicitly supplied value is preserved (GEN-3).
- The body of an `any` may be a membership of a type in a set of types that each name the unresolved generic: the first element, in the pack's or the view's order, for which an alternative can hold binds it, the alternatives of that element taken in the order written, and what follows is checked against the binding (GEN-3). The fragment `keyed`'s four calls check, each in an unannotated `let`, the `any` binding K as `str`, with the `requires` on the operator declaration as it stands in the spec and on the candidate; its deliberate rejection, the reversed arguments, is `requires.unmet` where K comes from the place. An alternative that names `strip_null(T)` where T is not resolved supplies no type, and the set is the alternatives that remain. A bare operator given as the mapped function resolves as today through those alternatives.
- Tuple candidate ranking retains the declared tuple form and compares components using declared variables for captured entries (GEN-5, GEN-12). Explicit callback packs keep their supplied function types, and a template mismatch is reported at the argument (FN-17, GEN-8).
- In a declaration contract, a homogeneous positional candidate pack with a known nonempty arity supplies the elements of a public tuple-pack result (GEN-6, GEN-10). Concrete result mismatches use `impl.result`.
- Guaranteed indexed tuple members retain their pack's universal category facts only where the effective minimum guarantees that key, a minimum only written bounds supply (EXPR-8). Tuple equations are retained inside lists, dictionary values, nullable types, nested tuples and a named type's generic arguments without changing argument reading, so a later operand that decides one pack splits `Boxed<tuple<...Us, ...Vs>>` (GEN-3; #1844).
- Left: key-preserving universal finite-membership and named-call inheritance for indexed members (#723). The direct reflected-member operator proof uses separate alternatives per key (GEN-7).
- Left: positive existential constraints do not yet prove a nonempty pack for tuple indexing (#724).
- A named operator requirement under `each` or `any` checks the value candidates for the current concrete type or key, including nested written types (GEN-16). The candidate's return value does not determine the verdict.
- The borrowed runtime view `schemas(pack)` requires one pack operand even when discarded. A malformed call reports the local `schemas.form` diagnostic. Ordinary value contexts reject the borrowed view.
- `each` and `any` over `field_types(S)` in the `requires` of a function, a candidate and a struct. The view is each field's declared type, a parent's first, with the struct's arguments in place (TYPE-4). Over a type that is no struct neither holds. It is tested in candidate selection (GEN-5) and for a named operator requirement (GEN-16); no body is read. A requirement that comes through the view to itself with no `!` on the cycle holds there. One that comes back to itself outside the view does not hold that way (GEN-16, #1073), and a generic call's requirement is answered with the same steps it was tested with, so it takes the candidate a direct call selects. Where a requirement tested on the way to such a repeat holds with the repeat left out and does not hold with it counted, the program rejects as under a negation, at the call or the requirement that began the whole test (`requires.cycle`, whose catalogue row is proposed; GEN-16 checks a repeat through no view alike). `field_types(Row)` and `field_types(alias::Row)` name a struct that takes no generic argument or whose only parameter is a pack that admits none (the empty pack), or an enum or native type, over which neither quantifier holds; no argument, more than one, a labelled one, or one that is no name, parentheses included, reports `field_types.form`, and a name that binds no type, a generic value parameter or a type pack included, `type.not_a_type`; a struct's type pack is expanded in its fields, and `Ts[key]` takes the member at the struct's key; a candidate's options keep their call values beside the view (GEN-6). A positive `each` says `S` is a struct and makes its requirements known for the field value of a value-code loop over a value of `S` (GEN-7, CTRL-12); each instance rereads the loop with its own fields. Across `||`, in the condition or inside the `each` body, only the requirements both alternatives resolve to alike are known, and an `each` speaks for the parameter its subject is bound to, not one of the same name. `field_types` elsewhere is `name.unknown`.
- One substitution gives a field of a struct with a pack its type with the pack's arguments in place, as `field_types(S)` has it: `Row<str, i64>`'s `tuple<str, ...Ts>` is `tuple<str, str, i64>`. A field read and an atomic check take the one field they name (`specialized_member`); a construction that writes the arguments (TYPE-5), a field left out, a delta's construction and properties (TYPE-16) and `field_types` take every field (`specialized_members`) (#1689). A pack whose arguments a construction has not settled (`Row(cells: ...)`) has no known arity, so the fields that name it stay unknown and the others keep their types (EXPR-5); each tuple that names the pack is charged the sequence's combined weight against the type-size bound (GEN-10).
- Left: the view over a value of an abstract `S` in a loop (hgl_spec#298); a cycle through `!` is not told (hgl_spec#292); graph field loops (#373).

lowering: partial

- Identifies a packed instance by its captured types and keys (`hgl_lower::instances`).
- Left: an argument given to a pack that lowering cannot wire is reported (`WIRE_PACK`).

hgraph: partial

- C++ uses the analysed argument order, names and types when it writes each pack's
  parameters, including an empty capture.
- Quantifier verdicts and bindings are settled in the analyser before C++ emission.
- A struct with a type pack is a class template over a C++ parameter pack, and a tuple field that names the pack expands it, in its delta too; a concrete application names the pack's types in order, and a pack beside fixed parameters takes the rest (#1689). C++ takes the pack last, so the parameters declared after it stand before it in the template; the struct's name and its nominal schema keep the declared order (#2368).
- Such a struct with no generic value has hgraph bundle traits, each of the pack's types a bundle argument (`bundle_value<Ts_>...`), so a concrete application is a temporal value (TYPE-9, #1815). An application with no type argument at all is named bare, `Tagged`, as the analyser writes it; a fixed argument stays beside an empty pack, `Fixed<i64>`.
- Left: reading a pack as a whole and `schemas(pack)`; a second struct pack, one named other than as a direct tuple position (`Ts[key]`, or a tuple inside a named type's argument, `Box<tuple<...Ts>>`), one beside a reflected layout query, or one passed on past its parent's own pack (`F<...Us> : Base<...Us>` of `Base<...Ts, U>`); the hgraph bundle traits of an abstract struct, or of a pack struct beside a generic value, so a temporal value of one is not written.

## GEN-11

analyser: partial

- In a graph, a connection given to a function's parameter binds its generic parameters from the connection's type, at a `ref` parameter as at any other, and a `ref` result is a connection of its type (FN-16): no type holds a reference, and inference removes none
- A window given to a value function's parameter binds as the `list<V>` it holds (TYPE-11, FN-1)
- Left: an operator's call; a requested output's nested variables

## GEN-12

analyser: partial

- Among the candidates a named call admits in a value function, each of the operator's parameters is compared with the other candidate's part for part: a concrete type or a structure over a bare variable in the same place, and a sized list pattern (`list<T, N>`) over an unsized one (`list<T>`) (TYPE-10); a candidate as specific everywhere and more in one place outranks
- A candidate's generics are bound in declared parameter order
- A named function call preserves declared parameter order when an earlier graph argument settles in an instance (GEN-7).
- A callback result explicitly absent is more specific than one that can bind to none (GEN-1), except when GEN-5 prefers keeping the value of an anonymous callback's body. The inputs still take part in the comparison.
- Two function types of one kind and arity that both give a result, or both give none, are compared part for part, each input and then the result: `fn(i64) -> R` outranks `fn(T) -> R` (#851). One with a reflected pack is not
- A `ref` mark adds no priority: candidates are compared by their types, which hold none (FN-16)
- A repeated variable counts once: where two admitted candidates are as specific in every place and the earlier rank steps leave them, the one that writes one type variable in places where the other writes independent ones outranks it, at the top of a parameter or inside its type, in either declaration order and with no declaration tie warning; `rel<T>(a: T, b: T)` is selected over `rel<A, B>(a: A, b: B)` for `rel(1, 2)`, and the second alone takes `rel(1, "x")`. A concrete place still outranks a variable first. Where each shares variables the other does not, neither outranks (owner ruling `q-cfbf4330`, hgl_spec#393 GEN-12b; #1367)
- Left: temporal bodies; a type pack or a value parameter written twice is not counted as repeated

## GEN-13

analyser: partial

- Type constants share canonical identity for equality and collection keys; named declarations remain distinct across modules and constant argument spellings normalize (TYPE-18).
- Local, same-module call/constructor, and module-constant `type(...)` expressions work as generic value arguments on functions, operators, and structs, and emit on the hgraph target via structural `hglrt::type_tag` template arguments (TYPE-18).
- A type or type parameter named in an ordinary value position reports `type.mismatch` at the name (#850).

- A generic value parameter passed on to a marked slot, `take<N>` for `const M: i64`, fits it where that is written, in a call, a function reference, a signature or a field: by the type of its mark, a list's size and a struct's arguments included, or by each type its `requires` states with `type(N)`, and with what the `requires` says of the parameters that type names; `type.mismatch` at the argument, or at the written type that holds it (EXPR-5, GEN-13a, `values/requirements/forwarded.rs`, #1699). A slot whose type names a parameter the call infers, or one of the declaration itself, is left to the call where it is not known to differ (GEN-2). Left: a slot whose type spreads a pack.
- A plain parameter is a type or a value by its uses in the signature; uses that disagree are rejected, and a struct's parameter nothing uses; a value parameter or a pack is not named as a type; a generic value parameter's default, a callable's or a struct's, is of its declared type, as far as how the default is written says what it is, and of the type a call resolves where that names a type parameter: an implied member, `.slow`, is held to the enum the call resolves, so is no `i64` and no member of an enum that lacks it (`type.mismatch`, TYPE-7)
- A value parameter written plain is, in the body, a value of a type of its own: a use that fits no one type is rejected where it is declared, as the same use of a parameter `a: T` is, and what only the argument's type decides is judged in the instance, with the type of a list, a tuple or a `Type` the call gives kept. This holds too where only a default says that it is a value. A binding inferred from a parameter whose types a `requires` lists is of each of them (GEN-13b, GEN-7, GEN-7d, EXPR-5). Left: an operation on it under `type(N) in {...}` is judged only in an instance ([#2425](https://github.com/hhenson/hgl-compiler/issues/2425))
- A default that names a generic parameter before its own is of what that one takes, at a call and in a struct written with no arguments (`W2` of `<const A: i64 = 1, const B: i64 = A>` is `W2<1, 1>`); one that names its own, or one after it, gives it no value, so a call that leaves it is `generic.unresolved` (GEN-8); a call in the function's own body that gives a parameter its own, `rec<N>(v)`, gives the default that one and a struct written with no arguments `generic.argument_count`
- Generic arguments that are the same, each type canonical and each value one constant (UNIT-13), make one type or one instance, and arguments that differ another: of the worked fragment, `Scaled<1>`, `Scaled<1.0>` and `Scaled<1.00>` are one type, and a `Scaled<-0.0>` where a `Scaled<0.0>` is expected is `type.mismatch`
- A result-only parameter bound to none denotes no result and identifies a separate instance (GEN-1).
- Calls and symbolic operations whose candidates become known in a graph instance contribute to the same bounded traversal of instances and their requirements (GEN-3, GEN-7).
- "Where the instances of one declaration never end when the program is compiled, the program rejects": no more than `hgl_analyser::INSTANCES` (4096) instances of one declaration are followed from one call, by the analyser and by `hgl_lower`, and a call past that is `generic.instance_limit`, at the call that makes the first of them: the worked fragment's `climbed`; through constants worked out from the body's own parameters, and through a type that grows, `nest<list<T>>`
- One operator's requirement is under test no more than 128 times at once (`REQUIRING`), each a candidate's answer requiring another: the instances of one declaration. A chain through distinct operators is not bounded, and the analyser takes more stack where it runs low (`stacker`). A list's text formats at every depth the parser reads (FMT-5, #711). Where that bound leaves a call untold, `text<T>(T)` requiring `text(list<T>)`, it is `generic.instance_limit` at the call: a call that selects by it, a function's or a struct's `requires` at a call, a construction, a written type or an instance, and an FMT-5 conversion in place of `operator.no_candidate`. A condition another conjunct settles is judged by that. A struct applied with a declaration's own parameters, `Only<T>?` in `Outer<T>`, is judged for each instance, and a member a body's `requires` admits reports the bound as a call that gives it does (GEN-7). A type written in a test, and an application of a reflected pack member, `Only<Ps[key]>?`, are judged for the instance a call makes (GEN-17). A discarded candidate reading restores its charge against this bound; the reading that stands charges its own tests.
- The forwarding walk uses the same argument size and nesting limits. It also reports `generic.instance_limit` at the initiating call after more than 64 increases in the pack width of one declaration along a path.
- A const input that grows through a forwarded call, `grow(p + "x", ...args)`, makes a new forwarding instance at each call, and the walk reports `generic.instance_limit` at the initiating call past the same instance bound, or where its text passes the argument size (#706). A walk that has followed an instance for a call does not follow it again for that call, and a call where any walk meets the bound is reported once.
- `type(N) in {i64, f64}` and `type(N) == i64` in a `requires` read `type(N)` as the query of TYPE-18 and make a plain `N` a value; at a call the ordinary type of the value `N` is given is held to the set (`requires.unmet`), and it gives `N` no value (`generic.unresolved`, GEN-8); on a type parameter it is a kind conflict. `type(N)` is the type `N` is declared with, `const N: list<i64>`, or else that of its value, a list, a tuple or a module's constant too (GEN-13b, `a_requires_reads_the_type_of_a_list_or_a_tuple`); of a value that has none, `[]` or `null`, it is not known, and the call is `requires.unmet`. Grouping the query changes no verdict: `(type(N)) in {i64}` is judged as `type(N)` is, for a resolved pack call, accepting `7` and reporting `requires.unmet` for `7.5` (partial, tested: `a_grouped_query_decides_pack_membership`; other groupings and other query forms are not checked).
- A membership in a set of types, `T in {i64, f64}`, and an equality with a type, `T == Row`, make a plain `T` a type, and one with literals, `N in {1, 2}`, makes `N` a value. `X == X` says nothing, so a struct's `X` with no other use is `generic.kind_unresolved` (#1369). `U == T` makes U the type T is. A name of a value, a constant or a `const K: Type`, says nothing, as that value can be a type. Tests: `generic_arguments`.
- Left: a default that names anything else; the kind any other constraint gives; a call that supplies no type for a function's parameter its signature does not settle

## GEN-14

parser: done

- `<` after a name read as generic arguments or comparison. When both parse, retain both subtrees through the enclosing operators and comma list (EXPR-1, EXPR-2). A nested comma can end an arrow (FN-10) or distinguish a set from a block (EXPR-9, CTRL-10). Delta labels and additive-only operands constrain the trial (TYPE-16, EXPR-16, GEN-3).
- A spaced `<` after a name can compare inside a generic argument (LEX-27). A bare `>` closes the current list, and parentheses admit a greater-than comparison (GEN-14c). Each angle list isolates its runs from restrictions outside the list. Comparison trials distinguish a comma list from a single expression at the same source range.

analyser: partial

- A compiler limit on overlapping alternatives reports local `generic.choice_limit` at the enclosing expression.
- In a struct's application the parameters after the type pack take the last arguments, and the pack what is left (GEN-10c, condition 4). A call's list still gives a pack every argument from its place on.
- A generic call directly inside a chosen comparison is checked as an ordinary call.
- The original name decides which subtree to check. Comparisons use ordinary operator typing, including when a comma supplies another argument to the enclosing call. A generic binding checks each argument against its parameter’s kind without fallback. Rejects an invalid application when `<` touches a generic function or operator name. A generic type name used in a comparison also rejects. A deferred unqualified operator call replays through its constructor arm in an undecided run; a run with no constructor arm has no unqualified name to replay and stays deferred (partial, GEN-7).
- A contextual `Type` argument supplies the descriptor in a known type slot and uses ordinary value lookup in a value slot. Callable signatures and constraints settle their declared slots before call arguments are read, including operator and pack slots. Where the call supplies the kind, module/imported constants and local value bindings take precedence over the descriptor fallback. Value-only lookup diagnostics are retained only on the value path; GEN-8 still requires a constant.
- With no value named `Type`, a known value slot rejects the descriptor as the wrong argument kind, including struct annotations and constructors.
- Function pairs defer the contextual spelling until the existing FN-4/6 role selection supplies the receiving signature. Declaration order cannot choose a type or value interpretation.
- A named constant or generic value parameter supplied to a type slot reports `generic.argument_kind` in a written named type, constructor, call or `instantiate` request (#1393). The first operand of built-in `list` is a written type and keeps the UNIT-10 name check.
- After a pack argument whose length is a range, the next argument reports `generic.argument_kind` if every permitted length puts it in a slot of the other kind. If some length fits, the application is left for the pass that resolves the pack (GEN-10).
- Checks the generic arguments of an `instantiate` request against the target callable (or pair) parameter kinds, arity, pack bounds, and dependent value-parameter types (#1018).
- Left: a parameter or local binding name written as a generic type argument in a call or constructor is not yet rejected with `generic.argument_kind` (#1622).

## GEN-15

parser: partial

- Negation binds tighter than conjunction, which binds tighter than disjunction. The new `any` form and named Boolean terms await #367.

## GEN-16

parser: partial

- One form for constraint calls, with optional options in braces and an optional result arrow (GEN-16h). A `{` after a name opens options only where a `(` directly follows its `}`
- Left: a `var` or `const` modifier before a requirement's argument, which the spec proposes (#1052)

analyser: partial

- A constraint call, or a call inside an operand, of what is neither an operator nor a constraint predicate, `small(T)`, and an operator's name alone reject where the `requires` is written (`requirement.callee`, local, and `type.mismatch`)
- A constraint call that names an operator is a requirement
- An operand written as a value, `answer(7)`, or a set, `answer({i64, str})`, rejects where the requirement is written (GEN-16, `requirement.operand`); a type, a generic type parameter and a pack member `Ts[key]` stand, and an index built on a name nothing binds keeps only `name.unknown` where the name is read (UNIT-10)
- The options in braces are part of a requirement (GEN-16h): a constant for one that candidates declare as a generic value parameter, `paced{mode: M}(T) -> T`, and a type for any other, `eq_{abs: f64}(T, T) -> bool`. One of the other kind is `requirement.operand`, one given twice `argument.duplicate`, one that no candidate declares `argument.unknown`, each where it is written. A candidate answers as it admits a call that gives them.
- A graph's requirement, and that of a candidate that is a graph, takes a temporal candidate as well as a value one (GEN-16b). A call in an anonymous value function of a graph takes a value candidate, which each instance selects
- Warns of a `requires` that does not match its body (GEN-16i): `requires.incomplete` at a use whose options no requirement that states it names, with the requirement to write; `requires.unused` at a requirement that states no use in the body, never of a candidate, and with the one to write where a candidate of another operator asks for it; `requires.excluded` at a type or value a membership lists that every call rejects for what a function called or a struct applied there asks of an operator, through functions that state nothing. Each can be acknowledged (ERR-10). Core's own source, which the compiler supplies, is not warned of
- Left of GEN-16i: a requirement in an `each` is warned of only where the body has no use of its operator at all, one whose operator the body also uses with no operand, or on operands not yet typed, is not warned of, and what an anonymous function bound to a name calls gives no `requires.excluded`
- A value candidate that marks a parameter `var` answers as any other (GEN-16b), and each instance checks that what the body gives it is a place (GEN-16g)
- Of types that name a generic parameter of the body, a requirement is not met only where no type the parameter stands for has a candidate: each candidate refuses by its own `requires` or the operator's, has another form, as every candidate of `compare_` does for a `tuple<U, i64>`, or gives a `T?` where the type asked is no `?` (#2771). Otherwise it is not told, under a `!` too, so a candidate that requires `!(add_(T, T) -> T)` takes no `U` the body says nothing of (GEN-7b, #2364)
- Where a call selects a candidate it is tested with the candidate's generic parameters in place, as the call it names would select: one most-specific value candidate admits the types supplied and gives the arrow's type where one is stated, the operator's defaults taking part (GEN-8)
- A requirement's result arrow is taken as written: a candidate that gives `result<R, error>` or `R?` answers no arrow of the payload, `-> i64` over a `result` or an `R?`, and `-> i64?` over a `result`, reject at the call (`requires.unmet`) because a required call cannot materialize the implicit read (ERR-15, hgl_spec#306). The result asked whole, TYPE-14 widening to `T?` over a candidate that gives `T`, the GEN-5 guaranteed candidate asked for the complete result, and the ordinary direct-call read (ERR-15) are unchanged. The rule holds for every operator: Core's `convert(T) -> str` is not answered by a candidate that gives `result<str, error>` (#939), with no rule special to `convert`
- A call of a declaration that states requirements records what answers each (`hir::Answer`): the value candidate selected with the call's types, with its own requirements answered; or, in a generic body, the requirement of that body's declaration that states the same. An unarrowed query accepts a stated arrow. An unarrowed stated requirement answers an arrowed query only when the operator's public result is fixed independently of every operator generic; an open or operand-dependent result proves no arbitrary arrow. Thus fixed-result `compare_(T, T)` can admit its OPS-12 defaults, while open-result `convert(T)` cannot prove `convert(T) -> str`. Repeated-parameter conflicts and nullable-pattern stripping are not result inference.
- `Program::instance` gives a generic declaration's signature and body for one call: its generic arguments in place, and each operation it requires as the call of the candidate that answers there
- A function's requirement that does not hold at a call of it, and a struct's where it is constructed, is `requires.unmet` (GEN-3)
- A test that comes back to a requirement still being tested, the same operator, types and output, does not hold that way: `text(T?)` requiring `text(T)` takes no `bytes` (#1073), directly or through another operator. `format("{}", v)` is the call `convert<str>(v)`, and not a requirement under test, so both select alike
- Where the test comes back with a `!` on the way, a `!` that the repeat or any requirement between the two stands under, the term it stands in has no answer and the rest of the `requires` is read. Where the answer needs that term, the program rejects at the call or the requirement that began the whole test (`requires.cycle`, whose catalogue row is proposed): `first(1)`, whose candidate asks `!second(i64)`, whose candidate asks `!first(i64)`. The test that began the whole test is not told, and each check finds its own cycle, so repeated checks and the requirements they answer report nothing beside the cycle
- A repeat with no `!` on the way and a requirement tested on the way is checked both ways: the test of the whole requirement is run again with the repeat counted and with it left out, and where a requirement's test holds with the repeat left out and does not hold with it counted, the program rejects at the call or the requirement that began the whole test (`requires.cycle`, whose catalogue row is proposed), as where the repeat admits a second candidate as specific as the one that took the types. The two runs report and keep nothing of their own; a repeat met before any requirement was tested flips nothing on the way, and a requirement tested above the test the repeat comes back to is not on the way to it, so neither rejects
- A taken-back candidate reading restores the whole-test root, both repeat records and the cycle count, so a trial cannot change a later requirement's cycle verdict or explanation
- A rejection whose test left a candidate out as a repeat names the candidate and the requirements from its `requires` back to it, in order (`operator.no_candidate`, `requires.unmet`, each citing GEN-16 beside its own rule): `same(P(x: 1), P(x: 1))` names `same<T>` requiring `differ(P, P)`, whose candidate requires `same(P, P)`; `show([1, 2])` names `show<T>` requiring `show(list<i64>)`; `two(1)` names the three requirements in order. One with no repeat in its test gains no note, and a repeat through a `field_types` view, which counts, is not named
- Left: a predicate, and the arrow rejected on one; a requirement checked where it is declared
- A call of a function with a type pack, and that function given as a callback, records what answers each requirement its condition states of itself, once the pack's types are settled (GEN-10, #1780).

lowering: partial

- Reads each instance's body as the analyser's monomorphisation made it, each operation
  the declaration requires already the call of the candidate that answers it
  (`hgl_analyser::monomorphise`), and gives instances with test-local answers names of
  their own even when the generic arguments are identical (TST-1, `hgl_lower::instances`).
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- Left: An operator requirement left without an executable answer is reported. Function
  law predicates are settled by the analyser (GEN-18).

## GEN-17

parser: partial

- Reads a function type's named pack and `arg_keys` and member types in requirements. `Ps[arg]` has a type form, with an index tree in positions that also allow values.
- Reads `key in arg_keys(Ps)` at comparison precedence in a body, and `arg_keys(Ps)` as the iterable of a standalone `for`.

analyser: partial

- Reflects the selected callback's fixed suffix and its supplied positional and named pack entries. A dependent pack keeps the callback parameter keys and the types written at the call.
- Evaluates `each` over `arg_keys`, constant key membership, and keyed type projection. At a concrete call, equality and membership inside `each` or `any` use the current key in a written type's value arguments, including `Field<k>` (GEN-3, GEN-10). Candidate requirements can compare bare pack members. A missing member of a known pack reports `pack.name`.
- A constant position asked of a pack that holds the caller's, `1 in arg_keys(Ts)` with `Ts` as `...Us`, holds where every length the body admits reaches it and fails where none does, by the bounds of `Us`, those of a function type that reads it, and the keys or the `any` its `requires` states (GEN-7c, GEN-10, GEN-17c). Where a function or a named pack may name the entries, a stated key of `Us` tells it only where the call gives on the function that names `Us`, the first that reads it; the names the call gives tell it too. Otherwise it is not told: the call rejects where it is declared, or waits for the caller beside another pack given on (#2786).
- A `requires` compares a quantifier's key by `==`, `!=` and membership in a set, on either side of it (`w in {k}`), with a literal, a module constant, a generic value parameter or another key (GEN-3, GEN-17a, UNIT-13).
- In a pack comprehension, `arg_keys` names a declared type pack and the iteration name is a compile-time key. In a concrete inline spread, a membership condition tests that pass's key against the resolved type pack and gives a constant `bool` (GEN-7).
- A standalone `for key in arg_keys(Ps)` in a body has one pass per key, in the pack's own order, composed only in the instance that supplies the pack; elsewhere the loop is left for each instance (GEN-7, CTRL-16). In a pass the key reads as its constant, a name as a `str` and a position as an `i64`; `key == c`, `key != c` and `key in arg_keys(Ps)` select the constant branch, and `Ps[key]` names the member type where a type is written. The iterable is checked where it is written: one binding name, and `arg_keys` of a single type pack name (`arg_keys` of no name or of a type parameter rejects).
- A generic call that receives another function parameter checks its pack requirements when the caller supplies the reflected types. The receiver's fixed positions determine which original inputs its pack reflects.
- An operator callback reflects the public declaration's parameter names and the selected candidate's types (FN-17).
- The first callback in declared order to settle a pack supplies its keys and types. A later disagreement reports `type.mismatch` at that argument and leaves the first binding in place (GEN-2). A rejected callback supplies no type for a later value. Operators exclude a candidate whose callbacks disagree, including disagreement in the public signature, before reporting a tuple mismatch.
- A forwarding callback fixes its leading types. The caller's pack and the callback's own bounds constrain the remaining width. An empty tail settles the whole pack. Functions and operators compare these positions and widths across callbacks and tuple captures (GEN-10, FN-17). A tuple literal after a callback takes its leading types from that callback (EXPR-5). An operator's requested result can supply the remaining places of a literal only when the whole input fits that reading with all bound packs expanded. Input tuples and concrete callbacks can determine the split between packs independently of the result width. A later input may supply a sibling pack while the result gives a literal its places (GEN-2b.1, GEN-3, GEN-5). An operator tuple and forwarding callback that disagree report `type.mismatch` at the later argument. A callback that cannot meet its own bounds rules out the candidate before the tuple is checked. Left to check at instantiation are callback names lost to tuple positions (#1976).
- Forwarded widths must overlap the template and generic bounds even when a tuple leaves the width open (GEN-10). A function reports an impossible callback at that argument before comparing tuple inputs or counting values (ERR-9). A concrete callback and one with an empty tail report a shared generic bound once.
- Each positional or named value pack must fit the reflected width (FN-8, GEN-10). An open callback's fixed inputs keep their declared types in the result and in `requires`, even when a fitted expression keeps its own type. The values supply the remaining types. An operator uses the leading places for contextual values before checking its public requirements and inferring its result (GEN-3, GEN-4, EXPR-5). A deferred computed spread can supply missing values at instantiation. Written values still count against the maximum (FN-19, GEN-7). A count outside the bounds reports `pack.cardinality` for a function and excludes an operator candidate.
- Leading inputs of a forwarded callback omit empty tuple splices (GEN-10). Operator candidates admit the same checked nullable and result reads (ERR-12, ERR-15) and lifted window and atomic inputs (FN-12, TYPE-9) as for fixed inputs. A temporal candidate also takes a connection at a forwarded `signal` input (TYPE-12).
- An inherited configuration default retains the public operator's reflected pack keys, fixed prefix and forwarding metadata, separately from the selected candidate's packs (GEN-6, TYPE-18).
- Specializes a pack-member type written as a function call's generic argument (GEN-8), including within another type. A missing key reports `pack.name`. A positive member-type equality, including one stated for each key of a pack, can admit a constrained call under GEN-7. A call with an untold member type remains unsupported in the target.

## GEN-18

parser: done

- Reads law-predicate calls and bare Boolean generic terms, including their negations and Boolean combinations.

analyser: done

- An operator's own `requires` that asks a law refuses a call whose function has not got it, or is not known to: `operator.no_candidate`, at the declaration of a wrapper that does not state the law (GEN-7c, GEN-18b, #1399).
- `associative(f)` and `commutative(f)` query a supplied function's public operator and concrete domain, in requirements and bool generic defaults. Explicit options override defaults.
- A law-predicate default uses the plain one-argument form. Grouping and recovery are followed to the predicate, with the whole default's span kept for the report: `((associative(f) junk))` is still `associative(f)`. Calls with braced configuration, including empty braces recovered after EXPR-10, resolve in the ordinary UNIT-7 default scope. Their configuration and positional argument types are checked at the arguments through grouping (EXPR-5), with the generic value parameter's declared type supplying result inference (GEN-2).
- A built-in law requirement must name a formal parameter that takes a function; other operands reject at declaration. An operator bound to the same callee name retains ordinary GEN-16 callability checking, including through a selective import, independently of its bool result.
- A `requires` that asks a law beside another condition, `T in {i64, f64} && associative(f)`, is judged once with everything the calling body states: its laws, its type memberships and equalities, and its operator requirements (GEN-7c, GEN-18b). A law the body does not state is not known there (#2273). Where the call gives on a pack that only the body's caller supplies, a condition false whatever the pack is rejects beside the law (GEN-3, #2771).
- A function that asks a law of its own function parameter and is itself given to an operator, `pass(twice_by<i64>, plus, 2)`, has its `requires` judged with the function the call's dependent pack binds to that parameter (condition 2, FN-17e condition 2, #2790). A condition false whatever the law is rejects where the function is given; so does one that holds with neither answer to the law, `associative(g) && !associative(g)` (#2809). A law of a parameter the call binds nothing to, as one that the pack leaves out by `without` (FN-8d), is not asked there. Where the body gives that parameter a function, `f(plus, ...args)`, each instance judges the law of that one and rejects at the call that makes it (GEN-7p, FN-19b condition 4, #2794).
- A wrapper is checked at declaration under its own stated positive or negative law (GEN-7). With no guarantee it rejects even if two candidates cover both values. A bool generic explicitly given onward under a membership in `{true, false}` selects its candidate in each instance (GEN-3). The corrected #367 ruling is tested.

- C++ receives the already-resolved bool options and selected candidates; this rule needs no runtime law query or target change.

## GEN-19

analyser: partial

- `getattr_(x, name)` with a constant `str` name is the read `x.name`: a literal, a constant, a named argument, and the name of a field loop's pass (CTRL-15), in an ordinary body and in each instance of a generic one. It types and rejects as `x.name` does (`member.unknown`, EXPR-7). A value whose type has no member the language reads, an enum among them, keeps the operator's candidates; a name that is not constant leaves the call to them, which core has none of (`operator.no_candidate`, GEN-5). In a generic body the read of a value of the loop's own type has that pass's field type, so an `each` over `field_types(S)` covers it; a value of another type is checked in each instance (GEN-7). Outside a loop, a parameter its requirement states is a struct is read in each instance, where a missing field is `member.unknown`; one with no such requirement keeps the operator's candidates, those a requirement states. Tested in `value_code.rs` and core's `tests/conformance/runtime/struct_iteration.hgl`; `examples.generic_stats` uses it.
- A `bytes` has the one member `is_contiguous`; any other is `member.unknown` (condition 6, TYPE-24, #2824).
- Left: index and member syntax binding a program's `getitem_` and `getattr_` candidates (#1283).

## GEN-20

analyser: partial

- An assignment to a place that is never assigned rejects with `binding.immutable`: a module `const`, a field of an `error`, a part of `out` of a `ref` result, and a compound assignment to that `out`. An assignment to `.value` or `.error` of a result, or the place given to a `var` parameter, is one `binding.immutable`, and not the guard's `result.required_variant` (#1282): through a nullable read, from a module constant, from a capture, when the place settles in a graph instance, and before the exact write-back type is checked. A read in the place's own index keeps its report. A compound assignment to `out` outside a `when` reports `out.lifecycle` once.
- Left: assignments bind `setitem_` and `setattr_` and select their candidates; a list write's option, a program candidate's read and write-back, and the places in composition.

## GEN-21

analyser: partial

- In composition and value code, bracket reads and assignments reject a constant index outside a fixed list or its atomic wrapper with `list.index` (EXPR-7, GEN-33). Growing lists and runtime indices keep their existing behaviour.
- In composition, a connection of `atomic<K>` is a key of a `dict<K, V>`, read or written, as one of `K` is (GEN-21a, GEN-21e, #2393).
- Left: structural composition binding of `getitem_`, `getattr_`, `setitem_`, and `setattr_`.

lowering: partial

- A list connection read at an index takes one of three paths (`hgl_lower::wire::children`). A connection index is followed by position (`Follow::Position`). An ordinary index into a growing list is selected directly where it is a known nonnegative constant (`Selector::At`), and otherwise followed as an offset (`Follow::Offset`), whose sign the runtime reads (EXPR-7). An ordinary index into a fixed list is selected directly.
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- For graph assignments to fields, tuple positions and elements of a fixed list
  at an ordinary index, each index evaluated once before the right operand, the generated C++
  saves each parent once and writes back innermost first (GEN-21e.2–3, Core IDX-7).
  Plain assignment reads the parents after the right operand. Compound
  assignment reuses the parents saved while reading the left operand,
  even if the right operand rebinds the root (EXPR-18).
- Left: writes through growing-list, dictionary and live indices or atomic fields, live indices into
  growing lists (`LIVE_LIST_INDEX`: the runtime follows a live index into a fixed list only).

## GEN-22

analyser: done

- Proposed rule (#1356): rejects a candidate that declares a fixed parameter where its operator declares a pack (`impl.pack`, GEN-6a), reported in `signatures.rs` and tested in `forms.rs`.

## GEN-23

analyser: partial

- Proposed rule (#1356): rejects a candidate that omits `const` or `var` on a parameter or callback type (`impl.parameter`, GEN-6c), reported in `values/candidate_contracts.rs` and tested in `forms.rs`.
- Left: rejecting a candidate whose parameter writes a type other than its operator's (`GEN-6b`, #812, #1052).

## GEN-24

analyser: done

- Proposed rule (#1356): rejects requirement-evaluation cycles through a negation (`GEN-16e`), through a candidate admission flip (`GEN-16f`), or through `field_types` (`GEN-10g`) with `constraint/requires.cycle`, reported in `values/requirements.rs` and tested in `requirements.rs` and `field_types.rs`.

## GEN-25

analyser: planned

- Proposed: allows a `var` or `const` modifier before a type argument of an operator requirement (`GEN-16g`) and rejects it before a constraint predicate argument or non-type (#1051).

## GEN-26

analyser: planned

- Proposed (#1356): `setitem_` list `outside` option (`GEN-20c`: kind and `.fail`/`.skip` values settled by Core's declarations).

## GEN-27

analyser: planned

- Proposed (#1356): parameter names of `setitem_` and `setattr_` written in GEN-20 and GEN-21 illustrations, settled by Core's declarations.

## GEN-28

analyser: done

- A type pack's name among type arguments outside an expansion, `tuple<Ts>`, `Pair<Ts>`, `echo<Ts>(x)` and a reference `echo<Ts>`, is `pack.unexpanded` at the name. The pack an enclosing expansion's pattern takes is one type there.

## GEN-29

parser: done

- Calls and callable references accept expansions among generic arguments.

analyser: partial

- An expansion among a call's or a reference's generic arguments for a parameter that is no type pack, or for a callee with none, is `generic.argument_count` at its `...`; a call of a value and temporal pair rejects only where both members do. `echo<...Us>(xs)` gives the callee the caller's pack whole, the empty pack included, also where the callee writes its pack in a pattern or a struct (`columns<...Us>(xs)` is `tuple<...list<Us>>`).
- Arguments written out for a callee's pack that holds the caller's are held to every length the caller's cardinality admits: one beyond the least is `pack.cardinality` at that argument, fewer than the most at the closing parenthesis (GEN-29a, condition 3). Each has the type at its place among the written types: under `Us{2}`, `count<...Us, i64>` takes `Us[0]`, `Us[1]`, `i64` (condition 2). The parameter's own bounds hold beside the caller's (`two<...Us>(xs[0])` for `items: ...Ts{2}` under `Us{1}` is `pack.cardinality`, GEN-10c). Calls of operators are held the same way, and a fixed input that spreads the written pack, `xs: tuple<...Ts>`, takes the written types. In value code a pair's value member alone is held to an expansion (FN-4).
- Left: condition 4's positive conjunct `tuple<...Us> == tuple<...>`, which fixes the caller's pack, is not read for that count; the declared cardinality alone is.

## GEN-30

parser: done

- The operand of an expansion is a type, including a pattern such as `list<Ts>`.

analyser: partial

- A pattern, `...list<Ts>` or `...Pair<As, i64>`, is read with its pack one type in it, whatever the pack's cardinality, and is written once for each type the pack holds, in a tuple's types and a struct's arguments. Its pack is the first it names, in written order; another pack's name stands as outside an expansion (`pack.unexpanded`). A pattern that names no pack of the declaration, `...i64`, `...tuple<...Ts>`, `...Qs[item]`, is `pack.undeclared` at its `...`. An expansion inside a pattern of its own pack, the `...Ts` of `...tuple<Ts, ...Ts>`, is every type of the pack (condition 2). A tuple index counts a pattern as its pack's types, `Ts[k]` in the pattern (EXPR-7). A field of `Columns<...Us>` keeps `...list<Us>`. A pattern counts in the type-size bound once for each of its pack's types, nested ones included.
- Left: a pattern among a call's generic arguments that gives the callee a pack of the caller's (`f<...list<Us>>`) has no type for the callee's pack until an instance.

## GEN-31

analyser: partial

- A tuple or a struct application that writes an expansion is matched with an argument as any other type is, binding an unresolved pack to the types the fixed arguments leave, from the front and the back, each matched with the pattern where there is one: `tuple<bool, ...Ts>` given `(true, 1, "a")` binds `i64, str`, and `tuple<...list<Ts>>` given two lists their element types. A struct's value arguments before and after its expansions are matched one for one. An argument that is itself an expansion, `tuple<...list<Us>>`, binds the pack to the caller's (`...Us`) and counts as many as it may hold. A construction takes the pack its field binds: `Columns(cells: ([1], ["a"]))` is `Columns<i64, str>`. A fixed tuple outranks a pattern's expansion that admits it (GEN-5). Two unresolved packs in one list bind neither (`generic.unresolved`) until another argument binds one.
- Left: a pattern that names another unresolved generic beside its pack binds that generic from the first element only. The match with a result's place and with a construction's field value takes the same path and has no test of its own.

## GEN-32

parser: done

- The parser rejects `tuple<...{Ks}>` at the opening brace with `syntax.expected_token`.

analyser: done

- An expansion gives a pack's types without keys. Where a tuple decides a pack that a named pack of the declaration also takes, the named arguments give the types their keys, and are held to them: another count is `pack.cardinality`, another type `type.mismatch` (`defaulted((0, ""), size: 2, side: "bid")` reads `arg_keys(Ks)` as `size`, `side`). An operator's candidate keeps the keys the same way. A tuple that holds the caller's pack is held to it: the named arguments are as many as it holds, each of the type at its place.

## GEN-33

analyser: partial

- The proposed `type/list.index` points to the out-of-range constant in a fixed-list bracket read or assignment (EXPR-7, GEN-21).
- Left: explicit calls of the indexing operators and their options.

## GEN-34

analyser: planned

- Proposed rule added by the Spec pin raise (#1453); its row and citations are #1356.

## GEN-35

analyser: planned

- Proposed rule added by the Spec pin raise (#1453); its row and citations are #1356.

## GEN-36

analyser: planned

- Proposed rule added by the Spec pin raise (#1453); its row and citations are #1356.

## GEN-37

analyser: partial

- Rejects a `getattr_` or `setattr_` candidate outside core declared for a `bytes`, or its `T?` or `result`, with `impl.member` at the parameter's type (TYPE-24, #2824). Tests: `bytes_members`.
- Left: one declared for a struct, `error`, a native type, a date or clock type, or their `T?`/`result` (#1620).

## GEN-38

analyser: planned

- Proposed: rejects a `getitem_` or `setitem_` candidate outside core declared for a list, dictionary, tuple, or their `T?`/`result` with `impl.index` (#1610, #1620).
