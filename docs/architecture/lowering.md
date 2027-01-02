# Lowering

`hgl_lower` says what follows from the language's rules alone, before
any target writes a program. It depends on `hgl_analyser` and
`hgl_diagnostics`. Each module reads the analysed body, and the optimiser
returns plans that preserve its places and source spans. The first pass
uses the checked Core string operator and the body's local declarations.
Further passes belong beside it in `hgl_lower::optimise`.

The one entry is `Lowered::of(program, &limits, diagnostics)`. Its caller gives
the `Limits` (FN-17, CTRL-5), whose defaults are in `limits`, and a transpiler
reads them from `Lowered::limits()`. `limits::check` is for a program that no
target writes. Each command that lowers gives the limits of its own
[options](cli.md#limits-of-lowering), and a target's driver those of the
command's arguments. `lower` and `check_program` are the same two with the limits
apart, for tests. `Lowered`
(`#[non_exhaustive]`) holds the program, its `Instances`, its `Readers`,
its `Runs`, `Services`, `Graphs` and `Nodes`.
A transpiler reads these from `&Lowered`.
`Lowered::facts` gives a writer the program's declarations without their bodies.

| Module | What it decides | Rules |
| --- | --- | --- |
| `copies` | Where a value is copied: which `let`s and loops take a copy, what a name refers into, whether what a call gives is its own; which structs are values (`by_value`) | the owner's rule (compiler issue 151), FN-13, FN-15 |
| `instances` | Which instances a program asks for, including generic value functions and packed calls. A pack's captured types and keys identify its instance, and each capture becomes an individual parameter. Ordinary const inputs identify the instance where a compile-time check reads them. For a deferred candidate or a call that forwards packs, the compiler follows the call with the instance's types and entries in place to discover that demand. The analyser's monomorphisation pass (`hgl_analyser::monomorphise`) finds and makes them under the command's limits before lowering starts; identity is its `InstanceKey`, and each body is the one entry of the analyser's instance table. Lowering reads each by its position and adds a target's name (`Instance::suffix`). The pass also gives what an eval's run and an application's run are wired with (`run_wiring`, `run_result`). | FN-1, FN-8, GEN-2, GEN-10, GEN-13, GEN-16, CEVAL-1, CRUN-8 |
| `runs` | What an eval's run is, and an application's run statement (`RunPlan`, #1950): its bounds, the entries of `eval{...}` in the order written and the injected `run_config` for the rest; each input it evaluates before its entry is wired, in evaluation order, a trace given to core's `replay` or a `const` argument or default held; whether those parts are held one at a time (EXPR-2); the target's call over them, a held call or a lifted value function; what core's `record` records, and whether the result is compared read whole; its mode. An application's bounds are every field of the `run_config` it injects, and its result is recorded and compared with nothing. A target finds an eval's plan by its module, its test and the place of its `eval` (`Runs::eval`), and an application's by its module (`Runs::application`). `Runs::test` gives both targets the statements of a test, including trace comparisons and the bodies of `assert raises` blocks. Boolean assertions use `code::Value`. Ordinary statements, trace cells, run arguments and application store statements retain typed code | CEVAL-1, CEVAL-2, TST-3, TST-4, TST-5, TST-8, TST-10, UNIT-14, RUN-1, RUN-3, RUN-6, CRUN-2, CRUN-8, EXPR-2, EXPR-13 |
| `services` | One numbering of the program's service instances, what each body calls of them (`Sites`: clients, graphs composed, temporal children with all each reaches, channel calls, an adaptor's reads and assignments), and for each run that binds or reaches one a `ServicePlan`: its bindings in evaluation order, one graph for each and for each use of a generic one, what serves each instance, and each channel call with its instance. A call holds an instance's number, which no run changes; a channel call with no `path` gets it from its graph. The module drives the monomorphisation pass, since which adaptors are instantiated depends on what the instances made call. A run that fails admission is reported and has no plan (`codes::local`). `admit` does this alone, for `hgl check`. For a target, `AdaptorBody` is an adaptor as a graph: a parameter for the name of each instance it serves, for its `keys` or `requests` or what is sent on a channel, for the name and the wake of each channel it calls with the status and the error it reads of it, and a local for each output. `Services::called` is the instance of a call in a `wire` run, and `types` and `name` say what it carries and is called | SVC-3 to SVC-6, SVC-11 to SVC-13, SVC-16, SVC-28, SVC-35, SVC-40, RUN-2 |
| `pieces` | What a piece a target writes reaches (`Reach`), and whether a test or an application reaches a form the target does not write (`blocked`) | |
| `graphs` | What a child graph of a graph's `if`, `switch` or `for` takes, the value of a `switch` label, the `var`s a branch assigns, which paths return | CTRL-6, CTRL-7, CTRL-11, CTRL-14 |
| `each` | Lowers composition loops, a `while` among them, to an `Each`: what it iterates, an operand where that is a connection, and the statements of one pass. In a loop with a temporal return, it exposes the fixed positions or constant range values before selection lowering. It first gives a returning `if` that is an argument a `let` of its own where its second branch has work whose order can show (`held_argument`). | EXPR-2, FN-3, CTRL-5, CTRL-7, CTRL-12, CTRL-15 |
| `body` | Lowers each graph's body whole, for a target to print (#1657): a declaration's, an instance's and an adaptor's in `Lowered::graphs`, and an anonymous function's on its one `Call`. A `GraphBody` holds the `Graph`, whose captures are its parameters, and the typed body where the passes of a loop that returns, or the `let` of a returning argument, are written out in it. A graph past the command's budget of passes is a refusal, which the target reports where it writes the graph | FN-3, FN-17, CTRL-5, CTRL-15, SVC-10 |
| `statement` | Says what each statement of a graph's body is, in turn, with what those before it bind (`statement::run`). It asks `selection`, then `wire`, then `choice`. A statement that wires nothing is one step: `Evaluate` for value code, `Reserve` for a connection given later, `Leave` for a bare `return`, `Refused` for one not expressed. Value code stays the typed tree (`Ordinary`), and an `if` or a block in it whose statements wire is lowered beside it (`Inside`). What a statement holds, a selection's child and a loop's pass among it, is lowered with it. `Statement::ends` says that the statements after it are in it | FN-3, FN-7, FN-9, CTRL-1, CTRL-5, CTRL-14, EXPR-2 |
| `choice` | Lowers what a graph composes in place: an `if` or a `switch` over an ordinary value to a `Choice` of arms, and a block to a `Block`, each with its statements lowered and, where it gives a connection, what it gives. An arm shares the graph's locals. It finds the locals a `switch`'s cases bind that outlive it | CTRL-1, CTRL-6, CTRL-10, CTRL-11, CTRL-13, CTRL-15, UNIT-12 |
| `selection` | Lowers runtime `if` and `switch` to `Step::Selection`. Its key is an operand of its statement. Each branch is a graph with its captures, statements and outputs, which is wired with the graph around it, whether or not it is ever selected. Statements that follow a returning selection are copied into each branch that goes on. Where they make a call that wiring makes once, or their order with a later branch's work can show (`wired_calls`), the copies are marked (`Selection::shared`, `Block::shared`). They are too where several branches bind, on a path that goes on, a connection with a plain abstract struct in it that the statements read, and the mark names it (`Shared::settles`, TIME-9a.1). A regular arm supplies its sources in its last statement, using a silent connection for an unwritten value. A `switch` with no `default` has a failing `Key::Unmatched` branch with no statements or sources (CTRL-6). | CTRL-2 to CTRL-7, CTRL-13 to CTRL-15, FN-3, FN-9 |
| `wire` | Orders graph calls, calls of services (a `Call` of the interface, whose `path` is set aside and whose `timeout` is an input), asks of meshes (`Ask`, which names no body), lifted calls, reads, captures, constants, silent inputs, views and bindings as flat steps. Each temporary has one use. A capture owns a child graph. `Child` selects a member, a position settled at composition or a child to follow. `Made` assembles a fixed list or replaces a member, innermost first. `Unsized` takes a fixed list as the unsized one that a temporal parameter declares (TYPE-10). Lowering places a read at the producer, at the consumer or in a separate step. The `hgl_hgraph` boundary test uses `proc-macro2` to count the remaining HIR paths in the printer (#1656). | FN-3, FN-6, FN-7, FN-11, FN-16, EXPR-2, EXPR-7, EXPR-9, EXPR-15, CTRL-14, TIME-9, TIME-10, TYPE-9, TYPE-12, TYPE-14, UNIT-8, ERR-4, ERR-7, ERR-12, ERR-15 |
| `wire::dispatch` | A call of a dispatch as a `Call` whose `dispatch` says what it chooses. The inputs are lowered once, against the dispatch's own signature, and each `Arm` says which of its parameters takes each of them. The structs and the candidates depend on the program that is run, so there is a `Plan` for each set of programs that choose alike: the arms, whose places are the numbers of the switch, the number of each concrete struct and that of the block. `Plan::plain` is the arm of a plain call. Each arm is wired before the run, as each case of a `switch` is. A sink that only some programs can choose is marked for those alone (`Graph::holds_sink_in`). A read of an argument is a step of its own, since the arms share it. | GEN-39e, GEN-39f, FN-3 |
| `rounds` | By program, which dispatch calls lead back to the graph that they stand in (`Plan::rounds`) and which lead into such a round from outside (`Plan::enters`). The analyser finds both while it checks what a program calls, and this pass looks each lowered call up by its caller's instance and its place (`dispatch_round`). A target opens a table of layouts at each call that enters, `hgl_engine::Layouts` in the engine and `hglrt::Round` on hgraph, with the bound `wire::LAYOUTS`. A layout's key is the arm and `Call::layout_values` | GEN-39g |
| `simple` | Recognizes ordinary literals, including negated literals, and locals (`Simple`) for `hgl_rust`. It decodes literal trace publications (`literal`, and `entries` of a set or a dictionary) and converts duration offsets or datetime literals to microseconds from the start (`micros`). Ordinary value and trace literal recognition excludes widened expressions. | EXPR-2, LEX-7, UNIT-7, TST-7 |
| `types` | A struct's fields and descendants, whether a struct has none, and which values are read whole only where they are all valid | TYPE-3, TYPE-4, TYPE-9, TIME-1 |
| `facts` | Nothing: the names, kinds, fields and signatures of declarations (`Facts`), with no body, for the writers to read in place of the analysed program | UNIT-4, FN-1, TYPE-4, TYPE-7, UNIT-13, NATIVE-6 |
| `vocabulary` | Nothing: the types, constants, literals and endpoint operations that facts and lowered forms are said with, under one path. No expression, statement, body or callee of the analyser is among them | TYPE-2, LEX-11, TIME-9 |
| `code` | Hook blocks, binding modes, choices, publication and exit, and what a call calls (`Target`) | EXPR-3, EXPR-19, FN-7, FN-13, GEN-5, CTRL-10, TIME-7 |
| `operations` | The checked list of core's native functions, each by its name, form and declared types (a function's type parameters by position, GEN-8, and the types of those that its signature does not name, such as a policy). Analysis and the selected target body determine failure and effects. `Operations` finds the row of a declaration, and `code::Target::Operation` names it. A row marked `ahead` is one that a runtime may have before the pinned core declares it | NATIVE-1, NATIVE-5, NATIVE-7, OPS-4, ERR-5 |
| `store` | `Keys::of` expresses store keys in a node's or source's configuration for checks at attachment. It follows fixed arguments through value helpers, using the selected instances and defaults. It identifies core's recorder separately. Keys that change around a cycle are left to the operation | CAP-6, TIME-8, TIME-12, CRUN-8 |
| `nodes` | The interface, storage, checks and executable hooks of each written node. Also which inputs a `ref` result designates and how | FN-2, FN-16, FN-20, TIME-3 to TIME-10, GEN-2, ERR-15 |
| `meshes` | The meshes that each application and test asks, each with its generic arguments (`Mesh`): its implementations as graphs, and the table from a key's struct to one of them. For each run, what is asked from outside and in line, and the groups of joined meshes, one host each (`MeshRun`). `Stands` says of an ask in a graph whether it is in line and at which path, as the graph is composed. It warns of a mesh that nothing asks in line | MESH-2, MESH-3, MESH-8, MESH-9, MESH-10, GEN-40 |
| `services::flow` | What reaches each output an adaptor assigns and each key, request or value that an adaptor or a run's entry sends (`Flows`, `Summary`). It walks the typed bodies with what reaches each argument, into the graphs they call, and takes the outermost temporal child as one node (`Child` names it for a report). A source is a step of a cycle, or a dependence through a call of a service. It is certain, or possible where only the building of the graph decides. `services` reads it to time each run (below) | SVC-23, SVC-25, SVC-39, CTRL-1, CTRL-2, CTRL-5, CTRL-15, EXPR-7, ERR-7, MAP-1, RED-5 |
| `optimise` | Which `str` and `bytes` assignments append in place, which concatenations are written as ordered append pieces, and which constant expressions may make a `bytes` | TYPE-1, TYPE-24, EXPR-3 |
| `reasons` | The named forms lowering does not write. Each `Reason` has a name and display text, with its rule where known, and the issue that tracks it or why it has none. A program in `tests/lower/reasons.rs` reaches each of `WIRE`, but for `WIRE_FIELD_DEFAULT`, `MAP_DEFERRED` and `RULED_OUT`. The last stands where a check has already rejected the form: it is a fault of the compiler and no form to write. Both emitters report a refusal through `Reason::report`: a form not written yet as a local `target.unsupported`, with a link to its issue where the reason has one and no note where it has none, and `RULED_OUT` as `compiler.fault`. The hgraph emitter also uses `Reason` for each of its own refusals, and no site of it takes display text. The Rust emitter does so in `graphs.rs`, `graphs/loops.rs`, `graphs/test_body.rs`, `nodes/capabilities.rs`, `nodes/parts.rs` and `nodes/values.rs`, from `hgl_rust::reasons`; its other files still accept display text. A report carries the reason's name as `unsupported_reason`. See `EACH`, `SELECTION`, `WIRE` and `RUNS` in the [lowering refusal catalogues](../../crates/hgl_lower/src/reasons.rs). | the rule a reason names, if any |

Two modules decide nothing, and a third almost nothing. They re-export
what the analyser decides, so that a target names it through lowering:
`canonical`, the canonical text of a type and of a generic argument
(`hgl_analyser::canonical`); `packs`, private, the parameter slots of
an instance with packs (`hgl_analyser::pack_slots`, FN-8, GEN-10,
FN-17); and `calls`, what a parameter left out is given and a field's
default (`hgl_analyser::call_inputs`, UNIT-7, UNIT-8, TYPE-5). `calls`
adds one fact of its own: whether a part runs statements of its own
(`changes`, EXPR-3), which `wire` and `runs` read to hold parts in order (EXPR-2).

The analyser exports what it works out and a target would otherwise
work out again: which declarations are sources (`Module::is_source`,
SOURCE-1), an integration test's limit (`INTEGRATION_LIMIT`, TST-17),
whether each expression is a connection or an ordinary value
(`hir::Expr::category`, FN-3), and whether each call is lifted (the
`lifted` of `hir::ExprKind::Call`, FN-6). The last two are written on
every expression once its body is read, from the one rule the typing
pass reads by (`values::lifting::category`), and again on an instance's
body (`Program::make_instance`), where each operation the declaration
requires is the call of its candidate and what it gives is settled.
A lifted call's arguments that are connections are its node's inputs,
and the rest its configuration. The targets read them (compiler issue
270).

A target says from `operations` which operations its runtime has
(NATIVE-7). The hgraph target names each (`names::operation`) and keeps
the few that the library has no function for (`runtime::provides`). Tests
compare the list with the pinned core, the hgraph target's answer with
the library's headers, and each Rust body that can fail with `fails`.
After a pin of core that adds a native function, add its row.

A program can hold another core than the pinned one. A native of it that
has no row is asked for by the name its declaration gives
(`names::provider`), and the library's headers answer. It is reported
where that name is an operation's of the list with other types.

The Rust graph writer uses typed local names and variable kinds. Its test
writer reads the time, value and publication kind of `hir::Cell` and
delegates literal decoding to `simple`. The boundary check looks for
zero `ExprKind::` and `Callee::` paths in the emitter sources.
N3 (#3563) introduced lowered values for the written node hooks below.
[Rust emitter boundary test](../../crates/hgl_source_checks/src/tests/rust_boundary.rs)

## Written nodes

`wire::readers::Collector` numbers each input variant as a run or graph
wires the call (ERR-12, ERR-15). This includes the fresh locals of each
expanded loop pass (CTRL-5). Once wiring ends, `Readers` keeps the reads
in that order for node planning and emission. A held result taken as its
nullable makes no variant. It is a read step before the call, so that the
call is equal to one given the nullable by its producer (FN-3).

`Lowered::nodes` holds one `Node` per concrete body and input variant.
`NodeId` names its declaration, optional instance suffix (GEN-2) and
optional reader number (ERR-15). Native nodes stay separate. The work of a
source is `Work::Source`: its body as stages that run without a stop, cut at
each `yield` (SOURCE-1 to SOURCE-4). Each `yield` says what its time counts
from and whether it gives a whole value or a delta. hgl-rust writes the stages,
and hgraph the typed body as a coroutine.
Locals keep their body indices and roles. Settings and inputs follow
the signature. The output may be a reference (FN-16). State and cache
cells keep their initialisers in source order, before the start hook
(TIME-5, TIME-6). Injections include the timer and any capability a target
may decline. Since N1 (#3287), the C++ emitter reads these facts from the
node plan. A `Typed` reference identifies a hook or cell initialiser by
its statement position in the owning concrete body.

`Work::Handlers` omits handlers that need a timer when none is injected
(TIME-3). A header selects every input, named inputs or none. The last
makes `modified([])` true in the body. Mixed selectors remain a refusal
at the written position, so a target can still report an earlier
unsupported injection first. A hook or initialiser keeps its position
in the concrete body for typed walks of capabilities and observers.

A handler tests `Woken` first where a timer is injected, then every
`Valid` in header order, then `Modified` and `Holds` in conjunct order
(TIME-3, TIME-4). This includes inputs required by the node. A target
skips only validity it has already checked. In particular, a followed
result can defer all validity checks to its handlers (FN-16).

`code::Block` holds the actions of start, each handler and stop.
`Let` owns a value or refers to an unchanged one, using `copies` and
the reads of this instance and reader variant (EXPR-3, FN-13, ERR-15).
A statement `If` has a block for each arm, with its tail dropped
(CTRL-10). A whole assignment to `out` publishes and continues. A
return publishes to the implicit output and leaves, or only leaves
when bare (TIME-7, FN-7). Both actions keep the return's location.

A hook’s guards, bindings, conditions and publications carry `code::Value`
trees (#3556). Each operation records its concrete type, source location
and conservative failure and change flags (EXPR-2, ERR-17.3). Failure
includes contextual reads, as the order of a call's arguments does.
A block with statements or a call that can assign a place counts as a
change, even inside a conditional operand (FN-15). The C++ writer
separately checks whether a later exit can move past an earlier read.

- `Read` and `Proved` name whole locals. `Ask` keeps the question and the
  written input list, distinguishing all inputs from an empty list.
  In a handler selected by `modified([])` the same question in the body
  gives literal true (TIME-1, TIME-3, TIME-9).
- `Literal` covers written values, named constants and enum members.
  `Convert` widens an integer literal (EXPR-5). `OrNull` and `Take`
  distinguish a failed result read as null from a checked or proved
  payload read (ERR-3, ERR-5, ERR-12, ERR-15). The enclosing body
  handles failure. A typed function keeps its propagation context
  outside the take.
- `TestNull` tests a binding as declared even after narrowing. Each lowered
  local keeps whether its `?` only marks omission, which the analyser says
  (TYPE-12, TYPE-14), so the check wants the exact test. `Not`,
  `And` and `Or` preserve short-circuit order (EXPR-6).
- `If` selects one value. `Do` keeps a block’s statements and optional
  tail. `Flow` distinguishes plain choices, statement runs and exits
  from the enclosing body (CTRL-10).

- `Call` binds a call (#3713): what it calls (`Target`, or `Open` with
  the reason), its instance, and each `Argument` with its parameter,
  value and `Pass`. The arguments stand in the order they are evaluated:
  those written, then the defaults of those left out, by parameter
  (EXPR-2, EXPR-13, UNIT-8). A default has its own scope (`Source`,
  UNIT-7). `order` is the order the callee takes them in (FN-18).

| `Pass` | What the callee takes |
| --- | --- |
| `Value`, `Constant` | A value. A constant holds each `bytes` in one block (TYPE-24, FN-1) |
| `Refer` | What a local or a constant holds, which outlives the call |
| `Copy` | A copy, since the call changes the place it is read from (FN-15) |
| `Entries` | The entries of a fixed list, given as a list (TYPE-10) |
| `Place` | The place, looked up after the last argument. It says whether its index is evaluated in turn and whether another argument reads its local (FN-15) |
| `CopyBack` | A copy, written back in the order of the parameters: another `var` argument shares its local (FN-15) |
| `Endpoint` | An endpoint, lent to a native or captured (TIME-9, FN-14) |

`Call::hold` answers whether a target may nest the arguments (`No`), or
evaluates each before the next (`InTurn`), kept as a value where a later
one can change what it read (`AsValue`). It is not stored. A target that
copies a place for a reason of its own, as C++ does an element of a
`list<bool>`, tells it so. A call that cannot be bound is data too:
`stop` says why, and the target reports it.
`exits` says that an argument so dropped returns (CTRL-10).

Both writers take a value call of `format` from `ValueKind::Format`
(`Value::format`, FMT-2 to FMT-9). Lowering binds each place to an argument
evaluated once in source order, keeps its specifier and tick mark, and
records the selected text conversion. It distinguishes whole values,
borrowed endpoints and `Marked<T>` payloads, binds the injected clock and
resolves supplied and default text options. The dump counts typed operands
inside the call and prints the pattern for the call itself. If the pattern
cannot be bound, `FormatFailure` keeps the reason for the writer and the
return flag for checking the enclosing body's flow (CTRL-10).

Constructions, places, child paths, endpoint bindings, designations,
partial writes and loops still have typed forms, as have calls in a
graph's wiring. Both writers read `ValueKind::Element` for an element of a
list or a window's held list (EXPR-7, TYPE-11). It carries the operands,
their order and how to hold the list (EXPR-2). Typed containers use
the same lowering entry for values, bindings and publications. The
hgraph families still choose the physical view of a local or question.

An input is active if any surviving handler subscribes. A hook that
calls `activate` marks it switched (END-5). Common validity includes
only inputs every surviving handler requires and every evaluation check
reads (TIME-4, FN-20). With no handler it is empty. A reference counts
only under explicit validity (TIME-10). Each check keeps the typed line
and its inputs. With none it runs at start. Only infallible conversions
belong to `Input::reads`. The failure watches for #2157, startup filter,
loss records, designation and fixed-list observers stay in hgraph.

## Value functions

`Lowered::functions` holds one `code::Function` per value function with a
body, HGL value candidate (GEN-4) and instance (GEN-2). It has the same
value code as a hook. A `return` is `Give`, with its value or none (FN-7).
Its parameters are ordinary values, so no read of one is checked.

Each `expect` line is a `code::Check`: its condition, code and text as
written (FN-20). The conditions number their locals apart from the body's.
`raises` says whether a false one fails the call or is the function's own
`err` (ERR-5). `propagates` says which contextual reads in the checks and
the body end the function with its error. The C++ writer takes it for both
and does not walk the typed body for it.

`Instances::concrete` gives the bodies to lower of a declaration, its own
or its instances', to functions and nodes alike.

What has not moved is `Typed`: `var`, assignments, loops, `switch`, bare
blocks and dropped values, as in a hook. `hgl dump-lowered` counts these
statements and values after `=== functions`, and those of hooks after
`=== nodes`. It then counts the `planned` ones: a plan beside the typed
tree says the same again (#5559). Those inside a plan count too, though
the dump does not show them. A target that reads no typed tree asks
`Statement::action` and the accessors of `code::Value` (`part`,
`member`, `compare`, `make`, `collection`, `enum_from`, `result_op`,
`waking`), and not where the plan is kept. The body of a function written in place
stays typed in its call. The C++ writer prints both with the block
writer of the hooks (#3782).

## Admission of a run's services

Everything admission reads is known when a program is compiled, so
`hgl_lower::services` does it (SVC-11, RUN-2). Each code is local, in
`hgl_lower::codes`; the catalogue has no row for one yet
(hgl_spec#479).

| Fails | Code | Rule |
| --- | --- | --- |
| An instance is called and not bound | `admission.not_bound` | SVC-11 |
| Two bindings serve one instance | `admission.bound_twice` | SVC-11, SVC-3b |
| Two adaptor graphs call one channel instance | `admission.channel_callers` | SVC-13 |
| A `max_burst` is above the `max_pending` written for its channel | `admission.max_burst` | SVC-16 |
| A run written `eval` binds a native adaptor | `admission.native_simulated` | SVC-28 |
| The adaptors call each other in a cycle, and not every call on it is of a `request` | `admission.call_cycle` | SVC-39 |
| The connections of the run form a cycle that no feedback breaks | `admission.connection_cycle` | SVC-39 |
| A `path` is a constant that the compiler does not work out | `admission.path_unread` | SVC-3, UNIT-13 |
| An instance may be another of the run: a generic value argument of one is such a constant | `admission.arguments_unread` | SVC-3b, UNIT-13 |
| A graph or a bound adaptor that has no instance may call a service | `admission.graph_unmade` | SVC-11 |

`admission.path_unread` is a limit of the compiler, not of the language: `Program::constant_text`
follows a helper of `let`s and one `return`, and no other.

`admission.arguments_unread` is one too. An instance is told from another by the values of its
arguments (SVC-3b), and `lots<N>` may be the `lots<2>` that another `bind` serves. `N` beside itself
is one instance (`Program::arguments_may_be_one`).

`admission.graph_unmade` is another. There is no instance where a generic value argument is worked
out from such a constant, `N + 1`, or where the command's limits decline it (FN-17). One given `N`
itself has an instance, which reads the constant (GEN-2). `services::unmade` then reads the body
as declared. A call that only an instance settles counts as a call of a service, unless it is of a
known operator none of whose graphs calls one.

Generic arguments that a generic binding's adaptor does not admit are
reported as the `bind` would report them written (SVC-35), so they have
the code of what they do not meet.

A run that fails has no plan. `Services::refused(at)` gives a target the
first admission report at the run's location, or its timing report when
admission succeeds but lowering cannot write it.
The target leaves out the test or the application that holds the run.

## Timing of a run's services

The plan of an admitted run says where each feedback stands and how the
adaptors are ordered. A target inserts no other feedback (SVC-24).

| In the plan | Says | Rule |
| --- | --- | --- |
| `Served::arrives` | Whether a key, a request or what is published reaches the adaptor in its cycle or through a feedback: fed back where an output of a service that the adaptor assigns depends on it | SVC-23, SVC-53 |
| `Served::response` | The same of a response: fed back where the output depends on its own `requests` | SVC-24 |
| `ServicePlan::order` | The adaptor graphs in the order to compose them, each after those whose `feed`, `subscribe` or `publish` it calls. That a dictionary delivered direct is read after its clients is `Served::arrives` | SVC-22, SVC-39 |

`Delivery::Wiring` asks the target to trace each assigned service output
back to the input after composing the adaptor. A request argument leads
to its result for this check alone. When possible calls form a cycle,
only certain calls constrain composition order. A client can follow an
output assigned later. `ServicePlan::check_wiring` asks the target to
check the selected calls and connections before the run starts (RUN-4).

The cycle check is over the whole run (`services::connections`): each
instance is where its clients send and where they read, and what `flow`
says of the entry and of each graph is the steps between. A temporal child
is one node (SVC-39 item 6): `flow` has all that the outermost one takes
lead to all that it gives and sends, and what follows a branch that returns
is in the child. So one walk serves the feedbacks and the cycles. Where only
a child makes a step, the step names it, and the report says which `if` or
`return` it is and what is accepted instead.

`hgl check` and a build refuse the same runs. Lowering removes the plan of
one and keeps the report at the run's location. When the hgraph emitter has
no `ServicePlan`, it looks up
`Services::refused(at)`. If the lookup returns a report, the emitter
records it and omits the run. Otherwise it supplies empty run services.

## Printed form, checker and goldens

Two more modules decide nothing. They let a test, or a second emitter, read
what lowering gives without a target (#1949, #1942 stage 1).

- `print` writes deterministic text. `print::lowered` writes each
  instance by module, declaration and suffix, with its key, suffix and
  signature, then each reader variant, then the plan of each eval's run
  by module and test and of each application's run statement by module
  (`=== runs`). When the program has services to print, `=== services`
  follows with the instances, body sites and run plans. When an application
  or a test asks a mesh, `=== meshes` follows with each mesh's implementations
  and choice, the asks of each body, and the hosts of each run. `print::Printer`
  writes a `Run`, a statement and the steps inside them, one line per
  step. A temp is `%n`, a local is `name#n` and a held input is `in#n`.
  A value of the typed tree is `[k]` on the line, and its text follows
  the line as `hgl_analyser::dump_payload` lays it out. Nothing printed
  is an address or a hash order.
- `check` checks what #1042 says holds of these values, in each temp
  space (a run, a statement of a graph, a child or a pass). A temp's number is its writer's
  position, and one later step or the run's result takes it. A local,
  temp or held input an operand names exists. A child's inputs are
  those its parent gives: a capture's inputs, a map's callback slots, or
  a reduction's accumulator, member and captures. The child's boundary
  numbers each of them once, and the child is one statement that ends in
  its call. In an available `RunPlan`, the call uses each input in `given`
  once. A refusal step (`Wired::Alias { of: Err(_), .. }`), such as a
  native call with no provider's body (NATIVE-7), allows zero uses.
  The plan preserves evaluation of held arguments before the call
  because an argument can fail in its own turn (EXPR-2). A second use always
  violates `Rule::Taken`. No two plans of a test stand at one place.
  A dispatch call names only arms it has, and each arm takes every input.
  `Evaluate`, `Reserve`, `Leave` and `Refused` are each the one step of a
  statement, and value code holds no connection outside its `Inside`s,
  whose places differ. An arm, or a block, gives a connection where its
  step does, taken in its last statement. A regular selection branch
  supplies one source per non-returned output. `Key::Unmatched` must
  supply zero sources, even for a selection that has an assigned output
  (CTRL-6). A choice's keys are those of its form, and nothing follows a
  statement that ends its run. With debug assertions enabled, lowering
  checks the held and lifted calls, graph bodies, run plans and node
  table it produces and panics on a broken invariant.
  `check::nodes` checks distinct identities, local roles, selectors,
  timer availability, activity, guard order, branch conditions, binding
  and publication destinations, the leave after a publishing return, and
  the order, passes and places of a call's arguments.
  `tests/check.rs` and `tests/runs.rs` exercise the checker by breaking
  run, plan and node invariants.

The hidden `hgl dump-lowered ROOT...` prints `print::lowered` for a
program, lowered under the command's [limits](cli.md#limits-of-lowering). It prints nothing
where analysis or lowering reports an error. Then it prints
`print::graphs`: the body of each graph, by module, declaration and
suffix (`=== graphs`). An anonymous function's follows its call.
`print::nodes` follows with `=== nodes` in identity order, omitting defaults.
A lifted input marked `recursive_admission` holds the call back while it, or a
valid child at any depth, is a struct, a tuple, a fixed list or a window that is
not all valid (FN-11, FN-12). An invalid position of an unsized list does not.

By convention a new test that uses only public items goes to the test program
`tests/lower/`. One that needs a private item goes to `src/tests/`, or beside the
code that it tests, as in `endpoints.rs`. Both share `tests/lower/support/`.
A module of `tests/lower/` has the path of the source that it tests, or is below
it, so that a change of that source runs its tests first (#5601).
Not every test has moved yet: `facts`, `limits`, `graph_bodies` and `nodes` in
`src/tests/` need no private item, or few (#5602).

The fixture golden test lists the fixtures with full lowering snapshots.
Each holds `print::lowered`, then the graphs and node headers of module `m`. The
node code fixture adds guards and actions, and the node values and calls
fixtures include the lowered value trees. The `golden` filter also selects the
test-statements snapshot, which records just `=== runs`. Other fixtures
can be covered by assertions alone.
[Fixture golden test](../../crates/hgl_lower/src/tests/golden.rs)

The service plan tests keep just `=== services`, replacing locations in
the fixture files with short excerpts of source text. They cover the model (`market` and `live`
together), `desk` and `wire`.
[Service plan tests](../../crates/hgl_lower/tests/lower/services/plans.rs)

Renew both sets with

```sh
HGL_UPDATE_GOLDENS=1 cargo test -p hgl_lower golden
HGL_UPDATE_GOLDENS=1 cargo test -p hgl_lower services::plans::the_plan_of_
```

Read the diff in `crates/hgl_lower/src/tests/goldens/`. The full snapshots
hold core's instances and locations, so a pin update of `hgl_core` can
require renewal too.
