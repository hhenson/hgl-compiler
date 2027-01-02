# Analyser layers

The analyser's modules sit in layers, and facts flow down: a unit uses its own
layer and the ones below it. Dependencies that run the other way are listed,
each with its number of uses, and the list may only shrink (#1951, stage 0:
#1957). This page says what the layers are and how to lower an entry. The
passes themselves are in [Analyser](analyser.md).

Layers 1 to 4 are the crate `hgl_program` (#3748). Cargo refuses a call up from it,
so the table has no row for its modules. A layer above gives a type of that crate
a method by a trait, which `#[ext(Name)]` of `easy-ext` writes from the `impl`
block. The other layers follow, one cut at a time (#3727).

## The table

`crates/hgl_analyser/layers.toml` holds, in order:

- `families`: files that hold their private children. A *unit* is a file under
  `crates/hgl_analyser/src`, or a family root with the files below it, so a
  large file split into children stays one unit. `values.rs` is a unit alone.
  `hgl_program` is one unit too: the guard reads it for its types.
- `[[doors]]`: the upward calls that stay, one by one, each with its reason (below).
- `[counts]`: the numbers held, below.
- `[constant_reader]`: each file of the source reader of constants (`constant.rs`
  and `constant/`, without its tests), with its lines. `check-lists` holds the
  rows to the files (#5554).
- `[layers]`: every unit and its layer, 1 to 17; `hgl_program` stands for 1 to 4.
- `[exceptions]`: each dependency of a unit on a unit in a higher layer, with
  its uses: `[exceptions."from"]`, then `"to" = uses`.

`cargo test -p hgl_source_checks analyser_layers` fails where a file no `mod` reaches
has no unit, a unit has no layer, a dependency against the order has no row, or
a row or a count is not exactly what the source gives. It also fails where an
upward use is no door's call (below). A fall must be written
down, as in a row of `WRITTEN_FORMS` in `boundary/mod.rs`. Test code is not read.

The same program has a guard of crates, `test_crates`: it fails where a manifest
makes the tests of the analyser, or of a crate beside it, build lowering or the
driver (#5591).

`hgl_build_tool check-analyser-layers --base BASE_TABLE` compares the table
with the base's, in CI and in the gate's build: the number of rows, the number
of uses and each count may not rise. The two largest cycles may rise by as many
units as the change adds, as a split inside the cycle adds its new file to it;
the command prints the rise and the new units, and the reviewer confirms that
each belongs in the cycle. It prints each unit whose layer
changed, and each door or family added or removed (a new door lowers
`largest_cycle_without_doors` with no change of the code). It compares totals, not rows: moving a thing down turns its own upward
uses into rows of its new file, so a rule of "no new row" would refuse the
clean-up itself. The rows of `[constant_reader]` are compared one by one: each
may only fall or go, and none may be added. The section stays, empty once the
reader is gone.

## The layers

| # | Layer | Owns |
| --- | --- | --- |
| 1 | Ground | Diagnostic codes, the `error` and `warning` constructors, limits |
| 2 | Body tree | What was written and where: terms, origins, sites, owners, the operator enums. No meaning |
| 3 | Model | The vocabulary: `Type`, the typed tree, `Program` and its tables (`program_tables`), the capabilities and who may inject each (`capability`), a `requires` clause as a tree (`requires`), the facts of a type or a constant (`type_facts`), and instance identity and its bounds, with the walk over the calls of a body (`instance_set`). Data and questions about data |
| 4 | Names | Modules, scopes, what each name is bound to, the GEN-14 choice; whether a written name stands in a type position (`type_position`) and whether a call is a GEN-18 law predicate (`Law`, `predicate_term`) |
| 5 | Constants | The value of a compile-time constant, read from source (`constant`); the operations on such values, which read no source (`constant_values`, with scalars in `constant_scalars`); the bounded reader of an expression whose value is known (`known_constants`); written constant operands, type inputs and generic defaults (`constant_terms`); the warning where brackets are read as a set or a dictionary, with the text to write (`brackets`); a written operand and its owner, as the readers of this layer and the typing pass share it (`written_use`); putting arguments in the place of parameters, the bound on what a type then weighs, and what the parameters of a pattern stand for in a given type (`substitution`) |
| 6 | Declarations | Each written type, signature and field; generic kinds; graph or node; projecting declared types through packs (`pack_types`); what the parameters of a declaration stand for at one use, and the one way to put it in place (`bindings`); inspecting type parts for size and key checks (`type_parts`); what an interface and an adaptor declare, and core's types for them (`services`); an operator's declared laws (`laws`) |
| 7 | Typing: state | The state of one read: the reader `Typer`, its mark and taking back (`values/typer`), a tentative reading that is always taken back (`values/trial`), locals and what is proved of them, modes, results and their undo journal, solver and selection state; the data a read keeps for its readers (`values/read_state`) |
| 8 | Typing: type relations | Whether two types or two constants are one, with the answers yes, no and open (`relation`); a body's written types and explicit arguments, checked as they are read (`values/sizes`); whether a value fits a place, a place inside a value (`values/places`), a temporal input or `ref` endpoint a hook names (`values/references`), the pack entry a `let` holds (`values/held_entries`), result forms, deltas, sizes, connections; which argument takes which parameter or field (`values/slots`), what a call or its place says of generic parameters (`values/unification`), the terms of a call (`values/call_terms`), what a core `map` or `reduce` gives its callback (`values/callback_bindings`); null proofs (`values/null_tests`) and type-query captures (`values/type_queries`) using nullability and local types supplied by their callers |
| 9 | Typing: generic selection | What a generic parameter stands for, whether `requires` holds, which candidate, packs; bound-aware omission (`values/requirements`); what a call asks of an operator (`values/requests`); the entries of a pack passed on (`values/pack_entries`); what a function given to a call is read with (`values/callback_evidence`); the readings kept to be used again (`values/readings`); the request for an instance, made once for its key (`values/instance_requests`); the value of a `switch` label (`values/label_values`), and what the labels cover or repeat (`values/switch_judge`) |
| 10 | Typing: calls | A call: of one function (`values/calls`), by operator, by symbol; the call that comes out of a selection (`values/selected_calls`); the pattern of a formatting call (`formatting`); functions given by name (`values/function_arguments`); a service's options, and what an adaptor reads and assigns (`values/services`) |
| 11 | Typing: expressions | The forms of an expression: literals, names, sequences (`values/expressions`), members, slices, the parts of a result (`values/results`); `getattr_` with a constant name and replay of deferred operators (`values/attribute_reads`); dense and timed traces (`values/traces`), values published whole or as a change (`values/publications`) |
| 12 | Typing: statements and flow | The central reader, which hands each expression to the reader of its form, and `capture` (`values/expression_reader`); the call an expression writes, by what its callee names, and the choice between a pair of functions (`values/call_reads`); the function a call gives to a parameter (`values/callback_targets`); anonymous functions (`values/anonymous`); statements, control, a node's body, tests |
| 13 | Typing: driver | Runs typing over every declaration; reads its constants, defaults and identities (`values/defaults`); reads again the patterns that waited for a helper's body |
| 14 | Instances | The checks after body typing (`values/instance_checks`), including the walk over the instances that calls make (`values/instance_walk`) and the walks over forwarded pack instances (`values/forwarding_walk`) and over omitted defaults (`values/omitted_defaults`); a generic declaration for the types of one call; the const inputs a check demands of it (`const_inputs`); the types bound to global store keys (`store_keys`) |
| 15 | Whole-program checks | Constant and time cycles, order of timed trace keys after instance selection (`trace_order`), coverage of a dispatch or a mesh, and dispatch rounds. Dispatch and monomorphisation share the callback bindings in `call_inputs` (GEN-39g, MAP-1). The checks a command asks for with `--deny` (`denied`) |
| 16 | Output | What the stages after the analyser read; the value of a constant that only its typed expression tells, which the pipeline asks for between two readings of the signatures (`typed_constants`); the walk that answers the `type(e)` queries of each struct layout a lowering reaches (`layout_applications`) |
| 17 | Entry | The order of the passes; core's files, parsed once for every program (`core_base`); the bodies a rejection case leaves unread (`rejection_cases`) |

Layers 7 to 12 rest on call direction, not on a written design; the stage that
reaches each confirms it. Layer 17 is `pipeline.rs`: the entry points
(`analyse` and the others) and `analyse_store`, the order of the passes. Beside it is
`core_base.rs`, which makes inputs of the entry points and which no pass uses.

## Doors

Three recursions are in the language and cannot be removed: reading an
expression written inside a form, and an operand or a function given to a call
again for each candidate (R1), settling a value left open in a graph (R2), and
reading a generic declaration again for each instance (R3). The calls upward that they need are plain calls,
and the table lists each as a door:

```toml
[[doors]]
from = "values/instance_requests"      # the unit that calls
function = "Program::make_instance"    # the function of it that calls
to = "instance"                        # the unit that defines what is called
call = "Program::checked_instance"     # `Type::method`, or `function`
uses = 1                               # exactly
reason = "R3: ..."
```

A door's uses keep their row and stay in every total but one:
`largest_cycle_without_doors` leaves them out, so it shows what moving code can
still fix. A dependency is left out only when all its uses are doors' calls. A function
given by name is a use and no call, so no door covers it. The
guard fails where a door's call is no longer made, is made more often, or does
not go to a higher layer; the same call from another function is no door. A new
door, or a new use of one, needs the architect. `check-analyser-layers` also
prints the rows and uses that are not doors, which the clean-up brings to 0.

## What the guard sees

A unit depends on another where its code names something the other defines:

- a path (`use`, `crate::`, `super::`, `Self::`), followed through any re-export
  to the defining file;
- a method called on `self`, or on a value of declared type (a parameter, a
  field, a return), charged to the file whose `impl` defines it;
- a method called on a value of unknown type, charged only when every method of
  that name in the crate is defined in one unit, and the name is not one of the
  standard library's or of a crate beside this one. The rest are left out.

An `impl` block counts for the file it is in, not the type's. A use inside the
same unit is not a dependency. A function or `impl` written inside a block is
read with a scope of its own. Macro arguments are read as expressions where they
parse, else as tokens; a `macro_rules!` body is read as tokens where it is
defined, and what a macro expands to is not read.

## Counts

There are 11 upward dependencies with 12 uses; the 11 uses listed as doors above are
calls of the language's recursions.

| Count | Meaning |
| --- | --- |
| `functions_over_150`, `functions_over_400` | Functions longer than 150 and 400 lines, from `fn` to the closing brace, nested ones too |
| `flow_writers`, `modes_writers`, `results_writers` | Units that assign a field of `Flow`, `Modes`, `Results` (or change it with `push`, `insert`, …) |
| `program_writers` | The same for `Program`; each file of `hgl_program` counts on its own |
| `largest_cycle` | The most units that reach one another |
| `largest_cycle_without_doors` | The same, with the calls of the listed doors left out |

`Flow` and `Modes` have private fields, and `Results` too but for
`diagnostics`, so the compiler refuses a write elsewhere and `flow_writers`,
`modes_writers` and `results_writers` stay 1 (#2718). Other files change them by
methods named for what the caller does; none gives out `&mut` to a field, which
the counts would not see. A mode held for a time is a `Position` of
`values/modes`. The guard in `values/typer` uses `Position::swap` to restore
the previous value when `Typer::with_position` exits. Likewise, `values/written`
inspects operands without a reader. Lookups that need the reader's locals or
capture context live in `values/operands`.

The count of `Results` misses writes through a parameter. Within `values`,
a function given a read's `diagnostics` may inspect them and add to them.
The field's comment names the one exception that may remove diagnostics,
and the reviewer checks it.

## Lowering a row

1. Move the thing, or its caller, so the user is not below it: a type to the
   layer of its lowest user, a helper down, a caller whose users are all above
   it up. A call a recursion needs is a door.
2. Run `cargo test -p hgl_source_checks print_table -- --ignored --nocapture`
   and write the `[counts]` and `[exceptions]` it prints. Add a unit to
   `[layers]`; a file that makes a new unit needs its layer.
3. The totals of rows, uses and each held count fall, or the change is refused.
   A row may be added where what moved leaves a new dependency; say so in the
   pull request.
4. A layer change of a unit is for the reviewer: the command prints it.

The table's path needs the owner's review.
