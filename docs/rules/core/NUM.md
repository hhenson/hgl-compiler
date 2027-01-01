## NUM-1

analyser: done

- The constant reader folds floating `//` and `%` with zero divisors and nonfinite operands (NUM-12).
- In a generic argument, an `if` of `i64`s beside an `f64` keeps its type where an arm is a field or an entry (GEN-8c, #5324, `constant_parts`).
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

analyser: partial

- Folds mixed `+`, `-`, `*` and `/` in either order with one rounding to nearest, ties to even (hgl_core#991). Mixed `//` and `%` still convert the integer first.
- Keeps grouped integer literals and integer-valued `if` arms exact beside an `f64`, including one supplied at specialization (EXPR-1, CTRL-10, GEN-5h). A symbolic choice retains the context of both arms until specialization (GEN-7).
- Reads an operation inside another with no type asked of it, for `+`, `-`, `*`, `//` and `%`: in `(1 - 2) * 0.5` the literals stay `i64`, and `(1 // 0) * 0.5` fails (GEN-5h, UNIT-13, `constant_values`).
- Preserves intermediate types in compound arms and branch locals. For two durations, `//` gives the sibling literal an `i64` context and `/` gives it an `f64` context (OPS-1, CTRL-10).

hgraph: done

- Mixed `+`, `-`, `*` and `/` round the result alone, including subnormal quotients.

- Uses checked signed arithmetic and the runtime's exact mixed comparison. Floating
  payloads use the SDK binary64 type.

hgl-rust: partial

- Written scalar nodes use checked `i64` addition, subtraction, multiplication
  and negation. Release cases check overflow and the operator’s location.
  Mixed `+`, `-`, `*` and `/` share the analyser’s single rounding in `hgl_value_rules`.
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
