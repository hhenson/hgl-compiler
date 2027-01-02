# CLI

## Project roots

With no roots, `check`, `test`, `build`, `run`, `doc` and `emit` search upward
for the nearest `hgl.toml`. The search skips a missing file. If lookup fails,
the command names the path and exits 2 before reaching an outer project.
Giving a file or directory bypasses the search and all manifest checks (LIB-12).
See the [generic stats example](../../examples/generic-stats/README.md).

- Each manifest supplies its own `source` directories (LIB-6). Only `test`
  adds the project's `tests` and libraries marked `test` in the lock.
  A library contributes only its `source`. After the dependency checks,
  source discovery resolves links in each selected root and its manifest
  directory. It rejects a root outside that directory or a root that is not
  a directory, naming the manifest and key. It keeps the original spelling.
  An `hgraph` build discovers under its workspace's lock, so a rejected root
  [withdraws the previous build](hgraph.md#the-build-driver) as other failures do.
- Before source discovery, the CLI checks `hgl.lock` against both project
  tables and each path library's dependencies (LIB-10). Projects with no
  dependencies can omit the lock. A path entry uses the local directory.
  Other entries use the locked commit in the library cache (LIB-11).
  Each library's own `[dependencies]` are held to the lock too (LIB-9).
  They are read from the project outwards, those in the cache first, so a
  tree is fetched only where a manifest already checked names it.
  A stale or required but missing lock calls for `hgl fetch`.
- A locked tree that is not in the cache is fetched at the commit the lock
  holds, never at another, and a line on standard error says so unless
  `--quiet` is given (LIB-11). Only a tree the command reads is fetched, and
  nothing in the project is written. With `--offline` the command stops and
  calls for `hgl fetch`. `hgl_fetch::locked` does this for every command here
  and for [`hgl libraries`](#listing-libraries).
- Each module of a library is the library's name or begins with it and a dot:
  `pricing` has `pricing.curve` and not `pricingx.curve` (LIB-16). The
  project adds no module, part or test to those names, also where the library
  has no source file. A project with a
  `[library]` table is held to its own name in its `source` and not in its
  `tests`. A breach is `module/module.owner`, a local code, at the path of
  the `module` line. Roots given on the command line are not checked.
- A `use` names a module of the file's own manifest, of Core, or of a library
  in that manifest's `[dependencies]` (LIB-12). A file under the project's
  `tests` may also use those in `[test-dependencies]`, also where a `source`
  root reaches it. That the build has the
  library through another manifest is not enough: the refusal is
  `module/import.undeclared_library`, a local code, at the path in the `use`,
  and it names the library, the manifest and the entry to write. Nothing else is
  checked, so a value of a type from an unnamed library is used where a named
  library's function gives it. Roots given on the command line are not checked.
- Each root carries its tree: the manifest's directory, the library's name
  where it has one, and whether it is the project, a path library or a
  fetched one (`hgl_inputs::tree`). Discovery gives each source file the
  tree of its root, and a target driver looks a tree up by file. A file two
  roots reach has the tree that holds it most closely. A root given on the
  command line has no tree.
- A library requiring a later compiler stops the command unless
  `--ignore-library-compiler` is given (FND-12, LIB-13). Project refusals
  exit 2 and go to standard error even with `check --json`.
- When the project omits `std`, an unresolved import of a `std` module
  gets one hint to run `hgl add std` (LIB-14). A refused `use` of `std` that
  the build has through a library gets it too, once for the report, and names
  the entry to write where the build has `std` from another source than
  `hgl add std` writes. JSON reports carry it
  in the diagnostic's notes.

## Target commands

The CLI uses `hgl_targets` to select a `TargetDriver` for `emit`, `prepare`, `build`,
`run`, and `test --target`. That crate owns the accepted target names,
the default driver, and the compiler version text. The interface, shared
program preparation, and reports live in `hgl_driver`. Source discovery, the
trees and progress are in `hgl_inputs`, below lowering. `build --clean`
calls the driver's `clean` operation, which clears generated artifacts
and rebuilds while holding the same workspace lock. The hgraph
implementation lives in `hgl_hgraph_driver`, and the hgl-rust one in
`hgl_rust_driver`. What both share of a test run is in `hgl_driver`: the
cases, their launch and time limit (`launch`), the results file and the
[record](runner.md#the-record-of-a-run).

The check `cli_targets` of `hgl_source_checks` reads filenames and contents under
`crates/hgl_cli/src` for `cmake`, `ninja`, `hgraph`, `hgl-rust` and `hgl_rust`,
ignoring case.

## The hgl-rust target

`--target hgl-rust` is accepted, and neither the help nor the list of possible
values names it. Its transpiler writes nodes with `when` handlers over scalars,
sets and dictionaries of scalars, windows, fixed composites and dictionaries whose
entries are such composites, and graphs with core's native arithmetic between
connections. Of a dictionary of structs, tuples or fixed lists:

- A node reads a part of an entry, an entry, each one whole in a loop or the whole
  dictionary into a local, and asks whether a part
  is valid or ticked. It writes an entry or a part of one, a whole dictionary or a
  change, passes on an input, and removes or invalidates an entry.
- A graph reads an entry by its key. Each part is a connection of its own.
- Not written: an entry as the result of a node, an `invalidate` of one part, a change
  that names what a struct lost, a read of a change's properties, a compound write of a
  part, and an entry that is a set, a dictionary or a list that grows. The test is
  `not run`, and the report names the type or the form.

Tests can run an
`eval`, compare its result with a literal
[trace](runner.md#a-trace-on-the-hgl-rust-target) or check an escaping failure.
The [plan](../design/hgl-rust/PLAN.md) tracks further forms.

| Command | What it does |
| --- | --- |
| `test` | Checks the rejection cases. Writes the program as a Cargo workspace, builds it and runs its tests; Cargo is not started where no selected test can run |
| `emit --out DIR` | Writes a workspace that `cargo build --offline` can build and `cargo test --offline` can test in `DIR` |
| `build`, `run`, `prepare`, `test --debug-build` | Say that the target does not write this yet, with status 2, and write nothing |

- **Workspace.** A generated crate for each module of which something can be
  written, one executable for the program's tests that can run, and the engine, the test host and `hgl_value_rules`, which
  `hgl` carries (`hgl_rust::runtime`), including the engine's test helpers and
  the value-rule test fixtures.
  No other crate is needed, and nothing is fetched. The driver writes the manifests.
  Each package version includes a BLAKE3 digest of the paths and contents
  written under that package. Cargo can then distinguish changed sources
  even when the file timestamps stay the same (#3439).
- **Place.** `--keep DIR`, or a directory for the program's source roots or explicit source files under
  `hgl-rust` in the cache that hgraph's builds use (`HGL_NATIVE_CACHE`). Its
  lock is held from the first write to the last test. Emitting to the same
  directory takes the same lock. Rewriting preserves the timestamps of identical
  files and removes stale generated manifests. In generated packages the driver
  removes a stale Rust source only if its path and contents match a write
  recorded in `.hgl-rust-sources.json`. Older workspaces lack that record, so
  their unrecorded sources stay in place.
- **Build.** `cargo build --offline --target host-tuple --target-dir DIR/target`,
  with `--jobs` passed on. The driver sets
  `CARGO_ENCODED_RUSTFLAGS`, which masks ambient Rust flags.
  The workspace's manifest states the whole profile. `none` and `normal` are
  Cargo's `dev` profile with generated crates at `opt-level` 0 or 2 and carried
  crates at 3. `full` is a `release` build: level 3 for every crate, link-time
  optimisation, one codegen unit and no debug assertions. Overflow checks,
  unwinding and line tables are on at each level. All but the line tables are
  also passed as `--config` options, which go before the profile's settings in a
  Cargo configuration file and before `CARGO_PROFILE_*` variables. Overflow
  checks and debug assertions are passed as compiler flags too, and for `full`
  the level and the codegen unit, so a package's own settings in a configuration
  file do not change them. In a `dev` build such a package setting can still
  change a crate's level and codegen units.
- **Rust.** The oldest is the one that `rust-toolchain.toml` pinned as `hgl` was
  built, the `rust-version` of the carried crates. A newer one is accepted.

Where the build fails, each test is `not run`, with status 2, and the reason:
there is no `cargo` on the `PATH`; the Rust found is older than the oldest one;
or the code that `hgl` wrote does not compile, which is a fault of `hgl`, with
the workspace's path and the compiler's errors.

## Preparing providers

`hgl prepare [--target NAME]` writes the provider files for the project's
native value functions, adaptors and types (NATIVE-4, NATIVE-6, NATIVE-7,
SVC-30) under `native/NAME/` beside `hgl.toml`.
A module declaring only `native type Wire { number: i64 }` gets a provider
too. The command finds the project as `build` does, reads the same roots,
checks the program, and needs no C++ compiler and no
SDK. [Providers](../hgraph-target.md#providers) says what the files hold.

```text
$ hgl prepare
written    native/hgraph/std/text.hpp
written    native/hgraph/std/text.cpp
```

| File | What happens |
| --- | --- |
| A module's header, absent, or marked and different | Written |
| A marked header that already matches | `unchanged`: not written again |
| A header without the mark | `refused`: the author's file is kept, no source is made for it, and the status is 2 |
| A module's source, absent | Created once, with no definition in it |
| A module's source, present | `unchanged`: never opened. A link to a file is the author's too |
| Anything else in a file's place, such as a directory or a link for a header | `refused`: kept, with status 2 |
| A marked header no module needs any more | `unneeded`: named and left in place |

- Only the project's own tree is written, and searched for old headers. A
  directory in it that is a link, has its own `hgl.toml` or is the library
  cache is not its own. A path library with a provider to write is named: run
  the command there. A fetched library's tree is never changed (LIB-11).
- Two names that differ in case alone are one file on some systems. Two
  modules' paths that do, or a path and an entry already there, are refused.
- A root given has no manifest to write beside, and is refused (LIB-12).
- A native of the roots `build` reads that the target does not write yet is a
  warning, and the rest of its module is written. One declared only under
  the manifest's `tests` is not read. A rejected program writes nothing,
  with status 1.

## Progress

`hgl check`, `test`, `build` and `run` show their progress on standard
error (#1941). A phase is marked where it happens through
`hgl_inputs::progress`; the CLI's `progress` module chooses the form and
draws it. Standard output is unchanged.

| Phase | Name | Counts |
| --- | --- | --- |
| Reading the sources: discovery, reading, lexing, parsing | `reading` | files; modules declared |
| Analysis, and the rejection cases of a test run | `checking` | |
| Lowering and writing the target's sources in memory | `lowering` | |
| Finding the target's runtime library for the toolchain, waiting for another run making it, or building it once | `runtime` | |
| Writing the sources and the build plan into the workspace | `generating` | translation units |
| Compiling | `compiling` | units: done, total, running |
| Linking | `linking` | executables: done, total, running |
| Running an application | `running` | |
| Running test cases on the target | `testing` | cases |

`--progress FORM` (or `HGL_PROGRESS=FORM`; the option wins) chooses the
form. The variable is read only where the option is not given, and only
by a command that shows progress; an unknown value is then an error. `--quiet` (`-q`) shows none; diagnostics, results and the exit
status are unchanged.

| Form | What |
| --- | --- |
| `auto` | The default: `json` where the command writes JSON to standard output (`check --json`, `check --open-calls`, `build --format json`, `--debug-build`), else `live` where standard error is a terminal and `TERM` is not `dumb`, else `plain` |
| `live` | One line drawn again in place as the phase advances; each finished phase's line stays. A running application's phase has a line of its own, since the application writes to the same terminal |
| `plain` | A line when each phase ends, and one every ten seconds while a phase goes on, for an IDE's console or a CI log |
| `json` | JSON events, one object per line |
| `off` | None |

A plain line ends with the phase's time; a line printed while the phase
goes on has `...` after its name. The last line is the summary: files,
modules, diagnostics, units compiled and up to date, or that the whole
build was reused, then each phase's time and the whole. Only the line of a
failed check that [names `hgl explain`](#explaining-a-rule-or-a-code) follows it.

In every form, `off` too, `hgl` says on standard error that a first stop
waits for the native tool under way, and that it waits for another command
which uses the same workspace. Both lines are a best effort. That of the stop
can be missing where the tool ends right after it. That of the workspace can
come after `hgl` has the workspace, or be missing where `hgl` ends soon after.
In the `live` form each takes the place of the line drawn, which is drawn again
below it while the phase goes on.

Build, run and test report successful checks' warnings on standard error
and count them in the progress summary. A reused native build reports
the saved warnings for its input snapshot. A closed standard-output pipe
ends output quietly and preserves the command's exit status.

```text
hgl: reading: 1 file, 1 module (0.01s)
hgl: checking (0.40s)
hgl: lowering (0.02s)
hgl: preparing the runtime library (0.01s)
hgl: generating: 2 units (0.00s)
hgl: compiling: 2 of 2 units (9.31s)
hgl: linking: 1 of 1 executable (0.52s)
hgl: done: 1 file, 1 module, 0 diagnostics, 2 units compiled, 0 reused; reading 0.01s, checking 0.40s, lowering 0.02s, runtime 0.01s, generating 0.00s, compiling 9.31s, linking 0.52s; 10.27s in all
```

### Progress events

In the `json` form each event is one line of standard error. Standard
output holds only the command's own document, such as `check --json`'s
diagnostics, so the document and the events never mix. Standard error is
shared, though: `hgl:` messages, a compiler's errors over several lines,
and what a running application logs (`run --progress json`) are on it
too, and any of those lines may start with `{`. A reader takes a line as
an event only where it parses as one JSON object whose `version` is `1`
and whose `event` is `"phase"` or `"summary"`, with the fields below;
it passes every other line on as text. The field names are stable. A
field added keeps `version` at 1; one removed or changed raises it.

A phase event, at each step of a phase:

| Field | Value |
| --- | --- |
| `version` | `1` |
| `event` | `"phase"` |
| `phase` | the phase's name, from the table above |
| `step` | `"begin"`, `"advance"` or `"end"` |
| `done` | items done, `0` for a phase that counts none |
| `total` | items in the phase, or `null` where unknown |
| `running` | items in progress, or `null` |
| `modules` | for `reading`, the modules declared, else `null` |
| `elapsed` | seconds since the phase began |

The summary, once, last:

| Field | Value |
| --- | --- |
| `version` | `1` |
| `event` | `"summary"` |
| `files`, `modules` | read, or `null` where nothing was read or parsed |
| `diagnostics` | reported |
| `compiled`, `reused` | units compiled and up to date, or `null` with no build run |
| `buildReused` | whether a whole earlier build was reused |
| `phases` | each phase run, in order: `phase` and `elapsed` seconds, summed where it ran twice |
| `elapsed` | seconds from the first phase to the end |

A phase may run twice: `run --arg` reads and checks the program again
with the replacement. Linking begins as the last compile ends. A link
that ends while units still compile is counted when linking begins, and
its time is in the compile phase's. A compile counts toward `done` when
it ends, failed or not; only one that succeeded counts among the units
compiled. Where a compile has failed, linking still begins as the last
compile ends, and counts the links Ninja still runs, maybe none. Where
Ninja's
dry run fails, the totals are unknown: the build is one `compiling`
phase with no `total`, and `reused` is `null`.

## Limits of lowering

How much lowering may write out for a program is the command's to say
(FN-17, CTRL-5). The defaults are `hgl_lower::Limits::default()`. An instance
here is the copy of a function made for the functions it is given.

| Option | Default | Bounds |
| --- | --- | --- |
| `--instance-size-limit` | 200000 | The nodes one instance copies |
| `--instance-total-limit` | 2000000 | The nodes all instances copy |
| `--instance-depth-limit` | 512 | The nesting of an instance's body |
| `--instance-growth-limit` | 64 | Earlier requests of one chain for the same function, each given a shallower function for the same parameter than the request at hand |
| `--returning-passes-limit` | 128 | The passes of loops that return in one graph, each counted once for every path that writes it, and apart from them the extra copies of what follows its branches |

`check`, `test`, `emit`, `build`, `run`, `dump-lowered` and `dump-typed-bodies`
take them, and lower under them with a target and with none: a target's driver
is given them in `LimitArgs::lowering`, or as an argument of
`TargetDriver::emit`. No target has limits of its own. Raising the depth or the
passes gives the command more stack.

## Build jobs

`hgl build`, `hgl run` and `hgl test`, the commands that can compile
generated code, take `-j N`, or `--jobs N`: N compiles at once at most, of C++
or of Rust as the target writes, where N is a whole number from 1. Another
value is a command-line error, with status 2.
`check`, `emit`, `prepare` and the other commands compile nothing on any
target and do not take it. `test` with no `--target` takes it and builds
nothing.

| Target | Compiles at once without `--jobs` | Test executables at once without `--jobs` |
| --- | --- | --- |
| `hgraph` | `CMAKE_BUILD_PARALLEL_LEVEL`, where it is set and not empty. Otherwise Ninja chooses, about one job for each core | The same variable, otherwise one for each core |
| `hgl-rust` | Cargo chooses, by its own settings. `CMAKE_BUILD_PARALLEL_LEVEL` is not read | One for each core |

- It bounds everything one command builds at once. On hgraph that is the
  runtime library, built once for each toolchain, and then the program's
  modules, tests and applications. On hgl-rust it is given to `cargo build`.
- `test` also runs at most N test executables at once.
- It is no part of a build's identity: another number builds nothing again.
- It is not a limit across commands: two commands run at once each take N.

## Native optimisation

Use `--optimise <LEVEL>` with `hgl build`, `hgl run` or `hgl test --target TARGET`.
The levels are `none`, `normal` and `full`. Builds and application runs default
to `normal`. Running tests defaults to `none` to keep compile time down.
Use `hgl build --tests` to keep a compiled test inventory at the build level.

Debug builds use `none`. A different level together with `--debug-build` or
`hgl build --debug` is a command-line error. The level is a command-line
setting and applies to the generated program.

The native cache distinguishes levels. In hgraph, a directory named with
`--out` or `--keep` retains the existing workspace layout and rebuilds affected
artifacts when used at a different level. Use a separate directory for each
level to keep multiple builds explicitly.

## Precompiled C++ header

By default, `hgl build`, `hgl test --target hgraph` and `hgl run` precompile
the runtime header once per toolchain and optimisation level. A large build can also precompile
the generated Core header once in the workspace. Use `--no-pch` to skip
both when a compiler cache such as ccache bypasses those compilations.
Set `HGL_NO_PCH=true` for the same effect across commands, including commands
started by a test suite. Unset it or set it to `false` for the default.

Each mode has its own [cached toolchain](hgraph.md). Keep the setting the
same across commands to reuse a build. It has no effect on a command
that compiles no C++.

## Running an application

`hgl run ROOT... [--application PATH] [--arg NAME=VALUE]... [--config
FIELD=VALUE]...` runs an application (UNIT-14) on the target, `hgraph`
where `--target` names none: the program's one application, or the one
named. The [examples](../../examples/README.md) show runs with their output.

What starts an application "supplies its run's configuration (RUN-6),
and may replace an argument of its entry with a constant checked
against the type it replaces: what the application writes is the
default" (RUN-2). `hgl run` is what starts it, and this is the command
line it gives for both: "Compiler/runner documentation specifies CLI
options" (the program-execution chapter's core boundary):

| Option | What it gives |
| --- | --- |
| `--arg NAME=VALUE` | The argument `NAME` of the entry, in place of the application's |
| `--config start=VALUE`, `--config end=VALUE`, `--config length=VALUE` | That field of the run's configuration, core's `RunConfig`'s, over the default the application's `inject run_config{...}` gives it. An `end` given takes out a default `length`, and a `length` a default `end` (RUN-6: "An `end` or a `length` that what starts an application gives replaces a default of either"); both given are the run's, which refuses them (`run.end_and_length`) |

The value is HGL, one expression on one line. `hgl_driver`'s `replace`
puts it, in parentheses, in the application's text: an argument in the
run statement, in place of the value the application wrote for that
parameter or by name where it wrote none; a field in the braces of the
application's `inject run_config`, in place of its default or after
them, or in an `inject run_config{...}` written before the run
statement where the application has none. The program is then read
and checked again as if the application had written that, so the
analyser holds each to every rule it holds what is written to, and no
stage knows of replacements. `run_config` then reads the configuration
as supplied (RUN-6).

```text
inject run_config{length: 3s}                  the application
eval counted(upto: 3)
--arg upto=5 --config end=@2026-01-02T00:00:00Z
inject run_config{end: (@2026-01-02T00:00:00Z)}
eval counted(upto: (5))
```

A name the entry or the configuration has not, a name given twice, and
a value that is not one expression are refused before the second read.
The value is read as it is put, between its parentheses, where `.buy`
is a member of the enum the place expects; `3, 4` and `3) + (4` are not
one expression there. An error of the second read is reported in the
application's file, with the statement as it was checked. The type a
replacement is checked against is the one it replaces. The generic
arguments an entry's call infers, `<i64>` for `echo(value: 3)`, are
written after the entry's name for the second read, so a replacement
is read as the argument it replaces was expected: `.sell` is a member
of the enum the call made `T`, `3` is the `f64` it made it, and
`"text"` is no `i64`. A named type can use a module alias from the
application, such as `m::Side`. The arguments are left out where the
application, with them written and nothing replaced, does not read as it did. In either case, where the call with the replacements is
of another entry than the application's, or of the same one with other
generic arguments, the program is rejected.

The target writes the application and runs it once: the hgraph target
builds its executable and reads what became of the run from the results
it writes ([The build driver](hgraph.md#the-build-driver)).

```text
1970-01-01T00:00:01.000001Z  2
1970-01-01T00:00:02.000001Z  4
ran demo.ticks.backtest on hgraph: 2 publications
```

The run's output goes to standard output, a line for each publication:
its instant and what was published, written as HGL writes a value where
it has a way to.

What the program writes with `write` and `debug_print` goes to standard
output, or with `.err` to standard error, as the run goes (OUT-1, DBG-1).
The lines of the run's output follow it. Where the program left its last
line unfinished, that line is ended first. A run that failed prints no
publication, and what the program wrote before the failure stays. What the
program logs goes to standard error.

`hgl run` and `hgl test` read publications and test outcomes from separate records.

`eval` is a simulation, and `run` is in real time (RUN-3). An interrupt
of `hgl run`, or a request for it to end, is the host's stop of a run in
real time: `hgl` takes it and passes it on to the run, which ends as it
does at its end, every node stopped, and what was recorded up to then is
printed. A signal sent to `hgl` alone reaches the run all the same, and
`hgl` outlives it to print the output. A stop of a simulation, and a
second one of any run, end the run at once with no output.

| Exit status of `hgl run` | When |
| --- | --- |
| 0 | The run ended |
| 1 | The program is rejected, as written or with the replacements given, or the run failed |
| 2 | No application was chosen, a replacement names nothing or is not one expression, the target does not write all it needs, or the host did not run it |

Not written: outside events in real time, and a view of the output
while the run goes.

## Checks a project can switch on

`check`, `test`, `run`, `emit` and `build` take `--deny NAME`, which may be
repeated. It is there so that a project can keep out of its code what the
language allows and the project does not want to ship. An unknown name exits 2
and lists the names there are:

| Name | What it rejects |
| --- | --- |
| `debug-print` | Each call of core's `debug_print`: `denied.debug_print`, at the call |
| `missing-docs` | Each exported declaration (SDOC-10), and each field, enum member and native property of one, with no documentation comment (SDOC-1): `denied.missing_docs`, at its name |

`missing-docs` is there so that nothing a module offers to others is without a
word on what it is for.

- The checks are the compiler's and no rule of the language. Without the option
  nothing changes. Their codes are local, so no `# expect-error` names one.
- `--deny debug-print --deny missing-docs` asks for both.
- Every place is reported, and the command rejects the program as for any error:
  status 1, with nothing written, built or run. `check --json`, or
  `check --format json`, lists each.
- A call is found by what its name is bound to (UNIT-10): through an alias of
  core or a selective import, in a function given to a call, and in a generic
  function whether or not it is used. A parameter named `debug_print` that holds a function of the
  program's own is another one. No module or test may declare the name
  (UNIT-12, TST-2).
- `missing-docs` asks for no comment on a private declaration, a test, a
  candidate (`impl`) or a native implementation part: the comment of the operator
  or of the native declaration is the interface's (SDOC-4). Nor does it on a new
  default for an inherited field, which the struct that declares it documents.
- All sources of the program are asked, those of its libraries too, but not
  the core the compiler supplies. A rejection case is no part of the program
  (TST-13), and is not asked.
- The pinned core passes `missing-docs` when it is given as a source root:
  `hgl check spec/hgl_core/hgl --deny missing-docs`. A test holds each new pin
  to it (#461). It does not guard core's own main (#5428).
- What the check finds is reported beside the program's other errors. For `run`
  and `build` it also reads the application with `--arg` and `--config` in it.
- A build made without the option is not reused with it.

## Calls a program could redirect

`hgl check --open-calls ROOT...` is for a library whose own calls no program
may redirect, as core's (CORE-11). It checks as `hgl check` does, with the same
diagnostics on standard error, and writes one JSON object to standard output
in place of the summary. Exit status is 1 when the list contains an `open` or
`undecided` call. A program with an error gets no list and exits with status 1.

```json
{"version": 1, "calls": [{
  "finding": "open",
  "reason": "the candidate is generic: one for these types alone outranks it (GEN-5n)",
  "operator": "plus_one",
  "rule": null,
  "location": {"file": "lib.hgl", "start": {"line": 3, "character": 41}, "end": {"line": 3, "character": 52}},
  "operands": ["i64"],
  "requested": "i64",
  "candidate": {"file": "lib.hgl", "start": {"line": 2, "character": 14}, "end": {"line": 2, "character": 22}}
}]}
```

- `finding` is `open`, where a program's candidate could be selected in place
  of `candidate`, or `undecided`, where the analyser cannot tell. A closed
  call is not listed. `reason` is for a reader, and its words may change.
- Entries are in source order. Places are as in
  [`check --json`](analyser.md), zero-based, with UTF-16
  characters.
- `rule` is `null` for a call written by a name, a symbol or a literal, and
  `FMT-5` for the `convert` of a placeholder's argument, whose `location` is
  the argument's.
- `operands` are the types given to `candidate`, in its parameters' order.
  `requested` is the result type the place asks for. It and `candidate` are
  `null`, and `operands` is empty, where there is none. Where a call has
  several cases, such as the domains of a law, all three are of the case the
  finding is of.
- Asked are the calls of bodies, defaults, enum numbers and law identities of
  every module but the core supplied with the compiler. Tests, documentation
  examples and applications select for themselves and are not asked.
- It conflicts with `--json`, `--format` and `--modules`. It analyses the program a second
  time, so the ordinary check is unchanged and costs nothing more.

## Finding source files

The compiler is given one or more source roots. It reads every `.hgl` file
under them and groups the files by the `module` line each declares; a file
headed `application name` is a unit of its own (UNIT-14). File and
directory names carry no meaning to the compiler; keeping one module's files
together is a convention for readers. The language does not define a file
layout, so this is a compiler rule (owner decision, 2026-11-13).

`hgl check` does this. A root is a directory, searched with its
subdirectories, or a single file. Linked directories are followed. A link
with no target, such as an editor's lock, is skipped, and one named `*.hgl`
is named on standard error. A file reached twice is read once. A module that an import names must be under
one of the roots given: nothing is searched for elsewhere.

Core's module is the exception. Core is the part of the language every
program has, and every module binds its public declarations with no
`use` (UNIT-11). So a program is always checked with core's module, and
no option leaves it out:

| The source roots | Core's module |
| --- | --- |
| Hold no `module core` | The compiler supplies its own: the files of the `spec/hgl_core` pin, built into `hgl` when it is compiled |
| Hold a `module core` | That one. This is how core itself is checked |

A module the compiler supplied is not counted in `hgl check`'s summary
or listed by `--modules`; a diagnostic in it names its file as
`<core>/...`. It is read under the default limits whatever
`--nesting-limit` and `--tree-depth-limit` say: those are for the
program's own source.

The files are `hgl_analyser::CORE_FILES`. The analyser reads only what
it is given, so whoever calls it parses these with the program's files
and passes them along: `hgl` does, and so does the helper the
analyser's own tests check a program with, so a test's program has
core as every program does. A test holds the list to the pin: a pin
that adds a file to core fails it until the list has the file.

## Formatting

`hgl format [PATH...]` rewrites source files in one layout. A path is a file, or
a directory searched as [above](#finding-source-files). With none, the
`source` and `tests` directories of the nearest `hgl.toml` are formatted, and
none of its libraries. Each file is read on its own: no program, lock or core
is needed.

With no path, the directory of a `path` library and the library cache are not
searched, also where one is inside `source` or a link leads to it, and no link
in them is followed, also as a step of another link. That holds for what is
found below a root. Each directory that `source` and `tests` name is resolved
first, as for every command (LIB-6), so one that leads nowhere or out of the
project is refused, also where a link in a library is the cause.

To find the directories of the libraries, the manifests of the project's `path`
libraries are read, and of those that they name, except for a library whose
`rev` or `path` the project gives itself (LIB-9). A directory that is not there
is passed over, and an `hgl.toml` that is no file is none. A manifest that is
there and cannot be read stops the command before any file is changed, also for
a library outside `source`: it may name one inside. One at the root of a tree
that the cache has an inventory for (LIB-11), also a damaged tree, is not read,
as a fetched library names no directory (LIB-7), unless the project is in that
tree too. Any other library below the cache, including one nested inside a
fetched checkout, is read. Giving a path reads no library's manifest for this.

- The name of each file that changes is printed.
- `--check` writes nothing. It names each file that would change, and counts
  them.
- `--stdin` reads one file from standard input and writes the result to
  standard output. `--name` is its path, for diagnostics and to find its
  `hgl.toml`.
- The width is the only setting: 40 to 400 columns, 120 by default. Lines are
  broken and joined to it. The item below a line `# format: off` stays as it is.

The nearest `hgl.toml` at or above a file sets its width. For `--name` the
directory need not be there yet:

```toml
[format]
width = 100
```

Any other value is an error at `format.width`, for each command that reads the
manifest. `--width` replaces the setting for one run.

The exit status is 1 where a file has a syntax error, or with `--check` would
change. It is 2 where a file or its `hgl.toml` cannot be read, or a file cannot
be formatted or written. A file with a syntax error is reported and not
touched, and the others are formatted. A file in the library cache is never
changed, however it is named (LIB-11).

A file is replaced as a whole by a new one with its permissions. Other hard
links keep the old text, and access control lists and extended attributes are
not carried over. Just before the replacement the file is read again, and left
as it is if it has changed. A save after that is lost.

[Formatter](../design/formatter.md) is the design;
[SDOC-5](../rules/source-documentation.md#sdoc-5) lists what is left.
Before a file is replaced, the result is parsed and compared with the source.
A comma may be added after the last item of a list. Any other change of a
token, a changed or moved comment, a line break in another form, another tree,
or an `# expect-error` that names other tokens (TST-12) is a fault of the
formatter: the file is left as it is.

## Fetching libraries

Only `hgl add` and `hgl update` choose releases by compiler version
(LIB-12, LIB-13). Both find the project as `hgl fetch` does, edit
`hgl.toml`, then fetch under the same project lock.

- `hgl add std` writes a short release entry in `[dependencies]`. Only
  std has a built-in address (LIB-4, LIB-14).
- `hgl add --git ADDRESS` writes a git and release entry there. It takes
  the name from the selected tag's `[library]` table (LIB-7, LIB-16).
  Adding an existing dependency fails without replacing it.
- `hgl update` raises release entries in both dependency tables, leaving
  `path` and `rev` entries alone. `hgl update NAME` limits the change to
  one library. Neither lowers a minimum.

The commands list release tags with `git ls-remote`, order them numerically
(LIB-8), then read each tagged `hgl.toml` from newest down. They stop at
the first library whose `compiler` is absent or at most the installed
release (FND-12). A missing manifest file or a library that names a local
directory fails selection before either file changes. The manifest
editor uses TOML source ranges to keep comments and order. It refuses
to replace a symbolic link to a manifest. Fetch resolves the exact text
checked after the edit, so a change of address cannot inherit a commit
from the previous address. A later fetch failure leaves the edited
manifest in place for `hgl fetch` to retry.

`hgl fetch` finds `hgl.toml` from the current directory upward, resolves
it with `hgl_manifest`, and makes sure the tree of each library that is
not a `path` entry is in the cache; then it writes `hgl.lock` beside the
manifest (LIB-10). `hgl_fetch` does the work; the CLI prints.

```text
$ hgl fetch
pricing 2026.11.2  in the cache
std 2026.12.1  fetched  (62f36548)
wrote hgl.lock
```

- A release is the tag of that name (LIB-8), found with `git ls-remote`;
  an annotated tag is peeled to its commit, which is what the lock holds.
  A `rev` is that commit; a `rev` that is a tag's own id is refused. Only
  that one commit is fetched, with no history, into a staging repository
  of the commit's object format (SHA-1 or SHA-256).
- The cache is `libraries/NAME/COMMIT/` beside the build cache: in the
  user's cache directory, `hgl/libraries`, or where `HGL_LIBRARY_CACHE`
  says (LIB-11). A tree has no `.git`. It is written in a `.fetch-`
  directory beside the trees and renamed into place. Before reuse the driver
  checks its names, file contents and link targets against the staged digest
  in `.inventory/NAME/COMMIT`. Links must be relative and stay inside
  the checkout at every step. A missing target leaves the link spelling
  in the inventory. The digest must be a regular file of the
  expected size. A missing, malformed or mismatched digest counts as a
  missing tree. Offline commands refuse it and an online fetch restores
  the locked commit under a per-library lock.
- Each library's manifest is checked before the lock is written (LIB-7):
  a `[library]` table with the entry's name. That name is an identifier, and
  no reserved word (LIB-16), in the project's own manifest too. A release whose tag is at another commit than
  the lock holds for it is refused, naming both (LIB-10).
- A library's own `[dependencies]` are resolved with the project's, and its
  `[test-dependencies]` are not used (LIB-9). The greatest release that any
  manifest names is used (LIB-3). A release that is not used still counts
  with what it names, so each named release is fetched and the result does
  not depend on their order. So do two releases that the project's two tables
  name. With A1 and B1 named by the project, A2 by B1,
  C2 by A1 and C1 by A2, the lock holds A2, B1 and C2. Only the releases used
  are printed and locked, with the libraries that they reach.
- The project's own `rev` or `path` for a library decides it, whatever its
  libraries name. Otherwise two addresses, two commits, two directories, or a
  release and a `rev` or `path` for one library are refused, naming both
  entries (LIB-9). The lock marks a library `test` where only the project's
  `[test-dependencies]` reach it (LIB-10).
- A relative directory that a path library names starts at that library, and
  the lock holds it from the project, as in `local/../rates` (LIB-7). A
  fetched library that names a `path` or a relative directory is refused, as
  the cache has no such directory. So is a library that names the project's
  own library, also where a lock from before holds it.
- Where the lock is in step, it is kept as it is: a missing tree is
  fetched at the commit the lock holds (LIB-11), and with every tree in
  the cache git is not run. Otherwise the manifests are resolved anew,
  and the lock is written whole, renamed into place, only when every
  library passed. A tag that moves between its lookup and its fetch is
  refused, naming both commits.
- A fetch first reads with no lock and writes nothing. Where the lock is
  in step and every tree is in the cache it ends there, so a checkout that
  cannot be written passes. Otherwise one fetch of a project at a time
  holds the lock of `.hgl-fetch.lock` beside its manifest, reads the
  manifests and the lock again, and keeps it until it has written
  `hgl.lock`, whatever cache it uses; another waits and says so. The file holds
  nothing and stays: the lock ends with the process. A tree in place is
  never written again, so two projects share a cache with no lock.
- A missing tree that a lock in step holds is fetched at its commit, and
  its line names the release the lock holds.
- On Windows an address with a colon after one letter is a drive; on other
  systems it is git's `host:path` form.
- A library whose `compiler` is later than this compiler is a warning that
  names both releases; it is still fetched and locked (LIB-13).
- `--offline` refuses where a tree would be fetched or a tag looked up.
- An address that is not a URL or git's `host:path` form is a directory,
  taken from the manifest's directory once, so a lookup and a fetch name
  one repository and neither reads it as a remote's name. git runs on
  repositories it is given by path, with the variables that name a
  repository (`GIT_DIR` and others) cleared. Where git fails, the message
  names the library, the address and git's last line.
- A library's name is a directory of the cache, so a name other than ASCII
  letters, digits and `_` is refused.
- `std = "RELEASE"` uses std's address, `STD_ADDRESS` (LIB-14). The hidden
  `--std-address ADDRESS` fetches std from another address, for tests; the
  lock still holds std's own.

| Status | Meaning |
| --- | --- |
| 0 | Every library is in the cache and the lock is written or in step |
| 1 | A manifest, a library's tree or the lock is refused |
| 2 | No `hgl.toml` was found, manifest lookup failed, git failed, `--offline` would fetch, or a file could not be written |

## Listing libraries

`hgl libraries` lists the libraries the lock holds, those for tests too
(LIB-12). It reads the manifests, the lock and the cache, and fetches and
writes nothing.

```text
$ hgl libraries
pricing 2026.11.2  https://example.org/pricing
  named by   hgl.toml [dependencies]
  commit     1f0c…
  directory  …/hgl/libraries/pricing/1f0c…
  state      cached
std 2026.12.1  https://github.com/hhenson/hgl_std
  named by   pricing
  …
```

`--json` writes `{"version": 1, "libraries": [...]}`, in the lock's order:

| Key | Value |
| --- | --- |
| `name` | The library's name |
| `namedBy` | Each manifest of the build that names it: `library`, `null` for the project, and `table`, `dependencies` or `test-dependencies` |
| `source` | `kind`, with `release` and `git`, `rev` and `git`, or `path` as the lock holds it |
| `commit` | The locked commit, or `null` for a path library |
| `directory` | Where its tree is, or would be |
| `state` | `cached`, `missing` from the cache, or `path` for one read where it lies |
| `test` | Whether only the tests reach it |

What a missing library names cannot be told: it is in no `namedBy`, and
standard error says so. The status is 0 also then. It is 2 with no
`hgl.toml`, or with a lock or manifest that a build command would refuse.

## Explaining a rule or a code

`hgl explain NAME` prints what the specification says of a rule or of a code
of the diagnostic catalogue. It needs no source, project or network: the
chapters of the `spec/hgl_spec` and `spec/hgl_core` pins are built into `hgl`.
No other command reads them.

- A rule is named as a report names it, `hgl explain EXPR-5`, and so is a
  lettered part of one. The output is its heading, the chapter's file, its
  text, and each code whose row in the catalogue cites it or a part of it.
- A code is named with or without its category: `hgl explain type.mismatch`
  or `hgl explain type/type.mismatch`. The output is its row, once for each
  table that has it, and the heading of each rule the row cites. With the
  category it is the rows of that category alone: `type/key.unstable` leaves
  out the execution code `key.unstable`. Where one rule is cited, that rule
  follows whole.
- Links show their text only, and bold text has no marks. Code blocks and
  tables stay as they are written.
- A code local to this compiler is in no catalogue, and is unknown here.

The exit status is 2 for an unknown rule or code. The message names the
nearest one, if at most a third of the longer name differs. Where several are
as near, it names none.

`--json` writes one object. For a rule it is `{"version": 1, "rule": {...}}`.
For a code it has these keys:

| Key | Value |
| --- | --- |
| `version` | 1 |
| `code` | The code, without its category |
| `catalogue` | The chapter that has the rows: its `repository` and `path` |
| `rows` | Each row: `kind`, which is `rejection`, `failure` of a running program or `warning`; `category`, `condition` and `status`, each `null` where the table has none; `rules`, the IDs it cites |
| `rules` | The heading of each rule cited: `id`, `title`, which only a part has, `chapter`, `section`, `repository` and `path` |
| `rule` | The rule whole where one is cited, otherwise `null` |

A whole rule has the keys of a heading, `text`, and `codes`, each with `kind`,
`category` and `code`. `text`, `condition` and `status` are Markdown as the
specification has it. A relative link in `text` is relative to the rule's
`path`, and one in a row to the `path` of `catalogue`.

A `hgl check` that fails with an error whose code is in the catalogue ends its
standard error with one line that names this command, after the progress
summary. A check that fails only with codes local to this compiler, or only by
the list of `--open-calls`, does not have the line, and nor does `--json`.

## Native application debug launch

`hgl build --debug --application NAME --out DIR --format json ROOT...`
builds native symbols with HGL source mappings and reports the selected
application's launch. With an implicit workspace, the debug build uses
`debug-programs/<hash>` under the cache. Its stamp includes the absolute
HGL source paths used by the debugger.

The build's version 1 JSON reports the launch as `debugLaunch`. The debugger
starts its absolute `executable` with its `arguments`, `workingDirectory`
and `environment` overrides. Its `hgraph` gives the libraries the build
links: `libraries` (`debug` or `optimised`, as [The build driver](hgraph.md#the-build-driver)
chooses them), and the absolute `sdk` and `dependencies` prefixes.
When the selected debug package supplies engine source, `sourceMap` maps
`/hgl-release/hgraph` to its absolute `hgraph-source` directory. This field
is shared by application and test launches, and is omitted without those sources.
Standard error says the same in a line before the build, `hgl: a debug
build, with hgraph's debug libraries in DIR, named by HGL_HGRAPH_DEBUG`,
or for the optimised ones why no debug ones were taken. A client
creates its own session directory to keep that image for the duration
of the debug session. The legacy `hgl run --application NAME
--debug-build DIR ROOT...` spelling creates a fresh session under DIR
and reports the launch fields at the top level with `version: 1`. The debugger's
console mirrors the results protocol. After the run
returns it prints the recorded publications. The debugger owns process termination and may close stdin.
Ordinary application runs keep their host stop pipe. HGL statements use the
existing C++ `#line` mappings with absolute application and module paths.
After each mapped statement, generated code uses its own C++ file and line.
Bundled core uses display names such as `<core>/core/core.hgl`.
With `--arg` or `--config`, breakpoints use the original file and line. A
configuration inserted by the driver has only a generated C++ location.
