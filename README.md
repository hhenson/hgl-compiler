# HGL compiler

Status: experimental. No stage is complete and no conformance claim is made.

A compiler for HGL, written from the
[language specification](https://github.com/hhenson/hgl_spec) and checked
against the [core conformance cases](https://github.com/hhenson/hgl_core).
The specification is the authority; this project owns no language rule.

[Release 2026.12.8](docs/releases/2026.12.8.md) uses hgraph 0.9.36.
A project's `hgl.toml` names its sources and libraries. `hgl fetch`,
`hgl add` and `hgl update` cache the libraries, with those they use, and
lock them in `hgl.lock`. `hgl libraries` lists them. On hgraph, `is_ok` and `is_err` lift onto a result connection,
and value code can hold `any` and `any?`. The parser reads four of the five
service interface kinds; the checker still reports services as unsupported.
The [trading desk](examples/trading-desk/README.md) example runs one desk
as a backtest and live.

## Pipeline

```text
compile   Lexer -> Parser -> Analyser -> Optimiser -> Transpiler
format    Lexer -> Parser -> Formatter
check     Lexer -> Parser -> Analyser -> Error reporting
```

Each stage is a separate crate with one input and one output. A transpiler
consumes only the analysed program, so a target can be added without
touching the front end. The target, `hgraph`, writes C++ against the
[hgraph](https://github.com/hhenson/hgraph) runtime's C++ layers.

## State

| Stage | State |
| --- | --- |
| Lexer | implemented: tokens and literal values under `LEX-1` to `LEX-29`, less the six rules left to the parser; catalogued diagnostic codes |
| Parser | implemented: a lossless syntax tree for the supported syntax of the pinned grammar; the parser's part of 75 rules, 54 done, 9 partial and 12 planned |
| Formatter | planned |
| Analyser, error reporting | partial: modules, parts, declarations, imports, names, written and declared types, the typed bodies of value functions, nodes, sources, graphs and tests, phases, constants, `expect` lines and generic selection (`hgl check`); what each pass leaves is in [docs/architecture/analyser.md](docs/architecture/analyser.md) |
| Test runner | rejection cases: `# expect-error` annotations matched one to one against diagnostics, for every catalogued code the compiler reports (`hgl test`); tests built and run on hgraph (`hgl test --target hgraph`), where the target writes what they need |
| Optimiser | first pass: in-place string appends (`hgl_lower::optimise`) |
| Transpiler | hgraph: the program as C++ against hgraph's graph, node, type and runtime layers (`hgl emit`), built with hgraph's C++ SDK and run (`hgl test`, `hgl run`); it runs core's cases but those listed in `crates/hgl_hgraph/ci/unsupported_cases.toml` |

Practical programs, each explained and run by the tests: [examples](examples/README.md).

The language's spelling, with hgraph's names beside it: the [cheat sheet](docs/cheat-sheet.md).

Design, crate layout and planned order: [docs/architecture.md](docs/architecture.md).
Each rule and the stage that implements it: [docs/rules.md](docs/rules.md).

## Use

The compiler supports Linux on x86-64 and macOS on Apple silicon (arm64); Windows is not supported.

Each [release](https://github.com/hhenson/hgl-compiler/releases) has a
[bundle](docs/releases.md) for each platform, with its SHA-256:
`hgl-VERSION-macos-arm64.tar.gz` for Apple silicon with macOS 26.0 or
later, and `hgl-VERSION-linux-x86_64.tar.gz` for x86-64 Ubuntu 26.04. A
bundle holds `hgl` and the hgraph SDK of the tag `hgl --version` names. To
install one, check it, unpack it where you choose and put its `bin` on
`PATH`; to upgrade, install the new release the same way and take the old
one off `PATH`.

The commands below install the published 2026.12.8 bundle. For another
version, set `VERSION` to its published tag.

```text
VERSION=2026.12.8
case "$(uname -s)" in
  Darwin) PLATFORM=macos-arm64; sha() { shasum -a 256 "$@"; } ;;
  *) PLATFORM=linux-x86_64; sha() { sha256sum "$@"; } ;;
esac
BASE=https://github.com/hhenson/hgl-compiler/releases/download/$VERSION
A="hgl-$VERSION-$PLATFORM.tar.gz"
if curl -fLO "$BASE/$A" &&
  curl -fLO "$BASE/$A.sha256" &&
  sha "$A" > "$A.computed" &&
  cmp -s "$A.computed" "$A.sha256"; then
  echo "$A: OK" &&
    tar -xzf "$A" &&
    export PATH="$PWD/hgl-$VERSION-$PLATFORM/bin:$PATH" &&
    hgl --version
else
  echo "$A: download or checksum failed: not unpacked" >&2
  false
fi
```

It runs in Bash or zsh. It unpacks only when both downloads succeed, the
checksum tool succeeds, and the `.sha256` file is, byte for byte, the line
the tool prints for the archive named: its digest, two spaces, its name
and a newline. A failed download stops it even where an earlier copy of
either file is in the directory. A checksum file for another archive, or
with anything more or less, does not pass. Unpack nothing whose check
fails.

On Apple silicon, `brew install hhenson/hgraph/hgl` installs the macOS
bundle and `brew upgrade hhenson/hgraph/hgl` upgrades it. The optional
debug archive, `hgl-debug-VERSION-PLATFORM.tar.gz`, checked the same way
against its own `.sha256` and unpacked in the same directory, or the
`hhenson/hgraph/hgl-debug` package, adds hgraph's libraries built for
debugging and the release's symbol files.

Building and running a program on hgraph also needs CMake, Ninja, and GCC
15 on Linux or Apple clang 21 on macOS. With a bundle's `hgl` on `PATH`,
in a checkout of this repository:

```text
hgl check examples/pricing
hgl explain type.mismatch
hgl test examples/pricing --target hgraph
hgl run examples/pricing --application examples.pricing.backtest
```

To build from source, use Cargo.

```text
git clone --recurse-submodules https://github.com/hhenson/hgl-compiler
cd hgl-compiler
cargo test --workspace
HGL_HGRAPH_DEPS=DEPS scripts/provision-hgraph-sdk.sh "$(cat HGRAPH_TAG)" SDK
export HGL_HGRAPH_SDK=SDK HGL_HGRAPH_DEPS=DEPS PATH="DEPS/bin:$PATH"
cargo run --bin hgl -- tokens examples/pricing/pricing.hgl
cargo run --bin hgl -- tree examples/pricing/pricing.hgl
cargo run --bin hgl -- check examples/pricing --modules
cargo run --bin hgl -- check --json examples/pricing
cargo run --bin hgl -- test examples/generic-stats --rejections-only
cargo run --bin hgl -- test examples/pricing --target hgraph
cargo run --bin hgl -- test examples/backtest-and-live --target hgraph --integration
cargo run --bin hgl -- run examples/pricing --application examples.pricing.backtest
cargo run --bin hgl -- run examples/pricing --arg skew_bps=50.0 --config length=10s
cargo doc --workspace --no-deps --open
```

`DEPS` and `SDK` are absolute directories of your choice. Where `DEPS` does
not exist, provisioning makes it with micromamba, and its `bin` holds the
CMake and Ninja the native commands use, so it goes on `PATH`. The commands
after the SDK's need it; the [pricing](examples/pricing/README.md) and
[backtest and live](examples/backtest-and-live/README.md) examples show their
output. `--integration` adds a test that runs on the host clock.

### Test tiers

`cargo test --workspace` runs the gate. Its source-length check reads
this checkout's own workspace, even where the checkout is inside another
Cargo workspace that excludes it. Use
`cargo test --workspace --features nightly` for the full set of slow,
corpus and subprocess tests. Both leave the SDK tests and the check
that needs a current issue list to their own jobs.

On Linux and macOS with `jq`, `RUST_TEST_THREADS=12 scripts/test-workspace.sh --locked --no-fail-fast`
builds at optimisation level 1 and shares the threads among up to four test
programs at a time, the longest first. The smaller of `RUST_TEST_THREADS` and
`CARGO_BUILD_JOBS` limits compilation and tests. The analyser's deadline checks run
alone. Cargo runs the documentation tests last.

With the hgraph SDK configured, `scripts/check-hgraph-sdk.sh 16 8`
runs the cases in `crates/hgl_cli/tests/hgraph/gate.txt`. The subset in
`runtime.txt` builds independent runtimes first, sharing the native jobs
among up to eight cases. The rest run on eight test threads with two
jobs each. Add `--full` for the nightly suite.
Sanitizer builds run the full suite automatically.

### Commands

`hgl tokens` prints one token per line with its position, kind, text and, for
a literal, the value read from it. `hgl tree` prints the syntax tree, one
node or token per line; `--fragment declarations` or `--fragment statements`
parses source that has no `module` line. `hgl format` rewrites files in
[one layout](docs/architecture/cli.md#formatting), and `--check` only names
those that would change. `hgl check` reads a program, every
`.hgl` file under the source roots given, and reports what is wrong with
its modules, declarations, imports, names and written types; `--modules`
lists what it found. Editors can use `--json` for codes, severity, UTF-16
ranges and related locations; `--open-calls` lists the calls of a library
that a program's own candidates could redirect or that the analyser cannot settle.
It exits with status 1 when the list has findings. `hgl explain` prints the
rule or the code that a report names, such as `EXPR-5` or `type.mismatch`, from the
specification this `hgl` was built with. `--deny debug-print`, on `check`,
`test`, `run`, `emit` and `build`, rejects each call of core's `debug_print`, so that
a project can keep it out of production code. Core's module, which every program has and every
module uses with no `use`, is the one `hgl` is built with unless the
roots hold a `module core` of their own. It types the bodies of value
functions, nodes, sources, graphs and tests and checks their phases and
constants; [docs/rules.md](docs/rules.md) lists what is left. `hgl test` checks the
program's rejection cases, each an import, declaration or test marked
`# expect-error(category, "code")`, and lists its tests.
`hgl test --target hgraph` also builds the tests and runs them on hgraph; a
test that needs a form the target does not write yet is reported
`not run`, with the form. An `integration_test` is left out
unless `--integration` asks for them or `--test NAME` names it; its
`run target(...)` is a run in real time, and it has failed if it is still
running after the limit `@timeout(5s)` gives on the line before it, or
after a minute where it writes none.
`hgl doc` writes the checked program's [HTML API reference](docs/documentation.md).
`hgl doc --format json` writes the versioned API model.

`hgl emit --out DIR` writes an
accepted program as C++, and reports what the target does not write
yet. `hgl prepare` writes the headers a project's own native value
functions are implemented against, and a build compiles and links them
([Providers](docs/hgraph-target.md#providers)).
`hgl run` builds an application of the program and runs it on
hgraph, the one `--application PATH` names or the only one, and prints
its output when the run has stopped: a line for each publication of its
entry's result. What the program itself writes to standard output or
standard error comes out on the same stream, as the run goes. An `eval` application is a simulation; a `run` one is in
real time, and an interrupt stops it. `--arg NAME=VALUE` replaces an
argument of the application's entry, and `--config FIELD=VALUE` supplies
a field of its run's configuration, `start`, `end` or `length`, over the
default its `inject run_config{...}` gives, each an HGL value checked as
if the application had written it. Exit status is 0 when the source is
accepted and every selected case passed or the application's run ended,
1 when the source is rejected, a case failed or the run failed, 2 when
the command could not run or a selected test or the application was not
run. `hgl run` prints a run failure to standard error. On the hgraph target,
a real-time run that stops cleanly after an interrupt exits with status 0
and prints the publications recorded before it stopped.

`--target hgraph` is the one target, and what `hgl emit` and `hgl run`
use when none is named. It builds against hgraph's C++ SDK, whose
install prefix `HGL_HGRAPH_SDK` names and whose dependency prefix
`HGL_HGRAPH_DEPS` names. A [release bundle](docs/releases.md)
provides both prefixes. A debug build (`hgl run --debug-build DIR`) links
hgraph's libraries built for debugging where `HGL_HGRAPH_DEBUG` names
them or the optional `hgl-debug` package is installed beside `hgl`, and
the optimised ones otherwise. `hgl build`, `hgl test` and `hgl run`
check `tag=` and `commit=` in the resolved SDK's `hgl-sdk.txt` against the
hgraph tag this `hgl` writes for and the commit it is locked to, and stop if
either is missing or differs; set
`HGL_HGRAPH_ALLOW_TAG_MISMATCH=1` to continue with a warning. The target
builds with GCC 15 or later on Linux or Apple clang 21 or later on macOS,
and uses CMake and Ninja. See
[docs/architecture/hgraph.md](docs/architecture/hgraph.md).
`--target` takes no other value. `--target unknown` is refused
before anything is read, with `error: invalid value 'unknown' for
'--target <TARGET>'` and the values it takes, and status 2.

This source tree writes for hgraph 0.9.46 (`HGRAPH_TAG`), locked to public
commit `4e7c87cc45c9d6ee015563eee3044386629a0e4c` (`HGRAPH_COMMIT`), whose
files' tree is `HGRAPH_SOURCE_TREE`. `scripts/provision-hgraph-sdk.sh` builds
its C++ SDK without Arrow from that commit, and records the tag and commit in
the SDK's `hgl-sdk.txt`; `hgl`, the runtime library's build and a release
take only an SDK so stamped; `DEPS` holds fmt, spdlog, simdjson, CMake and Ninja and is
made with micromamba where it does not exist. hgraph's scheduler excludes the
current delivery from pending wakes and withdraws a cancelled wake.

The compiler reports nesting deeper than 100 levels and a syntax tree deeper
than 500. `--nesting-limit` and `--tree-depth-limit` raise them. The
[limits of lowering](docs/architecture/cli.md#limits-of-lowering) have options too.

The specification and core are pinned under `spec/` as submodules; tests read
HGL from them.

Project rules: [AGENTS.md](AGENTS.md).

## License

[MIT](LICENSE), the same as [hgraph](https://github.com/hhenson/hgraph).
