# Native boundaries

`native-boundaries.md`

## NATIVE-1

parser: partial

- Reads `export` before a native function's declaration. An export with `impl` or before a contract body is rejected. Native functions and candidates read the same configuration parameter lists as HGL declarations (FN-18).

analyser: partial

- A `native impl fn` or `native impl const fn` is a candidate of the operator it names, with its role
- A native function whose declaration is exported is public
- Native calls are checked against the declared parameter and result types (NATIVE-7).

## NATIVE-2

analyser: partial

- Compares what the rule names, where known, and reports its codes; known duplicates are `name.duplicate`.
- Agreed readings (#517). Public parameter names match, generic parameters by position (GEN-8). Defaults are not compared. The complete written result type, including the error type of `result<T, E>`, carries the admitted failures.
- Parameter and result types keep the same generic type and value positions through renaming, including list sizes (GEN-8).
- Plain conjuncts match in any order and grouping, equalities and inequalities between generic parameters in either order, and finite memberships in any type order (GEN-3, GEN-8).
- Closed equalities use the requirement's constant comparison. Constant operands are evaluated before box conversion; against an `any` constant, a parameter is boxed by its declared type (TYPE-8). Numbers compare exactly, in lists and tuples too; nothing equals NaN (NUM-2, NUM-5, UNIT-13).
- Concrete equalities and singleton memberships settle the parameters of `strip_null`, `atomic` and `delta`. An equality between parameters carries the known type to both (GEN-3, #4477).
- An equality that can bind a value must offer the same value: opposite zeros differ (UNIT-13). Self-equality does not restrict types, `i64`, `bool`, `str` and `duration` (GEN-3c.4). Other domains await comparison.
- Dependent type operands compare by generic position where type identity is known. Repeated deferred conditions can match by written form and resolved references.
- Left: equivalence of differently written deferred conditions and types, including unresolved reflected packs.

## NATIVE-3

parser: done

- Contract body forms: none, `{}`, hook markers

analyser: done

- `start` and `stop` need `when` and are unique; a const implementation has no hook (`native.const_hook`) and no `inject` (`native.const_inject`)
- Native temporal function and candidate implementations retain graph or node phase
  in `Module::phases`, selected by their contract's `when;` marker. Declarations
  without a body and native const implementations have no temporal phase.
- A native graph can inject `global_state`. A node capability in a contract without `when;` reports local `native.inject_without_when`. An outputless implementation injecting `out` reports `inject.out_without_result` (TIME-7).

## NATIVE-4

driver: partial

- `--target` selects the target of every command that writes for one
- `hgl prepare` writes the provider header of each module under the project's `native/<target>/`, and its source once
- `build`, `test` and `run` compile and link the provider of each module the program holds, from its own tree, and write nothing there (LIB-10, LIB-11)
- Left: none is chosen among alternatives, and a provider is one source file (#519)

hgraph: partial

- Selects the bundled C++ runtime bindings by core identity and signature, checking for
  a provider before emitting a native call.
- Writes a deterministic provider header for a module's native value functions of
  scalars, nullables, growing lists, structs and native types, its native types
  (NATIVE-6) and its native adaptors (SVC-30), calls its
  functions as values and lifted (FN-6), and links the providers an executable needs.
- Left: Selection and matching of user native implementation parts, including native
  temporal hooks, remains pending.

## NATIVE-5

analyser: partial

- A native value function's contract injects nothing (`native.const_inject`, NATIVE-3)
- Fixed and packed endpoint parameters borrow hook inputs. An ordinary parameter receives a payload and follows the same read checks as ordinary HGL code (FN-8, TIME-9).

## NATIVE-6

parser: done

- A native type's body of properties, one to a line, each a name and a type

analyser: partial

- A native type's properties are read: each an ordinary value type, no two of one name (`field.duplicate`); `value.property` has the property's type, and a name the type does not declare is `member.unknown`
- The type of a property read in HIR includes the resolved arguments of its declared type, including cold `type(...)` queries (TYPE-18, GEN-13).
- A property stops after its type: a glued `>=` closing it (LEX-17) makes no default, and its binder holds neither a default nor an assignment (#1736).
- Assigning a native property is `binding.immutable`, including through a struct field or list index. A call of a native type's name is `call.not_callable`.
- Left: provider identity and capabilities as a payload or key

lowering: done

- A property of a connection is read by a node of its own, as an error's part is (FN-6), and is no child endpoint.

hgraph: partial

- A native type of a module is its provider's own C++ type, whose author defines its equality, hash, text and properties. It is a payload and a key where an enum is one.
- If a hand-written reflected C++ type belongs to a recursive cycle and you
  box it into `any`, use a defaulted `operator==` or one whose `noexcept`
  does not depend on another type in the cycle. Otherwise the C++ compiler
  can reject the boxing expression (TYPE-6, TYPE-8, #2349).
- A struct holds one, or its nullable, wherever it holds a `str` (TYPE-9). A set or a dictionary field of such a struct has it as no key yet.
- Left: one that crosses a native adaptor's channel.

## NATIVE-7

analyser: done

- A native declaration is checked from what it declares, with no provider: its role, its signature, a native type's properties, an operator's native candidates
- One with no implementation part keeps its role

lowering: partial

- Lists each native function of core by its name, form and types (`hgl_lower::operations`). A value call of one resolves to its row (`code::Target`). Tests hold the list to the pinned core. Rows for providers that land first are marked `ahead`, as for `log_message` (#2359) and `_set_insert` (#4950).
- Matches the listed type parameters of generic `get`, `put`, `len`, `has`, `remove`, `keys`, `reduce` and `eq_` candidates by position (GEN-8). The provider lookup test checks that renamed declarations keep their rows and runtime names.
- Matches the generic parameters that no type of the declaration names, such as a policy, by their types. A declaration with one that the row lacks has no row, and the target reports its provider as missing (#5831). Tests: `unlisted_natives::a_generic_argument_that_the_library_does_not_take_is_reported`, `operations::tests::a_generic_parameter_that_the_row_lacks_is_another_operation`.
- Left: a call of connections to a native with no wiring is reported (`WIRE_NATIVE`), whatever provides it, and a form of core's `map` or `reduce` with none (`COLLECTION_CALL`, #370).

hgraph: partial

- Emits a call of one of core's operations only when the target says that the library
  has it (`runtime::provides`), which a test holds to the library's headers. The target
  reports a missing one, and one of another core that has the name of a listed operation
  and other types, and excludes code that reaches it.
- A provider's source is created with no definition, so an unimplemented function has
  no result to give.
- A build refuses a provider whose committed header is not what the declarations give,
  before it compiles any C++, and one that lacks a declared function or defines it with
  another signature, before anything is linked or run.
- Removing a required provider source or header invalidates a reusable build and reports
  the missing file. Edits to handwritten includes also invalidate reuse. A planned
  output that would overwrite a scanned provider input stops generation.
  If a build without PCH finds the Core wrapper absent, an older stamp
  cannot claim a handwritten header later reached through a provider link.
- A value function takes and gives a native type of its module and a struct. One that gives an empty native value fails the call.
- A native type with no provider is reported where it is used, as a function without one is.
- A generic value function takes a constant description of each type it is called with (`hglrt/described.h`). A type with none at any depth is refused at the call, with the path of the field. Tests: `providers::a_header_gives_a_generic_function_descriptions`, `providers::a_type_with_no_description_is_refused_with_its_path`, `described::a_provider_reads_the_description_of_a_type`.
- Left: a parameter or a result of a generic type (#5915, #5916), and a setting in braces (#5917).
- A generic leaf registered by a header contributes the providers of its
  nested field layouts and applied parent arguments to the executable that
  uses the registration.
- Left: user-supplied native candidates, non-HGL temporal bodies,
  and native arguments with no provider representation are reported. Runtime providers
  for further core operations are tracked under those operations.

hgl-rust: partial

- Lifted scalar calls and written node handlers select a Rust body from the
  checked core operation identity and policy. The table test matches each
  native body to one checked operation.
- `time_after_midnight` has its body, in value code and lifted, ahead of the core pin (hgl_core#1046, #5738). The six zoned natives
  beside it wait for zone data (V3b).
- The target reports unsupported operations by name. User providers and
  composite argument and result types remain open.
