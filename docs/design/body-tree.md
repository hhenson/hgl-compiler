# An untyped body tree between syntax and typing

**Draft for owner review, #1254.** Build one immutable body per source owner in the analyser. Declaration checking, candidate trials and instance checking borrow it and produce the existing typed HIR. The owner provisionally chose **1A**, normalizing only FN-7 arrow and block tails, and chose **2A**, keeping the early constant reader behind one private rowan adapter until #1041 replaces it. Agreement on this design is pending. Implementation remains blocked on agreement and its Chain A window.

The design follows #1243 finding 4(b) and the designer’s addendum (comments 37702 and 38282). The consolidated proposal, Fable review and owner response are on #1254 (47300, 47290 and 47401, question q-26461f12).

## The body tree

A reader starts at an owner, selects a root such as its body or a parameter annotation, then follows local IDs. For example, a block points to its tail expression, a call points to its callee and operands, and the label on an operand points to the token that names it. Two readings of that call share all of these records. Their expected types, selected callees, diagnostics and typed HIR belong to the individual readings.

### Illustrative Rust types

The sketch shows the proposed data and edges. Names and storage layout are provisional. Each ID is a distinct index type. A reference carried outside an owner pairs its local ID with the owner's identity.

```rust
struct OwnerId(u32);
struct ExprId(u32);
struct StmtId(u32);
struct BlockId(u32);
struct TypeSiteId(u32);
struct ConditionId(u32);
struct OriginId(u32);

struct BodyStore {
    owners: Box<[OwnerBody]>,               // indexed by OwnerId, frozen after building
}
struct OwnerBody {
    owner: SourceOwner,                     // declaration, test, store, run or instantiate item
    origin: OriginId,                       // whole written owner, including its header
    entry: Option<BlockId>,                 // None for an owner without a block body
    roots: Vec<(RootRole, NodeRef)>,         // ordered header and other non-entry roots
    exprs: Vec<Located<Expr>>,
    stmts: Vec<Located<Stmt>>,
    blocks: Vec<Located<Block>>,
    types: Vec<Located<WrittenType>>,
    conditions: Vec<Located<Condition>>,    // the distinct requires forms in the inventory
    origins: Vec<Origin>,
}
enum NodeRef {
    Expr(ExprId), Stmt(StmtId), Block(BlockId), Type(TypeSiteId), Condition(ConditionId),
}
struct Located<T> { origin: OriginId, form: T }
struct Origin {
    at: Location,                           // original FileId and half-open byte span
    form: WrittenForm,                      // includes ArrowBody, BracedBlock, Missing, Recovery
    written_node_count: usize,              // original subtree count, including the node itself
    tokens: Vec<(TokenRole, TokenSite)>,     // e.g. arrow, operator, label, binding name
}
struct TokenSite { at: Location, spelling: String }
struct Block {
    statements: Vec<StmtId>,
    tail: Option<ExprId>,
    tail_statement: Option<OriginId>,       // ExprStmt wrapper when the tail was braced
}
```

`SourceOwner` carries the existing lexical identity. `RootRole` names the slot, for example a parameter’s type or default, a return annotation, constant initializer or requirement. `WrittenForm` is the builder’s record of what was written, independent of rowan. In particular, `blocks[b].origin` retains `ArrowBody` when `=> e` becomes a block with a tail. Both fuel readers use the original counts on roots and statements. A synthesized missing child has an insertion span and a count of zero. A recovered written subtree retains its actual span, count and surviving children.

```rust
enum Expr {
    Literal(LiteralKind, TokenSite),
    Name(NamePath), ImpliedMember(TokenSite), Group(ExprId), Hole,
    Tuple(Vec<ExprId>), Sequence(Vec<ExprId>), Pair(ExprId, ExprId),
    Set(Vec<ExprId>), Keyed(Vec<KeyedEntry>),
    Range { lower: ExprId, upper: ExprId },
    ListComprehension(Iteration, ExprId), PackComprehension(Iteration, ExprId),
    PackKeyMembership { key: ExprId, keys: ExprId },
    Unary { op: TokenSite, config: Option<Config>, operand: ExprId },
    Binary { left: ExprId, op: TokenSite, config: Option<Config>, right: ExprId },
    Member { base: ExprId, name: TokenSite }, Index { base: ExprId, index: ExprId },
    Call(Call), FunctionReference { name: NamePath, args: Vec<GenericArg> },
    TypeOf(ExprId),
    Lambda { params: Vec<Parameter>, result: Option<TypeSiteId>, body: BlockId },
    Block(BlockId), If { guard: ExprId, then_block: BlockId, otherwise: Option<ExprId> },
    Eval { config: Option<Config>, target: ExprId }, Run { config: Option<Config>, target: ExprId },
    Missing, Recovered(Vec<NodeRef>),
}
struct Call {
    form: CallForm,
    callee: Callee,
    generics: Option<Vec<GenericArg>>,
    config: Option<Config>,
    operands: Vec<Located<Operand>>,        // in written order
}
enum CallForm { Ordinary, ExplicitApplication, UndecidedAngles, TypeCall, DeltaConstructor }
enum Callee { Expression(ExprId), Keyword(TokenSite) }
enum GenericArg { Type(TypeSiteId), Value(ExprId), UndecidedName(NamePath), Hole(OriginId) }
enum Operand { Positional(ExprId), Labelled(TokenSite, ExprId), Spread(TokenSite, ExprId) }
struct Config { origin: OriginId, entries: Vec<(TokenSite, ExprId)> }
enum KeyedEntry { BareKey(Located<TokenSite>, ExprId), KeyValue(ExprId, ExprId) }
struct Iteration { binders: Vec<TokenSite>, iterable: ExprId }
```

`Expr` above lists every variant in the proposal. Labels, literal kinds and operators retain their spelling. A bracket pair is a `Pair` within a `Sequence`. A keyed entry retains a bare field/key spelling for the reader to interpret. A `NamePath` retains its written segments and qualification. An ordinary call of a name such as `ok` keeps its callee expression. The reserved keyword of `error(…)` or `delta<T>(…)` is a keyword callee. `UndecidedAngles` retains the written operands and token sites for GEN-14. A defaulted argument that was left out has no operand entry. A missing required expression in a malformed argument has an entry pointing to `Expr::Missing`.

```rust
enum Stmt {
    Expr(ExprId), Return(Option<ExprId>), Local(BindingDecl),
    Assign { place: ExprId, op: TokenSite, config: Option<Config>, value: ExprId },
    For(Iteration, BlockId), While(Option<ExprId>, BlockId),
    Switch { selector: ExprId, arms: Vec<Case> },
    State(BindingDecl), Cache(BindingDecl), Inject(Vec<(TokenSite, Option<Config>)>),
    Start(BlockId), Stop(BlockId), When(Option<ExprId>, BlockId),
    Yield { time: ExprId, value: ExprId },
    Assert(ExprId), AssertRaises { code: ExprId, body: BlockId },
    Missing, Recovered(Vec<NodeRef>),
}
struct BindingDecl { keyword: TokenSite, name: TokenSite, ty: Option<TypeSiteId>, init: Option<ExprId> }
struct Case { origin: OriginId, label: Option<ExprId>, body: BlockId } // None for default

struct WrittenType {
    head: TypeHead,                         // written scalar, name/path, list, function, nullable, etc.
    args: Vec<TypeArg>,                     // nested type IDs or expression roots in slot order
    params: Vec<Parameter>,                 // function type's written parameters
    result: Option<TypeSiteId>,             // function type's written result
}
enum TypeArg { Argument(GenericArg), Unbounded(TokenSite) }
```

A `TypeSiteId` indexes a `Located<WrittenType>`. For `list<T, n>` the first argument is a type site and the second is an expression root. For `list<T>` the argument list ends at the element type. For `list<T, unbounded>` it ends with an `Unbounded` token. `TypeHead` also admits missing and recovered forms. `Parameter` retains the written name when present, modifiers, pack shape, optional type and default sites. Resolved types are published in a separate table keyed by `TypeSiteId`.

### One owner, from source to typed read

```hgl
module demo
const fn apply(f: const fn(value: i64) -> i64) -> i64 => f(value: 1)
```

Proposed slice 1 golden format below. Within each table assign IDs on first visit in source preorder, reserving the parent’s ID before its children. Print the owner and its roots, then type sites, blocks, statements and expressions in ID order. Inline origins as `@start..end/n`, where offsets are file-relative bytes and `n` is the written node count. Token sites have no count. The file ID is shared by all rows. The format omits empty tables and prints named operand roles explicitly.

```text
owner o0 demo.apply file=0 FnDecl@12..80/17 name="apply"@21..26
  root param[0] "f"@27..28 type=t0
  root result=t3
  entry=b0
t0 FunctionType@30..57/6 const fn("value"@39..44: t1) -> t2
t1 ScalarType@46..49/1 i64
t2 ScalarType@54..57/1 i64
t3 ScalarType@62..65/1 i64
b0 Block origin=ArrowBody@66..80/6 arrow="=>"@66..68 statements=[] tail=e0 tail_statement=none
e0 Call@69..80/5 form=Ordinary callee=e1 generics=none config=none
  operand[0] Arg@71..79/2 Labelled("value"@71..76, e2)
e1 Name@69..70/1 "f"
e2 Literal@78..79/1 Int "1"
```

Resolution binds `e1` to parameter `f`. The type reader publishes the function signature at `t0` and `i64` at each of `t1`, `t2` and `t3`. Typing follows `b0.tail` to `e0`, uses the label to match the first formal of `t0`, and reads `e2` with expected type `i64`. The call gives the result at `t2`. FN-7 checks it against the enclosing result at `t3` and emits the typed return of that call. The written label remains available for an argument diagnostic, and capture search can still select the six-node arrow scope.

### Pipeline and exit boundary

```mermaid
flowchart TD
    P["Parser output (rowan)"] --> B["Build once per owner"]
    subgraph E["#1254 exit boundary · body readers use IDs and semantic facts"]
    U["Immutable untyped body store"]
    U --> R["Resolve body names and ambiguous forms"]
    R --> F["Bindings, GEN-14 decisions and written-type facts by site ID"]
    U --> T["Type declarations and read instance obligations"]
    F --> T
    end
    B --> U
    P --> A["read (including body type scans), phases, forms, laws, signatures"]
    A --> F
    U -->|"constant root ID"| C["Private 2A adapter and early constant reader"]
    P -->|"exact written node"| C
    C -->|"early constant facts"| A
    T --> H["Typed HIR and checked instance bodies"]
```

At the **#1254 exit boundary**, converted body resolution, typing and instance-body reads use store IDs and semantic facts. The arrows from rowan identify the remaining syntax readers. The 2A adapter serves early constants until #1041. All passes keep their existing diagnostic responsibilities.

## Impact of desugaring only FN-7

Today `Typer::check_body` finds a `Block`, separates its statements from the tail, or finds an `ArrowBody` and extracts its expression. Under 1A, both `=> e` and `{ e }` produce a block with no preceding statements and a tail pointing to `e`. This removes the two ways of finding the tail in named and anonymous functions. `final_expression` still decides whether it returns a value, supplies inference evidence or is discarded. The origin records which form was written, its span and its node count. An empty block, an absent body and an explicit `return e` remain distinct. [Current body reader](../../crates/hgl_analyser/src/values/statements.rs)

The larger gain is that each reader gets named operands and stable sites without walking rowan again. Fable counted 1,263 rowan type references in `values/`, 141 in `resolve.rs` and 100 in `constant.rs` at `9edb776b`. Those counts measure the reach of the dependency. The port still has to convert the readers of each form, and its builder now owns child extraction, origin mapping and recovery. It makes no speedup assumption. With 2A the early constant reader keeps its references. Further desugaring could remove the source-form dispatch listed below. A decision that needs a type, binding, phase or instance still has to run with that information.

The inventory covers body expressions, statements and their addressable header operands. Each row lists the spellings retained, the rule that distinguishes them, the **current reader and possible saving** from a later rewrite, and the failure to check for. Module headers, imports and documentation remain inputs of their existing passes. Delimiters and trivia used only for rendering come from the source table. Reader paths below are relative to the analyser, with body readers in `values/`. [Parser node inventory](../../crates/hgl_parser/src/kind.rs) · [Pinned grammar mirror](../../crates/hgl_parser/tests/fixtures/grammar.ebnf) · [Rule coverage](../rules.md)

### Expressions and calls

| Written forms retained and their rules | Current reader and possible saving | Diagnostic risk of rewriting |
| --- | --- | --- |
| Integers, floats, strings/text blocks, bool, null, duration, tenor and temporal literals (EXPR-5, TYPE-2, TYPE-14, TYPE-17, LEX-25) | Decoding once could remove token dispatch in `expressions::literal` and `constant::literal`. Expected-type fitting, including integer magnitude under unary minus, remains. | Prematurely fixing `1` to i64 or `null` to a type can reject a valid candidate or hide missing context. Losing original spelling changes quoted diagnostics. |
| Bare and qualified names, explicit enum member/constructor and implied `.member` (UNIT-2, UNIT-10, TYPE-7, EXPR-5) | A bound reference could remove name extraction in `expressions::name` and `members::implied_member` after resolution. Implied members need the expected enum. | A shadowed name or alias can bind differently. Reporting an unknown field instead of an unknown enum member changes both code and site. |
| Grouping `(e)`, empty/singleton/multiple tuples `()`, `(e,)`, `(a,b)` (EXPR-1, EXPR-8, GEN-14) | Eliding a group could remove the `ParenExpr` delegation in `expression_read` and some `ungrouped` calls. Tuple arity and written grouping in restricted operands still matter. | A singleton becomes a scalar, a grouped generic comparison is misread, or a report moves from the operand to its wrapper. |
| Bracket sequences with values or pairs, empty brackets, holes, dense and timed traces (EXPR-5, EXPR-9, TST-3, TST-6, TST-7) | A chosen collection or trace kind could remove the entry-shape dispatch in `expressions::sequence`, candidate sequence reads and `evals::trace`. Only the place or candidate supplies that choice. | A pair may denote a dictionary entry or a timed cell. Dropping a hole, treating zero as absence or selecting a list early changes acceptance and trace diagnostics. |
| Braced sets including `{,}`, keyed braces including `{:}`, expression keys and named fields, block braces (EXPR-9, TYPE-5, CTRL-9, CTRL-10) | Knowing the schema could remove the set arm of `expression_read` and field/key dispatch in `keyed_literal` and `braces`. | An identifier key can be a field label in one expected type and an expression in another. Duplicate-key, duplicate-member and unknown-field reports have different sites. |
| Ordinary call, explicit generic call/construction, ambiguous `a<b>(c)`, explicit function reference `f<T>` (EXPR-2, GEN-8, GEN-14, FN-17) | A resolved callee form could replace `resolve::undecided`’s downstream lookup in `expression_read` and the call/constructor split in `arguments::typed_constructor`. | A comparison can become an application. A function reference can become an invocation. Both can change which name, generic argument or argument list is diagnosed. |
| Positional, labelled, spread and omitted arguments, empty argument lists, brace configuration and parenthesized options, explicit generic type/value arguments (EXPR-2, EXPR-10 to EXPR-13, FN-8, FN-18, FN-19, GEN-8, GEN-14) | A bound argument list could remove slot placement in `arguments::assign`, brace matching in `operators` and spread dispatch in `forwarded_packs`. Binding requires the selected signature. | Sorting into formal order can change evaluation or which duplicate label is reported. Inserting a default too early loses its defining site. Flattening a spread loses pack keys. |
| Bare, qualified, explicitly specialized and anonymous callbacks, lambda parameters with written or inferred types, explicit or inferred result (FN-7, FN-14, FN-17) | A resolved callable could remove form dispatch in `function_arguments` and parameter extraction in `anonymous`. Capture, scope and callback result checks remain. | An open callback can be falsely rejected during a trial, or a forbidden capture reported against the call instead of the captured name. |
| Unary minus/negation, arithmetic, equality, ordered comparisons including `<=>`, configured symbols and calls by name (EXPR-1, EXPR-10 to EXPR-13, GEN-4) | Recording an operator identity could remove token decoding in `symbols::unary` and `binary`. A common call representation would still need symbol-specific operand/configuration order. | Reordering the left operand, configuration and right operand can change the first failure. Reporting a synthesized callee loses the operator span. |
| Boolean conjunction/disjunction and their named or configured forms (EXPR-6, EXPR-13, GEN-5) | A phase-specific operation could replace the logical arm of `symbols::binary_link`. Short-circuit facts in value code and selection in graph code still differ. | Eager evaluation can reject an otherwise guarded read on the right or hide a graph candidate failure. |
| Member/index access as a value, child endpoint, enum member or pack entry (EXPR-7, GEN-17, GEN-19, GEN-21, ERR-6, ERR-14) | A selected projection could remove parts of `members::member` and `index` dispatch to structural, atomic and user operations. The base type and phase decide which access is meant. | A strict dictionary read, an invalid child or a constant out-of-range index can be reported as a generic call mismatch. A synthetic string key loses the member-name site. |
| Reserved type calls `str`, `bytes`, `any`, `error(message: …, code: …)`, and `delta<T>(…)` (LEX-10, TYPE-8, ERR-4, TYPE-16) | Preclassified forms could remove keyword/argument extraction in `results::type_call` and `deltas`. Preserve current unread paths and named-slot checks. | A missing message, unexpected label or conflicting delta entry can be accepted or reported at a different operand. |
| Contextual `ok`, `err`, `is_ok`, `is_err`, `capture` and ordinary calls with qualified names (ERR-2 to ERR-4, ERR-7, ERR-13) | A reserved-form tag could replace spelling dispatch in `results`. Selection of the expected envelope, proof of payload and capture phase still require typing. | Stripping qualification or labels can suppress a positional-argument error or report a member name as reserved. |
| Cold `type(e)`, the written `Type` in a generic argument, ordinary value calls including `const(name)` (TYPE-18, GEN-14, FN-5) | A typed query could bypass `type_queries`’ operand lookup once its answer is known. `read` still needs the formal’s kind and may defer the query. | Evaluating the operand adds runtime effects or a false constant cycle. Discarding it early loses its type error or instance-selected result. |
| Endpoint/activity and capability operations, formatting calls, reflected pack views and law predicates written as calls (TIME-4, TIME-8, TIME-9, FMT-3, GEN-9, GEN-10, GEN-18) | Recognizing the bound operation could remove repeated dispatch in `endpoints`, `capabilities`, `format_calls` and `law_calls`. A plain call retains its spelling until lookup. | Converting a coincidentally named call into an intrinsic can change admission, report a format error before its operand is known, or lose a phase or bare-operand diagnostic. |
| Half-open range, list comprehension, named pack comprehension and pack-key membership (EXPR-16, EXPR-17, FN-19, GEN-17, CTRL-16) | A specialized loop could replace iterable/element dispatch in `control::list_comprehension` and pack dispatch in `forwarded_packs`. Bounds, key kind and unrollability require context. | Turning any of these into an ordinary loop can lose the fixed extent, reject a valid key guard or report faults in an unselected pass. |

### Statements, owners and header operands

| Written forms retained and their rules | Current reader and possible saving | Diagnostic risk of rewriting |
| --- | --- | --- |
| Block with or without a tail, expression statement, explicit bare/valued return, missing/native body (FN-7, CTRL-5, CTRL-10, SOURCE-4, NATIVE-3) | Only FN-7’s two tail paths coalesce in `statements::check_body`. Explicit return and discard dispatch in `statement_read` still needs the signature, control target and hook. | Replacing every tail with `return` can reject a resultless function, turn a block value into an early exit or mask fallthrough. |
| `let`, initialized `var`, typed uninitialized `var`, with or without an annotation (EXPR-3, EXPR-4, CTRL-11) | Shared binding construction could simplify `statements::local`. Its mutability, type/category and definite-assignment branches remain. | Inventing an initializer hides a read-before-assignment or changes the nullable exception. |
| Simple rebinding, field/index places, nested places, plain and configured compound assignments (EXPR-3, EXPR-14, EXPR-15, EXPR-18, FN-15, GEN-20, GEN-21) | A place tree and operator ID could remove token matching in `statements::assignment` and `compound`. Compound operators have their own identities under EXPR-18. | Expanding to a read, binary operation and write can evaluate an index twice, change mutation order, or move the immutable-place error. Preserve the implementation status of EXPR-18. |
| `if` with no else, else block or else-if, switch with case labels or default (CTRL-1 to CTRL-6, CTRL-10, CTRL-13 to CTRL-16) | Common branch storage could remove child discovery in `control`. Constant labels, nullable outcomes, graph selection and escaping assignments still need separate checks. | Premature expansion can lose a duplicate-label site, change return coverage or report an unselected branch. |
| `for` with one or two names, range or collection iterable, `while` with or without a condition (CTRL-7, CTRL-8, CTRL-12, CTRL-15, CTRL-16, EXPR-16) | A common loop header could remove binder/header extraction in `control::for_loop` and `while_loop`. Phase and iterable type decide unrolling and binder roles. | A synthetic iterator can mask connection or range errors or place a binder’s error on the whole loop. |
| `state`, `cache`, `inject` with individual names/configuration, lifecycle `start`/`stop`, `when` with or without a header, `yield time: value` (FN-2, FN-9, TIME-3 to TIME-9, SOURCE-1 to SOURCE-4) | Shared initializer/header records could remove source extraction in `node::read_initializer`, `inject`, `read_hook` and `yield_statement`. Classification and lifecycle checks still need each role. | A hook-order, unguarded payload, invalid publication or yield-time error can disappear or move to a synthetic call. |
| Named/integration tests and documentation fences, plain `assert` or `assert raises`, `eval` or `run` with optional configuration, application store and run statements (SDOC-9, TST-1 to TST-5, TST-10, TST-17, UNIT-14, RUN-1, RUN-6) | An owner tag could replace enclosing-syntax searches in `evals` and `phases`. The test scope, trace contract, raises code, entry and configuration checks remain. | A test candidate can leak into production. A phase, trace, raises-code or configuration diagnostic can point outside its test or source fence. |
| Written scalar/named/qualified type, tuple/list/set/dict/window, signal/endpoint/atomic/result/error/delta, nullable suffix, pack member and `strip_null`, nested arguments, absent/fixed/`unbounded` size (TYPE-1, TYPE-3, TYPE-9 to TYPE-16, GEN-3, GEN-13, GEN-17) | A resolved type site could remove rescans in `read/scan` and `values/sizes`. Extents and generic values still need separate roots. | Flattening a type loses which inner argument was nullable, where a size failed, or which key became invalid only in an instance. |
| Ordinary/const/var/ref/function parameters, positional/named/reflected packs with exclusions or cardinality, configuration parameters, generic type/value/pack parameters and optional/ref result (FN-5, FN-8, FN-15 to FN-19, GEN-1, GEN-13, GEN-17) | Readers could share ordered signature slots in `read`, `signatures` and `function_arguments`. No body-typing check disappears merely by replacing these header spellings. | Dropping a modifier or collapsing two slots can hide a bad default, pack position, result mode or callback signature. |
| Constant initializer, parameter/generic/field default, inherited field assignment, enum number, property domain/identity, explicit `instantiate` and its `_` (UNIT-7, UNIT-8, UNIT-13, TYPE-4, TYPE-7, GEN-8, GEN-9, GEN-13) | Explicit roots replace operand rediscovery in `values/constants`, `operator_defaults` and `instantiations`. Folding or inserting a default still requires its defining scope. | Duplicating a default can repeat a diagnostic at each call. An instantiate hole is a materialization request and a trace hole is an absent cell. |
| `requires` negation, grouping, conjunction/disjunction, equality/membership/`is`, sets/categories, bare Boolean terms, predicate/operator calls with argument modes and optional result, `each`/`any` binders (GEN-3, GEN-10, GEN-15 to GEN-18) | A condition tree could remove clause/operand extraction in `requirements` and `quantifiers`. The solver still chooses membership alternatives, answers and result constraints. | Treating a requirement as a value call, or flattening its quantifier scope, can reject a valid candidate or attach the failure to the wrong requirement. |
| Missing child, empty but legal construct, skipped tokens or recovered subtree (ERR-9 and the enclosing form’s rule) | An explicit recovery variant replaces repeated optional-child handling in `expression_read` and `statement_read`. The legal empty forms must remain individually recognizable. | Manufacturing a value for missing syntax can suppress the parser report, double-report the construct or skip later valid siblings. |

The cheapest later candidate to investigate is grouping in ordinary expressions. Its typed read already delegates to the inner expression. Even that change would need to keep group-sensitive header operands, written counts and diagnostic spans. Rewriting symbols as calls or brackets as concrete constructors would save more dispatch but would require the builder to know evaluation order, phase or expected type. Keeping those decisions in the reader lets a single untyped subtree serve several valid readings.

## Body store, semantic tables and lifetime

In `analyse_with_test_candidates`, build the store once assembly and declaration establish module, declaration and test identities, before body name resolution. Walk parser output in source order. Each owner has immutable vectors of expressions, statements and blocks addressed by local IDs. A block holds ordered statements and an optional tail. A call holds the written callee, generic arguments, ordered operands with labels or spreads, and configuration. Store nested function and hook roots within their owner with their own scope boundaries. Provide separate owners for tests (including fences), application store/run and explicit instantiations. Every written type has a site ID and roots for its extent and value arguments.

Resolution publishes bindings by name-use ID and GEN-14 decisions by expression ID. The written-type reader publishes the resolved type by site ID and generic arguments by call-site ID. During migration, join the current file/start-offset tables to the recorded sites. The final `Env` tables use owner and local ID. Keep the origin ID beside a typed value in an analyser-private read result. Copy it into candidate operands, reread requests and obligations as needed. Roll speculative records back with their reading. Public `hir::Expr` keeps its existing layout.

An origin holds the original file, byte span and token sites for names, labels and operators. Keep spelling used by diagnostics, including mapped runnable-fence tokens. #1253 supplies original text and lines. Distinct written occurrences can share a span. The temporary index from #1039 step 4 is sorted per owner and reproduces `node_at`’s outermost exact-span match, including misses, for `syntax_of` and remaining location callers. Both the wrapper and operand remain addressable where normalization merges them. [Current offset tables](../../crates/hgl_analyser/src/values/env.rs) · [Reread and rollback code](../../crates/hgl_analyser/src/values.rs)

The store is immutable and `Send + Sync`. IDs live with their owner. Share storage while any consumer can request an instance. Lowering currently requests bodies after analysis from `run_wiring` and its instance walk. #1040’s instance-output stage moves these reads into analysis. Cached Core in #1043 must still retain its owners for instances made by later programs. A closed program can release the store after its last possible request.

## Diagnostics and reading limits

The parser publishes recovery diagnostics. The same semantic pass keeps responsibility for each existing rule, category, code, message and primary/related location, in the same order. Preserve unread HIR, warning publication, guarded CTRL-16 branch reports and the `Mark`/`take_back` trial boundary, including `keep_flow` and the debug rollback assertion.

Record the original node count on **every written statement and root** before normalization, including the whole declaration, arrow, node declarations and hooks. Preserve original scope kinds and traversal order. Removing a wrapper during conversion must leave the written program’s fuel unchanged.

| Consumer | Budget and observable result |
| --- | --- |
| `Typer::begin_construct` and `may_reread` | Use the saturating original allowance of `10_000 + 16 * written_node_count`, including the initial declaration allowance. Preserve the nesting rule and individual charge sites, suppression in speculative solver runs, the single exhaustion report that survives rollback and the next statement’s independent allowance. |
| Callback capture search in `values/callback_phases.rs` | `report_scope` chooses the first enclosing eligible written statement or arrow body in traversal order, falling back to the declaration. Use that scope’s original allowance and charge each distinct alternative `max(1, written_node_count)`. On exhaustion report once at that scope. This is why the FN-7 tail retains its arrow marker. |

The owner retained `reading.limit` as an implementation bound, to revisit after #1039 (#1243, comment 40446). At the compiler pin it is a local diagnostic citing EXPR-5. [Construct allowance](../../crates/hgl_analyser/src/values.rs) · [Capture search and scope selection](../../crates/hgl_analyser/src/values/callback_phases.rs)

## Consumers and Chain A order

1. #1039 step 1 and all six #1252 splits have landed. Keep `Env`, modes, flow, results, the requirement solver and candidate selection separate. In shared files one author takes #1039 steps 2–4, #1040 steps 1–3 and its instance-output stage, then #1254 in W3. The controller places intervening fixes between slices (#1243, comments 38373, 38655, 39851 and 40623).
2. #1249 cached discarded literal-fit trials. Reads fell from 71 to 47 on conformance and 460 to 355 on core_conformance. The maximum baseline statement was 19. The eight-deep nullable/list comparison stopped exhausting fuel. The 40-deep wrap and 13-deep resultless callback still exhausted it. Cached mode had workspace-test coverage only. Keep the prototype off main and reuse the recorder from `spike/1249-reread-recorder` at `468aac7902257d98409b27e8dac199d9e8772291` (#1249, comments 39003 and 39435).
3. A body ID replaces only the node in #1039’s call-scoped callback key. Expected type, membership alternative, flow, modes and other observed inputs still matter. An incomplete key rejected valid `score([value])` across `T in {i64, f64}`. Trial and committed reads need a pure result or effects applied exactly once on commit. #821’s linear nesting and step 3’s partial-type/inference-variable pilot have separate acceptance tests. The deferred **typed** arena and solver return to the owner if the pilot preserves acceptance and diagnostics at no greater cost (#1039, comment 39437).
4. #1040 owns instance identity, worklist, obligations and root diagnostics. Body IDs are independent of instance keys. Attach the lexical owner and statement/operand ID to each obligation. A regional reread needs its entry flow from #1040 plus concrete signature, substitutions, functions, packs, constants, answers and test scope. Preserve declaration-time checks, rereading when a selected result changes and the GEN-7 fault site and path to the making root. Lowering reads the checked instance set. Substitution-only instancing stays deferred.
5. **2A is decided.** The early `constant::read` remains on rowan behind one private adapter. Callers supply owner/root ID, expected type and scope. The adapter finds the exact written node and returns the existing reader’s result. Its parse input lives as long as it can be called, separately from the shareable store. Keep cycles, faults, unevaluated constants and deferred type queries intact. #1041 removes the adapter when its typed-HIR evaluator takes these operands. #1041 also owns constant equality.
6. At #1254’s exit the converted body resolver, typer and instance readers take IDs and semantic inputs. Existing `read` (including body type scans and early constants), `phases`, `forms`, `laws` and `signatures` still use syntax in their own passes. #1043 owns eliminating the remaining syntax reachable through `Program`, final layout, mutable side tables and Core caching. Account for `ModuleFile.syntax`, instantiations, `hgl_doc::extract` and the driver’s run-config replacement with appropriate metadata or parse input.

## Migration and evidence

1. Build origins, roots and counts alongside the existing reader. Add builder unit tests and a deterministic text dump with a golden for each form and recovery shape above. In slice 1, run both representations in debug over the suite and corpus. Compare every stored count with rowan and the site index with `node_at`, including equal spans, misses and fence positions. Assert `Send + Sync` for the frozen store and count builds per owner.
2. Convert lexical readers and instance uses by family, including tests, hooks and header operands. Use an owner-local mapping at mixed boundaries. Each family has one production reader and one publisher of diagnostics. Maintain a growing checked list of converted files. Fail a slice if a listed file names `SyntaxNode` or `SyntaxKind`. The builder and 2A adapter are explicit exceptions outside that list. Remove transitional joins as their callers switch to IDs.
3. Compare each slice with its immediate parent using the same toolchain and spec/Core pins. Introduce a test-only `dump-typed-bodies` helper and use the same dumper for both checkouts. Serialize lexical and instanced HIR, types, selected callees and locations in deterministic owner order. Compare with `diff -u`. Compare accepted and rejected outcomes and ordered diagnostics including quoted messages, notes and related spans. Include a runnable fence with `let r: result<i64, error> = ok(written_label: 1)` and check the ERR-2 message and exact label span in the original comment.
4. Exercise #681/#734, test-only candidates, cold type queries, equal-span wrappers, recovery, and capture search exhausting its alternative budget in an arrow body. Check the single exhaustion report and the following statement. Repeat the spike recorder’s counts and distribution (total, max, p95, p99) for lexical and instanced Core, conformance, rejections and core_conformance. Compare #821’s nesting curve and the three adversarial depths with the immediate parent.
5. Run fmt, workspace Clippy and tests with rollback assertions, `scripts/compare-emit.sh` for C++ and exit results, Core cases, runnable docs and runtime/SDK gates. Report the release Core and depth-90 timings, stack use, peak memory during coexistence, builds per owner and skipped scope. This port preserves the existing partial and unsupported rules recorded in the rule ledger.
