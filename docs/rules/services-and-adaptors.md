# Services and adaptors

`services-and-adaptors.md`

## SVC-1

analyser: done

- Distinguishes a channel, which an adaptor calls, from a service, which a client calls (SVC-13), and an adaptor that serves either.

## SVC-2

parser: done

- Parses `feed`, `subscribe`, `request`, `publish` and `channel` declarations without bodies: generic parameters, configuration parameters, parameters, an optional result and `requires`, in one permissive form (`InterfaceDecl`). A trailing comma after an input reports `syntax.expected_token` at `)`. The formatter leaves the comma out when it wraps interface inputs (SVC-51).
- Item 7 (LEX-10): each word begins a declaration only where a top-level item begins, after `export` too (not across a blank line), and a name follows within one line break. `adaptor` may follow `native` within one line break. In tests the declaration word and name share a line. Recovery after a missing parameter type preserves a multiline interface header (LEX-5, tests in `services.rs`).

analyser: done

- Items 1 to 3, 5 and 8: each kind's parameters, result type and options. A form the kind does not have is the local `interface.form`.
- Item 6: private unless exported, one name with every other declaration of the module.
- Item 4: a `channel` as SVC-13 to SVC-15 say.
- Item 7: a test declares an adaptor and no native one. An exported adaptor in a named test reports `test.export` at `export` (TST-1).

hgraph: done

- Writes the interfaces a program reaches, and nothing for one that is only declared.

## SVC-3

parser: done

- A call's `{path: ...}` and `{timeout: ...}` are calls with configuration (EXPR-10); nothing new is parsed.
- SVC-3a item 3: `quotes{path: "venue.b"}` given as an argument with no call is an `InterfaceReference`, grouped in parentheses too (EXPR-1).

analyser: partial

- Items 1, 2 and 5: identity is `(module, name)`; a call is a temporal function's, in composition only (`call.role`), with the option `path`, a compile-time constant (local `service.path`), which no interface declares; a key named `path` is given in parentheses and the option in braces (EXPR-10).
- SVC-3a: a service fits a function type by its name or with its options, which each call of the function then has: the `path` is part of the instance of what takes it, and the `timeout` a value handed on with it; `const fn` is `type.mismatch`; a channel reports the local `service.reference`; options on an ordinary function or function parameter report `function.argument`.
- A service given as a function, or called by an instance of a generic body, has the generic arguments of a plain call: without the parts of a key that its own parameters do not use, and with those that a collection's key does (TYPE-25.8, #4041). Test: `types::a_service_given_as_a_function_drops_the_parts_it_does_not_use`.
- SVC-3b items 1, 3 and 7: generic calls, a `serves` with the adaptor's parameters or one instantiation, and `requires` at both (`requires.unmet`), an interface's with no generic parameter among them. What an interface's `requires` asks of an operator is left to each `bind` that writes the arguments (GEN-7r). A `serves` is held to what a call is of its type queries (TYPE-18), the `delta` operands (TYPE-16) and the pack members (GEN-17b) its arguments give.
- SVC-3b item 8: a `bind` with generic arguments is checked where it is written, called or not (SVC-11).

lowering: partial

- Left: item 2, a `path` from a constant that a call computes past `let`s and one `return` (UNIT-13). A run that reaches one is refused (local `admission.path_unread`).
- Items 3 and 4, SVC-3b item 2: numbers each instance of the program, an interface with its generic arguments, types and values, at its path or at none (`hgl_lower::services`).
- SVC-3b items 4 to 6: a generic binding has one graph for each set of generic arguments in use in a run, two structs of one name in two modules being two arguments. A binding written for them specialises. Two of one instance, or two generic ones at one path, fail admission (local `admission.bound_twice`).
- Left: SVC-3b item 2, an instance whose value argument is a constant the compiler does not work out (UNIT-13). A run that has another it may be is refused (local `admission.arguments_unread`, #2949).

hgraph: partial

- Opens each instance of a run under its name, with its generic arguments and its path, and has each call name the instance lowering gives it.
- SVC-3a: a service given as a function is called with the `path` and the `timeout` it was given.
- A channel call names the instance that the run gives its adaptor's graph (`AdaptorBody::calls`).

## SVC-4

analyser: done

- Types a `feed` call as a connection of its result type.

lowering: done

- Joins every client of an instance to the one graph that serves it (`ServicePlan`).

hgraph: done

- Shares one `feed` across every client of an instance. A client built while the run is under way samples what it holds.

hgl-rust: partial

- Hand-wired feeds share the assigned wire, including late map members. Generation remains.

## SVC-5

analyser: partial

- Types a `subscribe` call as a connection of its result type, its key a temporal argument (SVC-42).
- Subscription key types accept named parts (TYPE-25, #3884).

lowering: done

- Joins every client of an instance to the one graph that serves it (`ServicePlan`).

hgraph: partial

- Shares one stream across clients with equal keys on an instance. A key may be an id, a struct, a tuple or a growing list, which a client gives as a connection of its parts and the instance takes whole.
- Clients share a stream by the key's declared parts. A change of the argument outside them moves no client and gives no tick (condition 2, TYPE-25, #3966).

hgl-rust: partial

- The hand-wired book counts valid arguments of any key type, sharing a stream per key. Generation remains.

## SVC-6

analyser: done

- Takes one atomic argument (SVC-42).

lowering: done

- Joins each call site of a `request` to what serves its instance, with the `timeout` it gives (`ServicePlan`).

hgraph: done

- Sends one request for each tick of the argument, a tick of an equal value included, a struct sent whole among them (#2593).

## SVC-7

analyser: partial

- SVC-3a, GEN-7. A request passed as a callback rejects a timeout that becomes a connection when an instance selects a temporal implementation (#4264).
- Items 1 and 4: a call is `response<Req, Resp>`; a `request` declares `timeout: duration` with a default; a call's is fixed when the graph is built (`connection.as_constant`) and more than zero (local `service.timeout`), judged in the instance where a generic argument gives it, a declared default that a call or a reference leaves in place among them, worked out as a constant is (OPS-1).
- Item 4: checks a declared default even without clients, following value functions the constant reader can evaluate (UNIT-8).
- Left: a `timeout` only the building of the graph gives, a `const` parameter's, fails the construction (stage 2). One whose value the analyser does not work out, the difference of two instants, is not judged (OPS-1).

hgraph: done

- Gives a call its `response`: a reply, or the time-out's `err`. A `timeout` that only the building of the graph gives and that is not more than zero fails its construction.

## SVC-8

hgraph: done

- Delivers at most one response in a cycle to a call. Those that wait follow in the order their requests were sent.

## SVC-9

analyser: done

- Types `keys`, `requests` and the output of a `feed`, a `subscribe` and a `request` by the table and item 5, with a generic interface's arguments in place before the key's value type is taken.
- Item 6: what is sent on a served channel is its parameter's member and its output has the result type. A channel with no result type is assigned no output.
- Item 8: a `publish`'s member is SVC-52's, and nothing is assigned for one.
- A function given in the body captures a member it reads as any connection of the body (FN-17). So a call given a value function that reads one is lifted and its `let` is a connection (FN-6), a `const` parameter rejects that call (FN-3), and of a value and temporal pair the function selects the temporal definition (FN-4).

hgraph: done

- Gives an adaptor's body `keys` or `requests` as an input, and its instance what the body assigns. The entries of a client that is removed leave.
- Items 3 and 5: a reply with an outstanding request ID and another client’s ID is dropped without failure.
- Gives the body what is sent on a channel, and the channel what the body assigns.
- Gives the body of one that serves a `publish` its dictionary (SVC-52).

hgl-rust: partial

- Hand-wired feeds and subscriptions share an assigned connection per instance. The other forms and generation remain.

## SVC-10

parser: done

- Parses `adaptor name<...>{options} serves a, m::b, c<T> requires ... { ... }` (`AdaptorDecl`, `ServesClause`, `Served`).
- `name = expr` and `m::name = expr` in the body are `AssignStmt`s. A qualified place takes `=` only, and no index (`m::x[0] = v`, `m::x += v` are rejected, EXPR-3).

analyser: done

- Items 1 to 8 for each interface: options fixed when the graph is built; a composition body (`node.in_composition` for a node's construct, local `adaptor.body` for a `return` or a `yield`); members, read in the body alone (local `adaptor.member`), and outputs, each named as `serves` writes it and assigned once (local `adaptor.output`); what `serves` names (local `adaptor.serves`); an adaptor is no function (local `adaptor.use`).
- A channel is served as a service is. Its members are SVC-48's and its status SVC-49's.
- A `publish` gives SVC-52's member alone, and is owed no output (item 6).
- An option may be a `BufferPool` or a `BufferPool?` (item 1, TIME-13, #2825). The body reads neither for anything, a comparison with `null` included. An adaptor of HGL is given a `null` as it is written, and a native one the run's own pool.

hgraph: done

- Writes an adaptor's body as a graph given its options, the names of its instances and what it reads of its clients (`AdaptorBody`).
- One that calls a channel is given its instance too.
- One that serves a `publish` is given its dictionary, and assigns nothing for it (item 6).

## SVC-11

parser: done

- Parses `bind{options} target<...>{options} at path` (`BindStmt`, `BindTarget`) where a top-level item begins and where a test's statement begins, when a name follows the word or its options (LEX-10, LEX-5). One line break can follow the word at file scope, or the options at either scope. `bind(x)` and `bind{a: 1}(x)` stay calls. In a function body `bind` is a name (item 3).
- A test's `bind` after its other statements, or with its `}` on its line, is reported (TST-3).
- A `bind` among a module's items is read as one, which the analyser rejects.

analyser: partial

- Item 7 and GEN-39d.5 include calls from bound adaptor bodies in dispatch coverage.
- Items 1, 2 and 9: a `bind` stands after an application's declarations and before its run statement (`application.statement`), or in a test. It names an adaptor (local `bind.adaptor`).
- Item 4: each option once, of its type and value code (`argument.unknown`, `argument.duplicate`, `argument.missing`, `call.role`). The path is a compile-time `str` (local `service.path`). An omitted nullable option has the implicit null default (UNIT-8).
- A generic adaptor is bound open, or with arguments, which its `requires` and each instance it serves are held to (SVC-41, SVC-42). An open one is held to them for each set of arguments a run uses, its options too.
- Left: an instance that a type pack gives.

lowering: partial

- Items 1, 2 and 10: each run has its `bind`s in the order written, a graph for each whether or not anything calls it, and what serves each instance (`hgl_lower::services`).
- Item 7: an instance called and not bound fails admission at the call (local `admission.not_bound`), in the entry's graph, in a child composed under way, in a bound adaptor or in any implementation of a called mesh (MESH-8).
- Item 7: admission reads the specialized callbacks of native `map` and `reduce` even for forms without a lowering adapter (CTRL-7, FN-17).
- Item 7: selection includes the entry expression and immutable locals in block initializers. A selected arm that always returns ends the search along that path, including in a graph without an instance (CTRL-5, CTRL-6, CTRL-10, #4148).
- Item 7 with CTRL-1 and CTRL-15: service and channel admission follows the selected branch when the compiler can evaluate the ordinary selector, including through known immutable locals and inside anonymous graphs. The scan for an unmade graph follows these choices too. Choices that need wiring-time values are still checked conservatively.
- Item 8: two bindings of one instance fail at the second (local `admission.bound_twice`).
- A run that binds at, or calls, a `path` whose constant the compiler does not work out fails (local `admission.path_unread`, UNIT-13).
- A run that reaches a graph, or binds an adaptor, that has no instance and may call a service fails (local `admission.graph_unmade`): a value argument is worked out from such a constant, `N + 1`, or the command's limits decline it (FN-17, `--instance-size-limit` and the others).
- Item 7: the same check covers unmade mesh and dispatch implementations. Inside a graph without an instance, the search includes candidate bodies. A dispatch alone needs no service plan if its choices reach no service or mesh and the run binds nothing.
- `hgl check` gives these reports, and those of SVC-13, SVC-16, SVC-28 and SVC-35.

hgraph: partial

- Composes each bound adaptor with the run, called or not, for a test's runs and for an application's, in simulation and in real time. Its options are evaluated before the run's graph is built.
- A test or an application with a run that fails admission is not written: `hgl test` and `hgl run` give the report at its place, and the program's other tests run.
- Item 4 for a generic binding: its options are evaluated once for all its instantiations, and where nothing uses it. Where nothing uses it, an option whose type or default names a generic parameter has no value, as there is no instantiation to give one (item 10), and is left out. The bounds of a native adaptor's queues are evaluated once too. Tests: `demo.unused_binding.hgl`, `emit/services.rs`.
- Left: item 4 for an option of a generic binding whose type, or whose default, names a generic parameter, `seed: T?` or `own: i64 = size<T>()`. It is evaluated once for each type or value that the instantiations in use give it (#5338).

## SVC-12

lowering: done

- A channel call that writes no path names the instance at the path of its adaptor's graph (`ServicePlan::sends`).

hgraph: done

- An adaptor's graph is given the name and the wake of each instance it calls (`AdaptorBody::calls`), so one body is bound at several paths, and calls what a native adaptor or one of HGL serves.
- Item 1: one connection each way for an instance, whatever graph calls it.

## SVC-13

analyser: partial

- Items 1 and 3: a channel is called in an adaptor's body itself, and in no function, anonymous ones and tests included (local `channel.call`; `call.role` in value code).
- A definite read of `status` or `error` without a possible call rejects with local `channel.call`. A callback reads its captured member where the callback is used (FN-17). A missing call is reported at the selected callback, even when callbacks share a capture. Wiring checks choices that depend on adaptor options.
- Item 2 rejects a second composed site of one channel. Temporal branches count together (SVC-40). For ordinary choices the bounded constant reader follows known `let` values and short circuits (EXPR-6, CTRL-1, CTRL-15). An exhaustive Boolean or enum switch leaves no default path, including where distinct labels cover every valid instance (CTRL-6, GEN-7).
- Builtin operators, indexing and field access use selected arm and block results (EXPR-7, CTRL-10). List and tuple projections retain known entries beside unknown ones. A dictionary projection uses the last matching entry where no later key could replace it (EXPR-9). The walk counts calls in all composed operands. The reader keeps definite `let` bindings from a switch (CTRL-11, UNIT-12).
- Matching, coverage and duplicate checks use a configured label when the reader can evaluate the selected implementation's single return with all arguments supplied (EXPR-13, GEN-5). Other unresolved labels remain possible matches.
- For an unknown choice the analyser checks each possible branch and carries forward only calls common to all. Choices that depend on adaptor configuration, mutable locals or expressions beyond the reader can leave a second call to graph construction (RUN-4).
- A site in a loop counts once for each pass where the source writes the number of passes, a literal range or a list of a written size.
- A `while` counts the first test and, when that is known true, the first pass. Construction counts uncertain or repeated passes (CTRL-15).
- A loop whose passes a generic argument of the adaptor gives is counted in the instance.

lowering: done

- Item 2: marks a call in a loop, or in a branch over an ordinary value, as counted when the graph is built (`Composed::CountedAtConstruction`).
- Planning and wiring keep the source or test of a known empty loop and omit its body, including a zero-size comprehension entry (CTRL-15, EXPR-17, SVC-11 item 7). A guard uses the results of nested blocks while retaining their calls (CTRL-10).
- A required pass guarantees a channel call only if every path through the enclosing choices calls it. A conditional read keeps a port even when a known choice erases all calls. A silent port registers no caller.
- Item 4: two adaptor graphs that call one instance fail admission (local `admission.channel_callers`).

hgraph: partial

- Item 2: fails the graph's construction on a second call that only building it shows, of one instance or two (RUN-4). A member read without a composed call also fails construction. Where an ordinary value chooses one of several calls, the form, the bound and the members are those of the one composed.
- Item 4: an instance that nothing calls is served all the same, and drops what is offered (CSVC-39).

## SVC-14

parser: done

- Parses `channel` declarations with an optional parameter and an optional result type.

analyser: done

- At most one parameter (local `interface.form`). A call of a channel with none takes no argument, and one of a channel with no result is a statement.

hgraph: partial

- Calls and serves a channel with or without a parameter and a result.

## SVC-15

analyser: done

- A `channel` declares no configuration parameter (local `interface.form`).

## SVC-16

parser: done

- `burst(...)`, `burst{max_burst: n}(...)` and `conflate(...)` are calls with configuration (EXPR-10); nothing new is parsed.

analyser: partial

- Items 1 and 3 to 6: in an adaptor's body `burst` and `conflate` are the forms whatever else binds the name, each of one channel call written in it (local `channel.receiving`). `conflate` and a plain call have type R, and `burst` has `atomic<list<delta<R>>>`. An R with no delta is `delta.unsupported_shape` (TYPE-16).
- Item 2: `max_burst`, of `burst` alone, is an `i64` more than zero, a constant expression that may read the adaptor's options.
- Left: a `max_burst` that an option decides, which lowering judges.

lowering: done

- Item 2: a `max_burst` of zero or less that an option of a `bind` decides is the local `channel.receiving`. A zero-pass loop still checks positivity even if its path is unresolved. A member input or a possible comparison with a written queue limit needs the instance and reports an unresolved path (SVC-3).
- Item 4: a `max_burst` above the `max_pending` written for its channel fails admission (local `admission.max_burst`). With none written nothing is compared.
- Two values of which one is known only when the options are evaluated are the target's to compare (`Send::compared_at_start`).

hgraph: done

- Takes one arrival, a `burst` or a `conflate` in a cycle, each published as the deltas it holds. `burst`'s list is one endpoint, `TS<list<D>>` (TYPE-9).
- Items 2 and 4: a `max_burst` known only as the run starts is judged as its graph is built, wherever the call stands. A skipped call checks its limit without setting a receiving form.

## SVC-17

analyser: done

- `wire.status` is a connection of `channel_status` in the body that calls `wire` (SVC-48).

hgraph: done

- The graph that calls a channel is given its status as a connection. A native adaptor's flapping link and a terminal `failed` stop the adaptor until a reset.

## SVC-18

hgraph: done

- Sends with no receipt.

## SVC-19

hgraph: done

- Delivers channel arrivals in arrival order in cycles starting after they become pending. Native instances share one cycle boundary. An arrival of an HGL adaptor is taken in a later cycle than the one it is made in.

## SVC-20

parser: done

- `max_pending` is an entry of the `bind`'s own braces, before the target.

analyser: done

- `bind`'s option `max_pending` is an `i64` more than zero, value code, of a native adaptor alone (local `bind.bound`); it has no option but this and SVC-44's. One whose value the analyser does not work out is not judged.

hgraph: done

- Bounds native adaptor pending arrival queues by `max_pending`. One that is not more than zero, known only as the run starts, fails its construction.

## SVC-21

lowering: done

- The latency of a service is read from its adaptor's graph alone (SVC-23, SVC-24): no client is judged.

## SVC-22

lowering: done

- `ServicePlan::order` puts an adaptor after those whose `feed`, `subscribe` or `publish` it calls. If the possible calls cycle, only certain calls constrain this order and the target ranks the chosen connections.

hgraph: partial

- Ranks an adaptor's nodes before the clients that read them, those in children among them.
- A stream that comes from a channel adds no cycle.

## SVC-23

lowering: done

- Item 1: `services::flow` says which of the outputs an adaptor assigns depend on which of its inputs, through the graphs and the services it calls. A mesh call carries dependence from key to result even when the member ignores its key.
- A temporal child is one step (TIME-2). A temporal branch takes an outer connection passed to a helper even if the helper ignores it. Each input reaches every result of the selection, including a binding forwarded by an arm that leaves it unchanged (CTRL-14). Tests: `service_timing`.
- A selection with a return keeps its continuation inside the child. Assignments in continuing arms export no bindings, so a value overwritten before the continuation reads it adds no input (CTRL-5).
- Items 2 and 3: `Served::arrives` is fed back where an output of a service depends on the input. The result assigned for a served channel is not judged.
- An unmade adaptor or graph retains conditions known from its generic arguments, including nested aggregates and value parameters whose type is inferred (EXPR-6, EXPR-7, GEN-8, GEN-13) and implicit null inputs (UNIT-8, GEN-6g). Tests: `service_timing`.
- `Delivery::Wiring` leaves a dependence on a wiring value to construction.

hgraph: done

- Opens an instance with direct or feedback delivery. For a wiring choice, traces the selected outputs back to the input before closing the instance. For timing and cycle checks, temporal branches in adaptors and the entry record which incoming connections their ordinary choices read, accounting for variable rebinding (CTRL-1, CTRL-14, SVC-23, SVC-39). The `.value` and `.error` that a branch reads of a capture around it count as such connections (ERR-7).
- The branches of one selection are traced together, as all are wired before the run. An incoming connection that none reads or forwards is left out (FN-3, CTRL-4, CTRL-7, CTRL-14).
- An abstract input keeps its declared boundary. The branch captures the concrete source on demand, so an ordinary choice can leave it disconnected (CTRL-1, TIME-9a.1, SVC-39). Tests: `demo.service_timing`.

hgl-rust: partial

- Hand wiring chooses direct or feedback delivery of subscription keys. The generated choice and other service forms remain.

## SVC-24

lowering: done

- `Served::response` is fed back where the output of a `request` depends on its own `requests`. With `Served::arrives` it gives the three rows of the table.
- As in SVC-23, the plan can defer the decision to construction.

hgraph: done

- Opens a `request` with its response delivered at once or through a feedback, as the plan says.

## SVC-25

lowering: done

- A channel arrival, its `status` and its `error` have no path from the send. A child holding the call has its own timing dependencies (SVC-40 item 6).

hgraph: done

- Gives what serves the channel each value in the cycle it is sent, and takes each arrival in a later one.
- A call is a node that takes and one that sends, with no edge between. In a temporal child both are the child's (SVC-40 item 6).

## SVC-27

analyser: planned

- Admits channel-free adaptors in simulation `eval` runs as in real time.

hgraph: done

- Runs an adaptor that calls no channel, or one that an HGL adaptor serves, in simulation as in real time.

## SVC-28

lowering: done

- A run written `eval`, a test's or an application's, that binds a native adaptor fails admission (local `admission.native_simulated`). An HGL adaptor that serves a channel is admitted.

hgraph: done

- Runs a channel that an HGL adaptor serves in simulation.

## SVC-29

runner: planned

- Records and replays `feed` outputs and `subscribe` keys/assigned dictionaries (`request` has no replay wrapper and matches only recorded requests).

## SVC-30

parser: done

- Parses `native adaptor` declarations, `export` on the bodiless form only, and the part's implementation with a native contract body (`NativeAdaptorDecl`). A test reports one (TST-1).

analyser: done

- A native adaptor serves exactly one channel (local `adaptor.serves`).
- Its implementation lists `start` and `stop` once each, `when` once where the channel has a parameter, and injects nothing (local `adaptor.implementation`; `native.duplicate_hook` for a second).
- Item 4: it completes the declaration whose options, channel and generic arguments it repeats (`native.missing_declaration`, `native.signature`, NATIVE-2).

hgraph: partial

- Item 5: `hgl prepare` writes the class a provider implements from the adaptor's options and its channel's types, and a build holds the provider to it, compiles and links it.
- A run gives each its connector, and converts each struct and enum where it crosses, field by field and member by member.
- The native channel integration fixture sends an empty list and receives an empty atomic set of an enum with no members (TYPE-7, #2815).
- The class is given a whole value of scalars, enums, nullables, results, lists, sets, dictionaries, tuples and structs, at any depth, and offers `delta<R>` where that is a type of its own. These structured types need at least format 2.
- A distinct delta sent or received as a value uses the same change type in either direction (CSVC-20.7, TYPE-16a, format 6).
- The class is given and offers the id of a client and of a request, so a request's key (CSVC-6), as the library's own types. Such a module has a header of format 3 (#2832).
- Left: a generic adaptor (#3145); a value with a generic, abstract or recursive struct, a struct or an id as the key of a set or a dictionary, a native type that a module declares, `any` or a window outside a delta argument, and the delta of a tuple. These have no class yet (#2106).

## SVC-31

hgraph: done

- Emits native adaptor bindings conforming to Core's services contract (`CSVC-9`).

## SVC-32

analyser: done

- In an adaptor that serves a channel, the parameter's name is a member of it: a connection of what is sent.

hgraph: done

- Gives the body of the adaptor what is sent as an input.

## SVC-33

analyser: done

- `wire.error` is a connection of `error` in the body that calls `wire`.

hgraph: done

- The graph that calls a channel is given its error as a connection, which ticks with each delivered `failed` and holds the last.

## SVC-34

hgraph: done

- The status is `connected` from the start of the run, and a setting is delivered one smallest step after it is made.

## SVC-35

analyser: partial

- Items 1 to 3 and the table: an adaptor's generic parameters pair off with those of each interface it serves, in kind and type; one with none writes every argument, and none can be written after a type pack (GEN-8b; local `adaptor.generics`). A constant written for a parameter with no type is of the type its use gives (GEN-13b; `type.mismatch`).

lowering: done

- Generic arguments that a generic binding's adaptor does not admit fail the run that uses them, with the report the `bind` would have had with them written, what an interface it serves asks of an operator among them (GEN-7r), and the call that uses it related.

## SVC-36

analyser: planned

- Enforces whole-value crossing on `request`, `subscribe` keys and `channel` sends; an arrival may be partial.

hgraph: done

- Sends an argument that is readable whole, and nothing for a tick that leaves it otherwise. An arrival may leave parts unset.

## SVC-37

hgraph: done

- Follows the entry of a client's key with the node a graph's `dictionary[key]` has (TIME-10). A client that joins samples its stream, and a window in the sample has no delta.

hgl-rust: partial

- Hand-wired clients use the engine dictionary resolver for keys of any key type and copyable entries. Window samples and generation remain.

## SVC-38

parser: done

- Output assignments (`name = expr`, `m::name = expr`) are statements (`AssignStmt`).

analyser: done

- An output is assigned by a statement of the adaptor's body itself; one in a block is the local `adaptor.output`.

## SVC-39

lowering: done

- Items 1 to 3: a cycle of the connections of a whole run, the entry's and each bound adaptor's, fails admission (local `admission.connection_cycle`). A feedback, an arrival and a status are no steps.
- Items 4 and 5: a cycle of calls among adaptors fails admission (local `admission.call_cycle`) unless each call on it is of a `request`. Joined meshes count as one adaptor that serves a `subscribe` to outside callers (MESH-8).
- An ordinary choice inside a temporal child leaves a read confined to one arm conditional, including on return paths (CTRL-1). Construction decides a cycle that depends on that read.
- A cycle through an unmade pass-through graph can be certain where known generic arguments or omitted nullable inputs select its branch, as for SVC-23. Tests: `service_timing`.
- Item 6: a temporal child is one node, in the one graph that SVC-23 is judged on too. The report of a cycle that a child closes names its `if`, or the `return` that what follows is a child of, and says what is accepted instead. Tests: `service_timing`, `flow`.

hgraph: partial

- Construction rejects a selected call cycle containing a non-request, or a connection cycle left after the chosen feedbacks (RUN-4).
- A temporal child is ranked by the clients it composes, and not by one that an ordinary value leaves out of it (CTRL-15).
- With several split lists, the integer-keyed map hosts the clients. The adaptor runs before the map reads its feed, including for a sink. Only returned results pass through the list writer (MAP-6, TIME-2, `demo.map_no_result_services.hgl`).

## SVC-40

analyser: done

- Items 1 to 3: a channel call may stand in a temporal `if` or `switch`; two sites reject in two branches of one as anywhere else (local `channel.call`), and none stands in a `map`'s function (SVC-13). A member read may precede its call. A temporal child supplies the call even if never selected.
- Items 4 and 5, what a branch that is not selected sends, are the target's.

lowering: done

- Item 1: a site in a temporal child is one call, listed with the child it stands in (`ChannelCall::child`).
- Item 6: a channel call in a child sends there, wherever its argument is made, so the argument is an input of the child for timing and for cycles (SVC-23, SVC-39). Selecting only the argument keeps the call outside. Tests: `flow`, `service_timing`, `service_bodies`.

hgraph: done

- Items 1 to 5: a call in a child is live while the child is, sends its argument at each start, takes what waited (CSVC-19), and is the same call when the child starts again.
- Item 6: the child takes the argument of the call it composes, and sends it. When wiring decides timing, the SVC-23 walk follows it as any input of the child. Every branch is wired before the run, so each chooses its own calls first (CTRL-1, FN-3). Tests: `demo.service_timing`.

## SVC-41

analyser: partial

- No `rolling_window` and no `signal` at any depth of a parameter or result, a `delta`'s argument aside, and no parameter `T?` of a T that is no ordinary value (local `channel.type`; `signal.position` for a `signal` result). An `atomic` that remains after normalization at any depth of T makes it none, a `delta`'s argument aside, and a struct is judged by its fields and arguments (TYPE-12, `ordinary`, #2578).
- The analyser accepts a generic channel with parameter `atomic<T>?` and checks each instance after substitution. It accepts `i64` because the parameter becomes `i64?` and rejects a struct because the `atomic` remains (TYPE-9, TYPE-14, #3074). It rejects `atomic<list<T>>?` at declaration because the list stays composite.
- A type that names type packs rejects where it is declared only when it does for every length they may have, one for each pack in the whole channel (GEN-10, GEN-30, #3055). Each instantiation a call, a `serves` or a `bind` gives is tested.
- A symbolic pack key requires a nonempty pack wherever the member is written. Only for a nullable input does a struct field selecting a member by such a key need an ordinary candidate: `Us[k]` of atomic structs alone is `channel.type`, and `delta<Us[k]>` is accepted, since a delta is ordinary. Tests: `channels::symbolic_pack_keys_need_a_selectable_member`. Forwarded arguments can supply that member, also those that a struct puts before or behind the pack it forwards, its own types and the ones given for its other parameters. An `atomic` that the struct's own declaration writes does not itself make such a member nonordinary, but what its payload shows still counts, and so does a window there (TYPE-12, `channels::symbolic_pack_keys_follow_forwarding_and_agree`, #5585). A member built from several arguments needs each of them ordinary (`channels::a_symbolic_key_sees_what_stands_before_a_forwarded_pack`, #4131). Each use of a key needs an ordinary member of its own, also one inside a member (`channels::each_symbolic_key_finds_its_own_ordinary_member`, #4131). The declaration check tries positional keys consistently across fields and applications, counting from both ends. What is left untried at one end leaves out the types there, so fields that need different ends of one pack are rejected whatever its length (`channels::symbolic_pack_keys_do_not_select_both_ends`, #5755). The search checks successive offsets while the pack lengths permit them and the work budget remains. Each concrete instance checks its key (GEN-13, GEN-17a, GEN-17b.5, TYPE-12, TYPE-14, #3184).
- An index from one end selects one place there, so fields that need different places at the same end of a pack of unknown length are rejected too, including where a `delta` holds the pack indexing and its key upper bound constrains the same key. The places that a key selects are solved together with the pack lengths (GEN-10d, GEN-17a, `channels::symbolic_pack_keys_select_one_place_at_an_end`, #5761, #6020). A struct declaring several packs follows every pack, not only the first: in a flat application each pack after the first holds one argument, so indexing or expanding it still exposes a non-ordinary argument (`channels::a_channel_follows_every_pack_of_a_struct`, #6021). Left: what is ruled out only between whole numbers, or past the work limits, is accepted at the declaration, and each instantiation is checked (GEN-13).

## SVC-42

analyser: partial

- Items 1 to 6: `key.unstable`, `nullable.key` and `type.not_ordinary` for a key no set is written with, and the local `interface.parameter` otherwise, where it is declared and for each instantiation a call, a `serves` or a `bind` gives. A key past the type-size bound is `generic.instance_limit` (GEN-13).
- A client's argument whose struct holds an `f64` rejects before it widens to the abstract key, and the declared key warns (`key.unstable`, `key.unstable_struct`, TYPE-1, #3878). Tests: `types::abstract_key_places_check_the_type_before_widening`.
- Subscription keys check named parts (TYPE-25, #3884).

## SVC-43

analyser: done

- No generic parameter, option or binding of the body, those of its blocks and anonymous functions among them, takes a name that `serves` writes, or a channel is called by, alone, or an alias that qualifies one (local `adaptor.hides_served`). An unqualified `burst` or `conflate` call is a receiving form (SVC-16), so it reserves neither name.

## SVC-44

analyser: done

- `bind`'s option `max_status_pending` is held to what SVC-20's is (local `bind.bound`).

hgraph: done

- Bounds the settings that wait by `max_status_pending` (CSVC-34).

## SVC-47

analyser: done

- Every channel call takes `{reset: again}`, as a `signal` parameter takes a connection. No declaration writes it.

hgraph: done

- Each tick of `reset` starts a native adaptor that a terminal `failed` ended, and does nothing at any other time.
- Item 2: a reset of a channel that an HGL adaptor serves does nothing. A passive reader keeps its producer running (FN-3 item 4).

## SVC-48

analyser: done

- A channel's parameter is not named `status` (local `interface.form`); that of a `subscribe` or a `request` may be.
- `status` and `error` are of the channel the adaptor calls, and the parameter's member of the one it serves; any other rejects (local `adaptor.member`).

## SVC-49

parser: done

- `wire.status = x` and `m::wire.status = x` are `AssignStmt`s whose place is a member of a name, qualified or not. A qualified place takes one member and `=` only (`m::x.y.z = v` is rejected).

analyser: done

- Items 1 to 3, 5, 6 and 8: `wire.status = link`, told by what the name resolves to, takes a `result<channel_status, error>`, once, in the body itself, for a channel the adaptor serves (local `adaptor.status`). It counts for no output.

lowering: done

- Item 7: a status that the calling adaptor reads is no step of a cycle (SVC-39).

hgraph: done

- Item 4: an `ok` of `failed` is an execution failure, and sets nothing.
- Each other tick is one setting.

## SVC-50

analyser: done

- Declares a `publish` as a service taking one ticking input with no output, no key and no queue. An adaptor that assigns to one is the local `adaptor.output` (item 3).
- An adaptor serves one as it does any service (item 3), and reads its clients by SVC-52's member.

lowering: done

- Items 2 and 3: numbers each instance of a `publish`, with its generic arguments at its path or at none, takes each call as a client of its own, and joins them all to the one adaptor graph that serves it. One called and not bound, or bound twice, fails admission (SVC-11).
- Item 5: the plan has no queue for one.

hgraph: done

- Gives the serving adaptor each client's stream under a `requestor_id`, with no key, no output and no queue (`services.h`, `open_publish`).

## SVC-51

parser: done

- Parses `publish name<...>(parameter: T) requires ...` without a body, in the permissive form of every interface (`InterfaceDecl`). The word begins a declaration where `feed` does (item 1).

analyser: done

- Items 1 to 3: one plain parameter, no result type and no configuration parameter (local `interface.form`).
- Item 4: a call is a statement of composition, with the option `path` alone and its argument checked as a call's is. One where a value is needed is `type.mismatch` (FN-7), and one in value code or a hook `call.role`.
- Item 5: a `publish` fits a function type that writes no result, by its name or with its `path`; any other is `type.mismatch`.

hgraph: done

- Writes each call as a client of its own (`Publish`), which gives nothing.
- Keeps a child that holds a client where nothing reads its result, such as a `map` in an `if` (`services::holding`).

## SVC-52

analyser: done

- A served `publish`'s member has its parameter's name, any name, and is a read-only connection of `dict<requestor_id, T>` in the adaptor's body.
- Item 3: any other member rejects (local `adaptor.member`), and so does an assignment to the name or to its member (local `adaptor.output`, SVC-50).

hgraph: done

- Items 1, 2 and 4: the dictionary is valid and empty from the start, and an entry ticks as its client's argument does, with the argument's delta. It is one of references to the arguments. For a type with a set, a list or a dictionary in it, it is a copy of them (`Copied`), as hgraph does not tell in full what is inside such a part of an entry that joins or changes its source. A key with no value that comes or goes in the argument does so in the entry in that cycle, at any depth, with no tick (SET-1, `KeyTicks`).
- Item 5: a join, a rejoin and an argument that changes its source sample each window, at any depth. A first arrival inside an entry that is there keeps its delta.

## SVC-53

lowering: done

- Items 1 to 3: a `publish`'s dictionary is an input of SVC-23's test, fed back where an output of a service that the adaptor assigns depends on it (`Served::arrives`).
- Item 5: what a client publishes is a step of a cycle (SVC-39). A call of a `publish` on a cycle of adaptors fails admission.
- Item 7: a dictionary of windows takes the same feedback.
- As in SVC-23, the plan can defer the decision to construction.

hgraph: done

- Delivers a `publish`'s dictionary in the same cycle, or through a feedback one smallest step later. `Cross` compares the far dictionary with the near one, and `Crossed` changes it a step later (`crossing.cpp`). A key with no value crosses at any depth, also where the dictionaries around it have no value (SET-1).
- Item 7: a window sampled on join (SVC-52) crosses as what it holds, each time one smallest step later, with no delta. Each arrival crosses as an arrival, the first in a nested window of a continuing entry among them. One that crosses to a window with no value brings what the near one held, and what left it in that cycle (END-9, #4240). A value that only left by its age crosses as nothing, and leaves the far window of itself.

## SVC-54

analyser: done

- Restricts a `publish`'s parameter to a temporal input type with no `signal` at any depth (outside a `delta` argument) and no `?` on the whole type (`list<i64?>` is allowed, `i64?` and `rolling_window<f64, 3>?` are not; `CSVC-44` item 1); a `rolling_window` is accepted, alone or at any depth. Any other type is the local `interface.parameter`, where it is declared and for each instantiation a call, a `serves` or a `bind` gives.

## SVC-55

hgraph: done

- Keeps an entry for a `publish`'s client while its argument is valid, joining with what the argument holds and leaving on invalidation or removal with no last value and no tick in the removal cycle.
