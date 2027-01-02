# hgraph

The compiler's default target, designed in [hgraph-target.md](../hgraph-target.md): C++ against
hgraph's graph, node, type and runtime layers, linked with `libhglrt`,
the runtime library in `runtime/hgraph`. It writes value code whole, value
functions and the tests of them, and the temporal code of scalars,
enums, nullables, structs, tuples, sets, dictionaries and lists: nodes,
graphs, sources and the evals of them; windows; `ref` parameters and
results; schedulers and alarms; an input's activity; lifted calls and
`capture`; control flow over connections; the run's store where a graph
is built, and applications. It reports every other
form, so that `hgl test --target hgraph` runs over any program to its end.

| Part | Where | What it does |
| --- | --- | --- |
| Emitter | `crates/hgl_hgraph/src/emit.rs` and `emit/` by concern: `names`, `types`, `composites`, `values`, `expectations`, `statements`, `expressions`, `calls`, `nodes`, `graphs`, `sources`, `tests`, `apps`; `anonymous` (the function behind a checked static argument), `configuration` (a `const` parameter held as a node's configuration), `dispatch` (GEN-39e, a plain call or a switch by implementation number; GEN-39g, a switch over the layouts of a round), `each` (composition passes lowering chose), `equality` (`==` by parts), `formatting` (core's format call), `lifecycle` (a run's bounds and `run_config`), `mapping` (`map` over split dictionaries and lists), `reasons` (the emitter's named refusals), `reduction` (the growing ordered reduction), `services` (adaptors, calls of services, and what a run opens for them), `channels` (calls of channels, and the native adaptors a run binds), `store` (the checks of the run's store keys); the temporal forms through the dispatch point, `forms` ("Temporal forms: what a construct lane reads" below), and its families `scalars`, `endpoints`, `nodes`, `sources`, `graphs`, `tests`, `windows`, `references`, `apps`, `scheduling`, `activity`, `lifting`, `control`, `nullables`, `structs`, `keyed`, `lists` | Writes each declaration, instance, named test and application's run statement as a piece: a prototype for the module's header, a definition for its unit, the functions it calls, and the first form in it not written |
| Assembly | `crates/hgl_hgraph/src/assemble.rs` | Keeps clear project pieces and the declarations and instances they reach. Writes the module's declarations and types headers, its definition units and the runnable entry units. A mixed build separates test definitions into `test-mod-` units |
| Runtime library | `crates/hgl_hgraph/src/runtime.rs`, `build.rs` | Carries `runtime/hgraph` in `hgl`, and reads from its headers which of core's natives it defines |
| Build driver | `crates/hgl_hgraph_driver` | Finds the toolchain, prepares it once, builds a program in a workspace kept between runs, runs the executables and reads their results |

| HGL | C++ |
| --- | --- |
| Module `demo.calc` (UNIT-1, UNIT-2) | `modules/mod-demo-calc.h` and `modules/mod-demo-calc.cpp` in namespace `hgl::demo::calc::m_`. Its header includes `modules/type-demo-calc.h` where it declares types, with each struct after those it holds (UNIT-6) |
| `const fn` (FN-1); an HGL candidate of an operator (GEN-4) | A function, with its HGL name, signature and line in a comment; a candidate an overload of its operator's name in `c_` |
| A generic one (GEN-2) | One function for each instance `hgl_lower` collects (`Instances::typed`), named by its suffix in `i_::name`: `i_::first::of_i64` |
| An `expect` line (FN-20) | A guard, in the order written, `if (!(cond)) ::hglrt::fail(code, "expect cond");` with the line's `#line`: a value function's before its body, or returning `std::unexpected` where it gives `result<U, error>`; a graph's at the top of `compose`; a source's, and a node's that reads no input, in `start`; a node's that reads an input in `eval`, before its first `when`, under the validity of what it reads (`expectations`). An instance of a generic declaration writes its declaration's, with its arguments in place (`hgl_lower::instances::Instance::expectations`); one whose line does not read in it is declined |
| A parameter; a `var` parameter (FN-15) | By value where it is small (`types::by_value`), a `const` reference otherwise; a reference to the place the call gives |
| `bytes` | The library's own `hglrt::bytes` |
| `i64`, `f64`, `bool`, `str`, `date`, `time`, `datetime`, `duration`, `civil_datetime`, `zoned_datetime`, `tenor` | hgraph's `Int`, `Float`, `Bool`, `Str`, `Date`, `Time`, `DateTime`, `TimeDelta`, `CivilDateTime`, `ZonedDateTime`, `Tenor`, and their literals |
| An enum (TYPE-7); one of core's the library declares | An `enum class` of the module's, and beside it its `hgl_enum`, by which the runtime library names it ("The C++ runtime library" below); the library's, `::hglrt::ZeroPolicy` |
| Another module's enum or struct, named | The header includes that module's types header, and no header includes another module's header: an instance (written in its declaration's module) may name a type of a module that imports that one, and a types header includes only the types headers of the modules its types name, which its module imports (UNIT-3: "Import cycles are rejected") |
| A struct (TYPE-3 to TYPE-5) | An aggregate of its fields, a parent's first, with `==` of each (OPS-2), which names the struct as `struct S` so that a field of its name does not hide it; a generic one a class template, `Box<::hgraph::Int>`, whose parameters are `names::template_parameter`s, `T_p_`, a form no other name takes, so that no name the template declares shadows one; `hglrt::fields<S>` naming its members, which its hash and its identity as a key are made from, and `std::hash<S>`. Built as `Point{x, y}`, its fields given in their order, defaults and nulls among them, an optional field's empty default the empty collection, each held first in the order written where that shows (EXPR-2) |
| An abstract struct (TYPE-3) | A class that holds any struct that inherits from it (`hglrt::held_value`), with a function of each field's name, one of the name and `_place_` that is the field as a place, and a conversion to each struct it inherits from; a copy shares what it holds, and a field assigned is of a copy of its own where another shares it (`hglrt::owned`); `hglrt::parents<S>` lists what a struct inherits from. A struct that holds itself (TYPE-6) does so through a nullable field whose payload is written `hglrt::recursive<T>`, an indirect value that names the struct without needing it complete, or through an `atomic<list<Node>>` field, a `std::vector` of the incomplete struct; one that holds itself any other way is not written yet |
| `set<K>`, `dict<K, V>` (TYPE-14, CTRL-12) | `hglrt::set<K>`, `hglrt::dict<K, V>`: hash containers in no order, equal where their members are (OPS-2); a key is told apart by `==` of its type (NUM-5: a key that holds a NaN is no key's). A dictionary written out is made entry by entry in the order written, each key and value evaluated in that order: where the compiler does not see that two keys are one, the value written last for a key is the one held (EXPR-9). `book[key]` is `hglrt::entry_at`, which fails with `value.missing_key` (ERR-6); assigned whole it is `hglrt::entry(book, key) = value`, which adds the key as the value is assigned (EXPR-3); `for` binds each member, or key and value, of the container or of a copy of it where the copy rule says or it is made in the loop's line |
| `delta<T>` (TYPE-16) | A nullable's `hglrt::nullable_delta<T, D>`, of the payload and its delta, which holds an optional, `value`: a type of its own, so that a `delta<i64?>?` is an optional of one and is compared with a `delta<i64?>` as a value, and `get` of a dictionary of them gives one; a list's `hglrt::list_delta`, its `updated` and `removed` read as a dictionary and a set; a set's and a dictionary's `hglrt::set_delta`, `hglrt::dict_delta`; a struct's `d_::S` of its module, an optional of each field's delta; a tuple's a tuple. A struct whose delta would need itself, as `tail: Link?` of `Link` does (TYPE-6), has no delta of its own: `delta<S>` is reported where it is used, and a struct that holds one is reported at the field as `delta<S>`. One that holds itself through an `atomic<Node?>` or an `atomic<list<Node>>` field has a delta: the property holds the whole value (TYPE-16). A dictionary's or a list's whose value or element is an atomic, or holds one, names its member's delta as the last argument, `hglrt::list_delta<L, D>`, `hglrt::dict_delta<K, V, D>`: the whole V of an `atomic<V>`, the `nullable_delta<W, W>` of an `atomic<W?>`, where the library's default, `delta_t` of the value the atomic holds, would be that value's delta; the library names the member `atomic<...>` from D (#1137). A generic struct's argument that holds an atomic is given to the template of its delta as `hglrt::applied_t<V, D>`, the argument's value and its delta: `delta<Box<atomic<Quote>>>` is `d_::Box<applied_t<Quote, Quote>>`, whose `value` is a whole `Quote`, where the value is a `Box<Quote>`. It is V itself where D is V's own delta, so a template that gives its parameter on names the same types (#2593) |
| `Side(n)`, `Side("buy")` (TYPE-7) | `hglrt::enum_member`, from a table of the members' numbers or names; none matching fails with `enum.no_member` |
| `timezone`, `zoned_time` (TYPE-2) | hgraph's `ZoneId` and `ZonedTime`. A literal of either, and of a `zoned_datetime`, is `hglrt::zone_literal`, `zoned_time_literal`, `zoned_datetime_literal`, which check the zone against the catalogue of hgraph's time-zone provider for the process, and a `zoned_datetime`'s offset against the zone, where it is evaluated (LEX-12), failing with `date_time.zone_resolution`: such a literal is one that may fail. A `zoned_datetime` with no offset is `zoned_datetime_from_local`, given its place in the source and whether its function acknowledges `date_time.offset_chosen`: it finds the offset, and the process's logger warns once for each place where the local time occurs twice or not at all |
| `T?`, `tuple<A, B>`, `list<T>`, `list<T, N>` | `std::optional<T>`, `std::tuple<A, B>`, `hglrt::list<T>`, `std::array<T, N>`; a nullable whose payload holds itself (TYPE-6) is `hglrt::recursive<T>` instead of an optional, the value itself, a copy deep, and a generic struct applied to one, whose field the template writes `T?`, is reported |
| `error`, `result<T, error>`, `?` (ERR-2 to ERR-5) | `hglrt::error`, `hglrt::result<T>`; the result held before its statement, the function left with its failure; a `?` only where it is the first thing its statement evaluates, and reported anywhere else |
| A constant that is a buffer pool (TIME-13) | A function giving a reference to the pool that the run under way has for it, `::hglrt::run_pools::constant(&which_, ...)`, which makes it at the first read in that run. The one `static` is the address that names the constant |
| A constant (UNIT-13) | A function giving a reference to one `static` value, made where it is first read; a checked statement block uses its own cold local scope inside that initializer (EXPR-5); a read of one whose value may fail is one that may fail, which a `?` after it is not run before |
| `let`, `var` (EXPR-3) | `const T` or `const T&` as the copy rule says (`hgl_lower::copies`), `T` |
| `if`, `switch`, `while`, `for` over a list (CTRL-6, CTRL-10, CTRL-12) | `if`, a chain of `if`s on the selector held once, each case a block (a case's binding read after the `switch`, which UNIT-12 binds in the block around it, is reported), `while`, a range `for` over the list or a copy of it |
| A native candidate or function of core | The runtime library's function, named by its operation and its parameters' types ("The C++ runtime library" below): `::hglrt::add__i64_i64`, a generic one's arguments its template's, `::hglrt::div__f64_f64<::hglrt::ZeroPolicy::nan>`; `convert`'s, of one value, given the type it gives first, `::hglrt::convert_i64<::hgraph::Float>` |
| An ordinary value call with more than one argument that may fail | Its arguments evaluated one statement at a time, in the order written (EXPR-2), in a lambda called where it stands |
| A tuple or a list with an entry after the first that runs statements; an element read whose list and index both may fail, or either runs statements | Each entry held as a value of its own type first, in order; the list held, then the index (`expressions::held_read`), the element a value of its own |
| Named test | A function of `hgl::demo::calc::m_::t_`; each statement told to the library's test host first, `::hglrt::testing::statement()`; `assert` is `::hglrt::testing::check`, `assert raises` `::hglrt::testing::raises` of a lambda (TST-10) |
| The tests of a module | `tests/test-demo-calc.cpp` registers each test by its identity with `hglrt::testing::Registration` and defines the executable's `main` |
| Temporal function `count` (FN-2), and each instance of a generic one (GEN-2) | A struct `n_::count::impl_` of the module's namespace, in its unit (`impl_` in a namespace of the function's name, so that no member, `name` or `compose`, is named as its struct), and a wiring function `w_::count(wiring_, ...)`, declared in its header, which adds it to a graph: a call names the wiring function, so that no other unit instantiates hgraph's templates of it; an instance's are `n_::i_::record::of_i64::impl_`, `w_::i_::record::of_i64` |
| A node (FN-2, TIME-3 to TIME-8) | A static node of hgraph's front end (`<hgraph/types/generated.h>`): `eval`, and `start` and `stop` where it needs them, each given hgraph's views. A temporal parameter is an `hgraph::In` of its temporal form, `Passive` where no handler subscribes to it and `Unchecked` where not every executed handler requires it (TIME-4, `hgl_lower::nodes`); a `const` one an `hgraph::Scalar`; the result `hgraph::Out`, `out_` |
| `state`, `cache` (TIME-5, TIME-6) | Members of the node's one `state_type_`, which hgraph holds as the node's `State`, registered with its type registry; each is given its first value in `start`, before the hook's statements, and bound by reference in each hook |
| `when` (TIME-3) | Tested in source order in `eval`, each guarded by what it asks beyond what the node requires: `::hglrt::fn_valid` of an input it alone requires, `::hglrt::fn_modified` of a `modified` selector, and the rest of its condition. One that `scheduled()` or `modified([])` selects is never run in a node that injects no timer, and is not written |
| `return value`, `out = value`, `invalidate(out)` in a handler (TIME-7, FN-7) | The value published to `out_` as its temporal form publishes, `::hglrt::publish(out_, value);`, and for a `return` the evaluation left; `::hglrt::fn_invalidate(out_)`, or `::hglrt::invalidate_part(out_, {0}, ...)` of a place in it (END-11). Where the handlers can both invalidate `out` or a place in it and write it, `eval` holds an `::hglrt::Invalidation invalidated_`: the invalidation marks it, and each value goes through its `admit`, each designation after its `designate`, which fail where `out` would be given a value again |
| `return quote`, `out = rows[0]`, `out.quote = quote` of an input passed on (TIME-7, ERR-14) | `::hglrt::pass_on(out_, quote, where)`; of a part of `out`, the publication of the part inside `::hglrt::passed_on(quote, standing, [&](const auto& given) { ... })`. Both take the delta that the endpoint received, read no value, and write nothing where there is none. `emit/passed.rs` says which writes are one, for every writer of `out` |
| A temporal input read in a hook; `valid`, `modified`, `delta_value`, `last_modified` of one (TIME-1, END-1 to END-6) | The form's checked read of the view, `::hglrt::checked_whole(price)`; the library's natives given the view itself, `::hglrt::fn_valid(price)`; `delta_value` in the form its place takes, `fn_delta_value_checked` where the analyser recorded a `result` (ERR-14). `last_modified(out)` in a handler is `last_modified_`, read before any handler runs (TIME-9) |
| `is_active(data)`; `activate(data)`, `passivate(data)` (TIME-9, END-5) | The library's natives given the input's view, `::hglrt::fn_is_active(data)`, `::hglrt::fn_activate(data);`: hgraph's own subscription of that binding, which the input's declared activity starts from, and which the guards read as it is. Source checking rejects activity changes in `stop` as `input.lifecycle`: every input is passive there (TIME-5), so `is_active` in `stop` is the library's `fn_is_active_in_stop`, `false`, since hgraph passivates the binding only after the stop callback returns |
| A temporal value of an enum (TYPE-7, TYPE-16) | hgraph's `TS<Side>`, read, published, replayed, recorded and wired as a constant as a scalar is: its delta is itself |
| `inject clock`, `logger`, `global_state`; a property of one (TIME-8, CAP-1) | The hook's hgraph view, a parameter of each hook that uses it, and the library's `::hglrt::Clock` made from it at the top of the hook; `clock.evaluation_time()` |
| `get`, `has`, `put` on the store (CAP-6) | The library's natives, `::hglrt::put_GlobalState_str_V<T>(global_state, key, value)`; a bundled struct is held as its own nominal bundle value, a non-empty tuple or fixed list as its native value where every part is a scalar hgraph names (`timezone` among them), an enum, a struct stored as its bundle or such a tuple or fixed list, and every other ordinary value (a tuple or fixed list with an unsized list or nullable part among them) in `detail::Stored<V>`, a set, a dictionary and a delta among them |
| A store key (TIME-8, CAP-6) | Every store operation hands its key on through `::hglrt::checked_store_key`, which fails with `store.reserved_key` on `"run.output"`; core's recorder alone writes that key. The check is written in the operation's own call, after its arguments: where another argument may fail or act, each is held first in the order written (EXPR-2). Earlier, a graph's call fails as it is built, and a node's static `prepare` checks the keys its configuration fixes, its own and those it hands helpers, as the SDK attaches it; a key a cycle changes is left to the operation |
| `inject buffer_pool`; a property of a pool (TIME-13) | `const ::hglrt::BufferPool buffer_pool = ::hglrt::run_pools::own();` at the top of each hook that uses it; `buffer_pool.used_bytes()` |
| An option of a `bind` that is a buffer pool (TIME-13, SVC-11) | The run's first statement, `const ::hglrt::run_pools pools_;`, opens the pools that `testing::run` then joins, so that a pool given before the run is of that run. The option is held as the pool itself, `::hglrt::given_pool(...)` where its type is `BufferPool?` (`services`) |
| `inject global_state` in a graph; a call on it (FN-9) | `const ::hglrt::GlobalState global_state{::hglrt::run_store(wiring_)};` in `compose`, the store of the root graph's wiring, in a child graph too, which hgraph carries onto the graph it builds: each call runs once as the graph is built, in the order written, before any node starts (`apps`) |
| `inject scheduler`, `inject alarm`; `schedule`, `un_schedule`, `reset` (TIME-8, CAP-4, CAP-5) | The hook's `::hgraph::NodeScheduler`, and the library's `::hglrt::Scheduler` or `::hglrt::Alarm` made from it with the hook it is made in, `::hglrt::Hook::evaluation`, in every `eval`; the library's natives (`emit/scheduling.rs`) |
| What woke a node with a scheduler or an alarm (TIME-3, TIME-9) | Read as `eval` is entered: `timer_woke_`, the scheduler's `is_scheduled_now()` or, for an alarm, that no input ticked (`::hglrt::ticked`), and `input_woke_`. A handler that `scheduled()` selects or that subscribes to no input is guarded by the first, another with no `modified` selector by the second; `scheduled()` read as a `bool` is `timer_woke_`, and `modified([])` is `true` in the handler that selects it and elsewhere that no input published |
| A source (SOURCE-1 to SOURCE-4) | A node whose static `body_` is an `::hglrt::generator` of `::hglrt::Yielded<T>`, or of `Yielded<delta<T>>` where every `yield` gives a delta that is a type of its own (TIME-7), core's `replay` of a set among them, given its `const` parameters by value; `yield t: v` builds a block-scoped `yielded_type_ yielded_{t, v};` and runs `co_yield ::std::move(yielded_);` so expression temporaries end before the suspension point, a bare `return` `co_return;`, a `while` with no condition `while (true)`. `start` makes the body, held in the node's state with where it is, `eval` steps it with `::hglrt::resume`, `stop` destroys it |
| A source's `state`, `cache`, `inject`, `start` and `stop` (SOURCE-1) | Each `state` and `cache`, and each capability the body reads, a member of a `slot_type_` that the node's state keeps on the heap and the body is given by reference; `start` makes the slot, gives each its first value, makes the body and runs its statements; `eval` lends the body each capability for the resumption (`::hglrt::Lending`); `stop` destroys the body, then runs its statements (`emit/scheduling.rs`) |
| A graph (FN-2, FN-7) | A struct with static `compose(::hgraph::Wiring& wiring_, ...)`, a temporal parameter an `hgraph::Port` and a `const` one a value; a connection `let` a `const ::hgraph::Port<S>`, `return` the port given |
| A lifted call (FN-6, FN-11) | A node of its own (`emit/lifting.rs`), a struct `lifted_00_` in the graph's struct, where the analyser marks the call lifted: each argument that is a connection an input, and each other configuration, an `hgraph::Scalar`; its `eval` calls the function and publishes what it gives, and one with no result is a sink. An input is required valid, but where its parameter has a default or admits null: that one is `InputValidity::Unchecked`, under a name of its own, and binds the parameter to the fallback where it is not valid, `fn_valid(input_00_) ? T{read} : T{default}`. A parameter the call leaves out binds its default as configuration where the graph is built (FN-6), after the arguments, in the order of the parameters (EXPR-2). A struct, a tuple, a fixed list or a window given to one calls nothing where it is valid and not all valid |
| A temporal candidate of an operator, `lhs +{invalid: .identity} rhs` (GEN-4, OPS-9) | A node or a graph of its module, as a temporal function is, using the selected candidate's own name, with each generic instance in its namespace under `c_::i_` |
| A value where a connection is expected (FN-3) | Its temporal form's constant, `::hglrt::constant<::hgraph::Int>(wiring_, 5)` |
| A connection of T where one of `T?` is taken, a value of T too (TYPE-14) | hgraph's own read-only nullable widening, the port as one of `T?`: `(x).as<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>>()` (lowering's `wire::Builder::connection`, from the analyser's `Expr::widened` mark); a lifted call's input binds the `T?` itself. Given to a `ref` parameter of `T?`, the node's `REF` input designates that widened view of the producer's endpoint (FN-16). Of a struct, a tuple or a collection, `::hglrt::as_nullable<S>(wiring_, x)`, the connection beside a null mark that is never valid (TYPE-9); of an abstract struct, `::hglrt::cast_port`, the same beside which the port keeps the struct given (TIME-9a) |
| A `ref` parameter, `ref low: i64`, and a `ref` result (FN-16, TIME-10; core's END-10) | The parameter uses an hgraph `REF` input. Default admission permits an empty reference, and an explicit `valid(target)` requires a designation (TIME-3). Returning an empty reference withdraws the result's designation (FN-16, TIME-10). The wiring function exposes the `REF` output as a connection of the target type, such as `.as<::hgraph::TS<::hgraph::Int>>()`. hgraph binds an ordinary reader to its designated endpoint. A struct, tuple or fixed list goes to a `REF` input through `::hglrt::designated`: one made of separate connections (EXPR-9, EXPR-15) is given as hgraph's reference to it, read of its parts as the graph starts, before hgraph's own node runs (hgraph#2578). |
| `return low` of a whole `ref` parameter | `out_.set(::hglrt::designation(low));`, what it designates as the `return` runs, which the result keeps |
| `return price` of an input that is no `ref` parameter, `out =` alike | The input given to the node again as a `REF` input it is active on, `designated_00_`; the node's state keeps which it designates, `designates_`, and where that `REF` ticks the node publishes what it designates now and runs no handler for that wake; `invalidate(out)` follows none |
| `prices[key]` of a dictionary connection in a graph, the key a connection or a value (EXPR-7) | The library's node `::hglrt::SelectedEntry`, one for equal selections in a graph (FN-3): the dictionary an input observed for its membership (`InputActivity::Structural`), the key an input, a value one a constant connection, and a `REF` result that designates the entry the key names (`::hglrt::select_entry`), none where the dictionary holds none for it; given as a connection of the entry, `.as<...>()` |
| `values[i]` of a growing list connection in a graph, the index a connection, a constant below zero, or one whose value is no constant lowering can read, a `const` parameter among them (EXPR-7, GEN-21, TIME-10) | The library's node `::hglrt::SelectedElement`, one for equal selections in a graph (FN-3): the list an input it observes, the index an input, a constant one a constant connection, and a `REF` result that designates the child the index names, one below zero counted from the list's current end (`::hglrt::select_element`), none where the index is not valid or the list does not reach the position; given as a connection of the element, `.as<...>()`. A nonnegative constant uses `::hglrt::element_port(values, 1)` and hgraph owns the selection |
| `return items[idx]` of a position of a fixed list that is no `ref` parameter, `out =` alike | Each position given to the node again, `::hglrt::element_port(items, 0)`, as a `REF` input it follows as it follows an input, `designated_01_0_`; the index checked as the `return` runs, `::hglrt::designated_position(idx, 3)` (`value.index_out_of_range` outside the list), and the position it names published, `::hglrt::designation_of(position, ...)`. A designation of another child, of a `ref` parameter's or a field, is reported |
| `if` and `switch` over a connection in a graph (CTRL-2, CTRL-3, CTRL-5, CTRL-6, CTRL-13 to CTRL-15) | A struct `switch_00_` in the graph's struct, a child graph `branch_00_` in it for each branch, and its `wire_`, which wires them with `compiled::switch_` (`switch_sink_` where they give nothing) on a key that represents loss separately. For a `switch`, `hglrt::switch_` wraps each label and the selector in an optional. Its empty key selects a silent child, leaving the default for present values only. Every branch is compiled by `hglrt::compile_branch` as the graph around it is wired, whether or not it is ever selected, and its ordinary values and store calls are evaluated then (FN-3, FN-9). Captured store aliases are bound in it to the run's store. A branch with a `T?` result gives it through `hglrt::selected_child_result`, a node of the child's own (TYPE-14). Each branch takes every connection a branch reads that has a value there, whole (one made of separate connections has an input at each position: `hglrt::branch_inputs`, EXPR-9, EXPR-15), and each ordinary value as an `hgraph::Scalar`; `hgl_lower::selection` supplies these captures and the continuations. A branch that goes on holds the statements after the selection, so several may have a copy. Where these make a call that wiring makes once, `wire_` holds a `hglrt::SharedContinuation` and each copy opens a `hglrt::Continuation`. Where a later branch and what follows both have such a call, or work that can fail, `wire_` first rehearses each branch up to what follows, so that the work comes in the order written. A branch rehearsed to its end keeps that graph (FN-3, CTRL-5; `continuation.h`). A branch gives its consumed value and each outer binding it assigns. Multiple outputs travel as typed fields of one structural bundle (CTRL-4). A returning branch includes the continuation it can reach; the branch of no `else` gives `::hglrt::never`, and a `switch` with no `default` has one that fails with `switch.unmatched` and the selector (`::hglrt::unmatched`) What `switch_` gives goes through `::hglrt::selected_result`, which samples the held result once as a branch is selected (CTRL-13) |
| `var x = c`, `x = d` of connections (CTRL-14) | `::hgraph::Port<S> x = c;`, `x = d;` |
| Keyed `map` over split dictionaries and sets, and positional `map` over one or more split growing lists (MAP-1, MAP-2, MAP-5 to MAP-10, TIME-7) | `hgl_lower::wire::KeyedMap` supplies the parent operands and a child graph whose call takes the key, split members, whole ports, configuration and captures by slot. One split growing list uses the SDK list map. With several, `position_entries` indexes each complete list by position and watches nested dictionary keys through `KeyTicks`. The joined integer keys determine child lifetime, so a stopping child can still read a longer split’s current value. `position_list` copies the children back in index order, preserving holes. A positional child returning its input uses `::hglrt::keyed_map_child_result` to publish in-place removals while the position survives (TYPE-16c, hgraph#2194). A split set is first made the dictionary of its members by a node, `::hglrt::map_members`, so the joins, `keys` and reference readers take it as any split dictionary (MAP-2). The C++ child puts the injected key first for hgraph and calls the callback in its declared order. hgraph gives a struct, tuple or fixed list made of separate connections to the children as one reference, and a child cannot bind to a part through it: a flag taken as the map is wired makes the child read the parts through a node of its own, `::hglrt::whole_input` (EXPR-9, EXPR-15). `hglrt::compile_child` resolves input identities in the parent and runs `compile_subgraph` once in a fresh call scope as the map is wired. `compiled::map_` starts each member from that graph (FN-3, FN-9, MAP-7). For a single split dictionary without explicit keys, the result may be a nonnullable boundary input or projection. A nullable result may widen a plain input or field. The child publishes it through a terminal of the declared type (TYPE-14). Other maps give boundary inputs, local field projections and structural results a child-owned writer. A whole node output backed by `REF<V>`, such as a growing-list element, also needs a writer when the declared result is `V`. For multiple split dictionaries it uses an explicit key set or the key-set intersection, union, or first split input. Intersection and union visit changed memberships, sampling the current sets on validity changes and new bindings. `::hglrt::published_map_entries` reads sparse membership, removal and modification cursors, holds a second copy of each entry, and supplies the keys seen by SET-1. A dictionary has one clock for its keys and one for its values in hgraph. The key of a child without a value moves only the first, through the storage's own key operations, as a public write would tick the dictionary (TIME-7). A node that copies such a dictionary (`::hglrt::keyed_detail::DictionaryForward`, `::hglrt::map_split`) therefore takes its key set as a second input, and where its values hold dictionaries the ticks of their keys as a third (`KeyTicks`, `::hglrt::map_rows_split`). Where the values hold keys that go by parts, `::hglrt::map_keyed_split` also gives the copy the keys that a dictionary switched to holds (TYPE-25). A child whose result is a dictionary always has its own writer, which wakes the enclosing map when only keys change. hgraph empties the result of a replaced `switch_` branch only if it is valid, so a branch that gives a dictionary goes through `::hglrt::selected_dictionary`, whose node drops the keys left there as it starts, also where the branch makes a struct, a tuple or a list of what its nodes give. A map of a function that gives no result is a statement, `compiled::map_sink_` with the same inputs, split positions, keys and child, whose `compose` gives nothing: no child result and no published copy. `map_sink_` has no node to name, so where the children hold a client of a service the statement is `compiled::map_` of `::hglrt::services::Sink` of the child, which never ticks, read by `::hglrt::services::holding_sink` (SVC-13). |
| Ordered reduction over a growing list (RED-5, FN-14, TYPE-14) | `hgl_lower::wire::Reduction` supplies the list, the seed with any widening, and a child graph over the accumulator, member and captures. The target passes captures in `hglrt::captures` and gives a nullable accumulator a child-owned terminal. |
| `for item in items` over a connection of `list<T, N>` (CTRL-7, CTRL-15) | The body `N` times where the graph is built, each in a block where `item` is the list's child at that position |
| A block that gives a connection (CTRL-10) | Its statements where the statement that reads it stands, then its tail; each local has a C++ name of its own |
| An `if` over an ordinary value whose value is a connection (CTRL-1, CTRL-13) | C++'s `if` where the graph is built, in a lambda called where it stands; a branch of no value `::hglrt::never` |
| A `const` parameter of a node, a source, a lifted call or a branch (FN-1) | Its `hgraph::Scalar` (`emit/configuration.rs`): of the value's own type where hgraph has a scalar or nominal bundle for it, a scalar, an enum, a struct hgraph holds as a nominal bundle and can hash, so one with no `result` at any depth (`configuration::bundle`, hgraph#1834), a non-empty tuple or fixed list whose every part is a supported native part and a nullable of one (`configuration::native`, hgraph#2000), an unsized list of a value the library names (`hglrt::type_name`), and a nullable of a value it names that `std::hash` also hashes (`configuration::hashed`); and of `::hglrt::configured<T>` for any other value, a set or a dictionary on its own, a struct hgraph does not hold as a bundle or cannot hash, an empty tuple or fixed list or one with an unsupported part, or a nullable whose payload is neither native nor both named and hashed (`tuple<set<i64>, i64>?`). A supported native part is a scalar other than `any`, `timezone` and `zoned_time`, `error`, an enum, a bundled struct, such a tuple or fixed list, or an unsized list or a nullable that is of its own type here; so a `timezone` alone is direct, and `tuple<timezone, i64>` and `list<timezone, 2>` are `configured<T>`. A direct unsized list or nullable may hold sets and dictionaries (`list<set<i64>>`, `set<i64>?`): it is an opaque scalar and a supported part (`tuple<set<i64>?, i64>`). The store's boundary is distinct (CAP-6, the `get`, `has`, `put` row): it holds `tuple<timezone, i64>` and `list<timezone, 2>` natively, and a tuple or fixed list with an unsized list or nullable part in `Stored<V>`; an eligible fixed-list part is native, recursively. `configured<T>` holds it whole as an atomic of hgraph's with the value's hash and equality for SDK transport. A configuration containing an error and no erased or abstract value uses `identified<T>` for transport. Both wrappers use the same call lookup, which compares error context and source locations at every depth (ERR-4, ERR-17). Wiring constructs the chosen wrapper from the value. A hook reads `name.value().held` and can narrow a nullable value after a null check (ERR-12) |
| Equal node calls (FN-3) | `hglrt::shared_node` looks up the selected specialization and each bound argument before wiring a new node. It uses `Wiring::add_unique_node` for concrete nodes and a fresh scalar identifier for mapped stop readers that need schema resolution. A sink leaves an entry too. The first caller supplies the diagnostic location. A different caller location alone does not distinguish calls (ERR-17). A call that takes a result whole and one that takes its nullable (ERR-15) look up the same node, whose output is a bundle of both, and each is given its field. |
| `eval target(value: [1, _, 3])` (TST-5 to TST-8, CEVAL-1) | `::hglrt::testing::evaluate<T>` of an entry that wires core's `replay` instance of each trace written to its input, the target's wiring function, and core's `record` of the result under `"run.output"`; `run target(...)` in real time; for a result whose delta is no T, a node of the entry's own, `held_00_`, which keeps the result read whole at each publication (`::hglrt::testing::hold`, none where the read fails), so that a cell written whole is compared with it (TST-5); a target with no result `::hglrt::testing::run`. A value function's is its lifted node, given the replays as its inputs and each default the call leaves out as configuration: a struct `lifted_0F_O_` (the file and the offset of the call) of the test's namespace, ahead of the test |
| `eval{start: s, length: l} call` (RUN-6, CRUN-2) | The run given `::hglrt::testing::Bounds{.start = s, .length = l}`, each field the configuration names (`lifecycle`); the configuration and then the call's arguments held first, in the order written, where more than one may fail (EXPR-2, EXPR-13). In an integration test that injects `run_config`, a field the eval does not name is the injected one's, `.end = run_config.end()` |
| `inject run_config{length: 3s}` in an integration test (TST-17, RUN-6) | `const ::hglrt::RunConfig run_config = ::hglrt::RunConfig{::hglrt::RunConfig::Fields{.length = ...}};`: `hgl test` supplies nothing, and the defaults stand. `run_config.start` is `(run_config).start()`, a `std::optional` |
| `let seen = eval target(...)` | `const auto seen = ...;`, the recording. An eval given `seen` replays its recorded absolute timestamps and deltas (CEVAL-2, CEVAL-4) |
| Application `demo.app` (UNIT-14) | In its module's unit, `::hglrt::application::Output application_()`, which runs its run statement once; `applications/app-demo-app.cpp`, an entry unit whose `main` is the library's host of that run, `::hglrt::application::main` (`apps`, `assemble`) |
| Its `inject run_config{...}`, `inject global_state` and `put`s before its run statement (UNIT-14, RUN-6) | The function's first statements, in the order written: `const ::hglrt::RunConfig run_config = ...;` of the braces, which `hgl run` has written what starts it gives over, and a store of its own, `::hglrt::application::Store store_`, which the run gives its graph before the entry is wired |
| `eval call`, `run call` (RUN-1, RUN-3) | `::hglrt::application::run<T, D>(store_, entry, bounds_, mode)`: the entry wires the call and core's `record` of its result under `"run.output"`, read with test eval's trace types (an atomic struct whole, a window by its arrival), as an eval's does; `run` of an entry with no result. The plan of the run statement (`hgl_lower::runs::Runs::application`) gives the arguments and defaults it holds, in the order written where that shows (EXPR-2), the entry's call, what is recorded and the mode; `bounds_` is each field of `run_config`, or `Bounds{}` where the application injects none (`lifecycle::run_bounds`). `eval` is a simulation, `run` in real time |
| `let seen = capture(attempt, value)` (ERR-7, ERR-8) | A graph of its own for the call, a struct `captured_00_` in the graph's struct, whose `compose` takes each connection of the call as a port and each other argument as an `hgraph::Scalar`, and calls the callable; the library's `::hglrt::capture<captured_00_>(wiring_, value)`, which starts a fixed child with the parent and selects fresh instances of that child in a switch on restart. The switch, its key and what watches the arguments are in one child graph, so both hosts have the rank that the arguments give (TIME-2). Each child runs `compiled::try_except_` and stops the failed part before returning to the parent (`<hglrt/capture.h>`), the child compiled for the shape of each connection it is given (`::hglrt::compile_shaped_child`, `<hglrt/boundary.h>`; `[bid, ask]` has a source for each position and no output for the whole): a node of its own, which hgraph interns with no other, so that two given `0.0` and `-0.0` stay two |
| `seen.value`, `seen.error` (ERR-7) | `::hglrt::captured_value(seen)`, `::hglrt::captured_error(seen)`: the ports of the boundary's fields |
| A temporal value of `error`, of `result<T, error>` (ERR-2, ERR-4) | `TS<::hglrt::error>`, the SDK error fields plus private source locations; `TS<::hglrt::result<T>>`, registered with hgraph as an atomic; read, published, given as a constant and a trace's cell as a scalar is, each compared by its own equality, which excludes an error's provenance |
| A result taken as its success value in a `when` (ERR-5, ERR-8, ERR-15) | Hold the result before the statement and call `::hglrt::raise(held.error())` on failure. The raised error keeps its context. |
| `failure.context`, and its `.node`, `.phase`, `.evaluation_time` (ERR-4) | `(failure).context`, a `std::optional` of hgraph's `ErrorContext`, and its members of those names |
| A trace written out; `==` and `!=` of two (TST-4, TST-6, TST-7, TST-16) | `::hglrt::testing::Dense<T>`, `Timed<T>`, each cell as its type's family writes it; in an `assert`, `expect_same` or `expect_different` of the two held in order, elsewhere `same`; a trace given to a `const fn`, `publications` |
| A window, of a scalar `rolling_window<i64, 3, 2>`, `rolling_window<i64, 3us, 1us>` (TYPE-11; core's END-9) | hgraph's `TSW<::hgraph::Int, 3, 2>`, `TSWDuration<::hgraph::Int, 3, 1>` (its bounds in microseconds), whose values leave it by age as hgraph has it; one of a nullable scalar other than `timezone?` and `zoned_time?` (which are declined), a nullable enum, a collection or a tuple the `TSW` of the C++ value held whole, `TSW<::std::optional<::hgraph::Float>, 3, 1>`, a null among its arrivals; a node's `return value` and `out = value` `arrival_.hold(value)`, its `eval` running its handlers in `::hglrt::WindowArrival::run`, which pushes the last value written once they have run, the cycle's one arrival (END-5; `forms::Family::evaluation`), and a source's `::hglrt::publish(out_, value)`; a handler body reads its own window through `WindowArrival::observe`, which resolves forwarding and applies the staged arrival to a detached hgraph output, and asks `valid` of that arrival directly (TIME-7); its value read in a hook `::hglrt::checked_whole(view)`, which fails before it is all valid, or `checked_whole<::hglrt::read_as::result>` where a `result` is taken (`ExprKind::CheckedWindow`); `all_valid` `::hglrt::fn_all_valid`; `delta_value` plain or checked, and `removed_value`, read only into a `result`, `::hglrt::fn_removed_value_checked`; a lifted helper given its `list<V>` (`hgl_lower::wire::lifted`), and not called where it is valid and not all valid (FN-11, FN-12; `lifting`); a trace of one, and a source's payload, of its V (`forms::Family::payload`) |
| A temporal struct, tuple and atomic struct (TYPE-9) | `hgraph::NativeTSB<S>`, through `hgraph::native_bundle<S>`, its nominal schema and members, which `structs` writes beside the aggregate where each field has a form there, and `hglrt::type_named` of it and its delta, whether or not it has that bundle, and an `hgraph::scalar_descriptor` where it has none; a `NominalTSB` of each field's own form where a field is optional; of a generic struct applied to an atomic, `Box<atomic<S>>`, and a struct that holds one, a `NominalTSB` of hgraph's `HeldNominalBundle` (its RFC 0046) of the struct, as hgraph has one form for the struct's own name and `Box<S>` has that (#2593); `UnNamedTSB<Field<"0", ...>, ...>`; `TS<S>`, an optional field at any depth among it, which hgraph maps to its `Optional`; an atomic optional or collection field of a struct with a parent, `on: atomic<Instrument?>`, is one opaque value there (`hglrt::configured`), and such a struct has no form but the atomic |
| A whole abstract struct, `atomic<Shape>` (TYPE-3, TYPE-9) | `TS<Shape>` uses HGraph’s polymorphic nominal bundle. Ordinary and held schemas name the nearest representable parent on each inheritance path. Before wiring, the types header registers concrete leaves. The module header registers generic leaves inferred by `hgl_analyser::infer_struct_from_parent` after checking the substituted parent, pack bounds, sizes and requirements (GEN-10). The emitter follows substituted fields even under null. `hglrt::atomic_parent` uses the SDK’s `copy_value_from` between TS views and forwards invalidation (END-4). Collection, tuple and optional builders use `value_type_for_wiring` for nested fields. On an ordinary read the concrete schema selects the C++ constructor for the leaf. |
| A plain abstract struct, `shape: Shape` (TIME-9a) | `NominalTSB<Shape, Field<...>...>` of the fields it declares: what a node reads and publishes, with no whole value. `return shape` passes on what the input published, `::hglrt::pass_on(out_, shape)`; a loop binds each child's own view, `::hglrt::child_entries(book)`; `len(book)` reads `::hglrt::structure(book)` |
| The same in a graph (TIME-9a.1, EXPR-34) | `hgraph::Port` of that schema is a specialization (`<hglrt/given.h>`) that holds the connection given beside the declared view: `own()`, a source whose schemas are the structs' own, and `facts()`, what no schema says: the struct that a moving key selects, a connection that stands for none, the same of each child, and `parts()` of a dictionary or a growing list that the graph makes. A `GivenSource` is both, and is what a parent's type, a part and a branch are given. `erased()` is the declared view, so any node takes it as it takes another port. `graph_is` and `graph_cast` ask it, `cast_port` gives the cast as a connection of `S?`, and `whole_port` wires its whole value for a lifted call. A `Shape?` is `null_or` of the same schema, whose port holds the connection given too; `composite_port` wires its whole value or the null. A selection that takes or gives one is `GivenBranches<S>`: it composes every branch, joins the structs they give, and then closes each on the one they share. A returning selection of this kind is rehearsed as others are. A copy of what follows one takes each binding of its branches through `SettledContinuation`, which joins them as `GivenBranches` joins results (`JoinedStruct`): the rehearsals reach every branch that goes on before the first copy is wired. A branch captures the source around for a connection it is given, and a part of one as it is read. The child graph of a map is given the connection around it beside its input (`Around`): `given_member` reads its entry there by the child's key as `given_entry` reads one at a key that moves, and `given_whole` is what a branch has. `given_constant` wires an ordinary value of an abstract struct as the constant of the struct that it holds, which it finds by type: each unit that makes such a struct calls `register_constant` with its schema as the program starts, where some module wires a parent of it so (`emit/struct_constants.rs`). Other inputs made of separate connections have an input at each position (`branch_inputs`). `SelectedStruct` is the one join, `Shape::selected` of `hgl_lower`, and `IndexSource` carries lowering's decision on what a key or an index selects from. `held_back_port` tells a lifted call that a struct is incomplete (FN-11). For a structure query, `structure_held_back_port` checks the declared collection and the concrete fields of its active parts only when the graph can supply a whole value (TIME-9a.3) |
| A read of one whole, a field read in a hook, `out.bid = value`, a field in a graph (TIME-1, TIME-7, EXPR-7) | `::hglrt::checked_whole(quote)`, checked; the child's view `::hglrt::child<0>(quote)` read as its form reads; the child's publication; `::hglrt::field_port<0>(port)`, and for an atomic struct `::hglrt::atomic_field<0, S>(wiring_, port)` |
| `all_valid`, a publication, `delta_value` of one (TIME-9, TYPE-16) | `::hglrt::fn_all_valid`, one level deep, an optional field aside; `::hglrt::publish(out_, value);` of a whole value or a delta; `::hglrt::fn_delta_value`, each field that published |
| A temporal nullable scalar or enum (TYPE-14, TYPE-15) | A null test on `out` reads the latest write through `checked_whole(out_)` (TIME-1, TIME-7). `TS<Optional<T>>`; read `::hglrt::checked_whole(view)`, an optional, `::hglrt::nullable_payload` where a test has proved it holds a value; published `::hglrt::publish(out_, value);` |
| A temporal nullable struct, tuple, list, set or dictionary (TYPE-9, TIME-9) | `::hglrt::null_or<S>`, S the form of V: a null mark beside V's own children. A child is `::hglrt::child<I>(::hglrt::held_view(view))`, or through `::hglrt::non_null_view` where a value of it is read; `quote == null` is `::hglrt::fn_is_null(view)`; in a graph `::hglrt::held_port(port)` selects V with no node |
| A temporal value of `set<K>`, `dict<K, V>` (TYPE-9, TIME-1, TIME-7, TIME-9, END-3, END-4) | The `keyed` family: hgraph's `TSS<K>`, `TSD<K, V'>`, `V'` the form of `V`, a scalar, an enum, a `result`, an `error`, a nullable of these, a set, a dictionary, an atomic, whose entry's delta is the whole value (`dict_delta<K, S, S>`, TYPE-16), or a tuple, a struct or a list (the `structs` and `lists` families', an entry read whole as each is), and K a scalar, an enum, a bundled struct, a tuple or a growing list of such, or a set of one, held whole as `::hglrt::set<K>`; read whole with `::hglrt::checked_whole(view)`; `return value`, `out = value` as `::hglrt::publish(view, value)`, hgraph's whole write of a value and its write of a delta (`apply_current_value`, `apply_delta`), or, where an entry is a tuple, a struct or a list at any depth, each entry's own publisher; a node that can write a set, or a dictionary whose nested leaves are one endpoint, more than once in an evaluation uses `KeyedEvaluation`, which holds the writes by key, `out[key] = value` among them (`KeyedPlace`), gives a read of `out` what they have made, whole or of an entry, `out[key]` as `::hglrt::checked_whole(::hglrt::keyed_child(out_, key))` (`KeyedEntry`), and publishes their net change once; it holds an `invalidate(out)` too, and clears the output when the handlers have ended; `delta_value` an `::hglrt::set_delta` or `dict_delta`; `all_valid` of a dictionary `::hglrt::fn_all_valid`; an entry of a dictionary input in a hook, `book[key]`, read checked as `::hglrt::checked_whole(::hglrt::keyed_child(book, key))` (with `read_as::result` into a `result`), and given to `valid`, `modified`, `last_modified` and `delta_value` as `keyed_entry_valid(book, key)` and the like, a key the dictionary does not hold an entry that is not valid; a nested entry, a field or a position of an entry at any depth, `book["a"].bid`, and an entry of a dictionary that a struct, a tuple or a list holds, `desk.quotes["a"]`, is read alone: it follows the `endpoints` family's recursive `keyed_child` view and reads with `checked_whole`, or `read_bound_child` of `checked_whole<::hglrt::read_as::result>` for a bound child, preserving the read's HGL location (TIME-1, EXPR-7, ERR-14); a trace's cell written whole `::hglrt::testing::Whole<T>{...}`, replayed as its change from the cells before it |
| A temporal value of `atomic<list<T>>`, `atomic<set<K>>`, `atomic<dict<K, V>>`, of an atomic tuple (TYPE-9), which a `burst` gives (SVC-16) | The `wholes` family: hgraph's `TS` of the library's collection, one endpoint with no child; read with `::hglrt::checked_whole(view)`, published with `publish`, its `delta_value` the whole collection; a trace of `::hglrt::atomic_trace` of it. A part of it, `x[0]`, is a part of the value read, and is kept by value (`Emitter::refers`). In a graph an entry of a dictionary, and a part of it, is `::hglrt::atomic_entry<S, ::std::index_sequence<0>>(wiring_, port, key)`, a node that reads the whole as it or the key ticks. An atomic of a nullable composite, `atomic<Quote?>`, is `TS<std::optional<V>>`, published with `publish`, its delta `nullable_delta<V, V>` (TYPE-16) |
| A constant set or dictionary connection (FN-3) | `::hglrt::constant<T, Schema>` publishes an ordinary value once at graph start. The keyed publisher handles empty and nested supported forms. |
| A temporal `list<V>`, `list<V, N>` (TYPE-9, TYPE-10; `emit/lists.rs`) | hgraph's `TSL<S>`, `TSL<S, N>`, each part of its own form, asked of its own family: a scalar's, a nullable's (`null_or` for a nullable struct or tuple), a list's, a struct's or a tuple's (`structs`), read and published through it (`endpoints.h`'s `whole` and `publisher`); a `result`, a set, a dictionary and an atomic among them; a child named in a hook, `rows[0].ask` among them, is read through the `endpoints` family's view |
| Its read in a hook, and what a lifted helper is given (TIME-1, FN-12) | `::hglrt::checked_whole(view)`: a growing list needs `valid`, a position that holds no value read as NaN for an `f64` and null for a `V?`, and the read failing for any other; a fixed list needs `all_valid`, which a lifted call's node asks before it calls its helper (FN-11, `lifting`) |
| `return value`, `out = value`, a `yield` of one (TIME-7, TYPE-16) | `::hglrt::publish(out_, value)`: a whole value published as its change, each position given published, a growing list given its size; a delta as that change, a negative size counted from the size held, a fixed list's bounds kept; a delta the list cannot take fails |
| `delta_value`, `all_valid` of one (END-3, END-7) | `::hglrt::fn_delta_value(view)`, `fn_all_valid(view)`: hgraph's own delta of the `TSL`, read as `hglrt::list_delta` |
| `values[i]`, a child named in a hook (TIME-1, TIME-9, END-8, ERR-14) | `::hglrt::child(view, i)`: an endpoint whether or not it is valid, past a growing list's end one that is not, and outside a fixed list `value.index_out_of_range`; given to the operations on an endpoint, and read with `checked_whole` or `checked_whole<::hglrt::read_as::result>`, or, an optional one that `all_valid` of its parent admits, with `checked_whole<::hglrt::read_as::admitted_value>` or `checked_whole<::hglrt::read_as::admitted_result>` (TIME-9) |
| `x.tag`, `pair[1]`, `values[0]`, an admitted read of an optional child (TIME-9) | `::hglrt::checked_whole<::hglrt::read_as::admitted_value>(child)`: null where the child is not valid, and `checked_whole` where its parent does not hold it; through an inferred `let` (ERR-14), `::hglrt::read_bound_child(::hglrt::checked_whole<::hglrt::read_as::admitted_result>(child), where)`. A dictionary's own entry uses `keyed_child`, and one held by a `let` is marked by `Child::entry`, also where a helper captured it (FN-14), and keeps its check |
| `book.prices`, a field `rolling_window<T, N>?` or `atomic<V>?` read whole (TYPE-14, TIME-9, ERR-14) | `::hglrt::optional_whole(child)`: the nullable of what `checked_whole` gives, which fails as that does; `::hglrt::optional_whole<::hglrt::read_as::admitted_value>(child)` where `all_valid` of the struct admits it, null where the child is not valid |
| `pair[0]`, a child of a connection in a graph (TIME-9) | `::hglrt::element_port(pair, 0)` checks the position and calls `hgraph::tsl_element`. A growing list's reader follows the position as the list grows, shrinks or rebinds (TIME-1, TIME-10) |
| A cell of a trace of one (TST-5, TST-9) | `::hglrt::testing::Cell<T>`, of a `Whole<T>` or of the delta |
| Everything else | Reported: `the hgraph target does not write ... yet`: a window of a nullable composite, or a tuple, a list or a dictionary in a struct field that holds a window of a nullable, a collection or a tuple; a list, a tuple or a struct with a plain abstract struct in it crossing into or out of the child of a fold or an error boundary, any connection with one across a dispatch on a round, or a fold that gives its gaps as null to a nullable of one (#5387), a struct or a tuple with a part that is no scalar, enum, nullable, list, struct or tuple, a nullable list, set or dictionary; a set's element or a dictionary's key that is a dictionary, a fixed list or a nullable, or a tuple or list of one or of a set, or a struct that holds a `result`; a list, a tuple or a struct with a part that is a set of sets or a dictionary keyed by a set; a nullable put in the run's store (hgl_spec issue 165); `all_valid` of a set, a change of an input's activity in `stop`; a `for` over a connection of a set, a `return` under a branch selected at runtime in a loop over ordinary values or a range with unresolved bounds |

Where the driver gives the program's files' names (`hgl_hgraph::transpile`,
its `file_name`), each statement written outside a test, a constant's
value, a handler's condition and each part of an application's run
statement is preceded by `#line N "file.hgl"`, its HGL file and line, so
that a failure raised there names them. Where one is written on more
than one line of C++, what it needs run before it and the lines of a
block around the statements inside it among them, each of its lines
that no statement inside it numbers is preceded by the directive again
(`emit::stamped`): C++ counts a line on from the directive before it,
and each line is the statement's own. After each piece, and after
the nodes a test writes ahead of itself, the unit numbers its lines as
its own again (`assemble`, `emit::RESTORE`), since a test's
statements are told to the test host by their lines in the unit, and
the test host names those statements in HGL itself. `hgl_hgraph`'s own
tests write no names, and so no directive, but one.

Every C++ name an HGL name gives is made by one function,
`emit::names::identifier`: a simple name (starting with an ASCII letter,
not ending with `_`, and containing no `__`) is written `{name}_hgl`,
and any other name replaces each `_` with `_1` and appends `_1hgl`. No
two HGL names give one C++ identifier, none contains `__` or starts with
`_` followed by an uppercase letter, and none can collide with a C++
keyword, alternative token, attribute token, standard library macro,
platform header macro (`issubnormal`, `htobe16`, `min`, `FMT_BASE_H_`),
or runtime library hook (`hgl_enum`, `hgl_name`). Generated files
therefore emit no `#undef` list, and units are compiled as strict C++23
(`-std=c++23`). The target's own namespaces (`m_`, `t_`, `c_`, `i_`,
`n_`, `w_`, `d_`) and generated locals/types (`impl_`, `out_`, `wiring_`,
`argument_00_`) all end with `_`, which no HGL identifier from
`identifier` ever ends with. Externally visible strings — node names for
`ErrorContext::node` (ERR-8), type/field/enum display names, test
identities, and `#line` source locations — are written directly as string
literals from the HGL source names and do not use the C++ suffix.

## Temporal forms: what a construct lane reads

Step 2's construct lanes each add a *family* of forms to the temporal
code the target writes. This is how that code is shaped and where a
family plugs in.

**What a temporal function is written as.** Temporal function `f` of
module `demo.m`, a node, a source or a graph, is two things:

| Part | Where | What |
| --- | --- | --- |
| Its struct, `::hgl::demo::m::m_::n_::f::impl_` (`nodes::IMPLEMENTATION`, in a namespace of the function's name, so that no member is named as the struct) | The module's unit | A static node (`eval`, `start`, `stop`) or a graph (`compose`), and for a node with `state` or `cache` its `state_type_`, registered with hgraph by a specialization of `hgraph::scalar_descriptor` at the global namespace: the piece closes the module's namespace around it (`nodes::registration`) |
| Its wiring function, `::hgl::demo::m::m_::w_::f(::hgraph::Wiring& wiring_, ...)` | Declared in the header, defined in the unit | Takes a temporal parameter as an `hgraph::Port` of its temporal form and a `const` one as a value function takes it, gives the result's `Port` (or nothing), and is `return ::hglrt::shared_node<n_::f::impl_>(wiring_, ...)` for a node, `n_::f::impl_::compose(wiring_, ...)` for a graph |

Every call of a temporal function, in a graph or an eval's entry, is a
call of its wiring function (`graphs::Printer`), so no other
unit instantiates hgraph's templates of a node, and a node's struct and
state never leave its unit. A generic one is written for each instance
`hgl_lower::instances` collects, `n_::i_::f::of_i64::impl_` and
`w_::i_::f::of_i64`.
The declared implementation type identifies one specialization. Each lift
site has a local implementation type, so the emitter numbers the lowered
function identities in first-use order across all modules (FN-3, UNIT-1).
The number identifies the selected function and its expanded parameter
positions. Lifted nullable defaults, including implicit nulls, bind as
configuration (FN-6, UNIT-8). Lookup puts the arguments in
parameter order and hashes their full values, combining dictionary entries
independently of iteration order. Equality still checks each binding.
SDK wiring uses the original signature order. A child receives producer
numbers and ordered paths by value, so child lookup retains no parent
ports. Each map gives repeated splits of the same source one member number.
A nested map assigns its own number because it can select a different key
of that source (MAP-2, MAP-7).
List designation counters, nullable comparisons and reference adapters
use that same lookup. So do the nodes that say which write a live read takes
and the key ticks of a dictionary (IDX-7, SET-1). `Calls::lookup` takes what
wires the node, for one whose schemas hgraph finds from its inputs and for the
map that gives the key ticks inside a dictionary's values. The child of that
map has a table of its own. An ordered reduction carries its capture origins through
both the step and the branch for a present member (RED-5, FN-14).
The lookup table ends when composition returns.
The target's own names in this code all end with `_` (`wiring_`,
`state_`, `kept_`, `out_`, `state_type_`, `capability_03_`);
`names::identifier` ends every HGL name with `_hgl` or `_1hgl` so no
HGL name collides with them, and a struct's generic parameter uses
`names::template_parameter` (`_p_`). The
standard library is named from the global namespace, `::std::optional`,
so that a module, a type or a parameter named `std` hides none of it;
a specialization of `std::hash`, written in the global namespace, names
it as it is.

**Graph wiring** (EXPR-2, FN-3). `graphs::Printer` visits operands in
written order. When a reader takes a temporary, the printer takes its
producer from the corresponding step slot and emits one `const auto`
declaration. A nested selection then sees the bindings established by
earlier operands, including ordinary choices (CTRL-11, CTRL-14).
`hgl_lower::references` visits a producer at the same place. A refused
call can skip its inputs. A named call fills its parameter slots in
written order. A child graph or comprehension pass has its own
slots and emits its declarations inside its own body.

**Child connections** (EXPR-7, TIME-9) arrive as `Wired::Child`.
Lowering selects a member, an ordinary list position or a followed
child. For `Selector::Followed` the printer uses a fixed list's live index
port or writes a node that tracks a dictionary entry or a growing list's
position. `Selector::Entry` is an entry of an atomic dictionary with the
plain parts read of it, one node over the whole value (GEN-21b).
A reader takes the resulting connection of T (FN-16, TIME-10). The
node's own designation code stays in `references`.
`Wired::Made` supplies the entries of a fixed list in order (EXPR-9)
or rebuilds a field or tuple position (EXPR-15). For plain assignment,
`Replacement::rebuild` visits each parent after the right-hand side
(GEN-21e.2). For compound assignment, each `Child` on the left saves
its parent and index as it reads the member. The binary operation takes
the leaf. Even if the right operand rebinds the root, `Parts::Compound`
uses the original parents (GEN-21e.3, EXPR-18). Both forms consume
`SavedParents` innermost first (Core IDX-7). The printer holds each
intermediate port once for both the read and the replacement.
A place in a connection of a `T?` passes through `Position::Payload`.
The write back, `hglrt::replaced_held`, puts the new T beside a null mark
from a node, `KeptNull`: valid while the original holds a null and the new T
has no value (GEN-21g.5).
A dictionary or growing list write wires `hglrt::replaced_index` (GEN-21g),
as does one at a live index of a fixed list.
It remembers the previous selector so a move samples the original child
at the old position even if that child was silent. The graph keeps the
possible sources of each part for struct tests and casts (TIME-9a).
At a fixed key, `given_at_key` resolves earlier writes and `choose_given`
follows the fields of the common struct. Nested collections resolve their
own keys on demand. A partially known collection still exposes its structure
to a lifted length or key query. For a common concrete struct, a live
read keeps the ordinary reader for the declared view and selects the
concrete fields with `choose_given`. `SelectedEntryPresent` follows the
ordinary reader's reference, including fixed reads of temporary keys and
growing-list positions. It withdraws the concrete fields when the
entry disappears and samples them on each new designation (TIME-10).
The same selection applies recursively to abstract fields of a concrete
element. A member replacement changes only that field, and a branch can
return the concrete source. For whole reads, `PartPresent` checks the
keys or list extent at the producing write and again at the final read.
A later extension can create a gap where an earlier write supplied
nothing. That gap has no producer to delay admission. A relative write
still takes its position from its original list (IDX-7).
After admission the call checks for unreadable
list positions (FN-6, FN-11, FN-12).

**A lifted call** (FN-6) is a node of its own, a struct `lifted_00_` in
the graph's struct. Lowering supplies the ordinary body, the input
reads and the admission rules in `Wired::Lifted`. The printer
(`lifting::lifted_step`) writes each connection as an `hgraph::In` of its temporal form,
required valid, and each other one configuration, an `hgraph::Scalar<"p",
T>`, given as `static_cast<T>(value)` where the graph is built. Its
`eval` is the call of the function written by the value code's writer
over a body of its own whose locals are the arguments, each an input or
a configuration (`nodes::Role`, below), and a `return` of it, which the `nodes` family publishes. A
lifted input whose parameter has a default or admits null (FN-11) is
not required valid, and binds the fallback where it is not valid (the
table above).

**The context.** While it writes temporal code the emitter holds a
`nodes::Context` (`Emitter::temporal`): its `kind` (`Kind::Hook(start,
when or stop)`, `Source`, `Graph`, `Lifted`, `Entry`), what each local of
the body is (`roles`, a `nodes::Role` each: `Plain`, a C++ local of its
own name, a `state` or `cache` bound by reference among them; `Input`,
the node's view of a temporal input, named as the parameter; `Config`,
a node's `hgraph::Scalar`, read as `configuration::read` has it; `Out`, the view `out_`;
`Connection`, a graph's `Port`), the node's `result`, a graph's
lifted nodes, and a node's `signature`, which says the mode of each
parameter and of the result (FN-16, `references`). A family reads it with `Emitter::kind()`,
`Emitter::role(local)` and `Emitter::view(locals, local)`, and writes
code of another context with `Emitter::in_context`.

For payload reads (TIME-1) and publications (TIME-7), `temporal_read` and
`temporal_publish` check that the type has a schema. The runtime uses that
schema to select `whole<S>` for `checked_whole(view)` and `publisher<S>`
for `publish(view, value)`. A window result holds its arrival until the end
of evaluation (END-5, TYPE-11).

**The dispatch point**, `emit/forms.rs`, is where each form is looked
up. A family is a unit struct that implements `forms::Family`; each
method answers one lookup, and every one has a default that answers
nothing, so a family implements only its own:

| Method | Asked | Gives |
| --- | --- | --- |
| `schema(emitter, ty)` | For every temporal parameter, result, `let` of a connection, port and replay, through `Emitter::temporal_schema`; and for the type of a child of a family's own form, through `Emitter::temporal_schema_of`, which reports nothing | hgraph's schema of a temporal value of `ty`, qualified: `::hgraph::TS<::hgraph::Int>` |
| `delta(emitter, ty, view, checked)` | For `delta_value` (END-3), through `temporal_delta`, which `Emitter::delta_value` calls in the form the analyser recorded (`ExprKind::CheckedDelta` is the place that takes a `result`, ERR-14) | `::hglrt::fn_delta_value(view)`, or `fn_delta_value_checked` where `checked`: a family whose delta needs a conversion gives the library's `endpoint_read` specialization for its schema (`endpoints.h`) |
| `constant(emitter, ty, value)` | For an ordinary value where a connection is expected (FN-3), through `temporal_constant` | A `Port` of the value wired as a constant on `wiring_`: `::hglrt::constant<T>(wiring_, value)` |
| `payload(emitter, ty)` | For the payload of a source of `ty` and the `T` of a trace of `ty` (`Dense<T>`, `Timed<T>`, `evaluate<T>`), through `Emitter::payload_type` | The C++ type a publication of `ty` takes and a trace of it holds, where it is not `ty`'s own: a window's V (TIME-7, TST-16) |
| `evaluation(emitter, ty, handlers)` | For the `eval` of each node with a result of `ty`, through `Emitter::evaluation` | The body of `eval` around its handlers' C++, where the result's form holds what the evaluation publishes and publishes it once it ends (END-5): a window's, which takes one value a cycle (TYPE-11) |
| `cell(emitter, scope, ty, value)` | For each cell of a trace written out of `ty` (TST-5), through `trace_cell` | The C++ of the cell, an element of `hglrt::testing::Dense<T>` or `Timed<T>`: a T, or for a T whose delta is no T a `Cell<T>` |
| `statement(emitter, scope, statement, depth, text)` | For every statement written, of value code too, from the top of `statements::statement_text` | `true` once it has written the statement into `text`, `depth` levels in; `false` for one not its own |
| `expression(emitter, scope, value)` | For every expression written, of value code too, from the top of `expressions::expression` | The C++ of `value`, or `None` for one not its own |

Graph connections go through `hgl_lower::wire`. A composed comprehension
is an `Each` step (EXPR-17). Its source belongs to the enclosing run.
Its pass is statements with temporaries of their own, and `Entry::from`
names the connection the last one gives on each pass. `Entry::gives` names
the list in the enclosing run. A choice over an ordinary condition is a `Choice` step, composed
where its one reader is and held under no name. A `Block` step that gives
a connection is refused.

`control` prints a graph's statements. `Emitter::guarded_definition` takes
the graph's `GraphBody` of `Lowered::graphs`, or of the call of an anonymous
function, and lowers nothing. All that a statement holds comes lowered: the arms of a choice, the
statements of a block, a selection's children and a loop's passes. Value
code goes through `Emitter::ordinary`, and an `if` or a block in it that wires is found in its `inside`.

*Not mine* is `None` (or `false`): the next family is asked. A form that
is the family's and that it cannot write yet is reported by the family,
with `Emitter::unsupported(at, "...")`, or `Emitter::missing(at, "...")`,
which reports and gives `0` to stand in its place; the piece is then left
out, and every test that reaches it is listed with that reason. A
family that writes a form asks the dispatch point for the forms inside
it (`emitter.expression(scope, part)`, `emitter.temporal_schema(element,
at)`, or `emitter.part_schema(element)`, which reports nothing where no
family writes the part, so that the whole form is reported), never another family directly, so that a form is written one way
wherever it is.

`forms::FAMILIES` lists the families, and each lookup asks them in that
order and takes the first that answers: the spine's are, in order,
`scalars`, `tests`, `sources`, `nodes`, `graphs` and `endpoints`, and
the construct lanes' ahead of them: `nullables`, `structs`, `keyed`, `lists`. A lane
puts its own ahead of them, since `endpoints` answers for any read of an
input, `graphs` reports any connection in a value's place, and the
value code's writer, after all of them, writes or reports the rest: the
lanes' are, in order, `windows`, `references`, `apps`, `scheduling`,
`activity` (an input's activity, an enum's temporal form) and `lifting`
(lifted calls, `capture`, `error` and `result`, a `?` in a `when`).

**The hooks** in the value code's writer are one line each:
`statements::statement_text` asks `Emitter::form_statement` before its
own `match`, inside `statement`, which writes what a statement needs
before it (`Scope::before`) first; and `expressions::expression` asks
`Emitter::form_expression` before its own (after the read of a compound
assignment's own place). So a family sees every statement and every
expression, nested ones among them, in hooks, sources, graphs, tests
and value functions, and answers only for its own. Besides them,
`types::cpp_type` writes core's capabilities as the library's types
(`endpoints::capability_type`) and the delta of a scalar as the scalar.
`composites::struct_declaration` writes what `structs` says of a struct
beside its traits (`Emitter::bundle_traits`), and a family asks the form
of a part of its own with `Emitter::temporal_schema_of`, which reports
nothing. A source's payload is what its yields give, a delta where each
is one (`sources`); an eval whose result lowering's plan reads whole
(`hgl_lower::runs::Record::whole`) keeps the value its result held, read
by a node of the entry's own as its family reads it and given to
`hglrt::testing::hold` (`tests`).

**Reporting unsupported forms.** A type lookup names the operation and
the type, for example "a temporal value of" or "a publication of".
For a connection that lowering cannot express, `hgl_lower::wire` records
an `Unwritten` with the source location and a named reason from
`hgl_lower::reasons::WIRE`. The printer reports it at its use through
`Emitter::unwritten_wire` in `emit/graphs.rs`. Statements and expressions
that no family claims fall to the value writer, which reports any form it
cannot write. `crates/hgl_hgraph/ci/unsupported_cases.toml` holds only the
reasons observed for listed Core cases: `hgl_build_tool check-core
--write-list` keys each case by the reason fragment `X` of the "executable not
run" diagnostic `FILE.hgl:L:C: the hgraph target does not write X yet`,
without its source location and wording; the `[rejections]` entries are
kept, but the table is written anew, its case names sorted and its
formatting normalised.
A named reason no listed case reaches has no key there; for example
`WIRE_WIDEN` is in `hgl_lower::reasons::WIRE` and its text is not
a key. Each refusal is named: the catalogues are `hgl_lower::reasons` and
`hgl_hgraph::emit::reasons`. `Refusal::report` there makes each report of the
emitter from an entry of them and no free text, and the report carries the
entry's name as `unsupported_reason`. `Emitter::refuse` and
`Emitter::missing_reason` report one in the piece being written.

**Adding a family**, as `nullables` adds `T?`:

1. `crates/hgl_hgraph/src/emit/nullables.rs`: a module comment with the
   table of what it writes, and `pub(super) struct Nullables;` with
   `impl Family for Nullables`. `schema` gives
   `::hgraph::TS<::hgraph::Optional<T>>` for `Type::Nullable(inner)`
   where `emitter.temporal_schema(inner, at)` is a `TS` of a scalar, and
   `None` for any other type; `read` gives what a read of the input's
   value is in HGL (a published null is `std::nullopt`); `publish` the
   statement that publishes a `std::optional<T>`; `delta` the library's
   native, once `endpoints.h` reads the form (it does for a nullable
   scalar); `constant` and `cell` likewise.
2. `mod nullables;` in `emit.rs`, and `&super::nullables::Nullables,`
   at the head of `FAMILIES` in `forms.rs`.
3. A fixture and its goldens in `crates/hgl_hgraph/tests` (`fixtures/`,
   `HGL_UPDATE_GOLDENS=1 cargo test -p hgl_hgraph --test emit`), and the
   fixture run on the SDK in `crates/hgl_cli/tests/hgraph.rs`.
4. Regenerate the list with the build tool's `check-core --write-list`
   command so cases it now runs come off the list.

A lane that needs a lookup the trait lacks asks for it: it is added to
`Family` and to this table on the spine's branch, so every lane has the
same one.

C++ compiles a unit whole, so a piece that calls one not written is
left out too, and a test that reaches one is listed with the first form
it reaches, as `hgl_lower::pieces` finds it. What a
call that leaves an argument out gives it is `hgl_lower::calls`'s.

What the target takes of the runtime library ("The C++ runtime
library" below): its CMake project, configured with `HGL_HGRAPH_SDK`,
`HGL_HGRAPH_DEPS` and `BUILD_TESTING=OFF`, built and installed;
`hglrt/hglrt.h`, the fixed include set, and `hglrt/host.h`, the test
host's light header, which an entry unit includes alone; core's natives
in `hglrt`, a native being defined where its name followed by `(` is in a
header under `include/`, and core's enums its natives take, which
`runtime.rs` lists and a test holds to the headers; and its test host,
`hglrt::testing`. An executable is run as `EXE RESULTS NAME...`, and the
results are `start N`, `passed N`, `failed N LINE TEXT` and `unloaded N
TEXT` (`hglrt/host.h`), read by `hgl_driver::results`, with LINE a line of
the unit holding that test. The driver runs each time-limited test (TST-17)
in its own process and passes `NAME@MICROSECONDS` to the host. The host
times the test body and reports the last statement entered before the
deadline, when there is one. The
driver has a backstop at the limit plus ten seconds, allowing for the
host's five-second grace period and process startup and reporting.

## Services

An adaptor of HGL and its clients are ordinary nodes of the run's graph.
hgraph's own service runtime is not used: it has no answer for a time-out,
a removed client or a client in a child that keeps core's cycles (CSVC-5 to
CSVC-36). What clients and adaptors share stands in an object of the
runtime library for each instance (`services.h`), and `emit/services.rs`
writes only what opens, serves, calls and closes it.

A run that reaches a service composes in this order (SVC-11, SVC-22):

1. The options of each `bind`, evaluated before the graph is built. The
   graphs of a generic binding share them, and one that nothing uses has
   them evaluated all the same.
2. `Composing`, the run's set of instances. Each instance is opened with its
   types, its name and what crosses a feedback, as the plan says
   (SVC-23, SVC-24). `keys`, `requests` or the
   dictionary of a `publish` comes from there.
3. Each adaptor's graph, in the plan's order. The body is a graph of its own
   (`AdaptorBody` in lowering), given its options, the names of its
   instances and `keys` or `requests`. It ends by giving each instance what
   it assigned.
4. The run's entry. A call makes a client of the instance it names, wherever
   it stands: in the root graph, a called graph or a child.
5. The close of each instance, which ranks its nodes against its clients.

When lowering leaves timing to construction, `begin_adaptor` records
the instances of one graph. At `end_adaptor`, the runtime walks from
the assigned outputs to their producers (SVC-23). For this walk alone
it follows a request result to its argument. Keys and requests select
delivery in their books. A published dictionary follows a reference to
the selected side of the feedback (SVC-53).

When a run checks timing or cycles at construction, `SelectionReads`
records which captures ordinary choices use in the branches of both
adaptors and the entry (CTRL-1, SVC-23, SVC-39). Wiring composes every
branch, so all of them are settled (FN-3). A
write alone requires a boundary slot but leaves its incoming connection
available for filtering (CTRL-4, CTRL-7, CTRL-14). Each branch
tracks assignment to the binding after evaluating its right side. This
distinguishes replacements even when two boundary ports have no producer
node (CTRL-14). An unused slot gets a silent port after composition,
including where `GivenBranches` needs the original shapes and concrete
struct information to compose the arms (TIME-9a.1). Each actual input still
leads to every output of the host (TIME-2).

After composing the entry, `check_cycles` rejects a cycle of adaptor
calls containing any non-request service, even an unused call. It also
checks the graph with each client joined to its instance, omitting
feedbacks and channel arrivals (SVC-39, RUN-4).

A client in a temporal child reads and writes the run's object, and gives
the child no input or result. hgraph must still rank that child's node
against the adaptor, so the outermost child that holds a client is named to
the instance (`holding`). One with no result is given a result that never
ticks (`Sink`).

`holding` is given each client written in the child. An ordinary value may
leave some out of it (CTRL-15), so it ranks and counts only those that the
child composed; an `if` or a `switch` says where its children begin
(`Children`).

A client of a `subscribe` follows its entry with the node that
`dictionary[key]` has in a graph (SVC-37, TIME-10), so sampling, a missing
key and a window follow one rule in both.

A `publish` has no output, so its adaptor is given a dictionary and assigns
nothing for it. The nodes of an instance:

| Node | Where | What it does |
| --- | --- | --- |
| `Publish` | Beside each call | Gives a reference to its argument while that is valid, and takes it back as it stops |
| `PublishKeyed` | Beside each call, for a type with a dictionary in it | As `Publish`. It also watches the keys of each dictionary in the argument (`KeyTicks`), as a key with no value comes and goes with no tick (SET-1), and wakes `Copied` and `Cross` |
| `Published` | Root | Holds each client's reference under its id. It runs only as a client joins, leaves or follows another connection, and an entry ticks as its argument does |
| `Copied` | Root, for a type with a set, a list or a dictionary in it | Holds the entries themselves. hgraph does not tell in full what is inside such a part where the reference is new |
| `Cross` | Root, where the plan has a feedback | Compares the far dictionary with the near one, and notes what the far one changes by |
| `Crossed` | Root, where the plan has a feedback | The far dictionary, which the adaptor reads. It changes one smallest step later |

`Cross` reads the far dictionary, which holds what the near one held one step
before. So a part that lost its value needs no record of its own, and hgraph's
delta, which has no place for one in a struct, is not used (`crossing.h`).

### Channels

A native adaptor is an object of the run, and no node of its graph. Its
instance (`channels.h`) has the queue, the settings and the life of the
provider's class, and one push source of the root graph, its wake, makes a
cycle due for either. `emit/channels.rs` writes what serves and calls it
(`channel_calls.h`):

1. `Adaptors` stands before the run, which it outlives, then the bounds and
   the options of each `bind`.
2. `serve` opens each instance as the run is composed, in the order bound,
   and gives its wake, its status and its error.
3. An adaptor's graph is given the name and the wake of each instance it
   calls, and the status and the error where it reads them. It says first how
   each call receives (`receives`), as a call in a child may never be
   composed.

An ordinary value may choose one of several calls of a channel as the graph is
built (CTRL-15). The graph then says all of them together (`CallSites`), and
each `Call` and held child gives its place among them. Composing one makes it
the call (SVC-13): its instance takes its form and its bound, and the node
behind each member the body reads (`CallSites::member`)
follows its instance. A second one fails the construction.

A call is two nodes with no edge between: one takes, on the wake, and one
sends (SVC-25). In a temporal child both stand in the child, which hgraph
ranks as one node after all it reads, as SVC-39 item 6 has it: lowering
refuses a run that closes a cycle through one. The node that takes is what
makes the call live, so it is kept where nothing reads the result.

A cycle begins for every instance before the `stop` that a terminal `failed`
asks of one is called: what that `stop` offers another channel joins the next
cycle (CSVC-1).

Offers become fewer arrivals as they are accepted, on the thread that offers
and with the instance's lock held (`arrivals.h`). For the plain call and `burst`
a delta joins the last pending arrival where the two name no part in common, and
no cycle fixes that arrival (CSVC-20). Under `conflate` all merge into the one
pending (CSVC-11). No value is held there, so one delta cannot always say what
they come to: a key removed and set again with fewer fields has lost some. The
arrival is then two deltas, what was removed and what is set, which the call
publishes in one evaluation. A third between them adds a dictionary's key whose
entry was set and then lost its last part (TIME-7). The form of the result type says what a delta's
parts are, as its C++ type does not: `Adaptors::bind` is given it.

A provider's header declares the structs and enums it names again
(docs/hgraph-target.md, "Providers"), so `serve` ends with a function for
each direction that makes a value anew. Each struct and enum has one function of
its own for each, however many types share it. What a provider offers is made the
program's `delta<R>` as it is offered (`Crossing`), on the thread that offers and
with no lock held: the queue holds the program's types alone. An instance keeps
the last value sent, to tell whether the next is a tick (CSVC-33), only where it
may be none: not for a scalar or an atomic.

A channel that an adaptor of HGL serves is one more object of the run, as a
service is (`service_channels.h`). Its nodes:

| Node | Where | What it does |
| --- | --- | --- |
| `Take` | At the call | Marks the call live, and publishes what waits, in the form of the call (SVC-16) |
| `Give` | At the call | Sends the argument where it is readable whole (CSVC-20) |
| `Sent` | At the serving adaptor | What was sent last, which that adaptor reads (CSVC-33) |
| `Arrive` | At the serving adaptor | Makes an arrival of each tick of what it assigns (CSVC-12) |
| `ChannelClose` | After these | Has the call take one smallest step later, where it is live and something waits |
| `Status`, `StatusError`, `SetStatus` | At the instance | The settings, delivered one smallest step later (CSVC-38) |

An adaptor's body is written once and bound at many paths, where a native
adaptor or one of HGL may serve. So the code of a call does not say which: the
library's `Call` and `receives` find the instance by its name as the
graph is composed.

## The build driver

`hgl_hgraph_driver` sits beside `hgl_hgraph` so the emitter's dependencies
stay with code generation. The driver calls the emitter and owns the SDK,
toolchain, workspace, and processes for native builds and runs.

| Variable | What it names |
| --- | --- |
| `HGL_HGRAPH_SDK` | hgraph's C++ SDK prefix. Defaults to `../libexec/hgraph-sdk` beside the resolved executable |
| `HGL_HGRAPH_DEPS` | The SDK's dependency prefix. Defaults to `../libexec/hgraph-deps` beside the resolved executable |
| `HGL_HGRAPH_DEBUG` | hgraph's libraries built for debugging, which a debug build links: a directory laid out as a release's `libexec`, with the SDK in `hgraph-sdk` and its dependency prefix in `hgraph-deps`. Defaults to `../libexec/hgraph-debug` beside the resolved executable, where the `hgl-debug` package installs them |
| `HGL_HGRAPH_ALLOW_TAG_MISMATCH` | Allows `build`, `test` and `run` to continue with a warning when set to a non-empty value other than `0` and the resolved SDK's `hgl-sdk.txt` `tag` or `commit` is missing or differs from `HGRAPH_TAG` or `HGRAPH_COMMIT` |
| `CXX` | The compiler, of the platform's family: GCC 15 or later on Linux, Apple clang 21 or later on macOS. Otherwise, on Linux, the first of `g++-17`, `g++-16`, `g++-15`, `g++` on the `PATH` that is GCC 15 or later, and on macOS `clang++`. A compiler is known by the macros it defines (`-dM -E`), not by its name |
| `HGL_CPP_FLAGS` | Flags added to every compile and link, the runtime library's too: `-O2`, `-g`, the sanitizers |
| `HGL_NATIVE_CACHE` | Where builds are kept; otherwise `hgl/native` in the user's cache directory |
| `HGL_NATIVE_LIBRARIES` | A directory of ready-made runtime libraries, shared by caches; nothing is kept there where it is not set |
| `CMAKE_BUILD_PARALLEL_LEVEL` | How many jobs a build, and the executables run, take at once, where [`--jobs`](cli.md#build-jobs) does not say |

Every SDK resolved for `build`, `test` or `run` (named by
`HGL_HGRAPH_SDK`, `HGL_HGRAPH_DEBUG`, or `../libexec/hgraph-sdk` beside
the resolved executable) is checked before anything is built: `tag=` and
`commit=` in its `hgl-sdk.txt` must match the compiler's `HGRAPH_TAG` and
`HGRAPH_COMMIT`, each the one line of its field, compared untrimmed. A
missing `hgl-sdk.txt`, one holding a NUL or CR byte, no one `tag` or
`commit` line, or a different value stops the command, naming the SDK path,
both identities where present, and
`HGL_HGRAPH_ALLOW_TAG_MISMATCH`. Setting `HGL_HGRAPH_ALLOW_TAG_MISMATCH`
to a non-empty value other than `0` lets the command run and prints a
single warning line to standard error.

An ordinary build links the optimised libraries: those `HGL_HGRAPH_SDK`
and `HGL_HGRAPH_DEPS` name, or the release's own. A debug build links
hgraph's libraries built for debugging where they are given, and the
optimised ones otherwise (`choose` in `crates/hgl_hgraph_driver/src/hgraph/sdk/choice.rs`):
those `HGL_HGRAPH_DEBUG` names; else, where neither `HGL_HGRAPH_SDK` nor
`HGL_HGRAPH_DEPS` is set, those in `../libexec/hgraph-debug` beside the
resolved executable. Automatic selection requires both `tag` and
`commit` in the bundled SDK's `hgl-sdk.txt` to match `HGRAPH_TAG` and
`HGRAPH_COMMIT`. If either differs or is missing, the driver selects the
optimised libraries even with `HGL_HGRAPH_ALLOW_TAG_MISMATCH` set. For an
explicit `HGL_HGRAPH_DEBUG` package, the override can accept an SDK tag
or commit mismatch with the warning described above.
Either package is taken only whole (`hgraph/sdk/package.rs`):
laid out as above; its SDK's `hgl-sdk.txt` saying `build-type=Debug`;
the CMake packages a build configures from, hgraph's, fmt's, spdlog's
and simdjson's, each there with every library it imports there; each of
those libraries whole (its headers parse, none of its sections runs past
its end, read with the [`object`](https://crates.io/crates/object)
crate); and the name a program loads each by, and each name of the four
packages' libraries it needs, there in either prefix as a library of
that name, so that a program built against them starts with them alone.
A library of a form the check knows and does not read, a static archive
or a universal Mach-O, is not held against the package: the line `hgl`
prints says so. One of no form known, or too short to tell, is. `HGL_HGRAPH_DEBUG` naming a directory that is not whole
is an error that says what is wrong; a package beside `hgl` that is not
is passed over, and the optimised libraries are linked, saying why.
Both forms of package must identify the running hgl version in
`hgl-debug.txt`. A missing stamp or a different version selects the
optimised libraries and reports the reason.
hgraph's installed headers do not depend on `NDEBUG`, so the debug build
stands in for the optimised one. The runtime library and the
description of a program are configured with the libraries' own build
type, `Debug` for hgraph's debug libraries and `Release` for the
optimised ones, which picks what a package imports where it imports a
library of each configuration, so that a program links the build of fmt
and spdlog hgraph's libraries were built against. The description uses
the toolchain's flags alone. A debug build puts `-O0 -g` before
`HGL_CPP_FLAGS` in `CMAKE_CXX_FLAGS`. For the runtime library it clears
`CMAKE_CXX_FLAGS_<CONFIG>` and `CMAKE_SHARED_LINKER_FLAGS_<CONFIG>`
for the selected configuration, `DEBUG` or `RELEASE`.

Before building, a debug build reports the selected libraries and any
fallback reason on standard error. A successful
`hgl build --debug --format json` includes `debugLaunch` for the
application selected with `--application` or when the program has exactly
one application and it is unblocked. Its `hgraph` object gives
`libraries` (`debug` or `optimised`), `sdk` (the SDK prefix) and
`dependencies` (the dependency prefix).

Every CMake `hgl` runs, for an ordinary build and a debug one, finds
packages in the SDK and the dependency prefix alone (`CONFINED` in
`sdk/cmake.rs`: no package root, no `PATH` or other environment prefixes, no
system prefixes or registries, and hgraph's package fetches none it
misses), so that a program never links two copies of fmt, spdlog or
simdjson, the prefix's and another's. It runs with none of the
variables of the environment CMake reads for itself (`CMAKE_READS` in
`sdk/cmake.rs`): the toolchain file `CMAKE_TOOLCHAIN_FILE`, which can name
prefixes, packages and compilers; the search paths `CMAKE_PREFIX_PATH`,
`CMAKE_FRAMEWORK_PATH`, `CMAKE_APPBUNDLE_PATH`, `CMAKE_INCLUDE_PATH`,
`CMAKE_LIBRARY_PATH`, `CMAKE_PROGRAM_PATH`, and `CMAKE_FIND_ROOT_PATH` and
`CMAKE_MODULE_PATH`, which CMake does not read from the environment
today; `<Package>_DIR`, `<Package>_ROOT` and `<PACKAGE>_ROOT` of each
package it finds (hgraph, fmt, spdlog, simdjson, Threads, doctest); the
generator `CMAKE_GENERATOR` and its `_INSTANCE`, `_PLATFORM` and
`_TOOLSET`; `CMAKE_BUILD_TYPE`, `CMAKE_CONFIGURATION_TYPES`,
`CMAKE_CONFIG_TYPE`; the compilers, flags and launchers `CC`, `CXX`,
`CFLAGS`, `CXXFLAGS`, `LDFLAGS`, `CMAKE_C_COMPILER_LAUNCHER`,
`CMAKE_CXX_COMPILER_LAUNCHER`, `CMAKE_C_LINKER_LAUNCHER`,
`CMAKE_CXX_LINKER_LAUNCHER`, `CMAKE_CROSSCOMPILING_EMULATOR`,
`CMAKE_CXX_IMPLICIT_LINK_DIRECTORIES_EXCLUDE`; macOS's
`CMAKE_OSX_ARCHITECTURES` and `CMAKE_APPLE_SILICON_PROCESSOR`; what
`cmake --install` reads, `CMAKE_INSTALL_PREFIX`, `CMAKE_INSTALL_MODE` and
`DESTDIR`; and `CMAKE_POLICY_VERSION_MINIMUM`. What the build is given of
these, it is given on the command line. Kept, and under the toolchain's
hash: `MACOSX_DEPLOYMENT_TARGET` and `SDKROOT`. Kept, and not under it:
`PATH`, which finds no package, and `CMAKE_BUILD_PARALLEL_LEVEL`, how
many jobs, which changes nothing made.

Native build tools start without `CPATH`, `C_INCLUDE_PATH`,
`CPLUS_INCLUDE_PATH`, `OBJC_INCLUDE_PATH`, `OBJCPLUS_INCLUDE_PATH`, or
`LIBRARY_PATH`. The include variables can shadow SDK headers, and
`LIBRARY_PATH` can add link inputs from outside the SDK. The prepared
toolchain's format version invalidates caches made with the previous
search environment.

`HGL_HGRAPH_BUILD_TYPE=Debug scripts/provision-hgraph-sdk.sh TAG
DIR/hgraph-sdk`, with `HGL_HGRAPH_SOURCE` naming a checkout of `TAG` for
a debugger to read, makes a debug SDK for `HGL_HGRAPH_DEBUG` to name,
beside `DIR/hgraph-deps`, the prefix it was built against or a link to
it. Write the hgl version on a single line in `DIR/hgl-debug.txt`.

A toolchain is prepared once and kept under the cache in
`toolchains/<hash>`, the hash of which build of hgraph's libraries it
links and whether it is a debug build's, the SDK's headers and libraries,
and the dependency headers, CMake packages and libraries. Both local and
shared keys follow dependency links and stop at directories already on
the current path. Both scans use the resolved toolchain cache directory
to exclude generated files even when a link leads to the cache.
The toolchain hash also includes the compiler's contents,
family and version, the build banner from the same predefined-macro probe,
the selected `ld.lld` version, the flags, the runtime library's sources,
the [precompiled header setting](cli.md#precompiled-c-header)
and the compiler's environment (`MACOSX_DEPLOYMENT_TARGET` and `SDKROOT`
on macOS). Under a lock, the driver marks the cache entry before CMake
configures, builds and installs the runtime library. A small CMake
project of the driver's own, a program linked with it, is configured,
and CMake's file API describes how CMake compiles and links it, which
is the description every generated unit is built with
(`description.json`). By default, the driver precompiles the runtime
header and checks for both `hgl_pch.h` and its compiled form on reuse
(`hgl_pch.h.gch` for GCC or `hgl_pch.h.pch` for clang). With `--no-pch`,
it skips that step and requires an explicit `null` header in the description.
The driver checks the installed runtime against `runtime.digest` before
reusing a program or toolchain. A mismatch triggers a fresh installation
under the toolchain lock and invalidates descriptions for every optimisation
level so their precompiled headers are rebuilt on demand. Repair skips
linked level directories and the driver refuses to use them for a PCH.
The toolchain key is part of the program stamp, so switching modes also
updates the workspace's Ninja commands.

The toolchain's hash holds the paths of the SDK, its dependencies and the
compiler, so a cache made with those in another directory is not found.
`HGL_NATIVE_LIBRARIES` names a directory where the installed `libhglrt` is
also kept, in `KEY/runtime`, under a digest of contents alone
(`crates/hgl_hgraph_driver/src/hgraph/sdk/library.rs`): the runtime
library's sources but for its tests, the SDK's and the dependencies' headers,
libraries and CMake packages, the compiler's contents, version, banner and
environment, the flags, the platform and the kind of build. A new toolchain
takes a copy, checked against `KEY/digest`. When the key is new it compiles
the library and leaves it there, by a rename, so that runs share the
directory with no lock. Two runs that meet the same new key both compile it.
A directory that may only be read is used as it is. `hgl` removes no entry.

The description and the precompiled header are made for each toolchain,
since both name the headers by absolute paths. A kept library has no run
paths. The programs that link it get those of the runtime library, the SDK
and the dependencies. Its debug information names the sources where they
were compiled. A test of how the library is made unsets the variable.

A directory with a file `.read-only` is used and never added to.

On Linux the build step `kept-runtime` packs the library that the plain SDK
steps need, made by the packed `hgl` with their compiler and flags
(`scripts/pack/keep-runtime`). `hgl-tests packed` unpacks it for each step
that has the SDK, marks the copy `.read-only` and sets
`HGL_NATIVE_LIBRARIES`. The log says so. Where the build has none, or
`HGL_CPP_FLAGS` is set, the variable stays unset and the step builds the
library in its own cache. One with another key is not taken. macOS, the
sanitizers and debug builds have no packed library.

What differs between the two families is said in one place, `Family` in
`crates/hgl_hgraph_driver/src/hgraph/sdk/compiler.rs`. On Linux, links add
`-Wl,--disable-new-dtags`, so that the SDK's libraries find their
dependencies, and `-fuse-ld=lld` where `ld.lld` is on the `PATH`; an
executable is run with the libraries' directories in `LD_LIBRARY_PATH`.
On macOS, links are Apple's, and an executable finds every library
through CMake's run paths (`-rpath`), which macOS's loader reads for
each library on the way; it is run with no variable, as
`DYLD_LIBRARY_PATH` naming the dependency prefix would load
conda-forge's libc++ in place of the system's.

A program's default workspace under the cache is `programs/<hash>` for
ordinary builds and `debug-programs/<hash>` for `hgl build --debug`, keyed
by its source roots. An explicit `--out` or `--keep` directory takes
precedence in either mode. Both flags work on `hgl build`, `hgl run` and
`hgl test`. The driver holds the workspace lock through the build and
until its last executable ends. During testing, an interrupt of `hgl` alone
stops all running test executables and waits for them before exiting 130.
No queued test starts during that wait. A stop during preparation exits
without waiting for any tool. A first stop while waiting for a native tool
lets that tool exit before the driver exits. `hgl` says so on standard error
as a best effort: where the tool ends right after the stop, `hgl` can exit
before the line is written. A second stop exits without waiting for the tool.
Where a stop exits at once, `hgl` waits for at most one second for a stalled
reader of standard error to take the reason. A command whose workspace another
one holds says that it waits for it, also as a best effort: the line does not
delay the lock, so it can come after the lock is had, or be missing where the
command ends soon after.
Ninja inherits the workspace lock, and tools building the SDK runtime and
precompiled header inherit the toolchain lock. A second descriptor keeps the
lock available to jobs after Ninja replaces their standard input. On Linux
the tools started by the driver receive a termination signal when `hgl`
dies. On macOS CMake closes extra descriptors when starting Ninja, so a
launcher restores the lock descriptor from stdin immediately before Ninja.

Before a rebuild the driver locks the workspace, records explicit file
roots and checks the discovered sources against the paths it may remove
or replace. The checks use file identity so they include hard links and
symlinks. The driver repeats discovery after test selection and stops if
the source list changed. It rechecks file identities before invalidating
stamps or writing outputs, including files kept for checked tests.
Cleanup requires successful discovery. If discovery fails or an input
changes identity, the driver checks both stamp paths against the current
roots before moving a recognized stamp aside. The build still reports
the original error. An input at a stamp path takes precedence over
changing that stamp (#3476).

Before starting Ninja for a build, the driver checks its logs, the logs'
`.recompact` paths, `.ninja_lock`, and the compiler depfile for each planned
object against the same sources. It rejects unresolved symlinks at these
outputs because the tools can create directories before writing them (#3550).

`hgl build ROOT...` checks the program, writes production files and builds
its production units and application executables. `--tests` includes test
definitions and builds a test executable for each module with runnable
tests. `--format json` reports a versioned object with `workspace`, `target`,
`units`, `applications`, `tests` and `reused`. A module unit uses its HGL
path in `units`, such as `p21.a`. A separate test unit uses `test:p21.a`.
The path repeats for each unit of that kind.

After checking all pieces, the assembler starts with every clear project
declaration, application, included test and explicit instance (GEN-8).
It follows calls and type references into compiler-supplied Core (UNIT-11)
and local and fetched dependencies (LIB-10 to LIB-12). Building a library
or Core from its own sources keeps its ordinary declarations. A file with
only type definitions needs no object. A dependency with no reachable
pieces needs no module files.

The registration audit covered generated namespace initializers, registry
calls in the runtime and provider link inputs (#4149).

- Operator selection records the chosen implementation in value calls,
  structural equality and graph wiring (OPS-2, GEN-4). The collection
  conversion test follows these calls across Core parts through `join`.
- Node hooks and state descriptors live in the node definition (TIME-5).
  The library pricing test checks a helper used only in a handler.
- A silent parent can need a leaf without calling its constructor (TYPE-3).
  The consuming module includes the leaf's types header even when the
  parent is reached through fields in other modules or parts. Its module
  header registers the generic leaves of parents reached that way. Test-only
  descendants contribute dependencies after the production inventory
  is fixed (TST-2). The nullable parent test and `whole_forms` cover
  concrete and generic registrations.
- An enum may occur only as an inferred template argument (GEN-13).
  Both function and struct applications record the enumerator's owner.
- The bytes descriptor calls `register_stored_bytes` in the runtime.
  `bytes_tests.cpp` round-trips a checkpoint and a window. The SDK octets
  test exercises the store, hooks and provider together.
- Provider checks and direct native calls have their own link inputs
  (NATIVE-7). The provider test links `trim` without a generated library unit.

The Rust writer in `hgl_rust/src/program.rs` already follows transitive
uses into Core. It still writes all clear functions in other libraries.

The assembler groups pieces by declaring file (UNIT-1, GEN-2) and shares
the module header. A single file or the unnamed file keeps the module
stem. In a multi-file module, part `rates` of `desk` produces
`mod-desk.part-rates.cpp` and module `desk.rates` produces
`mod-desk-rates.cpp`. Above 128 KiB the assembler halves the sequence of
pieces until each unit fits or holds one piece. Further units use suffixes
`.2.cpp`, `.3.cpp` and so on. Each has its own line mappings (TST-15).
A full build links all units of each reachable module and view. Most
definitions in a shared module can be unused in any one executable.
In ordinary builds, after the provider checks (NATIVE-7), Apple's linker discards
unreachable definitions with `-dead_strip`. On Linux the compiler gives
each function and datum its own section (`-ffunction-sections`,
`-fdata-sections`) for GNU ld or lld to discard with `--gc-sections`.

Debug applications and tests keep every definition in the modules they
link so breakpoints can bind even in unwired functions (RUN-1). They link
all program providers to resolve native calls in those definitions. This
also applies when the debug build uses optimised SDK libraries.

For ordinary `hgl test --test NAME` and `hgl run` (#3790), assembly records the
final unit of each definition after splitting. Starting at the chosen
tests or run statement, it follows calls by module, declaration and
instance suffix (GEN-2). A test-scoped candidate can give the same
declaration a different body (TST-1). Calls from other definitions in
the same object add no link inputs because their sections are discarded.
The driver still checks the program's providers before linking (NATIVE-7).

The stamp keeps the complete checked inventory (TST-14). A partial test
stamp also records which qualified names the entries register (TST-15).
Another name in the same module extends its registration. Unchanged
module sources keep their objects and statement maps. A partial run
stamp covers the applications with verified executables. A full build
always completes a partial inventory, including units no entry uses.

To inspect the plan for one test, add `--test abs_drops_the_sign` to the
Core command below. With Core `0619f072`, selecting
`abs_ignores_an_order_that_always_holds` needed three module objects
(the test, Core's eighth unit and its calendar part). The full plan had
147 module objects and 20 entries.

Measurements for #3789 use macOS arm64, Apple clang 21, SDK 0.9.41 and
a release CLI, one run per variant. CPU includes descendants. To repeat,
run `hgl test spec/hgl_core/tests/core_conformance --target hgraph -j8
--keep DIR --record FILE` in a fresh workspace per variant.

- With 137 objects common to 20 test links, removing the executables and
  replaying only the link edges with `ninja -j8` took 1.60 → 0.59 s
  (41.98 → 17.02 CPU s). Executables totalled 4,104,323,344 →
  173,534,416 bytes. All 456 results and the recording matched byte for byte.
- For 147 module objects, 146 including the same 1,060,082-byte Core
  header, `ninja -j8` on the module objects alone took 30.22 → 26.86 s
  (233.32 → 204.20 CPU s) including precompilation. All objects matched
  byte for byte. Remove the objects and workspace PCH before replay.
- Run `hgl build`, `hgl run`, `hgl test` twice in that order, each with
  `examples/pricing --target hgraph -j8 --keep DIR --progress json`.
  With one shared directory, the second build and test fell from 9 and
  14 compiles to zero each (2.74 → 0.06 s and 2.87 → 0.12 s).
  Both application runs reused the build.

The driver estimates repeated parsing from the generated bytes in the
plan after pruning. With no Core reader there is no workspace PCH.
It precompiles Core when the extra copies of its declarations
(one per planned reader after the first) exceed the combined size of
Core, the readers' sources and their module headers, each counted once.
Programs with native providers retain their include order. Clang chains
the runtime PCH. GCC reads the runtime and Core into one PCH. Only
existing Core readers use the wrapper. Ninja tracks the wrapper, Core
declarations (including generic instances, GEN-2) and transitive type
headers, so an unchanged header survives body edits.
The PCH is a verified workspace artifact. Compiler dumps beside it use
the same digest tracking as object side files. `--no-pch` disables both levels.

For the isolated node in `an_isolated_node_needs_no_core` (#4149),
the plan has one module object and zero Core readers. With up to two
readers the repeated bytes cannot exceed the distinct bytes, since the
distinct total includes the header itself.

To measure the workspace PCH separately, keep the runtime PCH warm and
use fresh workspaces for the node, `examples/pricing` and the gate's
`crates/hgl_cli/tests/hgraph/fixtures/temporal`. Replay the same Ninja
object targets with the generated PCH and with its implicit dependency
and per-unit `pch` override removed. Include building the workspace PCH
in the first timing. Where no Core header exists there is no second
variant. Compare user plus system CPU time including child processes.
Ninja's log gives elapsed time per edge. Count compiled objects separately
from PCH and link steps, including across the full SDK gate.

The [gate result survey](gate-results.md) covers possible reuse across landings.
The packed SDK gate shares generated objects across programs for one
invocation (#4228), and takes those of earlier runs where the tester offers
them ([pull request checks](#pull-request-checks)). Full nightly runs leave sharing off. Set
`HGL_SDK_OBJECTS=0` for a gate without sharing. The packed build tool
locks each key until it can publish the object and Ninja dependency file
together. The key covers the compiler, arguments, Apple SDK settings,
source, transitive generated headers and any forced header and PCH.
Module and type headers use quoted sibling names. Test entries usually
include only the SDK's host header. Provider includes, debug builds and
custom `HGL_CPP_FLAGS` bypass sharing.

The generated program's optimisation level comes from
[`--optimise`](cli.md#native-optimisation). The hgraph driver maps `none` to
`-O0`, `normal` to `-O2` and `full` to `-O3`. It disables floating-point
contraction in generated programs across the three levels. Expert flags in
`HGL_CPP_FLAGS` follow the program defaults.

The default program workspace and the build stamp include the level. Each
level has a matching precompiled header when that feature is enabled. The
levels share the toolchain's Release runtime library.

Compare complete gates from the same pack on the same host with fresh
workspaces. Check each case outcome, read `SDK units compiled` and sum
the user and system CPU seconds across SDK jobs. The Ninja table counts
restored edges too. Its edge seconds include waits.

`hgl build --compile-commands` writes `compile_commands.json` in the
workspace using `ninja -t compdb` for its module, entry and provider rules.
The version 1 JSON description includes its absolute path as
`compileCommands` when requested. A reused build can restore the
database without compiling. An unchanged database keeps its timestamp.
An ordinary rebuild without `--compile-commands` leaves the database
alone. With `--clean`, cleanup removes it if its contents match the
recorded digest, even without an export request. Cleanup preserves
edited and unrecorded databases.
An export checks the database path against the sources on both cold and
reused builds (#3550).

The providers of the program's own native functions, adaptors and types (NATIVE-6)
([Providers](../hgraph-target.md#providers)) are `Output::providers`. The
assembler writes `modules/check-MODULE.cpp` for each, which takes the address
of each function its author defines, an adaptor's `make` and a native type's
`same`, `hash`, `text` and properties among them. A unit that calls one includes the author's header by its
absolute path (LIB-15f), and repeats its declarations in a comment, so that
it is compiled again when one changes. The types header of a module with a native
type includes it too, and `emit/natives.rs` writes there what the library asks of
a value. That file also writes, in the module's own unit, the functions that
convert the struct of a property or of a native function's call. `emit/described.rs`
writes the description of each type that a call gives a generic native function, a
constant in the unnamed namespace of the unit that has the call. The driver (`hgraph/providers.rs`)
validates the author's files, and writes
`modules/prov-MODULE.inputs`, a digest of what the provider is compiled
from, which its object depends on: Ninja compares times, and a file put back
can have an earlier one. With a provider, Ninja runs twice: for every
object, and then for the links. In between, the undefined names of the check
object are looked for among the provider object's, which says what is missing
without reading the linker's words. Both are compiled without link-time
optimisation, whose objects hold no names.

After Ninja succeeds, the driver records a stamp with the BLAKE3 digest of
each built object and executable. The key includes the source contents,
core, every file under `native/hgraph/` of each tree the sources are in and
where each link to a directory there leads, where each source's providers
are kept or why it has none, the libraries each source's manifest names,
its module owner and reserved library prefixes (LIB-16), the checks `--deny` asked for, the HGL compiler version and executable
contents, the prepared toolchain and flags, and any application
replacements. Provider scans skip the selected toolchain's cache entry during
preparation and recovery. Other entries need a local cache marker or a valid
local description. In workspaces, generated C++ sources and provider digests
need their compiler header, and compiled or linked outputs need a matching
stamp digest. The fixed Core precompilation wrapper can also be identified
by its path and original content digest in either workspace stamp. Partial
builds and builds without precompilation retain this record separately from
the export inventory while the wrapper remains a regular file.
Editing it forces regeneration on export, even when a provider link reaches
the workspace. The output preflight protects scanned provider inputs alongside
discovered HGL sources.
Tests can add generic instances to shared headers (GEN-2, TST-2).
Keep the first inventory at the workspace root and the other under
`.hgl-tests` or `.hgl-production`, each with its own generated files,
Ninja state, objects, executables and stamps. Both take the outer lock
first. A child containing more than its lock needs a recognized manifest
or stamp. A clean clears both, leaves the child's manifest header for
ownership and builds the requested inventory at the root. A run opens
production first so an early failure withdraws its stamp. If the
production child cannot open, the run keeps the outer lock and checks
the mixed application for reuse. It reports the child error only if
production needs rebuilding.

The inventory records whether the tests were built. `hgl run` and `hgl test` reuse the
build when its key matches and its artifacts pass content verification.
A rebuild atomically moves the previous stamp aside. A failed or interrupted
build leaves no runnable stamp in that inventory. Its predecessor's digests remain available
to verify incremental outputs when the build is retried. Ninja receives the
outputs that still match those digests and rebuilds unverified outputs.
An ordinary build or run checks rejection owners as source. When a
test build omitted those owners, its stamp covers test commands.
A build selects a manifest for its requested inventory. An application
run can reuse its verified executable from a mixed build.

Where a command shows its progress ([CLI](cli.md#progress)) and the
caller has not set `NINJA_STATUS`, the driver first runs Ninja with
`-n`, which builds nothing and writes no log, to count the `compile`
and `link` steps the build will run. It is launched and waited for as
the build is, holding the workspace lock. A caller's own
`NINJA_STATUS` is kept, and the build is then one uncounted phase. The
build's Ninja then runs with `NINJA_STATUS` set to `[hgl %f/%t %r] `,
and its standard output is read as it is printed: each status line ends
a step and advances the compile or link phase at once. A compile counts
as compiled unless `FAILED:` follows its status line. A stream that
cannot be read to its end fails the build, with what was read. Each line
is kept as
Ninja's default form, `[%f/%t] `, gives it, so a failure reads as it does
without progress. With no progress, Ninja runs as before.

A failed build is reported by the first step that failed: its name, up to ten
of its lines with `error:`, and then the first twenty of its other lines.

The driver writes each generated file and `build.ninja` where its
contents change. Module and type headers include `hglrt/hglrt.h` directly.
For module units, Ninja adds a forced include only when the toolchain has
a precompiled header. Units that define tests include `hglrt/testing.h`.
A test entry uses the light host header (`hglrt/host.h`). A full test
executable links its entry, its module's definition and test units where
present, and their transitive dependencies. An application executable links
its entry and its reachable production units.
Executables run side by side. File stems replace each dot of a module
or application path with a hyphen and mark folded uppercase letters
with `+`. The `mod-`, `type-`, `test-mod-`, `test-` and `app-` prefixes
distinguish artifact roles. `tm.pricing.app` and `tm.Pricing.App`
give `bin/test-tm-pricing-app` and `bin/test-tm-+pricing-+app`
on macOS. Reports keep the original HGL paths.

`hgl emit --target hgraph --out DIR` writes the files. `hgl run --target
hgraph` uses the application's executable, `run/<application-stem>`
(UNIT-14). It runs it as `EXECUTABLE RESULTS` (`hgraph/application.rs`).
The entry unit, executable
and run results share a stem such as `app-demo-pricing-app` for
`demo.pricing.app`. The executable's host
(`hglrt/application_host.h`) runs the run statement once and writes
RESULTS (`start`, `published TIME TEXT`, `stopped`, `stopped none`,
`host`, `failed TEXT`). `hgl` reads it and reports the outcome. A failed
run prints its failure to standard error and exits with status 1. If the
application could not be run, `hgl` exits with status 2. TIME is the
instant in UTC, `1970-01-01T00:00:01.000001Z`, and TEXT the value as the
library's `text_of` writes it, as a trace's text is. What the program
writes goes to the stream of `hgl` with the same name, as the run goes
(OUT-1). Its standard output is a pipe that `hgl` copies, and the record of
the run follows it on a line of its own. Once `hgl` sees
that the program has exited, which it checks every 20 ms, it copies what is in
the pipe at that moment and no more. So a process that the program leaves
behind does not hold it up, though what that process writes before then is
copied too. The host sends hgraph's log, which hgraph writes to standard
output, to standard error. An interrupt of `hgl`, or a
request for it to end, is passed to the executable down its standard
input, `stop`; an interrupt from a terminal reaches it as well. A run in
real time asked to stop is stopped through hgraph's executor, as a test
past its time limit is (one asked before it starts is stopped as it
starts). When the run stops cleanly, `hgl` exits with status 0 and prints
the publications recorded up to the stop. A simulation
asked to stop, and a run interrupted a second time, end the executable
at once, `failed interrupted`, and a second interrupt of `hgl` ends it
too. The executable's standard input closed is such a request: what
started it is gone.

The emitter tests compare the C++ written for fixture programs such as
`demo.composites` (structs, sets, dictionaries and deltas),
`demo.configurations` (configurations) and `demo.natives` (native calls).
The [golden directory](../../crates/hgl_hgraph/tests/goldens/) lists all
sets. `HGL_UPDATE_GOLDENS=1 cargo test -p hgl_hgraph --test emit` rewrites
them, omitting core's module. The tests also check what blocks what.
`crates/hgl_cli/tests/hgraph.rs` checks the driver: what is said with no
SDK and with a compiler not of the
platform's family, `emit` and `run`; and, given an
SDK, the whole route, that a failed build runs no older executable,
that `demo.values`, `demo.composites`, `demo.temporal`, `demo.windows`, `demo.references`, `demo.timing`, `demo.activity`, `demo.lifting`, `demo.control`, `demo.structs`, `demo.keyed`, `demo.lists` and `demo.nested` pass, where a failure is
reported, applications run with their output, the store and a failure,
and a run in real time stopped by an interrupt of `hgl` alone. Run the SDK
suite with `scripts/check-hgraph-sdk.sh 16 8` to share up to 16 native build
jobs among eight concurrent cases. A case that builds the runtime library itself
keeps to its share: one compile for each processor takes up to 26 GB. Pass `--gate` after the two counts
to run the exact names in `crates/hgl_cli/tests/hgraph/gate.txt`,
`--integration` to run the names in the adjacent `integration.txt` one case
at a time, or `--full` to run the SDK list except for the isolated
ordinary-install case `build_reuse::native_build_ignores_inherited_header_search_paths`.
Sanitized full runs also omit
`build_reuse::native_optimisation_levels_preserve_results_and_reuse`, which clears
the sanitizer flags. The script requires that name in the full harness list and
in `gate.txt`. Plain nightly and release runs require the serial
`integration.txt` step and use `--full-parallel` for the parallel cases.
Nightly and release runs also use `--release-runtime` to check a cold ordinary
install with poisoned `CPATH` in isolation. The full selection checks poisoned
`CPATH` on the first kept-library build. The script checks the exclusions
against the harness's `--list` and checks reported passes against the selected
names in each step. By default the script selects the gate
for plain builds and the full selection for sanitizer builds. Keep each list in the
order of `LC_ALL=C sort`: `check-lists` fails where a name is out of order or
repeated.

Each line of `crates/hgl_cli/tests/hgraph/fixture_folders.rs` is a suite that
runs one folder under `hgraph/fixtures/` as a single HGL program. The file
order tests of `hgl_hgraph` read the same list. Add related modules
to its folder, keeping candidates that change another test’s resolution in
separate programs. The `full/` folders run outside the pull request gate.
The harness lists the files independently and parses their explicit
paths (UNIT-1). It matches the CLI's directory run to that inventory
by case kind and source position in the JSON results (TST-12 to TST-15),
including integration cases when requested (TST-17). Every case must
pass exactly once.

The Linux and macOS C++ jobs run the SDK suite and the Core conformance
gate below. Both platforms also run the SDK with `HGL_CPP_FLAGS` naming
the address and undefined-behaviour sanitizers. macOS runs Core with
those sanitizers too.
The generated code compiles with `-Wall -Wextra -Werror`.

On a pull request, `run-changed-fixtures` (`macos-run-changed-fixtures` on
macOS) runs the cases of each `.hgl` file under `hgraph/fixtures/` whose
content the change adds or edits, once `check-changed-fixtures` has passed.
It batches eligible changed files from the same folder with
`HGL_FIXTURE_FILES` and selects the union of their test names. The suite's
folder is still the program, so companion modules resolve, and each file's
cases are checked against its own inventory. Single fixtures use
`HGL_FIXTURE_FILE`. Ambiguous fixtures split the batch. The eligible
prefix runs first, the ambiguous fixture runs in its own harness, and the
remaining files run afterwards in their original order. Declaration
rejections also run in separate harnesses with individual results. A file
with cases in a folder that no suite runs fails the step. The log marks
proposed batch members as selected and reports elapsed time for the files
that completed. It names a file with no case of its own as "not run here".
It fails if a file does not fit in ten minutes, and names it. Both steps
fail if the pack has no comparison base (#5599). The log also reports the
number of runtime libraries built. The report,
which the gate steps print too, also says how many libraries were built and
how many were taken from `HGL_NATIVE_LIBRARIES`, with the seconds each kind
took, from the key to the last copy.
After the fixtures, the same step runs each checked document of which the change
touches a file, one harness for each, those with an edited case first
([Where it is checked](../examples.md#where-it-is-checked)). An example or a
release note runs whole. The cheat sheet has hundreds of generated units and does
not fit in the limit on Linux. So a surviving source runs the cases that the
change adds or edits, and all the ordinary cases of a source in which no case
changed. Removing or moving a source out of the sheet passes an empty case list
to the harness, running `hgl test . --rejections-only --target=hgraph` over the
surviving sources so broken imports fail without compiling C++. A non-source
file such as `hgl.toml` runs the cheat sheet whole, with any edited integration
case run first because a whole run omits integration tests (TST-17). The packer
finds them by the lines that the runner gives each case, and the document's own
test in `hgraph/documents.rs` runs them.
The landing step `gate-changed-fixtures` (`macos-gate-changed-fixtures`)
runs the changed fixtures of the suites that `gate.txt` and `integration.txt`
leave out, and the documents that they leave out. Of a document that they have
it runs the changed integration tests, which its commands need not run (TST-17).
It has a longer limit and the same two failures. It is paused on the landing
train, whose groups only compile for now, and runs only when it is dispatched. It
and `run-changed-fixtures` unpack the SDK only if the change leaves them a file,
which can be a companion module with no case.

A run on main has `gate-core` and `gate-sdk` side by side on Linux, and
`macos-gate-core` and `macos-gate-sdk` side by side on macOS. They can also
be dispatched. A landing group runs none of them for now. The Core
step also checks the Core documentation on Linux. The SDK step runs
`gate.txt`. `sdk-integration` and `macos-sdk-integration` run
`integration.txt` only when dispatched, once the Core step has passed,
beside the rest of the SDK step. To run both gate selections together from a
relocated pack, use `hgl_build_tool packed-sdk gate`.

On an initial packed run, Core roots, Linux documentation and individual
SDK cases share the step's `CMAKE_BUILD_PARALLEL_LEVEL` jobs (#5145).
The pool starts larger source trees first, using HGL bytes as an estimate.
Each process gets a whole share of the free jobs until its group drains.
In the gate, the other SDK cases wait for `runtime.txt` to finish. The
script checks each exact case against the same inventory it uses for a
serial run. A retry runs the selected groups in plan order, one case at
a time.

Pooled `full` runs, including sanitizer runs, wait for all other work to
finish before running the cases in `integration.txt`. Each runs alone
with the full grant. One-slot `full` runs and `sdk:full` retries run the
selected SDK cases in one serial batch, so integration cases can run
before ordinary cases. The plain `full-parallel` selection leaves those
cases to the separate integration step.

With object sharing enabled, each passing initial gate run prints a row per
distinct key and totals for launcher requests, distinct keys and bypasses
(#4905). Save one complete log per gate and group. Compare consecutive groups
on the same platform and gate with
`hgl_build_tool compare-packed-objects PREVIOUS CURRENT`, or point
`HGL_PACKED_PREVIOUS_LOG` at the previous step log when running the gate.
To include the other gate from the previous group, pass its log with
`--other-gate FILE` or set `HGL_PACKED_OTHER_GATE_LOG` alongside
`HGL_PACKED_PREVIOUS_LOG`. Each request matches at most once, even if both
gates had the key. The distinct count excludes repeat requests.
For equal generated source bytes, misses list
the fewest differing components among previous candidates, breaking ties
by key. Paths include arguments containing a slash. The step-root digest
covers both the relocated tree and the pack directory containing its sibling
SDK. Both paths remain in the key. A recording error fails the launcher.
The gate passes one `HGL_PACKED_OBJECT_SURVEY` file to all jobs, including
those that use private object stores. Failed runs and selective retries
omit the survey. Comparison requires version 2 logs because earlier surveys
could omit private stores or cover only a retry.

These are run-local keys. They assume fixed SDK and system headers within
the step. No log authorizes reuse across runs. Full runs bypass the launcher.

Objects of earlier runs (#5595) have a key of their own, in
`packed/objects/reuse.rs`. On Linux `gate-core` and `gate-sdk` look for them
in the directory that `HGL_SDK_KEPT_OBJECTS` names. `tests.toml` sets it to
the tester's `HGL_AI_REUSE_DIR`, a private copy for each attempt of a step.
The tester keeps what passing main and release runs add, for a limited time.
Without the directory each unit is compiled.

- A passing run adds one entry, with the objects that it had to compile, one
  file for each key. The entry's `list` gives their digests, and the digest
  of the list is the entry's name. The gate reads all lists at its start and
  writes one sorted index, in which each compilation seeks its key.
- The key covers the command, the generated text, the compiler with `cc1plus`
  and the assembler, and the contents of every directory the compiler
  searches. The step's folders have fixed names in it. The precompiled
  header is covered by what it is made of, which `-fpch-deps` adds to the
  unit's dependency file. The directories have the digest
  of the kept runtime libraries (`crates/hgl_driver/src/digest.rs`).
- Both gates give their sources by relative paths, as `#line` repeats them in
  the generated text. Programs that a test writes to a scratch folder have
  another path in each run, and are compiled.
- An object with a piece of a step folder's path in it is not kept. The
  dependency file is kept with the fixed names and gets the folders of the
  step that takes it. A damaged file or list is a miss.
- An object is kept only where every file that its dependency file names is in
  a directory that the key covers, or is generated text (#5860). A header that
  includes `"../config.h"` from outside them would change unseen. No path with a
  `..` counts as covered: it can pass through a link that is in no key.
- A test with an `HGL_NATIVE_CACHE` of its own neither takes nor keeps. Nor does
  a gate whose folders have a colon in their path, and its log says so.

The line `SDK objects of earlier runs` at the start of the log gives the
entries and bytes received. `SDK units compiled: N, restored: M` counts the
hits of both kinds, and the line after it those of earlier runs and the
objects that were not kept. `SDK objects for later runs` gives what the run
adds.

The target's progress is counted in cases: core's runtime cases, and
later the fixture programs' tests. Each case the target does not run is
listed with its reason in
[`crates/hgl_hgraph/ci/unsupported_cases.toml`](../../crates/hgl_hgraph/ci/unsupported_cases.toml).
Build `hgl` and use
`hgl_build_tool check-core`, which runs each suite root of the pinned core
alone on the target: the language pack's `tests/conformance/language/rejected`
and `tests/conformance/language/accepted`, the runtime pack's
`tests/conformance/runtime`, and `tests/core_conformance`. It passes no
`--integration`, so the runtime pack's real-time tier,
`tests/conformance/runtime/realtime`, is not run; run it apart with
`hgl test spec/hgl_core/tests/conformance/runtime/realtime --target hgraph --integration-only`:

```sh
cargo build --locked --bin hgl
cargo run --locked --quiet -p hgl_build_tool -- check-core target/debug/hgl spec/hgl_core
```

`check-core` runs `hgl test --target hgraph` once per root and reads its
[case results](runner.md#case-results). It compares each kind and source
position with the parsed tests, documentation fences and distinct owners
of annotations. This inventory shares annotation ownership with the runner
but uses neither its selected cases nor its outcomes. It needs no second
analysis or native build. Each root prints its own counts under its pack.
A case may go unrun only for a target diagnostic at a source location
that names the listed form. A
rejection case can fail only by not being rejected, and only where it is
listed under the file's `[rejections]`, by `module::file::declaration`
(for example `conformance.language.rejected::references.hgl::name`, the
file's path under its root kept whole)
and a reason that names the rule not yet built; the analyser's and the
driver's corpus tests read the same list. A case whose expected trace core
has still to correct is listed under `[differences]`, by core's issue, and
can fail only by its trace. Any other assertion or source
failure, a host that did not run a case, a new gap, or a listed case
that passes, is rejected or disappears fails the check. `--write-list`
rewrites unsupported executable entries only after every suite accounts for
its full inventory and all other checks pass. Read the difference
before it is committed. `--record DIR` keeps what each run of a test published,
a file for each root ([the record of a run](runner.md#the-record-of-a-run)). `CoreTarget`
(`crates/hgl_build_tool/src/core_target.rs`) gives each target’s word and
list. Run the build tool’s own tests with
`cargo test --locked -p hgl_build_tool`.

## Pull request checks

| Platform | Automatic pull request checks | C++ check before merge |
| --- | --- | --- |
| Linux x86-64 | Hosted formatting, Clippy and Rust workspace tests | Hosted C++ job runs runtime CTests, SDK tests and pinned core cases, plain and sanitized |
| macOS arm64 | Hosted Rust workspace tests | A maintainer dispatches **Release bundles** on the reviewed repository branch. Its `hgraph-macos` job runs the workspace tests and the same C++ checks on Apple silicon |

The Rust workspace tests include the fixture gate of
`crates/hgl_hgraph/tests/fixture_list.rs`: a `.hgl` file under `crates/`
that holds `eval` or `run` carries its own mark, on a line of its own, and
may not gain tests:

```text
# eval-run: compiler, 12 tests: why this is a test of the compiler
```

The kind is `compiler` or `golden` and the number that of the file's tests.
A behaviour or language test belongs in hgl_core's `tests/conformance`.

Every check of a hand-kept count or list, this one among them, also runs
alone. The tester does this in the step `check-lists` of `tests.toml`, which
every step with a limit above 20 minutes needs, so a wrong list fails the run
before a long program starts. An author does it before a change joins a train:

```sh
cargo test -p hgl_source_checks
cargo run -p hgl_build_tool -- check-lists
```

The first needs no crate of the compiler and ends in seconds. It holds the checks
that only read source files, and the builder runs it as the step `source-checks`.
The steps that compile the compiler wait for it.
The rest of this section is about the second.

`check-lists` first fails where a submodule under `spec/` is not checked out at its pin.
It also compares `crates/hgl_analyser/layers.toml` with the one where the
change left `origin/main`: its totals may only fall. It refuses a change below
the `[release]` paths of `tests.toml` outside a
[release cut](../releases.md#cut-a-release), but for a correction of a
published note: a new line in `docs/release-note-corrections.txt` with the
version and the reason allows it.

The checks of the lists that follow the specification's and Core's pins run
the pinned cases, which takes minutes and which `cargo test` leaves to
`nightly`. They run where what was committed, staged or edited since then
touches `spec/`, a listed test helper or a list those checks read, or with `--pins`. The tool takes
these paths from the `check-lists-pins` step in `tests.toml`. The analyser's
two checks of Core's conformance packs take seconds and run every time, so a
change that adds or removes a warning there fails at once. A change of the
compiler's sources does not select the pins' checks: a pending example that
it leaves stale, a valid example that it refuses or a stated rejection that
it misses is found at night, unless another test sees it. `--pins` and `--no-pins` compare no
layer table: the recipe has its own step for that.

For a source tree with `spec/` populated but no Git store, run the static
checks from the workspace root. Give exact names from `--list` to build
only their packages and dependencies.

```sh
cargo run -p hgl_build_tool -- check-source-lists
cargo run -p hgl_build_tool -- check-source-lists --list
cargo run -p hgl_build_tool -- check-source-lists every_kind_of_node_is_reached
```

This skips the tracked Python file check, pin verification, the pin-specific
tests and the comparison with the base. The train still needs `check-lists`.

**Release bundles** runs its `hgraph-macos` job after verifying the
macOS packages, with the release deployment target. The job runs on pushes
to `main` and on manual dispatches of branches in this repository when
`HGL_SELF_HOSTED_MACOS` is `true`. Once the reviewed branch contains the job,
a maintainer with write access can dispatch that branch.

```sh
gh workflow run release.yml --repo hhenson/hgl-compiler --ref BRANCH
```

Check the dispatch result for the commit being merged. Pull request events
use hosted runners only.

## The C++ runtime library

`runtime/hgraph` is `libhglrt`, the C++ library that the code of the
[hgraph target](../hgraph-target.md) links: what that code calls and hgraph does
not have. It uses hgraph's runtime
and wiring libraries (`hgraph::runtime`, `hgraph::wiring`) and the SDK's fmt:
`hgraph::core` would bring hgraph's standard library, which no generated
code uses. Its headers take hgraph's front end for generated code,
`<hgraph/types/generated.h>` (static nodes, `wire<Node>` with complete
positional arguments, compiled children and their error capture).
The test `hglrt_takes_no_stdlib` fails where a public header brings in
`graph_wiring.h`. It fails as well where one brings in
Abseil, or where the library exports a name of Abseil's: an adaptor that has an
Abseil of its own shares nothing with the library's.

Implementation units that wire scalar stop readers include
`<hgraph/types/graph_wiring.h>` to resolve the private key, dictionary
and designation inputs from the map's actual ports (MAP-7, TIME-5).
Each new mapped reader gets a private scalar identifier after call lookup.
This keeps the SDK from sharing a reader between fixed positions on the
same wiring when their input ports coincide (FN-3).
Only implementation units that instantiate `capture` include
`<hgraph/types/subgraph_wiring.h>`. The library adds both hosts of a part itself
(`capture_host_node`), as the selector they read must add no rank (TIME-2).
The first one starts its child with the parent and lets teardown failures
escape before the next parent node runs (CRUN-1, ERR-8, ERR-17).

| Header (`include/hglrt/`) | Holds | Rules |
| --- | --- | --- |
| `hglrt.h` | The common header generated code includes. Units that define tests also include `testing.h` | |
| `bytes.h` | `bytes`: octets in one block or several, which copies share and the last reader gives back; equal, ordered and hashed by the octets alone, and stored as hgraph's `Bytes` is; `+`, `+=` (`append`), which writes on in a last block that is the value's own and takes each full one from the run's pool (`run_pools.h`), `slice`, `each_block`, `octet`, one of them by its position, `one_block`, `is_contiguous`, `in_one_block`, `text`; `constant_value`, which evaluates a constant's expression and puts each `bytes` of the value into one block. Abseil's `Cord` is behind it, in `src/bytes.cpp` alone (#2823, #2824, #2825) | TYPE-1, TYPE-24, OPS-2 |
| `buffer_pool.h` | `BufferPool`, a value whose copies are one pool: `take`, on any thread, gives an `open_buffer`, which `close` makes a `bytes` of with no copy; `used_bytes`, `kept_bytes`; `pool_settings`, its buffer size, its two marks and how much it takes from the system at once; `fn_make_buffer_pool`. The memory, in `src/buffer_pool.cpp`: up to the low mark kept, up to the high one kept once used, above it mapped in pieces of 1 MiB, each given back as its last buffer returns. A piece that the system does not take back is emptied, counted and used again (#2825) | TIME-13, TYPE-24, core's CAP-9 |
| `run_pools.h` | `run_pools`, the pools of the run that a thread makes and evaluates: `own`, and `constant`, one for each constant that is a pool; `given_pool`, what an option of the type `BufferPool?` gives. `testing::run` opens it (#2825) | TIME-13 |
| `values.h` | HGL's scalars as hgraph's types (`i64`, `f64`, `bool`, `str`, `date`, `time`, `datetime`, `duration`, `civil_datetime`, `zoned_datetime`, `tenor`); `list<T>`, a `std::vector<T>` with a hash, registered with hgraph as an atomic; `delta_t<T>`, a scalar's, a nullable's (`nullable_delta`), a tuple's and a list's delta (`list_delta`, of the list and a position's delta); an enum's names, `EnumNames`, which the enum gives through `hgl_enum` (found by argument-dependent lookup) and by which the library names it, prints its members (`Side.buy`) and registers it with hgraph as an atomic; `hash_of`, the single hash chain over every value and key form; `value_form<T>`, the name, text and hash of a type another header declares (collections.h's sets, dictionaries and structs, failure.h's errors and results, any.h's `any`) | TYPE-1, TYPE-2, TYPE-4, TYPE-7, TYPE-8, TYPE-16 |
| `tolerance.h` | The `abs` and `rel` of a comparison of traces, and the first two numbers too far apart. `close_to` in `any.h` compares two values with it, at any depth | TST-4, NUM-4, NUM-5 |
| `any.h` | Boxed `any` (`hglrt::any`) with exact contained HGL type, deep-copy ownership, empty vs populated box distinction, equality across contained types false, failing missing equality/hash capabilities, and `f64`-in-`any` detection (`key.unstable`) | TYPE-1, TYPE-8, TYPE-14 |
| `failure.h` | `error` (the SDK error fields plus private source locations), `result<T>` (`std::expected`); `Failure`, hgraph's `ExecutionFailure` with the place it was raised at; `fail`, `fail_uncoded`, `raise`; the catalogued codes it raises; the name, hash and text of an `error` and of a `result` (`value_form`) | ERR-1, ERR-2, ERR-4, ERR-5, ERR-8 |
| `calls.h` | Per-graph call lookup, boundary identities and fresh SDK wiring | FN-3, FN-9 |
| `composing.h` | `ComposedGraph`, the first statement of each graph's `compose`: it counts the graphs wired one inside another and fails with `graph.depth_limit` past `graph_depth_limit`, 512, or where half of the thread's stack is used; `compose` then calls the graph's body, `body_`, a function never inlined, so that the check is made before a large body takes its frame; `check_graph_body`, the body's first statement, checks the stack again with that frame taken, in a graph wired inside another, without counting it again; a stack the platform does not tell the size of is taken as 1 MiB from the thread's first graph | FN-3, RUN-4 |
| `rounds.h` | `Round`, from which a call of a dispatch on a round takes its branches: `into` opens a table for a call that leads in, `on` is the table of the layout being wired, `branch` a branch that hgraph makes as it is chosen, from the table, and `lay_out` wires each layout once, one after another, before the run. Past the bound it fails with `graph.instance_limit`. A layout counts graph calls afresh (`CountedAfresh`, composing.h) and stands in no selection around the call (`WiredApart`, continuation.h). `lay_out` tells the graphs around which clients of services the layouts hold, also where a branch is wired again, and `reads` has a captured part around a call on the round watch the feeds that the layouts it can choose turn out to read. `signal_source` gives a `signal` over separate connections one source | GEN-39g, GEN-42, SVC-13, ERR-8, TYPE-12 |
| `boundary.h` | `compile_shaped_child<G>`, a child graph compiled by hgraph for the shape of each connection it is given, with those connections: a structural one crosses position by position, and a result with no source is a connection that never ticks; `branch_inputs` and `compile_branch`, the same for the branches of a selection, which keep hgraph's one input for each connection where every one has a single output; `whole_input`, an input a map gives whole, whose parts its child can read where separate connections make it | CTRL-2, EXPR-2, EXPR-7, EXPR-9, EXPR-15, MAP-2, TIME-9 |
| `capture.h` | `capture<G>` and `capture_with_restart<G>` retain results outside two hosts, of the first part and of the switch between later ones, with a per-instance selector that adds no rank (`src/capture.cpp`), around hgraph's `compiled::try_except_` of the graph the compiler writes for a captured call, compiled with `compile_shaped_child<G>` (boundary.h) and canonical errors, including when the child returns a dictionary key set; `captured_value`, `captured_error`; a `result` registered with hgraph as an atomic | ERR-2, ERR-4, ERR-7, ERR-8, TIME-2 |
| `checked.h` | Reads checked when they run: `unset_read`, `item` (a reference into a list that outlives the read, the element itself of one that ends with its statement); `detail::position_in`, the position an index has in what has so many elements, below zero from the end | TIME-1, ERR-14, EXPR-3 |
| `scalar.h` | Core's natives of numbers and the ordered types: checked `i64` arithmetic, `f64` and mixed arithmetic, `sqrt` of `f64` (`sqrt_f64`), every division of numbers under each zero policy, exact numeric equality with tolerances, order and `compare_`, the Boolean forms; core's `ZeroPolicy` and `CmpResult` | NUM-1 to NUM-12, NUM-14, OPS-2, OPS-3, OPS-5 |
| `temporal.h` | Core's natives of durations and instants: a duration's arithmetic, rounded and checked; a `datetime`, `civil_datetime`, `date` or `zoned_datetime` moved by a duration, and the duration between two; `date + time`; zoned equality; a zone's literals, checked against the provider's catalogue and a `zoned_datetime`'s offset against its zone, or found from it where none is written; the date and clock properties, `year_of` to `microsecond_of` | OPS-1, OPS-2, OPS-10, NUM-12, LEX-12, ERR-10, TYPE-2, IDX-8 |
| `text.h` | Core's natives of `str`, concatenation and repetition, and of `bytes`, concatenation and `contiguous`; an element of either, `getitem__str_i64` and `getitem__bytes_i64` | EXPR-7, OPS-1, OPS-16 |
| `value_text.h` | HGL value text for failures, application publications and traces. `value_form<T>` supplies text for additional types. | TYPE-5, TYPE-7, TYPE-16, CRUN-8, TST-5 |
| `output.h` | `write` and `Stream`, with ordinary stream buffering and an explicit flush | OUT-1, OUT-2 |
| `formatting.h` | Core's value formatter and native collection text. Only units that use them include the header. Emission reads the places, arguments and selected conversions from the lowered `Format` plan. Generated code supplies typed arguments, compiled fmt specifiers and checked chrono directives. | FMT-1 to FMT-5, FMT-7, FMT-9 |
| `conversions.h` | Every `convert` of core's: those that cannot fail, and those that can under `invalid`; `fn_int_in_bytes` and `fn_bytes_of_int` for `i64` and `bytes`; core's `Rounding`, `ByteOrder` and `InvalidPolicy` | OPS-4, OPS-6 to OPS-8 |
| `described.h` | `description`, the constant data that a generic native function of a provider is given for each type: its `kind`, its text, fields, parts and members | NATIVE-7, TYPE-4, TYPE-7, TYPE-9 |
| `tenors.h` | Core's natives of `tenor`, which is hgraph's `Tenor` (counts and form alone): its arithmetic, order and text, and the parts core's calendar candidates use, `business_days`, `moved`, `weekend`, `same_month` | TYPE-17, TEN-1 to TEN-9 |
| `lists.h` | `append`, `extend` | LIST-1 to LIST-3 |
| `slices.h` | The natives for core's `slice` (hgl_core#835): `fn_slice_str`, `fn_slice_bytes`, which shares its blocks, and `fn_slice_walk`, the first position and the count of a list's slice, from which core's loop makes it; core's `ClosedEnds` | EXPR-35 |
| `collection_operations.h` | `len` of a list (growing or fixed-size), a set, a dictionary, a `str` (UTF-8 code points) and a `bytes` (octets); `has` of a dictionary and of a set; `remove` of a dictionary key and of a set member | COLL-1 to COLL-5 |
| `key_parts.h` | `keyed<T, By>`, a key that goes by parts of its value: the value whole, equal and hashed by what `key_by` names; `plain_keys`, a collection as a loop binds it | TYPE-25 |
| `key_sets.h` | Keys of a dictionary value, hgraph's temporal dictionary-membership projection, the difference of two sets as values and as connections, and lifecycle key joins for split dictionaries, with the value that the first split holds of a key with parts | SET-1, SET-3, MAP-5, ERR-7, TYPE-25 |
| `key_forwards.h` | The nodes that copy a dictionary, or what holds one, to a result of a child graph's own and pass its keys on; `map_rows_split`, a map's split of a dictionary whose values hold dictionaries | SET-1, FN-9, MAP-2, MAP-8, MAP-10 |
| `key_ticks.h` | `KeyTicks`, a connection that ticks as the keys of a dictionary in another change, at any depth, which a key with no value does with no other tick | SET-1 |
| `made.h` | A connection made of connections: `made` of a struct or a tuple, `as_nullable`, which pairs the port of a struct, tuple or collection with a null mark that is never valid, `replaced_element` of a fixed list, `made_list`, `unsized_list`, a fixed list as the growing one a parameter declares, `made_dictionary`; `left_out`, a default's constant or, where it is null, a connection that is never valid | TYPE-5, TYPE-10, TYPE-14, UNIT-8, EXPR-8, EXPR-9, EXPR-15, EXPR-17 |
| `given_children.h` | `Around`, a connection of the graph around the child of a map, `given_member`, the child's entry of it with the struct that every entry has, and `given_whole`, an argument given whole or captured | TIME-9a.1, CTRL-7 |
| `ordered_reduce.h` | An ordered growing-list fold built from a required seed, a compiled combiner and a member-validity guard. One over a `Shape` or a `Shape?` wires its step until the struct of the accumulator is settled (TIME-9a.1) | RED-2, RED-5 |
| `collections.h` | `set<K>`, `dict<K, V>`; `key_hash`, alike for keys that are `==` through `hash_of`; `entry_at`, `entry`, core's `get`; `set_delta`, `dict_delta`, a list's delta's properties as HGL's; `fields<S>`, `held_value`, `held_as`, `shared_held`, `parents<S>`, `inherits`; `enum_member`; the name, hash and text of sets, dictionaries, their deltas and structs (`value_form`) | TYPE-3, TYPE-5, TYPE-7, TYPE-8, TYPE-14, TYPE-16, EXPR-3, ERR-6, OPS-2 |
| `nullable_collections.h` | A trace writer of a nullable list, set or dictionary, which keeps the collection between cells and resets it on null | TYPE-9, TYPE-14, TST-9 |
| `nullables.h` | A nullable scalar's temporal form, `TS<Optional<T>>`: its payload read checked, `nullable_payload`; a `std::optional<T>` registered with hgraph as an atomic, the form of an atomic of a nullable composite, read and published whole; a graph's null test and comparison | TYPE-14, TYPE-15, TIME-1, TIME-7 |
| `structs.h` | A struct's (`NativeTSB`, `NominalTSB`), a tuple's (`UnNamedTSB`) and an atomic struct's temporal forms: `child`, `field_port`, their `endpoint_read` (delta, with what it removed, `all_valid` one level deep with an optional child aside, the value held), `atomic_field`, a trace's cell of a struct published as its change from what each field held (`testing::detail::Publisher`, tracking a field only when its delta matches `delta_t<member_t<I>>`, leaving fields whose HGL delta differs from both their held C++ member and `delta_t<member_t<I>>`—such as `rolling_window` fields—verbatim on delta cells and failing loudly on whole cells), an atomic struct's whole (`whole_publication`), and `value_form<atomic_trace<S>>`; a struct and a tuple as a part of another form, read whole and published (`whole`, `publisher`), and each part of one through its own form; `list_value`, the value schema a struct's nominal bundle holds a list field as; `atomic_trace<S>`, what a trace of an atomic struct is of, whose cell, the whole struct, is its delta, and its recording compared with a trace of the struct's whole values (`difference`); `whole_parts`, the node that makes one endpoint of a connection's parts, once each has a value | TYPE-9, TYPE-16, TIME-1, TIME-7, TIME-9, EXPR-7, TST-9 |
| `keyed.h` | The temporal form of a set and of a dictionary, hgraph's `TSS` and `TSD`: `map_members`, the dictionary of its members that a set split by a map reads as; `map_keyed_split`, a map's split of a dictionary whose values hold keys that go by parts; `keyed_form`, an HGL value of a form to and from hgraph's; `endpoint_read` of each, its delta as `set_delta` or `dict_delta` and a dictionary's `all_valid`; `whole`, a whole read checked when it runs; `keyed_child`, `keyed_entry_valid` and the like, an entry of a dictionary as an endpoint whether or not it is held; `readable_input`, a set or dictionary input checked as a whole read is, which `len_input`, `has_input`, `in_input` and `keys_input` ask without a copy; `publisher`, of a whole value through hgraph's `apply_current_value` and of a delta through its `apply_delta`, or of each entry through its form's `publisher` where the entry is a struct, a tuple or a list (`published_by_parts`), as hgraph's delta of a list does not hold all that HGL's says (TYPE-16); `fn_invalidate` of each; a trace's whole cell of each published as its change (`testing::detail::Publisher`) | TYPE-9, TYPE-16, TIME-1, TIME-7, TIME-9, EXPR-7, END-1 to END-4, END-6, TST-9 |
| `part_writes.h` | `PartsEvaluation` holds the writes of a struct, a tuple, a list or a nullable with parts until the handlers finish, and gives hgraph each part once, and the length of a list that grows; `KeyedWrites` of a window, its last arrival; `StagedPart`, which the handlers write and read as `out` or a part of it; `KeyedWrites` of a form with parts, which a dictionary's entry keeps too; `can_stage`, which forms an evaluation can hold ([design](../design/delta-builder.md)) | TIME-7, END-3 to END-5, END-11, ERR-8 |
| `endpoints.h` | `WholeEvaluation` holds a scalar, nullable or atomic struct output until handlers finish. It shares `run_and_commit` with `KeyedEvaluation` so completed writes survive a failure (ERR-8). Core's nine operations on an endpoint, each a template over the hgraph view it is given; `delta_value` plain and where a `result` is taken (`fn_delta_value_checked`); `endpoint_read`, through which a temporal form says how its delta is read, a scalar's and a nullable scalar's written; and `checked_whole` and `publish`, using each schema's `schema_value`, `whole` and `publisher` specializations; `invalidate_part`, of a part of a result; `Invalidation`, an evaluation's marks of what it invalidated of its result, which fails a later write that gives that a value, by `gives_value`, true but where a form's header says when its delta gives none | TIME-9, END-1 to END-11, ERR-14, TYPE-9, TIME-1, TIME-7 |
| `capabilities.h` | `Logger`, `Clock`, `Scheduler`, `Alarm`, `GlobalState`, each made from its hook's hgraph view, a member function for each property; `log_message`, `schedule` four ways, `un_schedule`, `reset`, the store's `get`, `has`, `put` of every ordinary value; `run_store`, the store of the run whose graph is wired; core's `LogLevel` | CAP-1 to CAP-6, TIME-8 |
| `windows.h` | `borrow_window` gives each eligible list parameter an immutable `window_samples<V>` view for the call (FN-12). Iteration, comprehensions and indexing use logical positions in the live window. Length reads only its size. Value lowering tracks immutable aliases and records forwarded arguments by call and parameter in the body and guards (`Function::list_calls`). The emitter checks the chain and plans overloads for the combinations of borrowed parameters used. If a call would require more than 64 overloads across the chain, it uses owned lists and requests no overloads. This bounds code growth when recursive calls rotate and replace arguments. A helper can borrow the samples on entry and return an owned list. The conversion copies the samples when the selected result needs them (FN-7, TYPE-11). A window, hgraph's `TSW` and `TSWDuration`: `endpoint_read` of one (its delta the value that arrived, none at an exit alone; `all_valid` at its minimum); `WindowArrival`, what an evaluation writes of its window result, held and pushed once (END-5, TYPE-11), or discarded with the samples and their times on `invalidate(out)`, after which no arrival is held (END-4); `publisher`; `whole`, which requires the minimum before reading the values held (`tests/hgraph_window_read.cpp` shows it on hgraph alone); `fn_removed_value_checked`, none for a reader that samples the window in the cycle | TYPE-11, END-3, END-9, ERR-14 |
| `admitted.h` | `fn_admitted`, whether an input holds what a lifted call reads, as a node's `expect` line reads it: valid, `all_valid` where it is a struct, a tuple, a fixed list or a window, and no child, however deep, one of those that is valid and not all valid. A position of an unsized list that holds no value does not hold it back; the line reads it as TIME-1's table has it, NaN for an `f64`, null for a `T?`, and a failed read, `value.unset_read`, for any other | FN-11, FN-12, FN-20, LIFT-11 |
| `continuation.h` | `SharedContinuation` and `Continuation`, by which wiring makes each call of a returning selection's branches, and of what follows them, once and in the order written, though it wires a branch twice and copies what follows; `Recomposition`, the same of the step of a fold that is wired again; `provided`, a provider's function or property as such a call; `module_constant`, the value of a constant that is no literal, whose calls at its first read are no copy's | FN-3, CTRL-5, UNIT-13, DBG-2, FMT-9, NATIVE-6, NATIVE-7 |
| `control.h` | What a branch of an `if` or a `switch` over a connection wires where the language gives it nothing: `never`, a connection that never ticks, the branch of no `else`; `unmatched`, the branch of no `default`, which fails with `switch.unmatched` and the selector's value as it is selected; `selected_child_result`, a forwarding node that gives a child's result a terminal of its own; `selected_result`, `selected_results` and `branch_result`, the held result a reader outside gets once as a branch is selected, and a part of an inner one a branch gives (`src/control.cpp`) | CTRL-3, CTRL-6, CTRL-13, EXPR-7, FN-9 |
| `service_ids.h` | `requestor_id` and `request_id`, with their name, hash, text and `convert<str>`: types that any declaration may name, so `hglrt.h` includes this header | CSVC-6, CSVC-14, CSVC-23 |
| `services.h` | The services an adaptor of HGL serves (#1999), on ordinary nodes and without hgraph's service runtime: `services::Composing`, the run's set of instances; `open_feed`, `open_subscribe`, `open_request`, `open_publish`, told what crosses a feedback; `serve_feed`, `serve_subscribe`, `serve_request`; a call, `feed`, `subscribe`, `request`, `publish`, and `Feed`, `Subscribe`, `Request`, `Publish`, the same as what generated code calls a graph with; `holds`, which names the outermost child that holds a client, `holding`, which does so for the child that gives a port, and `Sink` with `holding_sink`, for a child with no result; `close`, which ranks an instance's nodes against its clients. A client in a child shares the run's object of the instance and gives the child no input or result. Only units that use a service include the header | SVC-3 to SVC-9, SVC-22 to SVC-24, SVC-50 to SVC-53, SVC-55, CSVC-5 to CSVC-7, CSVC-14 to CSVC-17, CSVC-23 to CSVC-27, CSVC-29, CSVC-32, CSVC-35, CSVC-36, CSVC-43 to CSVC-47 |
| `service_channels.h` | The channels an adaptor of HGL serves, on ordinary nodes: `open_channel`, `serve_channel` and `set_status` for the end that serves, and `Channel`, which `channel_calls.h` calls, for the end that calls. Under `conflate` an instance holds the arrivals of the earlier cycles as one and that of this cycle beside it, as `receives` says the form of each call before the run. Of a scalar or an atomic the one is the last. The deltas of a structured result merge as they arrive (`Merging`, `arrivals.h`), so what is held grows with the parts they name and not with their number, but for a delta that merges with no other | SVC-12 to SVC-19, SVC-25, SVC-32 to SVC-36, SVC-40, SVC-47, SVC-49 |
| `list_endpoints.h` | The temporal form of a list: what it holds whole (`schema_value`), how it is read whole (`whole`), published (`publisher`, `publish`), and read as its delta and its `all_valid` (`endpoint_read`), each element through its own form's; a child of one (`Child`, `child`) and the port of an element (`element_port` through `hgraph::tsl_element`). A tuple's form is `structs.h`'s. A native fixed `TSL` of size zero has no child to tick it. Its publisher marks an empty delta when the list is invalid, and clears a position that a growing list drops and gives again in one cycle (`resized`). Bundle fields keep the same extent in `list_value<E, N>`. Growing lists and duration windows use `list_value<E>` | TYPE-9, TYPE-10, TYPE-16, TIME-1, TIME-7, TIME-9, END-3, END-7, END-8, ERR-14, TST-5 |
| `sources.h` | `constant`, a node that publishes a value once at the start, shared by type and complete value within a graph; `resume`, which drives a source's body under the timing of `yield` | FN-3, SOURCE-1 to SOURCE-4 |
| `references.h` | `ReferenceEvaluation` holds the designations of a `ref` result until the handlers finish, and gives hgraph the last one or the clear once ([design](../design/delta-builder.md)); `publish_designation`, a designation given where it is no repeat; `FollowedInput`, the input a node follows and whether a handler wrote in this evaluation; `after_eval`, the refresh of the designation a node follows where none did, also where a handler fails; `designation`, what a `REF` input designates now, or the empty reference: what a `ref` result is given; `designated`, a connection as a `REF` input is given it, one made of separate connections as a reference present from the start; `designated_position`, an index of a fixed list a `ref` result designates, checked, and `designation_of`, the position it names; `select_entry`, a dictionary's entry a key selects in a graph, designated, a key with parts read whole and selecting none until each has a value; `publish_element`, a position of a growing list, designated, and `select_element`, the child of a growing list an index names, counted from the current end where it is below zero, designated, for a graph and for a `ref` result; `SelectedEntry` and `SelectedElement`, the nodes that make these two selections in a graph, whose names tell a capture that they designate an element of their first input; `ReferenceChild`, a child of a reference, whose endpoint operations observe the reference | FN-16, TIME-7, TIME-10, END-4, END-5, END-10, ERR-8, EXPR-3, EXPR-7, EXPR-9, EXPR-15 |
| `timing.h` | `ticked`, whether an input published or lost its value in the evaluation, by which a node with a timer tells its wakes apart; `Lent` and `Lending`, a capability lent to a source's body for one resumption | TIME-3, TIME-9, SOURCE-1, TIME-8 |
| `generator.h` | `generator<T>`, the coroutine type of a source's body: `std::generator<T>`'s shape for a value type (a move-only view whose input iterator resumes the body to its next `co_yield`, and throws again what it lets out), which not every standard library has | SOURCE-1 |
| `host.h` | What the entry unit of a test executable needs, and no hgraph header: registration and `main`, which holds a test to its time limit | TST-14, TST-15, TST-17 |
| `traces.h` | Traces, dense and timed, of scalars, nullables, tuples and lists, each cell whole or a delta, a whole one published as its change from what the cells before it left, each position of a list or a tuple followed at any depth (`detail::Publisher`), a list of lists among them; their comparison and where two first differ; replay items and what a `const fn` is given | TST-4 to TST-7, TST-9, TST-16, CEVAL-2 |
| `run.h` | Execution shared by applications and test evals: run bounds, simulation or real time, access to a stopped run and its recorded output, and `stop_run` for native providers | RUN-4, CRUN-1 to CRUN-8, CEVAL-1 to CEVAL-6 |
| `testing.h` | Test body support: `check`, `raises`, trace assertions, and evals with their recorded and held values | TST-2 to TST-11, TST-17, CEVAL-1 to CEVAL-6 |
| `record.h` | The record of a test's runs ([runner.md](runner.md#the-record-of-a-run)): `RunRecord`, the lines of one run, which `evaluate` and `run` give, and `record_cells`, each publication as `published_text` writes it | TST-5, CEVAL-4 |
| `connector.h` | What a native adaptor's author includes, and no hgraph header: `link`, with which any adaptor sets its status or ends itself; `connector<D>`, a link that also takes offers of the delta `D`; `token`, what may come with an offer and is let go once the program is done with it; `channel_status`, which generated code names for core's, so `hglrt.h` includes this header | CSVC-2, CSVC-9, CSVC-13, CSVC-40 |
| `channels.h` | A channel that a native adaptor serves, for generated code: `Channel<P>`, one instance with its queue, its settings, its last-sent value and the life of the provider's class `P`; `Adaptors`, those of a run, whose observer gives the wake, the mark of a cycle and its end; and what a call wires, `take`, `live`, `give`, `status`, `status_error`, `reset`. The state is the instance's, under its lock, and no node's. `Channel<P, Sent, R>` has the form R of a result type whose delta is a type of its own, and `Channel<P>` takes a delta to be its value: `take` does not compile where the two do not agree. `hglrt.h` does not include it: a unit with a channel does | CSVC-1 to CSVC-4, CSVC-9 to CSVC-11, CSVC-13, CSVC-18 to CSVC-20, CSVC-22, CSVC-30, CSVC-31, CSVC-33, CSVC-34, CSVC-39, CSVC-40, CSVC-42 |
| `arrivals.h` | What waits on a native adaptor's channel, as deltas of the form of its result: `Arrivals`, for the plain call and `burst`, where one joins the last (`Collapsing`); and `Conflated`, for `conflate`, the one arrival and what is held beside a cycle's candidate, each as the deltas to publish in order (`Merging`), which `publish_net` settles into one net change, of a set or a dictionary of the forms `KeyedEvaluation` models. Each holds the tokens of its offers, and hands over those that are due (`give_up`) for the instance to let go. It has no lock, bound or thread, which are the instance's (`channels.h`) | CSVC-2, CSVC-3, CSVC-11, CSVC-20, END-5, TYPE-16e, TYPE-16f |
| `channel_calls.h` | A call of a channel as generated code writes it, by the name of its instance: `serve`, which has a provider serve one and converts what crosses (`member`, `within`, and `change` for a delta); `receives`, the form of a call, and `CallSites`, those of several of which one is composed; `Call`, the call itself. An adaptor's graph knows the instance by the forms of what it sends and receives, `End<R, S>`, and not by its provider. Where an adaptor of HGL serves the instance, each is that of `service_channels.h`. Only units with a channel include it | SVC-12 to SVC-17, SVC-25, SVC-40, SVC-47, NATIVE-7 |
| `application.h` | The run of an application: `Store`, what it sets before its run statement; `run<T>`, the shared execution of its entry on a graph given that store, and its output as text, each publication's instant and value | UNIT-14, RUN-1 to RUN-4, CRUN-1 to CRUN-8 |
| `application_host.h` | What an application's entry unit needs, and no hgraph header: `main`, which runs the run statement once, writes what became of it to a results file, and stops a run when its host asks: down standard input, or by an interrupt | RUN-3, CRUN-6 |

A native is a function named as the emitter names the candidate
(`hgl_hgraph`, `names::provider`): the operator's name and the type
of each parameter, `add__i64_i64`. Both the name and the native call put
ordinary parameters before configuration. Argument evaluation follows
the written order (EXPR-13). One with a generic type parameter is a
template the generated code instances, `lt__T_T<i64>`; one with a generic
value parameter takes it as a template argument,
`div__f64_f64<ZeroPolicy::ieee>`, and so do the candidates that differ in
it alone and in what they give. The candidates of `convert` that take one
type and give different ones share a name, `convert_i64`, which is a
template whose first argument is the type converted to,
`convert_i64<f64>`, the `T` of `convert<T>(value)`; one that can fail
takes `invalid` after it, `convert_str<i64, InvalidPolicy::fail>`. Core's
enums that the natives take or give (`ZeroPolicy`, `CmpResult`,
`Rounding`, `ByteOrder`, `InvalidPolicy`, `LogLevel`, `ClosedEnds`) are the library's, their members
in core's order. One that can fail takes the place it is called from, a defaulted
`std::source_location`, which its failure carries: the HGL file and line
where the generated code sets them with `#line`, which `describe` says;
a place in the library itself or in a test's body, which the test host
names by its statement, is no place of the program's and is not said.
The run's store holds a bundled struct whose schema and fields hgraph
packs whole as its own nominal bundle `hgraph::Value` (hgraph#1834), a
non-empty tuple or fixed list of such structs, scalars hgraph names, enums
and such tuples and fixed lists as hgraph's native value (hgraph#2000; an
unsized list or nullable part excludes it), and every other ordinary value in the library's own
`detail::Stored<V>`, which hgraph keeps whole as an atomic, one for each
type. hgraph maps only standard C++ containers to its native kinds; the
library's sets, dictionaries and lists are its own. hgraph keeps that place
for a failure of `start` or `stop`, which it nests; one of an evaluation
it throws again as a new `ExecutionFailure`, which has none. A zoned
datetime moved by a duration takes its zone's offset from hgraph's
time-zone provider for the process, as hgraph's own codecs do: a value
function is given no run's store, which a provider of the run's would be
in.

An endpoint operation is given the view the hook has, `In<"price",
TS<i64>>`, `Out<TS<i64>>` or a child of one, and is named as an exported
native is, `fn_valid`. A capability is made at the top of the hook that
injects it, once, from the view hgraph gives that hook:
`hglrt::Scheduler scheduler{view, hglrt::Hook::evaluation}`. hgraph's
`NodeScheduler` has a wake it delivers due and no longer pending in the
evaluation it brings about, so that what is pending is what is still to
come and `is_scheduled_now` stays true after `un_schedule` or `reset`
(CAP-4); a tag goes to hgraph as it is, the empty one included
(hgraph#2001). hgraph withdraws a
cancelled wake from the node's schedule (hgraph#2083), and an evaluation
with no wake due and no input modified runs no handler. The alarm keeps its one wake, the earliest asked
for (CAP-5), under a tag of its own in the same `NodeScheduler`, which
arms the node for it again after an evaluation at an input's tick before
it is due; the alarm made in an evaluation takes the wake due then.

An enum is named by `hgl_enum`, found by argument-dependent lookup, which
each of core's enums the library declares has, and which the compiler
writes for each enum of a program, in the enum's namespace and right
after it: `constexpr ::hglrt::EnumNames<Side, 2> hgl_enum(Side) noexcept
{ return {"demo.trade::Side", {{Side::buy, "buy"}, {Side::sell, "sell"}}};
}`, the type's name qualified with its module's path, and each member
with its HGL name. It is all an enum needs: its HGL name, its text
(`Side.buy`) and its hgraph schema come from it.

A list is `hglrt::list<T>` and not a bare `std::vector<T>` because hgraph
hashes a value it holds as configuration, a source's items, through
`std::hash`, which no program may give a `std::vector`.

An executable of a module's tests calls `hglrt::testing::main` from its
own `main`: `EXECUTABLE RESULTS TEST...` runs the tests named, in order, and
writes RESULTS (`start N`, `passed N`, `failed N LINE TEXT`, `unloaded N
TEXT`), which the build driver reads (`crates/hgl_driver/src/results.rs`).
`LINE` is the line of the
last statement the test marked with `statement()`. A test held to a time
limit (TST-17) is named `NAME@MICROSECONDS`: it runs on a thread of its
own, and at its limit its runs are asked to stop, as a host stops a run in
real time, and it has failed; one that has not ended five seconds later
ends the process, with the status 3.

Each test entry includes only `host.h`. The compiler writes a string
literal for each test identity (TST-15). The host copies that name into
its registry. Taking the literal as `const char*` keeps `<string_view>`
out of every entry, which compiles without a precompiled header.
`tests/host_entry.cpp` builds with `-nostdinc++` to check this.

For #4745, compiling the 22 files in
`crates/hgl_hgraph/tests/goldens/*/tests/*.cpp` on Linux took the following
processor seconds (median of three serial passes, user plus system) and
peak KiB (largest compiler process across the passes). Each pass rebuilt
all objects with C++23, `-O0 -ffunction-sections -fdata-sections -MD`.
The host was busy. These figures cover entry compilation alone.

| Compiler | With `<string_view>`, s | Without, s | Peak KiB before | Peak KiB after |
| --- | ---: | ---: | ---: | ---: |
| GCC 15.2 | 2.381 | 0.418 | 45,644 | 20,004 |
| GCC 15.2 with `-g1` | 2.254 | 0.429 | 46,652 | 19,948 |
| Clang 21.1 | 3.488 | 0.583 | 64,428 | 48,984 |

One serial GCC pass over the 169 test entries emitted for the 17
`fixtures::` directories in `gate.txt` took 24.26 CPU seconds before
and 5.54 after. All 582 emitted C++ sources had distinct text, even
after discounting include lines and quoted HGL filenames. This sample
measures neither object reuse across the rest of the gate nor total
gate time.

Built with CMake, once for each SDK. A build is given:

| Variable | Is |
| --- | --- |
| `HGL_HGRAPH_SDK` | The SDK's install prefix (cache variable or environment) |
| `HGL_HGRAPH_DEPS` | The dependency prefix (cache variable or environment) |
| `BUILD_TESTING` | The unit tests (default on) |
| `HGLRT_SANITIZE` | The library and its tests under the address and undefined-behaviour sanitizers, which what links it inherits (default off) |

and gives `libhglrt.so` (`libhglrt.dylib` on macOS), which `hgl` installs with its headers
and links. It exports no CMake package (#3732).

The CTest label `integration` marks what joins units in a run of the graph, much
of it in real time (`hglrt_integration_tests`), apart from the unit tests. It
marks `output_flush` too, a process for each stream that `write` flushes
(OUT-2).

On a pull request, `runtime-changed` (`macos-runtime-changed` on macOS) builds
the library with the files `runtime/hgraph/tests/*_tests.cpp` that the change
adds or edits. `runtime-changed-test` (`macos-runtime-changed-test`) runs their
cases, during the temporary pause only on a manual start. CMake takes the files as `HGLRT_TEST_FILES` and refuses one that no
test program has. Without a base to compare with, or where the change only
removes such files, every test is built and run. A landing group builds and runs
none. A change to the library or to a test header alone is first built and
tested on main.

The unit tests use [doctest](https://github.com/doctest/doctest): hgraph's own use
Catch2, which its SDK does not install, and doctest is the smallest
established framework, one header. An installed doctest is used, or its
release is fetched. The library's own C++ is built with `-Wall -Wextra
-Werror`, and laid out by `runtime/hgraph/.clang-format`.

### The SDK

`scripts/provision-hgraph-sdk.sh TAG DIR` builds hgraph's shared C++ SDK
at the tag `TAG`, 0.9.12 or later, and installs it into `DIR`, as hgraph's
CI builds its runtime without Arrow: Release, shared libraries,
`HGRAPH_WITH_ARROW=OFF` ([hgraph 1839](https://github.com/hhenson/hgraph/issues/1839)),
which leaves out Frame, Series, the table codecs, the standard library,
Python and the extensions, against the dependency prefix
`HGL_HGRAPH_DEPS`. Arrow's packages are kept from being found, and the
date/tz library is always hgraph's own pinned release, fetched and built
into its runtime library, so that what the SDK is does not turn on what
else a prefix holds. The SDK's libraries are given the prefix's library
directory as their run path. Where the prefix does not exist the script
makes it with micromamba from conda-forge: fmt, spdlog and simdjson, with
CMake and Ninja, at fixed versions, with micromamba given a home directory
of its own, so that nothing outside the prefix and a temporary directory
is written. The compiler is the caller's: GCC 15 or later on Linux, Apple
clang 21 or later on macOS (`clang++`, the default there); the script runs
under macOS's own bash 3.2. A build without network takes the source from
`HGL_HGRAPH_SOURCE` as a tree with no `.git`, whose commit `HGL_HGRAPH_COMMIT`
names (an archive of a tag carries its commit ID), and the date/tz tree from
`HGL_HGRAPH_DATE_SOURCE`, checked against the pinned `DATE_VERSION` and copied
into the build's fetch area, so the SDK's debug paths stay the fetch's.
The staged copy is made writable by `copy_staged_tree` (`scripts/hgraph-dependencies.sh`),
which ends `chmod`'s options before the mode, as macOS's BSD `chmod` reads them;
`scripts/check-staged-copy.sh` checks it against a stand-in for that `chmod`, in CI on Linux and macOS.
`HGL_HGRAPH_BUILD_TYPE=Debug` builds it with
no optimisation and with debug information, as CMake's `Debug` does
(169 MB on Linux with GCC 15.2, built in 26 s with 16 jobs).
For this checkout's own tag (`HGRAPH_TAG`), the script takes only the
locked commit (`HGRAPH_COMMIT`) and its files: an SDK already in `DIR`, a
checkout and a staged commit of the tag at another commit are refused, and
the files it builds, checked out or staged, must give `HGRAPH_SOURCE_TREE`,
so a changed, added or removed file is refused before CMake runs.
Before configuring the runtime, `hgl` checks both pins and `arrow=off`.
It skips that check only for a mismatch accepted by
`HGL_HGRAPH_ALLOW_TAG_MISMATCH`. The standalone CMake project checks
`arrow=off` and each supplied or locally resolved pin
(`HGL_HGRAPH_TAG` and `HGL_HGRAPH_COMMIT`). It finds hgraph's package, fmt, spdlog and simdjson
only in each checked prefix's own `lib/cmake/NAME`: a package directory
cached for another SDK, given, or of
another SDK below the checked one is replaced by it. What is found is
compared, resolved, with those exact directories under the canonical
prefix, so a `lib` that is a symlink to another SDK's refuses. Every
library the runtime's imported targets name, for any build configuration
CMake could take or map one to, whatever its name (NOCONFIG where no
build type is given),
must be a file in the prefix's own `lib`, where a versioned library's link
may lead; and each one the configuration being built resolves to is
checked again as part of every link of the runtime, so a library linked
since to another, even an older one, is refused.
`DIR/hgl-sdk.txt` says the tag, its commit,
`arrow=off`, the compiler and the prefix. A Debug stamp has one
`build-type=Debug` line. A Release stamp omits the field entirely.
The driver, audit, CMake, provisioning and packaging share
`crates/hgl_stamp_and_path/src/sdk_stamp.rs`. The reader accepts LF-separated
lines with an optional final LF and rejects NUL and CR anywhere. Each
requested field must occur once with its value exactly as written.
Standalone CMake and shell builds use `rustc` to build the reader.
Packed tests carry the executable. Installed `hgl` needs no Rust toolchain
for this check.
The SDK is 14 MB (54 MB with Arrow), and
its runtime and wiring libraries need fmt and spdlog alone; it builds in
28 to 33 s with 12 jobs here (77 s with Arrow). On a macOS machine (Apple
Silicon, Apple clang 21) it is 12 MB and builds in 34 s with 12 jobs, 56 s
with the prefix made and hgraph cloned. On macOS conda-forge's fmt,
spdlog and simdjson bring conda-forge's own libc++ into a process beside
the system's, which the SDK and everything built against it link; it
re-exports the system's libc++abi, so exceptions and type information
have one runtime, and an exception thrown in fmt is caught by type
elsewhere.

The Linux C++ job makes the prefix and SDK with the provisioner and
caches both by tag, provisioning inputs and runner image. The macOS job
uses the runner's configured Apple Clang and SDK and keys the cache by
the tag, provisioning inputs, toolchain and workspace path. The cached
SDK retains absolute dependency paths. The macOS job keeps Rust tooling
in the runner's tool cache and builds in the job's
workspace. Both C++ jobs build `runtime/hgraph` and run its unit tests,
and repeat both with sanitizers; the Linux job runs each mode on a
runner of its own, with the SDK tests on one runner and the runtime
library's tests and core's cases on another. The test `hglrt_takes_no_stdlib` fails where the library takes
anything of hgraph's standard library or of Arrow: a header of either that
the public headers bring in at any depth (their include set, preprocessed),
a source that includes one, or a library that `libhglrt`, its tests or
hgraph's runtime and wiring libraries need, read with `readelf` (with
`otool -L` on macOS); an SDK built with Arrow fails it. It runs on GitHub's Ubuntu 26.04 image, whose GCC 15.2 is
Ubuntu's own: nothing is installed for it, it is the compiler a developer
on that release has, and neither a container (which the cache and the
checkout would run inside) nor a compiler in the conda prefix (which adds
its own sysroot and runtime libraries) is needed.
