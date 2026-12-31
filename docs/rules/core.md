# Core

`spec/hgl_core/spec`. Required constants are evaluated by the analyser under
the same numeric rules the hgraph entries give.

## CORE-1

docs: unscheduled

## CORE-2

docs: unscheduled

## CORE-3

docs: unscheduled

## CORE-4

docs: unscheduled

## CORE-5

docs: unscheduled

## CORE-6

docs: unscheduled

## CORE-7

docs: unscheduled

## CORE-8

docs: unscheduled

## CORE-9

docs: unscheduled

- Scope of core's operations.

## CORE-10

analyser: planned

- Authoring preference: a lifted `const fn` is preferred over a temporal candidate when an operation keeps no state, controls no activation, and needs no `start` or `stop` (dispatch itself follows GEN-5o).

## CORE-11

analyser: partial

- Calls inside Core bodies stay closed to outside declarations in four ways (single function, private operator, concrete Core candidate matching the operands, or an exported operator requested by `requires`), plus built-in bracket/dot accesses and hook child reads.
- `hgl check --open-calls` lists each operator call of the bodies, defaults and header constants that is not shown to be closed: `open` where a program's candidate could be selected in its place, by the GEN-5 step that would prefer it, and `undecided` where the analyser cannot tell (#3721). The CLI exits with status 1 for a nonempty list. GEN-19f applies to both bracket and named slices, and closes calls whose receivers limit selection to core's candidates. A comparison that selects the branch of a pass is a constant (CTRL-16) and no call. Units: `open_calls`, `values/open_cases`. Tests: `open_calls`. Left: a call of a generic body whose operand's type or connection only an instance settles is `undecided`, but for the cases the body shows: the types of a membership, the kinds of a pack's keys, and the lengths of a spread whose entries are of one type and have no names. A pack spread twice has one length. A length that a `requires`, an operator's own bounds or a pass's `if` may exclude shows a call closed and never open.

- GEN-5m includes a rival that keeps an anonymous result or takes a callback input at the type supplied by another argument, including a type inside a collection. Several inputs and the result can share that type. GEN-5l compares contextual enum members in written aggregate entries. A conditional that already gives a nullable value needs no nullable widening (CTRL-10). Tests in `open_calls` compare each finding with selection beside a rival.

## NUM-1

analyser: done

- The constant reader folds floating `//` and `%` with zero divisors and nonfinite operands (NUM-12).
- Selects core's numeric arithmetic and unary negation candidates in value functions, node hooks and graph composition.

hgraph: done

- Lowers numeric arithmetic to the selected core candidate, retaining result type, floor
  division, modulo and floating-point special cases.
- Finite floating-point `//` uses the remainder method, rounding the quotient
  estimate to the nearest whole number with ties down and preserving signed zero (hgl_core#920).

hgl-rust: partial

- Written scalar handlers widen fitted integer literals to `f64` and emit the
  supported arithmetic and unary negation candidates.
- Left: numeric operations without a Rust body and other value types.

## NUM-2

hgraph: done

- Uses checked signed arithmetic and the runtime's exact mixed comparison. Floating
  payloads use the SDK binary64 type.

hgl-rust: partial

- Written scalar nodes use checked `i64` addition, subtraction, multiplication
  and negation. Release cases check overflow and the operator’s location.
  Binary64 arithmetic follows the native floating-point outcomes.
- Left: mixed numeric comparison emission.

## NUM-3

analyser: partial

- Constant division evaluates the zero policy, including a policy read from a constant field (FN-1) or returned by a value function. A failing policy expression fails the declaration (UNIT-13). Under `.error`, a zero divisor is data and overflow still fails (NUM-9, ERR-9). The reader does not construct the tagged result.

hgraph: done

- Names the selected zero policy as a native template argument. The provider supplies
  signed infinities, NaNs, error data or escaping failures as selected.

hgl-rust: partial

- Ordinary and lifted numeric division use the selected `.ieee`, `.nan` or
  `.fail` policy. A zero divisor under `.fail` raises at the operator.
  Emitting the tagged result of `.error` remains open.

## NUM-4

analyser: partial

- Constant numeric `==` and `!=` with known `abs` and `rel` use the shared comparison rules. Invalid tolerances fail even for equal operands. Configured calls by name remain unevaluated.

hgraph: done

- Passes absolute and relative tolerances to the selected numeric equality native, which
  applies the exact and configured comparisons.
- The runtime raises `numeric.invalid_tolerance` for a negative or non-finite
  tolerance on `==` or `!=`.

hgl-rust: partial

- Scalar equality compares mixed numeric inputs exactly and applies configured
  absolute and relative tolerances. Invalid tolerances raise at the operation.
  Computed graph settings remain limited to supported operands.

## NUM-5

hgraph: done

- Numeric equality uses the native's special-value comparisons and overflow-safe finite
  tolerance test.

hgl-rust: partial

- The numeric equality operand table tests signed zero, NaN, infinities and
  exact finite distances and thresholds. Emission still needs NUM-4's
  configuration binding.

## NUM-6

analyser: done

- A full comparison yields `CmpResult` in value functions, node hooks and graph composition. A bool result place rejects.

hgraph: done

- Routes numeric full comparison to the selected candidate and preserves the distinct
  `CmpResult` enum, including unordered.

hgl-rust: partial

- Implements the four numeric outcomes, including exact mixed comparison and
  unordered. Scalar comparisons can publish a `CmpResult` or pass it to another function. Composite comparisons remain open.

## NUM-7

analyser: done

- A tolerance on `<=>` or an ordering is an option no candidate declares (`argument.unknown`); core declares no operation that orders a domain

optimiser: planned

- A tolerance grants no ordering law or rewrite

## NUM-8

analyser: done

- Selects the same numeric candidate and its configuration defaults in value functions, node hooks and graph composition.

optimiser: planned

- Folding alters no default or outcome

hgraph: done

- Uses the same resolved native identity and policy for a symbol, named call, and lifted
  value helper. The runtime publishes nonfinite values as payloads.

## NUM-9

analyser: done

- Resolves configured division by name or by symbol in value functions, node hooks and graph composition. A compile-time `zero: .error` selects a tagged result.

hgraph: done

- Specializes division by its zero policy and retains the selected numeric or tagged
  result type and error code.

hgl-rust: partial

- The native table names the numeric and duration `.error` bodies, with
  `result<f64, error>`, `result<i64, error>` or `result<duration, error>`
  as the operation requires. The transpiler still declines result types.

## NUM-10

hgraph: done

- Keeps an error from checked division as tagged data. A lifted division publishes that
  data whole, and an explicit result read propagates the error in its own phase.

hgl-rust: partial

- Checked division and modulo return zero-divisor errors as values. Out-of-range
  errors still escape in integer floor division and in duration quotients and
  floor quotients. Whole-result publication and reading still wait.

## NUM-11

analyser: done

- Numeric `eq_` and `ne_` declare `abs` and `rel` in braces. `eq_{abs: ...}(a, b)` and `a =={abs: ...} b` bind the same option. A tolerance named in parentheses rejects (`argument.unknown`).
- Graph construction accepts scalar tolerances and rejects connected ones. Value functions and hooks evaluate them in the current invocation (EXPR-14).

hgraph: done

- Passes comparison tolerances as ordinary arguments in value code and as scalar
  configuration of a lifted comparison.

hgl-rust: partial

- Scalar equality uses the exact comparison for omitted or zero tolerances.
  Configured comparisons check both settings and include them in call sharing.
  Some computed settings in graphs still lack lowered operands.

## NUM-12

analyser: done

- The result type determines the admitted policies in value functions, node hooks and graph composition. In each, `f64` admits every policy, `i64` and `duration` admit `.error` and `.fail`, and `.error` selects a tagged result.
- In enum numbers, integer `//` and `%` reject `.nan` and `.ieee` at the operator symbol. The constant reader recognizes both implied members and members qualified by Core's `ZeroPolicy` (TYPE-7).

hgraph: done

- Writes native division with the analysed zero policy for the applicable numeric or
  duration signature.

hgl-rust: partial

- The duration ratio has bodies for all four policies. Division by a number,
  floor division and modulo of two durations have `.fail` and `.error` bodies.
  The emitter supports the plain numeric and duration results. Tagged results remain open.

## NUM-13

hgraph: done

- Writes core's `abs` of an `i64`, an `f64` and a `duration`, in value code and lifted. Core writes it in HGL; the target has no code of its own for it.

## NUM-14

hgraph: partial

- Supplies `hglrt::sqrt_f64` (`runtime/hgraph/include/hglrt/scalar.h`, tested in `scalar_tests.cpp`) for core's native `sqrt(value: f64) -> f64`.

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
  the negative-count failure. Text and byte storage and emission still wait.
- The native table covers unzoned temporal arithmetic, including `date + time`,
  shifts and differences, and duration arithmetic. Temporal emission and
  zoned operations (V3b) still wait.

## OPS-2

analyser: partial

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

- A graph's `==` or `!=` of a nullable scalar or tuple connection with null, or with a second connection of its type, is a read step of its own (`hgl_lower::wire::reads`).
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
  Shared definitions are checked with module candidates alone. Each
  application and test checks the constants and helper instances it uses
  with its own candidates and visible descendants. A replaced body cannot
  block a call to the selected instance. Each entry also checks generic
  descendants constructed in value and graph callbacks, specialized
  defaults and `expect` conditions in its selected definitions
  (TYPE-8, TST-1, UNIT-14, FN-17, FN-20, UNIT-8, TYPE-4, TYPE-5, #2083, #4393, #4467).
- Compares two boxes that a compile-time argument leaves to the run by the box's own
  equality. Two required `any` are compared as `any`, and any other two as `any?`.
  Declines it for each test or application that sees a declared equality for `any`, or
  for `any?` where that is the type compared (TYPE-8, GEN-8, TST-1, UNIT-14, #4510, #4580).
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
- Left: the lifted `==` of these, a result, an abstract struct, and a comparison in an
  instance of another module's generic function, core's `!=` among them, that would have to
  call an `==` of a module whose crate uses its own.

## OPS-3

analyser: done

- `a <=> b` and `compare_(a, b)` give the selected candidate's `CmpResult` in value functions, node hooks and graph composition.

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
  UTC. Both directions have shared cases. Temporal emission still waits.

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

- The tenor conversion uses TEN-9 text. Emitting `tenor` and `str` values
  remains open.
- The temporal natives convert a date to UTC midnight and an instant to its
  UTC date. The cases cover instants on both sides of the epoch. Temporal
  emission still waits.
- Writes the five infallible lifted conversions between `i64`, `f64` and
  `bool`. Shared cases also test scalar text, UTF-8 conversions, round-tripping
  integers and octets, and rounded conversions. The emitter still needs text,
  byte, enum, nullable and result types for these other conversions.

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
  message against pinned core. Emission still needs rounding, nullable, text,
  byte, enum and result types.

## OPS-8

analyser: done

- In value functions, node hooks and graph composition, the compile-time `invalid` option selects T or `result<T, error>`. The candidate declares which options it admits.

hgraph: done

- Passes `rounding` and `nan` as arguments and instantiates the selected native using
  the analysed `invalid` policy.

hgl-rust: partial

- The numeric and UTF-8 bodies distinguish `.error` result data from escaping
  `.fail` failures. The byte helpers honor size, byte order and signedness.
  Emission still needs rounding, nullable NaN sentinels, text, byte and result
  types, and the enum and configuration inputs for integer and byte conversions.

## OPS-9

analyser: done

- In a graph `invalid: .identity`, by symbol or by name, selects core's temporal candidate of `add_` or `sub_` for two operands of one type, where the value operations it requires exist for that type (GEN-16); without the option the value candidate is selected and lifted
- Core's candidates are graphs over nodes: one for two operands of one type, and one with a single type parameter where a literal takes its type from the other operand. They are read as any graph and node are
- Left to core: a struct and a tuple part by part (hgl_core#747)

hgraph: done

- Writes the selected candidate as it writes any node. Neither operand need be valid: the node asks for both, then the left, then the right, which a difference negates, and with neither valid it invalidates its output. A null operand of a `T?` gives way to the other side. With no value on either side and a null on one, the result is null. Tests, of `i64` and `i64?`: `lifted_observations::an_identity_sum_admits_one_operand`, `an_identity_difference_negates_a_right_operand_alone`, `an_identity_operation_of_nullables_gives_null_for_no_value`.

## OPS-10

hgraph: done

- Uses the duration and instant natives with microsecond rounding and checked ranges for
  the selected arithmetic.

hgl-rust: partial

- The shared cases check unzoned arithmetic with range checking, ties rounded
  to the even microsecond, and a date shifted from midnight. Temporal
  emission and zoned arithmetic (V3b) still wait.

## OPS-11

analyser: done

- Selects `join` for one list of strings or for a positional pack of strings. Its `separator` configuration defaults to one space. A connection as the separator rejects (FN-18, EXPR-14).

hgraph: done

- Writes core's HGL loops over the list or the fitted pack's entries in order. The separator is the first argument, one space where it is left out. Tests: `collection_operations::join_visits_its_pieces_in_order`.

## OPS-12

analyser: partial

- Admits Core's comparison defaults and guarded native equality fallback. An otherwise unconstrained generic body states `eq_(T, T) -> bool` for `a == b`; a stated `compare_(T, T) -> CmpResult` also supplies equality, inequality and ordering (GEN-7, GEN-16).
- Requirement tests keep every supplied result or nullable operand whole across concrete and generic candidates; required calls cannot materialize implicit reads. Ordinary comparisons still select payload reads, and an integer literal compared with a result stays `i64` before widening (ERR-12, ERR-15, GEN-5). Core's nullable mixed-tuple guard is tracked separately as hgl_core#212.
- The mixed defaults preserve exact-match ranking and abstract-parent inference. A failed `compare_` or `eq_` requirement does not freeze integer-literal precision; the agreed `list<f64>` equality fragment and concrete comparison candidates widen their literals (EXPR-5, GEN-5).
- Left: full comparison-default conformance and native outcome-reader execution (#1050).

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

hgraph: partial

- Two values typed as one abstract struct: core's native `compare_<S>(lhs: S, rhs: S) requires S in abstract struct` is the runtime's `hglrt::compare__S_S` (parent_order.h). Different concrete structs, or one generic struct with different arguments, are `unordered`. One struct compares field by field in order; a field whose type has no core `compare_` (an enum, a nullable, a `zoned_datetime`, a set's, dictionary's or struct's delta (TYPE-16b, #1508), or a list, tuple or concrete struct of one) counts by `==`. Core now declares `compare_<S>` (`hgl_core#198`); the abstract-struct candidate is native.
- A type that such a comparison reaches at any depth, for which the program declares `compare_`, is compared by that candidate, and one with no order by the `==` the program declares for it or its parts (#1436). The analyser selects them (`values/part_orders.rs`) and the target gives them to `compare__S_S` by type. A test's candidate, and a field whose type a test declares, count in the comparison that its module's tests run, which has a view of its own (TST-1); an application's types count in its own comparisons alone, and not in those that a module's own code makes (UNIT-14). A part that candidates take, with no one selected, is reported at each comparison, `operator.ambiguous` for a tie (GEN-5). A list, tuple or concrete struct with a part that has no order counts by its `==`, wherever that part stands. Tests: `emit` `parent_order`, SDK `audit.parent_candidates`, `audit.parent_test_candidates`, `audit.parent_test_types`.
- Core supplies list, tuple, set and dictionary candidates in `collection_order.hgl`. The concrete struct candidate still awaits core (hgl_core#957).

hgl-rust: partial

- The Rust engine compares lists by length then position, tuples through arity 12 by position and concrete structs in field order. A missing part comparison leaves the composite without one. Equality uses equivalence when comparison exists (OPS-12) and part equality otherwise (OPS-2).
- Generated calls, abstract structs, sets and dictionaries remain to be implemented.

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

## LIST-1

analyser: done

- `append` is core's native function, typed as any call; its list is a `var` parameter (FN-15)

hgraph: done

- Passes the list place to native `append` and preserves earlier retained values.

## LIST-2

analyser: done

- `extend` is core's native function, typed as any call; its list is a `var` parameter (FN-15)

hgraph: done

- Passes the place and ordered update values to native `extend`.

## LIST-3

hgraph: done

- Uses a mutable place for list natives and uses retained copies where needed to
  preserve their earlier values (FN-13).

## IDX-1

analyser: partial

- The written `getitem_` and constant-name `getattr_` calls use the same reads as brackets and dots on built-in collections and structs. The owner gives a literal its schema (GEN-19, #3120). Tested in `element_reads` and `value_code`.
- Binding bracket and dot syntax to program candidates remains open (#1283).

hgraph: unscheduled

## IDX-2

analyser: partial

- Hook child reads keep their endpoint paths, guards and bindings. A result owns `value` and `error`, including after graph selection (TIME-9, ERR-3, #3120). Tested in `element_reads` and `value_code`.
- Excluding every language property from candidate selection through wrappers still needs coverage (#2157). Nullable date properties have it (`date_parts`, #2499).

hgraph: partial

- A hook evaluates nested selectors in written order, both at a read and when binding a child (EXPR-2, TIME-9, #3120). Tested in `emit/elements.rs`.
- Collection entries of `out` and the remaining capability and property forms still need support.

## IDX-3

analyser: partial

- Checks list indices, fixed bounds and constant tuple positions. The written container type supplies tuple element types, and a fixed list keeps its bounds when passed as an unsized list (EXPR-7, EXPR-8, #3120). Tested in `element_reads` and `negative_indices`.
- List and tuple indexing still uses the language read directly. Binding the corresponding core candidates remains open (#1283).

hgraph: unscheduled

## IDX-4

analyser: partial

- Checks a supplied fallback against the dictionary's exact value type (`lookup.default_type`). The supplied form gives that type directly. A written `null` selects the plain two-argument read.
- Left: Bind `book[key]` to Core's dictionary `getitem_` candidate (#1283). Core declares no such candidate yet.

hgraph: partial

- Emits strict dictionary reads and the result forms in ERR-6. The private `_dict_get` binding uses the two-argument read's result provider, preserving a held null. The three-argument `get` is Core's body, which calls `_dict_get`.
- Left: Emit the dictionary `getitem_` call for brackets (#1283).

## IDX-5

analyser: partial

- An assignment to a field of an `error` rejects with `binding.immutable` (GEN-20), however the error is held.
- Left: core's value candidate of `getattr_` for a struct or an `error` is not selected by reads yet.

hgraph: unscheduled

## IDX-6

analyser: partial

- A written `getitem_` can select a program candidate for a struct. Built-in collections keep their own reads. Graph instances check the settled owner, key and result types (GEN-7, GEN-19, #3120). Tested in `element_reads` and `generic_instances`.
- Candidate binding for bracket and dot syntax remains open (#1283), including selection between temporal and lifted value candidates.

hgraph: partial

- A structural dictionary read follows its key connection through loss and
  recovery, including a key selected from another dictionary (TIME-10, #2170).
  A forwarding entry is watched by key through slot reuse and released on
  deselection (TIME-10, #3225).
- A growing list read follows its index connection in the same way. An index
  that is not valid or is outside the list selects no child (TIME-10, #2171).
- A live read before the beginning of a growing list stays invalid, including when following concrete fields through earlier writes. An out-of-range negative write still fails (IDX-7, `given.held`, #4054).
- Left: the remaining candidate and projection cases.

hgl-rust: partial

- Hand-wired selections follow keys of any type through loss and recovery.
  A node can read a missing child as an invalid input (#3860).
- Generated selection remains open.

## IDX-7

analyser: unscheduled

lowering: partial

- A graph assignment to a struct field or a tuple position, at any depth, saves each parent at the read and writes back innermost first (GEN-21e.2, `hgl_lower::wire::children`).
- Plain indexed writes retain each key and its source set in `Position::Indexed` (GEN-21g, TIME-9a).
- Left are compound indexed writes through dynamic collections, atomic member writes and the list-write option.

hgraph: partial

- A graph can replace a dictionary entry or a growing list position, including a nested structural write. A new dictionary key lasts only while its assigned child is valid (SET-1). The node restores the previous selection, follows a negative offset and withdraws temporary extensions (`hglrt::replaced_index`, `demo.rebind_place`).
- Fixed lists support an ordinary index. Live fixed-list indices, compound writes through dynamic collections, nullable and atomic parents and the list-write option remain.

## IDX-8

analyser: done

- The date and clock properties, each an `i64`, by `getattr_` too; the read of a connection lifts. None is assigned (#2499). Tests: `date_parts`.

hgraph: done

- Reads each property in UTC, in the value's zone or as written, and ticks with the input (#2499). Tests: `date_parts`, `demo.date_parts`.

## IDX-9

analyser: done

- Reads `is_contiguous` of a `bytes`, by `getattr_` too, and lifts it for a connection; it is never assigned (#2824). Tests: `bytes_members`.

## IDX-10

analyser: partial

- A slice of a `str`, a `bytes`, a list or a window selects core's candidate of `slice`, and one of a tuple is written out (EXPR-35, GEN-19f). A call by name on connections waits as FN-11 says. Tests: `slices`, and core's `slices`.
- Brackets on connections wait for each begin, end or step written as a connection of a type with no `?`. A begin or an end of `i64?` that is not valid is a null, and does not hold the call back (GEN-21h, condition 4, #3720).
- Left: a slice of a connection of an `atomic<list<T, N>>` finds no candidate, as any call of a function of a `list<T>` with one does not (#2455).

hgraph: done

- Calls the natives of `slices.h` through core's candidates. Tests: `slices_tests.cpp`, `demo.called_slices`, `demo.graph_slices`.

## TEN-1

analyser: done

- The pairings are core's candidates, found as any operator's are: `date ± tenor`, `tenor ± tenor`, scaling in either order, negation, the order and `<=>`
- A tenor on the left of a date, an instant that is no date, and a division are `operator.no_candidate`

hgraph: done

- Writes tenor arithmetic, comparison and date movement through the selected native or
  HGL candidate.

hgl-rust: partial

- The native table covers tenor arithmetic, comparison and the optional
  `business_days` count. Operand emission and the HGL candidates for reversed
  scaling and date movement (2b) remain open.

## TEN-2

hgraph: done

- Uses the native count arithmetic, including mixed-unit and range errors.

hgl-rust: partial

- Value rules check each count and report `tenor.mixed_units` or
  `numeric.out_of_range`. The analyser folds the same operations. The Rust
  target still needs to emit tenor arithmetic.

## TEN-3

hgraph: done

- Uses count-wise tenor comparison, preserving the unordered result for incompatible
  counts or forms.

hgl-rust: partial

- Count-wise comparison gives all four `CmpResult` outcomes, including
  unordered for crossed counts and different forms. Emitting these values
  and calling the HGL comparison defaults (2b) remain open.

## TEN-4

hgraph: done

- Calls core's calendar movement candidate and its month-then-day native with checked
  final dates.

hgl-rust: partial

- `moved` clamps the day after shifting months, adds days and checks only
  the final date. Emitting the date and tenor operands and calling the HGL
  calendar functions (2b) remain open.

## TEN-5

analyser: done

- `calendar` is an option of `+` and `-`, an argument of the candidate that takes it (EXPR-10); a calendar is a value `business_day` has a candidate for, and one that has none finds no candidate
- A connected calendar is an input of the selected value candidate in either spelling (EXPR-14 and FN-6).

hgraph: done

- Binds the calendar argument or core's default and specializes the generic calls of the
  calendar predicate.

hgl-rust: partial

- `weekend` identifies Saturday and Sunday. Calendar arguments and
  `business_day` calls await HGL value functions (2b).

## TEN-6

hgraph: done

- Emits core's calendar candidate for movement by business days, including the starting
  business-day choice.

## TEN-7

analyser: done

- `rolling_rule` is an option of `+` and `-`, with `calendar` or alone; a rolling rule is a value `roll` has a candidate for

hgraph: done

- Emits core's movement and rolling calls with the selected calendar and rolling rule.

## TEN-8

hgraph: done

- Emits core's rolling candidates and the calendar primitives on which they depend.
- Core's private `rolling_number(value: Rolling) -> i64` reads the declared member number directly from enum metadata (TYPE-7).

hgl-rust: partial

- `same_month` compares both year and month. Rolling candidates await HGL
  value functions (2b) and `rolling_number` needs enum representation (3c).

## TEN-9

hgraph: done

- Writes the native tenor-to-text conversion including mixed month/day units, signed
  counts and zero.

hgl-rust: partial

- The value conversion writes the largest units with each count's sign
  and preserves `0B` and `0D`. The transpiler still needs to emit the
  `tenor` to `str` conversion.

## TEN-10

hgraph: partial

- Writes core's `end_of_month` for dates, UTC instants and civil datetimes
  in value code. Lifted calls still need coverage.

## TEN-11

hgraph: partial

- Writes core's `day_of_week` of a `date`, a `datetime` and a `civil_datetime`, in value code and lifted. Core writes it in HGL.
- Core also supplies the weekday in a `zoned_datetime`'s own zone.
  Lifted calls for that type still need coverage.

## TEN-12

hgraph: done

- Writes core's enum `DayOfWeek`, numbered from 1, with its conversion to `i64`.

## END-1

hgraph: done

- Retains validity and payload across silence and publishes present scalar values,
  including null and nonfinite values.

## END-2

hgraph: done

- Reports scalar ticks even when values repeat. A newly selected temporal child sees
  pre-existing valid data on startup.

## END-3

analyser: partial

- `delta_value(x)` is a `delta<T>` for an input of T, and for a child of one (END-8), the value itself for a scalar
- For a nullable scalar it is the optional TYPE-16 gives it, and for a window the V that arrived
- A result place takes `CheckedDelta`, including in a generic body such as core's `record`. A nullable place takes the same checked delta and discards its error (ERR-14, ERR-15).
- A child's `delta_value` needs the child's admission (TIME-1)
- A direct input's delta read needs its validity admission (TIME-1, TIME-4), as a child's does. This reads no whole collection payload, so it does not require every child to be valid.
- An admitted result or nullable form needs no static proof of a tick; it handles a cycle with no delta (ERR-14, ERR-15).
- A node's read of its own result's delta is `out.tick_read` (TIME-9).
- A struct's delta has `removed`, a `set<str>` of its fields' names, and a tuple's `removed`, a `set<i64>` of its positions (TYPE-16i).

hgraph: partial

- Reads current scalar, nullable, collection and window deltas, with checked result
  and nullable forms where selected.
- A mapped window sampled on entry ticks without an arrival. Its key is
  absent from `delta_value(d).updated` even on a coincident arrival (#2035).
- A struct's and a tuple's delta names in `removed` each scalar child that lost its value in the cycle.
- Left: a lost child that is no scalar is not named, and a scalar child with no value that is written and
  cleared in one evaluation can be named (#2026). Reports delta reads outside supported endpoint forms. The temporal
  forms are under TYPE-9.

hgl-rust: partial

- The engine dictionary exposes updates and removals on publication, including an empty first delta. Branch sampling remains open.
- A window lends its arrival even below the minimum. At a sample or an
  exit alone the checked delta read gives `value.unset_read` (#3798).
  Generated readers can keep this result and test its tag (#4524).
  Propagating window deltas to parents remains open.

## END-4

analyser: partial

- `invalidate` takes the node's own `out` or a part of it (END-11); a direct value or reference input is `endpoint.argument`.
- A write that the program shows to follow an `invalidate(out)` is `out.write_after_invalidate` (TIME-7).
  A list's delta whose updates the program does not show to fit the size it gives is left to the run (TYPE-16f).
- The same holds of a part that was invalidated alone, `invalidate(out.b)` (END-11).
  Dictionary entries match by constant key in direct writes and explicit delta updates.
  A dynamic key leaves the check to the run only where it can change whether the write supplies the place (EXPR-9, TIME-7).
  Whole dictionary replacements are left to the run.

lowering: done

- A node reading a nullable input directly keeps that input through loop expansion, so it can observe invalidation (ERR-12, CTRL-5, #3733).

hgraph: partial

- Emits result invalidation, including clearing collection results and reference
  designations, and permits observation of the transition without a modified guard.
- Withdrawing a window discards its history (END-3, END-9, #2035).
  A keyed map also discards its published copy when the child clears
  the window but keeps its input key (END-5, #2161).
- `invalidate(out)` clears at once what the output holds, and marks the evaluation. In one that holds its
  writes (TIME-7) it drops them, and clears the output when the handlers have ended. Staged writes of an unset output that it drops wake no subscriber, including for scalars, nullables and atomic structs (TIME-7, #1812, #4837).
- A connection that reads a held or relayed `result` as a `T?` is cleared when the result is
  (ERR-15, #2155).
- A write that gives the result a value after an invalidation in one evaluation fails with
  `value.write_after_invalidate`, read with what the result then holds (TIME-7).
- Left: a write and then an invalidation wake a reader of some results that were not valid (#2026). Unsupported output shapes follow TYPE-9.

hgl-rust: partial

- A struct, tuple or fixed list assembled from parts ticks on a loss if it stays valid (END-3, TIME-3).
  Losing its last valid part wakes the reader with `modified` false.
- Whole dictionary invalidation retires the entries and their designations.
  A returning key gets a fresh map member (END-10, MAP-7, #3796).
- The dictionary rejects writes that restore an explicitly invalidated entry or whole in the same evaluation. Nested places remain open.
- Hand-wired windows start afresh after withdrawal, cancelling pending
  exits, including one due that cycle. Invalidation of window children remains open.

## END-5

analyser: partial

- `activate` and `passivate` in `stop` reject as `input.lifecycle` (TIME-5); the input binding is passive there.

hgraph: partial

- Writes input activity control and suppresses silent no-change collection updates. A window result holds its last arrival until the handler's evaluation finishes (END-9).
- A list's designation observer follows the input's activity. During evaluation,
  the observer wake filter also admits publications and losses on other inputs
  activated by a `when` handler (TIME-3, TIME-10). Input activity cannot be
  changed in `start` (TIME-5).
- A keyed map reports a cleared window and a departing key together in
  the parent delta's `removed` set (#2161).
- A growing list position holding a valid empty child can be dropped and
  restored by a whole write or delta in one evaluation without a child tick.
  A final drop or a gap clears it (TIME-7, TYPE-16, #3196).
  An explicit removal followed by the same empty list stays quiet (#2586).
  Fixed and growing lists report a composite position as removed when it
  held a value before evaluation and ends without one (#2813, #2816, #2907).
  A shrink still reports the loss if the writer first invalidated the
  position or its last value (END-11).
  Tests: `list_endpoints_tests.cpp`.
- The wake check of TIME-3 and `modified` follow nested parts for a
  publication or loss, including inside dictionary entries and lists of
  dictionaries. An entry losing its last value wakes the dictionary reader
  even when it stays allocated to retain list sizes. A resize of a vacant
  list alone supplies neither (TIME-7, #4407, #4469).
  A list that drops a position and restores its empty value in one
  evaluation wakes its readers even when the position stays quiet.
  A write followed by a clear in one evaluation loses a value only if
  the list held one before (END-4).
- A scalar, enum, nullable or atomic struct result commits at most once, even when a later handler fails.
  A clear wakes readers only for a value held on entry (TIME-7, END-4, ERR-8, #4837).
  Tests in `demo.cancelled_whole.hgl` and `structs_nullable_tests.cpp`.
- Left: one net change across all writes of composite and reference outputs, including nested removals (TIME-7, TYPE-16i). Unsupported temporal shapes follow TYPE-9.

hgl-rust: partial

- The engine dictionary reports net changes on both planes across writes and walks. For structs, tuples and fixed lists, only surviving field writes and losses of held fields publish a still-valid entry (#4889). General nested collection deltas remain open.
- Repeated writes to a window at one time retain the last arrival and displace
  at most one value by count. Both kinds notify active readers even below
  the minimum. A simultaneous arrival and exit give one tick (#3798).
  Composite window notifications remain open.

## END-6

analyser: done

- `last_modified` on an input or the node's output has type `datetime?`

hgraph: done

- Reads the last valid publication timestamp of a supported endpoint. Null payload
  publications retain a timestamp, invalidated endpoints do not.
- `last_modified(out)` in a handler is read once, before any handler runs, so
  that the node's own writes do not move it (TIME-9).

hgl-rust: partial

- The engine stamps dictionary entries on every exit from the writer. The writer sees the preceding publication time. Generated reads remain open.
- Window readers see the latest arrival, exit or member sample time.
  Generated reads of a window output remain open.

## END-7

analyser: done

- `all_valid` takes a list, tuple, struct, dictionary or window. A set rejects with `endpoint.argument` (TIME-9).
- For an input or a child whose type is a type parameter, `all_valid` rejects with `endpoint.argument` where the body is declared, unless the `requires` makes the parameter one of these types (TIME-9, GEN-7q, #1227). A child of a type parameter is judged there in each type that the `requires`, in any arm of a disjunction, lists for the parameter and does not rule out. The analyser checks linked finite lists together and propagates singleton choices before deriving receiver types (GEN-3b.5, #5004). Above the 4,096 combination budget for a trial, it keeps choices that direct checks cannot exclude. Where an arm lists none (`T in struct`), the child is judged in the instance too. So is an entry of a type pack.

hgraph: partial

- Uses published-empty collection validity and one-level `all_valid`, excluding optional
  children in supported bundle forms.
- The HGL list publisher preserves the evidence of a held empty value when
  it grows a list, including a field, so a loss can wake the reader (TIME-3, #2982).
- A dictionary whose entries have only the size of a list is not valid,
  though hgraph calls it so. A handler or a lifted call that requires it
  does not run (TIME-4, FN-11, TYPE-16, #4518). A lifted call given such a
  dictionary runs only for a wake (TIME-3).
- For the wake check of TIME-3 and `modified`, a dictionary key that comes
  with only the size of a list, or leaves after its entry lost its last
  value, supplies neither a publication nor a loss, also where the entry is
  itself a dictionary that has only such keys. A list of dictionaries
  names a position whose dictionary lost its last value in the `removed` of
  its delta (TYPE-16, #4518, `demo.sized_entries`).
  The dictionary's own delta takes the same measure: it names such a key in
  `removed` as its entry loses its last value, not as the key then leaves,
  also where the reader moves (END-3, #4521, `keys_that_lost_a_value`).
  An empty dictionary that gets only such keys loses its value, which wakes
  a reader that does not require it to be valid (END-4).
- Left: deeper nested dictionary and list schemas follow TYPE-9.

hgl-rust: partial

- The engine dictionary is valid when published empty or when any entry is valid. Child checks for `all_valid` remain open.

## END-8

analyser: partial

- A collection's child is an endpoint, valid or not: `valid`, `modified`, `delta_value` and `last_modified` take it, and `all_valid` where it is a collection; its value and delta are read where it is admitted (TIME-1); a read at an index known only when it runs is `CheckedChild` (ERR-14)
- An inferred `let` holds its child and a value use reads it. A checked child,
  dictionary or unsized-list read takes the requested value, result or nullable form.
- A statically known struct, tuple or fixed list read whole still requires its own
  `all_valid` (TIME-1), as core's `quote_without_admission` rejection checks.

hgraph: partial

- Emits child reads and endpoint observations for supported list, tuple, struct and
  dictionary projections. Reads and observes nested dictionary entries, including
  where a parent key or the final key is absent.
- Captures each held child's position or key at binding. A valid but incomplete
  dictionary entry fails the whole read, and a wholly unset entry is omitted.
- Left: The unsupported child forms under EXPR-7 and TYPE-9 are reported, including
  unsupported operations on a field or child.

hgl-rust: partial

- A dictionary entry has a value and stamp view even when unset. Checked payload failures remain open.

## END-9

analyser: partial

- `all_valid` takes a window, and its value is read in a hook, and given to a value function in composition, as a `list<V>` (TYPE-11, FN-12)
- `delta_value(x)` of a window is the V that arrived, read before it is all valid as after. A duration window's delta takes a result or nullable place, and a plain read is `payload.unguarded` (TYPE-11).
- `removed_value(x)` is core's declaration, given a window, read where a `result<V, error>` is taken, and a plain read is `payload.unguarded` for every window

hgraph: partial

- A default applies before the first arrival and stays unused after the last
  expiry of a duration window (LIFT-12, `empty_after_expiry`, #4889).
- Maps rolling windows to the SDK, writes their arrival publication and reads validity,
  deltas and removed values in supported contexts.
- Uses the same reads for a window child of a dictionary, struct, tuple or
  list. The parent's delta only includes a child arrival when one is present (#1325).
- Invalidating a struct, tuple or fixed list clears its windows before
  subscribers observe the withdrawal. No old sample can expire or return
  on republication (END-4, TYPE-11, #2140).
- Clearing a keyed child's window cancels even an exit due that cycle.
  A sibling can still report an exit and an arrival together (#2161).
- A reader that samples a window reads no removed value in that cycle, though
  one left it (#2040).
- A node's body observes its latest staged window arrival, including its
  retention and endpoint metadata (TIME-7).
- Left: Reports a handler selecting on its own window result, a native
  call borrowing that result in its `when`, and unsupported window reads
  and operations.

hgl-rust: partial

- `bench.windows` reads count and duration windows in graphs and map members.
  Readers borrow the held list once ready and see departures even alongside
  arrivals. A joining member samples the contents without either change.
  The plan drops an unread window with its exit wake (#3798).
- Generated nodes read `valid`, `modified` and `all_valid` of a window, and its held
  values once it is ready. A node's publication is an arrival, one in each
  evaluation (END-5). A separate engine node handles duration exits (#4507)
  unless the producer needs the window itself for storage or reads of `out`.
  An active input losing its value at an exit still wakes the producer (TIME-3, #4524).
- Generated readers take `delta_value` and `removed_value` as checked scalar
  results, including simultaneous changes (#4524).
- A new dictionary member samples the shared window without either change
  (`join_on_exit`, #4524). Selection through references and composite deltas remain open.

## END-10

analyser: done

- A `ref` parameter of T is given a connection of T, and a `ref` result designates what its `return` names, a child of an input valid or not, read as `EndpointOf` or `ChildEndpointOf` with no payload read (FN-16)
- An assignment to a part of a `ref` result's `out` is `binding.immutable`, and `ref` on a `signal` parameter `ref.position` (FN-16, TYPE-12)

hgraph: partial

- A reader observes the designated input, fixed-list or growing-list child, tuple or struct
  field, or dictionary entry, of an input that is a `ref` parameter or not, through the
  reference port, including changes caused by rebinding or removing the target.
- The writer clears an entry or position that leaves its dictionary, growing list or map result,
  including a valid empty position at the end of the writer's evaluation (`detail::withdraw_leaving`,
  `detail::withdraw_tail`, #3196). An active ordinary reader of a saved reference
  is woken once and sees no value or time; the reference is not written, so a `ref` follower stays quiet
  (END-4, TIME-10, hgl_core#690, #2342). This includes the keys of a dropped empty dictionary,
  and the size of a list in it that holds no value, a list of structs or tuples among them (#4388).
  Tests: `saved_entries`, `list_endpoints_tests.cpp`. Left: a collection that a node of hgraph's own writes.
- A keyed map's `ref` reader observes a change of the selected entry's designation.
  Writing a value to the same entry leaves that reader quiet (MAP-2, #2061).
- A timer can wake a node that designates an ordinary input. A follower-only wake refreshes
  the result without running the node's handlers.
- Left: Unsupported reference destinations follow FN-16.

hgl-rust: partial

- An engine dictionary keeps the slot identity across removal and restoration within an evaluation. A key that returns on a later walk of one cycle is a new entry. What a stopped member of a `map` held stays until the next cycle. Retired dictionary payloads, including those in exhausted slots, are released when the dictionary begins its first in-place edit in a later cycle. Removing an absent key leaves cleanup pending (#3741, #3959).
- Hand-wired references name an entry of a dictionary by its table, slot and generation, whatever type its keys have (#3724). A saved position expires when a list shrinks past it. See `graph::refs`, `graph::keys`, `graph::selections` and `table::endpoint`.
- Left: generated code.

## END-11

analyser: partial

- `invalidate` takes `out`, or a place in it that is an endpoint of its own: a struct's field, a tuple's or a list's position, or a dictionary's entry, at any depth. A part of an `atomic<S>` is `endpoint.argument`, a part of a `ref` result `binding.immutable`, and either in `stop` is `out.lifecycle`.
- A write that gives the place a value in the same handler is `out.write_after_invalidate` (END-4).
- Left: admit `when { invalidate(out.b) }` for a node returning `Pair?` (TYPE-9, END-7, END-8, #1605, #3908).
- Left: a place in an input is `endpoint.argument`, as an input is (END-4); the text has `binding.immutable`.

hgraph: partial

- A field or a position loses its value, and is in `removed` of the delta where it is a scalar (END-3, #2026). A reader that is given the struct, tuple or list in that cycle, as at branch entry, never held it and has no removal (`hglrt::detail::before_cycle`, CTRL-2, #2049). CTRL-13 has the removals of one that moves from another source (#3021).
- A later write in the evaluation that gives the place a value fails with `value.write_after_invalidate`; any other is published.
- A list position may be known only when the program runs. One past a growing list's end is not valid: nothing happens.
- Left: a dictionary's entry. For a `Pair?` result, `invalidate(out.b)` must withdraw `b`, record its removal and leave `a` valid with its last value (#1605, #3908).

hgl-rust: partial

- Invalidates a whole dictionary or an entry alone.
- Left: a part inside that entry.

## ASG-1

analyser: unscheduled

- Added with the Core pin raised for OPS-13; not yet assessed against this stage.

## ASG-2

analyser: unscheduled

- Added with the Core pin raised for OPS-13; not yet assessed against this stage.

## ASG-3

analyser: unscheduled

- Added with the Core pin raised for OPS-13; not yet assessed against this stage.

## ASG-4

analyser: unscheduled

- Added with the Core pin raised for OPS-13; not yet assessed against this stage.

## ASG-5

analyser: unscheduled

- Added with the Core pin raised for OPS-13; not yet assessed against this stage.

## ASG-6

analyser: unscheduled

- Added with the Core pin raised for OPS-13; not yet assessed against this stage.

## ASG-7

analyser: unscheduled

- Added with the Core pin raised for OPS-13; not yet assessed against this stage.

## CAP-1

analyser: done

- `inject` binds each capability but `out` to a local of the native type core declares for it; a property is read with its type and not assigned, and no call constructs the type (with TIME-8 and NATIVE-6)

hgraph: done

- Uses the declared native capability type and emits its properties as ordinary reads in
  their admitted scopes.

## CAP-2

analyser: done

- `log_message` and `log_debug`, `log_info`, `log_warning`, `log_error` are core's declarations, typed as any call; `logger.level` is a `LogLevel`

hgraph: done

- Supplies the run logger and emits its property read, `log_message` and the
  standard HGL message helpers.
- `log_message` is HGL over core's private native `log`. The runtime library has the
  function under both names, so that core can make `log_message` the native (#2359).

## CAP-3

analyser: done

- A clock's four properties, each with its type

hgraph: done

- Supplies the evaluation clock and its four distinct observations, including the cycle
  interval.

hgl-rust: partial

- The hand-wired engine checks `clock.now` against the datetime domain (TYPE-2).
  Emitting clock reads remains open.

## CAP-4

analyser: done

- A scheduler's three properties, `is_scheduled_now` among them; `schedule` with a `duration` or a `datetime`, a `tag` and `on_wall_clock`; `un_schedule`, with a tag or without, and `reset`

lowering: done

- An `inject scheduler` gives the node a timer: `scheduled()` holds where a wake it asked for is due (`hgl_lower::nodes::Timer`).

hgraph: done

- Supplies scheduler state and writes schedule, cancellation and reset using the SDK
  adapter. Distinguishes due scheduler wakes from input ticks. A cancellation
  with an omitted or null tag removes only the earliest untagged pending wake.
- Drops a nonfuture dated request in graph time, except for the node's first
  evaluation when asked at the current time in `start`. Logs the node's
  display name and the requested time on its first drop, then counts later
  drops at stop (TIME-8).

hgl-rust: partial

- A dated wall-clock request checks the clock and the resulting wake before
  replacing a pending wake (TYPE-2). Emitting scheduler calls remains open.

## CAP-5

analyser: done

- An alarm has no property, and a node injects it or `scheduler` (TIME-8)
- `schedule` on it takes a `duration` or a `datetime`, and neither a tag nor a clock

lowering: done

- An `inject alarm` gives the node a timer: `scheduled()` holds at an alarm wake no active input caused (`hgl_lower::nodes::Timer`, TIME-11).

hgraph: done

- Supplies the alarm adapter and emits duration or datetime scheduling, retaining the
  earliest outstanding wake.
- Uses the same dated-wake rules and per-node warning as the scheduler (TIME-8).

## CAP-6

analyser: partial

- `get`, `has` and `put` on the global store, through core's candidates: the key a `str` that is a constant expression (`argument.constant`, FN-1), and `get` gives a `result<V, error>`, with V written by the caller or inferred from the place
- A `"run.output"` key the text fixes is rejected (`store.reserved_key`):
  a constant expression, or a `const` argument or generic value given
  through the calls that reach it. An instance rejection is reported at
  the call that fixes the key (GEN-7). Source is the earlier place; the
  target's operation checks every key.
- A key that can differ between the calls of a cycle is not checked in
  source: one computed on the way round, exchanged with another `const`
  parameter in any function of the cycle, or given anew by a literal or a
  default. A cycle closed through an operator's candidates is one. No
  instance is made to check each key such a cycle reaches; an instance
  another check needs still leaves the key to the run (TIME-12).
- A known key is used with one type in a program. A `put` or a `get` of a
  different type than an earlier use is `store.key_type` (TIME-12). So is one
  in the body of an anonymous function called on the spot (FN-7, #4404).
  In a generic function each instance supplies the payload type for a fixed
  key in that body (GEN-7, #4729).
- Core's private `_store_put` participates in the same key and type checks as `put`.
- A helper outside the cycle given a changing key is the run's on that
  route, even where it formats its key and an instance is made for each
  key: the instance records no fixed proof of a key its route leaves to
  the run (#877).
- A key forwarded to multiple aliased `const` parameters remains fixed.
  Store-cycle classification follows the candidates each type instance
  selects, with symbolic keys; an unselected candidate closes no cycle.
- Fixed-key proofs belong to each call route. An unused entry with other
  types or distinct aliases does not delay an independent fixed call.
- Entry aliases include repeated reads of a named constant, a fixed field,
  list or tuple position, or a primitive expression computed before the
  cycle. Equal source-known strings share that entry symmetrically across
  literals, direct aliases and primitive expressions. Distinct projections
  stay distinct; computing a key again on a recursive edge still leaves its
  check to the operation.

lowering: partial

- A child's plan lists the outer names of the run store it binds (`hgl_lower::selection`).
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- Reads a store entry as a whole result before applying the recorded form, and writes
  supported ordinary payloads before a run, at graph build and in hooks.
- A stored nullable value reads back through an explicitly typed `get<V?>`. A
  stored null is successful and the key remains present.
- Reading an absent store key gives `value.missing_key`, the same code as a
  strict dictionary lookup (ERR-6).
- Reading or writing a key whose stored type differs gives `store.key_type`.
- Every store operation checks its key as it is evaluated, and fails with
  `store.reserved_key` on `"run.output"`. The check follows the call's
  arguments, each evaluated once in the order written (EXPR-2), and comes
  before the operation runs. Only core's recorder, which keeps the run's
  output under that key, writes it (TIME-8).
- Earlier places fail a key the graph fixes: a graph's call as the graph
  is built, and a node's keys its configuration fixes, its own and those it
  hands helpers, when the SDK attaches it, before any start hook. A key
  that can differ between the calls of a cycle is left to the operation.
- Branches and mapping children use the run's store in wiring, including reads
  that determine their wiring (FN-9, CRUN-7).
- Left: not itemised; the target reports each form it does not write.

## CAP-7

analyser: done

- `run_config` binds a local of core's native `RunConfig`, whose `start`, `end` and `length` are read with their types; no call constructs it (RUN-6)

hgraph: done

- Exposes the supplied start, end and length as nullable properties, distinct from the
  bounds resolved for execution.

## CAP-8

hgraph: partial

- The runtime selects the earliest untagged wake for bare cancellation.
  The SDK continues to supply pending queries across all wakes, named
  cancellation, reset and delivery. Tests: `scheduler_tests.cpp`.
- Coverage for the clock and logger entries is tracked with CAP-2 and CAP-3.
  Core's comment examples still need to run as tests (#458).

hgl-rust: partial

- The engine reads UTC in real time and adds elapsed cycle time in simulation.
  UTC fractions before 1970 round down to the preceding microsecond.
  See `graph::given` and `given::tests`. Generated capability access remains open.

## CAP-9

analyser: done

- The analyser checks known settings of `make_buffer_pool`, including results of value calls, against condition 5. Invalid settings report `constant.failure` in constants, adaptor defaults and binds (UNIT-13, UNIT-8, ERR-9). Tests include `buffer_pools`.

hgraph: done

- `BufferPool` is the runtime library's (`buffer_pool.h`): `make_buffer_pool`, `used_bytes`, `kept_bytes`, the run's own pool and those a program makes (#2825). Tests: `demo.pools`.

## CONF-1

runner: planned

- Runs core's cases as written and adds no expectation

## CONF-2

runner: planned

- Conformance runs with core and its native providers only

## CONF-3

runner: planned

- `conformance.language.accepted`, `conformance.language.rejected`, `conformance.runtime` and `conformance.runtime.realtime` each assembled from its parts; never shipped

## CONF-4

runner: planned

- Conformance results reported apart from this repository's own tests

## CEVAL-1

runner: planned

- Eval uses core's designated replay and record

lowering: partial

- Plans each eval's run once: a core `replay` of each trace, its instance, the inputs held, the target's call over them and core's `record` of its result (`hgl_lower::runs::RunPlan`, #1950). The call takes those inputs as held (`hgl_lower::wire::Held`).
- An eval of a program given without core is refused (`EVAL_CORE`).
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- Creates an eval entry wired to core's replay and record and binds ordinary const
  arguments for the run. Replay of a recorded trace uses its timestamps and deltas
  (TST-3, TST-5, CEVAL-2).
- Left: Replay and recording require a representable temporal schema (CEVAL-3, CEVAL-4).

## CEVAL-2

runner: planned

- Typed replay entries for present publications; a dense placeholder adds no entry and no run bound

lowering: partial

- An eval's trace is its cells written out, each with its publication, or a recording read as it is, an eval's among them (`hgl_lower::runs::Trace`).
- Left: a trace given to a `signal` input is replayed as the declared signal type, where the pin asks for `replay<bool>` of its ticks (#1286).

hgraph: done

- Builds timestamped replay entries from literal traces, using the run start, dense
  offsets, and silent cells with no event.
- Replays the timestamps and deltas from the recording selected by an `if`, including
  when the branches hold different types with the same delta type. The selected
  recording is checked against the replay start (CTRL-10, TST-5, #4763).
  Tests: `demo.delta_results`.

## CEVAL-3

hgraph: partial

- Replays scalar publications, whole or delta collection entries, and window arrivals as
  their forms require.
- Replays a supported nested dictionary.
- Replays supported concrete struct applications with generic type and value arguments
  (`i64`, `bool`, finite `f64`, enum, and `Type`).
  Remaining schema limits are under TYPE-9 and TYPE-11.

## CEVAL-4

hgraph: partial

- Records independent timestamp and delta pairs, including an empty recording. A cycle
  that only ages a window adds no entry for the window itself. A dictionary
  that ticks on that exit records an empty change (TST-16). A dictionary, a
  list, a fixed list or a tuple that holds a window is read from the store as
  the arrival delta core's `record` keeps (TYPE-11, #2072).
- Records supported concrete struct applications with generic type and value arguments
  (`i64`, `bool`, finite `f64`, enum, and `Type`).
  Remaining schema limits are under TYPE-9 and TYPE-16.

## CEVAL-5

runner: planned

- A fresh run, with its own node state and recording, for each eval; dense results built by TST-6

hgraph: done

- Each eval creates a fresh simulation with its own graph, store and recording.

## CRUN-1

runner: planned

- A run of one entry with its `const` arguments under the configuration it is given: built, started, evaluated and stopped once

hgraph: done

- Each run builds a fresh graph and starts and stops it in simulation or real time,
  including when the time interval contains no cycles.

## CRUN-2

lowering: done

- An eval's bounds are the entries of `eval{...}` in the order written and the injected `run_config` for the fields they leave out (`hgl_lower::runs::Bounds`).
- An application's are every field of the `run_config` it injects, or none where it injects none.

hgraph: done

- Resolves inclusive start and exclusive end from the supplied configuration, including
  length and defaults, and refuses simultaneous end and length before graph
  construction, before an entry argument is evaluated, held or not (#2078).

runner: planned

- `start` inclusive and `end` exclusive; what a null `start` and a null `end` mean in each mode.

hgl-rust: partial

- Checks literal simulation bounds before wiring. A length gives an exclusive end and conflicts with a supplied end.
  The engine and test host share the exclusive ceiling even with no end (#3797).
  Inheritance, computed bounds and real time remain unsupported.

## CRUN-3

hgraph: done

- Uses the runtime's microsecond cycle resolution and sentinel bounds. Dense traces use
  the same smallest step.
- A start before the earliest start or an end after the latest end fails with
  `run.bounds` before graph construction and entry argument evaluation (#2078).
- A negative length that would end before year 1 still runs zero cycles (#3227).

runner: planned

- Evaluation time constant in a cycle and later in each by a microsecond or more; the earliest start

hgl-rust: partial

- A start at or after `latest_end` with no end runs startup and shutdown without a cycle.
- Checks the range of literal bounds and stops before the latest end even without a stated end. Computed bounds remain unsupported.
- A duration window schedules its oldest arrival's exit one microsecond
  past the maximum age, excluding deadlines at or beyond `forever` (#3798).

## CRUN-4

runner: planned

- Simulation runs each cycle without waiting and ends when nothing is scheduled; the same run gives the same publications

hgraph: done

- The application and eval hosts use the SDK simulation clock and run until the next
  work is beyond the end or the schedule is empty.

## CRUN-5

runner: planned

- Real time runs a cycle when the host clock reaches it

hgraph: done

- The application and integration hosts use the real-time clock to wait for scheduled
  work and run due cycles.

hgl-rust: partial

- By hand, `hgl_io::Loop` waits once for the next wake or TCP completion. An absolute wall timer shares the socket wait on Linux and macOS. `Driver::RealTime` catches up one cycle a turn (#3578). No emitted real-time host yet.

## CRUN-6

runner: planned

- Every node that started is stopped, in reverse; a failure names its node and phase, and the run has no output

hgraph: partial

- The host stops the graph on success or failure and returns no result for a failed run.
  It preserves captured failure provenance for the supported hook phases and
  tags graph wiring failures with the construction phase and HGL raise site.
- Left: Cleanup errors use the runtime's failure report.

hgl-rust: partial

- On shutdown, every live tree or ordered reduction step stops even if
  another panics. The first panic names the reduction and stop phase
  (#3796). Emitting reductions remains open.

## CRUN-7

runner: planned

- One store for a run, which holds what its application put there when the graph is built; nothing outside the program puts a value there

lowering: done

- Has each branch name the run's one store under every name the graph around it gives it, apart from its configuration (`hgl_lower::selection::Captures::stores`); `a_branch_binds_the_store_under_each_name`.

hgraph: done

- Creates one store for a run, populated by the application before graph construction,
  and executes its wiring-time store calls in order.
- The store calls of every branch and mapping child act on the same run store,
  once, before the run (FN-3, FN-9, CAP-6, #2429).

## CRUN-8

analyser: done

- A `"run.output"` key the text fixes is rejected (`store.reserved_key`),
  including where a call supplies a fixed `const` argument or generic
  value (CAP-6).
- Fixed aliased parameters and acyclic selected-candidate routes reject
  in source, or at the build when a computation supplies the key (CAP-6).
- Forwarding follows concrete instances: revisiting one declaration with
  different types on a finite route still checks the computed key at build.
- A helper outside a cycle that also formats its key is the run's on the
  cycle's route; a fixed route through the same helper still rejects in
  source (CAP-6, #877).

lowering: partial

- Gives the inputs an application's run has already evaluated, which its entry call takes as held (`hgl_lower::wire::Held`).
- Plans core's `record` of the entry's result, an eval's or an application's, and its instance (`hgl_lower::runs::Record`); none for an entry with no result.
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- Adds recording to a result-bearing entry and retrieves the timestamped deltas after
  stop. Outputless entries have no recording.
- An application reads the recording with the types test eval uses (TST-16): an atomic
  struct whole, a window by its arrival (TYPE-16a) and a dictionary of windows with
  core's delta type (TYPE-11), so the exact `store.key_type` check holds (#1346).
- The recorder may write the run's key through `_store_put`. Other calls check the key (CAP-6).
- A program's key that names the recording key fails with
  `store.reserved_key` at its store operation, and earlier as the graph is
  built or the node attaches where those fix it (CAP-6).
- Left: Unsupported record types follow CEVAL-4.

runner: planned

- The run's output, a `list<tuple<datetime, delta<T>>>` recorded under the run's own key

## CEVAL-6

runner: planned

- A failed run or a missing required recording fails the eval; neither is an empty result

## MAP-1

lowering: partial

- Turns the selected callback of a map into a child graph for each key or position (`hgl_lower::wire::mapping`). A map of a function that gives no result is a statement (#3149).
- Gives each child a function passed whole as an argument that is no input of the child, with what it captures as inputs or configuration (FN-14, FN-17, #2720). A child written in place takes none, as only a declared parameter has a function type (FN-17a). Left: a function that the checker still defers is reported (`MAP_DEFERRED`).

hgraph: partial

- Fixed-size list `map` runs its HGL candidates. C++ wires a keyed map over one or more split dictionaries and sets, and a positional map over one or more split growing lists, each of a function with a result or with none (#3149).
- Left: a function still deferred by the checker (`MAP_DEFERRED`). Named children take whole functions and their captures (#2720, `demo.given_functions.hgl`).

hgl-rust: partial

- Generated code has the keyed form over dictionaries of scalars, with a scalar result: one child graph, wired once (`hgl_rust`'s `graphs::maps`, #4736). Tests: `maps_tests` and `generated::maps`.
- Left: the forms by position, over a set, and of a function with no result. A struct or a collection as a value or a result.

## MAP-2

analyser: done

- A bare operator or generic function prefers the collection member when its type fits the call. A known type can require a less specific whole-collection reading. The candidate's declared membership supplies both possibilities, and the call still splits an input (GEN-3, FN-17, MAP-3).
- An inline list or dictionary argument takes the one type its candidate's `each` membership admits that it is a value of: whole where it is its parameter's type, split where it is a `dict<K, P>` or `list<P>`. An empty literal takes its callback parameter's type, and an integer literal can widen to an `f64` member (EXPR-5, EXPR-9, GEN-17).
- Over lists of one fixed size, in the form with a result and the form with none (MAP-7), the body's `at_position<Ps[arg]>(args[arg], i)` is core's private selection, which the compiler reads: a whole argument, a function included, is given to every child, and a split one gives its entry at `i` (FN-17, hgl_core#322). The instance is written with the function in place, and what it captures as parameters (#2720).

lowering: partial

- A `set<K>` splits for a parameter that is a K, an `atomic<K>` or the `T?` of one (#4519).
- Gives each map child's inputs after splitting, and the whole inputs every child takes (`hgl_lower::wire::mapping`).
- Tracks which split dictionary arguments feed reference readers through the callback, including nested keyed maps and a reader of just a projected dictionary entry or tuple position (EXPR-7, FN-16).
- A callback's parameter of `T?` takes a whole `T`, and splits a `dict<K, T>` or a `list<T>`. An ordinary `T` widens on the child's call (#1562). An omission-only input binds directly when its built-in shape or the fields of a struct in it, as in `Box<atomic<Quote>>?`, establish that it is non-ordinary (TYPE-12, TYPE-14, #3294, #4107).
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- A fixed-size map binds positional and named inputs, splits the fitted list inputs, and supplies whole inputs to each child. An explicitly specialized operator can supply the callback's member types (FN-17). An omitted callback input uses the callback's default (FN-8, UNIT-8).
- The native keyed map binds the callback's checked arguments, passes the selected entry from each split dictionary, and gives each whole input to every child.
- A split set is the dictionary of its members, a node's own (`map_members`). A member ticks as its child starts or as it enters, and not where the same member stays as the set comes to be another one (#4519). Tests: `demo.map_over_sets.hgl`, `keyed_tests.cpp`.
- A set whose members are sets splits alike, each set the key of its child (TYPE-1, #4519).
- Switching a split dictionary samples its held entries once, including equal values. Ordinary writes reach only the changed entries (END-2, END-5, TIME-10, #2061).
- After a switch a child reads the keys that the new set or dictionary holds, also in a set or a dictionary inside a member or an entry whose keys go by parts, with a value or without (the language's TYPE-25, SET-1, #3966). Test: `demo.selected_keys`.
- Left: after a switch of a growing list, a child reads the first value of such a key at a position, not the one that the new list holds (#5040).
- A split given to a `ref` reader carries the selected dictionary entry's designation into the child (END-10, #2061).
- A positional map binds each split list's element at the child's position and passes whole inputs unchanged.
- A callback reads a part of a struct, tuple or fixed list made of separate connections, captured or given whole, also in a branch that takes one made outside it (EXPR-7, EXPR-9, EXPR-15, #2617, #2049).
- A fixed-size map gives a whole tuple, struct or fixed list, or an entry of a list of them, to a value function's parameter of `T?`, which waits for its parts as FN-11 says (TYPE-14, #1564). Tests: `demo.map_nullable_wholes.hgl`, `whole_forms::a_fixed_map_gives_a_whole_composite_to_a_value_function_unwidened`.
- A keyed child is given a function whole, with what it captures (FN-14, FN-17, #2720). Test: `demo.given_functions.hgl`.
- Left: a whole tuple, struct or fixed list, or an entry of a list of them, given by a fixed-size map to a node's or a graph's `T?`, which keeps each part's validity and delta (#1605, #2351).
- Left: a function given to a keyed child that the checker still defers (`MAP_DEFERRED`). Bare operator selection is tracked in #776.

hgl-rust: partial

- One or two arguments are split. The others are given whole, as scalar connections, windows (#4524) or ordinary settings (#4736). The callback is named or written in place.
- Left: more than two split dictionaries, a split set, and a collection or a struct given whole.

## MAP-3

analyser: done

- A call with only whole arguments reports `operator.no_candidate`.

## MAP-4

analyser: done

- An explicit key set supplies K. Otherwise the first split dictionary or set in callback parameter order supplies K, shared by the other split ones. The keyed candidate requires an injected parameter to have type K. The selected result carries the key type (`call_inputs`). A map with no result has that of its first split dictionary or set (#3149).

hgraph: done

- The child takes its key as a K, and a map whose children give an R is a `dict<K, R>`. One whose children give nothing but hold a client is keyed by the K of its first split dictionary or set. Tests: `no_result_maps::a_map_has_the_key_type_of_its_split_dictionary`.

## MAP-5

lowering: partial

- Keeps supplied keys and every written join in source order (EXPR-2, #4818) (`hgl_lower::wire::mapping`).
- Left: nullable `keys` connections, which need nullable set publications to switch the key set (#370).

hgraph: partial

- When `keys` is omitted or written as `null`, an inner join uses the intersection, an outer join uses the union, and a left join uses the first split dictionary in callback parameter order. An explicit nonnullable set takes precedence and has no children before it becomes valid.
- A written join runs once during wiring even with explicit keys or a single split (DBG-3, #4818).
- A split set takes part in the join as its own key set (#4519).
- A change of explicit set or split dictionary reconciles membership by key, independent of insertion order (#2061).
- Where the key goes by parts of a struct, or has or can have such a key in it, as a set of them, an abstract struct or an `any` does (the language's TYPE-25), a child of a join has the value that the first split argument to have the key holds as the child starts, also after a switch of that argument. It keeps it (#3966). A split set does the same. Where the set comes to be another one that holds another value of the key, a child that lives keeps its key, and each child reads the member that the set holds now (MAP-2). Test: `demo.selected_keys`.
- Left: the forms the `lowering` entry reports.

hgl-rust: partial

- All three literal joins of one dictionary use its keys (#4818). Two dictionaries support inner and outer joins (#4736).
- Left: `.left` with two dictionaries, `keys`, and a join that only wiring knows.

## MAP-6

lowering: done

- Keeps split lists in parameter order and carries the join for multiple splits (`hgl_lower::wire::mapping`).

hgraph: done

- Fixed-size maps compose positions `0..<N`. One split growing list gives positions `0..<n` for its length n, as hgraph's list map does.
- A growing list returned by a keyed child keeps its positions on entry, loss of the last value and size-only changes, even while invalid. A positional map of a selected list observes the designation as well as the list (TIME-7, TIME-10, #4818).
- The result over positions is a copy that HGL's own node writes (`published_map_positions` for one split, `position_list` for several), as the result over keys is, so a dropped position is cleared as it leaves (END-10, #2342).
- For several growing lists, `position_entries` gives each split an integer key per position, including holes. `joined_map_keys` takes the intersection for `.inner`, the union for `.outer`, or the first split’s positions for `.left`. Tests in `docs/cheat-sheet/options.hgl` cover all three.

## MAP-7

hgraph: partial

- A fixed-size map composes each position in the caller’s graph. Equal calls share one node (FN-3, #4818). A live map wires its function once, before the run, with its store calls and other ordinary work, also where no child is ever made (FN-3, FN-9, #2429). A child starts from that wiring on entry. Updating a key keeps its child. Removal runs the child’s `stop` hook. Re-entry in a later cycle starts a fresh child.
- A key enters the keyed map's result as its child starts, and leaves as it stops, whether or not the child ever published (SET-1, #2043).
- Common keys keep their children across switches. Changing only the explicit key set leaves those children idle unless another input wakes them (#2061).
- A reference split loses validity when its source is invalid and has no
  keys. A valid empty source gives a valid empty split (SET-1, TIME-7, #3229).
- The joined length starts and stops children. A position that returns starts a new child.
- A stopping child sees the current value of a longer split when the join shrinks (TIME-5). A nested list keeps its positions while all are invalid (TYPE-16). Tests in `demo.map_no_result.hgl` cover both. A dictionary in a split list sends key-only changes through `KeyTicks` (SET-1, `demo.map_boundaries.hgl`).
- A direct scalar split in `stop` reads the current dictionary entry or list
  position, including a first arrival before gather. A continuing binding
  keeps the child's own sample time (MAP-8, TIME-5, END-6, #2151, #4998).
  A switch to another dictionary in that cycle changes the designation
  even when the price is equal (END-10, `probe.engine_order::equal_switch`).
- First arrivals of composite entries in `stop` remain unchecked.

hgl-rust: partial

- Dictionary members see current splits in stop, including a key that
  arrived before a failure prevented the host from running (TIME-5, #3796).
  Split growing lists remain open.
- In generated code a key that comes starts a fresh child, one that goes stops it, and one that goes and comes back in one cycle keeps it. A cycle evaluates the children with something new only (TIME-3, #4736). Tests: `generated::maps`.

## MAP-8

hgraph: partial

- A keyed map with an outer join, left join, or explicit keys leaves a split input invalid while its selected key has no entry. A `ref` reader also sees an invalid input until the entry appears (FN-16, END-10, #2061).
- A split set that lacks the key gives an invalid input in the same way, until the member enters (#4519).
- A lifted child takes null for a missing entry at a parameter of `T?` (FN-11, #1562).
- For `.outer` and `.left`, a shorter split supplies invalid positions until it grows.
- A left join keeps child state when a peer position leaves and returns, including a switch to a shorter list (`demo.map_no_result.hgl`, `demo.map_boundaries.hgl`).

hgl-rust: partial

- With an outer join a child sees an entry that is not there as invalid (#4736). Tests: the golden `maps`.
- Left: `.left`, explicit keys and lists.

## MAP-9

analyser: partial

- A keyed map, or a native map over a growing list, rejects a callback whose selected key parameter is `const`, because the child's key or position is a connection (`connection.as_constant`, FN-1).
- Over a list the selected parameter is an `i64`, the position: core's candidates require it, and a callback with another type there has none (`operator.no_candidate`).

lowering: done

- Gives the callback's slots in parameter order, the key's among them (`hgl_lower::wire::mapping`).

hgraph: partial

- A fixed-size map supplies each child's position to the default `key` parameter or the renamed parameter. The supported keyed map supplies a key connection when the child starts, regardless of the parameter's position.
- The positional map over a growing list supplies the position as an `i64` connection when the child starts.
- Left: Key injection in the remaining native forms remains in #370.

hgl-rust: partial

- The parameter that `key` names has the key, a scalar (#4736).
- Left: positions.

## MAP-10

hgraph: partial

- Fixed-size results hold the children's publications. A callback with no result runs at each fixed position, and the map gives no result. A failure that leaves a child leaves either form. A fixed list of size zero has no child to run, and both fixed-size forms give the empty list (#829).
- A native map of a function that gives no result, by key or by position, gives none: hgraph's `map_sink_` runs its children. Its joins, `keys`, captures and child lifetimes are those of a map with a result (MAP-5 to MAP-9, #3149).
- The native keyed map holds an entry for each live child. The entry has no value until the child first publishes, and that publication fills the entry a reader may already follow (TIME-10, END-9, hgl_core#640, #2043). `all_valid` counts it unless it is optional (END-7), and a whole read leaves it out.
- The result is valid while it is empty or a child has a value (TIME-9). A start or stop of a child without a value does not tick a valid result (TIME-7). A result whose last value leaves while a child stays becomes invalid, which wakes its readers without a tick (TIME-3). When the last child stops it publishes the valid empty dictionary.
- A key without a value that comes or goes in a row, or in a dictionary inside a child's list, struct or tuple, reaches each copy of it in that cycle, also where a map splits what a switch or a `ref` result gives (#2507). It ticks no reader of the rows (END-5).
- The entries without a value pass through nested maps, a second map, a `ref` reader and a switch. A branch of a switch starts without the keys of the branch before it, in a struct, a tuple or a list too, and where it gives a part of a node's output (CTRL-2, CTRL-3).
- A child failure propagates.
- A live child can return a field of a local node or the value of a growing-list element (EXPR-7, EXPR-9).
- A child that clears its value keeps its key and its entry, which is invalid until the child publishes again. The dictionary's delta names the key in `removed` while another entry has a value (TIME-7). With none left the result is invalid (TIME-9). A second map, a join and a `ref` reader over the key keep their children, and a held window reader sees the next arrival (TIME-10, hgl_core#678, #2192). Under explicit keys, a pass-through child whose split entry leaves clears in the same way (MAP-8).
- On first publication or republication, the dictionary holds the child's
  window history and carries any arrival of the child's own. A change of
  binding samples the new collection's windows. A forwarded window loses
  its history on withdrawal, including in a list position or dictionary
  entry that stays live. A gap in a sampled collection cancels the old
  window's expiry. When a whole row leaves, the enclosing list's delta
  reports its position (CTRL-2, END-3, END-4, END-9, TIME-7, TYPE-16c, #2035).
- Switching a live key to a fresh window discards the old history and
  expiry, even an exit due in that cycle. A continuing window keeps its
  departures and arrivals (CTRL-2, TYPE-11, END-9, #2177).
- A positional map over growing lists gives a list entry for each child. A forwarding node publishes a pass-through child's in-place removals and later updates without changing the size (TYPE-16c, hgraph#2194). The result is valid and empty from an empty input, silent on a repeat, and a child's growing-list result is an element. The tick, validity and value rules are checked in core's `tests/conformance/runtime/growing_list_map.hgl`.
- Left: other native result shapes (#370).

hgl-rust: partial

- The hand-wired dictionary tracks membership separately from value publication and loss. The hand-wired `map` publishes its result in it, for keys of `i64`, `str` and a struct. Tests: `host::tests`, `graph::keys`, and `keys.hgl` against hgraph's record.
- Generated code gives an entry for each child of a scalar result, with no value until the child gives one (#4736). A child that gives on an input as it is has a node that copies it.
- Left: results that are no scalars.

## MAP-11

hgraph: planned

- `map` in value code is core's HGL, which runs as any. No test of this stage cites it yet (#2513).

## MAP-12

hgraph: planned

- The members of a `map` run in the order hgraph has them, which is one of those the rule leaves open. No test of this stage cites it yet.

## RED-1

hgraph: partial

- Fixed-size list reduction runs both HGL candidates. The native growing-list ordered fold also accepts distinct member and accumulator types. Exact-member growing-list trees, set and dictionary reduction await #370.

hgl-rust: partial

- The hand-wired engine reduces dictionary values. Its ordered fold can
  take different member and accumulator types. Native lists, sets and
  reduction emission remain open.

## RED-2

hgraph: partial

- The fixed-size HGL folds skip invalid members and recompute after withdrawal. A step runs while both its accumulator and member are valid. A step that stops starts again with fresh callback state. A tree without any valid member gives its identity if supplied and otherwise has no valid output.
- A nullable combiner over a fixed list of nonnullable members gets null for each invalid position. A held null in a list whose members are nullable is passed as a valid member. The nullable tree starts on the first list publication and takes no part of its zero.
- The pinned Core examples cover partial members and forwarding composite zero updates. Their traces that need nullable collections remain `no-run` (#1605, #2587).
- For the native growing-list candidates of hgl_core#871, the target publishes a null for each gap before applying the step guard (#3672). Exact member types still skip gaps, including a gap in a list of nullable elements. The pin lacks these two native declarations, so the emission tests supply them. The bundled lifted value candidate still reads the list whole. Partly valid composite members need a nullable representation that retains their parts (#1605, #2587).

hgl-rust: partial

- Invalid positions drop out. A step starts fresh when both inputs
  return. The tree distinguishes no members, a value, waiting for a whole
  input and a callback without a result. Nullable callbacks and generated
  whole-input checks remain open.

## RED-3

hgraph: partial

- A fixed-size tree fold starts from the first valid member and visits the remaining positions in order. It forwards the only valid side of a pair. A list of size zero follows its `zero`, and without one has no value (RED-2).
- The pinned nullable tree forwards an invalid intermediate result even when the next member is valid (#4879). When the core pin fixes this, move [the standalone reproducer](../../crates/hgl_cli/tests/fixtures/demo.nullable_tree.hgl) into the hgraph `fixtures/collections` suite.
- The nullable growing-list tree groups from the left, starting at position zero, even when it holds a gap. Only an empty list uses the supplied identity. The candidate must preserve the actual collection type through selection to exclude fixed lists (hgl_core#871). Other native trees await #370.

hgl-rust: partial

- The hand-wired tree groups by dictionary slot and combines values of
  one type. Emitting the selected associative candidate and the fixed-list
  fold remains open.

## RED-4

analyser: done

- A set or dictionary candidate requires both laws. An ordered function does not admit a dictionary reduction.

hgraph: planned

- #370.

hgl-rust: partial

- Dictionary wiring takes a tree callback whose associativity and
  commutativity the caller supplies. Set support and emitting the
  analyser's choice remain open.

## RED-5

lowering: done

- Turns a growing-list ordered fold's callback into a child graph. It records whether the member parameter takes gaps as null (`hgl_lower::wire::mapping`).

hgraph: done

- Ordered folds wait for their required zero and visit positions in order.
  An omitted zero rejects during candidate selection.
- A growing-list callback retains captured values and reads captured connections
  (FN-14). A captured connection's tick re-evaluates the fold, and a returning
  member starts its callback with fresh state. A fold inside a branch or another
  child graph captures that graph's own inputs (CTRL-2, #2120). A struct or fixed list
  made of separate connections is captured by its parts, and a `ref` reader gets its
  designation in the step (EXPR-9, EXPR-15, #2614). A change of list length
  publishes the result again even if its value stays the same.

hgl-rust: partial

- The ordered fold uses dictionary keys as list positions. It waits for
  the required seed and recomputes from the first changed position. Native
  list storage and emission of the ordered candidate remain open.

## RED-6

hgraph: partial

- The fixed-size tree fold uses the supplied identity when no valid members remain. It combines valid members without applying the identity.
- The native nullable growing-list tree for hgl_core#871 uses a non-null identity only when the list is empty. A gap counts as a position, including after the list switches sources (TIME-10). Other native trees await #370.

hgl-rust: partial

- The tree uses its supplied identity only when no valid member
  remains. Emitting the identity from the selected call remains open.

## RED-7

hgraph: planned

- #367.

hgl-rust: partial

- The integer addition tests supply the laws and identity by hand.
  Reading the operator declarations for emitted reductions, multiplication
  and floating-point cases remain open.

## RED-8

hgraph: partial

- A null identity in the native nullable growing-list tree counts as omitted. An empty list then has no valid result, including when a live identity changes to null (#3672).
- `reduce` in value code runs as Core HGL. Target tests for the remaining value cases are pending (#2513).
- The pinned Core suite includes a nullable combiner on a growing list, with its zero returned for an empty list (hgl_core#911).

## RED-9

hgraph: partial

- `child_sinks` checks that two fixed steps reading the same member connection each run their own sink (FN-3). The growing-list case checks print order.
- Left: check step ranks for growing lists, sets and dictionaries.

## SET-1

hgraph: partial

- The value candidate gives the dictionary's keys. The temporal candidate projects hgraph's key set, which publishes membership changes and is silent on a value-only update. Of a dictionary that can be given for another it is a set of its own, so a change to one with the same keys is silent too (TIME-7, TIME-10, #2060). A reader that is given another set is sampled.
- The keys of a map's result include those of children without a value, also while the result itself is invalid (MAP-10, #2043). A child that clears its value leaves them silent (#2192).
- A fixed read through a moving write follows key changes in the selected fields at every depth. An invalid mapped list keeps positions with silent keys. So does a copy of an invalid growing list inside another collection or struct (`demo.made_of_connections`, #2919). Switching to an absent entry clears even the keys whose children never published (`given.held`, #4054).
- Core's private `_dict_keys` binds to the value candidate's provider.
- Staged dictionaries of atomic structs keep keys silent when a whole write
  cancels or a clear restores the same membership (#1812).
- An invalidation is not restored in its evaluation (TIME-7). A dictionary
  published again in a later cycle is a fresh publication, its keys among it.
- Boolean-keyed dictionary cases cover both membership changes and silent value-only updates on the SDK.
- A captured key set, direct or through an HGL graph, publishes the same changes and is silent on a value-only update (ERR-7, #897).

## SET-2

hgraph: planned

- #370.

## SET-3

hgraph: planned

- `difference`'s value and temporal candidates on the hgraph target (#1338). Core's `examples.collections` is a pending module of the analyser corpus until core declares them (hgl_core#282).

## OUT-1

hgraph: done

- `write` selects standard output by default or standard error with `.err`. A value function or a node handler writes the given bytes to that stream. The run's publications remain in its independent record. `hgl run` passes each stream to its own, and prints the record after the program's output, on a line of its own (`hgl_cli`'s `hgraph/application_output.rs`).

## OUT-2

hgraph: done

- `flush: true` flushes the selected stream before `write` returns.

## FMT-1

analyser: partial

- Direct native calls take a constant `str` pattern followed by positional and named packs. A generic value pattern and dependent argument types are checked together at their concrete call.
- An enclosing function can pass or capture an ordinary `const` parameter as the pattern. A generic value body carries the demand through deferred operator selection to the concrete call (FN-1, #695, #704).
- A `const` parameter given beside forwarded packs, `format(fmt_str, ...args, ...kwargs)`, through forwarding calls, generic relays given a pack entry, and candidates an instance selects, is an input of each instance whose body reads it at compile time, and is read there with the entries (FN-19, #706). So is one an enclosing value function, node, graph, option or operator candidate gives with its own `const`.
- Left: the graph and diagnostic candidates (#368, #434).

## FMT-2

analyser: done

- The pattern is split into literal text and positional or named places. Doubled braces become literal braces.

lowering: done

- Both writers receive literal text and places bound to evaluated arguments in `Value::format`. The plan records payloads, marks, options and clock sources (FMT-7 to FMT-9).

## FMT-3

analyser: partial

- A direct value call is checked for braces, missing and unused arguments, and specifiers. A dependent string is checked in its concrete instance. Diagnostics use `format.syntax`, `format.argument`, `format.unused` and `format.specifier`.
- The current compile-time pattern reader builds up to 64 KiB of text per result. The hgraph target declines calls whose patterns exceed that support limit (#695). A chain of 70 module constants, each the one before it, gives a pattern (UNIT-13). The helper reader spends a step of its bounded read on each constant that only names another, so a longer chain can be declined there.
- The analyser checks demanded const inputs and concrete argument conversions after selecting the value candidate. GEN-7 reports failures that depend on the instance at its outside call. Lowering uses the same concrete values to select the checked body.
- A pattern reached through forwarded calls is checked in the instance the entries make, and a failure is reported at the call outside every generic body that makes it, with the code of the same direct call (GEN-7, #706).
- The same conditional demand reaches calls through a named operator requirement and an indexed pack entry (#710, #755). A selected candidate that only returns the pattern at run time does not require its compile-time value.
- A pattern that `map` hands to a named callback's `const` parameter is checked in the callback's instance: written at the `map`, given through the enclosing function's `const`, or captured by a callback that a forwarding call is given (MAP-2, GEN-7). A callback with a pack of its own is not followed. Tested in `forwarded_callbacks.rs`.
- Module constants produced by nongeneric string helpers with explicit arguments or immutable local declarations followed by a returned expression are checked after typed helper bodies are available. Every written module-constant root, including dependencies in dead branches, is proved independently (UNIT-13). Existing typed/source folds and their limit outcomes retain priority over the helper fallback. The same values reach forwarded concrete instances.
- A constant dictionary literal is normalized and its last entry for a constant key supplies the pattern, including through a const dictionary parameter (EXPR-7, EXPR-9, FN-1, #761).
- Left: patterns made by general constant function evaluation (#695); effects, mutation, loops, recursive or generic helpers and helper defaults remain outside the bounded reader.

## FMT-4

analyser: partial

- A specifier is checked against the argument's type at compile time.
- The zero flag on `bool` or `str` and the integer `c` specifier reject with `format.specifier`. Boolean width and alignment, including an explicit fill, still apply.
- A pattern that is a module constant the first read could not work out is checked once it can be: in a body, a default, a constant, an `expect` condition (FN-20), a test, an application's store and run statements, and each reading of a directly invoked anonymous function in any of them (`values/format_calls.rs`, tested in `expectations.rs`).

hgraph: partial

- The hgraph target gives primitive fields to pinned fmt with compiled specifiers. It emits checked chrono directives with fractional truncation on `%S`, `%T` and `%[S]`, duration totals and padding on the whole field.
- Boolean width and alignment without the zero flag use the pinned fmt formatter.
- A `str` at `{:?}` uses the same HGL literal writer as a string inside a collection (FMT-5).
- Plain string fields and temporal fields measure width (and string precision) in Unicode code points. A default `f64` field applies its sign and layout to its FMT-5 text, including with zero or absent width. Both NaN signs start from `nan` (OPS-6).
- A width or a precision has at most ten digits, zeros before it among them, as fmt reads it; one with more rejects with `format.specifier`.
- Left: the alternate `#` form of an `f64` with neither a letter nor a precision, and width or precision combined with `?`. Where an `f` precision asks for more than 767 digits, counted from the first that is not zero, the text has too few of them, and so with `#` and `g` for a number below 1: fmt 12.1 makes 767 at most.

hgl-rust: partial

- The compiler reads each specifier with `hgl_value_rules` and gives the program a constant. A program parses no pattern. This holds for `i64`, `f64`, `bool`, `str`, `date`, `time`, `datetime` and `duration`.
- Left: a width or a precision beside `?`, which is reported by name.

## FMT-5

analyser: partial

- Core declares a native value candidate for `convert<str>(Type)`. Reflected generic arguments use ISO dates, times with seconds and nonzero fractions in six digits, UTC datetimes and largest-unit tenors (TYPE-18, TEN-9). Test `reflected_temporal_arguments_use_value_text`.

- A user type uses its selected `convert<str>` and rejects if there is no candidate.
- The implicit conversion tests value candidates in every formatting context. When a rejected conversion has a recorded repeat with a known candidate, the diagnostic names the candidate left out and the requirement chain, including when the module pattern is checked late (GEN-16).
- Core HGL candidates admit growing/fixed list, set, dictionary and tuple text, and list, set, dictionary and tuple delta text, when each written member has its FMT-5 text. A member without an infallible text conversion rejects at the call, including inside a nested tuple. Formatting and named requirements retain a selected tuple conversion's type pack.
- The formatter rechecks a selected unsized list converter using the ordinary fixed-list argument fit (TYPE-10), including for a fixed list nested in another list or held in a nullable.
- A nullable field checks the text conversion of its payload type. The target writes that text when present and `null` when absent.
- Left: struct text candidates (#751).

hgraph: partial

- A Type value converts to its canonical diagnostic spelling, including fixed collection sizes, generic arguments and nullable suffixes (TYPE-18). Generic-type diagnostics share that one spelling: a constant argument is written by its canonical value, `W<5m>` for `W<300s>` (a duration as FMT-5 writes it, in its largest units: `1h30m`, `1s500ms`, `-250ms`, `0s`) and `Scaled<1.0>` for `Scaled<1>` of a `const k: f64`, with the source text where no value is known (#909).
- Enum arguments display their declared enum name, independently of their qualified identity key.
- Value defaults are written in Core's scalar forms. Ordinary Core HGL candidates assemble growing lists, fixed lists, sets, dictionaries and tuples in traversal order, select each member's conversion, quote and escape strings and render absent members as `null`. Tuple text preserves the singleton comma (EXPR-8).
- The empty tuple's text is `()`, from Core's zero-member candidate (hgl_core#235).
- The runtime's value text for a duration (`hglrt::text_of`) uses the shared default formatter, so a compound value writes every unit it needs, largest first (`1m30s`, `1s500ms`), zero is `0s`, and a negative value has one leading minus (`-1h30m5s`) (#1725).
- The runtime's value text (`hglrt::text_of`), which a failing trace, an application's output and a recorded trace show, writes sets and dictionaries in braces, `{1, 2}`, `{3,}`, `{,}`, `{"a": 1}` and `{:}`, and leaves out a delta's empty properties, `delta<set<i64>>(added: {1, 2})` (EXPR-9, #4063). It orders the members of a set and the entries of a dictionary by their text, and the positions in a list's or a tuple's delta by number. The Rust engine's record of a set or a dictionary has the same form.
- Collection and tuple delta text is assembled by Core HGL bodies using the concrete Type-query constructor prefix (TYPE-16/18), omitting empty/null properties and preserving non-null sizes, iteration order, quoted strings and selected nested/member conversions. Ordinary HGL calls and loops lower these bodies.
- Left: struct text candidates (#751).

hgl-rust: partial

- The Rust engine writes scalar, nullable, list and tuple text, quoting nested strings and preserving the singleton comma. Its civil datetime literal and concrete struct text are engine output only.
- `format` in value code writes the default text of the FMT-4 types, and `null` for a `?` of one that is absent. Any other type is reported by name.
- Generated composite conversions, sets, dictionaries and deltas remain to be implemented.

## FMT-6

hgraph: partial

- A graph call with a temporal `i64`, `f64`, `bool` or `str` positional or named argument selects Core's HGL candidate by default, with `require_valid` true: it ticks in each cycle an argument ticks, once every argument is valid. The candidate observes input validity and tick state each cycle (GEN-5 ranks it above the value candidate where the call has a temporal argument).
- Any other argument type lifts the native value formatter (FN-11), publishing text at every admitted evaluation, including an equal result.
- A call that gives `{trigger: beat}` selects Core's trigger candidate, which declares the option with no default (GEN-6): it ticks in each cycle the trigger ticks and in no other, with or without arguments, and not at graph start.
- A call with no arguments, no trigger and neither `sample` nor `require_valid` is all-scalar (FN-6): its constant text publishes once at graph start (FN-3).
- A call with no arguments that gives `sample` or `require_valid` selects Core's start candidate. With a `sample` of 1, the default, the node writes once, as the graph starts, with that cycle's `{engine_time}`. With a larger one it writes nothing (FMT-8).
- An all-scalar call that requests `{engine_time}` runs once at graph start, even with no options or trigger.
- Left: the other argument types (#434). The lifted value candidate binds `null` for a nullable argument that is not valid and writes that value, rather than withholding text until the argument is valid as FMT-6 requires.

hgl-rust: partial

- A lifted call of the native value formatter is a node that writes its text at every admitted evaluation, an equal one too. Calls share a node only where their patterns, and the types and values of their constants, are equal (FN-3, #4578).
- Left: Core's graph candidates, which a call with a temporal `i64`, `f64`, `bool` or `str` selects, a `?` connection, and `{engine_time}`.

## FMT-7

hgraph: done

- A `Marked<T>` renders its payload with the payload's specifier or uses `not_valid` for an absent payload.

## FMT-8

hgraph: partial

- The lifted native value candidate formats a collection whole when it ticks. Explicit `Marked<T>` values retain the value formatter's existing tick-prefix support (FMT-7, FMT-9).
- The HGL graph candidate, selected by default for scalar inputs, forwards positional and named input endpoints to the private renderer with the two text options. A wire-time scalar bound to a temporal input supplies a one-publication endpoint (FN-3).
- `sample` gives the nth text, the 2nth and so on, counting the texts `require_valid` admits, or the trigger's ticks with a trigger. A value below 1 is not rejected where the call is compiled: 0 fails the node as it starts (`numeric.out_of_range`).
- With a trigger, the arguments are passive inputs: a marked place marks one that published in the trigger's cycle, and `require_valid` holds the text until every argument is valid.
- Left: `print_delta` and collection deltas, and the other argument types (#434).

## FMT-9

analyser: partial

- Value calls admit `{wall_time}` and reject `{engine_time}` with `format.argument`. A marked place accepts `Marked<T>`.
- An argument a call of core's public `format` names `engine_time` or `wall_time` is `format.unused`, at the key, in a value and in a graph call.
- A native call from a graph admits `{engine_time}` as a reserved datetime place; it consumes no supplied argument and uses datetime's checked specifiers. The checked place lifts the value candidate even without temporal arguments. Escaped braces leave the call scalar.
- The analyser types a module constant's pattern helpers before graph calls so `{engine_time}` affects candidate selection (GEN-5) and constant arguments (FN-3, UNIT-13).
- Trace cells and const arguments supplied to an eval remain value code and reject `{engine_time}` (TST-3).
- Core's private `_format` takes the graph node's injected `Clock`. The private `_format_value` checks forwarded packs like the public value candidate, including in `debug_print` (DBG-3).

lowering: partial

- A lifted native format call keeps its checked plan in value code (`hgl_lower::wire::lifting`).
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- `{wall_time}` reads the process clock. A marked place writes the configured tick prefix when its argument ticked.
- A lifted native format call reads `{engine_time}` from its node's output endpoint, once per call, with the checked pattern retained through lifting.
- `_format_value` uses the public value renderer. The graph formatter `_format` reads the supplied clock's evaluation time once when the pattern requests it, and checks each requested endpoint before reading its payload. Only a marked place queries modification. An invalid input renders the configured replacement. A trigger candidate renders only in its trigger's cycles.
- Left: not itemised; the target reports each form it does not write.

## DBG-1

hgraph: partial

- Core's candidates write and flush one line to the program's standard output where the
  call is executed. The line stays separate from publications and test outcomes. The
  bytes are checked against Core's record of each case (`hgl_cli`'s `hgraph/formatting.rs`).
- Left: a graph call that lifts the value candidate (#1570, DBG-2).

## DBG-2

hgraph: partial

- Writes Core's graph and start candidates as it does any node: a line in each cycle an
  argument ticks, and with no arguments and an option given, one line at each start of
  the graph or child. With neither, the value candidate writes while the graph is wired.
- Left: an argument that is no `i64`, `f64`, `bool` or `str` selects the value candidate,
  lifted, which is not written (#1570).

## DBG-3

analyser: done

- The value candidate forwards the pattern and both packs through the FMT-9 checks.
  An explicit `Marked<T>` retains the mark exception.

hgraph: done

- Value functions and handlers execute Core's line write at the call.

## DBG-4

hgraph: partial

- `sample` writes the nth line, the 2nth and so on; one below 1 fails as the graph starts, with `numeric.out_of_range`, and no line is written. At a start it counts that start alone.
- Left: `print_delta`, which Core does not declare yet (hgl_core#423).

## DBG-5

hgraph: done

- An argument with no value is written `<not valid>`; with `require_valid: true` no line is written until every argument is valid.

## DBG-6

hgraph: done

- A marked place writes `*` before its value where its argument ticked in the cycle.

## DBG-7

hgraph: done

- The lines of one cycle stand in the order their nodes are evaluated, a node after those it reads, and the trace is that of the program without them. Independent map members print whole lines in either order (MAP-12, `child_sinks`).

## DBG-8

hgraph: partial

- Writes Core's trigger candidate: a line in each cycle the trigger ticks and in no other, with or without arguments.
- Left: arguments of other types than `i64`, `f64`, `bool` and `str` (hgl_core#423).

## DBG-9

hgraph: partial

- Writes Core's HGL candidates on `format` and `write`; `require_valid` is false unless given. The sentence that begins "Proposed:" is implemented as written, in Core: the graph and trigger candidates call what `format`'s call, so a program's candidate of `format` changes no line.
- Left: `print_delta` (DBG-4).

## COLL-1

analyser: partial

- For FN-20, `len` counts characters of a `str`, list entries, distinct set members and dictionary keys (`known_constants.rs`, tested in `expected_calls.rs`). Projected keys and `bytes` remain unsupported.

hgraph: done

- `len` of a list, a list of a fixed size, a set, a dictionary, a `str` and a `bytes` (#1337).

hgl-rust: partial

- The shared cases check `len` of text in Unicode code points and bytes in
  octets. Emission for these types waits.
- Value code reads the length of a list and of a window (#4507). A lifted `len`, and
  that of a set or dictionary, still wait.

## COLL-2

hgraph: done

- `has` of a dictionary (#1337). For abstract children, check the parent and
  probe the requested entry for validity (TIME-9a.3, #4824).

## COLL-3

hgraph: done

- `has` of a set (#1337).

## COLL-4

hgraph: done

- `remove` of a dictionary and of a set, through a `var` place as `append` (#1337).

## COLL-5

hgraph: done

- Lifted `len` and `has` in a graph, and `remove` rejected with a connection (#1337).

## COLL-6

analyser: planned

- Binds `entry in values` to `in_(entry, values)` for lists, sets, dictionary keys and dictionary entries (#1339).

hgraph: planned

- Emits `in_` over lists, sets and dictionaries.

## COLL-7

analyser: done

- Evaluates `make_set_` and `make_dict_` in value code and lifts them for connection entries or keys (#1597).

hgraph: done

- Emits `make_set_` and `make_dict_` whole publications and set deltas (#1597).

## COLL-8

hgraph: planned

- `+` of two lists or dictionaries, and of a list and an entry, is core's HGL, which runs as any. So are two sets, and a set and a member. The cheat sheet's `collections_in_value_code` runs them.

## COLL-9

hgraph: planned

- `-` of two dictionaries, of two sets, and of a set and a member is core's HGL, which runs as any. The cheat sheet's `collections_in_value_code` runs it.

## COLL-10

hgraph: planned

- Lifts the candidates of COLL-8 and COLL-9 (hgl_core#751).

## COLL-11

hgraph: partial

- A set and a dictionary keep the first value of a key and compare a key by its declared parts, in literals, `has`, `remove`, an index and an assignment (#3966). Tests: `demo.selected_keys`, `key_parts_tests.cpp`.
- Left: `+` and `-` of two collections, and `make_set_` and `make_dict_` called by name, are not tested with such keys.

## LIFT-1

hgraph: done

- An unsized list's node asks for ordinary validity alone, of the list and not of its elements.

## LIFT-2

hgraph: done

- A valid input is read at its held value each time another input wakes the node, and a repeated publication wakes it again.

## LIFT-3

hgraph: done

- The whole list is read as one value, for one call of the helper.

## LIFT-4

hgraph: done

- An input with no default that admits no null is one hgraph asks to be valid before it evaluates the node.

## LIFT-5

hgraph: done

- The node binds null where such an input is not valid.

## LIFT-6

hgraph: done

- The node binds the declared default where the input is not valid.

## LIFT-7

hgraph: done

- A valid null is read as any published value: only an input that is not valid takes the default.

## LIFT-8

hgraph: done

- A default changes admission alone. The node has no start hook, so only a notification of an input evaluates it.

## LIFT-9

hgraph: done

- The list is read at its present length.

## LIFT-10

hgraph: done

- An empty list that is valid is given as it is.

## LIFT-11

lowering: done

- Says which inputs an `expect` line reads with their children (`hgl_lower::types::read_with_children`), and which can hold a lifted call back (`may_hold_back`).

hgraph: done

- `hglrt::fn_admitted` (`hglrt/admitted.h`) holds back where an input that is a struct, a tuple, a fixed list or a window is not all valid, or a child of it however deep is one that is valid and not all valid; a position of an unsized list that holds no value does not hold it back. A lifted call asks it of every input before it binds a value (`hgl_cli`'s `hgraph/fixtures/full/validity/demo.lifted_admission.hgl`), and so does a node's `expect` line (FN-20, `hgraph/fixtures/calls_and_types/audit.expect_guards.hgl`).

## LIFT-12

hgraph: done

- The node returns before it binds the default where the input is valid and not admitted (LIFT-11).

## LIFT-13

hgraph: done

- An optional field that never published does not hold the helper back, and is read as null.

## LIFT-14

hgraph: done

- The helper is given a value of its own, read whole, and its result is published as one. A later change of the input reaches neither.

## LIFT-15

analyser: done

- An endpoint operation or a native `endpoint<T>` parameter takes an input of the function, a child of one, or `out`: a local holds a payload and a literal none, so neither is one (`endpoint.argument`). What a provider does with a view inside the call is the provider's.

## LIFT-16

hgraph: done

- Each publication of the trigger calls the helper with what `value` then holds: the default, a present null or the value.

## LIFT-17

hgraph: done

- With no default the node binds null for an input that is not valid.

## LIFT-18

hgraph: done

- A published null ticks and is held, as any value is.

## LIFT-19

hgraph: done

- The helper's own test of null decides what it gives; the node adds none.

## LIFT-20

hgraph: done

- A null member is a value of the list, and nothing is asked of a list's members.

## LIFT-21

hgraph: done

- A missing element does not hold the helper back, and one read of the whole list gives its length. Reading the missing payload fails with `value.unset_read`.

## LIFT-22

hgraph: done

- A retained result is a value of its own (LIFT-14).

## LIFT-23

analyser: done

- `endpoint<T>` is the type of a native value function's parameter and of nothing else (`endpoint.position`): no field, result or HGL body keeps a borrow past its call.

## TADD-1

analyser: done

- The option selects core's temporal candidate; without it the value candidate is selected and lifted (OPS-9).

## TADD-2

analyser: partial

- The candidate is admitted where the value operations it requires exist for the operands' one type, asked of T for a `T?` (GEN-16). It converts nothing.
- Left to core: a struct and a tuple part by part (hgl_core#747).

## TADD-3

hgraph: partial

- Writes core's node: both operands, the left alone, the right alone, and otherwise a null or an invalidated output, in that order.
- Left to core: a struct and a tuple part by part (hgl_core#747).

## CSVC-1

hgraph: partial

- Channel arrivals never join an active cycle, preserve arrival order per instance, and wake real-time runs.
- The runtime library's part (`channels.h`): the wake of a real-time run, and a cycle for what one leaves pending. Native instances share one cutoff for concurrent offers. All locks are released before a `stop` that begins with the cycle (CSVC-42), which may offer another an arrival.
- `emit/channels.rs` writes what uses it for a native adaptor.
- Of a channel that an HGL adaptor serves: a cycle one smallest step later for what a cycle leaves pending (CSVC-12).

hgl-rust: partial

- By hand, `hgl_io::Loop` admits a bounded batch of completions to a root source in the next cycle, at the scheduled time when a wake is due (#3578). No channels or connector yet.

## CSVC-2

hgraph: done

- Native adaptor connector queue holds pending arrivals per instance bounded by `max_pending`.
- The runtime library's connector (`connector.h`) holds the queue, and its bound with both forms of offer.
- `emit/channels.rs` writes what uses it.

## CSVC-3

hgraph: partial

- Channel call takes pending arrivals as the cycle begins and publishes its result in that cycle; `burst`'s list holds deltas.
- The runtime library's part: what a cycle takes is marked as it begins, and `take` publishes it in the plain, `burst` and `conflate` forms, a delta of any result type as that change.
- `emit/channels.rs` writes what uses it for a native adaptor.
- Of a channel that an HGL adaptor serves: each form, with deltas of every result type.
- Left: item 3, under `conflate`, of the results that CSVC-11 names (#2026).

## CSVC-4

analyser: partial

- Binds the `channel_status` enum. `wire.status` in the calling adaptor is a connection of it (SVC-17, SVC-48).

hgraph: partial

- Publishes and maintains `channel_status` per channel instance.
- The runtime library's part: the nodes `status` and `status_error`.
- `emit/channels.rs` writes what uses it for a native adaptor.
- Of a channel that an HGL adaptor serves: its status, and the error beside a `failed`.

## CSVC-5

hgraph: done

- `services.h` carries `keys`, `requests` and responses across a feedback in the next cycle, which it schedules only where something crosses.
- Item 6: carries the dictionary of a `publish`, a window's times shifted by the one step (`crossing.cpp`).
- The arrivals of a channel are CSVC-12's.

hgl-rust: partial

- The hand-wired subscription schedules one wake for a nonempty key delta. Other forms and generation remain.

## CSVC-6

analyser: done

- Binds the distinct native types `requestor_id` and `request_id`. Adaptor members are tracked under SVC-9.

hgraph: done

- `services.h` gives each client a `requestor_id` and each request a `request_id`, keeps a key that one client leaves as another joins, and drops an outcome for a key no longer outstanding.
- A nullable struct can hold a required request key or either ID (TYPE-9, TYPE-14, #2854).

hgl-rust: partial

- The hand-wired book coalesces joins and leaves of i64 keys. Request tracking and generation remain.

## CSVC-7

analyser: done

- Binds `response<Req, Resp>` with fields `request: Req` and `outcome: result<Resp, error>`. Request calls are tracked under SVC-7.

hgraph: done

- `services.h` delivers each reply or time-out, field by field, at most one in a cycle to a call. A request that is an atomic struct is one endpoint of the `response` (#2593).

## CSVC-8

hgraph: done

- Runs an adaptor that calls no channel, and a channel that an HGL adaptor serves, alike in simulation and in real time.

## CSVC-9

hgraph: partial

- Instantiates a target native adaptor once per served channel instance with direction-specific entry and offer hooks.
- The runtime library's part: one adaptor for each instance, its input entry and its offers.
- `hgl prepare` writes the provider's header, and `emit/channels.rs` what serves an instance with it. A value of a struct or an enum is made anew where it crosses.
- An offer is a delta of the result type, made the program's before it is queued. A closed channel makes nothing of one.
- Item 9: an offer may come with a token (`connector.h`), let go with no lock held once the cycle that took the arrival has ended for every instance, as the call returns where the offer is no arrival, and by the run's stop at the latest. Those let go together go in the order of their offers, which core does not say (#2831).
- Left: item 7 for a generic native adaptor (#3145).

## CSVC-10

hgraph: done

- A native adaptor without `max_pending` defaults to a bound of `10_000` pending arrivals.
- The runtime library's default.
- `emit/channels.rs` writes what uses it.

## CSVC-11

hgraph: partial

- A `conflate` channel call holds at most one pending arrival as each cycle begins, merging newer arrivals.
- `arrivals.h` merges offers to a native adaptor's channel as they arrive. Mergeable offers produce at most two deltas for removals and updates, published in one evaluation (END-5). Sets and dictionaries publish the net change alone (CSVC-3, item 3). See the remaining list and structured dictionary cases below.
- Consecutive size-only drops from an unknown list size share one step with a saturating count (TYPE-16e.3). Other drops from an unknown size stay separate. An offer also stays separate when a list cannot take it (TYPE-16f), or when it removes a part of a nullable struct or tuple that may hold a value (TYPE-16i). A valid nullable delta that sets no part leaves a preceding null in place (TIME-7).
- A struct field or tuple position removal stays separate from updates when the offers do not establish whether its growing list had a value. A list offer removing a position whose type can retain a growing list's size stays in its own publication step, so the removal sees the value left by preceding offers. Consecutive valid removal-only offers share a step that removes their combined set of positions. Identical consecutive removals also share a step through struct fields, tuple positions and dictionary entries (TYPE-16h.6).
- A delta removing an unknown struct field or an out-of-range tuple position stays separate so publication reports the removal error, including inside nullable composites (TYPE-16i.4–5).
- A batch of partial updates to a nullable struct, including a nested nullable field, can keep its first update as a separate publication to check that a payload exists. The first updates that check independent nested fields can share that publication, and later updates and nulls can merge into one delta (TYPE-16, #3227).
- `emit/channels.rs` writes what uses it for a native adaptor.
- Of a channel that an HGL adaptor serves: merges deltas of every result type, and keeps what is assigned while a candidate waits beside it. Where every call is a `conflate`, it merges the arrivals of the earlier cycles as they arrive, by `arrivals.h`, and holds one made in the cycle beside them: of a scalar or an atomic the last alone, and of a structured type what the deltas come to. A delta that stays separate above does here too, and is held until the call takes it.
- Left: the net change alone of a list, and of a dictionary whose entries are structs, tuples or lists (#2026).
- Left: a partial update to a nullable struct that has no value fails, but not where a later offer in the same batch removes the key, position or field that holds it. The removal alone is then published (#4117).

## CSVC-12

hgraph: done

- `service_channels.h`: an arrival is pending from the end of the cycle it is made in, unbounded, and a cycle one smallest step later is scheduled while the call is live and one is pending.

## CSVC-13

hgraph: done

- Delivers each status setting in order, one per cycle, waking real-time runs on native adaptor settings.
- The runtime library's part: one setting in a cycle, its wake, and a reset.
- `emit/channels.rs` writes what uses it for a native adaptor.
- Of a channel that an HGL adaptor serves: each setting in the next cycle, and no reset.

## CSVC-14

hgraph: done

- `services.h` counts both ids over the run, whatever the interface and instance. Two equal calls are two clients, and a child built again is a new one.

## CSVC-15

hgraph: done

- The entry leaves `requests` one smallest step after its response is taken (`services.h`).

## CSVC-16

hgraph: done

- `services.h` gives a timed-out request an `error` with the code `request.timeout`.

## CSVC-17

hgraph: done

- `services.h` delivers the responses that wait for a call one in a cycle, in the order their requests were sent.

## CSVC-18

hgraph: done

- Calls native adaptor `start` after graph start and `stop` before node stop on teardown.
- The runtime library calls both, around the nodes of the run's graph.
- `emit/channels.rs` writes what uses it.

## CSVC-19

hgraph: partial

- A non-live channel call in an unselected branch takes and sends nothing in that cycle.
- The runtime library's part: a call is live while its child is, whether or not its result is read.
- `emit/channels.rs` writes what uses it for a native adaptor.
- Of a channel that an HGL adaptor serves: what a call that is not live leaves pending, sends and takes.

## CSVC-20

hgraph: partial

- A native adaptor's queue collapses deltas as it fills; no take merges. The whole-value test is of a send only.
- CSVC-20.7: `emit/provider/adaptors.rs` and `emit/channels.rs` pass a delta value in either direction with its own change shape, including a dictionary of window samples. The provider still excludes tuple deltas and generic structs.
- The whole-value test of a send.
- The runtime library's queue (`arrivals.h`): an accepted delta of a dictionary, a struct, a set or a list joins the last pending arrival where they name no part in common and no cycle under way fixes it, an offer that waited for room as it is let in. At the bound none is accepted.
- `emit/channels.rs` writes what uses it for a native adaptor, and gives the queue the form of the result, by which it joins.
- Of a channel that an HGL adaptor serves: an arrival is the delta of its tick, and is joined with no other. An argument is sent where it is readable whole.

## CSVC-21

hgraph: planned

- Leaves status management to the native adaptor without run-generated status changes.

## CSVC-22

hgraph: done

- Publishes `not_connected` at graph start for a native-served channel instance.
- The runtime library's part.
- `emit/channels.rs` writes what uses it.

## CSVC-23

analyser: done

- Resolves `convert<str>` for both IDs. Neither has ordering, arithmetic or conversion to the other.

hgraph: done

- `services.h` gives both ids equality, a hash and a text.
- A connection of an id is hgraph's `TS` of it, and a struct holds one as a field, a request's key among them (#2832, TYPE-9).

## CSVC-24

hgraph: done

- `keys` and `requests` are valid and empty in the first cycle (`services.h`).

hgl-rust: partial

- The hand-wired keys input starts valid even without clients. Requests and generation remain.

## CSVC-25

hgraph: done

- `services.h` schedules the cycle a time-out is due in, from the time of the request. The entry leaves as that cycle begins, and one due before it would cross a feedback never joins.

## CSVC-26

hgraph: done

- In one cycle, removal of the client wins over a reply, and a reply over a time-out (`services.h`).

## CSVC-27

hgraph: done

- Core's table of responses that wait is a test of `services.h`. A pass that a `capture` ends before the call is reached delays its response by a cycle and loses none.

## CSVC-29

hgraph: done

- `services.h` holds a client's key while its argument is valid.

hgl-rust: partial

- Hand-wired subscriptions release invalid arguments and sample on rejoining. Window samples and generation remain.

## CSVC-30

hgraph: done

- Propagates native adaptor `start`, input-entry and `stop` failures with adaptor and channel context.
- The runtime library's part: the failure names the adaptor, the channel, any supplied path (including `""`) and the phase.
- `emit/channels.rs` writes what uses it.

## CSVC-31

hgraph: done

- Tracks native-served instance open/closed lifetime between `start` and `stop` or `start` failure.
- The runtime library's part.
- `emit/channels.rs` writes what uses it.

## CSVC-32

hgraph: done

- `services.h` publishes each entry once, as it joins.

## CSVC-33

hgraph: partial

- Retains a separate last-sent connection per instance of a channel with a parameter.
- The runtime library's part: a send is given where publishing it over the last one given is a tick. A scalar and an atomic are given each time, equal or not, and the last is kept only for a type that may not tick.
- `emit/channels.rs` writes what uses it for a native adaptor.
- Of a channel that an HGL adaptor serves: one connection of what is sent, which a value that changes nothing does not tick.

## CSVC-34

hgraph: done

- Bounds pending status changes by `max_status_pending` (default 100) and stops on overflow.
- The runtime library's part, with its default.
- `emit/channels.rs` writes what uses it.

## CSVC-35

hgraph: done

- A request is answered as its response is taken, and its time-out is then no cycle (`services.h`).

## CSVC-36

hgraph: done

- Removing a client cancels every outstanding request of it, one due in that cycle included, and drops the responses that wait (`services.h`, core's tables).

## CSVC-38

hgraph: done

- `service_channels.h`: delivers a setting one smallest step after it is made.

## CSVC-39

hgraph: partial

- Drops offers and HGL assignments to an instance named by no channel call.
- The runtime library drops the offers of a native adaptor.
- `emit/channels.rs` writes what uses it for a native adaptor.
- What an HGL adaptor assigns to such an instance makes no arrival.
- An instance whose call an ordinary value leaves out, of the root graph or of a child, drops them too, whatever serves it.

## CSVC-40

hgraph: done

- Two terminal `failed`s, the guard's and a native adaptor's own: a terminal `failed` discards queued settings, drops sends while closed, keeps prior arrivals pending, and starts a later reset with an empty status queue.
- A native adaptor's own terminal `failed` and the one of `CSVC-34`, in the runtime library.
- `emit/channels.rs` writes what uses it.

## CSVC-42

hgraph: done

- Specifies when `stop` and a reset's `start` run around a terminal `failed` and how cycle-of-reset sends and `CSVC-33` connections behave.
- The runtime library's part: `stop` and a reset's `start` run as the cycle ends.
- `emit/channels.rs` writes what uses it.

## CSVC-43

hgraph: done

- Assigns each `publish` client a `requestor_id` (`CSVC-14`, `CSVC-23`) and holds no queue, bound or drop for published values; undelivered feedback values at run end are dropped.

## CSVC-44

hgraph: done

- Gives an adaptor serving a `publish` a `dict<requestor_id, T>` valid and empty at graph start, whose entries tick with their clients' arguments. A join samples each window in the argument (TYPE-11).

## CSVC-45

hgraph: done

- Gives a `publish` client an entry while its argument is valid: joining with what it holds (including on build if already valid), leaving on invalidation or removal, and keeping its `requestor_id` if it rejoins.

## CSVC-46

hgraph: done

- Delivers joins, ticks and removals of a `publish`'s dictionary in the same cycle, or one cycle later across a feedback (`CSVC-5`) with no merging, dropping deltas past run end; a `rolling_window` crosses as `CSVC-5` item 6 says. Feedback visits changed clients, including silent dictionary key changes (SET-1), and samples all clients on rebind.

## CSVC-47

hgraph: done

- Emits only the removal, never a tick, when an entry of a `publish`'s dictionary leaves in a cycle.

## FILT-1

hgraph: done

- Writes `ok_value`, `err_value` and `not_null`. Core writes them in HGL; the target has no code of its own for them. Core's `tests/core_conformance/value_filters.hgl` checks what they publish.

## FILT-2

hgraph: done

- A drop leaves the node's output as it is, with no tick.

## FILT-3

hgraph: done

- The output is invalidated in the cycle its input loses its value.

## FILT-4

hgraph: done

- `ok_value` and `err_value` publish each value whole: an equal scalar ticks and an equal set does not.

## FILT-5

hgraph: partial

- `not_null` of a scalar `T?` and of a `Quote?` passes on each value.
- Left: a part of a struct published to a null `Quote?`, whose other fields read as zero (TYPE-14, #1605), and a `set<T>?`, a `dict<K, V>?` and a `list<T>?`, which the target does not write yet (#2587). Core's cases of these wait in hgl_core#785.

## FILT-6

analyser: partial

- `ok_value` of a plain T rejects (`type.mismatch`).
- `not_null` of a `signal` rejects at the call, as it has no delta (`delta.unsupported_shape`, GEN-7).
- Left: `not_null` of a `rolling_window` or of an `atomic<T>` that holds no null is accepted (#2599).

hgraph: partial

- Writes `ok_value` of a `result<i64?, error>`, `err_value` of a result whose error is an enum, and `not_null` of a plain T and of a `result<T, error>` where a T is expected.
- Writes `not_null` of an `atomic<T?>` for a composite T, and of a result with no T expected, preserving failures (GEN-2b, `inferred_result_keeps_failures`, #4889).
- Left: `not_null` of a `result<i64?, error>` where an `i64` is expected (#2157).
