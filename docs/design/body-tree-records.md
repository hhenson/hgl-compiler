# Body tree: how it was built

The plan and the slice records of the [body tree](body-tree.md) (#1254, slices #1437 to #1443), each as it was written when its slice landed. A name here may be gone from the code. Nothing here is a rule: the definition is [body-tree.md](body-tree.md).

## Sequencing, size and migration

#1437 starts now. In parallel, w30 builds the tree in slice 1, w29 delivers #1039 steps 2 and 3 together (P1), and w46 delivers #1040 step 1 with the closed `InstanceSet` output (P2). Whichever of w29 and w46 finishes first takes #1040 steps 2 and 3 together (P3), once P1 and P2 have landed. Slice 2 (#1438), the first production reader conversion, starts after #1437 and P1–P3 have landed.

#1039 step 1 and the six #1252 splits are complete. Preserve the separation of environment, modes, flow, results, solver and selection. The controller schedules intervening fixes between slices.

- **#1039 and the #1249 spike.** A use ID replaces only the node in a call-scoped memo key. Include expected type, membership alternative, flow, modes and other observed inputs. The incomplete key rejected `score([value])` across `T in {i64, f64}`. Reuse requires a pure read or effects applied once at commit. The discarded literal-fit cache reduced conformance reads from 71 to 47 and core_conformance from 460 to 355, with a baseline statement maximum of 19. Eight-deep nullable/list stopped exhausting fuel. The 40-deep wrap and the 13-deep resultless callback still exhausted it. Cached mode had workspace tests only. Reuse the recorder at `468aac7902257d98409b27e8dac199d9e8772291`, keeping the prototype off main. Measure #821’s nesting curve independently of the partial-type/inference-variable pilot.
- **#1040.** The instance key is independent of local term IDs. An obligation carries its owner, originating use, and the region entry flow supplied by #1040. Read with the concrete signature, substitutions, functions, packs, constants, requirement answers and test scope. Preserve declaration-time checks, changed-result rereads, and GEN-7’s fault site and path to the making root. Lowering consumes the checked instance set. Recheck instance-dependent regions under their concrete inputs.
- **#1041.** Port `constant.rs` to the same core in slice 4, whether or not #1041 has landed. If it has, the port covers only the reads that run before typed HIR exists. Its input is an owner/use, expected type and existing constant scope. Resolve module initializers and dependencies through descriptor roots, preserve cycle detection, caches, failure versus unevaluated values, and defer TYPE-18 at the current points. `read` passes value-argument, extent and default roots directly to `constant::typed` and `constant::read`. Keep the same arithmetic, equality and set of evaluable forms. #1041 later replaces this port with its evaluator over typed HIR.
- **#1653.** V1 gives `Declaration`, `Test`, `ModuleFile` and `StoreStatement` a read-only `written(&Program)` view in `written.rs`. The existing descriptors, roots, origins and terms supply the SDOC-1, SDOC-4 and RUN-6 sites. V2 switches `hgl_doc` and the driver's run-config replacement to these views and removes the four `syntax_node` accessors and parse handles. #1043 owns final program layout, sharing and Core caching.

**Undecided, and where each question lives.** This document keeps no open question. Three decisions are open in other issues, and no slice waits on any of them.

- #1039: a typed HIR arena and solver. Revisit only if the partial-type pilot preserves acceptance and diagnostics at no greater cost.
- #1040: instancing by substitution alone. The body tree supplies the reads required by GEN-7 and the other instance-dependent rules.
- #1444: whether to keep the reading bound after #1039. Both readers use the budgets above in every slice.

**Mixed readers.** Until slice 7 a converted reader and an unconverted one can meet at any operand, because every typing family calls back into expression dispatch. From slice 1 the builder module keeps a temporary owner-local bridge from each origin to its rowan node and back. Only a file not yet on the checked list may ask the bridge for a node. A converted file passes a `Use`. Each family has one production reader and one publisher of each diagnostic at every commit. Slice 7 deletes the bridge.

**Migration baseline.** At compiler revision `6df98cec`, a whole-word count of `SyntaxNode` and `SyntaxKind` in `crates/hgl_analyser/src/**/*.rs` gives 2,261 occurrences in 69 of 88 Rust files, including imports and comments.

| Files at the design baseline | Occurrences | Files with matches |
| --- | ---: | ---: |
| `values.rs` and `values/` | 1,341 | 46 |
| `resolve.rs` | 149 | 1 |
| `constant.rs` (3,632 lines to audit) | 105 | 1 |
| `read.rs` and `read/`, including scan and applications | 309 | 6 |
| `phases.rs`, `forms.rs`, `laws.rs` | 85 + 40 + 40 | 3 |
| `signatures.rs` and `signatures/` | 30 | 2 |
| `syntax.rs` (89), `types.rs` (17), `cycles.rs` (13), `program.rs` (10), `declare.rs` (10), `declared.rs` (9), `documentation.rs` (7), `lib.rs` (3), `key_types.rs` (2), `type_values.rs` (2) | 162 | 10 |

The table gives a lower bound on affected files. `assemble.rs` traverses parser AST wrappers, and `const_inputs.rs` reads a declaration’s syntax span, without naming either counted type. Recount on the implementation base after #1040.

### Implementation issues

Slices 2–7 follow Chain A’s W3 window, with one author at a time editing shared files. After slice 2, each slice starts when the preceding slice has landed. Every slice meets the [comparison](body-tree.md#comparing-a-change-with-its-parent) with its immediate parent and the gates below.

| Slice | Change | Exit check |
| --- | --- | --- |
| 1. Builder and reference results (#1437) | Build file headers, descriptors, owner trees and origins beside the current readers: every lowering family and recovery shape, runnable documentation examples, the GEN-14 `Select`, the written counts and the mixed-reader bridge. Add the test-only `dump-typed-bodies`. | A golden for every `WrittenForm` tag and recovery shape, and the tag coverage test. In debug builds over the suite and corpus, each stored count equals the rowan count and the site index answers as `node_at` does, equal spans and misses included. The store is `Send + Sync` and built once per owner. |
| 2. Files, declarations and bindings (#1438) | `assemble`, `declare`, `imports`, `documentation` and `resolve` read file and owner records. Bindings and GEN-14 decisions are published by use site. | Module and test order, `ParsedFile.omit`, fallback source text and prelude lookup are unchanged. These files join the checked list. |
| 3. Header and phase passes (#1439) | `forms`, `phases` (classify and check), `laws` and `signatures` with its native contracts read descriptor slots, core edges and origins. | The diagnostic schedule is unchanged where a converted pass meets an unconverted one. These files join the checked list. |
| 4. Written types and early constants (#1440) | `read` with its scan, forms and applications, `types.rs` and `constant.rs` move together. The scan enumerates written-type roots in source order, nested body annotations included. | Forward references, enum values, sizes, defaults, deferred cold queries, cycles and faults are unchanged. No caller hands the constant reader a syntax node. These files join the checked list. |
| 5. Lexical typing (#1441) | After family 1 (#1546), four pull requests to main move the remaining readers in the order below. Each reader serves lexical and concrete environments alike. | Each pull request meets the acceptance evidence, preserving trial order, rollback, `keep_flow`, single publication and both reading budgets. Its files join the checked list with a `WrittenForm::` count (rule 7). They look up bindings, written types and calls by owner and `Use` (#1553). Remove adapters from `values/mixed.rs` as their last callers move. C4 deletes the file. |
| 6. Instances and remaining readers (#1442) | Three parts, in order. Re-key `Env`’s `bindings`, `written` and `calls`, and the `Module` tables they come from, by owner and use site. Carry owner and use IDs in #1040’s obligations, the instance site tables and the obligation keys, and move obligations and late materialization to store roots. Convert `values/graph_instance.rs`, `const_inputs.rs`, `declared`, `key_types`, `type_values`, `cycles`, helper scans and `error_codes.rs`. | Full and regional instance reads, root reports, test scopes and GEN-7’s path are unchanged. `Env`, `InstanceSites` and `Deferred` hold no key made from a source offset or a `Location`. These files join the checked list and meet slice 5’s three checks. |
| 7. Remove the migration joins (#1443) | Deletion and enforcement only. Delete the offset joins and by-location tables slice 6 left unread, the bridge and `syntax.rs`. `Program` holds the frozen store as an `Arc<BodyStore>`. `program.rs` and `lib.rs` hold only the opaque parse handle of #1554; the builder module defines it and the four outside accessors. Fixtures in `src/` and `tests/` enter through the builder; one file of `tests/analyser` parses. Starts after #1557 has moved the documentation views to `hgl_doc`. | The mechanical boundary below holds for the whole analyser. `Program`’s store is `Send + Sync` without the bridge. Outside callers still work through the builder’s four accessors. |

**Order within slice 5.** Family 1 landed in #1546. The next four pull requests group neighbouring families. Each goes to main after the previous one lands. Readers meet through the bridge at expression dispatch until C4.

| Pull request | Families in order |
| --- | --- |
| C1 | 2 literals, 3 results, 4 aggregates. #1555 and #1556 precede the readers. |
| C2 | 5 calls |
| C3 | 6 operators, 7 requirements, 8 callbacks |
| C4 | 9 statements, places and control, 10 hooks and time, 11 tests and run, 12 expression dispatch. Closes #1441. |

The files of each family are listed below.

1. shared infrastructure (`values.rs`, `modes`, `fit`), where ordinary fuel moves to stored counts and `node_at` and `syntax_of` switch to the slice 1 site index;
2. literals (`braces`, `constants`, `deltas`, `collection_constants`);
3. results (`results`);
4. aggregates (`sizes`, `members`, `attribute_reads`, `children`, `candidates/sequence_readings`);
5. calls (`calls`, `arguments`, `function_arguments`, `candidates`, `readings`, `candidate_contracts`, `candidate_contracts/ties`, `inference`, `forwarded_packs`, `dependent_packs`, `format_calls`, `law_calls`, `type_queries`, `instantiations`, `call_checks`);
6. operators (`symbols`, `operators`);
7. requirements (`requirements`, `requirements/categories`, `requirements/fields`, `requirements/finite`, `requirements/identity`, `requirements/instances`, `requirements/omitted_arguments`, `requirements/solving`, `requirements/stated`, `quantifiers`, `requirement_solver`);
8. callbacks (`anonymous`, `callback_evidence`, `callback_phases`), where the capture search moves to stored counts;
9. statements and places (`statements`), then control (`control`);
10. hooks and time (`node`, `capabilities`, `endpoints`, `lifting`);
11. tests and run (`evals`);
12. expression dispatch (`expressions`).

A file of `values/` that no family names joins the checked list with the first pull request that edits it, by C4 at the latest. Slice 6 (#1442) takes `graph_instance.rs`, `env.rs` and `tables.rs`. Slice 7 (#1443) removes the bridge and enforces the final boundary.

**Beside slices 5 and 6.** #1557 moved the SDOC-4 documentation views to `hgl_doc`, before slice 7. #1558 brought the slice 3 and 4 passes (`phases.rs`, `forms.rs`, `read.rs`’s `parent_form`, `read/forms.rs`) under rule 7 and lowered their rows: `phases.rs` 50 to 3, `forms.rs` 12 to 1, `read.rs` 31 to 17, `read/forms.rs` 44 to 8. `phases.rs` classifies a construct by its storage policy, primitive head or `Leave`. `parent_form` is gone: a reader asks `Holds`, answered from the slot, edge, head or policy that holds the node. The reads that stay judge a written form (CTRL-10 block or arrow body, TST-1 helper, TST-10, GEN-10, TYPE-1, UNIT-13) and say so. #1646 and #1648 lowered the type-reader rows from 75 to 19, resolution from 36 to 23, laws from 11 to 5, signatures from 7 to 3 and native signatures from 2 to 1. The 48 paths in `constant.rs` stay with #1041.

Type positions follow slots, annotations, input modes and type heads. GEN-10 and ERR-9 retain the spelling of names on quantifier domains and surviving recovery edges, which have no mode. Resolution uses enclosing predicates, clauses and quantifiers for Boolean requirements and input roles for configuration. Readers take passing modes from binders and hook and predicate identities from heads. Modifier tokens remain for diagnostics.

### Slice 1 record

Fixed by #1437 in `crates/hgl_analyser/src/body/`:

- **Catalogue** (`origin.rs`): one `WrittenForm` per node kind, the kind without `Expr` or `Stmt` (`ExprStmt` is `Expr`, `FnExpr` is `Fn`); `RunItem`, `StoreItem`; literal classes `Integer`, `Float`, `String`, `TextBlock`, `Bool`, `Null`, `Duration`, `Tenor`, `Temporal`; `Missing`, `Recovered`. The parser's `Error` kind is `Error`. `Recovered` wraps a node whose grammar left children unread.
- **Primitives** (`terms.rs`): `aggregate(product|sequence|braces)`, `type(Tuple|List|Set|Dict|RollingWindow|Endpoint|Atomic|Result|Delta|Nullable|StripNull|PackMember|Pack|Function)`, `specialize`, `type_query`, `predicate(and|or|not|membership|is|equal|not_equal|call)`, `range`, `store`, `capability`, `hook(start|stop|when)`, `yield`, `assert`, `raises`, `eval`, `run`, `instantiate`. Identities: the binary and unary operator identities, `getitem_`, `getattr_`.
- **Departures from the sketch.** Origin tables are owner-local, as term IDs are, so a fence needs no table of its own; the file header keeps the origins no owner holds. `Iterate` carries `each` or `while`. A `Binder` carries its modifiers, written type, default and cardinality. A term records the origin it was made at (`term_sites`), the blame site of a generated term. A block's last expression statement is its `tail`. A test's helpers and a context's items are owners of their own, and an owner's site index includes theirs, as `node_at`'s scan of the test does; an example is no child of the declaration it documents.

### Slice 2 record

Fixed by #1438:

- **Converted.** `assemble`, `declare`, `imports`, `documentation`'s SDOC-3 check and `resolve` read file headers, descriptors, core terms and origins. `body::boundary` holds the checked list and its test.
- **Published by term.** `Module::bindings` keys each resolved reference by the `TermKey` of its `Ref`: its owner and term. `Module::decided` keys each GEN-14 decision by its `Select`'s. A `TermKey` has private fields and is made from an owner and a term only, so every use of a term, `(x)` or `x`, finds it (#1458 review, finding 1). The by-location `uses` and `decisions` stay for unconverted readers.
- **Records.** `Declaration`, `Test`, `RunStatement` and `StoreStatement` carry their `OwnerId`; `ModuleFile` its header index; `Module::instantiation_owners` parallels `instantiations`. Each still carries its syntax handle for unconverted readers. A converted pass attaches it with `Bridge::handle`, which gives the builder's opaque `ParseHandle` (`body/handle.rs`, #1554), and the record keeps the handle itself: `Module::instantiations` and `error_blocks` too. It converts into nothing; its one reader, `syntax_node`, is a token the syntax-access check forbids however it is called, and the readers not yet converted call it. The bridge's tables and a `TokenSite`'s kind are private to the builder, and `declare` takes each file's omitted spans, not the parsed files. A stand-in for a written query outside every owner has no owner: `Declaration::owner` is an `Option`.
- **Builder additions.** A `NameKey::Lexical` path holds token sites, `::` included, so a fault is reported at the segment written and `a::` stays qualified. Descriptor words (name, `export`, `const`, `impl`, integration, timeout) come from the parser's item accessors. Owners and headers keep attached documentation comments and their first token. Headers keep the module-path and import-path origins, the fallback source text and each example's documented site and fence. A struct's `requires` is a `Requires` root, and a qualified constraint call's callee is a reference at its `QualifiedName`. A second `properties<T>` clause stayed under a `Recovered` root until #1468.
- **Outside analysis.** The SDOC-4 views are `hgl_doc`'s (`view`, #1557). Slice 2 read handles through `syntax_node` on `Declaration`, `Test` and `ModuleFile`. #1653 V2 replaced those reads. `Comment::of_text` reads a comment from its text.

### Clean-parse record

Fixed by #1468 (#1458 review, findings 2, 3, 5, 6 and 7):

- **Clean-parse check.** `body::clean` lists every `Recovered` and `Missing` origin, every gap at a written node, and every name token no term, binder or descriptor holds. The analyser's corpus test runs it over each clean parse of the pinned specification and core, Core and `examples/`, and requires none. Every file must parse cleanly; the fragments that do not are listed with their parser issues. The stats line adds `recovered`, `missing` and `gaps`.
- **Forms it found.** Each `properties<…>` clause is a `PropertyClause` of the descriptor, its domain types roots `PropertyDomain(n)`, its properties members. A `for f without key, index` gives `f` and each key a `Ref` at the clause, inputs `for` and `without` of the pack; as the parser reads it, the name after `for` is the callable, `without` included. An annotation's word, `in` of `key in arg_keys(Ps)` and `unbounded` are keywords. A binder's extra children are under a `Recovered` gap, as an owner's are.
- **Slots and bounds.** A fixed-arity type constructor lowers its operands by their grammar slots, told by the commas: an operand the parser found missing is an empty gap at its insertion site, so one written after it keeps its place (`dict<, V>`). A list's extent, `unbounded` included, is a value operand. A function type's pack input holds the pack as its value and the written bound as the `Param` role's cardinality origin, not under a recovered gap. The descriptor keeps the configuration entries its list recovered by origin, in written order (FN-18).
- **Bridge.** `Bridge::use_of(owner, node)` gives the use `Lower::lower` made of a node: a wrapper's is its operand's term at the wrapper, a recovered node's its `Recovered` gap, a qualified callee's the callee edge. Verification fails on a node a term was made at that records no use, but the owner's own node and a `for` clause. `Bridge::node` is `None` for a synthetic origin.
- **Keys.** An example's `SourceOwner` ordinal is its index among its file's examples, and `example` marks it; its fence position is `ExampleTarget::position`. Verification checks that no two owners share a key.
- **One place.** `Bind` holds its type and initializer in its binder only, as `annotation` and `default`.

### Slice 3 record

Fixed by #1439:

- **Converted.** `forms`, `phases` (classify and check), `laws` and `signatures` with `signatures/native.rs` read descriptor binders, roots, core edges and origins, and join the checked list.
- **Reading a body.** `body::walk` reaches each term of a set of roots once and notes a lambda's; its written nodes come in source order, which is the passes' diagnostic order. A recovered node's own use is its `Recovered` gap's first child, and its extra children the rest. A body's statements are its region's steps and tail.
- **Mixed readers.** A typing reader holding a node finds its owner and use with `Bridge::locate_node` (the innermost owner node above it) and asks `laws`, through `crate::syntax`; a converted pass hands `constant::typed_use` a use, whose node `Bridge::node_of_use` gives. `Module::is_source` answers from classification.
- **Builder addition.** A descriptor keeps its result annotation's origin (`result_at`), which holds a `-> ref` (FN-16).

### Slice 4 record

Fixed by #1440:

- **Converted.** `read` with `read/scan.rs`, `read/forms.rs`, `read/applications.rs`, `read/declarations.rs` and `read/packs.rs`, `types.rs` and `constant.rs` read descriptor binders, roots, core edges and origins, and join the checked list. The checked list now also forbids the bridge's `use_of`.
- **Written order.** The scan reads an owner's written nodes from its roots in source order (`walk::written`): a declaration's every root, a test's block, a run or store statement's and an `instantiate` item's roots. A construction's generic argument list is the first `GenericArgs` origin inside its node, before its arguments.
- **What holds a type.** `walk::Parents` records for each term the root slot or the parent edge that first reaches it. The reader turns that into the node the parser's tree had around it: a slot's binder or clause, a generic argument list for the generic inputs of a specialization, a construction or an instantiation, an input's own node (`Arg`, `FunctionTypeParam`, `ReturnType`) where the input has one, and a wrapper (`(e)`) by its `wrapped` origin.
- **Written form.** `walk::name` gives the name a node writes, its reference's or its callee's; `walk::text` a node's text from its descendants' tokens, a space where trivia stood. An empty `{}` of configuration has no term: the constant reader finds its origin among the operation's descendants (`walk::written_within`).
- **Constants.** The reader takes an owner and a use. The owner identifies the module, including across constant dependencies. The reference term identifies its binding (UNIT-10, #1553). A constant's type and expression are the first of its type and value roots that is, and that is not, a written type. Typing still asks for a cold `type(e)` by node: `values::query_type_of` finds it from the use. Typing readers that hold a node hand the reader the use it lowered to (`crate::syntax::constant_read`, `constant_typed`).

### Slice 5, family 1 record

Shared lexical and instance typing, modes and type fitting read the store (#1441).
Ordinary budgets use the count of the exact declaration or statement origin. HIR
location lookups use the outermost exact-span site under the current owner, or
under the query itself for a cold query outside a declaration or instantiation.
The capture callable in a reader mode keeps its exact site. The unconverted
families translate between sites and nodes in `values/mixed.rs`. The callback
capture search keeps its written scope reader until family 8.

### Slice 5, C1 record

The literal, result and aggregate readers share `values/written.rs`. Each operand carries its owner and use. The owner's origin index keeps the use of a group even when it shares the enclosed term. A missing initializer has an insertion site and supplies no expression. Required typing reads use one invariant check for the store, owner and site (#1555).

The builder records abstract declarations and lowers Core identities to `CoreName` (#1556). The direct member and index readers still produce `Member` and `Index` HIR. Constant tuple positions are evaluated at the index use. An omitted parameter projects only its own type and call records in the defining environment. Calls, deferred type queries and expression dispatch still cross the bridge until their families move.

The remaining adapters outside `values/mixed.rs` are listed by the slice that removes their temporary joins.

| Slice | File | Adapters |
| --- | --- | --- |
| C2 | `calls.rs` | `unread_application`, `application`, `unread_pack_application`, `call_captured` |
| C2 | `type_queries.rs` | `constant_queries` |
| C4 | `expressions.rs` | `literal_use`, `read_local_use` |
| C5 | `tables.rs` | `field_default`, `annotations` (module-wide applied sizes), `annotations_in` (one body in publication order), `lambda_sites` (discarded callback evidence) |

### Slice 5, C2 record

Family 5 reads calls, generic arguments, pack passes, candidates and cold queries from the body tree. In `values/operands.rs`, `SourceUse` keeps the owner, use and a shared reference to the immutable store. A trial or a deferred selection can keep an argument after the originating typer returns. The direct readers borrow the same occurrence as `Written`. The builder stores the argument-list origin in `Origin.arguments` even for `()`. `Origin.has_configuration` records braces on calls and unary and binary operators, including an empty configuration. Only the left, right and sole operand slots participate in the guard, sign and null checks. An undecided run keeps the decision at its original name and supplies operands from its selected arm (GEN-14).

Candidate order, `Mark`, `take_back`, the debug rollback check and `keep_flow` are unchanged. The pair cache indexes references from the call's own terms. A GEN-18 law answer follows its site through a trial. A TYPE-18 query identifies its declaration by owner and carries its own site even without a declaration. The query and FN-9 walks visit each term once, including when EXPR-15 shares a place. Each stops at its own boundary, an outer query or a nested lambda. The member and index readers keep their direct dispatch.

The dispatch reader excludes other shapes and graph and type-query reads before looking up a use for the closed-result cache. A retained `SourceUse` owns a shared reference so a delayed trial can walk its operands without borrowing the mutable typing environment. Its lookup key is the owner and use. The store reference stays: `term`, `at` and the other readers of an operand take the operand alone.

C3 replaces the remaining positional `parts()` reads of iterations, selections, projections, predicates and queries with their edges. The edge mode replaces the FN-19 name-form check in `forwarded_packs`. With operators, C3 gives a synthetic tie witness an explicit unwritten operand in place of the borrowed formal annotation.

C2 removes the four C1 call adapters. `constant_queries` now returns the use directly. The spelling and default adapters `constant_text`, `generic_default` and `default_at` leave `mixed.rs`. The remaining crossings are temporary.

| Slice | Boundary |
| --- | --- |
| C3 | `mixed.rs` adapts operator invocation, requirement evaluation and callback parameters, definitions and results. `requirements/solving.rs` converts operands for the requirement replay root and the format conversion probe. |
| C4 | `mixed.rs` adapts expression and endpoint dispatch, statement budgets, constant reads, names and arguments. `expressions.rs` still supplies `literal_use`, `read_local_use` and query operand dispatch. |
| C5 | `tables.rs` projects field defaults and cold queries with `project_operand`. It joins deferred, format and instantiation locations to their owners and returns GEN-17 annotations and call arguments in publication order. Before the indexes exist it streams the two tables. |

### Slice 5, C3 record

Family 6 reads the symbol identity, left and right operands and ordered configuration inputs from the application. EXPR-10 retains a configuration even when recovery left it empty. EXPR-13 keeps evaluation in written order. The logical chain reader respects grouping and the scalar short circuit. A deferred list can identify its application through its origin. Replay still leaves an unqualified undecided run deferred (#1629).

GEN-6 tie witnesses carry typed locals without written operands. Admission can inspect their types without reading a candidate's annotation as an argument. Only written calls reach replay and commitment. C3 also replaces the remaining positional reads listed in C2 with branch, iteration, projection, predicate and query edges. FN-19 reads the input mode and annotation edges, bringing the written-form count for `forwarded_packs.rs` to zero.

Family 7 reads conditions, quantifiers and requirement calls in their original owners. A missing condition is an insertion site and cannot supply a predicate. The same absence holds for an ownerless query. Relations and negation read named operands. Quantifiers use the stored binder, domain and body. Recovery keeps the written view arity and distinguishes a missing result after an arrow from an absent arrow. GEN-13 retains the direct query test (#1630). GEN-3 distinguishes a written type name from a reference to a value. The temporary table join returns annotations in publication order and leaves a test's nested declarations to their own checks.

Family 8 reads lambda parameters, results and captures by use. The builder keeps recovery sites in parameter lists. Only a lambda parameter introduces a name. When an open graph fails, the capture search finds the outermost statement or arrow containing each diagnostic's primary span. It follows local initializers and possible writes, keeping the resolution order of variable uses. Each trial charges that scope's stored written-node count. Exhaustion reports at that same scope, including a return that uses a callback bound earlier.

The twelve readers join the syntax check. The adapters for operator invocation, requirement checking and callback signatures leave `mixed.rs`. C4 still supplies expression, statement, capability, endpoint and evaluation dispatch. In particular, `callback_keys` and `check_callback_keys` carry only sites and locals across a callback body read. `check_callback_body` delegates statement typing. `gives_trace_use` and `compare_trace_uses` delegate trace checks. The remaining dispatch sites in `expressions.rs`, `node.rs` and `statements.rs` pass body uses into the converted readers. C5 owns the temporary location joins in `tables.rs`.

### Slice 5, C4 record

Family 9 reads the steps and tail of each region. A discarded expression keeps its statement origin for the ordinary reread allowance (EXPR-5, CTRL-10). A compound assignment reads the shared place once, then the right input of the update (EXPR-15). Selection follows the guard and arms, publishing a deferred CTRL-16 fault only in the selected branch. Iterations use their stored binders, domain and body.

Family 10 reads hooks, temporal inputs, capability captures and endpoint arguments in the same owner. Family 11 reads test, store and run roots separately. The builder saves the configuration site for an injection or run even when its braces contain no entries (RUN-6). TST-8 checks the enclosing statement through parentheses. Contextual tails strip a statement or argument wrapper at the same site (CTRL-10, EXPR-2).

Family 12 dispatches on the term and application head. Grouping forwards the fit one layer at a time (EXPR-1). Recovery keeps the inner operand's location or the unfinished group's span when no operand was written (ERR-9). A member or index still goes to its direct reader. Provisional types read generic arguments by owner and use.

C4 deletes `values/mixed.rs` and the literal and local adapters in `expressions.rs`. The graph instance reader takes contextual tails and labels as uses. The boundary now covers every file in `values/` except `env.rs`, `tables.rs` and `graph_instance.rs` (#1442). The new rows count seven written-form paths. In addition to the wrappers above, the sequence reader checks for a written block in the preorder range (CTRL-10) and `endpoints.rs` excludes recovered errors from the written generic arity (GEN-8).

### Slice 6, C5 record

1. The resolver publishes bindings once. The type reader keeps each annotation and application with its owner and term through trials and sorting. Publication order still determines diagnostics. The lookup provider and the typing environment join the boundary with zero written-form reads.
2. GEN-7 deferred uses retain the originating owner and use. The declaration owner keys the cached obligations. Whole-body facts name its body root. A full reread starts at body entry with the concrete signature, substitutions, callbacks, packs, constants and test candidates. A default projects only its subtree. The indexes use owner and written preorder. A changed result still triggers a fresh reading, and the structural instance key and making-root path are unchanged. The four new boundary rows have zero written-form reads.
3. Graph checks use the locals introduced inside each runtime branch and child loop (CTRL-14, CTRL-15). Constant dependencies, declaration checks, key and delta types, and ERR-16 blocks read stored terms and roots. The ten new rows include four written-form reads. Declaration checking distinguishes a missing enum number (ERR-9, TYPE-7) and keyed braces (EXPR-9, TYPE-5). Cycle checking distinguishes name occurrences from constructor heads in cold queries (TYPE-18, UNIT-13, GEN-14) and a bare named type for generic defaults (GEN-2).

All value readers are checked. HIR with only a report location still enters through the exact-site index. Slice 7 removes the temporary parser bridge and checks the remaining files.

### Slice 7, C6 record

`Program` shares the frozen `Arc<BodyStore>` with late readers. The builder drops node indexes as it lowers each owner. Its debug check walks the input independently and compares origins and exact-site answers by preorder. The bridge and `syntax.rs` are gone. C5 left no unused offset tables. Ordered public records still feed output and the exact-site index serves HIR locations.

Only the builder receives parsed files. Semantic passes use stored spans and the header path (UNIT-14). At the end of slice 7 the builder still attached file and owner roots for four outside accessors. Unit fixtures return stores or analysed programs to readers. Integration tests parse only in `tests/analyser/common/mod.rs`, including SDOC-9 examples.

The syntax check discovers every Rust file outside `src/body.rs` and `src/body/`. Its exceptions are exact lines for documentation text, test input and stack sizing. The rule 7 rows are unchanged. Macro bodies are tokens. The check counts `WrittenForm::` paths and checks literal imports and renames there. Review covers aliases inside macros (#1592, option b).

### Written consumers (#1653 V2)

`Program` now owns no parser roots. The verifier checks each owner directly during its input walk. The module records each `instantiate` item and error block as a file index and an owner ID. A test requires `Program: Send` and reads its written views after dropping the parser inputs.

`hgl_doc` builds SDOC-4 signatures from source slices, splitting at reference sites before normalizing line endings. SDOC-9 spelling comes from the owner's mapped source. `Comment::of_text` and the shared fence readers work on text. The driver takes RUN-6 labels, values and insertion sites from the store and still parses replacement expressions. Independent tests compare the views to their own parser inputs.

### Gates of a slice

**Mechanical boundary.** A check lists the converted files and grows with each slice. It fails if a listed file names `SyntaxNode` or `SyntaxKind`, uses rowan, the parser’s AST or its tokens directly, or reaches them through a renamed import or a re-export. After slice 7 the list is **all Rust in `crates/hgl_analyser`, tests included, except the builder module**, and the check requires zero matches; beyond today’s allowed line it allows only what #1443 gives `tests/`, listed line by line. Test fixtures enter through the builder. `documentation/` keeps no rowan reader (#1557). The same check covers `crates/hgl_doc/src` with one exact import for the text-based documentation helpers.

**Written-form counts.** Each family of slice 5 and each part of slice 6 reports its files’ counts. The rows were set before the rule: 315 reads in the 18 files of slices 2 to 4 on main `a416baf4`, and 2 in the three files of #1441’s family 1 (#1546).

**Gates and report.** Run `cargo fmt --check`, workspace Clippy and workspace tests with rollback assertions, `scripts/compare-emit.sh` for generated C++ and exit results, Core cases, runnable docs and the runtime/SDK gates. Report the tests actually run and skipped, release Core and depth-90 timings, stack use, peak memory while both representations are live, terms per written node, builds per owner and any unsupported rule.
