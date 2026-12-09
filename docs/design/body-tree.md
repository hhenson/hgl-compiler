# A desugared, untyped core for the analyser

The builder is the analyser’s sole reader of rowan. It lowers every surface form to the untyped core and records the written form and its token sites in the origin. All analyser passes, including the early constant reader, consume this representation. Preserve accepted and rejected programs, typed HIR, diagnostics and source locations throughout the migration. [#1254](/forge/hhenson/hgl-compiler/issues/1254)

## The body tree

At entry to `analyse_with_test_candidates`, the builder reads each parsed file and its mapped documentation fences. It emits file headers, imports, declaration descriptors and one immutable tree of core terms per source owner. Assembly groups file descriptors into modules. Declaration collection assigns semantic identities to owners. Neither operation requires the builder to resolve a name. The same body can subsequently be read with different bindings, expected types, flow states and instance inputs.

### The core vocabulary

| Form | What a reader gets |
| --- | --- |
| `Atom`, `Ref` | An untyped literal payload or a reference to resolve. Source names keep their qualification. Builtin type names and spec-defined operator identities can be designated directly. |
| `Apply` | A head and ordered input edges. A head can be a callable term, a core operator identity or an analyser primitive. Calls, projections, construction, type application and static queries use this one form. |
| `Region`, `Bind`, `Lambda` | Ordered steps and an optional tail, introduction of a lexical binding, and a callable scope. A region may be visited conditionally or more than once. It retains the enclosing function’s return target. |
| `Select`, `Iterate` | Selection among guarded regions and iteration of a region over a domain. They preserve branch scope, binder scope and evaluation order. The semantic reader decides static selection, runtime flow, graph composition or constraint evaluation. |
| `Leave`, `Gap` | An explicit transfer to a return target, or an unavailable input with its recovery children. A yield is a resumable effect. A valid omitted argument is absence from the call’s inputs. |

**Illustrative Rust sketch.** These are the complete term variants. Expressions and statements share IDs. An expression statement is a step edge, a block is a region, and a written type is an addressable root into these same terms.

```rust
struct OwnerId(u32);
struct TermId(u32);                           // local to an owner
struct OriginId(u32);                         // local to a source file or mapped fence
struct Use { term: TermId, at: OriginId }     // a written occurrence of a core term
struct BodyStore { files: Vec<FileHeader>, owners: Vec<OwnerBody> }
struct FileHeader {
    source: MappedSource,                     // source text, line table and fence mappings
    module: ModuleHeader, imports: Vec<Import>, items: Vec<OwnerId>,
    origins: Vec<Origin>,
}
struct OwnerBody {
    key: SourceOwner,                         // file, lexical parent and source ordinal
    declaration: Descriptor,                  // name, role, modifiers and attachments
    at: OriginId,
    roots: Vec<(Slot, Use)>,                  // body, signature, requires, defaults, etc.
    terms: Vec<Term>,
}
enum Term {
    Atom(LiteralPayload), Ref(NameKey),
    Apply { head: Head, inputs: Vec<Input> },
    Region { steps: Vec<Use>, tail: Option<Use> },
    Bind { slot: Binder, annotation: Option<Use>, init: Option<Use> },
    Lambda { params: Vec<Binder>, result: Option<Use>, body: Use },
    Select { subject: Use, arms: Vec<Arm> },
    Iterate { domain: Use, binders: Vec<Binder>, body: Use, collect: CollectionMode },
    Leave { target: ReturnScope, value: Option<Use> },
    Gap { surviving: Vec<Use> },
}
enum Head { Callable(Use), Identity(CoreName), Primitive(Operation) }
struct Input { role: Role, mode: ReadMode, value: Use, at: OriginId }
struct Arm { test: Match, body: Use, at: OriginId } // Boolean, label, default or static test
struct WrittenTypeSite { owner: OwnerId, root: Use }
struct Origin {
    form: WrittenForm,                         // catalogue in the lowering tables
    at: Location,                              // original file and half-open byte span
    tokens: Vec<(TokenRole, TokenSite)>,       // original spelling and byte span
    written_node_count: usize,
    source_order: u32,                         // original preorder, breaks equal-span ties
    wrapped: Option<OriginId>,                 // operand occurrence of an erased wrapper
    enclosing_scope: Option<OriginId>,         // enclosing written diagnostic/fuel scope
}
```

An owner ID indexes the store. File order and lexical preorder determine IDs before module assembly. A file header owns its origin table and orders its declarations. Slots distinguish parameter and return types, value/type arguments, requirements, defaults, fields, properties, effects and body roots. A descriptor carries declaration data such as a name, parameter modes, visibility or owning test and refers to these slots. Descriptors contain no executable syntax. Nodes, slots and input edges retain their own occurrences. For example, a call has an origin at the whole call, its labelled input has an origin at the argument, and the input’s value has its own origin.

The primitive heads cover aggregate and type construction, specialization, static queries and predicates, domain construction, storage and update, hook registration, publication/suspension, and test/run effects. Operation parameters include the callable phase of a function type. The table below names the operations. Related Core functions use their declared identities and the existing selector. `Apply` carries no selected overload, type or constant value. Roles distinguish positional, labelled, configuration, spread, generic and binder slots. Modes distinguish an ordinary value, a place, a type operand, a cold operand and a conditional region. Preserve the order of input edges even when binding permutes them into formal order. The order of candidate *trials* stays the typer’s. Sharing an ID does not authorize evaluating its effects twice.

**Origins survive many-to-one and one-to-many lowering.** For `(e)` the enclosing use and the operand point to one term through different origins. The outer origin links to the wrapped occurrence, so a bare-name rule sees the parentheses and a fault in the name can use the inner span. For a compound write, several core operations can point back to one assignment and its specific place, token and RHS. A generated temporary has an owner-local hygienic identity and a blame site at the source operation. Preserve wrapper occurrences, including a braced tail’s expression statement, in the source index. A missing child has an insertion site and zero written nodes. A recovered subtree has its original extent/count and readable children. `WrittenForm` records a finite tag and token roles. Consumers follow core edges for operands and consult origins for rules about spelling, diagnostic attribution and fuel. They never parse a source slice or navigate a shadow syntax tree.

### Worked example

```hgl
module demo
const fn apply(f: const fn(value: i64) -> i64) -> i64 => f(value: (1,)[0])
```

The slice 1 golden prints owners in source order, then roots in slot order and terms in first-visit preorder, reserving the parent’s ID before its children. Inline the relevant origin as `WrittenForm@start..end/count`, with byte offsets in the original file. Token sites carry spans. The compact view omits empty input lists and unreferenced wrapper records. The full origin fixture checks those records too.

```text
owner o0 demo.apply file=0 FnDecl@12..86/20 name="apply"@21..26
  param[0] "f"@27..28 type=n0
  result=n3 body=n4
n0 Apply type(Function) FunctionType@30..57/6 mode=const
  param "value"@39..44 -> n1   result -> n2
n1 Ref builtin(i64) ScalarType@46..49/1
n2 Ref builtin(i64) ScalarType@54..57/1
n3 Ref builtin(i64) ScalarType@62..65/1
n4 Region ArrowBody@66..86/9 arrow="=>"@66..68 steps=[] tail=n5
n5 Apply callable(n6) Call@69..86/8
  labelled "value"@71..76 -> n7 Arg@71..85/5
n6 Ref lexical(f) Name@69..70/1
n7 Apply identity(getitem_) Index@78..85/4 open="["@82..83 close="]"@84..85
  base -> n8   key -> n10
n8 Apply aggregate(product) Tuple@78..82/2 comma=","@80..81
  positional -> n9
n9 Atom integer("1") Integer@79..80/1
n10 Atom integer("0") Integer@83..84/1
```

Resolution binds `n6` to `f`. The type reader publishes its callable signature at `n0` and the three written `i64` sites. Typing follows `n4.tail` to `n5`. Its labelled edge matches the formal of `n0`. At `n7` the projection reader sees a product with one entry and constant index zero (EXPR-7, GEN-19). It checks the projected `i64` against the formal. FN-7 checks the call’s result against `n3`. The index, tuple and arrow survive as origins on `Apply` and `Region`. Their sites distinguish a bad index, a bad call label and an exhausted arrow scope. Existing accepted, rejected and unread cases remain the baseline.

```mermaid
flowchart TD
    P["Parser output · rowan and mapped fences"] --> B["Builder · sole analyser reader of rowan"]
    B --> U["File and declaration records · untyped core · origins"]
    U --> A["Assemble, declare, import and resolve"]
    U --> S["Forms, phase classification, written types, laws and signatures"]
    U --> C["Early constant reader · port in constant.rs"]
    A --> S
    C -->|"facts requested by the current pass"| S
    U --> T["Lexical typing and instance reads"]
    S --> T
    T --> H["Typed HIR · checked instance set"]
    P -.-> X["Outside analyser · #1043 retires Program/ModuleFile.syntax for hgl_doc and driver run-config"]
```

## Surface-to-core lowering

Each row gives its `WrittenForm` tags (or tag family) and the sites the builder must record. Punctuation that matters to a rule stays available even if the corresponding wrapper disappears. Normalization describes the *input* to a check. Enabled operations and diagnostic codes still follow the pinned spec/Core and the current implementation’s coverage. [Parser node inventory](../../crates/hgl_parser/src/kind.rs) · [Pinned grammar mirror](../../crates/hgl_parser/tests/fixtures/grammar.ebnf) · [Rule ledger](../rules.md)

### Values, calls and places

| Surface forms | Lowering | Rule and origin evidence | Diagnostic risk |
| --- | --- | --- | --- |
| Integer, float, string/text block, boolean, null, duration, tenor, temporal literal | `Atom(payload)`. Keep integer magnitude until the expected type or unary-minus rule is known. | EXPR-5, LEX-7, LEX-25, TYPE-2, TYPE-14, TYPE-17. `Integer/Float/String/TextBlock/Bool/Null/Duration/Tenor/Temporal` and raw literal site. | Fixing `1` to i64 early rejects a valid f64 context. Keep invalid literal and mapped text positions. |
| Bare/qualified name, explicit or implied enum member | `Ref(path)`, projection of an explicit base, or member lookup with an expected-type receiver. Enum construction uses ordinary application. | UNIT-2, UNIT-10, TYPE-7, EXPR-5. `Name/Qualified/Member/ImpliedMember`, segments, qualifier, dot and member. | Alias failure, unknown field and missing enum context have different codes and sites. |
| Group, empty/singleton/multiple tuple, entry pair | Group reuses its operand. Tuple and pair use product construction with ordered entries. | EXPR-1, EXPR-8, EXPR-9, GEN-14. `Group/Tuple/Pair`, delimiters, comma or colon and each element. | A singleton is distinct from grouping. A bare-name-only rule can reject the grouped spelling even when its term is identical. |
| Bracket values, pairs, empty brackets, dense/timed traces, `_` cell | `Apply(aggregate, inputs)` with ordered entries or pairs. A hole supplies an absent-entry atom. Expected type and test context select the aggregate interpretation. | EXPR-5, EXPR-9, TST-3, TST-6, TST-7. `Sequence/Pair/Hole`, brackets, entry positions, colon and underscore. | Do not choose list over set/dict/trace during building. Absent, zero and null differ. |
| Braced set, keyed braces, empty `{,}`/`{:}`, bare key versus expression key, block | Aggregate construction with entry edges, or a `Region` for a block. A bare key supplies an addressable name occurrence that can furnish a field label or an expression. | EXPR-5, EXPR-9, TYPE-5, CTRL-9, CTRL-10. `Set/Keyed/BareKey/ExprKey/BracedBlock`, braces, comma, colon and key. | A duplicate key, set member and field have different reports. Avoid a spurious lookup diagnostic for a field label. |
| Plain or generic call/construction, explicit function reference, ambiguous angles | Callable `Apply`, specialization with generic slots, or a binding-dependent static `Select` between core applications/comparisons. A reference with generic arguments specializes without invoking. | GEN-8, GEN-14, LEX-27, FN-17. `Call/GenericApply/FunctionRef/AmbiguousAngles`, name, angle boundaries, attachment, commas and parentheses. | Preserve the accepting interpretation and diagnostic ownership. A comma can belong to the enclosing argument list under the comparison reading. |
| Positional, labelled, spread, omitted, configuration and generic arguments | Ordered `Input` edges with roles. Omitted slots have no edge. Empty parentheses, empty brace configuration and parenthesized options retain their delimiter sites. Forwarded packs and generic substitutions remain unresolved until the signature is known. | EXPR-2, EXPR-10 to EXPR-13, FN-8, FN-18, FN-19, GEN-8, GEN-14. `Arg/Spread/Config/GenericArg`, label, colon, ellipsis, braces/angles, occurrence order. | Reordering the operands changes first failure. Preserve duplicate labels, misplaced configuration and the defining site of a default. |
| Named, qualified, specialized or anonymous callback, optional parameter/result annotations | `Ref`, specialization or `Lambda` over binders and a region. | FN-7, FN-14, FN-17. `Name/Qualified/FunctionRef/Lambda/Param/Result`, name, modifier, colon, arrow and captures’ use sites. | Treating a reference as an invocation loses callback context. Preserve forbidden captures and trial diagnostics. |
| Unary and binary symbols, comparisons including spaceship, optional configuration | `Apply(identity, ordered inputs)`, e.g. `neg_` and `add_`. For binary symbols emit left, configuration, right. For unary symbols emit configuration, operand. A named call retains EXPR-2 order. | EXPR-1, EXPR-10 to EXPR-13, GEN-4. `Prefix/Infix/ConfiguredSymbol`, operator and option labels/values. | Preserve operator blame, associativity, minimum integer and which error occurs first. |
| Boolean conjunction, disjunction and negation, symbol versus named call | Logical identity application. A conditional RHS region preserves short circuit and guard facts for value code. Graph typing can select the logical operation over connections. | EXPR-6, EXPR-13, GEN-5. `Prefix/Infix/NamedCall`, operator or callee name, links and grouping boundaries. | An eager argument read can reject a guarded payload or change graph selection. |
| Index, field, child endpoint, pack entry or projection inside a place | Address a base and key once. In value-use context apply `getitem_` or `getattr_` with an index or a member-name literal. In place context reuse the same base/key path for the update. | EXPR-7, GEN-17, GEN-19 to GEN-21, ERR-6, ERR-14. `Index/Member`, brackets/dot, base, key/name. | Preserve bounds, strict dictionary reads and child versus whole-payload checks. A const tuple index is judged at the written key. |
| `str`, `bytes`, `any`, `error(...)`, `delta<T>(...)` | Constructor application with type and labelled payload inputs. | LEX-10, TYPE-8, TYPE-16, ERR-4. `TypeCall/DeltaConstructor`, keyword, type, field labels. | Keep current unread paths and distinct missing-message, bad-label and delta-overlap reports. |
| Contextual result/capture calls, endpoint/activity, capability, formatting, pack-view and law calls | Apply a reference or reserved operation to role-tagged operands. Classify name-dependent operations after resolution. | ERR-2 to ERR-4, ERR-7, ERR-13, TIME-4, TIME-8, TIME-9, FMT-3, GEN-9, GEN-10, GEN-18. `Name/Qualified/Call/GenericApply`, callee, bare operand, label, pattern span. | Respect reserving and qualification, result context, phase, required bare names and the failing format site. Preserve the individual `ok`, `err`, `is_ok`, `is_err` and `capture` rules. |
| `type(e)`, `Type` as an argument, ordinary `const(name)` | Type query is `Apply(static type query, cold e)`. `Type` uses a kind-dependent reference. `const(name)` follows ordinary call lookup. | TYPE-18, GEN-14, FN-5. `TypeQuery/GenericArg/Call`, keyword/name, parentheses and entire operand. | Check a cold operand without executing it or creating a value dependency. Preserve deferred queries, cycle checks and the operand’s own faults. |
| Half-open range, list or pack comprehension, pack-key membership | Construct a range/domain, `Iterate` with an element or keyed collector, or apply a membership predicate. | EXPR-16, EXPR-17, FN-19, GEN-17, CTRL-16. `Range/ListLoop/PackLoop/PackMembership`, range token, binder, domain, key and yielded expression. | Preserve fixed sizes, key kinds, phase limits and guarded faults on an unselected pass. |

**GEN-14 seam.** For an ambiguous token run the builder records shared core operands, origins and both parser-admissible continuations. At a comma boundary the choice ranges over the affected input sequence of the enclosing application. Resolve once from the name binding, attachment and generic-slot kind, then visit only the chosen continuation for typing. Today the parser commits an `UndecidedConstructor` and discards its successful comparison probe. Expose the probe’s comparison grouping and comma boundaries to the builder as parser metadata. Slice 1 must show that these suffice to produce both readings without a second parse. For `f(a<b,c>(d))`, the alternatives apply `f` to one constructor or to two comparisons. Share common operands by occurrence, including across nested choices. Reserved names keep their present decision, and an unresolved name keeps its unresolved result. Only the chosen path may publish typing diagnostics. Where today’s chosen reading yields unread HIR, retain that outcome. Fully desugaring the input does not implement the outstanding language cases.

### Control, declarations and written types

| Surface forms | Lowering | Rule and origin evidence | Diagnostic risk |
| --- | --- | --- | --- |
| Arrow/block function body, block with or without tail, expression statement, bare/valued return, absent/native body | `Region(steps, tail)`, `Leave(target, value?)`, or absence of a body slot. Tail interpretation depends on the enclosing signature. | FN-7, CTRL-5, CTRL-10, SOURCE-4, NATIVE-3. `ArrowBody/BracedBlock/ExprStmt/Return/Native`, arrow, braces, tail or return site. | Inserting an unconditional return changes discard and fallthrough. Preserve the written scope chosen for fuel. |
| `let`, `var`, with/without annotation or initializer | `Bind` with storage policy and optional roots. Definite assignment and nullable initialization are judged by the reader. | EXPR-3, EXPR-4, CTRL-11. `Let/Var`, binder, type and initializer sites. | Inventing a default can hide an unassigned read or change a binding’s category. |
| Rebinding, field/index write, compound or configured assignment | Apply a store to a place or use `setattr_`/`setitem_`. Compound updates take the place and RHS once. Ordinary value dispatch uses the EXPR-18 identity, e.g. `iadd_`; connection rebinding follows the graph read/operation/write rule. | EXPR-3, EXPR-14, EXPR-15, EXPR-18, FN-15, GEN-20, GEN-21. `Assign/CompoundAssign/Member/Index`, root, path, operator, config and RHS. | A textual expansion can read or evaluate an index twice, use the wrong operator or report an immutable place at a generated name. |
| If, else-if, omitted else, switch with case labels/default | `Select` over the subject and ordered regions. Arm order and the absence of a default encode fallthrough. An else-if is a nested selection. A case region inherits the enclosing switch block’s binding scope (UNIT-12). | CTRL-1 to CTRL-6, CTRL-10, CTRL-13 to CTRL-16. `If/ElseIf/Switch/Case/Default`, selector, labels, branch boundaries and tail. | Type constant labels before comparing them. Preserve nullable outcomes, duplicates, return coverage and unselected-branch suppression. |
| `for` with one/two binders, range/collection, `while` with/without guard | `Iterate` with an iterable domain or a repeated guard region and no collector. A missing optional guard yields an always-open domain. | CTRL-7, CTRL-8, CTRL-12, CTRL-15, CTRL-16, EXPR-16. `For/While/IterationPattern`, binders, domain, guard and block. | A condition must be reread on each value-code iteration. Preserve phase constraints and the unrolled binder’s location. |
| State, cache, inject and configuration, start/stop/when with optional guard, source yield | `Bind` storage, apply capability lookup, register a hook region and optional guard, or apply resumable yield with time and publication inputs. | FN-2, FN-9, TIME-3 to TIME-9, SOURCE-1 to SOURCE-4. `State/Cache/Inject/Start/Stop/When/Yield`, keyword, name, initializer, guard, time/value. | A state initializer, an unguarded read or an out-of-phase publication must be reported at its own site. |
| Tests, integration tests, test context/helpers, documentation fences, assert/raises, eval/run, application store/run | Owner/test-scope descriptors with region roots. Apply assertion, protected assertion or run effects, retaining target, mode, configuration and trace roots. | SDOC-9, TST-1 to TST-5, TST-10 to TST-14, TST-17, UNIT-14, RUN-1, RUN-6. `Test/Integration/Fence/TestContext/Assert/Raises/Eval/Run/StoreItem`, owner, code, call, mapped tokens. | Preserve rejection omission, test-candidate scope, ordered trace checks and quoted diagnostics in the original comment. |
| Named/qualified or scalar type, tuple/list/set/dict/window, signal/endpoint/atomic/result/error/delta, nullable suffix, pack member, strip-null and size arguments | Builtin or lexical `Ref`, or type-constructor `Apply` with ordered type, value and extent slots. Nullable wraps the preceding term. `unbounded` has an atom distinct from an omitted slot. | TYPE-1, TYPE-3, TYPE-9 to TYPE-16, GEN-3, GEN-13, GEN-17. `TypeName/TypeApply/Nullable/PackMember/StripNull/Extent`, name, nested args, suffix, key, size. | Preserve the particular nested type, wrong extent, nullable boundary or instance-dependent pack key. |
| Ordinary/const/var/ref/function parameters, configuration params, positional/named/reflected packs, exclusions/cardinality, generic type/value/pack params, optional/ref result | Descriptor or lambda binders with passing/pack policies. Build function types with parameter and result input slots. Bounds, exclusions and defaults have addressable roots. | FN-5, FN-8, FN-15 to FN-19, GEN-1, GEN-13, GEN-17. `Param/ConfigParam/FunctionType/GenericParam/Pack/Cardinality/Result`, modifiers, labels, bounds, arrow. | Preserve duplicate or misplaced modifiers, default placement, pack cardinality and callback signature diagnostics. |
| Module/application, parts, imports/aliases, named declarations, export/impl/native roles, native property/contract hooks, annotations and attached documentation | File, import, owner and binding descriptors with ordered slots. Native hook declarations are effect contracts. Documentation and annotation keys use mapped source records. | UNIT-1 to UNIT-5, UNIT-10, UNIT-12, UNIT-14, GEN-4, NATIVE-2, NATIVE-3, ERR-10, SDOC-3. `Module/Application/Part/Import/Decl/NativeContract/Annotation/Doc`, path, modifiers, name, hook and attachment sites. | Preserve file/import and duplicate-declaration order, native pairing, omitted owners and warning/documentation ownership. |
| Constant, parameter/generic/field defaults, struct base/field introduction or override, enum number, property domain/identity, explicit instantiate or hole | Introduce owner/field slots with initializer roots, bind base references, record property predicates, or apply specialization to a materialization root. | UNIT-7, UNIT-8, UNIT-13, TYPE-3 to TYPE-7, GEN-8, GEN-9, GEN-13. `Const/Default/Base/Field/Override/EnumMember/Property/Instantiate/Hole`, name, equals, domain, generic and placeholder sites. | Retain defining scope, declaration-time errors, distinct constant identities and the original fault path to a requested instance. |
| Requirement negation/grouping, and/or, equality/membership/is, sets/categories, boolean term, constraint call with argument modes or result, each/any | Reference, predicate application, static selection or quantified iteration. Groups alias their operand. A result annotation is an input to a callability check. | GEN-3, GEN-10, GEN-15 to GEN-18. `Requires/Relation/Predicate/ConstraintCall/Quantifier/Group`, operator, bare operand, quantifier binder, argument modifiers, result arrow. | Preserve short-circuit evidence, membership alternatives, forbidden predicate results and the diagnostic scope of each binder. |
| Missing required child, invalid token run, recovered subtree versus valid empty form | `Gap(surviving)` or a gap edge with a precise insertion site. Valid empty regions/aggregates retain their normal forms. | ERR-9 and enclosing rule. `Missing/Recovered`, expected insertion or skipped range plus intact sibling sites. | Leave parser recovery reports intact, avoid duplicate semantic errors and keep checking later siblings. |

## Source identity, lifetime and diagnostics

The builder keeps one store for each file set, including source text, line tables and fence token mappings from #1253. The final `Env` tables `bindings`, `written` and `calls` key by owner and use site. Only migration joins use source offsets. A read carries the originating use beside the typed value through trials, deferred requests and obligations. The public typed HIR layout stays independent of these indices. During migration #1039 step 4’s sorted owner index must reproduce `Typer::node_at`’s outermost exact-span choice, including equal spans and misses.

Freeze the store as `Send + Sync`. Ownership lasts through the last instance that can borrow it, including the post-analysis requests that lowering makes today and future instances of cached Core. The parser owns syntax errors. Semantic passes retain their diagnostic order, category, code, message, notes, related spans, deferred warnings and guarded CTRL-16 faults. Under `Mark`/`take_back`, a discarded reading discards its effects with the existing rollback and `keep_flow` exceptions.

**Both consumers of reading fuel count original syntax.** Store the original descendant count on every written root and statement, including declaration, arrow, node declaration and hook scopes, before desugaring. Generated terms add no fuel allowances or charges. Ordinary rereads retain the saturating `10_000 + 16 * written_count` budget, `begin_construct` nesting, existing charge points, speculative suppression, the one exhaustion report surviving rollback and the following statement’s independent budget. For callback capture search, use source preorder and span containment to select the first eligible enclosing written scope (including arrows) or the declaration fallback. Charge each distinct alternative `max(1, written_count)` from that scope’s allowance. Both paths retain the same diagnostic anchor. The exhaustion report is local and cites EXPR-5. Retain `reading.limit` throughout this migration. [Construct allowance](../../crates/hgl_analyser/src/values.rs) · [Capture search](../../crates/hgl_analyser/src/values/callback_phases.rs)

## Sequencing, size and migration

Implement the seven slices in order in Chain A’s W3 window. Their prerequisites are #1039 steps 2–4 followed by #1040 steps 1–3 and its instance-output stage. #1039 step 1 and the six #1252 splits are complete. Preserve the separation of environment, modes, flow, results, solver and selection. One author owns the shared-file sequence. The controller schedules intervening fixes between slices.

- **#1039 and the #1249 spike.** A use ID replaces only the node in a call-scoped memo key. Include expected type, membership alternative, flow, modes and other observed inputs. The incomplete key rejected `score([value])` across `T in {i64, f64}`. Reuse requires a pure read or effects applied once at commit. The discarded literal-fit cache reduced conformance reads from 71 to 47 and core_conformance from 460 to 355, with a baseline statement maximum of 19. Eight-deep nullable/list stopped exhausting fuel. The 40-deep wrap and the 13-deep resultless callback still exhausted it. Cached mode had workspace tests only. Reuse the recorder at `468aac7902257d98409b27e8dac199d9e8772291`, keeping the prototype off main. Measure #821’s nesting curve independently of the partial-type/inference-variable pilot.
- **#1040.** The instance key is independent of local term IDs. An obligation carries its owner, originating use, and the region entry flow supplied by #1040. Read with the concrete signature, substitutions, functions, packs, constants, requirement answers and test scope. Preserve declaration-time checks, changed-result rereads, and GEN-7’s fault site and path to the making root. Lowering consumes the checked instance set. Recheck instance-dependent regions under their concrete inputs.
- **#1041.** Port `constant.rs` to the same core during #1254. Its input is an owner/use, expected type and existing constant scope. Resolve module initializers and dependencies through descriptor roots, preserve cycle detection, caches, failure versus unevaluated values, and defer TYPE-18 at the current points. `read/applications.rs` passes value/default roots directly to `constant::typed` and `constant::read`. Keep the same arithmetic, equality and set of evaluable forms. #1041 later replaces this port with its evaluator over typed HIR.
- **#1043.** The remaining syntax contract is outside analyser computation. `Program`/`ModuleFile.syntax` may temporarily carry opaque parse input for outside callers. Keep the compatibility accessors and any rowan-typed signature in the builder module. Analyser passes use the recorded path, range, header or body ID. #1043 removes external reachability, including `hgl_doc::extract` and the driver’s run-config replacement, and owns final program layout, sharing and Core caching. No analyser pass waits for that cleanup to stop reading rowan.

**Decisions deferred to other issues.** The following decisions remain open outside the migration. All seven slices can proceed under the rules above once their Chain A dependencies land.

- [#1039](/forge/hhenson/hgl-compiler/issues/1039) tracks a typed HIR arena and solver. Revisit only if the partial-type pilot preserves acceptance and diagnostics at no greater cost.
- [#1040](/forge/hhenson/hgl-compiler/issues/1040) tracks instancing by substitution alone. The body tree supplies the reads required by GEN-7 and the other instance-dependent rules.
- [#1444](/forge/hhenson/hgl-compiler/issues/1444) tracks reconsideration of the reading bound after #1039. Both readers use the specified budgets in every slice.

**Migration baseline.** At compiler revision `b74ab3fc`, a whole-word count of `SyntaxNode` and `SyntaxKind` in `crates/hgl_analyser/src/**/*.rs` gives 2,261 occurrences in 69 of 88 Rust files, including imports and comments.

| Files at the design baseline | Occurrences | Files with matches |
| --- | ---: | ---: |
| `values.rs` and `values/` | 1,341 | 46 |
| `resolve.rs` | 149 | 1 |
| `constant.rs` (3,632 lines to audit) | 105 | 1 |
| `read.rs` and `read/`, including scan and applications | 309 | 6 |
| `phases.rs`, `forms.rs`, `laws.rs` | 85 + 40 + 40 | 3 |
| `signatures.rs` and `signatures/` | 30 | 2 |
| Other analyser files | 162 | 10 |

The table gives a lower bound on affected files. For example, `assemble.rs` traverses parser AST wrappers without naming either counted type. Recount on the implementation base after #1040. Measure peak memory while both representations are live, generated terms per written node and repeated checks of ambiguous continuations.

### Implementation issues

Each slice follows the preceding issue in the table and uses the acceptance checks below.

| Slice and issue | Change and exit check |
| --- | --- |
| 1. Producer and reference results ([#1437](/forge/hhenson/hgl-compiler/issues/1437)) | Build the core and descriptors beside the old paths, including mapped fences, all written counts and recovery records. Builder unit tests and text goldens cover every lowering family and recovery shape. In debug, compare counts and the site index with rowan/`node_at` across the suite and corpus. Assert `Send + Sync` and one build per owner. Add a deterministic test-only `dump-typed-bodies` comparator usable on both revisions. |
| 2. File and declaration readers ([#1438](/forge/hhenson/hgl-compiler/issues/1438)) | Make assembly, declaration collection, imports, documentation checks and body/name resolution consume the new file/owner records. Maintain stable module/test order, `ParsedFile.omit`, fallback source text and prelude lookup. Publish binding decisions by use site. |
| 3. Header and phase passes ([#1439](/forge/hhenson/hgl-compiler/issues/1439)) | Move `forms`, `phases::classify`/phase checks, `laws`, `signatures` (including native contracts) and their consumers to descriptor slots, core edges and origin queries. Preserve the existing diagnostic schedule even when a converted pass follows an unconverted one. |
| 4. Types and early constants ([#1440](/forge/hhenson/hgl-compiler/issues/1440)) | Move `read` and its scans/applications, `constant.rs`, dependent type queries and cycle/dependency readers together at their common interfaces. `read/scan.rs` enumerates written-type roots in original order, including nested body annotations. Verify forward references, enum/size/defaults, deferred cold queries and faults. |
| 5. Lexical typing families ([#1441](/forge/hhenson/hgl-compiler/issues/1441)) | Migrate literals, aggregates, calls, operators, places, blocks/control, hooks, test/run, requirements and selection in dependency order. Use the same family reader for a lexical or concrete environment. Preserve trial order and keep one publisher for each diagnostic. |
| 6. Instances and remaining readers ([#1442](/forge/hhenson/hgl-compiler/issues/1442)) | Switch #1040 obligations to owner/use IDs. Port remaining consumers including `declared`, `key_types`, `type_values`, cycles, helper scans and late materialization. Check full- versus regional-instance reads, root reports and test scopes. |
| 7. Remove migration joins ([#1443](/forge/hhenson/hgl-compiler/issues/1443)) | Remove offset joins and mixed-reader bridges. Preserve outside API compatibility at the builder edge. Fail the whole-analyser gate and the slice if any other reader retains or reopens input syntax. |

### Acceptance evidence

**Mechanical boundary.** Accumulate converted files in the check at each slice. The final check searches **all Rust in `crates/hgl_analyser`, including tests, excluding only the builder module** for the identifiers `SyntaxNode` or `SyntaxKind`. Require zero matches. Include checks for direct rowan, parser AST/token access and renamed imports or re-exports that permit equivalent traversal. Keep input traversal and parser-facing compatibility declarations in the builder. Verify separately that external consumers can still use those handles until #1043. Test fixtures use its entry point. External output handles remain opaque to analyser code. Exercise analysis with parse handles inaccessible to passes after building.

**Validation per slice.** Compare the immediate parent and candidate at identical toolchain and spec/Core pins. Diff `dump-typed-bodies` with `diff -u` for lexical and concrete HIR, selected callees, types and locations. Compare accept/reject and the full ordered diagnostics. Include grouped/bare operands, both GEN-14 decisions, short-circuit versus graph reads, a cold field type query and a cyclic constant, #681/#734, test-only candidates, recovery and equal spans. Check an ERR-2 report quoting `written_label` in a runnable fence. Exhaust capture search in an arrow body and check its single report and the following statement. Repeat #1249’s table (totals, max, p95, p99 for lexical/instanced Core, conformance, rejections and core_conformance), #821’s nesting curve and all three adversarial depths.

Run fmt, workspace Clippy and workspace tests with rollback assertions, `scripts/compare-emit.sh` for C++ and exits, Core cases, runnable docs and runtime/SDK gates. Report the actual scope and skips, release Core and depth-90 timings, stack and peak memory, builds per owner and any unsupported rules. This representation change preserves the current coverage recorded in the rule ledger.
