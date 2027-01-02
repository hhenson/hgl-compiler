# Release bundles

Each release contains `hgl`, the pinned hgraph C++ SDK without Arrow,
fmt, spdlog, simdjson and their licenses. Run `bin/hgl` from the unpacked
bundle or link to it from a directory on `PATH`. `hgl --version` prints
the workspace version and hgraph tag.

| Archive suffix | Supported system | C++ compiler |
| --- | --- | --- |
| `macos-arm64` | Apple silicon macOS 26.0 or later | Apple clang 21 or later |
| `linux-x86_64` | x86-64 Ubuntu 26.04 LTS, glibc 2.43 | Ubuntu's GCC 15 |

Building and running HGL programs with the [hgraph target](hgraph-target.md)
also requires CMake and Ninja, and `hgl fetch` requires `git`. Set `HGL_HGRAPH_SDK` or `HGL_HGRAPH_DEPS`
to override the corresponding bundled prefix. The Linux bundle and
generated programs use Ubuntu's system glibc and libstdc++. Ubuntu 24.04
ships GCC 13 and glibc 2.39, and Ubuntu 22.04 ships GCC 11 and glibc 2.35.
Those releases are outside the Linux archive and tap support floor.

## The debug archive

Beside each platform's archive a release has an optional second one,
`hgl-debug-VERSION-PLATFORM.tar.gz`, with its SHA-256. Nobody needs it to
build or run a program. It unpacks where the release did: its top directory
is the release's, `hgl-VERSION-PLATFORM`. It holds:

- hgraph's SDK at the pinned tag and fmt, spdlog and simdjson, built for
  debugging (CMake's `Debug`: no optimisation, debug information, not
  stripped), in `libexec/hgraph-debug`, laid out as `libexec` is
  (`hgraph-sdk`, `hgraph-deps`), with their licences in
  `libexec/hgraph-debug/licenses` and hgraph's in the SDK. fmt and spdlog
  name a debug build's libraries `libfmtd` and `libspdlogd`, as they do. A
  debug build of a program (`hgl run --debug-build`) links these, and says
  so ([architecture](architecture/hgraph.md#the-build-driver), "The build driver").
- The symbol files of the release's own libraries, beside each: on Linux
  `lib/.debug/LIBRARY.debug`, which the library's debug link names and gdb
  and lldb look for there; on macOS `LIBRARY.dSYM`, matched by UUID. With
  them a debugger attached to an ordinary run, or reading a core file of
  one, gives an engine frame's file and line; without them it names the
  function.
- hgraph's `src` and `include` trees at the SDK's tag, in
  `libexec/hgraph-debug/hgraph-source`.
- `libexec/hgraph-debug/hgl-debug.txt`, with the hgl version this archive
  belongs to. A missing stamp or a different version selects the optimised
  libraries and reports the reason for either source of a debug package.

The release's libraries are built with debug information, which is split
out of them into the symbol files. They keep their symbol tables and build
IDs, and are otherwise as a build without debug information makes them but
for two things: the build ID, which is of the build with it, and on Linux
the debug link, 112 bytes a library. On Linux the debug sections of both
the symbol files and the debug libraries are compressed (zlib), which gdb
and lldb read as they are.

The release maps source and build paths under `/hgl-release`.
The debug launch's `sourceMap` maps `/hgl-release/hgraph` to the installed
`hgraph-source` directory. For a manual session, set `DIR` to that directory
and use `set substitute-path /hgl-release/hgraph DIR` in gdb or
`settings set target.source-map /hgl-release/hgraph DIR` in lldb.
Generated headers use `/hgl-release/hgraph-build/build`, and the fetched
date sources use `/hgl-release/hgraph-build/build/_deps/date-src`.
The other dependency source roots are `/hgl-release/fmt`,
`/hgl-release/spdlog`, and `/hgl-release/simdjson`.

On Linux (hgraph 0.9.23, GCC 15.2) the release archive is 10.1 MB and the
debug archive 126.6 MB: the debug libraries 106.4 MB unpacked (62.1 MB in
the archive), the symbol files 68.1 MB unpacked (64.5 MB in the archive),
of which hgraph's runtime library's is 52.2 MB. The two could be two
packages.

## Release notes

Each release has a note, `docs/releases/VERSION.md`, which says what a
user can write with it that they could not before. It opens with a short
summary, then has one section for each new capability: the rules it
implements, a small program that uses it, the command that runs it and the
command's output. Fixes that add no capability close the note in a short
list. Each program is a module of its own in `docs/releases/VERSION/`. The
note is a [checked document](examples.md) of that directory: the code it
shows is theirs, the commands it shows print the output it shows, and the
rules it cites exist. Its commands run in an SDK test, an entry of
the list in `crates/hgl_cli/tests/hgraph/document_cases.rs`, which the
note's change adds. The note is also the release's GitHub body
(`scripts/release-body.sh`), with GitHub's list of merged pull requests
after it under "All changes", so its links are absolute.

## Cut a release

Write the release note and set the workspace version in `Cargo.toml`, and
update `Cargo.lock`. A push to
`main` builds and verifies both bundles, each with its debug archive, and
keeps each archive and SHA-256 file as a workflow artifact for 30 days. A fresh Ubuntu 26.04 runner
checks the ELF files' glibc requirements against 2.43. Each platform runs
the hgraph target from a different unpack path with an empty build cache.
When `HGL_SELF_HOSTED_MACOS` is true, the C++ verification on macOS uses
the release runner. A GitHub-hosted macOS runner independently runs
`hgl --version` and `hgl check`. A job on each platform checks the debug
archive as a user has it, `scripts/check-debug-release.sh`: the release
alone links the optimised libraries for a debug build and says why; with
the debug archive unpacked into it, the debug tree is verified, a debug
build links the debug libraries, lldb or gdb lists engine source through the launch map and stops in an engine
frame with its file, line and arguments (gdb: the locals of the engine's loop),
and the release's engine and fmt libraries resolve functions to files and
lines. On Linux a core file of an ordinary run also identifies the engine
function's file and line. The ordinary process loads the release's own engine
library. The debuggers look for symbol files
beside the libraries alone, never in the machine's directories or, on
macOS, through Spotlight, which finds a dSYM of the same UUID wherever it
has seen one (a release cache keeps the release's). The macOS job runs
lldb unattended, so the release runner must let its account debug with no
prompt: `DevToolsSecurity -status` says developer mode is enabled
(`sudo DevToolsSecurity -enable`, once), and the account is in the
`_developer` group (`sudo dseditgroup -o edit -a ACCOUNT -t user
_developer`). Without both, `process launch` waits for an administrator's
password in a dialog no one sees, and the job ends at its 30-minute
limit. The debugged programs are this repository's own, signed ad hoc
without the hardened runtime, so nothing else is needed. Dispatch
**Release bundles** on a branch to rehearse these steps. If the self-hosted
release runner is enabled, the dispatch also runs `hgraph-macos` after the
macOS verification jobs. Publishing requires a version tag push.

Push the bare workspace version as a tag, such as `2026.12.1`. The tag run
checks the version, stops if the version has no release note, and
publishes the four archives and their checksums under the note.
The tag run first looks for a push to `main` at the tagged commit. It can
reuse that attempt while `hgraph-macos` is pending or after it fails.
It also checks the latest 100 successful pushes to `main` in **Release
bundles** for the same Git root tree, including submodule pins. Both paths
require all five release verifiers to pass in the attempt that produced
both live artifacts. Otherwise the tag run builds and verifies both bundles.
A failed tree lookup skips that candidate. If the tag's tree is unavailable,
the tag run builds fresh bundles.

On reuse, `find-verified-run` records `tag-commit` and `build-commit` in
the workflow step outputs. Publication checks the tag against the tagged
checkout. The archives carry the workspace version and pinned hgraph revision.

For publication (#4356), run `scripts/release-provenance.sh` after the tag
and checksum checks. Publish its output as `hgl-VERSION-provenance.sha256`.
The header names the tagged compiler commit and the commit that built the
archives. On a fresh build both are the tagged commit. With all four archives
in one directory, `sha256sum -c hgl-VERSION-provenance.sha256` checks them
against the digests below the header.

## Check the cut's installed bundles

Before the tag, the operator builds each platform's Release and Debug
archive pair from the frozen cut and records each archive's SHA-256 in the
handoff. The installed-consumer checklist runs on that pair, on Linux x86-64
with gdb and on macOS arm64 with lldb. Copy the two archives and their
`.sha256` files into `ARCHIVES`; Setup downloads nothing. Set
`RELEASE_SHA256` and `DEBUG_SHA256` to this platform's digests from the
handoff (lowercase hex), never from a file in `ARCHIVES`. Set `VERSION` to the
cut's workspace version, the `version` in `$REPO`'s `Cargo.toml`. Setup runs in Bash
or zsh, pasted or with `-c`. `sha` is a function, so zsh, which does not split
a variable's value into words, still passes `-a 256` to `shasum`. Run the
checks that follow in the same shell as Setup, inside the `-c` script when
one is used: they need its `W`, the bundle's `PATH` and its isolated
`HGL_NATIVE_CACHE`.

```sh
VERSION=workspace-version-of-the-cut
ARCHIVES=/path/to/archives
REPO=/path/to/checkout-of-the-cut
RELEASE_SHA256=release-digest-from-the-handoff
DEBUG_SHA256=debug-digest-from-the-handoff
case "$(uname -s)" in
  Darwin) PLATFORM=macos-arm64; sha() { shasum -a 256 "$@"; } ;;
  *) PLATFORM=linux-x86_64; sha() { sha256sum "$@"; } ;;
esac
unset HGL_HGRAPH_SDK HGL_HGRAPH_DEPS HGL_HGRAPH_DEBUG HGL_CPP_FLAGS LD_LIBRARY_PATH DYLD_LIBRARY_PATH
SUMS="$(mktemp -d)"
gate() {
  if printf '%s  %s\n' "$2" "$1" > "$SUMS/$1.recorded" &&
    (cd "$ARCHIVES" && sha "$1") > "$SUMS/$1.computed" &&
    cmp -s "$SUMS/$1.computed" "$SUMS/$1.recorded" &&
    cmp -s "$SUMS/$1.computed" "$ARCHIVES/$1.sha256"; then
    echo "$1: OK"
  else
    echo "$1: not the recorded archive, or its checksum file is missing or wrong" >&2
    return 1
  fi
}
checked=yes
gate "hgl-$VERSION-$PLATFORM.tar.gz" "$RELEASE_SHA256" || checked=no
gate "hgl-debug-$VERSION-$PLATFORM.tar.gz" "$DEBUG_SHA256" || checked=no
if [ "$checked" = yes ]; then
  W="$(mktemp -d)/clean unpack" && mkdir -p "$W" &&
    export HGL_NATIVE_CACHE="$W/../empty cache" &&
    tar -xzf "$ARCHIVES/hgl-$VERSION-$PLATFORM.tar.gz" -C "$W" &&
    export PATH="$W/hgl-$VERSION-$PLATFORM/bin:$PATH" &&
    cp -R "$REPO/examples" "$W/examples" &&
    cp -R "$REPO/docs/releases/$VERSION" "$W/note" ||
    { echo "unpack failed: stop" >&2; checked=no; }
else
  echo "checksum gate failed: stop; nothing unpacked" >&2
fi
```

Setup succeeded only if `checked` is `yes`. Pasted, stop when it says `stop`.
In a `-c` script, follow Setup with `[ "$checked" = yes ] || exit 1`; without
it the script goes on to the checks below with the caller's own `PATH`.

The gate passes an archive only when its digest is the handoff's and its
`.sha256` is, byte for byte, the line the tool prints for it. An earlier
pair with matching checksum files, or a current Release beside an earlier
Debug pair, stops it before anything is unpacked. After it passes:

1. `hgl --version` prints the version and hgraph tag. The release's
   `libexec/hgraph-sdk/hgl-sdk.txt` names the pinned tag and commit and
   `arrow=off`, with no `build-type` line. Unpacked into a second clean copy
   of the release, the debug archive's stamp adds `build-type=Debug`, and
   `libexec/hgraph-debug/hgl-debug.txt` is the version. From `$REPO`,
   `cargo run --locked -p hgl_build_tool -- verify --target TARGET RELEASE_TREE`
   and `... verify-debug --target TARGET DEBUG_TREE` pass, `TARGET` being
   `aarch64-apple-darwin` on macOS and `x86_64-unknown-linux-gnu` on Linux
   (the default is the macOS one), `RELEASE_TREE` the release's unpacked
   `hgl-$VERSION-$PLATFORM` directory and `DEBUG_TREE` the one that also has
   the debug archive unpacked into it.
2. In `"$W"`, the README's consumer commands exit 0.
3. In `"$W/note"`, the release note's commands print what the note shows.
4. From `$REPO`, `scripts/check-debug-release.sh "$ARCHIVES"` passes.

## Update the Homebrew tap

The tag run does this itself once it has published the release
(`scripts/release-tap.sh`, jobs `tap` and `tap-bottle` of **Release bundles**).
It leaves the tap PR open for the operator to review and merge; it never
merges. Which version the tap takes, a release now or a later one, is the
operator's choice: it follows the tag that is pushed.

- `tap` renders `Formula/hgl.rb` and `Formula/hgl-debug.rb` from the tap's
  `main`: each archive URL and source SHA-256 of the release (checked against
  the digest GitHub holds for the archive), no previous bottle stanza. It
  commits both in one commit on `codex/hgl-VERSION` and opens the PR. A rerun
  checks the PR found, open or merged, and opens none.
- `tap-bottle` dispatches **Homebrew bottle** on `main` with publishing,
  at that PR's head, waits for it, checks its artifact against the release's
  bottle asset, and adds the stanza to the PR as a second commit. A rerun
  reuses the successful run and adds the stanza once.

The tap token is minted from a GitHub App installed on the tap alone, with
contents and pull requests write. Configure it in this repository before the
tag: the `TAP_APP_ID` variable (the App's id) and the `TAP_APP_PRIVATE_KEY`
secret (its private key). Without them the `tap` job fails after the release
is published; the manual steps below finish the tap.
`scripts/check-release-tap.sh` checks the script offline and runs in CI.
**Tap token check** (`.github/workflows/tap-token-check.yml`) mints the same
token and reads the tap with it, writing nothing: dispatch it once to prove the
App id and key before a tag.

```sh
gh workflow run tap-token-check.yml --repo hhenson/hgl-compiler --ref main
```

Manual steps, when the jobs did not finish:

1. Once the compiler release is published, prepare a tap branch with the
   formula's new version and each platform's published archive URL and
   SHA-256. The Linux formula uses Ubuntu 26.04's GCC 15 and C++ runtime.
   Remove the previous version's bottle stanza. Move the `hgl-debug`
   formula in the same commit to the same version, with the release's
   `hgl-debug-VERSION-PLATFORM.tar.gz` URL and SHA-256: it depends on
   `hgl` and installs only for the same version, so the two move together
   and `brew upgrade` takes both. Its keg is not `hgl`'s, so `hgl`'s
   formula links its `libexec/libexec/hgraph-debug`, and each library's
   symbol file beside it, to `hgl-debug`'s, links that lead nowhere until
   `hgl-debug` is installed. Have that commit reviewed in
   [the tap PR](https://github.com/hhenson/homebrew-hgraph/pulls) and keep
   the PR open for the bottle update.
2. Set `version` to the bare release tag and `tap_sha` to the full SHA of
   that reviewed commit in the tap. Dispatch **Homebrew bottle** on `main`
   with publishing enabled.

   ```sh
   gh workflow run homebrew-bottle.yml --repo hhenson/hgl-compiler --ref main \
     -f release_tag="$version" -f tap_sha="$tap_sha" -F publish=true
   ```

   The hosted Apple silicon macOS 26 job checks the formula against the
   published archive, installs it with `brew install --build-bottle`, and
   builds a relocatable `arm64_tahoe` bottle. The artifact keeps the bottle,
   SHA-256, generated stanza and manifest. The publish job verifies those
   bottle bytes and adds the tarball under Homebrew's download filename
   beside the source archive. Omitting the `publish` input keeps the run
   read-only.
3. Add the generated `bottle.rb` stanza **from the successful publish
   run** to the same tap PR. Its bottle SHA-256 is for the bottle tarball.
   Keep the published source archive's SHA-256 as the formula's source
   checksum. The stanza's `root_url` points to the matching compiler
   release. Verify an ordinary `brew install hhenson/hgraph/hgl` pours
   from the updated tap in an empty Homebrew prefix. Check `hgl --version`
   and `hgl check` after the pour. Run `brew audit --strict` and `brew test`
   on the formula before landing the tap PR.

Pouring the bottle needs Homebrew. Building or running an HGL program on
the hgraph target requires Apple Clang 21 or later, CMake and Ninja. The bottle
contains the SDK and its libraries. **Homebrew bottle** bottles `hgl` alone;
`hgl-debug` installs from its archive, which needs no build.

## Build an archive locally

Build from a clean checkout with the pinned Rust toolchain, CMake, Ninja,
Git and curl. On Apple silicon use Apple clang 21 or
later, with the command line tools' `dsymutil`. On x86-64 Ubuntu 26.04
install `gcc`, `g++-15` and binutils.

```sh
scripts/package-release.sh
```

The script uses the workspace's `hgl_build_tool` commands to prepare and
verify the archives. Before fetching sources, it compiles and runs a C++23
probe with the configured toolchain.

It fetches the pinned sources, builds the SDK and its dependencies twice,
optimised with their debug information split out and for debugging, builds
`hgl`, and prints the path and SHA-256 of the release archive and of the
debug archive in `target/release-bundles`. Pass an
output directory as the first argument and optionally a version tag as
the second. The script checks a supplied tag against the workspace
version. Set `HGL_BUILD_JOBS` to limit parallel builds.

A build without network (a forge builder's step) takes each source from a
directory named in the environment instead of cloning it:

| Variable | Holds, as a tree with no `.git` | Pinned version, from |
| --- | --- | --- |
| `HGL_RELEASE_SOURCE_FMT` | fmt's tree | `scripts/hgraph-dependencies.sh` |
| `HGL_RELEASE_SOURCE_SPDLOG` | spdlog's tree | `scripts/hgraph-dependencies.sh` |
| `HGL_RELEASE_SOURCE_SIMDJSON` | simdjson's tree | `scripts/hgraph-dependencies.sh` |
| `HGL_RELEASE_SOURCE_DATE` | date/tz's tree, which hgraph's own build fetches | `scripts/hgraph-dependencies.sh` |
| `HGL_RELEASE_SOURCE_HGRAPH` | hgraph's tree | `HGRAPH_TAG`, locked to `HGRAPH_COMMIT` and `HGRAPH_SOURCE_TREE` |

Each staged tree is checked against the pinned version, read from the
tree's own version files, and a wrong one fails, naming both versions.
The trees are read-only where they are staged: the script copies each into
its work directory and builds the copy, never in place. hgraph's tree
carries no version of its own; its commit is carried in the staged
directory's name, `hgraph-COMMIT`, as an archive of a tag carries its
commit ID (GitHub names an archive of a commit so). `HGRAPH_COMMIT` locks
the tag to one commit: the staged directory's commit, a clone's `HEAD` and
the `commit=` of both SDK stamps, fresh or from the native cache, must each be
it, so a source and stamps that agree on another commit of the tag are
refused (`require_hgraph_commit`, `scripts/hgraph-dependencies.sh`). A name
is only a claim: `HGRAPH_SOURCE_TREE` is the git tree of that commit's files,
its submodules left out, as an archive of the tag holds them, and the staged
tree's files must give it (`hgraph_source_tree`), so other contents under the
right name are refused, on a cache hit too. Each stamp must also name the tag
and `arrow=off`, the release's as a Release build and hgl-debug's as a Debug
one (`require_hgraph_stamp`); `hgl_build_tool verify` and `verify-debug`
check the same of the finished trees. The hgl-ai recipe stages the five sources with `[[source]]`
and sets the variables; unset, the script clones the pinned tags as
before, and hgraph's build fetches its date/tz.

For repeated local builds, set `HGL_RELEASE_NATIVE_CACHE` to a directory
to keep the verified SDK, dependency prefix and native license notices,
and the debug archive's tree under `debug`. Packaging fetches the pinned
hgraph source even when it uses cached libraries, and checks that both SDKs
were built from that commit. With gdb on Linux or lldb on
macOS, `scripts/check-debug-release.sh DIRECTORY` checks the two archives
in DIRECTORY as the release jobs do.
An unpacked release bundle can also supply that prebuilt tree. The
macOS workflow job keeps its native and Rust caches in the runner's tool
cache. The Linux bundle job restores its verified native tree by an exact
key covering the pinned hgraph tag, build recipe and Linux toolchain.
The archive verifiers unpack the resulting bundles on fresh runners.
Use distinct local cache directories for each build platform.
Packaging reads a flat prebuilt tree only with umask `022` and without
staged dependency overrides. New trees go under `by-key/`, including the
default build. The key includes the process umask and, for staged fmt,
spdlog, simdjson and date, the names, modes and contents of the copies used
to build. Packaging builds without caching when a tree cannot be
fingerprinted, for example if it has a dangling link. Custom compiler or
linker flags, compiler header search paths, CMake compiler launchers and
`CMAKE_TOOLCHAIN_FILE` also cause packaging to build without caching
because these settings can read files outside the staged sources.
