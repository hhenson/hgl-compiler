# Compiled modules: written once, read back, linked

Design for step 2 of #132, for the architect's sign-off. No code follows before it. The owner's rulings R1 to R6 (#132, 27 November 2026) are taken as given. Steps 3 and 4 appear only where they constrain the format.

**Step 2 is:** analyse a program, write each module to an artifact, read the artifacts into a new `Program`, transpile that, and get byte for byte what transpiling from memory gives. It adds no command and changes no output.

## What the code says today

| Fact | Where | What follows |
| --- | --- | --- |
| A declaration is named by two positions, `(usize, usize)`: its module in `Program::modules`, which is sorted by path, and its place in that module | `Callee`, `Answer`, `Type::Named` and others | Another module in the program moves the first. Another declaration moves the second. Neither can be written as it is |
| `FileId` and `OwnerId` are positions in one program's inputs | `Location`, `Site`, `TermKey` | The same. `LocalId`, `TermId` and `OriginId` are local to a body or an owner and can be written |
| An instance is typed again from the body tree, after analysis too: a target asks for instances that no check made | `Program::make_instance`, `monomorphise` | A generic "as written" (R6) is its owner's body tree, its name bindings and the facts typing left for instances. Its typed body alone is not enough |
| `InstanceKey` holds text with positions in it, such as `TypeKey::Open` | `instance_set.rs` | An instance cannot be carried to another program by its key |
| Some answers belong to the whole program: dispatch choices (GEN-39), the type of a store key (TIME-12), what a program's own candidates change (GEN-5) | `dispatch::check`, `store_keys`, `application_views` | No module's artifact can hold them. Linking works them out |
| Most tables are a `HashMap` or `HashSet` | `Program`, `Module` | Written as iterated, two runs give different bytes |
| Lowering reads the source text in one place, to find the symbol of an infix call. The targets read file names, lines and columns | `binary_symbol` in `wire/lifting.rs` | An artifact without its Source section cannot yet be transpiled to the same output |

## The artifact

One file for each module, `a/b.hglm` for `a.b`. Sections stand in this order, each with its length, so that a reader can skip one.

| Section | Holds |
| --- | --- |
| Header | Magic bytes, format version, compiler version, the pins of the specification and core, the module's path, and a BLAKE3 hash of all that follows. Then a hash of each source file and, for each import, its path and the hash of what was read of it |
| Names | The tables that numbers in the other sections point into: modules, declarations, files |
| Interface | Declarations, signatures and fields, constants with their values, defaults, operators and candidates, error codes, documentation |
| Bodies | Typed bodies. For each owner, its body tree, its bindings, and what typing left for instances |
| Source | Each file's text, and its name relative to the module's root. Never an absolute path: that would be neither portable nor private |

- **Encoding.** `postcard` over `serde` derives. Its wire format is documented and stable since 1.0. `bincode` is out: it is unmaintained (RUSTSEC-2025-0141). `serde_json` is what `hgl inspect` prints later.
- **Deterministic.** Every map and set is written sorted by its key as the artifact has it, after renumbering. The same module gives the same bytes in any program that types it alike, on any machine.
- **Versioned whole.** A reader takes its own format version and compiler version only (Q5). There is no migration and no optional field.
- **Checked before read.** Magic, version and hash are checked first. A file that fails, has bytes left over or has a number outside its table gives an error, never a panic. The hash finds damage. It does not make a hostile file safe.
- **Deep trees.** Writing and reading recurse as deep as the typed tree, so they run on the large stack that `hgl` already gives a check (`on_stack_of`).

### Names

A position becomes a number in the artifact's Names, as a symbol is in an object file.

| In memory | In Names |
| --- | --- |
| Module position | The module's path |
| Declaration position | Module, the named test that holds it or none, kind and role, name, and its ordinal among those alike, as the candidates of one operator are |
| `FileId` | Module and part name |
| `OwnerId` | File, and the owner's ordinal in it |

A name that the reading program lacks is an error that names it. The ordinal is safe: a new candidate changes the interface, so the artifact is stale before the ordinal can mislead.

`serde` passes no context to a field. So the tables are in a scope, a thread-local that `write` and `read` set and clear. Using one of these types outside the scope is an error.

**Positions get types of their own first:** `ModuleId` and `DeclarationId` in place of `usize`. With bare numbers, a field someone forgets to renumber compiles and names the wrong declaration. About 65 lines of the model files declare such a field or type, and some 900 lines of the workspace mention one. The change is mechanical and its output is identical.

### What becomes of each table of `Program`

The writer destructures `Program` and `Module` with no `..`, as `read_apart` does, so a new table does not compile until someone decides its row here.

| Group | Tables | In step 2 |
| --- | --- | --- |
| The module | `modules`: all of each `Module` but its `warning_reads` | Written |
| Facts of one owner that an instance's reading asks for | `deferred_uses`, `deferred_type_fits`, `deferred_list_sizes`, `deferred_keys`, `declared_tests`, `judged_branches`, `skipped_branches`, `callback_phase_bodies`, `graph_sources`, `query_sources`, `generic_field_loops`, `inferred_key_exprs`, `pack_branch_reports`, `requirement_uses`, `reported_parts`, `has_dependent_type_queries` | Written with the module of the owner |
| The store | `body_tree`, `sources` | Written by owner and by file |
| Selections not in a body | `equalities`, `rejected_instances`, `private_operator_uses` | Written with the module that recorded them. Equal records become one when read |
| Indexes | `module_by_header`, `instance_sites`, `runtime_store_key_owners`, `type_value_storage`, `float_key_storage`, `key_orders`, `layout_queries`, `comparisons` | Made again. `comparisons` holds a function pointer, which reading sets as analysis does |
| The whole program | `instance_set`, `dispatch_tables`, `const_demands`, `selected_const_demands`, `selected_store_routes`, `changing_store_slots`, `runtime_store_keys`, `generic_store_bodies`, `generic_payload_bodies` | Made again by the link |
| Working state, and what only an error fills | `rejected_recursive_fields`, `journal`, `witness_paths`, `given_entries`, `store_input_contexts`, `unplanned_module_patterns`, `instance_call_fits`, `cold_pool_reads`, `left_out`, `application_views` | Empty |

This sorting is from reading the code. The comparison below decides it: a table in the wrong group shows as a difference, and its row is corrected in that pull request.

Diagnostics in these tables hold codes as `&'static str`. Reading finds each in the catalogue or the local list, and a code in neither is an error.

## Linking

`link(artifacts) -> Program` renumbers, joins the tables in path order, and runs the passes whose answer is the whole program's: const demands, instances, dispatch choices, store keys. It types no body that is not generic.

- **Instances are made, not read.** The link starts with an empty instance table, closed at zero (`close_instances`). Left open, the table would count every instance as checked, and one that rejects would go unreported.
- **Only a program without errors is written**, so an artifact never holds a body that typing gave up on. Warnings are reported when a module is compiled, and not again by the link.
- **Applications.** Where applications make a module's values differ, analysis keeps one typed program for each (`application_views`, UNIT-14). Step 2 declines to write such a program and says so. Step 4's check of R1 handles it, by typing again what an application's candidate reaches.
- **Tests (R2, TST-2).** A module's artifact is written from the production view. `a/b.tests.hglm` holds the declarations, bodies and named tests of its test scope, and names the module's own declarations through Names. An integration test carries its mark (TST-17).

## What the format leaves room for

**R1, calls.** The candidate a call selected is in its `Callee`. What a later check needs besides is the operand types, the requested output and the setting. `selections::Call` records these today when a caller asks, as `hgl check --open-calls` does (CORE-11). Step 4 writes them in Bodies. A call that the pass proves closed needs no check at link.

**R3, staleness.** A change inside a body makes no importer stale, except where the importer's analysis read that body:

- a constant or a type argument computed by calling an imported `const fn`;
- an instance of an imported generic, checked where it is used.

Without this an importer could keep a constant that its import no longer gives. So the header records for each import the interface hash, and the hash of each body that was read, with those it read in turn. This is "the hash of what was read of it" in the proposal that R3 accepted. Step 2 writes the interface hash. Step 3 records the reads.

**UNIT-3.** The interface holds the private types that an exported signature reaches, and the private declarations that a default names, marked private. They can be named in Names and not imported.

## Steps, one pull request each

| | Change | Shown by |
| --- | --- | --- |
| 2a | `ModuleId` and `DeclarationId` in `hgl_program` and its readers | `scripts/compare-emit.sh` identical |
| 2b | `serde` derives on the model. New crate `hgl_artifact`, after the analyser: container, Names, sorted maps, `write` and `read` for core alone | Core written twice is the same bytes. Core read back gives the same `dump-typed-bodies` and `dump-body-tree` |
| 2c | Every module, and `link` | The comparison below, for production code |
| 2d | Test artifacts | The comparison below, for tests |

2b reports the size of core's artifact and the time to read it, against what analysis of core costs: 180 of the 317 ms of an empty module are spent on core's bodies ([checked once](checked-once.md)). If reading is not clearly cheaper, R5 gains nothing and the encoding is looked at again before 2c.

## Proof

- **Same output.** For the programs of `scripts/compare-emit.sh` and both targets: emitted files, `dump-lowered` and diagnostics are equal from memory and from artifacts. A sample runs in the ordinary tests, all of them nightly.
- **No position leaks.** One module is written from two programs, where the second has another module that sorts before it and gives its files in another order. The bytes are equal. The artifact is then linked into the second program.
- **No path leaks.** The same sources under two root directories give the same bytes.
- **New instances.** A module read back is asked for an instance of its generic that its own analysis never made, and one that rejects. Output and report equal a fresh analysis.
- **Damage.** A file cut short at each section, one changed byte, another version, and a missing import each give an error.

## For the architect

1. **Typed positions first (2a).** A large mechanical change, for the compiler's help in finding every position. Agreed?
2. **The body tree is written, not parsed again from Source.** Parsing again is less to write, but then a stripped artifact could instantiate no generic, and resolution would run at link. Agreed?
3. **Instances are made again at link.** The cost is typing each one again for every program. Keeping a module's own needs a key without positions, and can follow once it is measured. Agreed?
4. **The reading of R3 above**, that a body the importer's analysis evaluated or instantiated counts. Agreed?

Stripped artifacts are not in step 2. They need `binary_symbol`'s answer recorded in the typed tree first.
