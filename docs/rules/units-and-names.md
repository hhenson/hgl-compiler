# Units and names

`units-and-names.md`

## UNIT-1

parser: done

- One `module` line, with an optional `part`, opens a file

analyser: done

- Assembles a module's files with one scope, at most one unnamed file and unique part names. A file whose header path lacks an identifier between dots or after the last dot joins no module.

hgraph: done

- A module shares headers across its files. Part and chunk suffixes distinguish translation units without changing declaration or test identity. Role-prefixed stems preserve case distinctions on a case-insensitive filesystem.

## UNIT-2

analyser: done

- The analyser indexes imports per file and keeps written order for diagnostics. Test `selective_imports_keep_their_first_binding_and_written_order`.
- Imports precede declarations, including a test context or named test, and bind in their file. They and `alias::name` reach public declarations only. A loop domain such as `arg_keys::rows()` uses the same qualified lookup (CTRL-12, GEN-17).

hgraph: done

- An import uses the same encoded header name as its module, including when the importing module's path ends in `.types`.

## UNIT-3

analyser: partial

- A dispatch or mesh is private unless exported and imports as a graph function (GEN-39a, MESH-1).
- Functions, types, constants and operators are private unless exported. A candidate is reached through its operator (GEN-4). Private imports and import cycles reject.
- A source import can use a private type reached through an exported signature without importing that type by name.
- Left: carrying the reachable types and defining metadata in a compiled module interface (#132).

## UNIT-4

analyser: done

- Module-qualified nominal identity; an alias adds none

## UNIT-5

analyser: done

- Duplicate functions of one role, parameters, parts and locals rejected
- Repeated names in a written function type report `name.duplicate` at each repeat (FN-17).

## UNIT-6

analyser: done

- Forward reference to declarations; locals visible after declaration; test-only declarations kept out of production

## UNIT-7

analyser: done

- Generic value, parameter and field defaults resolve in the enclosing scope. A reference to a formal parameter of the callable or an instance field of the struct, written by it or inherited from a parent, reports `default.formal_argument` before outer lookup. Its own block bindings stay in scope during specialization.
- A default after a type closed by a glued `>=` (LEX-17 recovery) keeps its boundary: it resolves, orders (UNIT-8) and counts as a default as after `> =`.
- An imported default retains its defining module's private bindings, even where the caller binds the same name.
- A plain GEN-18 law-predicate default may name its sole operand, a formal function parameter, to read its declared metadata. Calls with braced configuration use the ordinary default scope.

## UNIT-8

analyser: partial

- A default with an incompatible outer type, such as a struct or scalar for a list, rejects at the declaration even when the element type or length is generic. For bracketed defaults, a nonempty dictionary needs pairs and a set needs values. Empty brackets can supply either (UNIT-8, EXPR-9).
- Any parameter but a pack may have a default; a pack's is rejected under FN-8
- A parameter that may be omitted follows every one that may not within the parentheses. Configuration parameters in braces can stand in any order. A value function's call may omit a parameter written `T?`.
- Operator candidate admission uses the declared type for implicit null defaults. A bare `T` bound to a nullable type still requires an argument when no applicable default exists (GEN-6f, GEN-6g, #3365).
- A default is read as a value of its parameter's type (`type.mismatch`) and kept for the stages after, `Module::defaults`
- A `null` default of a parameter whose type is written with no `?`, `value: T = null` or a window's among them, rejects where it is declared, once (`type.mismatch`, #1294)
- A `null` written for an optional `signal`, or for an omission-only `V?`, takes its place and counts there before leaving the input out (EXPR-2, #1306, #1295). A bare `null` omits a concrete `list<rolling_window<i64, 2>>?` in calls and evals. A generic function's input shape after substitution distinguishes an omitted argument from an ordinary null. For a reflected window, the input type decides omission before the trace takes the arrival type (GEN-17b, TST-5, TYPE-9, TYPE-12, TYPE-14, #3294). The fields of a struct inside the type decide too, and a `null` whose type the caller's instance settles is judged there (#2064). Left: an option only a candidate declares (GEN-6).
- A native `endpoint<T>` parameter's default is held to the borrowed-binding requirement in its cold defining scope (TIME-9, UNIT-7), including for a generic payload. An ordinary literal, null or module constant is `endpoint.argument`.
- A bool generic law default is evaluated from the static function supplied at the call; an explicit bool value overrides it (GEN-18).
- A default on a `ref` parameter is checked against the type after its mode (FN-16).
- The types in an arm of a parameter's default that a test of a type selects are judged for the call that leaves the argument out, at that call. A call that gives it is not held to them (CTRL-16, GEN-3, GEN-10c, #5751). A written type whose size fails in the arm, including in a loop pass over a pack's keys, is read as unknown so no follow-on `type.mismatch` is reported beside the size fault, while an independent mismatch stays visible (ERR-9, #5925).
- Known required-constant failures reject at the parameter or field default (ERR-9). A window default is checked as an arrival and an atomic default as its whole payload (TYPE-9, TYPE-11).
- Required-constant failures in parameter and field defaults use `constant.failure` (ERR-9).
- A default that generic arguments decide is judged where it is left out, with the arguments of that call or construction in place: a field's for its type and its value, a parameter's too. It is reported there, a `constant.failure` at the default. One that is given is not evaluated, so nothing is asked of it or of the calls it would make (TYPE-5). A fault the declaration has, or that no argument of an enclosing generic decides, is told once, where it is written (ERR-9, GEN-7a). Defaults whose instances never end are `generic.instance_limit` (GEN-13). Left: the value of a parameter's default that also makes a call its function's `requires` answers (GEN-16).
- Omitted parameter defaults are checked against the concrete parameter type after generic selection, including in a call made by a generic body. Each omission resolves the operator requirements of helpers called in that default, including omissions in `expect` conditions (GEN-7r, FN-20). A named callback checks configuration defaults only after final selection. A provisional candidate may gain or lose a default. An inherited default uses the fitted public arguments, including defaulted values (GEN-6g, GEN-7e, FN-17, FN-18). An ordinary parameter's instance-only type mismatch points at its making call, identifies the concrete instances along the way, and keeps the ill-fitting default as a related location (GEN-7).
- A named callback's omitted configuration makes the calls in its default with the callback's generic arguments. If a helper constructs an unknown enum member, the callback reference reports `member.unknown` (FN-17, FN-18, GEN-7l, TYPE-7, #2465, `generic_defaults::a_named_callback_makes_the_calls_of_its_configuration_default`).
- An omitted default with a pack-key guard checks the selected arm using the call's concrete keys (CTRL-16). A standalone pack-key loop in the default is reread with those keys too, composing no passes for an empty pack and one per supplied key otherwise (GEN-7, GEN-17). Cycle checks still read dependencies in both written arms.
- An aggregate literal default is reread against that concrete context, so its list and tuple elements take their expected types, including under a nullable. A named constant retains its already established type (EXPR-5). Generic field defaults use the applied field type through the same existing contextual read.
- A field or parameter default that needs itself through omitted arguments reports `default.cycle` at its expression, also where a module constant reads it (#2799, `constants.rs`). This includes a switch label in a field default whose configured implementation constructs the same struct with that field omitted (CTRL-6, TYPE-5). Its dependency path follows checked calls, the `expect` conditions a call checks (FN-20), directly invoked anonymous functions, concrete forwarded packs and the static callables those bodies or conditions invoke (FN-17) (`cycles.rs`, `cycles/callbacks.rs`, tested in `expectations.rs` and `default_callbacks.rs`). One that a test declares and that needs itself only through a test's candidate is reported too, and a module's reaches none (TST-26); whether a body invokes a function it is given is then read with the tests' candidates, with each test root bounded per declaration by `Program::most_instances` so unrelated test defaults do not hide a cycle (TST-1, FN-17, GEN-13, `cycles/tests_view.rs`, #6063).
- A call also reads an omitted parameter default inherited from its operator. A generic value default contributes its own calls only when selected, including by a callback reference (GEN-2d, GEN-6, FN-17, #2334). One that a test declares does with the candidates of tests (TST-1, TST-26, #5324, `parameter_defaults`). An omitted default that calls a required operation depends on the answer for that call. An inherited default uses the operator’s bindings (GEN-16).
- The default and constant dependency checks follow the written branches (UNIT-13).
- A directly invoked anonymous function's checked body counts where the call is reached, in a default, a body or a constant, including a branch that never runs. A body kept by a speculative reading is discarded with that reading, so it supplies no cycle evidence of its own. A default or body re-read for a pack-key guard does not yet (hgl-compiler#1181).

lowering: done

- Gives an omitted ordinary parameter its default, or null where it has none and is nullable; an omitted temporal input its non-null default as a constant connection, and a null or `signal` one a connection that never ticks; whether a default that only evaluates to null does so too, as it does where the type is written `T?` and not for an `atomic<V?>` (#2919); and the declaration slot that owns a fixed input's default (`hgl_lower::wire::calls`, `instances`).
- When lowering reads a generic declaration, `call_inputs::left_out` fits aggregate defaults to the selected input type (EXPR-5). A nullable candidate that refuses its operator's default keeps its own null (GEN-6g). A sequenced eval holds the fitted default (EXPR-2, #3175).
- A value call lists the defaults of what it leaves out after the arguments written, by parameter, each lowered in a scope of its own (UNIT-7, `code::Source`, #3713). Tested in `node_calls`.
- A `null` written for a temporal parameter of a `V?` whose V is no ordinary value, a window or an atomic, leaves the argument out (TYPE-14, #1559). When an instance settles that mark, the same default applies as for an absent argument. Tests in `omitted`.

hgraph: partial

- An omitted temporal argument of a type written `T?` whose default is null once evaluated, a function's result among them, binds an input that is never valid, as a literal `null` default does (`hglrt::left_out`). An `atomic<V?>` publishes that null, and an `atomic<V>?` any other default as its `atomic<V>` (`demo.made_of_connections.hgl`, #2919).
- Binds omitted defaults or null after explicit arguments. A literal null default is held as the selected nullable parameter type, including when its declaration names a generic. A graph call wires an omitted non-null temporal default as a constant and supplies a never-valid connection when an optional temporal input is omitted.
- An optional window or atomic input has its type's own form (TYPE-14), and is never valid where it is left out. A trace gives it as it gives the type without the `?` (TST-5).
- A callable default, including an inherited operator configuration default, can run a block in its own lexical scope.
- An omitted ordinary default that names the callee's generic parameters, by a generic call such as `helper<T>()`, a generic value or a type, also inside an anonymous function it calls, is written for each instance with the call's generic arguments in place, including a default reached through another default (GEN-2).
- Field defaults with statement blocks use their own cold scope. An omitted generic field default uses the field's applied type and the arguments of the struct that declares the default (TYPE-5).
- Left: recursively omitted defaults and defaults whose emitted evaluation needs failure-handling statements are reported.

## UNIT-9

analyser: done

- Inherited defaults are not compared (owner ruling q-cedb9211, whose text hgl_spec#496 pins). The declarations must agree on the field's name and type, which TYPE-4 checks as `field.conflict`; differing defaults are accepted.
- The default a construction that omits the field takes is the last one given, reading the struct's parents in the order of its list and then its own body. A parent gives the default it itself constructs with, with the arguments the struct gives it (GEN-2); the struct's own `x: T = v` or `x = v` gives one.
- A parent with no default for the field, and a declaration that writes none, give none and remove none (TYPE-5). A field reached by two paths is one field, keeps the first path's slot for layout and checks (CTRL-12/15, TYPE-4), and takes the later parent's default.
- Tested in `crates/hgl_analyser/tests/analyser/declared.rs`, both parent orders among them, including the applied value of a generic parent's default. The cases run on hgraph in `crates/hgl_cli/tests/hgraph/fixtures/full/generics/demo.inherited_defaults.hgl`.

## UNIT-10

analyser: partial

- Names resolve to their nearest binding. Signature types see generic parameters and the enclosing scope. An unbound name is `name.unknown`. A lexical binding that hides an import alias is reported at a qualified use as `alias.unknown`.
- Clock properties resolve on the capability. Unbound `types` in an `each` or `any` view call and unbound `schemas` in a runtime call are checked as language forms (GEN-10). Bare uses of either name require a binding.
- A bare `arg_keys` call in a statement loop domain uses ordinary lookup, including through parentheses around the domain. An import alias reports `alias.unqualified` (UNIT-2). An absent name selects the pack-key form even before a later local named `arg_keys` (LEX-10, GEN-17b).
- An unqualified `scheduled()` keeps its wake selector meaning (TIME-9). Bare `scheduled` needs a value binding.
- A function named `scheduled` reports `name.reserved` at the declaration. Reserving the name for other declaration kinds remains proposed (`UNIT-15`).
- Functions and operators named `type` report `name.reserved` at the declaration. Constants, structs, enums and members may use the name (TYPE-18).

## UNIT-11

analyser: done

- When the program has the module `core`, a name nothing nearer binds is its public declaration of that name
- `hgl` supplies the pinned core's module to a program whose source roots hold none. An incomplete path such as `module core .` leaves the bundled core available.
- A name neither the program nor core binds is UNIT-10's to reject

hgl-rust: partial

- A core function is emitted only when reached. A rejected core instance blocks
  emission at the user call (#4830). The CLI regression covers `debug_print`
  alongside a supported export (DBG-2, #4130).
- Where core's own source is given, its crate also has its tests that can run and
  the functions they reach (SDOC-9, #5299).
- Left: temporal instances with collection type arguments and `debug_print`.

## UNIT-12

analyser: done

- An `impl fn` naming a dispatch or mesh binds no name of its own (GEN-4a).
- Locals, iteration bindings, parameters and generic parameters can hide a module declaration, a file import or a prelude name for the duration of their scope. Duplicate lexical bindings still report `name.duplicate`.
- A function-typed binding that hides a function or operator reports `name.hides_function` at the binding. Calls use the binding. `@suppress_warning("name.hides_function")` suppresses the warning on its declaration (ERR-10).
- A `let`, `var`, `state`, `cache` or `inject` that hides a module declaration, a file import or a prelude name reports `name.hides_declaration` at the binding, unless `name.hides_function` is its warning. Parameters (including `var` parameters, FN-15), iteration bindings and generic parameters are not warned of. `@suppress_warning("name.hides_declaration")` acknowledges it (ERR-10).
- Lexical bindings named `scheduled`, `modified` or `valid` reject. ERR-13's contextual names also reject. A function-typed parameter named `type` reports `name.duplicate`.
- A named-test helper cannot take a name selectively imported or used as an import alias in any file of its module (TST-2).
- Members, call labels, option names at a call and pack keys introduce no lexical binding.

lowering: partial

- Choice lowering puts an ordinary switch's case bindings used afterwards in
  the surrounding block, including those read through a later anonymous capture
  (CTRL-6, FN-14, #3444).
- An ordinary `switch` can bind a local read by a comprehension entry tail. Passing a case binding out of a temporal child graph remains unsupported (`CASE_BINDING`, CTRL-15, EXPR-17, #1042).
- Left: value code keeps the typed tree for the targets to write.

## UNIT-13

lowering: partial

- Hook values identify a named constant by its module and declaration (#3556).
- A constant that is computed is a function of no parameter, for a target that reads no typed tree (`Lowered::constants`, #4683).
- Left: the hgraph target still reads the typed initializer. The target supplies storage and evaluates it on first use.

parser: done

- `constant_decl`: `const name: T = expression`, with `export` before it
- `const` before a name begins a constant, and before `fn` a function
- After a missing value, recovery keeps a following named `fn` or `const fn` declaration intact
- The type and the value are both written, the value on the declaration's line

analyser: partial

- A struct constant named in a written type is its fields, as it is at a call and as a default: `W<C>` is the type `mk<C>()` gives for `-> W<s>`, and `W<S(a: 1, b: 2.0)>` (TYPE-3, GEN-13, #5275, `constant_comparisons`). So it is where another argument gives the parameter its struct type: the `C` of `W<S, C>` for `<T, const s: T>`, and of a field `W<T, C>` once `T` is known. So it is below another type: for a parameter `S?`, a constant declared `S?`, a field and its default, an atomic field that can be null, and an entry of a list, a tuple, a set or a dictionary (TYPE-9, TYPE-14, #5962). Total materialization per argument is bounded by the step limit. One whose fields are not all known, or whose argument exceeds that bound, stays held by its name; one whose fields are known within that bound is an internal error in the hgraph writer, which asks the analyser’s record of them (`Program::read_struct_constants`). Two entries of a set or two keys of a dictionary that become one constant when their names are folded preserve both entry origins and report `set.duplicate_member` or `dict.duplicate_key` (EXPR-9, #5962). Left: a name given to an `any` field keeps its name (#5985).
- A constant with a child struct in the place of its abstract parent keeps its other parts known, and the value keeps the child's type (TYPE-3, #5275).
- A field label in a folded struct argument reads no constant, including in nested braces. A constant holding a struct keeps its declaration reference, including through boxes and collections. A dynamic enum lookup by name can read the member numbers (TYPE-5, TYPE-7, `constant_values`, `constants`).
- For an `expect` at a call, the constant reader runs value functions that loop over sets and dictionaries with whole keys (FN-20, CTRL-12, tested in `expected_calls.rs`).
- A constant has one value in a program. No application declares a candidate (UNIT-14), and a test that declares one reads the module's constant, an entry of it and a field of it with the module's own (TST-1, #5575, `application_candidates`). The constant reader follows a single selectable value implementation under the same limits as a value function. It reads an inherited parameter default in the operator's scope before using implicit null (GEN-5, GEN-6g).
- A constant has the type it is written with, an ordinary value type, and its expression is read as a value of it with no parameter in scope
- It is read by its name wherever a value is, and is a constant expression (FN-1) and a compile-time constant (GEN-8); in a `requires` compared with a generic value parameter, `N == C`, `C == N`, `N in {C, 5}`, it is that value (a `const` option named there rejects, #2255) and no type is read there (beside a type parameter, `T == C`, it is still `type.not_a_type`)
- Where its value is needed, a size, a generic value argument, a `requires` operand, a default, a `switch` label, a delta's key, a tuple's index, an enum's number, it is followed to it by the one reader (`constant`), through the constants it names, in its expression and its type, each worked out once as a value of its own type: an `i64` constant is no `f64` (EXPR-5)
- A field of one and an entry at a constant index or key of one, `settings.width`, `XS[0]`, `D["a"]`, is worked out from what its declaration writes: a constructor's argument or the field's default, or the entry a list, a tuple or a dictionary has there (FN-1, EXPR-7, TYPE-5). One of a generic value parameter is worked out where the parameter is given a value
- A default that names its struct's generic value parameter has the value the constructor, or the type of its place, gives that (GEN-2), and an inherited one is the last parent's (UNIT-9). An index whose evaluation fails, `XS[XS[9]]`, fails the read (ERR-9). A chain of names or of defaults is followed however long it is (#2514)
- Every operand of a part read, of a slice, written in brackets or as core's `slice`, and of core's `len` is evaluated, in the body of a function that it calls too, so one that fails is `constant.failure` where the read itself is not worked out: `[1 // 0, 7][-1]`, `P(a: 1 // 0, b: 7).b`, `(1 // 0, 7)[1:]` and `len([1, 1 // 0])` (ERR-9, EXPR-2, `constant_values`). Left: in an operation outside such a read, an operand after one that is not worked out, `len([7]) + 1 // 0`, is not judged; nor is an `if` that is not decided here, or whose arm has statements, given to a field whose type a generic parameter leaves open beside an `f64`, `tuple<T, f64>`; nor is a failure told that takes more than half the call limit to reach, in a field of the type `T` beside another that may make `T` an `f64`, since it is judged as both types
- Left: a part whose type is not told by the written types on the way to it, such as a list of structs taken whole, is no constant in place
- A part behind an `atomic<...>` field, entry or position is the value written for it (TYPE-9, #5324, `constant_parts`)
- A complete constructor with an `atomic<S>` or `atomic<S>?` field is a constant, and the field has the value written for it: `Held<Whole(p: C)>` (TYPE-9, TYPE-14, #5962, `constant_comparisons`). Left: one with a field that is a collection of atomics
- `==` of two struct constants in a type is worked out from their fields, and by the program's `compare_` where it declares one: `F<(A == B)>`, also within another operation or a list. It is so wherever the type is written: a declaration, a body, or a generic argument of a call, an `instantiate`, a `bind` or a `serves` (OPS-2, GEN-3, GEN-8, #5324, #5543, #5642, `constant_identity`)
- An `if` whose guard compares two struct constants has its value in a generic argument of a call, by their fields or by the program's `compare_` (GEN-8c, CTRL-10, OPS-12, #5922, `constant_parts`)
- Left: such an `if` of another type than `bool` is no compile-time constant (`generic.argument_constant`) in a written type or an `instantiate`, and where the structs hold an abstract struct, an `any` or an optional struct. A module constant declared with one goes by its name. Where a generic parameter is compared, `XS[(if t == C { 0 } else { 1 })]`, the instance has the value
- Left: a collection of atomics read whole from a constant's field is no constant in place
- Left: in a declared type, an equality of constants that may hold an abstract struct, an `any` or a `T?` of a struct is kept as written, and is known beside no other
- One that a value function or an `if` computes has the value that gives, wherever it is read, where the reader follows the function (GEN-8, `constant/computed.rs`, #2414): a size or an instance given it is one given that value, and a failure is `constant.failure` where it is declared. Any other has the value that its typed expression comes to, through a loop, a generic function or one of core's, within the bounds of a read: `Box<D>` with `const D: i64 = len([1, 2, 3, 4])` is `Box<4>` (`typed_constants`, #4749). One past the bounds, and a struct, a box or a `bytes` that a call gives, is held by its name, the same as itself and known beside no other, and a report of two types that differ in it says so. Left: a loop or an inferred generic call written in place, `Box<up_to(4)>`, and a failure that only the typed expression finds
- Two are one where their values are the same, however each is written (`ConstantValue::same`): `1`, `1.0` and `1.00` of an `f64`, `60s` and `1m`, two `datetime`s at one instant; `-0.0` and `0.0` are two, though `-0.0 == 0.0`, and any two NaNs one, `0.0 / 0.0` among them. That sameness is a type's identity (TYPE-3) and a call's instance (GEN-13); an equality the program writes, in a `requires` as elsewhere, is the language's `==` (`ConstantValue::equals`, GEN-3): `Flag<(-0.0 == 0.0)>` is `Flag<true>`
- How one is written is kept beside its value (`Constant::text`) and is never compared. A message shows it, except a constant argument inside a type's text, which a message writes by its canonical value, and by the text where no value is known (TYPE-18, FMT-5, #909)
- A zoned datetime without an offset inside a list keeps the call and dependent operations, including division and string repetition, at run time even in an unused argument, default or local binding (LEX-12, EXPR-2). Each index in a chain contributes its own lookup (EXPR-7). An unselected arm of an `if` contributes none, even when the reader holds the selected result by name (CTRL-10). With an uncomputed argument, default or local, the reader still checks the selected body for later offset lookups and failures, including a required read of a null box at return (UNIT-8, ERR-9, ERR-12).
- Configured `&&` and `||` evaluate both operands. A plain connective can skip a failing right operand (EXPR-6, EXPR-20). Tests: `constant_values`.
- Negative string repetition in either order, checked floor division overflow, division by zero under `.fail` and invalid numeric tolerances fail at the constant declaration (OPS-1, NUM-3, NUM-4, ERR-9).
- One whose evaluation fails, an `i64` out of range, a division of two `i64` by zero, or a read of a constant list outside it or of a constant dictionary at a key it lacks, is `constant.failure` where it is declared ("a failure in evaluating it is a required-constant failure (ERR-9)"), and says nothing more where it is read
- One the reader does not work out, a datetime moved by a duration, is no value a generic value argument is given (`generic.argument_constant`), as the same expression written in place is not
- An expression is read in a loop along a chain of operators, `1 + 1 + ... + 1`, of any length the parser builds a tree for
- A required operation contributes the selected candidate only where the body or a selected default calls it, including through a relay (GEN-16, #2204). A keyed struct literal reads its values and a dictionary also reads its keys (TYPE-5, EXPR-9, #2333). Enum members depend on their written or implicit numbers (TYPE-7, #2334).
- One whose value depends on itself is `constant.cycle`: through another constant, the definition a call selected, an operator's candidate a symbol or a name selected, or a parameter or field default selected for an omitted argument (UNIT-8, TYPE-5). A name in a branch that a test of a type does not select is no dependency (CTRL-16, #3057), including a condition that selects by a field name or pack key (#3166).
- For a constructor given a pack, the constant dependency check follows the defaults of fields the concrete pack and any written arguments leave out (FN-19, TYPE-5).
- Left: evaluating a `const fn` that is generic, native, configured or stated to `requires` or `expect`, or that holds a loop, a `switch` or a `var` (#240), including the failures of these. Source formatting is pending and must preserve constant spellings.

hgraph: partial

- Emits one module constant value and reuses it at its reads.
- A checked statement-block initializer runs in its own cold scope while the constant's one stored value is initialized (EXPR-5). Defensive reports remain for a constant without a typed value or whose emitted evaluation needs failure-handling statements.

hgl-rust: partial

- A constant that is a literal stands where it is read. One that is computed is worked out where it is first read and kept, for every module that reads it (#4683). Indexing a computed list borrows the stored value (EXPR-7, #4830).
- Left: a computed constant in a graph, and one of a type that value code does not hold.

## UNIT-14

parser: partial

- `application_decl`: a file is headed `module name` or `application name`
- `run_statement`: `run` or `eval` where an item starts, with an eval's configuration and call
- `store_statement` reads `inject ...` or a name with a call suffix, including configuration. The parser keeps generic calls, assignments, `let` and `if` in an application for the analyser to reject, including after a malformed item.
- Left to handle with `application.statement` are expressions such as `1 + 2` and `put(store, "a", 1) + 2`. They still report `syntax.expected_token`.

analyser: partial

- An application's file declares no candidate (UNIT-16) and no operator, dispatch or mesh (UNIT-17). A program that had an `impl` in its application file moves it into a module, or passes the difference as a setting of the entry (FN-18, #5575).
- An application `bind` option can read an earlier explicit `inject run_config` (RUN-6).
- An application is a unit of its own, holding what a module holds
- It exports nothing (`application.export`), no `use` names one (`application.import`), and it has one run statement (`application.run_count`), which follows its declarations and stands in no module (`run.position`)
- Between its declarations and its run statement it injects `run_config`, giving its run's configuration defaults, and sets the run's store: `inject global_state`, and then calls of core's `put` on it, read together as the statements of one block are; a value given to `put` may read `run_config` (RUN-6)
- A name used before its application injection is `name.used_before_declaration`. A rejected name in a `put` receives its resolution error once (UNIT-10, ERR-9, #2334).
- `application.statement` covers other capabilities and statements the parser retains, including configured and generic calls, assignments, `let` and `if`. It also covers store statements before a declaration, after the run or in a module.
- Those statements, the defaults among them, and the arguments of the run statement's call are value code: a call of a node, a graph or a source there is `call.role`, the code proposed, an operator selects among all its candidates and a temporal one selected is `call.role` too (GEN-5), and nothing is lifted; the call of the entry is composition (RUN-1)
- The entry arguments can read an earlier `inject run_config` (RUN-6).
- No application changes what a module is, so the modules are read once for all the applications and for the modules' tests (#5575, `application_candidates`). A comparison can meet the types that an application declares, which are its own (OPS-14, `TestCandidateScope`).
- Its path is no other file's. The first file of the path is the unit and each later one is reported (`application.duplicate_path`). As in UNIT-1, an unfinished path claims no prefix.

hgraph: done

- Emits each application's own entry unit, computes its pre-run arguments and store
  actions in written order and links the pieces it reaches.

## UNIT-15

analyser: partial

- An import alias named `scheduled` reports `name.duplicate`.
- Left: the proposed reservation on other declaration kinds.

## UNIT-16

diagnostics: done

- The catalogue lists the proposed `application.implementation`

analyser: done

- A candidate in an application's file, in a test there too, native or not, of an operator, a dispatch or a mesh, reports it at its name, before every other fault of the candidate. The candidate is no part of the program then, so no call selects it. Tests: `application_candidates`.

## UNIT-17

diagnostics: done

- The catalogue lists the proposed `application.operator`

analyser: done

- An operator, a dispatch or a mesh that an application's file declares, in a test there too, reports it at its name. Tests: `application_candidates`.
