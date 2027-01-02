## OPS-1

analyser: partial

- In a value function a symbol is the call of the core operator it stands for, and admits the operand types that operator's candidates declare, core's and a module's own; any other pairing rejected (`operator.no_candidate`)
- Its operands are read as the call's arguments are, and the type its place expects is requested of the candidates
- Numeric arithmetic and text concatenation use the same candidate selection in node hooks and graph composition.
- A constant expression is worked out for numbers, text and tenors, and for durations: `+`, `-`, `*` and `/` with a number (OPS-10), and `/`, `//` and `%` of two.
- Left: a calendar given as a connection to a date symbol (#493); an instant's arithmetic in a constant expression has a type and no value.

hgraph: done

- Writes the selected arithmetic, text, instant, duration and tenor operations through
  core candidates for supported value and temporal forms.

hgl-rust: partial

- The shared text and byte cases check concatenation and text repetition, including
  the negative-count failure. Value code writes both.
- The native table covers unzoned temporal arithmetic, including `date + time`,
  shifts and differences, and duration arithmetic, which value code and lifted calls
  write. Zoned operations (V3b) still wait.

## OPS-2

analyser: partial

- A comparison of constants in a generic argument, a size or a guard compares a nullable part's payload, and a dictionary's values, by the `compare_` selected for the type (GEN-8c, `constant_comparisons`, #5275). Left: a set, an `any` or a result that holds a struct, where the program declares a comparison. It has no value there, and an argument reports `generic.argument_constant`. Nor have two dictionaries where one entry differs and the comparison of another fails, as a dictionary has no order (CTRL-12).
- A constant `==` or `!=` of two lists, tuples or dictionaries whose type a `null` or an empty list leaves open asks each part's own equality, as one of a known type does (#5485, #5703). So does such a one in a `requires` (GEN-3), and one where only a test declares the `compare_` of a part that an instance then selects (TST-1). Left: where a declared comparison in view may take the whole of an open type, there is no value, and an argument reports `generic.argument_constant`; so too where an empty list leaves it open whether the whole has an order and the view has a `compare_` of a number at a position (OPS-12, OPS-14). Tests: `scalar_comparisons`, SDK `demo.scoped_comparisons` (#5686).
- Constant arguments order dates by calendar fields, times by clock fields and datetimes by UTC instant (GEN-8c).
- Structural equality requests core's default `eq_` for an abstract struct part, so its instance selects the held fields' candidates in the comparison's view (OPS-12, OPS-14, #4630).
- Structural equality compares an atomic field by the equality of its held value, including in a recursive struct (TYPE-9, #3723).
- In a value function, ordering between two of one ordered type and equality between two values of one type, by symbol and by name through core's candidates
- Selects Core's unsigned-octet ordering candidates when both operands are `bytes`.
- An operand that is a generic parameter is compared as its declaration's requirements state (GEN-7)
- Direct tuple equality under a finite membership checks the position types for each member. A query in a struct argument can yield a different type in each instance (GEN-7, TYPE-18, #1836).
- Two zoned datetimes, in a value function, a hook and a graph: `==` and `!=` select core's candidates for them. The ordinary `utc` parameter can be a lifted input (EXPR-14). A zoned type has no ordering.
- A tuple written out beside a `T?` operand of `==` or `!=` is read as its `T`, so its entries are fitted to `T`'s positions, a `null` among them, and so is a list, a set or a dictionary written out there, `[]` among them (TYPE-14, EXPR-5, EXPR-9, #1742, #1756). So is a constructor that writes no generic arguments, or a call whose result takes its type from its place, on either side: `Box(value: 1) == p` for a `Box<f64>?` `p` (GEN-2e, #2437)
- `==` or `!=` with a nullable operand, where a program declares a candidate of the operator, `eq_` or `compare_`, is first selected as any call is, tentatively; a selection that reaches a declared candidate taking a `T?` as a `T?`, or a result whole, stands with what its call reports (GEN-16), as does a tie (`operator.ambiguous`, GEN-6), with contextual operands read as its parameters (OPS-12, GEN-5, ERR-15). Otherwise it is recorded as written, with its test candidates (TST-1). Judged with a result operand's payload read (ERR-15), a pair that is no values of one type (an unrelated type, a tuple of another length, or one written out whose entries do not read as the other's positions, a nullable of another payload, two numbers of different types, a nested result) is selected as any call is, its operands as written: with no candidate it is `operator.no_candidate` (#1749). A test against `null` stays one.
- Where core's structural `eq_<T>` is answered, and where a `T?` is compared with a `T`, records what `==` selects for each part's type, a tuple's positions, a nullable's payload, a result's value and error, a list's element, a dictionary's value and a concrete struct's fields, at every depth, per test-candidate view (`Program::equality`, #1748). A part whose `==` selects no one candidate is `operator.no_candidate` at the comparison, `!=` included through core's `ne_<T>`, and at a call whose requirement a structural `==` answers, at any depth of a declared candidate's answers, where the call settles late too, and at a callback specialized where its types are known: a generic function whose requirement a structural `==` answers, or a bare `eq_` or `ne_`, given for a function parameter (GEN-16, #1773): only for one that fits its template and whose `requires` holds, each failed part once per call however many requirements or compared types reach it, and once at its site however many readings reach it, each distinct type reported, a same-named one of another module included, the report naming the declaration of each named type in the part and, where two of them are shown alike, noting the part's type with their modules, three parts shown alike told apart (UNIT-4), as a field loop's for fields of one or two types, one reading's rejection by its own `requires` or by its call's packs, at the callback, at another input or at the call's close, leaving another's checked (CTRL-12, GEN-3, GEN-10, GEN-17, #1786, #1789), not while an enclosing call's candidates are ranked, a lambda's body included, but on the selected candidate's callback, and in the body of a lambda kept against a reflected template once that holds, a direct anonymous call's body in it included, each typed reading of it, as a field loop's (FN-10, FN-17, CTRL-12), and a `type(...)` query's operand, which its type replaces (TYPE-18), a Type-valued generic argument's included (#1787), a folded `if` guard's included (CTRL-16), all kept within the lambda wherever their own site went, but none an enclosing call's discarded candidate made (GEN-5), a kept reflected one included (GEN-5, FN-17), after its `requires` is tested where its open result left it untested (GEN-3), after the call's shared packs settle and its inputs take their places for one read against a reflected template, unless an input naming its pack, or the call, is rejected (GEN-17), and once its own reflected pack holds and a candidate is selected for one read against a reflected public template, a fitting sibling still checked beside another callback's pack fault unless an input whose type names its bound pack, `Ps[key]` included, does not fit it in context, names a member that pack has not (each such pack, the known members still fitted), or, as an entry of a value pack of it, does not fit its own entry type, or where that value pack's entries, none included, are not as many as its types (GEN-10, GEN-17, EXPR-5), and for a scalar requirement beside a type pack, one that spells the pack, `eq_(tuple<Ps>, tuple<Ps>)`, read with its types, and one the `requires` states of every member, `each T in types(Ps) { eq_(T, T) -> bool }`, over `arg_keys(Ps)` or in a nested `each` too, not one under a `!`, an `||` or an `any` (GEN-15, GEN-17), at a callback, at a direct call, once a graph settles the call, a type pack a tuple parameter captures included, `tuple<...Ps>`, when a member or the whole tuple settles late. The part check waits for tuple splits (including those inside contextual arguments), the typing of nested constructors, literals, value pack entries and anonymous callbacks, equalities and defaults that use the fitted generic values, and requirements on the settled pack (GEN-2b, GEN-2d, GEN-3c, GEN-10b, GEN-13, FN-17, #1909). The check also applies for an operator candidate, its callback and a candidate answering a requirement at any depth, a declared equality reached as a part included, only where the call's `requires` holds with its packs settled and nothing else was reported of it, no part its answers reach reported beside a rejection (GEN-3, GEN-10, GEN-13, ERR-9, #1779). A direct call or comparison read in a lambda while an enclosing call's candidates are ranked is checked on the selected reading, a kept lambda's included, and does not drop a candidate (GEN-5, FN-17). A field loop's folded `if` guard holding a `type(...)` query is checked before it folds, its operand typed and not evaluated, so a bare `eq_` or `ne_` callback in it is checked with no enclosing callback (CTRL-16, TYPE-18, #1788). A part naming a generic parameter is judged where its instance is read (GEN-7, GEN-16): a generic body where a structural `==` answers a requirement or callback over such a part, `tuple<T, i64>`, is read again in each instance, which records and checks the parts it then has, and does not report again a part the declaration reported (#1783). Each type is judged once however many parts hold it. A declared equality whose requirements reach a new type at each step, `Box<T>` requiring a comparison of a `Box<list<T>>`, is followed no more than the requirement bound deep and then reported once at the comparison, `generic.instance_limit` (GEN-13d). Monomorphisation makes the instance of each part's declared candidate in the comparison's view; a test against `null` asks for none. The instance walk checks that instance too, at the comparison (GEN-7, #4060). It also checks the declared equality of each part when a generic body calls a required equality answered by structural `==` (GEN-16, #4728).
- A part whose type depends on a generic value argument, such as `Tag<N>` or `Tag<N + 1>` in a tuple, has its equality selected in each instance. A direct call and a callback both use the concrete candidate or report `operator.no_candidate` once when candidates tie (GEN-7 I1, GEN-13, #1795).
- Left: other types in temporal bodies; a type-pack loop's folded `if` guard holding a `type(...)` query is not typed before it folds, as a field loop's is, and its callbacks' part checks are not examined there (CTRL-16, TYPE-18).

lowering: partial

- A graph's `==` or `!=` of a nullable scalar, tuple or struct connection with null, or with a second connection of its type, is a read step of its own (`hgl_lower::wire::reads`).
- `hgl_lower::equality` plans the structural `==` of two ordinary values: how each part is compared, at every depth, and the function that a program declares for a part's type (#4683). A result and a type that holds itself have no plan. The hgraph target does not read it yet.
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- An abstract struct inside a structural comparison uses the same held field
  candidates as a direct comparison (OPS-12, OPS-14, #4630). A cycle of
  core defaults alone needs no structural helper (TYPE-6). Tests include
  `emit` `parent_order` and SDK `audit.parent_equality`.
- Writes core's ordered comparison and value equality, including zoned equality and the
  `utc` option.
- Compares `bytes` lexicographically as unsigned octets (TYPE-1).
- A tuple, list, dictionary, struct, nullable or result whose part has a program's `eq_`,
  or core's default `==` over a program's `compare_`, compares that part by it at every
  depth, `==` and `!=` alike, calling the instance its test candidates make (#1748). A
  result compares its tags, then the active value or error. Each compared type is one
  helper, written once, and whether its parts declare one is found in one walk; a fixed-size list part is given to an unsized list parameter as a
  list (TYPE-10). Example: `examples/generic-stats` (`Quote`).
- Boxing into `any` refuses a declared or ambiguous equality on the whole
  value or any part, including concrete descendants of an abstract struct.
  A core comparison of abstract list or tuple members leaves the descendant
  checks to the boxing walk (OPS-14, #5123).
  Shared definitions are checked with module candidates alone. Each
  application and test checks the constants and helper instances it uses
  with its own candidates and visible descendants. A replaced body cannot
  block a call to the selected instance. Each entry also checks generic
  descendants constructed in value and graph callbacks, specialized
  defaults and `expect` conditions in its selected definitions
  (TYPE-8, TST-1, UNIT-14, FN-17, FN-20, UNIT-8, TYPE-4, TYPE-5, #2083, #4393, #4467).
- Compares two boxes that a compile-time argument leaves to the run by the box's own
  equality. Two required `any` are compared as `any`, and any other two as `any?`.
  A comparison that a declared candidate may take, or that holds a struct, does not get
  here: the analyser reports `generic.argument_constant` (TYPE-8, GEN-8, TST-1, #4510,
  #4580, #5384).
- Two required `any` beside an `eq_` or `ne_` of two `any?`: the analyser holds such an
  argument, and the program compares the two by core's equality when it runs (TYPE-8,
  GEN-5l, #5766).
- Left: a generic part candidate, one with options, and a type that holds itself (in
  either field order), each declined with a reason.

hgl-rust: partial

- The shared cases check Unicode code-point order for text, unsigned octet order
  for bytes, and the equivalent outcome for equal values.
- Temporal cases test order and equality for `date`, `time`, `datetime`,
  `civil_datetime` and `duration`. Civil chronology follows the proposed
  sentence of OPS-2.
- The shared generic `compare_` candidate uses concrete scalar types, including
  text and unzoned temporal values. Byte connections, general enum connections
  and zoned equality remain open.
- Value code compares two structs, tuples, lists, sets, dictionaries, nullables or enum
  members part by part, each by the `==` that its type selects (#4683).
- A `T?` and a `delta<T?>?`, on either side, are compared as the latter, `==` and `!=` alike.
  A null `T?` equals no change, and differs from a published null (TYPE-16g, #5732,
  `a_nullable_is_compared_with_a_change_as_one`, `a_compared_change` in `deltas.hgl`).
- The lifted `==` and `!=` of two nullable scalars compare them whole, where no program
  declares an `==` of the payload (#5311).
- Left: the lifted `==` of the others, a result, an abstract struct, and a comparison in an
  instance of another module's generic function, core's `!=` among them, that would have to
  call an `==` of a module whose crate uses its own.

## OPS-3

analyser: done

- `a <=> b` and `compare_(a, b)` give the selected candidate's `CmpResult` in value functions, node hooks and graph composition.
- The constant reader gives `<=>` and `compare_` of two known scalars their outcome, a NaN's `unordered` included (NUM-5, GEN-8c, `constant_comparisons`, #5275).

hgl-rust: partial

- The shared numeric and Boolean cases verify the four outcome values and their
  numbers. The text, byte and temporal cases check the three ordered outcomes
  through the same Rust type. Scalar `<=>` uses the concrete argument types
  and records qualified outcome names. Composite emission remains open.

## OPS-4

analyser: partial

- Resolves declared conversions in value functions, node hooks and graph composition. A list of concrete structs converts to a list of their abstract parent (OPS-6).
- Selects the enum candidates for a written enum destination or an enum operand. Other pairings are rejected at the operator.
- Resolves both service ID conversions to `str` (CSVC-23).

hgraph: partial

- Emits the selected core conversion with its result type and native template arguments.
  An admitted integer literal can be written directly as an f64.
- Left: struct text candidates (#751).

hgl-rust: partial

- The native table binds `date` to `datetime` and `datetime` to `date` through
  UTC. Both directions have shared cases.
- Value code converts a member of an enum and a value of parts to `str` (FMT-5).

## OPS-5

analyser: partial

- Boolean forms take bools. Composition selects `and_`, `or_` or `not_`, and an unparenthesized chain of three or more operands selects `all_` or `any_` over the whole chain.
- A configured link is the call of its candidate in value code too, and guards nothing (EXPR-6, EXPR-20).

hgraph: partial

- Value code and hooks preserve short-circuiting. Composed Boolean calls use ordinary lifting and give each connected operand its own input.
- A configured link in value code is written as a call, which evaluates both operands (EXPR-20).

hgl-rust: partial

- Value code short-circuits Boolean symbols. Lifted `and_`, `or_`, `not_`,
  `all_` and `any_` wait for all required connections. Expanded calls support
  up to twelve connected operands.

## OPS-6

analyser: done

- The type each conversion yields; `convert<list<B>>(values)` of a `list<A>`, `A` inheriting from the abstract `B`, is `list<B>` with no option

hgraph: done

- Uses the runtime conversion natives and the generated conversion of a list of concrete
  structs to a list of their abstract parent.
- The enum natives use the member's HGL name and number, including explicit and sparse numbers.

hgl-rust: partial

- Value code converts `i64`, `f64`, `bool`, `str`, `date` and `datetime`, decodes and
  encodes UTF-8, and writes the text of an enum, a nullable, a list, a set, a dictionary
  and a tuple. The five infallible conversions between `i64`, `f64` and `bool` also lift.
- Shared cases test scalar text, UTC conversions on both sides of the epoch, UTF-8,
  integers and octets, and rounded conversions.
- Value code also writes the text of a `tenor`, an enum from and to `i64`, `f64` to `i64`,
  and integers from and to `bytes`. An enum's three conversions also lift.
- Left: the other lifted conversions, and the text of a `Type`.

## OPS-7

analyser: done

- A conversion's options, and the `result` its checked error policy returns

hgraph: done

- Emits rounding, NaN and invalid-input policies through the selected conversion. The
  checked conversion preserves its ordinary tagged result.
- Proposed: an integer without a member gives `convert.invalid` in the
  checked result or raises it under `.fail`.

hgl-rust: partial

- The value rules round `f64` to `i64`, apply the NaN sentinel, and report
  `convert.invalid` for unrepresentable numbers or invalid numeric and Boolean
  text. Shared cases also check `convert.invalid` for malformed UTF-8 and
  invalid integer and byte conversions. Tests check the unsigned overflow
  message against pinned core.
- Value code writes the conversions of a `str` to `i64`, `f64` and `bool` and of `bytes` to
  `str`. The `result` keeps its error, and a read of it as T fails at the read.
- It takes `rounding`, `nan` and the order of octets. A number of no member gives
  `convert.invalid`, as data or under `.fail`, in value code and lifted.

## OPS-8

analyser: done

- In value functions, node hooks and graph composition, the compile-time `invalid` option selects T or `result<T, error>`. The candidate declares which options it admits.

hgraph: done

- Passes `rounding` and `nan` as arguments and instantiates the selected native using
  the analysed `invalid` policy.

hgl-rust: partial

- The numeric and UTF-8 bodies distinguish `.error` result data from escaping
  `.fail` failures. The byte helpers honor size, byte order and signedness.
- Value code writes `.error` and `.fail` of the conversions of text. A `.fail` fails at the
  conversion.
- Left: `rounding`, `nan`, `size`, `order` and `signed` in written code.

## OPS-9

analyser: done

- In a graph `invalid: .identity`, by symbol or by name, selects core's temporal candidate of `add_` or `sub_` for two operands of one type, where the value operations it requires exist for that type (GEN-16); without the option the value candidate is selected and lifted
- Core's candidates are graphs over nodes: one for two operands of one type, and one with a single type parameter where a literal takes its type from the other operand. They are read as any graph and node are
- Left to core: a struct and a tuple part by part (hgl_core#747)

hgraph: done

- Writes the selected candidate as it writes any node. Neither operand need be valid: the node asks for both, then the left, then the right, which a difference negates, and with neither valid it invalidates its output. A null operand of a `T?` gives way to the other side. With no value on either side and a null on one, the result is null. Tests, of `i64` and `i64?`: `lifted_observations::an_identity_sum_admits_one_operand`, `an_identity_difference_negates_a_right_operand_alone`, `an_identity_operation_of_nullables_gives_null_for_no_value`.

hgl-rust: partial

- Writes core's candidates with `invalid: .identity` from their HGL bodies, as any graph and node (#5303). Tests: of scalars and a `T?` of one. Those of a set and a dictionary of scalars are written from the same bodies, with no case run yet.
- One over an operation that the program declares is written in the program's crate (GEN-16, #5308). Tests, of an atomic struct and an atomic list: `identity_arithmetic_of_atomic_structs`, `identity_arithmetic_reads_a_literal_beside_an_atomic`.
- Left: a struct, a fixed list and a nullable struct, which core reads as a `result` of what has parts or through `delta_value` (#5307).

## OPS-10

analyser: partial

- Folds date and duration addition and subtraction from civil midnight, with
  out-of-range results reported as required-constant failures (ERR-9).
  Tests: `constant_values`. Other instant displacements still await folding.

hgraph: done

- Uses the duration and instant natives with microsecond rounding and checked ranges for
  the selected arithmetic.

hgl-rust: partial

- The shared cases check unzoned arithmetic with range checking, ties rounded
  to the even microsecond, and a date shifted from midnight. Value code and lifted
  calls write it. Zoned arithmetic (V3b) still waits.

## OPS-11

analyser: done

- Selects `join` for one list of strings or for a positional pack of strings. Its `separator` configuration defaults to one space. A connection as the separator rejects (FN-18, EXPR-14).

hgraph: done

- Writes core's HGL loops over the list or the fitted pack's entries in order. The separator is the first argument, one space where it is left out. Tests: `collection_operations::join_visits_its_pieces_in_order`.

## OPS-12

analyser: partial

- A `compare_` order declaration restricts `<`, `<=`, `>` and `>=` during candidate admission (GEN-44, GEN-45). Equality, inequality and the comparison outcome are still available.

- Admits Core's comparison defaults and guarded native equality fallback. An otherwise unconstrained generic body states `eq_(T, T) -> bool` for `a == b`; a stated `compare_(T, T) -> CmpResult` also supplies equality and inequality. A generic body asks for ordering separately with a requirement such as `lt_(T, T) -> bool` (GEN-7, GEN-16, GEN-44).
- Requirement tests keep every supplied result or nullable operand whole across concrete and generic candidates; required calls cannot materialize implicit reads. Ordinary comparisons still select payload reads, and an integer literal compared with a result stays `i64` before widening (ERR-12, ERR-15, GEN-5). Core's nullable mixed-tuple guard is tracked separately as hgl_core#212.
- The mixed defaults preserve exact-match ranking and abstract-parent inference. A failed `compare_` or `eq_` requirement does not freeze integer-literal precision; the agreed `list<f64>` equality fragment and concrete comparison candidates widen their literals (EXPR-5, GEN-5).
- A constant comparison of two concrete structs uses the selected `compare_` and its defaults when the operands are available. An evaluation failure is a required-constant failure where the value is needed (GEN-7l, ERR-9). Tests in `constant_parts`.
- A constant `==`, `!=`, `<`, `<=`, `>` or `>=` of two scalars, or of two members of an enum, waits for the candidate selected in scope where the program declares a `compare_`, or for `==` and `!=` an `eq_` or a `ne_`, that may take the two (GEN-5, TST-1). That holds in a generic argument, a guard, a `requires`, a type and a called value function, and after an instance supplies an operand. Core's own `==` of two numbers stays the one selected. Where the selected `compare_` is not worked out, or a program’s `eq_` or `ne_` is selected, the argument is `generic.argument_constant` (GEN-8c), also where it comes through another parameter or a default (GEN-2d, #5734). Tests: `scalar_comparisons`, `constant_comparisons`, SDK `demo.scoped_comparisons` (#5429).
- A constant `==` or `!=` of two lists, tuples or dictionaries compares each position, or each dictionary value, by the candidate selected for its type, also in a written type and after an instance supplies a part, its type, or the whole operand (OPS-2, GEN-7). A set's member and a dictionary's key keep their own equality (COLL-11). Tests: `scalar_comparisons`, `constant_comparisons`, SDK `demo.scoped_comparisons` (#5485, #5703, #5880).
- A comparison inside a written type that an instance completes, `Flag<(N < 3)>`, is settled by the ordinary candidates, also where a test makes the instance (TST-1). One of two collections that a test's own declaration writes is settled with the candidates of tests. Tests: `scalar_comparisons`.
- Left: one of two scalars in the type of a test's own generic declaration is settled by the ordinary candidates (TST-1, #5825).
- Left: a comparison that a module writes for a generic value parameter, `flag<(1 < 2)>()`, selects a test's candidate where a test calls the function that holds it. TST-26, proposed, keeps the ordinary value (#5706).
- Left: mixed-type and configured constant comparisons, selected generic comparisons before their typed bodies are available, selected comparisons with `expect` before their typed bodies and checked expectations are available (FN-20), full comparison-default conformance, and native outcome-reader execution (#1050).

hgraph: partial

- Emits core's compiled default candidates for the six Boolean comparisons, which read the outcome through the runtime's native `fn_cmp_outcome_number` (the member's declared number, 0–3), and nothing assumes core's removed native `lt_`, `le_`, `gt_`, `ge_` or `ne_`. The C++ goldens call `::hgl::core::…::lt_…::of_i64` instead of the removed natives, and a module that compares includes core's header.
- Left: the comparison-default conformance runs and the scalar-node benchmark (#1050).

hgl-rust: partial

- The shared text, byte and temporal cases check that equality agrees with the
  `equivalent` comparison outcome.
  Scalar comparisons use core’s ordered defaults and the concrete comparison operation.
- Boolean equality in handlers and lifted calls uses Rust equality only when
  core's native `compare_` answers the requirement. Otherwise the caller
  evaluates core's specialised equality expression (#4881).
- A part's own `compare_` or `eq_` decides the `==` of the whole in value code (#4683).
- Left: the order of composites, and all of these as lifted calls.

## OPS-13

analyser: done

- A constant `a % b` of two durations is worked out as the floor remainder, with the divisor's sign.

hgraph: done

- `a % b` and `mod_(a, b)` of two durations call the runtime's `mod__duration_duration`. It
  takes the floor remainder of the exact microsecond counts: a nonzero result has the divisor's
  sign, and the least duration `% -1us` is `0us`. `.fail`, the default, raises
  `numeric.division_by_zero`; `.error` returns `result<duration, error>`. `.ieee` and `.nan`
  stay `operator.no_candidate`.

hgl-rust: partial

- Both duration modulo bodies use the exact floor remainder. The least
  duration modulo `-1us` is `0us`. Shared cases distinguish a returned
  zero-divisor error from a raised one. Tagged result emission remains open.

## OPS-14

analyser: partial

- `==` and `!=` of two constants typed as one abstract struct compare the concrete structs they hold, at any depth (GEN-8c, `constant_comparisons`, SDK `demo.constant_comparisons`, #5275).
- Core can ask whether the `compare_` that a type selects is its own (#5378). The code and tests cite OPS-18 for it, core's rule of `==` with a tolerance (hgl_core#718), which the pin does not have yet: when it does, this line moves to an entry of its own. Core declares the private `operator selects_core_compare<T>(value: T) -> bool`, whose one candidate `requires compare_(T, T) -> CmpResult`, and writes `selects_core_compare(T)` or its `!` in a `requires`. The answer is of the type itself, not of its parts, and a body knows it of an open `T`, or of a type with an open size such as `list<Lot, N>`, only where its own `requires` states it. Unit: `values/candidates/core_comparison`. Tests: `analyser_calls` `core_comparison`, with the operator added to the pinned core.
- Left: core declares and uses it for `==` with a tolerance (hgl_core#718), and that `==` of two values typed as one abstract struct (#5378).
- Left: their `<=>` and order as a generic argument, which report `generic.argument_constant` where the compiler does not work them out.

hgraph: partial

- Two values typed as one abstract struct: core's native `compare_<S>(lhs: S, rhs: S) requires S in abstract struct` is the runtime's `hglrt::compare__S_S` (parent_order.h). Different concrete structs, or one generic struct with different arguments, are `unordered`. One struct compares field by field in order; a field whose type has no core `compare_` (an enum, a nullable, a `zoned_datetime`, a set's, dictionary's or struct's delta (TYPE-16b, #1508), or a list, tuple or concrete struct of one) counts by `==`. Core now declares `compare_<S>` (`hgl_core#198`); the abstract-struct candidate is native.
- A type that such a comparison reaches at any depth, for which the program declares `compare_`, is compared by that candidate, and one with no order by the `==` the program declares for it or its parts (#1436). The analyser selects them (`values/part_orders.rs`) and the target gives them to `compare__S_S` by type. A test's candidate, and a field whose type a test declares, count in the comparison that its module's tests run, which has a view of its own (TST-1); an application's types count in its own comparisons alone, and not in those that a module's own code makes (UNIT-14). A part that candidates take, with no one selected, is reported at each comparison, `operator.ambiguous` for a tie (GEN-5). A list, tuple or concrete struct with a part that has no order counts by its `==`, wherever that part stands. Tests: `emit` `parent_order`, SDK `audit.parent_candidates`, `audit.parent_test_candidates`, `audit.parent_test_types`.
- Structural equality follows tuple member comparisons and dictionary value equality through nested fields. Abstract values use the held fields’ candidates as in a direct comparison (#5085, SDK `audit.parent_equality`).
- The analyser admits a concrete struct comparison through an atomic list of the same struct (TYPE-12, GEN-10g). `analyser_calls` supplies the struct candidate locally for `<=>`, `==` and `<` and checks rejection with an enum field (#5146).
- Core supplies list, tuple, set and dictionary candidates in `collection_order.hgl`. The concrete struct candidate still awaits core (hgl_core#957).

hgl-rust: partial

- The Rust engine compares lists by length then position, tuples through arity 12 by position and concrete structs in field order. A missing part comparison leaves the composite without one. Equality uses equivalence when comparison exists (OPS-12) and part equality otherwise (OPS-2).
- Ordinary set equality uses membership, including in struct fields of dictionary values (OPS-12, COLL-11, #5085). Two lists, tuples and dictionaries whose `<=>` is core's are equal by their parts, planned from the selected candidates without the body of `<=>` (`hgl_lower::equality::ordered`, #5205). A dictionary looks a key up after the values of the key before it are compared, so a failure there is not passed over. Value code orders two sets and two dictionaries by core's `<=>`, which reads each key as a result (IDX-4). General comparison calls, abstract structs and a comparison that finds an `f64` key or set member, also in a field, remain open.

## OPS-15

hgraph: planned

- The operators of tuples, part by part, are core's HGL, which runs as any. Those of structs: core declares none yet (hgl_core#753).

## OPS-16

hgraph: done

- `contiguous` is the runtime library's `fn_contiguous` (`text.h`): one block is given back as it is, and more are copied once (#2824).

hgl-rust: partial

- The value helper returns an already contiguous `Vec<u8>` with its existing
  allocation, as checked by the shared cases. Byte storage and emission still wait.

## OPS-17

analyser: partial

- Core supplies the window conversions. Written sizes select the result
  even in an untyped binding (`written_selection`). Atomic inputs and
  partially valid composites still need coverage.

hgraph: partial

- The SDK case in `window_values` checks a tick window and its eviction.
  Duration windows through `convert` still need coverage.

hgl-rust: partial

- `convert` of a scalar connection to a window, by ticks and by a duration, from core's HGL (#5303). Left: a value with parts or a nullable, a `result` of which has no form here, and a window that is passed on (#5252).
