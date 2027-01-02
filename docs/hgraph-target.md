# The hgraph target

**Status: built, in part.** The compiler's default target writes C++ against
[hgraph](https://github.com/hhenson/hgraph)'s graph, node, type and runtime
layers. A case it does not run yet is listed with its reason
(`crates/hgl_hgraph/ci/unsupported_cases.toml`). A second target,
[hgl-rust](design/hgl-rust/README.md), is experimental. Its runtime in Rust is
`runtime/rust` in this repository, and this target is its reference for
behaviour and for speed.

## Decisions taken

| Decision | By | Consequence |
| --- | --- | --- |
| Transcribe the target to C++ on hgraph's own C++ API | Owner | One unknown at a time: statically typed emission on the engine that works, a new engine afterwards |
| Nothing from either engine's standard library | Owner | Operators are HGL's: core's HGL sources compiled, and core's 155 native declarations written in C++ here. Nothing under hgraph's `include/hgraph/lib/` is used, its test helpers included |
| The integration point is hgraph's graph, node, type and runtime layers, with its structural nodes (`map_`, `switch_`, `reduce`, nested graphs, capture) | Owner | Of hgraph's libraries, generated code needs `libhgraph_runtime` and `libhgraph_wiring` only. It also links `libhglrt` (next row) |
| What hgraph lacks is added to hgraph, from a specified issue | Owner | What generated code calls and hgraph does not have is in `libhglrt`, the runtime library in `runtime/hgraph` ([its headers](architecture/hgraph.md#the-c-runtime-library)): core's natives, HGL's value forms, checked reads and the hosts among them. It is no second engine: the graph, the nodes and the cycle are hgraph's. Where a behaviour differs from the specification, the difference is raised on hgraph, and a workaround here is temporary and names its issue |
| GCC 15 or later on Linux x86-64, with no `manylinux` build; Apple clang 21 or later on macOS arm64; Windows is not supported for now (2026-12-06) | Owner | C++23 and each platform's standard library are assumed: Linux builds with GCC 15 or later and libstdc++, macOS with Apple clang 21 or later and the system's libc++. What one of them lacks is written once in `libhglrt` and used on every platform, not chosen by platform: Apple's libc++ has no `<generator>`, so a source's body is an `hglrt::generator` |

A trial transcription of four programs (scalar, keyed children, a struct with
generic functions and a failure, a stateful `switch`) gave the costs below.

The [release bundles](releases.md) provide hgraph's SDK and the native
dependencies. C++ builds use Apple clang 21 or later on macOS and the
system GCC 15 on Ubuntu 26.04, with CMake and Ninja on `PATH`.

## Pipeline

```text
analysed program
    |  hgl_lower::Lowered::of
    |                     (shared facts: copies, instances, categories, child graphs;
    |                      the driver passes the command's `hgl_lower::Limits`)
Lowered (the program, its instances and readers, and each graph's body)
    |  hgl_hgraph     (takes the `Lowered`; C++ units grouped by HGL source file)
C++ sources
    |  hgl_hgraph_driver (precompiled header, ninja, a fast linker)
one executable for each test module or application
    |  links libhglrt (this repository's C++ runtime library) and hgraph
```

| Part | Where | What it owns |
| --- | --- | --- |
| `hgl_lower` | `crates/hgl_lower` | What a target decides from the language's rules alone: the copy rule, instance collection and canonical names, what blocks a piece, eval wiring, the child-graph analyses, HGL type facts. The analyser records what it works out on the analysed program: whether each expression is a connection (`hir::Expr::category`), which calls are lifted (the call's `lifted`), what is a source (`Module::is_source`) |
| `hgl_hgraph_plan` | `crates/hgl_hgraph_plan` | The analyses that this target alone needs: which connections may flow to a reference input (`references`), and whether a node can write its result more than once in an evaluation (`writes`). It re-exports them from `hgl_lower` |
| `hgl_hgraph` | `crates/hgl_hgraph` | C++ for types, value functions, nodes, graphs, tests and applications, and, for now, decisions that follow from the language's rules alone (below) |
| `libhglrt` | `runtime/hgraph` | Core's native declarations; checked reads and failures; sources and wakes; the test and application host (traces, comparison, outcomes) |
| `hgl_hgraph_driver` | `crates/hgl_hgraph_driver` | Implements the [target interface](architecture/cli.md#target-commands). Makes the `Lowered` with `hgl_lower::Lowered::of` and hands it to the emitter. Finds the SDK, writes the build, compiles what changed, links, runs. A failed build never runs an older executable |

The emitter still makes about 5,500 lines of decisions that follow from
the language's rules alone, which a second target would make again
(#1942, the review's third evidence comment; estimates, at main
`d4335e9f`). By part, with the largest of each:

| Part | Decision lines | The largest decisions |
| --- | --- | --- |
| Nodes | about 2,000 | What a node is: state, start, stop and handlers, active and valid inputs, handler guards and order, where `expect` lines run; timers and wakes; `ref` results; write counts; a window's arrival; a fallible node's results; the store keys a configuration fixes (`emit/nodes.rs`, `scheduling.rs`, `references.rs`, `keyed.rs`, `windows.rs`, `store.rs`) |
| Value code | about 1,600 | A call's argument order, `var` write-back and defaults; statements and expressions held first; `switch` shape; null tests; `==` by parts; a format call's plan (`calls.rs`, `statements.rs`, `expressions.rs`, `equality.rs`, `formatting.rs`) |
| Types | about 700 | A type's delta, a struct that holds itself, ancestors, a field's default (`composites.rs`, `composites/`) |
| Tests and applications | about 450 | An eval's and an application's run: replay, the call, record, defaults, bounds (`tests.rs`, `apps.rs`, `lifecycle.rs`) |
| Graph wiring | none | Lowering gives each graph's body whole (`hgl_lower::body`, #1657) |
| Assembly | about 250 | Not itemised by the review |

#1942's plan moves them into lowering a stage at a time, each changing
no output: `Lowered`, one value the target takes (#1948, with its
printed form, #1949); the Graph IR's step 5 (#1657); a run plan for
evals and applications (#1950). The node description and the
value-code plans wait: the owner deferred them on #1942 (2026-12-19).

## What is written

| HGL | C++ |
| --- | --- |
| Module | A declaration header, a types header where needed, and translation units grouped by source file. Generic instances go with their declarations. A mixed application and test build puts test definitions in separate `test-mod-` units |
| Value function, each concrete instance | A function. `var` parameters are references; a `let` or a parameter is a `const` reference; a copy is made where the copy rule says and nowhere else |
| Scalars | hgraph's `Int`, `Float`, `Bool`, `Str`, `Date`, `Time`, `DateTime`, `TimeDelta`, `CivilDateTime`, `ZonedDateTime`, `ZoneId`, `ZonedTime` and `Tenor`, and `hglrt::bytes`. Tenor literals keep their calendar or business-day form. A `bytes` is one block of memory or several, which its copies share, and is known by its octets alone (TYPE-1) |
| Struct | A generated struct with HGL's equality. As a temporal value, a nominal bundle whose whole value is the struct. A struct that holds itself through a nullable field with a null default (TYPE-6) holds the field's payload indirectly, `hglrt::recursive<T>`, which names the struct without needing it complete, and has no delta or temporal bundle of its own. One that does so through an `atomic<Node?>` or an `atomic<list<Node>>` field has both: the field is one endpoint of the whole value |
| Enum, tuple, optional, list, fixed list, result | `enum class`, `std::tuple`, `std::optional` (`hglrt::recursive` for a recursive struct's payload), `std::vector`, `std::array`, `std::expected` |
| Set, dictionary | `hglrt::set`, `hglrt::dict`: hash containers, as no order of iteration is promised (CTRL-12), equal whatever the order (OPS-2). A key is told apart by `==` of its type. As a temporal value, hgraph's `TSS` and `TSD`, published through hgraph's own whole write and delta write, with TIME-7's ticks and hgraph's ordering |
| Abstract struct | A class that holds any struct that inherits from it, read through a function of each field's name |
| `delta<T>` | As a value: `hglrt::nullable_delta`, a type of its own and no optional, `hglrt::list_delta`, `set_delta`, `dict_delta`, a struct's own delta struct (none for a struct that holds itself, and a struct that holds one is reported at the field as `delta<S>`), a tuple's `hglrt::tuple_delta`. Converting to and from hgraph's delta value is each temporal form's: a struct's and a tuple's are read from and published to hgraph's bundle field by field (`hglrt/structs.h`), a set's and a dictionary's are in `hglrt/keyed.h`, a list's in `hglrt/list_endpoints.h`. A struct's and a tuple's `removed` names each child that held a value before the cycle and lost it in the cycle, as the data of the child's own output says ([the delta builder](design/delta-builder.md)) (TYPE-16i, END-3) |
| Temporal struct, tuple, nullable | A struct is hgraph's `NativeTSB<S>` (an `hgraph::native_bundle<S>` written beside the aggregate) where every field's form is the one hgraph's own mapping of the aggregate gives it: a `TS` of the field's C++ type, or a nested struct's `NativeTSB`. Otherwise it is the explicit `NominalTSB` of each field's own form: where a field is optional, atomic (its `TS<S>` written explicitly), a list, a tuple, a window, a set or a dictionary, or a nested struct that is itself a `NominalTSB`, which so propagates to every struct that holds it (`structs.rs`, `Structs::schema`). A generic struct applied to an atomic struct, and a struct that holds one, is the `NominalTSB` of a `HeldNominalBundle` of its aggregate, since hgraph takes one set of field forms for a bundle's own name. A tuple is an `UnNamedTSB` of its positions, `atomic<S>` is a `TS<S>`, and a nullable is a `TS<Optional<T>>`. A structural field is a child endpoint (EXPR-7). A whole struct can carry lists as `list_value`, tuples as `tuple_value` (hgraph's structural bundle of the positions) and set and dictionary fields as hgraph's `Set` and `Map` value schemas (TYPE-9, `hglrt/structs.h`). |
| Temporal list, fixed list | hgraph's `TSL<S>` and `TSL<S, N>`, including `TSL<S, 0>`. The fixed-zero publisher marks an empty delta on the first write and after invalidation (`hglrt/list_endpoints.h`, TIME-7) |
| Node | A struct with `eval`, `start` and `stop`, in its module's unit, and a wiring function, in its header, that wires it: other units call the wiring function and instantiate none of hgraph's templates of the node. A handler header is the input's declared activity and validity; handlers are tested in source order. State and cache are one generated struct for each node |
| Graph | A struct with static `compose` over `Wiring&` and typed ports, calling the wiring functions of what it wires, and a wiring function as a node has. hgraph interns identical nodes and compares native Float zero signs directly and inside nominal bundles and native tuples and fixed lists. Nodes with opaque configurations that can hold a float use separate wiring (NUM-2) |
| `if`, `switch`, `for` over connections | hgraph's `compiled::switch_` and `compiled::map_` wiring of compiled children (`types/compiled_subgraph.h`), each child a compiled sub-graph with its captures |
| Lifted call | A generated node that calls the instance |
| Source | A node with no input that schedules itself. The body is a C++23 coroutine, an `hglrt::generator` of a time and a payload (`<hglrt/generator.h>`: `std::generator`'s shape, written once for every platform because Apple clang 21's standard library has no `std::generator`), held in the node's state, made in `start` and destroyed in `stop`: `yield` inside loops and branches is written as it reads, with the body's locals in the coroutine's frame. A trial ran one on hgraph: the trace was right, a failure inside the body was the node's failure, and the frame was freed after a finished and after a failed run |
| `ref` parameter and result | hgraph's `REF` input and output. Returning a whole `ref` parameter publishes the reference that input holds when the `return` runs, and no more: a `REF` output keeps what it was given, which is the specification's rule since hhenson/hgl_spec#147. Returning a whole ordinary input, or a child of an input of either kind, `ref` or not (a fixed-list or growing-list position, a tuple position, a struct field, a dictionary entry), designates that endpoint, which is followed through a re-binding: the node is active on that binding, publishes the new designation there and runs no handler for it (FN-16). A whole `ref` parameter is not followed: its designation stays as sampled until the node writes again. A child of a child that is not a struct field or tuple position path, such as `rows[idx].value` of a `list<Row>`, is reported as unsupported. A designation the result holds already is not published again (TIME-10) |
| Failure | Thrown as hgraph's `ExecutionFailure` carrying `CanonicalError` (code, message, node, phase, time). `capture` is a node of its own over a compiled child, as hgraph's `compiled::try_except_` with canonical errors, but for exceptions of the host (below). `assert raises` finds the failure in the exception it catches |
| Test | Core's `replay` and `record` are compiled like any module. The compiler writes each eval's entry graph, runs the executor in simulation and reads the recording from the run's store |
| Application | The same, in an executable of its own whose host is `libhglrt`'s, in simulation or in real time; a run in real time its host asks to stop is stopped through the engine's control |

## Safety of generated C++

C++ does not check what Rust would. Three rules stand in for it.

- Generated code holds no view of an input or an output beyond the hook call
  it was given in; what is kept is copied. A source's coroutine takes its
  configuration by value, and reaches the clock, the scheduler and the store
  through a slot the node fills before each resumption.
- An internal fault is no HGL failure (ERR-1): only `ExecutionFailure` may be
  captured. hgraph's `try_except_node` turns any other exception into an
  uncoded error, so `capture` takes the node that hgraph builds and puts an
  evaluator of its own in it (`src/capture.cpp`). That one publishes what
  carries an `ExecutionFailure`. Any other exception goes on as it is and ends
  the run.
- CI runs the whole suite a second time under the address and
  undefined-behaviour sanitizers.

## Building and turnaround

Each source file contributing definitions or tests gets its own unit.
The target splits units over 128 KiB between complete pieces. One large
definition or test can exceed that limit. More units can compile at once,
so on a machine with a memory budget limit the concurrent compiles with
[`--jobs N`](architecture/cli.md#build-jobs) on `build`, `run` or `test`,
or with `CMAKE_BUILD_PARALLEL_LEVEL`.

With `hgl test --test NAME` or `hgl run`, the compiler checks the whole
program and builds the selected entries and the units their definitions
need. Provider checks still apply. The workspace remembers which tests
and applications it can launch. A later selection or full build extends
that inventory.

A warm build, test or run starts the selected C++ compiler once with
`-dM -E` to confirm its family and version. It then uses the prepared
toolchain and verifies the stamped artifacts by content. The HGL front end
and Ninja are skipped when that check succeeds.

Production and test builds keep separate outputs in the same workspace.
The first build uses `DIR`. The other uses `DIR/.hgl-tests` or
`DIR/.hgl-production`. `hgl build --tests` and `hgl test` share the test
build. Read `workspace` in `hgl build --format json` for the directory
containing that build's `build.ninja` and optional compilation database.
Each directory can retain files for modules removed from the sources.

Use `hgl build --clean --out DIR` to rebuild the project from scratch. The
compiler holds the workspace lock while clearing generated project files and
building their replacements. This removes generated C++ sources carrying the
compiler header, and removes compiled objects, executables, compilation
databases, debug source copies and run or test results only when unchanged
from the workspace stamps. Add `--compile-commands` to regenerate the
compilation database and `--debug` for debug symbols. Clean applies to both
builds in the selected workspace. Other workspaces and the shared native toolchain cache
are independent.

Reuse assumes that the SDK and dependency prefixes are fixed installations.
The key includes the prefixes and hashes the SDK version file and its runtime
and wiring libraries. Use a fresh native cache and workspace after updating
headers or dependencies in place or when checking the output of a different
linker version. An existing verified executable can run without Ninja or the
linker.

Measured at `-O0` with GCC 15 on the SDK built without Arrow and
`libhglrt` on hgraph's front end for generated code (in brackets: on the
SDK with Arrow and `graph_wiring.h`, as before):

| Step | Time |
| --- | --- |
| The precompiled header of `<hglrt/hglrt.h>` | 5.0 s, 254 MB (6.0 s, 300 MB) |
| A unit of nodes, graphs and an eval, against it | 1.55 s (1.75 s) |
| The same unit with no precompiled header | 2.8 s (3.2 s) |
| A module's unit of value functions and a test, against it; with none | 0.57 s (0.81 s); 1.48 s (2.27 s) |
| A test executable's entry unit: `hglrt.h` against it; `host.h` alone, with none | 0.57 s (0.81 s); 0.06 s |
| Edit to result, `hgl test --target hgraph` of a small module | 0.65 s (0.95 s) |
| Link with `lld` (GNU `ld`: 0.12 s), on the trial | 0.015 s |
| Whole suite (about 135 modules), 12 jobs, estimated from the trial | 40 to 55 s |
| Whole suite on a four-core CI runner, estimated | about 100 s |

The driver compiles production module units in an ordinary build and adds
test units and entries when requested. It builds `libhglrt` for the SDK
and precompiles the fixed include set. Each project compiles the Core
and library definitions it reaches. The [build plan](architecture/hgraph.md)
also considers precompiling the generated Core header for that project. A test
executable runs the cases requested for its module. `ninja` rebuilds changed
inputs, and `lld` links on Linux. A rejection case never
builds. A unit with no precompiled header still takes about twice as long
as one against it, so the header stays.

On a macOS machine (Apple Silicon, Apple clang 21), with hgraph 0.9.13's
SDK and the driver's own commands, beside the same on Linux (GCC 15):

| Step | macOS | Linux |
| --- | --- | --- |
| The precompiled header of `<hglrt/hglrt.h>` | 1.6 s, 54 MB | 5.5 s, 265 MB |
| A module's unit of value functions and two tests, against it; with none | 0.26 s; 1.38 s | 0.60 s; 1.70 s |
| The entry unit, `host.h` alone | 0.11 s | 0.07 s |
| The link (Apple's `ld`; GNU `ld`) | 0.07 s | 0.04 s |
| Edit to result, `hgl test --target hgraph` of that module | 0.55 s | 0.70 s |

The compiled capture boundary reduces the cost of including
`<hglrt/hglrt.h>`. Both versions used the hgraph 0.9.23 SDK without Arrow
and differed only in `capture.h`. GCC 15.2 compiled a file containing just
that include at `-std=c++23 -O0` on one x86-64 Linux core. The machine
averaged 93% idle across all threads and the core's sibling thread
averaged 98% idle. Times are medians of five interleaved runs after a
warm-up.

| Step | Old capture boundary | Compiled capture boundary |
| --- | --- | --- |
| Compile without a precompiled header | 3.84 s | 2.21 s |
| Build the precompiled header | 7.23 s, 320.8 MiB | 6.44 s, 278.9 MiB |

## Providers

A library implements its native declarations for this target in C++ it keeps
under `native/hgraph/` beside its `hgl.toml` (NATIVE-4). Module `std.socket`
has `native/hgraph/std/socket.hpp`, which
[`hgl prepare`](architecture/cli.md#preparing-providers) writes, and
`native/hgraph/std/socket.cpp`, which it creates once and the author fills
in. Both are committed, and `hgl build`, `hgl test` and `hgl run` compile and
link them with the program.

```cpp
// Written by hgl prepare, format 1: the provider of module std.text for hgraph. Do not edit.
#pragma once

#include <hgraph/types/primitive_types.h>
#include <optional>

namespace hgl_native::std_hgl::text_hgl::n_
{
::std::optional<::hgraph::Int> find_hgl(const ::hgraph::Str& text_hgl, const ::hgraph::Str& part_hgl);
}
```

- Line 1 is the mark, the same in every format but for the number. A file
  whose first line is not wholly that is the author's.
- The namespace comes from the module's path alone. Each name takes the
  suffix every HGL name does in generated code.
- The functions are in source order, their parameters as declared. An
  argument the caller leaves out is filled in by the caller (UNIT-8).
- A parameter is taken by value, and by `const` reference where it can hold
  memory of its own: `str`, `bytes`, a nullable of either, a list, a struct, a
  native type.
- Types come first, then the functions, then the adaptors.
- The header includes what its signatures name, and not `<hglrt/hglrt.h>`.
- The source defines nothing until the author does, so a function not
  implemented cannot run and give a made-up result (NATIVE-7).

**A native type** (NATIVE-6) is a shared pointer to data that the author defines in
the source, so nothing can change a value once it is made. This is
`native type Wire { peer: Address }` of module `demo.wires`:

```cpp
struct Wire_hgl
{
    /// What a value holds. The author defines it, and the functions below.
    struct data;

    static bool same(const data& lhs, const data& rhs);
    static ::std::size_t hash(const data& value);
    static ::hgraph::Str text(const data& value);
    static ::hgl_native::demo_hgl::wires_hgl::n_::Address_hgl peer_hgl(const data& value);

    ::std::shared_ptr<const data> held;

    friend bool operator==(const Wire_hgl& lhs, const Wire_hgl& rhs);  // by `same`
};

::hgl_native::demo_hgl::wires_hgl::n_::Wire_hgl wire_hgl(::hgraph::Int number_hgl);
```

The author defines `data` and each function:

```cpp
struct Wire_hgl::data { ::hgraph::Int number; Address_hgl peer; };
bool Wire_hgl::same(const data& lhs, const data& rhs) { return lhs.number == rhs.number; }
Wire_hgl wire_hgl(::hgraph::Int number) { return {::std::make_shared<const Wire_hgl::data>(number, Address_hgl{})}; }
```

- `same` is HGL's `==` of two values, and `hash` places one as a key. Two values
  that `same` calls equal must have one `hash`. `text` is what a failed test
  prints.
- Each property is one function, named after it. A struct it gives is one of the
  header's own, which the generated code converts.
- Any thread may call these functions.
- A function that gives a value with an empty `held` fails the call, naming the
  function. So none is ever given one.
- The program's type is this one. The module's types header includes the
  provider's header, and tells hgraph the type's name, hash and text.

**A generic function** is one C++ function for every type it is called with (format 7).
It takes the description of each generic type parameter first, then the parameters as
declared. This is `native const fn outline<R>() -> str`:

```cpp
::hgraph::Str outline_hgl(const ::hglrt::description& R_hgl);
```

`<hglrt/described.h>` declares the description:

| Member | Of | Holds |
| --- | --- | --- |
| `kind` | All | An enumerator of `::hglrt::kind`. End a `switch` on it with a failure, as a later release can add one |
| `text` | All | The type as HGL writes it: `Fill`, `list<Leg, 2>`, `f64?` |
| `fields` | A struct | In the order of a constructed value, inherited ones first: each `name`, `type` and `has_default` |
| `parts` | A tuple | The description of each position |
| `inner`, `key` | A nullable, a list, a dictionary | The payload, the element or the value, and the key |
| `size` | A fixed list | Its length |
| `members` | An enum | In declared order: each `name` and `number` |

- A description is constant and has one address for the run, so a provider may keep what it
  worked out for one. Two addresses do not say that two types differ. A struct that holds
  itself names its own description.
- An `atomic<V>` field is described as `V`.
- Described are `i64`, `f64`, `bool`, `str`, `bytes`, `date`, `time`, `datetime`, `duration`,
  enums, structs, lists, tuples, nullables, and dictionaries whose key is a scalar or an enum.
  A call with any other type at any depth is refused, with the path of the field:
  `` `Fill.legs[].zone` is a `timezone`, which has no description for a native function ``.
- What a function does not take, its `requires` says: `each T in field_types(R) { ... }`. A call
  it refuses names the first field that does not hold.
- A parameter or a result whose type names a generic parameter is not written yet (#5915, #5916).

**A native adaptor** (SVC-30, core's CSVC-9) is a class in its module's
header, after the functions. This is module `std.file`, whose channel is
`file_input() -> result<str?, error>`:

```cpp
#include <hglrt/connector.h>
#include <hgraph/types/primitive_types.h>
#include <memory>
#include <optional>

namespace hgl_native::std_hgl::file_hgl::n_
{
struct file_reader_hgl
{
    struct options
    {
        ::hgraph::Str file_name_hgl;
        ::hgraph::Bool follow_hgl;
    };
    using connector = ::hglrt::connector<::hglrt::result<::std::optional<::hgraph::Str>>>;

    /// The one function the author defines.
    static ::std::unique_ptr<file_reader_hgl> make(const options& given, connector& out);

    virtual ~file_reader_hgl() = default;
    virtual void start() = 0;
    virtual void stop() = 0;
};
}
```

- The author derives from the class in the source, keeps the link's state
  there, and makes one in `make`.
- `options` has a field for each option, in declared order.
- `connector` takes the delta of the channel's result type ("A delta", below). A
  channel with no result has `::hglrt::link`.
- A channel with a parameter adds `virtual void on_input(const S& value) = 0;`,
  where S is the parameter's type, or V where that is `atomic<V>`. It is given
  the whole value, valid during the call alone, and never a delta: a channel
  that sends commands or pieces has an `atomic<S>` as its parameter, or each tick
  of one part sends the others again (CSVC-20).
- A struct or an enum these name is declared before the class that first names
  it, as a plain struct with every field in order or an `enum class`. One of
  another module is in `m_::` and that module's path inside the namespace.
  The generated call converts at the boundary.
- `requestor_id` and `request_id` are the library's own types,
  `::hglrt::requestor_id` and `::hglrt::request_id` of `<hglrt/service_ids.h>`, on
  both sides, so a request's key is a `std::tuple` of the two (CSVC-6). A provider
  copies a key and gives it back: an answer whose request is gone is dropped.
- `<hglrt/connector.h>` (#2570) declares `link` and `connector`.
- An offer may come with a token (CSVC-9, item 9), a `std::shared_ptr` to an
  object of the author's: `out.try_send(piece, std::move(room))`. It is moved, as
  a copy that the author keeps puts off its destructor. The connector lets it go
  when the cycle that took the offer has ended, and several in the order of their
  offers. That says that the program is done with the piece, and not always that
  it had it: a token also goes as the call returns where the offer is refused or
  no call names the channel, when the run ends with an arrival that no cycle
  took, and under `conflate` as a later offer brings one. The destructor may run
  on any thread and after the adaptor has gone. It may call `try_send` and set
  the status, and may not wait or throw
  ([example](../examples/venue-link/README.md)).
- A `make` that gives no object fails the run, naming the adaptor. An
  application or an integration test that binds the adaptor runs it
  ([example](../examples/venue-link/README.md)).

**A delta** (TYPE-16, CSVC-20) that is a type of its own is one of
`<hglrt/collections.h>`, which the header then includes:

| R | `connector<D>` |
| --- | --- |
| `T?`, `atomic<T?>` | `::hglrt::nullable_delta<T>`: `try_send(7)` publishes 7, `try_send({})` a null |
| `set<K>` | `::hglrt::set_delta<K>`: `added`, `removed` |
| `dict<K, V>` | `::hglrt::dict_delta<K, V, DV>`: `updated`, `removed` |
| `list<V>`, `list<V, N>` | `::hglrt::list_delta<L, DV>`: `updated`, `removed`, `size_modified` |
| A struct `S` | `S_hgl::delta`, declared in the struct |

DV is the type of `delta<V>`, written where the library would take another.

```cpp
struct Output_hgl
{
    ::hglrt::list<::hgraph::Int> sizes_hgl;
    ::hgraph::Str note_hgl;

    struct delta
    {
        ::std::optional<::hglrt::list_delta<::hglrt::list<::hgraph::Int>>> sizes_hgl{};
        ::std::optional<::hgraph::Str> note_hgl{};
        ::hglrt::set<::hgraph::Str> removed{};
    };
};
```

- An author names what changes: `out.try_send({.sizes_hgl = {{.updated = {{5, size}}}}})`.
  An empty optional is no change of that field. A null published for a field is
  `::hglrt::nullable_delta<T>{}`.
- `removed` has the HGL names of the fields that lost their value, with no
  `_hgl` (TYPE-16i). A name that is no field of the struct fails the offer with
  `value.no_field`.
- An offer is made the program's type before it is queued, on the thread that
  offers. So what has no such value, as an enum's that is none of its members,
  throws there too. A closed channel does nothing with an offer, whatever is in
  it.
- A position no list can hold fails the run where the arrival is published.

**The format number.** The same declarations give the same bytes in every
release and on every platform. A change to what is written for an unchanged
declaration, its includes and comments among it, is a new number, and the
compiler goes on accepting the earlier ones: a released library's header is
committed, and its users cannot repair it. So the headers they include,
`hgraph/types/primitive_types.h`, `hgraph/util/date_time.h`, `hglrt/bytes.h`, `hglrt/values.h`,
`hglrt/failure.h`, `hglrt/connector.h`, `hglrt/collections.h`, `hglrt/service_ids.h`,
`hglrt/buffer_pool.h` and `hglrt/described.h`, stay where they are. Native adaptors are of format 1: each release that wrote it without them
rejects a module that declares one, and a module with none keeps its bytes.

A header has the first format that writes all its module declares. Format 2 is
that of a module with a native adaptor of the types marked 2 below, and format 3
that of one with a native type, with a value function that takes or gives a
struct, or with an adaptor of the types marked 3. Format 4 is that of a module that
names `bytes`, `::hglrt::bytes` in C++, and format 5 that of one with a native
adaptor that has a buffer pool for an option. Format 6 adds declarations that
carry a distinct delta as a value (CSVC-20.7), and format 7 generic native value
functions. A committed header of an earlier
format that leaves a declaration out is accepted, as is no header where format 1
would have none for the module: the declaration is then reported where the program
uses it, until `hgl prepare` writes the header again.

Formats 1 to 3 wrote `bytes` as `::hgraph::Bytes`, which generated code no longer has
(#2823). A committed header of one is accepted as it was written, and its provider is
built. What names `bytes` in it, or a native type with a property that does, is
reported where the program uses it. Such a library runs `hgl prepare`, and its C++
then writes `::hglrt::bytes` for `::hgraph::Bytes`:

| Before | Now |
| --- | --- |
| `::hgraph::Bytes{text}` | `::hglrt::bytes{text}`, which keeps the memory of a long `std::string` given away |
| `value.data`, to read | `value.each_block(read)`, which gives `read` each block as a `std::string_view`, or `value.text()`, a copy |
| `value.data += more` | `value.append(more)`, of a `bytes`: a long `more` shares its blocks, and a short one is copied into the last block |

Written so far: a `native const fn` whose parameters and result are `i64`,
`f64`, `bool`, `str`, `bytes`, `date`, `time`, `datetime`, `duration`, a
nullable of one, a `list` of one with no fixed size, a native type of its own
module, or a struct of what an adaptor's parameter may hold, with generic type
parameters that none of these name; and a native type
whose properties use the parameter types listed below.
Reported and left out: a native candidate, a native temporal function, a `const`
generic parameter, a type pack, a parameter or a result of a generic type, a
configuration parameter, a `var` or `ref` mark, a pack, a
function with no result, a declaration for tests, a property with the name of
its type, and any other type (#2106), a native type of another module among
them.

Written for a native adaptor that is not generic, where a scalar is one of
those above:

| Place | Format | Types |
| --- | --- | --- |
| An option | 1 | A scalar or a nullable of one |
| | 5 | A `BufferPool` or a `BufferPool?` ("Memory for what an adaptor offers", below) |
| The parameter | 1 | A scalar, an enum, a nullable of either, a `list` of either with no fixed size, a struct of those, and an `atomic` of any |
| | 2 | Those, a `list` with or without a size, a `set`, a `dict`, a tuple, a `result<T, error>`, a struct, and a nullable or an `atomic` of any, at any depth |
| The result | 1 | A scalar, an enum, a `result<T, error>` of either or of a nullable of either, and an `atomic<V>` of what a parameter of format 1 may be, V not nullable |
| | 2 | Any of what a parameter may be, but for a tuple, or one in it, that is not in an `atomic` or a `result` |
| Either | 3 | Those, with a `requestor_id` or a `request_id` wherever a scalar is, but as the key of a `set` or a `dict` |
| Either | 6 | A `delta<T>` value uses the offer type of T in both directions (TYPE-16a). For `delta<dict<i64, rolling_window<i64, 2>>>` each update holds one integer |

A key is a scalar or an enum. A generic, abstract or recursive struct, a struct
as a key, the delta of a tuple, a native type that a module declares, `any` and a
window outside a delta argument are reported (#2106).

A run that binds an adaptor and calls nothing of its channel drops what is
offered.

**Memory for what an adaptor offers** (TIME-13, core's CAP-9). A `bytes` can be
made in a buffer of a pool, and is then offered with no copy. An option of the
type `BufferPool` or `BufferPool?` is a `::hglrt::BufferPool`: the pool that the
`bind` gives, or the run's own for a `null`. An adaptor with no such option has
the run's own as `out.buffer_pool()`:

```cpp
::hglrt::open_buffer open = pool.take();                            // on any thread, and never waits
const ::std::size_t size = receive(open.data(), open.capacity());   // the author's own
(void)out.try_send(::std::move(open).close(size));                  // the `bytes` of the first `size` octets
```

- A buffer that is not closed goes back to its pool. So does a closed one, when the
  last value that reads it is gone, on whatever thread that is. One closed with little
  in it, an eighth or less, is copied and goes back at once.
- A copy of a `BufferPool` is the same pool, which lives until its last buffer is
  back, also where the run has ended.
- A pool never refuses memory. A throw of `std::bad_alloc` says that the system has none.

**In a build** (LIB-15). A call of a native function is a call of its provider's, as a
value or lifted onto a connection (FN-6). The provider of every module the
program holds is built, called or not, from the tree its module is in: the
project's, a path library's or a fetched one's. Nothing is written there.

1. Before any C++ is compiled, each header is compared byte for byte with
   what the declarations give, and each source is looked for.
2. The source is compiled as a generated unit is, with `HGL_CPP_FLAGS`, but
   with no precompiled header and with its own header read first. Its
   tree's `native/hgraph/` is an include root, so it may include headers of
   its own from there. It is one file for each module.
3. Before anything is linked, its object is asked for each function the
   author defines, an adaptor's `make` and a native type's among them.
4. It is linked into each executable that links the module or calls it.

A build is reused only while every file under each tree's `native/hgraph/` is
as it was, links followed as the compiler follows them, and the directory and
each link lead where they did. What a build writes, in a build directory or
the cache, is not read.

| What is wrong | What is said |
| --- | --- |
| No header, or no source | The file, and the first native declaration it is for |
| The header is not what the declarations give | The file, and the first declaration it lacks, or else its first line that differs and the first native declaration it is for |
| The header has a later format | Both numbers, and a fetched library's name and release |
| The source does not compile | The compiler's words, and each declaration they name |
| A function, or an adaptor's `make`, has no definition, or one with other parameters | The HGL declaration, the source and the prototype |

The advice is to run `hgl prepare` and commit the result, in the library's
directory for a path library. The user of a fetched library cannot repair
it, and is told its release instead. A native with no provider is reported
where it is called, as any form not written is: one the generator does not
write, one under a root given on the command line, which has no manifest
(LIB-12), and one declared only under the manifest's `tests`, which `hgl
prepare` does not read.

An edit to any file under a tree's `native/hgraph/` is built by the next
command, whatever time the file has, and so is a link there moved to another
directory. A file kept elsewhere is seen only when something else changes. A
directory there, or one a link there leads to, that cannot be listed stops the
build, as the compiler could read a file in it by name. What is not a regular
file, such as a pipe, is not read, and a link that leads nowhere is passed
over.

A provider raises an HGL failure with `::hglrt::fail(code, message)` of
`<hglrt/failure.h>`, with a code of the catalogue (ERR-1). Any other C++
exception is an internal fault: it ends the run, and no `capture` holds it.

## Debugging tests

`hgl test ROOTS --target hgraph --debug-build DIR` builds the selected test
modules with debug information and no optimisation. It starts no tests.
Stdout contains the JSON description or is empty. Diagnostics go to
stderr. Use `--test`, repeatable
`--test-path`, `--integration` or `--integration-only` as for an ordinary
test run. Omitting selectors selects the ordinary cases. A bad path, an
unknown test name or conflicting integration flags exits 2 before any build.

The debugger sets breakpoints in the original HGL files, including on the
statements of ordinary and integration tests. Step Over between test
statements stays in HGL. Value functions, their generic instances, and
graph composition open at their HGL declarations. Function and handler
ends map to their HGL closing lines. Step Into on an `eval` can stop at
the Core declaration that its replay or record wiring belongs to. The
debug workspace stores the bundled Core files named by its line tables
under `debug-sources/`.
Breakpoints on declaration lines can bind to
nearby executable lines, including a helper. Set a breakpoint on a body
statement to stop there. The same sources and selection in `DIR` reuse
the same launches without compiling again. A new
selection builds only missing modules and their dependencies. Debug library
selection matches application debug builds.

The description has `version: 1`, `launches`, and `skipped`. Both arrays
can be empty. Each launch contains the fully qualified `module` and its
fully qualified `tests` in execution order. The modules appear in name
order. Pass `arguments` to `executable` as supplied, in `workingDirectory`
with the given `environment`. Those arguments select exactly the listed
tests. `resultsFile` identifies the file the launch writes under `DIR`.
All paths are absolute. `hgraph` reports the linked libraries as in an
application launch. Each skipped entry gives a `name` and `reason` for a
selected rejection case or a test the target cannot write.

A failed selected rejection has `status: "failed"` in its skipped entry
and gives the ordinary rejection details in `reason`. The command exits 1
and still prints the description with any launches it prepared. An error
in the surviving source exits 1 with empty stdout. A native build failure,
a missing C++ compiler, an unwritable build directory or an interrupted
build exits 2 with empty stdout. A failed build supplies no partial launches.

The test executable's result file is text. It starts fresh on each
launch and flushes one record per line. `N` is the zero-based index in the
launch's `tests` array.

| Record | Meaning |
| --- | --- |
| `start N` | The host started processing that test. |
| `passed N` | The test ran to completion. |
| `failed N LINE TEXT` | The test failed. `LINE` is the HGL line of the test statement, or 0 if unavailable. |
| `unloaded N TEXT` | The executable could not find the requested test. |

`TEXT` escapes backslash, newline and carriage return as `\\`, `\n` and
`\r`. Exit 0 means the host finished writing its records. Test failures
appear in those records and the host still runs later tests in the module.
Exit 2 means usage or result-file failure. Debugger launches do not apply
integration tests' host-clock limits. Ordinary runs keep their TST-17
limits. If a launch stops early, an index without an outcome did not
finish. Remove any previous results file before
starting an executable if the debugger needs to distinguish a launch
failure from old results.

## What hgraph is asked for

The SDK is hgraph 0.9.46. For FN-3, `libhglrt` compares typed bindings
before handing them to the SDK. This keeps the sign of zero and the
original context of an error even inside an opaque list. Equal calls
share a node within a graph, including calls with no output. The SDK
wires each new node and runs its hooks.

| Issue | In hgraph | Here |
| --- | --- | --- |
| [1833](https://github.com/hhenson/hgraph/issues/1833) | `switch_` and `map_` wiring of compiled children with no operator registration (`types/subgraph_wiring.h`) | The control-flow work wires with them; `libhglrt` carries no glue |
| [1822](https://github.com/hhenson/hgraph/issues/1822), [1827](https://github.com/hhenson/hgraph/issues/1827) | The growing list's first empty publication and its validity, a shrink under a map or an index, invalidation emptying a collection, and tuple deltas | The temporal list and tuple are built on hgraph as it is: core's list and tuple cases need no adaptation |
| [1848](https://github.com/hhenson/hgraph/issues/1848) | A generator that yields a time already past skips it and goes on | That is hgraph's Python generator. A C++ node's `NodeScheduler` refuses a past wake and says so (hgraph#2001); the source driver of `libhglrt` still skips the target and goes on to the next `yield` (SOURCE-3) |
| [1834](https://github.com/hhenson/hgraph/issues/1834) | A C++ aggregate as a nominal bundle's whole value | A bundled struct is written, read, stored (`hglrt/capabilities.h`) and configured directly as its `native_bundle` value (`emit/configuration.rs`, `emit/nodes.rs`) |
| [1838](https://github.com/hhenson/hgraph/issues/1838) | A lighter front end for generated code (`types/generated.h`) | `libhglrt`'s headers, and so generated units, include it; the precompiled header still pays |
| [1839](https://github.com/hhenson/hgraph/issues/1839) | A runtime and wiring library without Arrow (`HGRAPH_WITH_ARROW=OFF`) | The SDK is built so: 14 MB where it was 54, its prefix fmt, spdlog and simdjson; a test of `libhglrt` fails where Arrow or hgraph's standard library is included or linked |
| [1837](https://github.com/hhenson/hgraph/issues/1837), [1835](https://github.com/hhenson/hgraph/issues/1835), [1836](https://github.com/hhenson/hgraph/issues/1836) | `add_node` keeps a builder's own scalars; `try_except_<G>` takes options for canonical errors; a `tenor` scalar | In use |
| [1871](https://github.com/hhenson/hgraph/issues/1871) | `compiled::try_except_` in the front end for generated code | `capture` follows it with an evaluator of its own; no header of `libhglrt` takes `graph_wiring.h`, which a test checks |
| [1874](https://github.com/hhenson/hgraph/issues/1874) | A `std::optional<U>` member of a mapped aggregate for an `Optional<U>` field | An atomic or nullable struct that holds optional or nested-struct fields is written |
| [1880](https://github.com/hhenson/hgraph/issues/1880) | `CanonicalError` hashes, so a node may be configured with one | An `error` configuration is held directly as `hgraph::Scalar<_, error>` (`emit/configuration.rs`) |
| [1881](https://github.com/hhenson/hgraph/issues/1881) | A `REF<TS<Optional<T>>>` input bound to a `TS<T>` output through the widening | A connection of T given to a `ref` parameter of `T?` is written |
| [1884](https://github.com/hhenson/hgraph/issues/1884) | In the evaluation a wake brings about, that wake is no longer pending | `libhglrt`'s scheduler is hgraph's, with no adaptation (CAP-4) |
| [1885](https://github.com/hhenson/hgraph/issues/1885) | A switch's output is withdrawn when the selected branch has published nothing | Nothing here adapted it |
| [1911](https://github.com/hhenson/hgraph/issues/1911) | A switch's window history starts fresh when its selected branch changes | Temporal `if` and `switch` use the SDK's window result directly (CTRL-2) |
| [1922](https://github.com/hhenson/hgraph/issues/1922) | A dictionary key erased and restored in one evaluation stays in `modified_items` | No scalar-only last-write filter remains in `KeyedWrites` |
| [2003](https://github.com/hhenson/hgraph/issues/2003) | Growing list projection follows changes of size and binding | `element_port` calls `hgraph::tsl_element` at a checked absolute position (TIME-1, TIME-9). Relative positions still follow the current length (EXPR-7) |
| [2004](https://github.com/hhenson/hgraph/issues/2004) | A compiled child can return its input or a dictionary key set | Captured key sets use the boundary directly (SET-1, ERR-7). Positional maps, explicit keys and multiple splits keep forwarding so a live child can withdraw its result (MAP-8, MAP-10). They were also needed while a native positional pass-through lost in-place removals (TYPE-16c, [2194](https://github.com/hhenson/hgraph/issues/2194), fixed in 0.9.39) |
| [2005](https://github.com/hhenson/hgraph/issues/2005) | Adding and removing a new key by delta in one evaluation leaves a valid dictionary quiet | Nothing here rests on it for a set or a dictionary whose writes an evaluation holds: a node that can write one more than once in an evaluation gives hgraph the net change once (`KeyedEvaluation`, #4702, #5198, #5262) (TIME-7, END-3, END-4, END-5, SET-1) |
| [2083](https://github.com/hhenson/hgraph/issues/2083) | A cancelled or replaced wake is withdrawn from the node's schedule | The generated code still runs a timer's handlers only where a wake is due (CAP-4, TIME-3) |
| [2000](https://github.com/hhenson/hgraph/issues/2000) | Standard C++ containers as typed scalar values; a `native_bundle` member matches its field by a canonical schema | `libhglrt` gives its own lists, sets, dictionaries and nullables their canonical schemas, and a tuple field's `tuple_value` its member's (`hglrt/structs.h`). An ordered fold's captures are an `hglrt::captures`, not a `std::tuple`, as they hold connections (RED-5). A non-empty tuple or fixed list is configured as its native value where every part is a supported native part, and a nullable of one as hgraph's `Optional` (`hglrt/nullables.h`). Supported parts are scalars other than `any`, `timezone` and `zoned_time`, `error`, enums, bundled structs, such tuples and fixed lists, and unsized lists and nullables that are direct configurations themselves. A direct opaque nullable needs a payload that the library names and `std::hash` hashes: `set<i64>?` is one and stays an opaque scalar inside a tuple (`tuple<set<i64>?, i64>`), while `tuple<set<i64>, i64>?` uses `configured<T>`. A `timezone` alone is a direct configuration, but `tuple<timezone, i64>` and `list<timezone, 2>` use `configured<T>`. The store has its own boundary: a non-empty tuple or fixed list is stored natively where every part is a scalar hgraph names (`timezone` among them), an enum, a struct stored as its bundle or such a tuple or fixed list, so both of those are native there, as is an eligible fixed-list part, recursively; one with an unsized list or nullable part is not. The library's own containers are not standard ones, so `Stored<V>` and `configured<T>` stay |
| [2189](https://github.com/hhenson/hgraph/issues/2189) | A switch takes a branch terminal widened from `TS<T>` to `TS<Optional<T>>` (0.9.39) | A branch's result of a `T?` connection goes through `hglrt::selected_child_result`, which owns a `TS<Optional<T>>` terminal, as 0.9.36 needed (TYPE-14, CTRL-2) |
| [2163](https://github.com/hhenson/hgraph/issues/2163) | A window's value is the growing list of its live samples, for a tick count as for a duration (0.9.39) | A struct's nominal bundle holds a window field as `hglrt::list_value<E>` with no extent (TYPE-11, TYPE-9) |
| [2541](https://github.com/hhenson/hgraph/issues/2541), [2543](https://github.com/hhenson/hgraph/issues/2543) | The time-zone provider applies a zone's closing rule after its last listed change, and states the zone data's release on Linux (0.9.41) | A zoned literal with no offset is taken in every year (LEX-12), and the log names the release |
| [2007](https://github.com/hhenson/hgraph/issues/2007) | `map_` children composed against the live global state | Nothing here uses it: a mapped function is compiled in wiring (FN-3, #2429) |
| [2687](https://github.com/hhenson/hgraph/issues/2687) | `TSLRegrowth::Keep`: a growing list gives back a position dropped in the same cycle with its value and its times (0.9.46) | `detail::resize_keeping` asks for it at every grow, so an empty child given again stays quiet (TIME-7, END-5) |
| [2578](https://github.com/hhenson/hgraph/issues/2578) | Open: a `REF` input given a structural source holds no reference until one of its parts ticks | `hglrt::designated` gives the first reference from a node that runs at start, and hgraph's own after it (TIME-10, EXPR-9, EXPR-15) |

Nothing is asked on references: a `REF` output holds the reference it
was given, which is the specification's rule for a returned `ref`
parameter. Where the pinned specification and hgraph differ, this target
builds the specification's rule, and the difference goes to the
specification's issue tracker to be decided there, not here.

Under CAP-4, the scheduler removes a wake from pending wakes when it
starts its evaluation. With an omitted or null tag, `un_schedule()`
cancels the earliest untagged pending wake, if any, and
`is_scheduled_now` holds after `reset`. A tag, the empty one included, is
given to hgraph as it is (hgraph#2001). The
wall-clock option is hgraph's own, as CAP-4 has it since the owner's
ruling: in real time a wake of it already due comes in the next cycle, and
in simulation the option changes nothing. The alarm keeps its one wake
under a tag of its own in the same `NodeScheduler`, the earliest asked
for (CAP-5: "asking again keeps the earliest"): hgraph's
`SingleShotScheduler` keeps every wake asked of it (hgraph 0.9.36), and the
node's scheduler keeps the alarm's through an evaluation at an input's tick
before it.

## Known limits

- Where hand-written C++ keeps two HGL failures of the same text and throws the
  first again, the captured error says that its place is not known
  (ERR-17, #5032).

## Progress and acceptance

The measure is cases passing on this target: core's runtime cases (182 today)
and the tests of the fixture programs (about 370 in about 100 programs), all
of which are HGL with their own expectations and need no change. A case this
target cannot yet write is listed with its reason in
`crates/hgl_hgraph/ci/unsupported_cases.toml`. A passing case still on the list
fails the `hgl_build_tool check-core` command. A case's own expectation is the
judge.

## Order of work

| Step | Work | Done when |
| --- | --- | --- |
| 0 | `hgl_lower`; `libhglrt` skeleton, SDK provisioning and a CI job; `hgl_hgraph` skeleton, `--target hgraph` and the build driver | Every case is reported as not yet written on the new target; CI builds the SDK from a cache and runs the empty suite |
| 1 | Scalars end to end: value functions, constants, enums, scalar natives, nodes, graphs, tests with core's `replay` and `record` | Core's scalar, handler, activity, graph and lifecycle cases pass |
| 2 | In parallel lanes: structs, tuples and optionals; sets, dictionaries, lists and deltas; the remaining natives; lifting and capture; `if`, `switch` and `for`; sources; the scheduler and alarm; references; windows; the store, applications and real time | Each lane's cases pass |
| 3 | Parity | Every case passes |

## Not decided here

- Whether instances that two modules both need can be built once across
  programs: after step 1, from measured build times.
