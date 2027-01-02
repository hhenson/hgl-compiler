# Architecture

Status: the lexer, the parser, the analyser, the documentation stage,
the test runner and two transpilers are implemented. The analyser,
test runner and both transpilers are partial. [rules.md](rules.md) says
what each leaves. Everything marked *planned* is
a plan, not a contract; it changes as stages are built. The default target is
designed in [hgraph-target.md](hgraph-target.md): C++ on hgraph's own layers.
The experimental one is designed in
[hgl-rust](design/hgl-rust/README.md): Rust on the engine in `runtime/rust`.

The [gate result survey](architecture/gate-results.md) inventories the C++
checks and proposes when a landing could reuse a passing result.
[Passed programs](design/passed-programs.md) is the design for leaving out a
test program whose inputs did not change.
[Described types](design/described-types.md) is the design for one native
provider that serves every struct.

## Pipeline

```text
source text
    |  hgl_lexer
tokens
    |  hgl_parser
syntax tree ---------> hgl_format ---------> source text (`format`)
    |  hgl_analyser
analysed program ----> error reporting (`check`)
    |            ----> hgl_doc ----> HTML reference or JSON model (`doc`)
    |  hgl_lower (lowering and optimisation)
`Lowered`: the analysed program, its instances, and the facts of lowering
    |  one transpiler per target (`hgl_hgraph`, `hgl_rust`), which takes the `Lowered`
target output
```

Rules for every stage:

- One input, one output, and the diagnostics sink. No stage reads an earlier
  stage's input.
- Total: bad input is reported and processing continues. A stage does not
  panic or stop at the first error.
- Everything carries a span, so any later stage can report against source.
- No stage before a transpiler is told which target it works for. Lowering
  takes its `Limits` from its caller: the `CallableLimits`, which bound the
  instances it collects (FN-17), and how many passes of a loop that returns
  are written (CTRL-5). See [Transpilers](#transpilers) for the commands that
  name no target.

## Crates

| Crate | Role | State |
| --- | --- | --- |
| `hgl_source` | Source files (UTF-8 check, byte-order mark), spans, line and column lookup | implemented |
| `hgl_diagnostics` | Diagnostic model, sink, terminal rendering | implemented |
| `hgl_lexer` | Source text to tokens and literal text to values. Uses `hgl_value_rules::tenors::Tenor` for the counts decoded under LEX-28 and TYPE-17 | implemented; see [Lexer](architecture/lexer.md) |
| `hgl_parser` | Reads a file: runs `hgl_lexer` and turns its tokens into a lossless syntax tree | implemented; see [Parser](architecture/parser.md) |
| `hgl_program` | The first layers of the analyser: the body tree, the typed tree, the program and its tables, modules, imports and name resolution. `hgl_analyser` runs its passes; no later stage names it | implemented; see [Analyser layers](architecture/analyser-layers.md) |
| `hgl_analyser` | Syntax trees of a program to the analysed program | modules, declarations, imports, name resolution, written types, and the typed bodies of value functions, nodes, sources, graphs and tests. The monomorphisation pass makes the instances a target writes, under the command's limits (`monomorphise`). See [Analyser](architecture/analyser.md) and the [plan for constant evaluation](architecture/constant-evaluation.md) |
| `hgl_value_rules` | The arithmetic of `i64` and `f64` (NUM-1 to NUM-3, NUM-12); `date`, `time`, `datetime`, `civil_datetime` and `duration`, and their arithmetic (OPS-1, OPS-4, OPS-10, OPS-13), but no zone; the text of `date`, `time`, `datetime`, `duration`, `i64`, `f64`, `bool` and `str`, with a specifier and with none (FMT-4, FMT-5, OPS-6); the literal of `civil_datetime` (`@2026-11-22T09:30`), which takes no format specifier (FMT-4); `write` (OUT-1, OUT-2), and the calls that wiring makes once (FN-3, CTRL-5, `once`). It also defines `tenor`, its arithmetic, order, text and calendar primitives (TYPE-17, TEN-1 to TEN-5, TEN-8, TEN-9), what a slice of a row takes (IDX-10), and which struct is held (EXPR-34.8), which `hgl_lower` and the Rust engine ask. It has no dependency. The analyser's constant evaluator calls the arithmetic. `hgl_program` uses the temporal text and literal writers for generic arguments. `hgl_rust` reads the specifiers of a format string with it. The Rust engine uses the temporal values and scalar text (#2929). `scalar_cases.inc`, `temporal_cases.inc`, `tenor_cases.inc` and `text_cases.inc` in `runtime/hgraph/tests` check it and the hgraph runtime library by the same cases | implemented |
| `hgl_doc` | Analysed interfaces and their attached SDOC comments to an HTML reference or JSON API model | [documentation.md](documentation.md) |
| `hgl_runner` | The cases of a program and the outcome of each | rejection cases (`# expect-error`); executable cases handed to a target to run; see [Test runner](architecture/runner.md). The `hgl_hgraph` tests use it to omit rejection cases before comparing emitted fixtures. Its own tests use `hgl_inputs` to read core's sources and supply the bundled core, and `hgl_test_paths` to find the pinned core |
| `hgl_cli` | The `hgl` command | `hgl tokens`, `hgl tree`, `hgl format`, `hgl check`, `hgl doc`, `hgl test`, `hgl emit`, `hgl prepare`, `hgl build`, `hgl run`, `hgl fetch`, `hgl add`, `hgl update`, `hgl libraries`, `hgl explain`. See [CLI](architecture/cli.md) |
| `hgl_inputs` | Source discovery, the library tree of each file, parsing a program with core, and progress | Sits below `hgl_lower`, so that the tests of `hgl_analyser` and `hgl_runner` do not build lowering. [Bundled core](architecture/analyser.md#body-tree) also serves analyser tests. `hgl_driver` re-exports its modules |
| `hgl_driver` | Shared program preparation, reports, target interface, and the content digests that key native artefacts | Reports ask `hgl_lower` for the warnings of a program that no target writes; driver tests use it to compare both input paths. See [Target commands](architecture/cli.md#target-commands) |
| `hgl_targets` | Registers target drivers, their command-line names, and the default target's version text | see [Target commands](architecture/cli.md#target-commands). |
| `hgl_manifest` | Reads and edits `hgl.toml`, resolves requirements and checks and writes `hgl.lock`, and reads the width of `[format]` for `hgl format` (LIB-3, LIB-6 to LIB-10, LIB-12, FND-12). Asks `hgl_lexer` whether a library's name is an identifier (LIB-16). Used by `hgl_fetch` and [CLI project roots](architecture/cli.md#project-roots) | implemented |
| `hgl_fetch` | Chooses releases for `hgl add` and `hgl update`. All three library commands use `git` to fetch trees into `libraries/NAME/COMMIT/` and write `hgl.lock` (LIB-10 to LIB-14). Also gives the locked libraries to the build commands and `hgl libraries`, and `hold`, the file lock that `hgl_hgraph_driver` and `hgl_rust_driver` share. See [Fetching libraries](architecture/cli.md#fetching-libraries) | implemented |
| `hgl_release_notes` | Decodes the Cargo workspace version and checks release files against the merge base | implemented |
| `hgl_stamp_and_path` | Reads an SDK's `hgl-sdk.txt` and resolves the links of a path. `hgl_hgraph_driver` and `hgl_build_tool` share both, and `hgl_inputs` uses the second to find the links of a library (see [Formatting](architecture/cli.md#formatting)). It has no dependency, so that `crates/hgl_build_tool/check-sdk-stamp` can build it with `rustc` alone | implemented |
| `hgl_test_paths` | Resolves paths for tests and the build tool from the unpacked tree or Cargo. Its macro `fixture!` embeds a fixture by its path from the root of the repository. Shares tree traversal and timed file copies between the Rust driver's test fixtures and release packaging | implemented |
| `hgl_source_checks` | The checks that only read source files: layer tables, emitter boundaries, line limits. It uses `hgl_test_paths`, `syn`, `proc-macro2`, `toml`, `petgraph` (cycles) and `walkdir`, and no crate of the compiler, so it runs before any is built: `cargo test -p hgl_source_checks` | in part: `hgl_build_tool` lists the static checks that are still in other crates (#5600) |
| `hgl_build_tool` | Checks Core case results against the parser inventory via `hgl_driver` and `hgl_runner`, [judges](architecture/runner.md#the-judge) a target's records by expected ones, packages releases and Cargo test programs, and runs workspace checks | implemented |
| `hgl_format` | Syntax tree to source text in one layout, compared with the source before it is given out. It uses `hgl_source`, `hgl_diagnostics`, `hgl_lexer` and `hgl_parser` only, which `hgl_source_checks` checks | in part: [SDOC-5](rules/source-documentation.md#sdoc-5) lists what is left. See [Formatting](architecture/cli.md#formatting) |
| optimiser | Typed bodies to target-independent optimisation plans | The first pass plans in-place string appends (`hgl_lower::optimise`) |
| `hgl_lower` | Lowering and optimisation of the analysed program into one `Lowered` value | see [Lowering](architecture/lowering.md) |
| `hgl_hgraph_plan` | The analyses of a program that the hgraph target alone needs: `references` and `writes`. `hgl_hgraph` asks it | re-exports the two modules, whose code is in `hgl_lower` |
| `hgl_hgraph` | The hgraph target emits C++ against hgraph's C++ API | in part: core's cases except those its list names; see [hgraph](architecture/hgraph.md) |
| `hgl_hgraph_driver` | Drives the emitter and owns the SDK, native builds, cleanup, and execution | see [The build driver](architecture/hgraph.md#the-build-driver) |
| `hgl_rust` | The hgl-rust target emits Rust against `hgl_engine`. It carries the sources of `hgl_engine`, `hgl_test_host` and `hgl_value_rules`, and names the oldest Rust that builds them, that of `rust-toolchain.toml` | a crate for each module, the functions of its graphs (calls, bindings, loops), its tests of bare `eval`s, literal trace comparisons, `assert raises` and ordinary statements, and the `main` that runs them, over `i64`, `f64` and `bool`. A node for each call of core's native `+`, `-`, `*`, `/`, `//` and `%` between connections of `i64` and `f64`, with the default policy by zero (FN-6, `natives`). A checked call of `format` is written from lowering's plan, with each specifier a constant that `hgl_value_rules` reads (FMT-2 to FMT-6, `nodes::format`). A node gives and reads rolling windows of a scalar, by count and by duration (TYPE-11, `windows`, `nodes::lists`, #4507), also as a field of a struct or an entry of a dictionary (TYPE-9, #5316). A node reads the parts of a struct, a tuple or a list of a fixed length and gives one whole, with its parts in place (TYPE-5, `composites`, `nodes::parts`, #4543). A dictionary can have such entries, each read and written whole or by a part (`collections`, `nodes::entries`, #4608). A struct connection in a graph keeps its leaf and a wire for each field, and is cast, tested and written as the graph is built (TIME-9a, `graphs::structs`, #3968). An `if` or a `switch` over a connection wires a graph for each branch, with no result, one or several (CTRL-2, CTRL-4, CTRL-13, CTRL-15, `graphs::branches`, `graphs::results`, #4627, #5200). A `map` over dictionaries, sets and lists that grow, with `keys` and each join, wires the graph of a member once (MAP-1, MAP-5, MAP-7, `graphs::maps`, `graphs::map_forms`, #4736, #5192). A source is a state machine in its node, written from the stages that lowering cuts its body into (SOURCE-1 to SOURCE-4, `nodes::sources`, #5194). Written scalar nodes take their inputs, wake masks, handler guards, publications and `state` and `cache` cells (TIME-6, `nodes::cells`) from the node IR (`nodes`). They use `scheduler`, `alarm`, `clock`, `logger` and the run's store, have `start` and `stop`, and switch their inputs (TIME-5, TIME-8, TIME-9, `nodes::capabilities`), and a graph runs its ordinary code as it is built, the store's among it (FN-3, FN-9, `graphs::ordinary`, `graphs::loops`, `graphs::constants`, #5190, #5310). Any other form is `target.unsupported` where it stands, and what reaches one is left out with it. It names no `ExprKind::` and no `Callee::`, which a test counts (#2929, slices R2.1 to R2.4 and R2.6) |
| `hgl_rust_driver` | Writes the generated workspace and its manifests, has Cargo build it with no network, and has `hgl_driver` run the tests | `test` and `emit`, tested on programs with generated scalar nodes, lifted arithmetic and traces, and on one whose nodes are written by hand; the other commands are declined: see [The hgl-rust target](architecture/cli.md#the-hgl-rust-target) |
| `hgl_test_host` | What the `main` of a generated Rust program's tests calls, in `runtime/rust/test_host`: runs the tests named, and writes the results file as hgraph's host does. It uses `hgl_engine` for runs and `hgl_value_rules` to format times | compares `i64` and `bool` results and checks escaping failures; see [Test runner](architecture/runner.md#the-record-of-a-run) |
| `hgl_engine` | The engine that a generated Rust program runs on, in `runtime/rust`. It sits outside the compiler stages. Its `types` module uses `hgl_value_rules` for temporal values and scalar text. `hgl_test_host` uses it, and a test does: `hgl_build_tool` compares its record of the [baseline programs](architecture/runner.md#the-baseline-programs) with hgraph's. The one crate of a generated simulation with `unsafe`, in its module `memory` and in what its macro `stored!` writes | a graph of scalars and of `map`s, wired by hand in the calls that generated code will make: `Piece` is what a node implements, `Wiring` makes the `Plan` (used nodes, order, records), and an `Instance` starts, walks what is due and stops. A node with a timer holds a `Scheduler`, an `Alarm` or, as a source, a `Wakes`; one that switches its inputs on and off holds an `Activity`, by which its record runs the body or not; `Sched` keeps the hints of a run and chooses the next cycle; `Run` is one graph with its `Sched`. A run is given its clock, its log and its store (`Given`), which a node has as `cx.clock()`, `cx.logger()` and `cx.global_state()`, and its bounds (`RunConfig`). With the feature `work-counts`, off in a production build, `Run::work` says how many nodes and members it walked. A failure or a panic ends the one instance (`Instance::end`), so it needs `panic = "unwind"`. A `Link` reads another node's output, and `Flow`, what a node answers, is the engine's own. `Wiring::map` holds a graph for each key of one to four dictionaries, and `Wiring::map_positions` for each position of as many lists that grow: its host starts, walks and stops them in frames of one `Slab`. `Wiring::replay` is a source that publishes the values of a list, each at its time: a trace. `StructWire` is a struct's connection while the graph is wired, and makes no node. A cast that it leaves open is the graph's failure (`Wiring::failure`). `Dict` is the dictionary of the slotted table, with keys of any type that has equality and a hash; a reference names an entry by a key of any such type. A node may name another output or an entry of a `Dict` (`Ref`, `Named`, `Keyed`): `Wiring::follow` and `Wiring::select` wire the one resolver of a reference, whose readers are plain, and a member of a `map` wakes only for the keys that it selects. References are to scalars only. Other nodes that hold graphs: the branches of `Wiring::if_else`, `if_then` and `switch`, the child of `Wiring::capture`, and the members of joined meshes in `Wiring::mesh`, which is wired by hand alone (#3904, #3905). The [design](design/hgl-rust/DESIGN.md) |
| `hgl_io` | Real-time loop for a hand-wired `hgl_engine` run (#3578). A simulation links neither this crate nor its dependencies. | One wait, a bounded batch of socket completions, one pass over ready tasks, then at most one cycle. Linux uses `io-uring` for submission, waits and synchronous cancellation. `socket2` creates unconnected sockets and disables linger on admission. `libc` supplies wall timers, flags and error numbers. `mach2` supplies macOS Mach ports for calendar change notifications. Only `kernel.rs` uses unsafe code, in at most 650 lines; two tests check both (#5621). If the kernel refuses these facilities, or on other systems, `mio` provides nonblocking sockets and one readiness wait (epoll or kqueue). Run `cargo run -p hgl_io --example loopback` by hand. |
| `hgl_net` | What two processes that share services do with each message, time and loss, in `runtime/rust/net` (hgl_std#127). It is no stage, only its tests use other crates, and it has no socket, clock or thread of its own. |
| `hgl_net_tcp` | Nonblocking TCP for the engine loop on Linux and macOS | The [two-process example](design/hgl-rust/tcp-pair.md) wires `hgl_net` sessions to the single wait in `hgl_io` on a hand-built `hgl_engine` graph. The [manual trial](design/hgl-rust/tcp-trial.md) drives `hgl_net` and counts requests with `hgl_alloc_count`. |
| `hgl_alloc_count` | Allocation counts and peak requested heap bytes, in `runtime/rust/alloc_count`. For tests only, with the `unsafe` that an allocator needs. |
| `hgl_net_shm` | [The prototype two-process byte carrier](../runtime/rust/net_shm/README.md) below `hgl_net` (#3548). Only `mapping` uses `unsafe`. Only tests depend on the protocol. |

A crate is created when its stage is built, not before.
[rules.md](rules.md) lists each rule of the specification against the stage
that implements it.

## Documentation

`hgl_doc` reads written interfaces from the analysed program. The
analyser supplies source spans and classified names for signatures
and links. The parser's SDOC layout functions read comment text to
identify sections and HGL fences. The stage uses the lexer to highlight
fenced code in the [HTML reference](documentation.md). It also writes the
JSON API model. Both are leaves of the pipeline (SDOC-6).

## Diagnostics

A diagnostic is an error, which rejects the source, or a warning, which
does not (ERR-1). The catalogue lists a warning by its code alone
(`catalogue::WARNING_CODES`): it is printed `warning[code]`, `hgl check`
counts it after the errors, and no `# expect-error` names one (ERR-10).

A diagnostic has a category from the specification's list, a code, a primary
location, and the rule it enforces. The list's `build` is for
infrastructure, a transpiler's report of what its target does not write
among them: it is no source category, and no annotation names it. It may point at related places as
well, such as the first of two declarations. A code is *catalogued* (it appears in the
specification's catalogue) or *local* (the specification rejects the
condition but names no code). A third kind is *listed*: the code an `expect`
line of the program lists, where a call is rejected with it (FN-20). A
catalogued code may satisfy `# expect-error`, and so may a listed one
under `constraint` (TST-12). Every lexical code is catalogued. The parser
reports the catalogue's one code for the grammar, `syntax.expected_token`,
and its two for documentation comments, `doc.unattached` and
`doc.repeated` (SDOC-1). Its one local code is `syntax.nesting_limit`:
the compiler bounds nesting. Source loading has `module.owner` (LIB-16)
and `import.undeclared_library` (LIB-12), for the
[module names of a library and the libraries a `use` may name](architecture/cli.md#project-roots). The analyser lists its local codes in
`hgl_analyser::codes::local`. They are `schemas.form` (GEN-10), `requirement.callee` (GEN-3, GEN-16),
`generic.choice_limit` (GEN-14),
`generic.length_limit` (GEN-10), `range.passes` (CTRL-16), those of
[services and adaptors](architecture/analyser.md#services-and-adaptors)
(hhenson/hgl_spec#479), and two warnings of the
reading of brackets that ends with #4064, `operator.sequence_reading` (GEN-5g)
and `sequence.braces_expected` (EXPR-9).
`generic.choice_limit` bounds overlapping parser alternatives during lowering. `generic.length_limit` bounds the search for lengths of
the type packs spread in a list of generic arguments: 10,000 failed tries
for each application. `range.passes`
bounds the passes of a graph's constant range that are read one by one, at 4096,
and those in which a list's index is checked, at 1,048,576. The separate
`reading.limit` (EXPR-5) is catalogued. The commands that check or build
a program report two of their own for its rejection cases
(`hgl_driver::checked`): `annotation.invalid` (TST-12, TST-14), and
`annotation.unmet` (TST-13), in the annotation's category. Two more,
`denied.debug_print` and `denied.missing_docs`, are reported only where
[`--deny`](architecture/cli.md#checks-a-project-can-switch-on) asks for them.
An expression that takes its type from its place is read again as
each candidate's parameter it is tried as, and those readings nest.
Each statement read where no expression is, each
declaration of a node and each body written as one expression may read
10,000 expressions again, and 16 more for each node of its syntax; one
that needs more is rejected, and what is read before it changes
nothing. Its tests check each diagnostic's category and code against
the catalogue, or that list.
`crates/hgl_lexer/tests/spec_tables.rs` compares the lexer's codes, reserved
words and symbols with the pinned chapters, so a pin that changes one of
them fails a test.

Where two catalogue rows could cover one condition, the specification
names one (LEX-12, LEX-25):

| Condition | Code |
| --- | --- |
| Text block that reaches the end of the file | `string.unclosed` |
| Empty zone component, as in `@[Europe//London]` | `date_time.invalid_zone` |
| Backslash directly before a line break in a text block | `string.unknown_escape` |

## Transpilers

A transpiler is a crate that depends on the analysed-program crate, the
lowering crate and the diagnostics crate, and on no other transpiler. `hgl emit --target NAME
--out DIR` selects one by name and writes what it gives. The front end
does not change, and no stage before a transpiler is told which target is
chosen. There are two:

| `--target` | Writes | State |
| --- | --- | --- |
| [`hgraph`](architecture/hgraph.md) | C++ against hgraph | The default of `hgl emit`, `prepare`, `build` and `run` |
| [`hgl-rust`](architecture/cli.md#the-hgl-rust-target) | Rust against `hgl_engine` | Experimental: `test` and `emit` alone. The help and the list of possible values leave it out |

`hgl test` runs executable cases only where `--target` names a target.
`--target unknown` is a usage error, `error: invalid value 'unknown'
for '--target <TARGET>'` with the values that are listed, status 2, and nothing
is read.

`hgl_lower::Lowered::of(program, limits, diagnostics)` makes one `Lowered` from
the analysed program under the command's `hgl_lower::Limits`, the callable limits
(FN-17) and the returning passes (CTRL-5), and a
transpiler takes it in place of the program. A target's driver makes it
under the limits in the command's arguments and hands it over; the transpiler
does not make instances or readers itself.

`hgl check`, and `hgl test` without `--target`, emit no target code, but some
rules are judged as lowering makes the graphs (ERR-10, SVC-11, MESH-10). Both
call `hgl_lower::limits::check` with the command's
[limits](architecture/cli.md#limits-of-lowering):

- `hgl check` reports the errors of lowering and its warnings, so it rejects a
  program with a run that is not admitted.
- `hgl test` shows the warnings of lowering and drops its errors: it runs no
  executable case.

No target has limits of its own: a command for one lowers under the same
options, so what `check` accepts under some limits a target lowers under the
same ones. The defaults are written once, in `hgl_lower::Limits::DEFAULT`.

A transpiler is given a program the analyser accepted. What it cannot
write is no fault of the source, so it is reported in the category
`build`, which no `# expect-error` names, with a code of the target's
own. `hgl emit` then writes nothing: half a program is of no use to run.
`hgl test --target NAME` does run on such a program the tests that need
nothing the target reported.

## Planned order

1. Lexer (done).
2. Parser for every grammar in the specification (done); formatter (in part).
3. Analyser: modules, declarations, imports and `hgl check` (done);
   `# expect-error` matching and `hgl test` for rejection cases (done);
   name resolution (done); the checks the parser left (FN-8, NATIVE-3;
   done); the typed bodies of functions and tests (in part).
4. Transpiler for C++ on hgraph (in part); `hgl test` and `hgl run`
   on it (done for what the target writes); the forms the rest of
   core's conformance cases need.
5. Wider language coverage; optimiser passes; a second transpiler, for Rust
   (in part).

## Specification pin

`spec/hgl_spec` and `spec/hgl_core` are submodules. Their commits are the
specification revision this compiler implements. Tests read HGL from them;
no test depends on a file outside this repository.

`hgl_build_tool check-rule-heads --nested-dir spec PATH...` checks raw
Markdown, including code, for malformed or duplicate rule heads. Give files
or directories. At a repository boundary only the named subdirectory is
read. Exit 1 indicates bad heads and 2 an input error. The rule table shares
the heading parser and also checks visible Markdown spans. To compare with
the pinned script while it exists, run
`RULE_HEAD_ROOT="$PWD/spec/hgl_core" cargo test -p hgl_build_tool --test scripts rule_heads_match_python_on_pin_and_hidden_fault -- --ignored`.

`hgl_build_tool check-conformance ROOT LAYOUT` reads suite roots, fixed
module names, chapter directories and the revision checkout from TOML.
[The comparison fixture](../crates/hgl_build_tool/tests/fixtures/conformance.toml)
shows the layout. Paths in it are relative to `ROOT`. The driver reads
the sources, `hgl_parser` supplies declarations and comment tokens,
`hgl_source` maps byte spans to lines and the runner identifies rejection
owners. The command checks placement and metadata without running cases.
Use `--map FILE` to write the derived map, `--map -` for JSON on stdout,
or `--check-map FILE` to detect a stale map. The former committed map
must stay absent. The command checks placement at every source path and
refuses dangling output links. Exit 1 indicates a validation failure and
2 an input or output error. To compare with the pinned script, run
`CONFORMANCE_ROOT="$PWD/spec/hgl_core" cargo test -p hgl_build_tool --test scripts conformance_matches_python_on_pin_and_unknown_rule -- --ignored`.

`hgl_build_tool check-spec-accepted CHAPTERS MANIFEST --core-dir SOURCES [--hgl HGL]`
reads Markdown pages directly in CHAPTERS. JSON `fragments` keys use the
directory name, page and one-based selected fence number, as in
`pages/example.md#2`. A scope supplies prefix and suffix lines and a body
of declarations, statements or expressions. Each example goes through
`hgl check --json`. Unsupported examples must still fail with exactly
the listed codes and fragment lines. When `supported_excludes` lists
lines, a second check must pass without them. Exit 1 reports a mismatch
and 2 an input or compiler invocation error. From the workspace root,
compare with the pinned script using `CONFORMANCE_ROOT="$PWD/spec/hgl_core" HGL_BIN="$PWD/target/release/hgl" cargo test -p hgl_build_tool --test scripts accepted_matches_python_on_pin_and_rejected_module -- --ignored`.

On Linux and macOS, `hgl_build_tool check-run-output EXPECTATIONS DIR... --core-dir SOURCES [--hgl HGL] [--keep BUILD]`
reads the test declarations directly in each directory. It gives the owning
files and selected names to `hgl test --target hgraph`, then runs each kept
case alone with a 120-second limit. It uses `hgl_hgraph::test_stem` to find
the executable even on case-insensitive filesystems.
Use `--no-build --keep BUILD` to replay without source directories.
The JSON object maps `module::test` to `stdout`
and `stderr` lists. Each line ends in LF. A two-line array allows either
order at that position. Exit 1 reports a build, case or byte mismatch and
2 invalid expectations or options. With the SDK environment set, compare
from the workspace root using `CONFORMANCE_ROOT="$PWD/spec/hgl_core" HGL_BIN="$PWD/target/release/hgl" cargo test -p hgl_build_tool --test scripts run_output_matches_python_on_pin_and_wrong_line -- --ignored`.

## Dependencies

An established tool is preferred to hand-written code. A tool that cannot do
the job the way the design needs is dropped.

`scripts/test-workspace.sh` uses `jq` to find the runner executable in
Cargo's JSON output, including when the build uses a custom target directory.

| Crate | Used by | For |
| --- | --- | --- |
| `clap` | `hgl_net_tcp` trial, `hgl_cli`, `hgl_targets`, `hgl_build_tool` | command-line parsing and help text, with `HGL_PROGRESS` read as `--progress` |
| `serde` | `hgl_driver`, `hgl_hgraph_driver`, `hgl_rust_driver`, `hgl_doc`, `hgl_runner`, `hgl_build_tool`, `hgl_release_notes` | documentation, generated source records, built test records and release metadata |
| `serde_json` | `hgl_net_tcp` trial, `hgl_cli`, `hgl_driver`, `hgl_hgraph_driver`, `hgl_rust_driver`, `hgl_doc`, `hgl_build_tool` | TCP trial results, test outcomes, check diagnostics, progress events, API documentation, native build records, what Cargo says of a build and release metadata as JSON |
| `blake3` | `hgl_driver`, `hgl_fetch`, `hgl_build_tool`, `hgl_hgraph_driver`, `hgl_rust_driver`, `hgl_doc`, `hgl_cli`'s tests | content fingerprints for locked library trees and native build reuse, cleanup of generated Rust sources and stable filenames for long documentation module names |
| `regex` | `hgl_build_tool` | release path, binary and raw rule heading checks |
| `sha2` | `hgl_build_tool` | SHA-256 fingerprints for the native release cache |
| `toml` | `hgl_manifest`, `hgl_build_tool`, `hgl_release_notes`, the tests of `hgl_analyser`, `hgl_rust`, `hgl_rust_driver` and `hgl_source_checks` | the manifest, source ranges for edits and the lock file, workspace version, pin check paths and Core conformance inventory; the manifests of a generated Rust program; the lists of the analyser's corpus tests; in `hgl_source_checks` the analyser's layer table ([layers](architecture/analyser-layers.md)), the manifests that `hgl_format` reaches and the order of the build steps |
| `codespan-reporting` | `hgl_diagnostics` | source excerpts and underlines in rendered diagnostics |
| `strsim` | `hgl_diagnostics` | the edit distance between an unknown name, also a rule or code given to `hgl explain`, and the one that was probably meant |
| `ctrlc` | `hgl_hgraph_driver`, `hgl_build_tool` | handles stops during preparation, native builds, application execution and packed tests |
| `nix` | `hgl_hgraph_driver` on Linux and macOS, `hgl_cli`'s tests on Linux, `hgl_driver`'s tests on Unix | passes the build lock to native jobs and sets the parent-death signal on Linux. Tests observe lock opens with inotify on Linux, block signals, check that a child was reaped, and limit a child’s file size to test a record write error |
| `nix` | `hgl_build_tool` on Unix | measures user and system CPU time for the SDK pool or each serial job, makes the named pipe to which a test program writes the times of its tests, opens the lock of a conformance pack without following a link, and opens its files without waiting at a named pipe |
| `wait4` | `hgl_build_tool` on Unix | measures the processor time of each test program, where others run beside it |
| `nix` | `hgl_net_shm` | maps the rings, checks file ownership, seals the Linux backing file and shuts down the socket on refusal. Tests poll for wakes and measure processor time |
| `rustix` | `hgl_net_tcp`, `hgl_build_tool`, `hgl_hgraph_driver` on Linux and macOS | polls a running application's output and counts what is left of it at its end; safe nonblocking connect, socket limits, readiness, process CPU time, packed harness signals, host clock ticks and inotify in the Linux gate tests |
| `tempfile`, `rustix`, `libc` | `hgl_engine` decisions bench on macOS and Linux | create a private temporary file, check and map its extent, detect a closed results pipe and read the raw monotonic clock for [D4](design/hgl-rust/DECISIONS.md) |
| `easy-ext` | `hgl_analyser` | writes the trait of an `impl` block that a later layer has for a type of `hgl_program`: Rust takes a method of a type itself only in the type's own crate |
| `petgraph` | `hgl_program`, `hgl_analyser`, `hgl_lower`, `hgl_rust`, `hgl_source_checks`'s tests | the graph of imports, the order that a module's error codes are worked out in and the groups of modules in a cycle; the structs above a struct; cycles in candidate ranking (GEN-41) and among the adaptors of a run (SVC-39); the functions that call each other, which are written in one crate; cycles among the analyser's units |
| `stacker` | `hgl_program`, `hgl_analyser` | more stack where testing a requirement, which tests its candidates' requirements in turn, runs low, where the constant reader follows what a `requires` gives an option, and where the body builder nests deeply |
| `rowan` | `hgl_parser`, `hgl_program` (the body builder only) | the lossless syntax tree: nodes, tokens, byte ranges, traversal; the builder walks it once to make the core (#1254) |
| `pulldown-cmark` | `hgl_parser`, `hgl_doc`, `hgl_cli`, `hgl_build_tool` | CommonMark fenced block ranges and HTML rendering of documentation comments; the links and bold text that `hgl explain` prints without their marks; the code blocks that rustdoc tests (#5379); the fences, headings, links and tables of a checked document ([examples](examples.md)) |
| `unicase` | `hgl_doc` | compares the labels of link references with their case folded, as `pulldown-cmark` does with it |
| `shlex` | `hgl_hgraph_driver`, tests of `hgl_cli` and `hgl_build_tool` | split CMake link flags, checked document commands, and commands read by the native exclusion check into shell arguments |
| KaTeX and Mermaid | `hgl_doc` | Vendored browser renderers for offline formulas and diagrams |
| `tempfile` | `hgl_net_shm` on macOS, `hgl_cli`, `hgl_hgraph_driver`, `hgl_rust_driver`, `hgl_build_tool`, `hgl_fetch`, `hgl_driver`, `hgl_inputs`'s, `hgl_manifest`'s and `hgl_release_notes`'s tests | private unlinked ring storage on macOS, temporary files and atomic staging for JSON results, documentation, builds, releases, fetched library trees, the lock and tests |
| `walkdir` | `hgl_fetch`, `hgl_inputs`, `hgl_driver`, `hgl_hgraph_driver`, `hgl_build_tool`, `hgl_source_checks`, the tests of `hgl_cli` and `hgl_rust_driver` | library inventories, source discovery, tree digests, SDK and release-tree inspection, checked-document discovery, the line limits, the CLI source guard and the list of hgraph's records |
| `same-file` | `hgl_driver` on Windows, `hgl_hgraph_driver` outside Unix, `hgl_build_tool` | compares open test records with host results, checks outputs for aliases of discovered inputs, and tells the files of a conformance pack apart. The hgraph driver uses device and inode numbers on Unix. |
| `shared_child` | `hgl_driver` | waits for a test executable in one thread while its time limit or the interrupt handler can end it from another. Its timed wait is left out: it needs SIGCHLD unblocked |
| `dirs` | `hgl_hgraph_driver`, `hgl_rust_driver`, `hgl_fetch` | the user's cache directory, where the targets' builds and the fetched library trees are kept |
| `which` | `hgl_hgraph_driver`, `hgl_cli`'s tests | the programs the hgraph target builds with, found on the `PATH` |
| `object` | `hgl_hgraph_driver` | checks that hgraph's ELF and Mach-O libraries built for debugging are whole before a debug build links them; reads the names a provider's object defines |
| `proc-macro2` | `hgl_analyser`, `hgl_hgraph` and `hgl_source_checks` tests, `hgl_build_tool` | lexes Rust source for the boundary checks (#1552, #1656, #3097) and supplies source line positions for edited test functions (#4461) |
| `syn` | `hgl_analyser`'s and `hgl_source_checks`'s tests, `hgl_build_tool` | parses Rust source to check the layers of `hgl_analyser` and `hgl_net` (#1957), to find items that would hide a `WrittenForm` tag (#1552), locates test function bodies for Ready (#4461), tells tests from source in a changed file (#5287) and follows test modules across packages (#4900) |

The hgraph target's build driver runs programs, not crates: GCC 15 or
later on Linux or Apple clang 21 or later on macOS, `ninja`, `cmake`
(once for each SDK) and, on Linux, `ld.lld` where it is on the `PATH`;
see [hgraph](architecture/hgraph.md). The hgl-rust target's runs `cargo`.

The test pack uses Cargo's test artifacts, Git's tracked sources and `tar`
with gzip compression. By default it includes the workspace and doctests.
For a pull request, `pack-tests --pull-request` can select list
checks and changed harnesses from Cargo metadata and Rust module paths, those of a
literal `include!` too.
A changed file of `runtime/` selects the programs that embed, carry or open it,
by the list in `list_checks/runtime_readers.rs`, which a list check compares
with the sources file by file; for the files that `hgl_hgraph` and `hgl_rust` carry,
with the lists that their build scripts wrote. A runtime package's manifest or build
script also selects the test programs of the package and of each that depends on it.
Missing bases and uncertain selections keep the programs of the whole workspace, and
where the changed paths are not known its doctests too. The last line of the step
then starts with `Full test pack:` and names the file or other cause. Otherwise
doctests are packed only for a package that has some, in its sources or in a file that
its documentation includes, and of which one of these, the manifest or the build script
changed (#5379). The pack also has
Cargo's metadata, for the tester has no Cargo: without it the step fails and makes no
pack. It lists the removed paths apart from the others, so that a source taken out of
an example still runs the case of its document. The manifest records the kind. Only
pull-request checks accept a small pack. The builder does not see author-requested
names, so a missing program fails its check.
`test-changed` runs the edited tests, then the others of the changed files.
A test that only lost lines is edited too. So is one that a macro makes, where
the change is in the macro's row with its name (#5943).
It runs no ignored test, and its log names each edited one that it leaves out (#5821).
Where such a test's place in the source is not known, the log lists it apart,
as one that may be edited, if an edited function has its name.
A test that reads a changed HGL program and needs no Cargo counts as edited, as does
the audit of `unsafe` for a changed source of the engine or `hgl_io`.
`test_pack/changed/embedded.rs` finds those that embed an HGL program with `include_str!` or
`fixture!` (#5927). `READERS` in `test_pack/changed/inputs.rs` lists those that open files
when they run, also for a removed program (#5637, #5687).
A change of source in `crates/*/src` adds that crate's own unit tests, those of
the nearest modules first (#5287).
Unit tests that left `src` for a program of their own count too: `UNIT_PROGRAMS`
in `test_pack/selection.rs` names it, as `tests/lower/` of `hgl_lower` (#5601).
A change under `runtime/` can start the step too, but adds no such tests:
editing `runtime/rust/src/capture.rs` does not select those in `capture/tests.rs`.
`HGL_CHANGED_CRATE_TESTS` bounds the unit tests when the pack is built: 2,000 by
default, and the step counts those left out. With 0 none is looked for, so none
is counted. A test passes only with a result under its name (#5874). The step
fails without a base, where a program's tests were not listed in time, and where
a planned test has no result at its limit of seven minutes (#5877).
After the temporary pause, restore `train` on the full producer, list checks
and kept runtime, set `OCCASION` in `crates/hgl_build_tool/src/pr_steps.rs`
and the `on` of `runtime-changed-test`, `pr-rust-cases` and `pr-compare-emit`
back to `pull-request`, and do the same in `list_checks.rs`. Also remove `on`
from `source-checks` and add `needs = ["step:source-checks"]` back to `clippy`
in `recipe.toml`. Run `cargo run -p hgl_build_tool -- generate-pr-steps`
to add the pull-request steps to both recipes. Repeat after editing their
source steps or the engine's tests in `inert`. This copies the limits, filters
and commands from the full steps and changes the trigger, archive, flags and
step references. It also makes `macos-runtime-changed-test` of
`runtime-changed-test`.
On Linux its SDK steps link with the Rust toolchain's
lld, which the pack carries. The offline tap test uses `zip` to make a bottle fixture.

The hgraph target's runtime library, `runtime/hgraph`:

| Dependency | For |
| --- | --- |
| hgraph's C++ SDK, its runtime and wiring libraries | the graph, node, type and runtime layers the library and generated code are built on |
| fmt, spdlog, simdjson | hgraph's own dependencies without Arrow: fmt's and spdlog's headers are in hgraph's, and its runtime library needs both when it runs. Its date/tz library is its own pinned release, built into it |
| Abseil 20260817.0 | `absl::Cord`, for `bytes` in blocks (#2823), in `runtime/hgraph/src/bytes.cpp` alone. The files it needs are carried in `runtime/hgraph/third_party/abseil` and compiled into `libhglrt`, which exports none of their names |
| GCC 15 or later on Linux, Apple clang 21 or later on macOS | C++23, and the standard library the SDK links: libstdc++, or the system's libc++ |
| CMake, Ninja | building the SDK and the library |
| micromamba, conda-forge | making the dependency prefix where there is none |
| doctest | the library's unit tests |

Hand-written where no tool fits:

- The lexer. Durations, temporal literals, "reject the whole literal, never
  split it" and exact error spans do not fit a generated scanner's
  regular-expression table.
- Line lookup. `codespan-reporting` splits lines on LF only, so it is given
  the compiler's own line index through its `Files` trait.
- The parser. Line breaks that count by position, names that are keywords by
  position, and `name<...>(...)` read two ways (GEN-14) do not fit a parser
  generator's grammar file, and recovery after an error is easier to keep
  exact by hand. The tree it builds is `rowan`'s.

## Toolchain

`rust-toolchain.toml` pins the current stable Rust, so everyone and CI build
and lint with the same release. Dependabot proposes the next Rust release,
crate updates and workflow action updates weekly
(`.github/dependabot.yml`). No minimum supported Rust version is declared.

