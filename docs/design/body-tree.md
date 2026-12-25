# A desugared, untyped core for the analyser

This is the implementation specification for #1254. It replaces the analyser’s reads of the parser’s rowan tree with one desugared, untyped tree of core terms for each source owner. Seven slices implement it (#1437 to #1443).

## Rules

1. **One reader of rowan.** The builder is the only code in `hgl_analyser` that reads the parser’s tree. Every other pass reads the builder’s output. That includes assembly, declaration, resolution, `forms`, `phases`, `read`, `laws`, `signatures`, the early constant reader, typing and instance reads.
2. **Full desugaring.** Every surface form lowers to the core vocabulary below. No core variant stands for a surface form.
3. **The written form lives in the origin.** A rule that judges how something was written reads the origin’s `WrittenForm` and token sites. No reader parses a slice of source text or walks a shadow syntax tree.
4. **The early constant reader is ported.** `constant.rs` reads the core. #1041 later replaces the port with its evaluator over typed HIR.
5. **Nothing observable changes.** Each slice preserves the accepted and rejected programs, the typed HIR, every diagnostic (order, category, code, message, notes, primary and related spans) and both reading budgets. This is a change of representation. It implements no rule and changes no entry in the [rule ledger](../rules.md).
6. **The store is frozen.** After building it is immutable and `Send + Sync`. IDs are local to their owner.
7. **A reader selects on the term.** A reader selects on the term and its head. It reads `WrittenForm` only for a rule that judges the written form (EXPR-1 grouping, GEN-14, TYPE-18 and the rest of the “Rule and origin evidence” inventory below), and cites the rule in a comment there. `body/boundary.rs` counts each converted file’s `WrittenForm::` reads, and a count may only fall (#1552).

## The body tree

At entry to `analyse_with_test_candidates`, before assembly, the builder reads each parsed file and its runnable documentation examples. It emits file headers, imports, declaration descriptors and one immutable tree of core terms per source owner. A source owner is a declaration, a named test (a runnable documentation example included), an application’s store or run statement, or an explicit `instantiate` item. Assembly groups file descriptors into modules. Declaration collection assigns semantic identities to owners. The builder resolves no name. The same body can then be read with different bindings, expected types, flow states and instance inputs.

### The core vocabulary

| Form | What a reader gets |
| --- | --- |
| `Atom`, `Ref` | An untyped literal payload or a reference to resolve. Source names keep their qualification. Builtin type names and spec-defined operator identities can be designated directly. |
| `Apply` | A head and ordered input edges. A head can be a callable term, a core operator identity or an analyser primitive. Calls, projections, construction, type application and static queries use this one form. |
| `Region`, `Bind`, `Lambda` | Ordered steps and an optional tail, introduction of a lexical binding, and a callable scope. A region may be visited conditionally or more than once. It introduces no return target: a `Leave` inside it names the enclosing `Lambda` or owner. |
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
    Bind { slot: Binder },                    // Binder: name site, storage policy, type and initializer
    Lambda { params: Vec<Binder>, result: Option<Use>, body: Use },
    Select { subject: Option<Use>, arms: Vec<Arm> },   // no subject for a static choice
    Iterate { domain: Use, binders: Vec<Binder>, body: Use, collect: CollectionMode },
    Leave { target: ReturnScope, value: Option<Use> },
    Gap { surviving: Vec<Use> },
}
enum Head { Callable(Use), Identity(CoreName), Primitive(Operation) }
struct Input { role: Role, mode: ReadMode, value: Use, at: OriginId }
struct Arm { test: Match, body: Use, at: OriginId } // Boolean, label, default or static test
struct WrittenTypeSite { owner: OwnerId, root: Use } // key of the type reader's results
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

An owner ID indexes the store. File order and lexical preorder determine IDs before module assembly. A file header owns its origin table and orders its declarations. Slots distinguish parameter and return types, value/type arguments, requirements, defaults, fields, properties, effects and body roots. A descriptor carries declaration data such as a name, parameter modes, visibility or owning test and refers to these slots. Descriptors contain no executable syntax. A `Binder` carries the name’s site and its policy: `let`, `var`, `state` or `cache` storage, a parameter’s passing mode, or a pack’s cardinality. A `NameKey` is `builtin(keyword)` or `lexical(path)`, the path as written. The type reader publishes each written type by its `WrittenTypeSite`. Nodes, slots and input edges retain their own occurrences. For example, a call has an origin at the whole call, its labelled input has an origin at the argument, and the input’s value has its own origin.

A head names a Core identity wherever pinned Core declares one for the operation (`add_`, `neg_`, `getitem_`, `getattr_`). A primitive is used only where pinned Core declares none. The primitives are aggregate construction (`product`, `sequence`, `braces`), type construction (one per type constructor, `Function` with its callable phase among them), `specialize`, the static type query, requirement predicates, range construction, `store`, capability lookup, hook registration (`start`, `stop`, `when`), `yield`, `assert`, `raises`, `eval`, `run` and `instantiate`. Slice 1 fixes the list. A head changes how a reader finds its operands. It switches no reader: each form is typed where it is typed today. An operator symbol goes through the selector as now. An index or member projection keeps its direct reader, with the constant-index check and the `Index` or `Member` HIR, until GEN-19 is implemented. `Apply` carries no selected overload, type or constant value. Roles are positional, labelled, configuration, spread, generic and binder, plus the named operand slots a primitive defines, such as the `base` and `key` of a projection and the `param` and `result` of a function type. Modes distinguish an ordinary value, a place, a type operand, a cold operand and a conditional region. Preserve the order of input edges even when binding permutes them into formal order. The order of candidate *trials* stays the typer’s. Sharing an ID does not authorize evaluating its effects twice.

**Origins survive many-to-one and one-to-many lowering.** For `(e)` the enclosing use and the operand point to one term through different origins. The outer origin links to the wrapped occurrence, so a bare-name rule sees the parentheses and a fault in the name can use the inner span. For a compound write, several core operations can point back to one assignment and its specific place, token and RHS. A generated temporary has an owner-local hygienic identity and a blame site at the source operation. Preserve wrapper occurrences, including a braced tail’s expression statement, in the source index. A missing child has an insertion site and zero written nodes. A recovered subtree has its original extent/count and readable children. Consumers follow core edges for operands and consult origins for rules about spelling, diagnostic attribution and fuel.

**`WrittenForm` is a closed catalogue.** Each parser node kind in [`kind.rs`](../../crates/hgl_parser/src/kind.rs) has a tag, named after the kind without a trailing `Expr` or `Stmt` (`FnDecl`, `ScalarType`, `Call`). An application’s file-level items are the exception, because `RunStmt` would collide with `RunExpr`: `RunStmt` is `RunItem` and `StoreStmt` is `StoreItem`. A kind whose rules depend on its token has one tag per token class (`Integer` and `Float` for `Literal`). `Missing` and `Recovered` have no node kind. The lowering tables name tags by family, so `Decl` stands for every declaration kind and `TypeName` for the scalar and named types. Slice 1 fixes the catalogue, and its test fails on a node kind that has no tag or no golden.

### Worked example

```hgl
module demo
const fn apply(f: const fn(value: i64) -> i64) -> i64 => f(value: (1,)[0])
```

The slice 1 golden prints owners in source order, then roots in slot order and terms in first-visit preorder, reserving the parent’s ID before its children. Inline the relevant origin as `WrittenForm@start..end/count`, with byte offsets in the original file. Token sites carry spans. A `Ref` prints its `NameKey`. An `Apply` prints its head as `callable(term)`, `identity(name)` or the primitive with its parameter, and each input as its role, label and value. The compact view omits empty input lists and unreferenced wrapper records. The full origin fixture checks those records too.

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

Resolution binds `n6` to `f`. The type reader publishes its callable signature at `n0` and the three written `i64` sites. Typing follows `n4.tail` to `n5`. Its labelled edge matches the formal of `n0`. At `n7` today’s index reader sees a product with one entry and constant index zero (EXPR-7) and produces the same `Index` HIR. It checks the projected `i64` against the formal. FN-7 checks the call’s result against `n3`. The index, tuple and arrow survive as origins on `Apply` and `Region`. Their sites distinguish a bad index, a bad call label and an exhausted arrow scope. The counts are the rowan `descendants().count()` of each written node, the node itself included.

```mermaid
flowchart TD
    P["Parser output · rowan and mapped fences"] --> B["Builder · only analyser reader of rowan"]
    B --> U["File and declaration records · untyped core · origins"]
    U --> A["Assemble, declare, import and resolve"]
    U --> S["Forms, phase classification, written types, laws and signatures"]
    U --> C["Early constant reader · port in constant.rs"]
    A --> S
    C -->|"facts requested by the current pass"| S
    U --> T["Lexical typing and instance reads"]
    S --> T
    T --> H["Typed HIR · checked instance set"]
    U --> W["Written views · spans and classified names"]
    H -->|"EXPR-9 construction sites"| W
    W --> X["Documentation and run-config replacement"]
```

## Surface-to-core lowering

Each row gives its `WrittenForm` tags (or tag family) and the sites the builder must record. Punctuation that matters to a rule stays available even if the corresponding wrapper disappears. Normalization describes the *input* to a check. Enabled operations and diagnostic codes still follow the pinned spec/Core and the current implementation’s coverage. [Parser node inventory](../../crates/hgl_parser/src/kind.rs) · [Pinned grammar mirror](../../crates/hgl_parser/tests/fixtures/grammar.ebnf) · [Rule ledger](../rules.md)

### Values, calls and places

| Surface forms | Lowering | Rule and origin evidence | Diagnostic risk |
| --- | --- | --- | --- |
| Integer, float, string/text block, boolean, null, duration, tenor, temporal literal | `Atom(payload)`. Keep integer magnitude until the expected type or unary-minus rule is known. | EXPR-5, LEX-2, LEX-7, LEX-11, LEX-13, LEX-20, LEX-23, LEX-25, LEX-28, TYPE-2, TYPE-14, TYPE-17. `Integer/Float/String/TextBlock/Bool/Null/Duration/Tenor/Temporal` and raw literal site. | Fixing `1` to i64 early rejects a valid f64 context. Keep invalid literal and mapped text positions. |
| Bare/qualified name, explicit or implied enum member | `Ref(path)`, projection of an explicit base, or member lookup with an expected-type receiver. Enum construction uses ordinary application. | UNIT-2, UNIT-10, TYPE-7, EXPR-5. `Name/Qualified/Member/ImpliedMember`, segments, qualifier, dot and member. | Alias failure, unknown field and missing enum context have different codes and sites. |
| Group, empty/singleton/multiple tuple, entry pair | Group reuses its operand. Tuple and pair use product construction with ordered entries. | EXPR-1, EXPR-8, EXPR-9. `Group/Tuple/Pair`, delimiters, comma or colon and each element. | A singleton is distinct from grouping. A bare-name-only rule can reject the grouped spelling even when its term is identical. |
| Bracket values, pairs, empty brackets, dense/timed traces, `_` cell | `Apply(aggregate, inputs)` with ordered entries or pairs. A hole supplies an absent-entry atom. Expected type and test context select the aggregate interpretation. | EXPR-5, EXPR-9, TST-6, TST-7. `Sequence/Pair/Hole`, brackets, entry positions, colon and underscore. | Do not choose list over set/dict/trace during building. Absent, zero and null differ. |
| Braced set, keyed braces, empty `{,}`/`{:}`, bare key versus expression key, block | Aggregate construction with entry edges, or a `Region` for a block. A bare key supplies an addressable name occurrence that can furnish a field label or an expression. | EXPR-5, EXPR-9, TYPE-5, CTRL-9, CTRL-10. `Set/Keyed/BareKey/ExprKey/BracedBlock`, braces, comma, colon and key. | A duplicate key, set member and field have different reports. Avoid a spurious lookup diagnostic for a field label. |
| Plain or generic call/construction, explicit function reference, ambiguous angles | Callable `Apply`, specialization with generic slots, or, where both readings parse, a static `Select` that the name’s binding decides (see the GEN-14 seam). A reference with generic arguments specializes without invoking. | GEN-8, GEN-14, LEX-27, FN-17. `Call/GenericApply/FunctionRef/AmbiguousAngles`, name, angle boundaries, attachment, commas and parentheses. | Check the chosen grouping only, preserving the original name site. |
| Positional, labelled, spread, omitted, configuration and generic arguments | Ordered `Input` edges with roles. Omitted slots have no edge. Empty parentheses, empty brace configuration and parenthesized options retain their delimiter sites. Forwarded packs and generic substitutions remain unresolved until the signature is known. | EXPR-2, EXPR-10, EXPR-12, EXPR-13, FN-8, FN-18, FN-19, GEN-8, GEN-14. `Arg/Spread/Config/GenericArg`, label, colon, ellipsis, braces/angles, occurrence order. | Reordering the operands changes first failure. Preserve duplicate labels, misplaced configuration and the defining site of a default. |
| Type expansion in a tuple or generic argument list | The generic input keeps the expansion's origin. Its value is the wrapped type. | GEN-10. `TypeExpansion`, ellipsis and the type's own site. | Dropping the wrapper makes an unsupported pattern look like a single type argument. |
| Named, qualified, specialized or anonymous callback, optional parameter/result annotations | `Ref`, specialization or `Lambda` over binders and a region. | FN-7, FN-14, FN-17. `Name/Qualified/FunctionRef/Lambda/Param/Result`, name, modifier, colon, arrow and captures’ use sites. | Treating a reference as an invocation loses callback context. Preserve forbidden captures and trial diagnostics. |
| Unary and binary symbols, comparisons including spaceship, optional configuration | `Apply(identity, ordered inputs)`, e.g. `neg_` and `add_`. For binary symbols emit left, configuration, right. For unary symbols emit configuration, operand. A named call retains EXPR-2 order. | EXPR-1, EXPR-10 to EXPR-13, GEN-4. `Prefix/Infix/ConfiguredSymbol`, operator and option labels/values. | Preserve operator blame, associativity, minimum integer and which error occurs first. |
| Boolean conjunction, disjunction and negation, symbol versus named call | Logical identity application. A conditional RHS region preserves short circuit and guard facts for value code. Graph typing can select the logical operation over connections. | EXPR-6, EXPR-13, GEN-5. `Prefix/Infix/NamedCall`, operator or callee name, links and grouping boundaries. | An eager argument read can reject a guarded payload or change graph selection. |
| Index, field, child endpoint, pack entry or projection inside a place | Address a base and key once. In value-use context apply `getitem_` or `getattr_` with an index or a member-name literal. In place context reuse the same base/key path for the update. | EXPR-7, LEX-9, GEN-17, GEN-19 to GEN-21, ERR-6, ERR-14. `Index/Member`, brackets/dot, base, key/name. | Preserve bounds, strict dictionary reads and child versus whole-payload checks. A const tuple index is judged at the written key. |
| `error(...)`, `delta<T>(...)`, and the written `str(v)`, `bytes(v)`, `any(v)` | Constructor application with type and labelled payload inputs. A type-keyword call is an `Apply` whose head is the builtin type `Ref`. LEX-10 makes it no expression, and its reader answers as it does today. | LEX-10, TYPE-8, TYPE-16, ERR-4. `TypeCall/DeltaConstructor`, keyword, type, field labels. | Keep the type-keyword call’s present result and the distinct missing-message, bad-label and delta-overlap reports. |
| Contextual result/capture calls, endpoint/activity, capability, formatting, pack-view and law calls | Apply a reference or reserved operation to role-tagged operands. Classify name-dependent operations after resolution. | LEX-10, ERR-2 to ERR-4, ERR-7, ERR-13, TIME-4, TIME-8, TIME-9, FMT-3, GEN-9, GEN-10, GEN-18. `Name/Qualified/Call/GenericApply`, callee, bare operand, label, pattern span. | Respect reserving and qualification, result context, phase, required bare names and the failing format site. Preserve the individual `ok`, `err`, `is_ok`, `is_err` and `capture` rules. |
| `type(e)`, `Type` as an argument, ordinary `const(name)` | Type query is `Apply(static type query, cold e)`. `Type` uses a kind-dependent reference. `const(name)` follows ordinary call lookup. | TYPE-18, GEN-14, FN-5. `TypeQuery/GenericArg/Call`, keyword/name, parentheses and entire operand. | Check a cold operand without executing it or creating a value dependency. Preserve deferred queries, cycle checks and the operand’s own faults. |
| Half-open range, list or pack comprehension, pack-key membership | Construct a range/domain, `Iterate` with an element or keyed collector, or apply a membership predicate. | EXPR-16, EXPR-17, LEX-29, FN-19, GEN-17, CTRL-16. `Range/ListLoop/PackLoop/PackMembership`, range token, binder, domain, key and yielded expression. | Preserve fixed sizes, key kinds, phase limits and guarded faults on an unselected pass. |

**GEN-14 seam (#1446).** The lossless tree keeps the `UndecidedConstructor`. The parser retains the successful comparison events across rollback, keyed by the run’s range and whether its delimiter admits another expression after a comma. Each angle list isolates its own runs (GEN-14c). It completes the fork with the pending operators, suffixes and commas up to the smallest common expression. In `f(a<b,c>(d))` both roots call `f`, with one argument or two. In `x + a<b>(c) * y` the roots are `x + (a<b>(c) * y)` and `((x + a) < b) > ((c) * y)` (EXPR-1).

The builder lowers both roots to a static `Select`. A common operand, including a nested selection, keeps one term. The guard names the original callee reference and records the enclosing lambdas on this arm. A comma can end an arrow body before a shared reference on the other arm (FN-10). Resolution publishes one decision there and walks only the selected arm. Reserved calls and generic types or callables take the constructor arm. Other bindings take the comparison arm. An unresolved name leaves a gap at the application. The surrounding call or operators still check their other operands. Guard diagnostics wait for the name’s written position. A wrong-kind generic argument stays a fault of its application.

The outermost choice permits `10_000 + 16 * written_node_count` alternate nodes. Before descending into either arm the builder charges each new origin and each reference to a shared subtree. A contiguous run of shared origins occupies one range. Each break in that range costs another unit. A separate work allowance charges the larger of the two complete preorders at every fork, including shared descendants. It permits 10,000 visits plus one visit per written node per level of the default parser nesting limit. Exhaustion rejects that expression with local `generic.choice_limit`. This compiler limit is independent of EXPR-5 typing fuel.

The resolved view shares unchanged owners with the builder’s frozen store. A selected comparison supplies ordinary operators, groups and arguments to all later passes, including cold queries. The chosen preorder determines site lookup, parents and reading counts. A constructor at the original run keeps its application key for GEN-8.

### Control, declarations and written types

| Surface forms | Lowering | Rule and origin evidence | Diagnostic risk |
| --- | --- | --- | --- |
| Arrow/block function body, block with or without tail, expression statement, bare/valued return, absent/native body | `Region(steps, tail)`, `Leave(target, value?)`, or absence of a body slot. Tail interpretation depends on the enclosing signature. | FN-7, CTRL-5, CTRL-10, SOURCE-4, NATIVE-3. `ArrowBody/BracedBlock/ExprStmt/Return/Native`, arrow, braces, tail or return site. | Inserting an unconditional return changes discard and fallthrough. Preserve the written scope chosen for fuel. |
| `let`, `var`, with/without annotation or initializer | `Bind` with storage policy and optional roots. Definite assignment and nullable initialization are judged by the reader. | EXPR-3, EXPR-4, CTRL-11. `Let/Var`, binder, type and initializer sites. | Inventing a default can hide an unassigned read or change a binding’s category. |
| Rebinding, field/index write, compound or configured assignment | Apply `store` to a place. A compound update takes the place and RHS once and pairs `store` with the binary identity the analyser dispatches today (`add_` for `+=`). Pinned Core declares no `setattr_`, `setitem_` or `iadd_`; the head becomes that identity when GEN-20 and EXPR-18 are implemented. Connection rebinding follows the graph read/operation/write rule. | EXPR-3, EXPR-15, EXPR-18, FN-15, GEN-20, GEN-21. `Assign/CompoundAssign/Member/Index`, root, path, operator, config and RHS. | A textual expansion can read or evaluate an index twice, use the wrong operator or report an immutable place at a generated name. |
| If, else-if, omitted else, switch with case labels/default | `Select` over the subject and ordered regions. Arm order and the absence of a default encode fallthrough. An else-if is a nested selection. A case region inherits the enclosing switch block’s binding scope (UNIT-12). | CTRL-1 to CTRL-6, CTRL-10, CTRL-13 to CTRL-16. `If/ElseIf/Switch/Case/Default`, selector, labels, branch boundaries and tail. | Type constant labels before comparing them. Preserve nullable outcomes, duplicates, return coverage and unselected-branch suppression. |
| `for` with one/two binders, range/collection, `while` with/without guard | `Iterate` with an iterable domain or a repeated guard region and no collector. A missing optional guard yields an always-open domain. | CTRL-7, CTRL-8, CTRL-12, CTRL-15, CTRL-16, EXPR-16. `For/While/IterationPattern`, binders, domain, guard and block. | A condition must be reread on each value-code iteration. Preserve phase constraints and the unrolled binder’s location. |
| State, cache, inject and configuration, start/stop/when with optional guard, source yield | `Bind` storage, apply capability lookup, register a hook region and optional guard, or apply resumable yield with time and publication inputs. | FN-2, FN-9, TIME-3 to TIME-9, SOURCE-1 to SOURCE-4. `State/Cache/Inject/Start/Stop/When/Yield`, keyword, name, initializer, guard, time/value. | A state initializer, an unguarded read or an out-of-phase publication must be reported at its own site. |
| Tests, integration tests, test context/helpers, runnable documentation examples under their `Fragment` root, assert/raises, eval/run with configuration braces, application store/run | Owner/test-scope descriptors with region roots. Apply assertion, protected assertion or run effects, retaining target, mode, configuration and trace roots. | SDOC-9, TST-1 to TST-5, TST-10 to TST-14, TST-17, UNIT-14, RUN-1, RUN-6. `Test/Integration/Fence/TestContext/Assert/Raises/Eval/Run/StoreItem`, owner, code, call, mapped tokens. | Preserve rejection omission, test-candidate scope, ordered trace checks and quoted diagnostics in the original comment. |
| Named/qualified or scalar type, `Type`, tuple/list/set/dict/window, signal/endpoint/atomic/result/error/delta, nullable suffix, pack member, strip-null and size arguments | Builtin or lexical `Ref`, or type-constructor `Apply` with ordered type, value and extent slots. Nullable wraps the preceding term. `unbounded` has an atom distinct from an omitted slot. | TYPE-1 to TYPE-3, TYPE-9 to TYPE-16, TYPE-18, GEN-3, GEN-13, GEN-17. `TypeName/TypeApply/Nullable/PackMember/StripNull/Extent`, name, nested args, suffix, key, size. | Preserve the particular nested type, wrong extent, nullable boundary or instance-dependent pack key. |
| Ordinary/const/var/ref/function parameters, configuration params, positional/named/reflected packs, exclusions/cardinality, generic type/value/pack params, optional/ref result | Descriptor or lambda binders with passing/pack policies. Build function types with parameter and result input slots. Bounds, exclusions and defaults have addressable roots. | FN-5, FN-8, FN-15 to FN-19, GEN-1, GEN-13, GEN-17. `Param/ConfigParam/FunctionType/GenericParam/Pack/Cardinality/Result`, modifiers, labels, bounds, arrow. | Preserve duplicate or misplaced modifiers, default placement, pack cardinality and callback signature diagnostics. |
| Module/application, parts, imports/aliases, named declarations, operator declarations with their property clauses, export/impl/native roles, native property/contract hooks, annotations and attached documentation | File, import, owner and binding descriptors with ordered slots. Native hook declarations are effect contracts. Documentation and annotation keys use mapped source records. | UNIT-1 to UNIT-5, UNIT-10, UNIT-12, UNIT-14, GEN-4, NATIVE-1 to NATIVE-3, ERR-10, SDOC-3. `Module/Application/Part/Import/Decl/NativeContract/Annotation/Doc`, path, modifiers, name, hook and attachment sites. | Preserve file/import and duplicate-declaration order, native pairing, omitted owners and warning/documentation ownership. |
| Constant, parameter/generic/field defaults, struct base/field introduction or override, enum number, property domain/identity, explicit instantiate or hole | Introduce owner/field slots with initializer roots, bind base references, record property predicates, or apply specialization to a materialization root. | UNIT-7, UNIT-8, UNIT-13, TYPE-3 to TYPE-7, GEN-8, GEN-9, GEN-13. `Const/Default/Base/Field/Override/EnumMember/Property/Instantiate/Hole`, name, equals, domain, generic and placeholder sites. | Retain defining scope, declaration-time errors, distinct constant identities and the original fault path to a requested instance. |
| Requirement negation/grouping, and/or, equality/membership/is, sets/categories, boolean term, constraint call with argument modes or result, each/any | Reference, predicate application, static selection or quantified iteration. Groups alias their operand. A result annotation is an input to a callability check. | GEN-3, GEN-10, GEN-15 to GEN-18. `Requires/Relation/Predicate/ConstraintCall/Quantifier/Group`, operator, bare operand, quantifier binder, argument modifiers, result arrow. | Preserve short-circuit evidence, membership alternatives, forbidden predicate results and the diagnostic scope of each binder. |
| Missing required child, invalid token run, recovered subtree versus valid empty form | `Gap(surviving)`, or an input whose value is an empty `Gap` at a precise insertion site. Valid empty regions/aggregates retain their normal forms. | ERR-9 and enclosing rule. `Missing/Recovered`, expected insertion or skipped range plus intact sibling sites. | Leave parser recovery reports intact, avoid duplicate semantic errors and keep checking later siblings. |

## Source identity, lifetime and diagnostics

The builder keeps one store for each file set. Source text and line tables come from `hgl_source` (#1253). The positions of a runnable documentation example come from the parser’s `ParsedFile.examples`, which already map each token back to its place in the original comment. The final `Env` tables `bindings`, `written` and `calls` key by owner and use site. The remaining typing joins are counted in `body/boundary.rs` (#1645). No exact-span call remains, and the check forbids the retired helpers in every file, the builder's included. A reader holding only typed HIR asks `Typer::retained_operand`. Location reads still left for #1744: `term_key_at` (nine calls), `local_binding` (two) and `store_binding` (two), and the direct index reads in `const_inputs.rs`, `known_constants.rs`, `lookup.rs` and `values/requirements.rs`. The seven location-keyed sets in `GraphDestinations`, including `unsettled_tuple_indices`, name typed expressions of one body and make no store read; #1744 excludes them. Construct readings and pair probes key by written site. Subtree membership asks the store by owner and preorder (#1649): key and delta nesting, a construction's within its generic list, a discarded lambda's evidence, and a pair probe's calls and reads. It stays by span where the record is typed HIR or a diagnostic: `has_dependent_index`'s unread nodes, `reread_parameter_default`, `Declaration::declares_default`, `contains_location` in `values/requirements/instances.rs`, and a pair probe's local declarations. A call carries generic inputs in declaration-reader order and checked operands in binding order. When only typed HIR remains, sparse records retain the original sites by owner, role and `Expr.at`. These cover pack selections, index keys, captures, deferred enum inputs, contextual arguments, dependent defaults, projected const inputs, selected branches and deferred Core checks. TYPE-18 queries keep their declaration site alongside the location held by the public constant. These source facts survive trials. A fresh instance reading supplies its own records. Equal-span arguments and statements keep their outer occurrence pending #1617. A read carries the originating use beside the typed value through trials, deferred requests and obligations. The public typed HIR layout stays independent of these indices. Slice 1 (#1437) built the sorted per-owner index and checked it against the outermost exact-span choice of the reader it replaced, including equal spans and misses.

Freeze the store as `Send + Sync`. Ownership lasts through the last instance that can borrow it. That covers any request lowering still makes after analysis when a slice lands, and the instances a later program makes from cached Core (#1043). The parser owns syntax errors. Semantic passes retain their diagnostic order, category, code, message, notes, related spans, deferred warnings and guarded CTRL-16 faults. Under `Mark`/`take_back`, a discarded reading discards its effects with the existing rollback and `keep_flow` exceptions.

**Reading fuel counts written syntax.** Every origin stores `written_node_count`, the rowan descendant count of its written node, taken before desugaring. Generated terms add no allowance and no charge. Two readers spend fuel, and each keeps its own scope and report site.

- **Ordinary rereads.** A construct’s allowance is the saturating `10_000 + 16 * written_node_count`. The constructs are the declaration, each statement, each statement of a node or source body (hooks included) and each let-pack declaration. An arrow body is not one: it spends the declaration’s allowance and reports at the declaration. A construct begun while an expression is being read shares the enclosing allowance, and the enclosing allowance returns when a construct ends. The charge points stay where they are. A speculative reading suppresses the report. A construct reports once, because its spent mark survives rollback, and the next statement has its own allowance.
- **Callback capture search.** A scope belongs to a failing diagnostic, not to the callback. For each error of a trial, the scope is the outermost written scope containing that diagnostic’s primary span whose form is an arrow body, a local declaration, a return, an assignment, an expression statement, a `for`, a `while` or a `switch`, and otherwise the declaration. `Origin.enclosing_scope` and `form` select it. The search splits on the failing scope with the fewest free capture slots and charges that scope. Each scope has its own allowance by the same formula, and each split costs `max(1, written_node_count)` of it. Exhaustion reports once at the charged scope. So a callback bound in one statement that fails in a later return charges the return. In an arrow function that is the arrow body, where an ordinary reread reports at the declaration.

The report is `reading.limit`, citing EXPR-5. Every slice keeps the bound (#1444). [Construct allowance](../../crates/hgl_analyser/src/values.rs) · [Capture search](../../crates/hgl_analyser/src/values/callback_phases.rs)

## Sequencing, size and migration

#1437 starts now. In parallel, w30 builds the tree in slice 1, w29 delivers #1039 steps 2 and 3 together (P1), and w46 delivers #1040 step 1 with the closed `InstanceSet` output (P2). Whichever of w29 and w46 finishes first takes #1040 steps 2 and 3 together (P3), once P1 and P2 have landed. Slice 2 (#1438), the first production reader conversion, starts after #1437 and P1–P3 have landed.

#1039 step 1 and the six #1252 splits are complete. Preserve the separation of environment, modes, flow, results, solver and selection. The controller schedules intervening fixes between slices.

- **#1039 and the #1249 spike.** A use ID replaces only the node in a call-scoped memo key. Include expected type, membership alternative, flow, modes and other observed inputs. The incomplete key rejected `score([value])` across `T in {i64, f64}`. Reuse requires a pure read or effects applied once at commit. The discarded literal-fit cache reduced conformance reads from 71 to 47 and core_conformance from 460 to 355, with a baseline statement maximum of 19. Eight-deep nullable/list stopped exhausting fuel. The 40-deep wrap and the 13-deep resultless callback still exhausted it. Cached mode had workspace tests only. Reuse the recorder at `468aac7902257d98409b27e8dac199d9e8772291`, keeping the prototype off main. Measure #821’s nesting curve independently of the partial-type/inference-variable pilot.
- **#1040.** The instance key is independent of local term IDs. An obligation carries its owner, originating use, and the region entry flow supplied by #1040. Read with the concrete signature, substitutions, functions, packs, constants, requirement answers and test scope. Preserve declaration-time checks, changed-result rereads, and GEN-7’s fault site and path to the making root. Lowering consumes the checked instance set. Recheck instance-dependent regions under their concrete inputs.
- **#1041.** Port `constant.rs` to the same core in slice 4, whether or not #1041 has landed. If it has, the port covers only the reads that run before typed HIR exists. Its input is an owner/use, expected type and existing constant scope. Resolve module initializers and dependencies through descriptor roots, preserve cycle detection, caches, failure versus unevaluated values, and defer TYPE-18 at the current points. `read` passes value-argument, extent and default roots directly to `constant::typed` and `constant::read`. Keep the same arithmetic, equality and set of evaluable forms. #1041 later replaces this port with its evaluator over typed HIR.
- **#1653.** V1 gives `Declaration`, `Test`, `ModuleFile` and `StoreStatement` a read-only `written(&Program)` view in `body/written.rs`. The existing descriptors, roots, origins and terms supply the SDOC-1, SDOC-4 and RUN-6 sites. V2 switches `hgl_doc` and the driver's run-config replacement to these views and removes the four `syntax_node` accessors and parse handles. #1043 owns final program layout, sharing and Core caching.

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

Slices 2–7 follow Chain A’s W3 window, with one author at a time editing shared files. After slice 2, each slice starts when the preceding slice has landed. Every slice meets the acceptance evidence below against its immediate parent.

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

The dispatch reader excludes other shapes and graph and type-query reads before looking up a use for the closed-result cache. A retained `SourceUse` owns a shared reference so a delayed trial can walk its operands without borrowing the mutable typing environment. Its lookup key is the owner and use. C5 can drop the store reference from records read with a program in hand.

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

### Acceptance evidence

**Mechanical boundary.** A check lists the converted files and grows with each slice. It fails if a listed file names `SyntaxNode` or `SyntaxKind`, uses rowan, the parser’s AST or its tokens directly, or reaches them through a renamed import or a re-export. After slice 7 the list is **all Rust in `crates/hgl_analyser`, tests included, except the builder module**, and the check requires zero matches; beyond today’s allowed line it allows only what #1443 gives `tests/`, listed line by line. Test fixtures enter through the builder. `documentation/` keeps no rowan reader (#1557). The same check covers `crates/hgl_doc/src` with one exact import for the text-based documentation helpers.

**Written-form count (rule 7).** `body/boundary.rs` holds `WRITTEN_FORMS`, a row for each converted file: the number of `WrittenForm::` paths in its code, read as tokens, so spacing, line breaks, comments and string literals do not change it. A count above its row fails, and so does one below it until the row is lowered, so the table stays exact. Raising a row is a visible table edit, and its pull request names the rule that judges the written form there, from the “Rule and origin evidence” column of the lowering tables. No file outside the builder imports a tag, renames or aliases the type, holds a tag in a constant or implements a method on it, which would read a tag without the counted path. The count is a measure: a predicate the builder defines on `WrittenForm` is outside it, and review holds each read to rule 7. Each family of slice 5 and each part of slice 6 reports its files’ counts. The rows were set before the rule: 315 reads in the 18 files of slices 2 to 4 on main `a416baf4`, and 2 in the three files of #1441’s family 1 (#1546).

The boundary also keeps exact `TOKEN_READS` rows for uses of `TokenSite::is_*` outside the builder (#1648). Unlisted files have zero reads. The check collects predicate names from the implementation and counts method and associated paths in Rust tokens, including macro bodies. A same-named method on another type also counts.

**Comparison with the parent.** Compare the immediate parent and the candidate at identical toolchain and spec/Core pins.

- Diff `dump-typed-bodies` with `diff -u`: lexical and concrete HIR, selected callees, types and locations, in deterministic owner order.
- Compare accept/reject and the full ordered diagnostics, with messages, notes and primary and related spans.
- Include grouped and bare operands, both GEN-14 decisions, a wrong-kind generic argument to a generic callee in an undecided run, a constant tuple index in and out of bounds, short-circuit versus graph reads, a cold field type query, a cyclic constant, #681, #734, test-only candidates, recovery and equal spans.
- Include an ERR-2 report that quotes `written_label` inside a runnable documentation example, with its primary span in the original comment.
- Exhaust ordinary rereads in one statement of a block body and check the single report and the next statement’s own reading. Exhaust the capture search in an arrow body and check its single report at the arrow. Exhaust it for a callback bound in one statement that fails in a later return, and check the report at the return.
- Repeat #1249’s table (totals, max, p95 and p99 for lexical and instanced Core, conformance, rejections and core_conformance), #821’s nesting curve and the three adversarial depths.

**Gates and report.** Run `cargo fmt --check`, workspace Clippy and workspace tests with rollback assertions, `scripts/compare-emit.sh` for generated C++ and exit results, Core cases, runnable docs and the runtime/SDK gates. Report the tests actually run and skipped, release Core and depth-90 timings, stack use, peak memory while both representations are live, terms per written node, builds per owner and any unsupported rule.
