## TYPE-8

analyser: partial

- Equality in an `expect` line and native value constraints distinguishes boxed integers from boxed floats, including generic values. A required generic `any` retains a nullable payload’s type even when it holds null. At an `any?` parameter a null optional argument leaves the box absent (FN-20, NATIVE-2, #4477).
- A box widens no further to a concrete value (EXPR-5). A place expecting
  `any` reads `any?` with `NullRead`, including the result of an `if` with
  no `else` (CTRL-10, ERR-12). A different nullable such as `i64?` widens
  whole to `any` (GEN-5k). A written `null` needs a nullable place (TYPE-14).
- A box has a known type for iteration, result tests and error propagation
  (CTRL-12, ERR-3, ERR-5). Constant arguments cannot narrow a box. Reading
  an absent `any?` into a required box fails at the constant declaration,
  default or generic argument that reads it (UNIT-13, UNIT-8, GEN-8).
  Constant arithmetic and ordering cannot use a box's numeric payload.
  Constant equality distinguishes absence from a boxed typed null and
  compares contained types, as do duplicate key checks (EXPR-9). A box that
  a value function computes keeps its contained type through parameters,
  `let`s and results. A choice of boxes with different contained types that
  waits for an instance has no known comparison (GEN-8).
  An arm that always fails contributes no contained type. Only an instance
  that selects it reports the failure (CTRL-10, GEN-7l, ERR-9).
  List and tuple entries retain their boxes across projection. Dictionary
  lookups keep the fitted key, including its boxed type (EXPR-7).
  Generic constant arguments include the contained type in instance
  identity and reconstruct that type when read (GEN-5k, GEN-8).
  Lifting a present box to `any?` and reading it back preserves its
  instance identity, including when the box holds a nullable value.
  A call's field or entry keeps its declared nullability and box type
  through list and tuple conversions. Only a lift from a nullable source can yield
  an absent box (TYPE-14).
  Deferred comparisons keep each operand's required or optional read,
  including a call's fields and entries. Forwarding an absent optional
  box through a required parameter still raises `value.null` when read,
  even after forwarding to another optional parameter (ERR-12).
  Generic boxing waits for atomic and delta types to settle (GEN-7).
- A box is no `switch` selector, also where only an instance gives the
  selector its type and a `default` leaves no value out (CTRL-12, GEN-7).
  `delta<any>` is `any` and has no constructor (TYPE-16d). A box is refused
  where a concrete configuration, a packed `bool` or a bound of a run is
  expected (EXPR-5, RUN-6, #2082).
- Left: typing of `any` (`any? == any?`, `any? == any`,
  `list<any> == list<any>`, rejecting
  `any == null` and non-callable operations), and empty-box syntax and
  semantics (no spec form yet).

hgraph: partial

- Value-code `any` maps to `hglrt::any` (deep-copied owned value with its exact
  contained HGL type; signed C++ integer literals normalize to `i64`;
  `std::vector<bool>` bit proxies normalize to `bool`; equality across
  contained types is false; empty and populated boxes remain distinct; `any`
  excludes `null`, `std::optional` and `any` from its converting constructor
  so `any?` keeps `null`, empty and populated distinct) and `any?` maps to
  `std::optional<hglrt::any>`.
- Value-code `==` and `!=` where an operand is `any` (and neither is `null` or
  nullable) evaluate operands in source order (EXPR-2) and box the non-`any`
  operand as `hglrt::any`. `may_fail` treats non-empty set/dictionary literals
  whose keys may hold `any` as fallible so `key.unstable` preserves EXPR-2
  order.
- A whole nullable boxed as `any` keeps its exact nullable type. At an
  `any?` place a nullable widens its payload and preserves absence, including
  a recursive field. A value can publish as `delta<any?>` or
  `delta<any?>?` in one conversion (TYPE-14, TYPE-16g.3).
- A recursive nullable has the same representation in a box and in an
  atomic delta's `value` (TYPE-6, TYPE-16). An inherited named nullable
  constant keeps its type when boxed. A required `any` cannot inherit a
  literal `null` (GEN-6g, UNIT-8). Tests include `audit.boxed_places`.
- `key_hash` rejects an `any` holding `f64` (statically, including through
  cyclic `recursive` payloads, or dynamically) as a set element or dictionary
  key with `key.unstable` (TYPE-1). Missing equality or hash capabilities
  inside `any` (checked recursively across container and struct parts) fail
  only when the operation is requested instead of failing to compile.
  Equality of sets, dictionaries and their deltas requires hashable keys.
- Boxed struct text checks the values it renders across recursive fields
  (TYPE-3, TYPE-6). A generic argument used only in the name needs its
  type name alone. A struct or delta that names `result<T, E>` uses fallback
  text if either argument lacks a name. Tuples, collections, nullables and
  results check only the values they render, so a C++ void success prints
  as `ok()` both alone and inside a tuple (ERR-2).
- `any::get_if<T>` strips top-level cv-qualifiers before matching and casting.
- `value_form<type_value>` supplies `Type`'s name, hash and text (TYPE-18) so
  boxed `Type` values work with `any::text()`.
- `by_value` excludes `any`; `configuration::direct` excludes `any`;
  `nodes::holds_f64` treats `any` as potentially holding `f64`.
- Boxing refuses a value when its type or a part selects a program's
  `eq_` or `compare_`, or equality selection fails. This includes collection
  keys, concrete descendants of an abstract struct, hoisted branch results
  and configuration arguments. Each test, application, project declaration
  and explicit instantiation checks boxes with the concrete leaves in its
  own body and the selected definitions it reaches. An imported instance
  uses the requesting application’s visible types and equality candidates
  (GEN-8, UNIT-14). Private leaf types, arguments and applications count
  only where visible. Distinct applications
  of the same abstract parent are expanded along a path until a type repeats
  or the compiler refuses excessive growth (GEN-13d, OPS-2, TST-1, UNIT-14,
  #2083, #4393).
- An ordered fold captures a box as configuration (FN-14, RED-5), and an
  entry's `any` boxes a `run_config` field whole (RUN-6). An eval or an
  application that needs a temporal box is refused by its type's name (#2082).
  Tests include `audit.boxed_captures`.
- Left: dispatch to custom `eq_` inside boxed values, `format` of `any`, and temporal
  `any` / `any?` / `atomic<any>` / `rolling_window<any>` / keyed `any`.
