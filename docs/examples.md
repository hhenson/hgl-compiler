# Checked documents

An example's README, and release notes, show HGL, commands that run it,
and what those commands print. A checked document is one whose shown code,
commands and output the tests keep true. The [examples](../examples/README.md)
are checked documents.

## The pair

A checked document is a Markdown file and the directory of `.hgl` sources
it explains:

| Document | Sources |
| --- | --- |
| `examples/NAME/README.md` | `examples/NAME/` |
| `docs/releases/VERSION.md` | `docs/releases/VERSION/` |
| [`docs/cheat-sheet.md`](cheat-sheet.md), and the page of each topic, `docs/cheat-sheet/TOPIC.md` | `docs/cheat-sheet/` |

The examples are found by listing `examples/`, and the release notes by
listing `docs/releases/`. Another kind of document is
added to `checked_documents` in `crates/hgl_cli/tests/common/checked.rs`
as a `Checked::new(document, sources)` pair. Every checked document gets
an entry `test_name: "DOCUMENT" reads ["FILE", "FOLDER/**"];` in the list of
`crates/hgl_cli/tests/hgraph/document_cases.rs`, which makes it an ignored test
that runs the document's commands in a copy of the pair's sources.

The document is the declaration. There is no manifest and no file of
expected output.

## What a document shows

1. **Commands and output.** A `console` fence holds `$ hgl ARGS` lines,
   each followed by the standard output it prints. A `? N` line
   straight after the command says it exits with status N; with none, it
   exits with 0. The arguments are split as a POSIX shell splits them.
   Each command runs with the built `hgl`, in a copy of the source
   directory: the checkout is not written.

   In an example's README, a line containing only `...` stands for zero
   or more whole lines of output. The lines shown still match in order,
   and the exit status is checked separately. For an example's `hgl test`
   run, show a few cases, including a passing executable case. Put `...`
   before, between and after the shown cases so added cases and totals
   can fall in those gaps.

   An example's README leaves out the line number of a rejection case, which
   `hgl test` prints: it shows `FILE NAME` for `FILE:LINE NAME`, as in
   `passed   rejection   ./generic_stats.hgl const fn mixed_currencies`. So
   moving a declaration changes no README. Release notes show the output
   exactly, line numbers included.

   This transcript shows the exit status and summary when no target is
   given.

   ````markdown
   ```console
   $ hgl test .
   ? 2
   not run  executable  examples.pricing::a_value_function_is_called_with_values
   not run  executable  examples.pricing::the_price_waits_for_both_sides
   not run  executable  examples.pricing::the_widest_spread_is_published_when_it_grows
   not run  executable  examples.pricing::the_midpoint_uses_both_sides_of_the_selected_venue
   rejection cases: 0 passed, 0 failed
   executable cases: 4 not run: no target was given to run a test on
   ```
   ````

   What a program writes to standard output is part of what `hgl run`
   prints, before the run's publications. What it writes to standard error
   is not compared.

   A `console no-run` fence is shown only, for a run whose output is not
   fixed, such as one in real time; the text says so.
2. **Targets.** A document claims a target by showing a command that runs
   on it: `hgl test . --target hgraph`, or `hgl run .` with any
   `--application`, `--arg` or `--config`. What is shown is run; what is
   not shown is not claimed. There is one target, `hgraph`. `eval` is no
   second target: it is a simulation (`assert eval` in a test, an `eval`
   application), and it runs on `hgraph`.
3. **Shown code.** An `hgl` fence is consecutive lines of one source file
   of the directory, compared without the indentation they share. An
   `hgl no-run` fence, the word SDOC-9's fences use, is shown only, for
   code the text says is rejected, and for nothing else. A fence of `hgl`
   or `console` takes no other word.
4. **Rules.** Each rule ID the prose cites is defined in the pinned
   specification or core, and is a link to the chapter that defines it:
   `https://github.com/hhenson/hgl_spec/blob/main/spec/language/CHAPTER.md`,
   or `https://github.com/hhenson/hgl_core/blob/main/spec/CHAPTER.md`. The
   rules have no anchors of their own. A word of a family no rule has,
   `UTF-8`, is no citation. A reference link, `[TYPE-11][types]` with
   `[types]: https://...` at the end, keeps the prose readable. Each link
   to a path resolves.
5. **An example's README** is a title, `# Name`, and the sections
   `Problem`, `Features`, `How it works` and `Run it`, in that order, each
   a `##` heading, and no other `##` heading. `Run it` shows at least one
   command that runs on a target and exits with 0: `hgl run`, or `hgl test`
   with `--target` whose output shows at least one executable case passed,
   and not `--help` or `--debug-build`, which run no program.
6. **The index**, `examples/README.md`, links every `examples/NAME/` once,
   under a `##` heading that is its feature area, and each of its links
   resolves.
7. **The cheat sheet.** `docs/cheat-sheet.md` is the index, and links each
   topic's page. The pages share the sources, and are one entry in
   `checked_documents`. On each page, the code in the first cell of each
   table row is in a source or an `hgl.toml` of the sources, line breaks
   aside. What the release refuses or the target
   declines is in the sources named `not_yet_*.hgl`, and a row says "not
   yet" where its code is only there. The pages show no command: the tests
   of their sources run on `hgraph`, where each passes but those of the
   `not_yet_*.hgl` sources, which must not run. So a change that closes a
   gap fails here until it corrects the row.

The sources of each document are accepted: `hgl test DIR` exits 0, or 2
where it runs no test, as with no target it runs none. A rejection case
(`# expect-error`) is part of what it accepts.

## Where it is checked

- `cargo test --workspace` checks items 2 to 7 for every checked document
  in `crates/hgl_cli/tests/documents.rs` without a C++ SDK.
  It also checks that each rejection case item 1 lists is one the runner
  finds in the sources: by file and name in an example's README, and at its
  line too in release notes.
  `every_checked_document_has_an_ignored_test`, in the `hgraph` test
  program but not ignored, checks that each document has a test there that
  the program lists as ignored.
- `cargo test --workspace --features nightly` also checks that the sources
  of every document are accepted.
- A pull request runs, of each document of which it changes a file, what that
  file reaches there (#5379). An example or a release note runs whole, once. So an
  example's README has commands over the whole folder that run all its tests,
  which `the_commands_of_an_example_run_all_its_tests` checks. The whole cheat
  sheet takes longer than the step has, so it runs the cases that the change adds
  or edits in its sources: a test, a runnable fence of a documentation comment
  (SDOC-9), or a rejection case with its `# expect-error`. A change that removes
  the `# expect-error` of a test or of a whole file adds each case that this
  uncovers. An integration test is among them. Each rejection case of a
  declaration, an import or a file in the same sources runs with them, as no name
  leaves one out (TST-14). Where only such cases changed, the tests with an
  expected error in those sources run too. Where a source changed and none of its
  cases did, as in a helper, all its cases run but the integration tests. Cases in
  other sources that use it run on main. A page of the cheat sheet runs nothing,
  and a change of a manifest or the lock in its folder runs all of it. This comes
  after the changed SDK fixtures, in the ten minutes that both share, the
  documents with an edited case first. A document that does not fit fails the step
  and is named.
- The plain SDK gate runs the pricing example. The full SDK suite runs
  item 1 for every document, and the run of item 7, in
  `crates/hgl_cli/tests/hgraph/documents.rs`, one test per document. Run
  them locally with
  `cargo test -p hgl_cli --test hgraph documents -- --ignored`.
- `crates/hgl_cli/tests/hgraph/document_cases.rs` lists each document's test
  with the files that it reads: a new document gets its line there.

Each item has a case of its own in `documents.rs` that fails: a wrong
output line, a wrong status, a fence not in the sources, an unknown or
unlinked rule, a missing heading, a `Run it` with no successful run, an
unlisted directory, a table row its sources do not bear out, and a document
whose SDK test is missing or not ignored.

## Writing an example

An example is a small program that solves a real problem, and the code a
reader would copy: idiomatic HGL, the specification's own spelling, no
workaround, and nothing internal. Prefer the plainest form that is right:
a value function lifted into the graph (FN-6) before a node written by
hand, and a node only where something is remembered or timed. Outputs are
exact: pick inputs whose results print exactly, not ones that end in
`...98`.

Where the form a rule gives is rejected, declined by the target or runs
wrong, the example writes no other form to the same effect. It leaves the
feature out and links the feature's issue, filing one if there is none,
and the author says so in Ready. Where the example has no point without
the feature, the author sends `blocked`.

A change that adds a capability adds an example or extends one, where a
practical one exists, and links it from the release notes. A new example is
better than a longer one.
