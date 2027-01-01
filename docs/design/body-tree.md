# A desugared, untyped core for the analyser

The body tree: one desugared, untyped tree of core terms for each source owner, between the parser’s tree and typing (#1254). This is its definition: the rules, the vocabulary, how each surface form lowers, and what the checks hold. [Analyser](../architecture/analyser.md#body-tree) says where it sits. How it was built, slice by slice, is in the [records](body-tree-records.md).

## Rules

1. **One reader of rowan.** The builder is the only code in `hgl_analyser` that reads the parser’s tree. Every other pass reads the builder’s output. That includes assembly, declaration, resolution, `forms`, `phases`, `read`, `laws`, `signatures`, the early constant reader, typing and instance reads.
2. **Full desugaring.** Every surface form lowers to the core vocabulary below. No core variant stands for a surface form.
3. **The written form lives in the origin.** A rule that judges how something was written reads the origin’s `WrittenForm` and token sites. No reader parses a slice of source text or walks a shadow syntax tree.
4. **The early constant reader reads the core.** `constant.rs` takes an owner and a use. #1041 replaces it with an evaluator over typed HIR.
5. **A representation, not a rule.** The tree implements no language rule and has no entry in the [rule ledger](../rules.md). A change of it alone keeps the accepted and rejected programs, the typed HIR, every diagnostic (order, category, code, message, notes, primary and related spans) and both reading budgets: see [Comparing a change with its parent](#comparing-a-change-with-its-parent).
6. **The store is frozen.** After building it is immutable and `Send + Sync`. IDs are local to their owner.
7. **A reader selects on the term.** A reader selects on the term and its head. It reads `WrittenForm` only for a rule that judges the written form (EXPR-1 grouping, GEN-14, TYPE-18 and the rest of the “Rule and origin evidence” inventory below), and cites the rule in a comment there. `boundary/mod.rs` counts each file’s `WrittenForm::` reads (see [The boundary](#the-boundary)).

## The body tree

At entry to analysis, before assembly, the builder reads each parsed file and its runnable documentation examples. It emits file headers, imports, declaration descriptors and one immutable tree of core terms per source owner. A source owner is a declaration, a named test (a runnable documentation example included), a test context, an application’s store or run statement, a `bind`, or an explicit `instantiate` item. Assembly groups file descriptors into modules. Declaration collection assigns semantic identities to owners. The builder resolves no name. The same body can then be read with different bindings, expected types, flow states and instance inputs.

### The core vocabulary

| Form | What a reader gets |
| --- | --- |
| `Atom`, `Ref` | An untyped literal payload or a reference to resolve. Source names keep their qualification. Builtin type names and spec-defined operator identities can be designated directly. |
| `Apply` | A head and ordered input edges. A head can be a callable term, a core operator identity or an analyser primitive. Calls, projections, construction, type application and static queries use this one form. |
| `Region`, `Bind`, `Lambda` | Ordered steps and an optional tail, introduction of a lexical binding, and a callable scope. A region may be visited conditionally or more than once. It introduces no return target: a `Leave` inside it names the enclosing `Lambda` or owner. |
| `Select`, `Iterate` | Selection among guarded regions and iteration of a region over a domain. They preserve branch scope, binder scope and evaluation order. The semantic reader decides static selection, runtime flow, graph composition or constraint evaluation. |
| `Leave`, `Gap` | An explicit transfer to a return target, or an unavailable input with its recovery children. A yield is a resumable effect. A valid omitted argument is absence from the call’s inputs. |

**The types.** This is `crates/hgl_program/src/body/` (`terms.rs`, `origin.rs`, `owner.rs`, `sites.rs`) without the fields that only serve lookups. Expressions and statements share IDs. An expression statement is a step edge, a block is a region, and a written type is an addressable root into these same terms.

```rust
struct OwnerId(u32);                          // a position in the store
struct TermId(u32);                           // local to an owner
struct OriginId(u32);                         // local to an owner, or to a file header
struct Use { term: TermId, at: OriginId }     // a written occurrence of a core term
struct Site { owner: OwnerId, origin: OriginId }   // a written occurrence, term or none
struct TermKey { owner: OwnerId, term: TermId }    // the key of a lexical fact
struct BodyStore { files: Vec<FileHeader>, owners: Vec<Arc<OwnerBody>> }
struct FileHeader {
    file: FileId, source: Arc<SourceFile>,    // the text and its line table
    module: Option<ModuleHeader>, imports: Vec<ImportDescriptor>,
    items: Vec<OwnerId>, examples: Vec<OwnerId>,
    origins: Vec<Origin>,                     // those no owner holds
}
struct OwnerBody {
    key: SourceOwner,                         // file, enclosing owner, ordinal, example or not
    declaration: Descriptor,                  // role, name, modifiers, binders, properties
    at: OriginId,
    roots: Vec<(Slot, Use)>,                  // body, result, requires, defaults, etc.
    terms: Vec<Term>, term_sites: Vec<OriginId>,   // each term and the origin it was made at
    origins: Vec<Origin>,
    children: Vec<OwnerId>,                   // a test's helpers, a context's items
    parents: Parents,                         // the slot or edge that reaches each term
    sites: SiteIndex,                         // exact span to site, nested owners included
}
enum Term {
    Atom(Literal), Ref(NameKey),
    Apply { head: Head, inputs: Vec<Input> },
    Region { steps: Vec<Use>, tail: Option<Use> },
    Bind { binder: Box<Binder> },
    Lambda { params: Vec<Binder>, result: Option<Use>, body: Use },
    Select { subject: Option<Use>, arms: Vec<Arm> },   // no subject for guards or a static choice
    Iterate { kind: IterationKind, domain: Use, binders: Vec<Binder>, body: Use, collect: CollectionMode },
    Leave { target: ReturnScope, value: Option<Use> },
    Gap { surviving: Vec<Use> },
}
enum NameKey { Builtin(Box<str>), Lexical(Vec<TokenSite>) }
enum Head { Callable(Use), Identity(CoreName), Primitive(Primitive) }
struct Input { role: Role, mode: ReadMode, value: Use, at: OriginId }
struct Arm { test: Match, body: Use, at: OriginId }    // Boolean, label, default or static test
struct Binder {
    name: Option<TokenSite>, at: OriginId,
    policy: Policy, passing: Passing, modifiers: Vec<TokenSite>,
    annotation: Option<Use>, default: Option<Use>, assign: Option<TokenSite>,
    cardinality: Option<OriginId>,
}
struct Origin {
    form: WrittenForm,                         // catalogue in the lowering tables
    span: Span,                                // half-open bytes of the original file
    tokens: Vec<(TokenRole, TokenSite)>,       // original spelling and span
    written_node_count: u32,                   // the reading allowance (EXPR-5)
    source_order: u32,                         // written preorder, breaks equal-span ties
    wrapped: Option<OriginId>,                 // operand occurrence of an erased wrapper
    arguments: Option<OriginId>, application: Option<OriginId>,   // a call and its list
    has_configuration: bool,                   // braces written, empty ones included
    enclosing_scope: Option<OriginId>,         // enclosing written diagnostic and fuel scope
    written: bool,                             // false for Missing and Recovered
}
```

An owner ID indexes the store. File order and lexical preorder determine IDs before module assembly, a file’s examples after its owners. An owner holds the origins of its own nodes, and a file header those no owner holds. Slots distinguish parameter and return types, value/type arguments, requirements, defaults, fields, properties, effects and body roots. A descriptor carries declaration data such as a name, parameter modes, visibility or owning test and refers to these slots. Descriptors contain no executable syntax. A `Binder` carries the name’s site and its policy: `let`, `var`, `state` or `cache` storage, a parameter’s passing mode, or a pack’s cardinality. A `NameKey` is a builtin keyword or the token sites of a path as written, `::` included. The type reader publishes each written type by its `TermKey`. Nodes, slots and input edges retain their own occurrences. For example, a call has an origin at the whole call, its labelled input has an origin at the argument, and the input’s value has its own origin.

A head names a Core identity wherever pinned Core declares one for the operation (`add_`, `neg_`, `getitem_`, `getattr_`). A primitive is used only where pinned Core declares none. The primitives are comparison entries (GEN-14), aggregate construction (`product`, `sequence`, `braces`), type construction (one per type constructor, `Function` with its callable phase among them), `specialize`, the static type query, requirement predicates, range construction, `store`, capability lookup, hook registration (`start`, `stop`, `when`), `yield`, `assert`, `raises`, `eval`, `run`, `instantiate` and `bind` (SVC-11). `Primitive` in `terms.rs` is the list. A head says how a reader finds its operands. An operator symbol goes through the selector. An index or member projection has its direct reader, with the constant-index check and the `Index` or `Member` HIR, until GEN-19 is implemented. `Apply` carries no selected overload, type or constant value. Roles are positional, labelled, configuration, spread, generic and binder, plus the named operand slots a primitive defines, such as the `base` and `key` of a projection and the `param` and `result` of a function type. Modes distinguish an ordinary value, a place, a type operand, a cold operand and a conditional region. Preserve the order of input edges even when binding permutes them into formal order. The order of candidate *trials* stays the typer’s. Sharing an ID does not authorize evaluating its effects twice.

**Origins survive many-to-one and one-to-many lowering.** For `(e)` the enclosing use and the operand point to one term through different origins. The outer origin links to the wrapped occurrence, so a bare-name rule sees the parentheses and a fault in the name can use the inner span. For a compound write, several core operations can point back to one assignment and its specific place, token and RHS. A generated temporary has an owner-local hygienic identity and a blame site at the source operation. Preserve wrapper occurrences, including a braced tail’s expression statement, in the source index. A missing child has an insertion site and zero written nodes. A recovered subtree has its original extent/count and readable children. Consumers follow core edges for operands and consult origins for rules about spelling, diagnostic attribution and fuel.

**`WrittenForm` is a closed catalogue.** Each parser node kind in [`kind.rs`](../../crates/hgl_parser/src/kind.rs) has a tag, named after the kind without a trailing `Expr` or `Stmt` (`FnDecl`, `ScalarType`, `Call`; `ExprStmt` is `Expr` and `FnExpr` is `Fn`). An application’s file-level items are the exception, because `RunStmt` would collide with `RunExpr`: `RunStmt` is `RunItem` and `StoreStmt` is `StoreItem`. A kind whose rules depend on its token has one tag per token class (`Integer` and `Float` for `Literal`). `Missing` and `Recovered` have no node kind. The lowering tables name tags by family, so `Decl` stands for every declaration kind and `TypeName` for the scalar and named types. A test fails on a node kind that has no tag or no golden.

### Worked example

```hgl
module demo
const fn apply(f: const fn(value: i64) -> i64) -> i64 => f(value: (1,)[0])
```

`hgl dump-body-tree` prints owners in source order, then roots in slot order and terms in first-visit preorder, reserving the parent’s ID before its children. An origin is inline, as `WrittenForm@start..end/count`, with byte offsets in the original file. Token sites carry spans. A `Ref` prints its `NameKey`. An `Apply` prints its head as `callable(term)`, `identity(name)` or the primitive with its parameter, and each input as its role, label and value. The view omits empty input lists and unreferenced wrapper records.

```text
owner o0 demo.apply function file=0 FnDecl@12..86/20 name="apply"@21..26 modifier="const"@12..17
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
n8 Apply aggregate(product) Tuple@78..82/2 open="("@78..79 comma=","@80..81 close=")"@81..82
  positional -> n9
n9 Atom integer("1") Integer@79..80/1
n10 Atom integer("0") Integer@83..84/1
```

Resolution binds `n6` to `f`. The type reader publishes its callable signature at `n0` and the three written `i64` sites. Typing follows `n4.tail` to `n5`. Its labelled edge matches the formal of `n0`. At `n7` the index reader sees a product with one entry and constant index zero (EXPR-7) and produces the `Index` HIR. It checks the projected `i64` against the formal. FN-7 checks the call’s result against `n3`. The index, tuple and arrow survive as origins on `Apply` and `Region`. Their sites distinguish a bad index, a bad call label and an exhausted arrow scope. The counts are the rowan `descendants().count()` of each written node, the node itself included.

```mermaid
flowchart TD
    P["Parser output · rowan and mapped fences"] --> B["Builder · only analyser reader of rowan"]
    B --> U["File and declaration records · untyped core · origins"]
    U --> A["Assemble, declare, import and resolve"]
    U --> S["Forms, phase classification, written types, laws and signatures"]
    U --> C["Early constant reader · constant.rs"]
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

Each row gives its `WrittenForm` tags (or tag family) and the sites the builder records. Punctuation that matters to a rule stays available even if the corresponding wrapper disappears. Normalization describes the *input* to a check. Enabled operations and diagnostic codes still follow the pinned spec/Core and the current implementation’s coverage. [Parser node inventory](../../crates/hgl_parser/src/kind.rs) · [Pinned grammar mirror](../../crates/hgl_parser/tests/fixtures/grammar.ebnf) · [Rule ledger](../rules.md)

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
| `error(...)` and `delta<T>(...)` | Constructor application with type and labelled payload inputs. `error(...)` is an `Apply` whose head is the builtin type `Ref`. `str(v)`, `bytes(v)` and `any(v)` are no expressions (LEX-10): the parser rejects them. | LEX-10, TYPE-8, TYPE-16, ERR-4. `TypeCall/DeltaConstructor`, keyword, type, field labels. | Keep the distinct missing-message, bad-label and delta-overlap reports. |
| Contextual result/capture calls, endpoint/activity, capability, formatting, pack-view and law calls | Apply a reference or reserved operation to role-tagged operands. Classify name-dependent operations after resolution. | LEX-10, ERR-2 to ERR-4, ERR-7, ERR-13, TIME-4, TIME-8, TIME-9, FMT-3, GEN-9, GEN-10, GEN-18. `Name/Qualified/Call/GenericApply`, callee, bare operand, label, pattern span. | Respect reserving and qualification, result context, phase, required bare names and the failing format site. Preserve the individual `ok`, `err`, `is_ok`, `is_err` and `capture` rules. |
| `type(e)`, `Type` as an argument, ordinary `const(name)` | Type query is `Apply(static type query, cold e)`. `Type` uses a kind-dependent reference. `const(name)` follows ordinary call lookup. | TYPE-18, GEN-14, FN-5. `TypeQuery/GenericArg/Call`, keyword/name, parentheses and entire operand. | Check a cold operand without executing it or creating a value dependency. Preserve deferred queries, cycle checks and the operand’s own faults. |
| Half-open range, list or pack comprehension, pack-key membership | Construct a range/domain, `Iterate` with an element or keyed collector, or apply a membership predicate. | EXPR-16, EXPR-17, LEX-29, FN-19, GEN-17, CTRL-16. `Range/ListLoop/PackLoop/PackMembership`, range token, binder, domain, key and yielded expression. | Preserve fixed sizes, key kinds, phase limits and guarded faults on an unselected pass. |

**GEN-14 seam (#1446).** The lossless tree keeps the `UndecidedConstructor`. The parser retains the successful comparison events across rollback, keyed by the run’s range and whether its delimiter admits another expression after a comma. Each angle list isolates its own runs (GEN-14c). It completes the fork with the pending operators, suffixes and commas up to the smallest enclosing expression that can hold either result. When both readings keep the same enclosing form and differ only in one comma list, the static `Select` can stand on a whole entry (#2198). In `f(a<b,c>(d))` the generic arm supplies one argument and the comparison arm supplies two. In `(a<b,c>(d))` a group becomes a tuple, so the choice stays on the parentheses. In `x + a<b>(c) * y` the roots are `x + (a<b>(c) * y)` and `((x + a) < b) > ((c) * y)` (EXPR-1).

The builder lowers both roots to a static `Select`. A common operand, including a nested selection, keeps one term. The guard names the original callee reference and records the enclosing lambdas on this arm. A comma can end an arrow body before a shared reference on the other arm (FN-10). Resolution publishes one decision there and walks only the selected arm. Reserved calls and generic types or callables take the constructor arm. Other bindings take the comparison arm. An unresolved name leaves a gap at the application. The surrounding call or operators still check their other operands. Guard diagnostics wait for the name’s written position. A wrong-kind generic argument stays a fault of its application.

The comparison arm of an entry choice holds two or more inputs in an `entries` application. Resolution splices the chosen inputs into the list in written order with their labels, spreads, sites and commas. Later passes see the final arity and positions. The parser supplies a detached fragment for each independent entry, with its original byte offset and only its own separators. Resolution builds the selected preorder in one traversal and merges the exposed commas once per list. Runs that share no entry in either reading cost the sum of their alternatives. Runs that can change the same entry keep their choices on the enclosing expression.

All entries share the outermost choice’s allowance. It permits `10_000 + 16 * written_node_count` alternate nodes. Before descending into either arm the builder charges each new origin and each reference to a shared subtree. A contiguous run of shared origins occupies one range. Each break in that range costs another unit. A separate work allowance charges the larger of the two complete preorders at every fork, including shared descendants. It permits 10,000 visits plus one visit per written node per level of the default parser nesting limit. Exhaustion rejects that expression with local `generic.choice_limit`. This compiler limit is independent of EXPR-5 typing fuel.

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
| Ordinary/const/var/ref/function parameters, configuration params, positional/named/reflected packs, exclusions/cardinality, generic type/value/pack params, optional/ref result | Descriptor or lambda binders with passing/pack policies. Build function types with parameter and result input slots. Bounds, exclusions and defaults have addressable roots. | FN-5, FN-8, FN-15 to FN-19, UNIT-12, GEN-1, GEN-13, GEN-17. `Param/ConfigParam/FunctionType/GenericParam/Pack/Cardinality/Result`, modifiers, labels, bounds, arrow. | Preserve duplicate or misplaced modifiers, default placement, pack cardinality and callback signature diagnostics. A written var parameter keeps its mutability and is exempt from the local-declaration hiding warning. |
| Module/application, parts, imports/aliases, named declarations, operator declarations with their property clauses, export/impl/native roles, native property/contract hooks, annotations and attached documentation | File, import, owner and binding descriptors with ordered slots. Native hook declarations are effect contracts. Documentation and annotation keys use mapped source records. | UNIT-1 to UNIT-5, UNIT-10, UNIT-12, UNIT-14, GEN-4, NATIVE-1 to NATIVE-3, ERR-10, SDOC-3. `Module/Application/Part/Import/Decl/NativeContract/Annotation/Doc`, path, modifiers, name, hook and attachment sites. | Preserve file/import and duplicate-declaration order, native pairing, omitted owners and warning/documentation ownership. |
| Constant, parameter/generic/field defaults, struct base/field introduction or override, enum number, property domain/identity, explicit instantiate or hole | Introduce owner/field slots with initializer roots, bind base references, record property predicates, or apply specialization to a materialization root. | UNIT-7, UNIT-8, UNIT-13, TYPE-3 to TYPE-7, GEN-8, GEN-9, GEN-13. `Const/Default/Base/Field/Override/EnumMember/Property/Instantiate/Hole`, name, equals, domain, generic and placeholder sites. | Retain defining scope, declaration-time errors, distinct constant identities and the original fault path to a requested instance. |
| Requirement negation/grouping, and/or, equality/membership/is, sets/categories, boolean term, constraint call with argument modes or result, each/any | Reference, predicate application, static selection or quantified iteration. Groups alias their operand. A result annotation is an input to a callability check. | GEN-3, GEN-10, GEN-15 to GEN-18. `Requires/Relation/Predicate/ConstraintCall/Quantifier/Group`, operator, bare operand, quantifier binder, argument modifiers, result arrow. | Preserve short-circuit evidence, membership alternatives, forbidden predicate results and the diagnostic scope of each binder. |
| Missing required child, invalid token run, recovered subtree versus valid empty form | `Gap(surviving)`, or an input whose value is an empty `Gap` at a precise insertion site. Valid empty regions/aggregates retain their normal forms. | ERR-9 and enclosing rule. `Missing/Recovered`, expected insertion or skipped range plus intact sibling sites. | Leave parser recovery reports intact, avoid duplicate semantic errors and keep checking later siblings. |

## Source identity, lifetime and diagnostics

The builder keeps one store for each file set. Source text and line tables come from `hgl_source` (#1253). The positions of a runnable documentation example come from the parser’s `ParsedFile.examples`, which already map each token back to its place in the original comment.

**Keys of lexical facts.** What a reference is bound to, what a GEN-14 run was decided to be, what a written type means and what a call selected are each keyed by `TermKey`, its owner and term: every use of a term, `(x)` or `x`, finds the one fact. An origin is no key, since `x += 1` makes a `store` and an `add_` at one origin. What a rule asks of one written occurrence (a read’s blame, a construct’s reading, a pair probe) is keyed by `Site`. A call carries generic inputs in declaration-reader order and checked operands in binding order. Subtree membership asks the store by owner and preorder (#1649).

**What still joins by location.** Typed HIR has a location and no use, so these readers go from one to the other. `boundary/mod.rs` counts them and forbids any other exact-span lookup.

| Join | Why it is there | Removed by |
| --- | --- | --- |
| `Typer::retained_operand`: a sparse record of the sites a later read needs, by owner, role and `Expr.at` (deferred pack reads, index keys, captures, contextual arguments, defaults, projected inputs, selected branches, the name an input is read by). The read that makes the typed value makes the record, so it survives trials, and a fresh instance reading supplies its own | The reader holds HIR alone | Typed HIR whose expressions can be named |
| `Program::term_key_at`, `local_binding`, `store_binding` and the direct index reads after typing | The pass holds typed HIR and an owner, or no owner | #1744 |
| The location-keyed sets of `GraphDestinations` (`values/graph_instance.rs`) | They name typed expressions of one body, and make no read of the store | Typed HIR whose expressions can be named |
| Membership by span where the record is typed HIR or a diagnostic: `has_dependent_index`, `reread_parameter_default`, `Declaration::declares_default`, `contains_location` | The record has no site | With the record |

Equal-span arguments and statements keep their outer occurrence (#1617). A TYPE-18 query keeps its declaration’s site beside the location its public constant holds. The site index lets readers join a typed location to its site (#1744). The verifier checks the index against the tree.

**Lifetime.** `Program` shares the frozen `Arc<BodyStore>` with every later reader: instance requests that lowering makes after analysis, and the instances a later program makes from cached Core (#1043). It holds no parser root. The parser owns syntax errors. Semantic passes retain their diagnostic order, category, code, message, notes, related spans, deferred warnings and guarded CTRL-16 faults. Under `Mark`/`take_back`, a discarded reading discards its effects with the existing rollback and `keep_flow` exceptions.

**Reading fuel counts written syntax.** Every origin stores `written_node_count`, the rowan descendant count of its written node, taken before desugaring. Generated terms add no allowance and no charge. Two readers spend fuel, and each keeps its own scope and report site.

- **Ordinary rereads.** A construct’s allowance is the saturating `10_000 + 16 * written_node_count`. The constructs are the declaration, each statement, each statement of a node or source body (hooks included) and each let-pack declaration. An arrow body is not one: it spends the declaration’s allowance and reports at the declaration. A construct begun while an expression is being read shares the enclosing allowance, and the enclosing allowance returns when a construct ends. The charge points stay where they are. A speculative reading suppresses the report. A construct reports once, because its spent mark survives rollback, and the next statement has its own allowance.
- **Callback capture search.** A scope belongs to a failing diagnostic, not to the callback. For each error of a trial, the scope is the outermost written scope containing that diagnostic’s primary span whose form is an arrow body, a local declaration, a return, an assignment, an expression statement, a `for`, a `while` or a `switch`, and otherwise the declaration. `Origin.enclosing_scope` and `form` select it. The search splits on the failing scope with the fewest free capture slots and charges that scope. Each scope has its own allowance by the same formula, and each split costs `max(1, written_node_count)` of it. Exhaustion reports once at the charged scope. So a callback bound in one statement that fails in a later return charges the return. In an arrow function that is the arrow body, where an ordinary reread reports at the declaration.

The report is `reading.limit`, citing EXPR-5. [Construct allowance](../../crates/hgl_analyser/src/values.rs) · [Capture search](../../crates/hgl_analyser/src/values/callback_phases.rs)

## The boundary

`boundary/mod.rs` of `hgl_analyser` reads the Rust of that crate and of `crates/hgl_program`, tests included, as tokens. It holds:

**One reader of rowan.** No file outside the `body` module of `hgl_program` and the source views in `written.rs` of `hgl_analyser` names a parser or rowan type, a retired accessor or an exact-span lookup, directly, by a renamed import or by a re-export. The exceptions are exact lines: comment text, the entry points’ signatures, the front end in `core_base.rs`, which parses bundled core and, called by the driver, the program’s own files, test parsing in `tests/analyser/common/mod.rs` and test stack sizing. The same check covers `crates/hgl_doc/src`, with one exact import for the text-based documentation helpers. Review covers aliases inside macros (#1592, option b).

**Written-form count (rule 7).** `boundary/mod.rs` holds `WRITTEN_FORMS`, a row for each file that has such reads: the number of `WrittenForm::` paths in its code, read as tokens, so spacing, line breaks, comments and string literals do not change it. A count above its row fails, and so does one below it until the row is lowered, so the table stays exact. A file with no row, a new one included, has zero reads; a row of zero, or for a file that is gone, fails. Raising a row is a visible table edit, and its pull request names the rule that judges the written form there, from the “Rule and origin evidence” column of the lowering tables. No file outside the builder imports a tag, renames or aliases the type, holds a tag in a constant or implements a method on it, which would read a tag without the counted path. The count is a measure: a predicate the builder defines on `WrittenForm` is outside it, and review holds each read to rule 7.

**Lexical tables.** Every file of either `src` outside the builder asks a lexical table by owner and use (#1553), a new one included. There are two kinds of exception. `TABLE_READERS` exempts whole files. The test `only_the_builder_reads_the_syntax_tree` allows named tables to four files: `lookup.rs` of `hgl_program`, and `read.rs`, `values/env.rs` and `values/tables.rs` of the analyser.

**Token reads.** `TOKEN_READS` holds exact rows for uses of `TokenSite::is_*` outside the builder (#1648). Unlisted files have zero reads. The check collects predicate names from the implementation and counts method and associated paths in Rust tokens, including macro bodies. A same-named method on another type also counts.

**Joins by location.** `SOURCE_READS` holds each file’s exact number of calls of the four readers that go from typed HIR to the store (#1645, #1744).

## Comparing a change with its parent

A change of the tree or of how a pass reads it compares its immediate parent and itself at identical toolchain and spec/Core pins.

- Diff `dump-typed-bodies` with `diff -u`: lexical and concrete HIR, selected callees, types and locations, in deterministic owner order.
- Compare accept/reject and the full ordered diagnostics, with messages, notes and primary and related spans.
- Include grouped and bare operands, both GEN-14 decisions, a wrong-kind generic argument to a generic callee in an undecided run, a constant tuple index in and out of bounds, short-circuit versus graph reads, a cold field type query, a cyclic constant, #681, #734, test-only candidates, recovery and equal spans.
- Include an ERR-2 report that quotes `written_label` inside a runnable documentation example, with its primary span in the original comment.
- Exhaust ordinary rereads in one statement of a block body and check the single report and the next statement’s own reading. Exhaust the capture search in an arrow body and check its single report at the arrow. Exhaust it for a callback bound in one statement that fails in a later return, and check the report at the return.
- Repeat #1249’s table (totals, max, p95 and p99 for lexical and instanced Core, conformance, rejections and core_conformance), #821’s nesting curve and the three adversarial depths.
