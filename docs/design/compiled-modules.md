# Compiled modules: written once, read back, linked

Design for step 2 of #132, for the architect's sign-off. No code follows before it. The owner's rulings R1 to R6 (#132, 27 November 2026) are taken as given. Steps 3 and 4 appear only where they constrain the format.

**Step 2 is:** analyse a program, write each module to an artifact, read the artifacts into a new `Program`, transpile that, and get byte for byte what transpiling from memory gives. It adds no command and changes no output.

## What the code says today

| Fact | Where | What follows |
| --- | --- | --- |
| A declaration is named by two positions, `(usize, usize)`: its module in `Program::modules`, which is sorted by path, and its place in that module | `Callee`, `Answer`, `Type::Named` and others | Another module in the program moves the first. Another declaration moves the second. Neither can be written as it is |
| `FileId` and `OwnerId` are positions in one program's inputs. So are `ModuleFile::header` and `SourceOwner::file`, which index `BodyStore::files` in input order | `Location`, `Site`, `TermKey`, the body tree | The same. `LocalId`, `TermId` and `OriginId` are local to a body or an owner and can be written |
| An instance is typed again from the body tree, after analysis too: a target asks for instances that no check made | `Program::make_instance`, `monomorphise` | A generic "as written" (R6) is its owner's body tree, its name bindings and the facts typing left for instances. Its typed body alone is not enough |
| `InstanceKey` holds text with positions in it, such as `TypeKey::Open` | `instance_set.rs` | An instance cannot be carried to another program by its key |
| Some answers belong to the whole program: dispatch choices (GEN-39), the type of a store key (TIME-12), what a program's own candidates change (GEN-5) | `dispatch::check`, `store_keys`, `application_views` | No module's artifact can hold them. Linking works them out |
| Some tables say what the program met first, and not which module asked: `enter_equality` keeps one record for a type and a scope, `has_dependent_type_queries` is one flag for all | `apart.rs`, `values/type_queries.rs` | Copied into an artifact, they make one module's bytes depend on another. Each module's own part has to be recorded |
| Most tables are a `HashMap` or `HashSet` | `Program`, `Module` | Written as iterated, two runs give different bytes |
| Lowering reads the source text in one place, to find the symbol of an infix call. The targets read file names, lines and columns | `binary_symbol` in `wire/lifting.rs` | An artifact without its Source section cannot yet be transpiled to the same output |

## The artifact

One file for each module, `a/b.hglm` for `a.b`. Sections stand in this order, each with its length, so that a reader can skip one.

| Section | Holds |
| --- | --- |
| Header | Magic bytes, format version, compiler version, the pins of the specification and core, the module's path, and a BLAKE3 hash of all that follows. Then a hash of each source file and, for each import, its path and its interface hash |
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
| `FileId`, `ModuleFile::header`, `SourceOwner::file` | Module and part name |
| `OwnerId` | File, the owner it is written inside or none, its ordinal there, and whether it is a documentation example: `SourceOwner`, with the file by name |

Reading lays out a new store: supplied files first, then modules in path order, each with its files in the order of `Module::files`. Every header and owner position comes from that layout, none from the artifact.

A name that the reading program lacks is an error that names it. The ordinal is safe: a new candidate changes the interface, so the artifact is stale before the ordinal can mislead.

`serde` passes no context to a field. So the tables are in a scope, a thread-local that `write` and `read` set and clear. Using one of these types outside the scope is an error.

**Positions get types of their own first:** `ModuleId` and `DeclarationId` in place of `usize`. With bare numbers, a field someone forgets to renumber compiles and names the wrong declaration. About 65 lines of the model files declare such a field or type, and some 900 lines of the workspace mention one. The change is mechanical and its output is identical.

### What becomes of each table of `Program`

The writer destructures `Program` and `Module` with no `..`, as `read_apart` does, so a new table does not compile until someone decides its row here.

| Group | Tables | In step 2 |
| --- | --- | --- |
| The module | `modules`: all of each `Module` but its `warning_reads` | Written |
| Facts of one owner that an instance's reading asks for | `deferred_uses`, `deferred_type_fits`, `deferred_list_sizes`, `deferred_keys`, `declared_tests`, `judged_branches`, `skipped_branches`, `callback_phase_bodies`, `graph_sources`, `query_sources`, `bare_defaults`, `generic_field_loops`, `inferred_key_exprs`, `pack_branch_reports`, `requirement_uses`, `reported_parts` | Written with the module of the owner, as the reading of the declaration left them. What the reading of an instance adds depends on who asked for it, and is left out |
| The store | `body_tree`, `sources` | Written by owner and by file |
| One module's part of a fact of the program | `has_dependent_type_queries`, `equalities`, `private_operator_uses`, `rejected_instances` | See below |
| Indexes | `module_by_header`, `instance_sites`, `runtime_store_key_owners`, `type_value_storage`, `float_key_storage`, `key_orders`, `layout_queries`, `comparisons`, `struct_constants` | Made again. `comparisons` holds a function pointer, which reading sets as analysis does |
| The whole program | `instance_set`, `dispatch_tables`, `const_demands`, `selected_const_demands`, `selected_store_routes`, `changing_store_slots`, `runtime_store_keys`, `generic_store_bodies`, `generic_payload_bodies` | Made again by the link |
| Working state, and what only an error fills | `rejected_recursive_fields`, `journal`, `witness_paths`, `given_entries`, `requirement_side`, `store_input_contexts`, `unplanned_module_patterns`, `instance_call_fits`, `cold_pool_reads`, `left_out`, `application_views` | Empty |

The group of facts of the program needs a record that analysis does not keep today:

| Table | Written for a module | The link |
| --- | --- | --- |
| `has_dependent_type_queries` | Whether a query of this module depends on an instance | True if any is |
| `equalities` | Each type and scope that its declarations compare, also where another module asked first. No answer | Answers each once, as `==` is selected from the whole program's candidates (GEN-5) |
| `private_operator_uses` | For each owner, the operators it looks up, each with whether the lookup takes every candidate or value candidates only | Asks `operator_candidates` with the same operator and mode, and keeps the owners for which it gives a candidate of an application or a test |
| `rejected_instances` | Those written in its files | Joins them |

This sorting is from reading the code. The comparison below decides it: a table in the wrong group shows as a difference, and its row is corrected in that pull request.

Diagnostics in these tables hold codes as `&'static str`. Reading finds each in the catalogue or the local list, and a code in neither is an error.

## Linking

`link(artifacts) -> Program` renumbers, joins the tables in path order, and runs the passes whose answer is the whole program's: equalities, const demands, instances, dispatch choices, store keys. It does not type a module's declarations again. It reads a body again only for an instance, as the instance walk does today. That includes a body with no generic parameter, where a test's candidate can redirect a call in it (TST-1, `Rechecks::of`).

- **Instances are made, not read.** The link starts with an empty instance table, closed at zero (`close_instances`). Left open, the table would count every instance as checked, and one that rejects would go unreported.
- **Only a program without errors is written**, so an artifact never holds a body that typing gave up on. Warnings are reported when a module is compiled. The link drops a warning that it meets again.
- **Applications.** Where applications make a module's values differ, analysis keeps one typed program for each (`application_views`, UNIT-14). Step 2 declines to write such a program and says so. Step 4's check of R1 handles it, by typing again what an application's candidate reaches.
- **Tests (R2, TST-2).** Production and tests are split by the writer, below.

### Production and tests

One analysis gives both artifacts. `omit_test_artifacts` is no help: it keeps the declarations of tests, and their bodies too where the tests have no view of their own. The writer sorts by owner instead. An owner is a test's if it is a named test, an unnamed test context, a documentation example, or stands inside one.

| | `a/b.hglm` | `a/b.tests.hglm` |
| --- | --- | --- |
| Declarations, and the lists beside them (`details`, `bodies`, `defaults` and the rest) | Those with `test_only` false | Those with it true |
| `tests`, `test_bodies`, the `binds` of a test | None | All, each integration test marked (TST-17) |
| Body tree, bindings, written types and every other record | Those of its owners | Those of a test's owners |
| `scope` | Names of its declarations | Names the tests add |
| Names | No declaration of a test | The module's own declarations as names, as an importer has them |

- A record in the production part that names a test's declaration is a fault of the compiler, and nothing is written. TST-2 rules out such a program.
- The link puts the declarations of both parts back in the order that analysis gives: by file and place, with the helpers of named tests last. Without the tests artifact the places close up.
- The Source section is the files as written, tests among them. It is text, and nothing in it is declared.

## What the format leaves room for

**R1, calls.** The candidate a call selected is in its `Callee`. What a later check needs besides is the operand types, the requested output and the setting. `selections::Call` records these today when a caller asks, as `hgl check --open-calls` does (CORE-11). Step 4 writes them in Bodies. A call that the pass proves closed needs no check at link.

**R3, staleness.** As ruled: a module is stale when the interface of an import changes, and not when only a body does. For a generic this costs nothing. The importer's typed body rests on the signature, and the link makes the instance from the new body, or reports there that it rejects.

One case does not fit, and needs the owner's word before step 3. An importer can hold a value that an imported body computed:

```hgl
const WIDTH: i64 = sizes::width(4)     # the importer keeps the value, 8
```

If only the body of `width` changes, so that it gives 16, the importer stands by the ruling and still holds 8. **Proposed exception to R3:** the importer's artifact records each call of an imported `const fn` that its analysis evaluated, with the arguments and the value. Where the import's bodies changed, those calls are evaluated again, and the importer is stale only if a value differs. An edit that changes no value leaves it standing.

Step 2 depends on neither answer. It writes the interface hash and decides no staleness.

**UNIT-3.** The interface holds the private types that an exported signature reaches, and the private declarations that a default names, marked private. They can be named in Names and not imported.

## Steps, one pull request each

| | Change | Shown by |
| --- | --- | --- |
| 2a | `ModuleId` and `DeclarationId` in `hgl_program` and its readers | `scripts/compare-emit.sh` identical |
| 2b | Analysis records each module's own part of the facts of the program, and keeps apart what an instance's reading adds | The same, and a module's part is equal in two programs |
| 2c | `serde` derives on the model. New crate `hgl_artifact`, after the analyser: container, Names, sorted maps, `write` and `read` for core alone | Core written twice is the same bytes. Core read back gives the same `dump-typed-bodies` and `dump-body-tree` |
| 2d | Every module's production artifact, and `link` | The comparison below, for production |
| 2e | Test artifacts | The comparison below, with tests |

2c reports the size of core's artifact and the time to read it, against what analysis of core costs: 180 of the 317 ms of an empty module are spent on core's bodies ([checked once](checked-once.md)). If reading is not clearly cheaper, R5 gains nothing and the encoding is looked at again before 2d.

## Proof

- **Same output.** The programs are those of `scripts/compare-emit.sh`, with both targets. A sample runs in the ordinary tests, all of them nightly.

  | Program | Checked |
  | --- | --- |
  | Analyses with no error and has no separate application views | A round trip: emitted files and `dump-lowered` are equal from memory and from artifacts |
  | Has an error | Nothing is written, and the diagnostics are those of today |
  | Has separate application views | The writer declines and names the reason. The test lists these programs, so that the list can only change on purpose |

  In 2d memory's side is analysed with each `test` in `ParsedFile::omit`, as supplied core is. In 2e it is the whole program, as `hgl emit` reads it.
- **Same diagnostics.** Analysis runs before the writer, so its diagnostics are the same on both sides and are not compared. The link may report only what analysis reported already, and that is dropped: anything else fails the test. What lowering and the target report after it is compared exactly, in order, with files by name.
- **Tests stay out.** A module with a plain named test, one with a test context and a helper, and one with a documentation example: each is in the analysed program and in the tests artifact, and the production artifact has no declaration, owner, body or name of it in any section but Source. This check analyses with `Analysis::Tests`. `hgl emit` takes documentation examples out before analysis, so its programs cannot show that the writer splits them.
- **A test's candidate reaches an ordinary helper.** A helper with no generic parameter calls an operator, and a test declares a candidate that the call then selects (TST-1). From artifacts, that test and production each select as they do from memory. A value-only lookup of an operator whose one test candidate is temporal does not mark its owner in `private_operator_uses`.
- **No position leaks.** One module is written from two programs. The second has a module that sorts before it, gives the files in another order, has a type query that depends on an instance, compares a type that the first module compares too and asks for it first, and instantiates a generic of it. The bytes are equal. The artifact is then linked into the second program, and into one without that other module.
- **No path leaks.** The same sources under two root directories give the same bytes.
- **New instances.** A module read back is asked for an instance of its generic that its own analysis never made, and one that rejects. Output and report equal a fresh analysis.
- **Damage.** A file cut short at each section, one changed byte, another version, and a missing import each give an error.

## For the architect

1. **Typed positions first (2a).** A large mechanical change, for the compiler's help in finding every position. Agreed?
2. **The body tree is written, not parsed again from Source.** Parsing again is less to write, but then a stripped artifact could instantiate no generic, and resolution would run at link. Agreed?
3. **Instances are made again at link.** The cost is typing each one again for every program. Keeping a module's own needs a key without positions, and can follow once it is measured. Agreed?
4. **The exception to R3 above** goes to the owner before step 3. Is recording the evaluated calls the right form to propose?

Stripped artifacts are not in step 2. They need `binary_symbol`'s answer recorded in the typed tree first.
