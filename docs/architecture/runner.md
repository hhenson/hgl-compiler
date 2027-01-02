# Test runner

`hgl test` runs the cases of a program (TST-12 to TST-15). The runner is
not a stage: it drives the stages. A case is one of two kinds:

| Kind | What it is | State |
| --- | --- | --- |
| Rejection | A file (by its `module`/`application` line), import, declaration or named test expected to be rejected, marked with `# expect-error(category, "code")` | checked |
| Executable | A named test | run on the target `--target` names; listed and reported `not run` with none |

A rejection case is checked in four steps (TST-13):

1. Every `# expect-error` comment is read. It applies to the next line
   that is not an annotation. Where a declaration's documentation comment
   begins on that line with only spaces, tabs or comments before it, it
   applies to the line the declaration begins on: the annotation stands
   before the comment, never between the comment and its declaration
   (SDOC-1, TST-12).
2. The *owner* of each is found:
   - If an annotation applies to a file's `module` or `application` line,
     the whole file owns one declaration-owned rejection case (TST-18,
     TST-19, TST-21). Every line, annotation, and lexical or syntax error
     in that file belongs to that case, and no item inside it owns a case
     of its own.
   - Otherwise, the owner is the import, declaration or named test whose
     lines include that line. A blank or comment line, and the `test {`
     and `}` lines of an unnamed context have no owner. An item owns a
     case only when its lines are its own: one that shares a line with
     another item, the `module` line or a context's brace owns none, and
     that line has no owner.
3. The program is analysed with every owner left out (whole-file owners
   omitted completely). This *surviving* source must be accepted.
4. For each owner the program is analysed again with that owner alone
   put back. Its errors and its annotations must match one to one, by
   category, code, file and matched line. A diagnostic inside a text
   block or a block or documentation comment (including EOF inside an
   unclosed one) is matched at the line the construct begins on, or at
   the declaration's line where it falls in a declaration's documentation
   comment that TST-12 redirects there (TST-13). For a file owner,
   duplicate-file errors (`module.duplicate_unnamed`,
   `module.duplicate_part`, `application.duplicate_path`) report once in
   the owner's file and in no surviving file (TST-20).

An annotation finds its owner by line. In a file that does not itself own
a case, an error of the lexer or parser is an owner's only when it is
inside the owner: within its node, or just after its last token for
something missing there. A line is too coarse for that: text the parser
could place nowhere may stand after an item on its line, and is still
there with the item left out. Every other such error is the surviving
source's.

An error at the end of the file is on the file's last line (TST-13),
unless EOF is inside an unclosed text block or comment, in which case it
is matched at that construct's opening line. In a file that owns a case,
every lexical or syntax error (EOF included) belongs to the file's case
whatever ends the file (TST-18). Otherwise, an EOF error belongs to the
item that ends the file, which owns the last line and any lines between
its own and the last line when EOF cuts it short (TST-12); comments
after an item cut short by EOF are inside it, while a comment after a
whole item is not (TST-13). When an unnamed test context or unplaced text
ends a file that owns no case, nothing owns the line and the error is the
surviving source's, whichever item's line the file ends on.

Invalid metadata, an annotation with no owner, an unknown selector and an
error in the surviving source stop the run before any case (TST-14). A
case that does not match fails alone.

Each case is checked beside its surviving module (TST-13): the whole
surviving source, every module, test and documentation example of it. What
a case meets is the program's to say: imports, candidates of operators,
store keys and the tests that use them (UNIT-2, GEN-4b, GEN-6, TIME-12).
The whole surviving source is analysed once, in the tests' view, and its
cases are checked against that analysis on up to eight threads, or on the
calling thread where the system starts none.

`hgl check`, `doc`, `emit`, `build` and `run` read a program the same
way, through `hgl_runner::check_program` and the same selection (TST-14,
owner report on #1940): every rejection
owner is left out of the program, and every case is checked, integration
tests' among them. An error an annotation met rejects nothing: `check`
counts it (`rejection cases: N passed, M failed; K errors expected`) and
`check --json` lists it with `expected: true`. An annotation no error
met (`annotation.unmet`), an error in an owner no annotation expects,
and invalid metadata (`annotation.invalid`) are errors. A production
`build` or `run` analyses the surviving source in the production view:
it reports each error of the named tests and of their candidates
(TST-24), and leaves them out of its program (TST-1). That takes no
second analysis. `emit` analyses it with its tests and without its
documentation examples. Either checks its cases in the tests' view,
examples among them (SDOC-9). The driver keeps what the parser reports
of the examples apart for them: an error in a rejection owner's example
is its case's, and any other neither rejects the command nor stops a
case (SDOC-6). Where the examples reject the surviving source in that
view, the command is not rejected by it: each case is still checked, and
judged by its own errors, not by the surviving source's. An error that
an owner causes in an example of the surviving source is then no case's
(TST-24). The instrumentation commands `dump-typed-bodies`,
`dump-body-tree` and `dump-lowered` read annotations as comments.

The runner knows no target. `hgl_runner::run` hands the selected tests,
each named `module.path::name`, and the surviving source's analysed
program to an `Executor`, which says what became of each. No production
code implements `Executor`; one test does (`crates/hgl_runner/tests/rules.rs`).
Without `--target`, `hgl test` calls `run` with none, and every test is
`not run`. `hgl test --target hgraph` does not call `run`: the hgraph
build driver calls `hgl_runner::prepare_all` for the checked cases and
the surviving program, then writes, builds, launches and reports the
tests itself (`crates/hgl_driver/src/launch.rs`). The hgl-rust driver
uses `hgl_runner::prepare` and builds with Cargo. See [The hgl-rust target](cli.md#the-hgl-rust-target).

An integration test is left out of a run (TST-17): it is no case of the
run, and is not listed. `--integration` asks for them all, and `--test`
with its name asks for that one. `--integration-only` selects integration
tests and their rejection cases alongside declaration-, import-, and
file-owned rejection cases. It cannot be combined with `--integration`.

Repeat `--test-path PATH` to select cases in several files or directories.
A directory includes its subdirectories and sources reached through links
within it, including when the selector uses an alias for a source root.
A source reached through several paths contributes its cases once.
Selection and test inventories share the source loader’s unique names,
including escaped paths for non-UTF-8 filenames.
Each path must exist within the source roots. The path and name filters
combine when both are supplied.
Declaration- and import-owned cases are independent of the name filter
and are subject to the path filter. `--rejections-only` checks the
rejection cases selected by the other filters. Both targets judge only the
owners selected for the current run. A kept hgraph build records the
executable inventory and the selectable rejection owners. On reuse it
checks the selected owners against the current source snapshot. A build with
`--tests` checks every owner and reports those warnings in source order.

The runner still checks all sources given as roots, including dependencies
outside the selected paths. A native build's inventory records the file of
every case. With `--test NAME`, hgraph builds only the selected entries
and their dependencies. A later request can extend that build. A path
selection with no cases reports that no case was selected and prints zero
counts for rejection and executable cases.

| Outcome of a test | When |
| --- | --- |
| `passed` | It ran to its end |
| `FAILED` | An assertion did not hold or an error escaped. The line under it says which statement of the test, and what the host said |
| `not run` | No target was named; the target does not write a form the test needs, which the line under it names; or the host did not run it to an end. Such a test shows nothing (TST-14) |

Only a catalogued category and code can be expected, or, under
`constraint`, an accepted code of the module (TST-12, ERR-16): the code of a
call that an `expect` rejects where it is compiled (FN-20). Any other code
is invalid metadata, found once the surviving source is analysed.
`hgl_diagnostics::catalogue` lists them, and a test compares the list
with the pinned chapter. Every code of the lexer and the analyser but a
listed one is there, so a case can expect a name or module rejection as it can a lexical one.
The parser's code for its own nesting limit is local and can be expected
by no case. Nor can an error that no owner covers, such as a repeated
documentation comment outside a file-owned case.

| Exit status of `hgl test` | When |
| --- | --- |
| 0 | Every selected case passed, or none was selected, which the output says |
| 1 | A case failed, or the run was stopped |
| 2 | Nothing failed and a selected test was not run. `--rejections-only` selects no test |
| 130 | `hgl test --target hgraph` was interrupted while running test executables |

For TST-13 the analyser builds the untyped bodies once, including omitted
items. Each item check restores its import or declaration and the associated
documentation examples, then runs the semantic passes independently.
Whole-file cases (TST-18) rebuild the tree with the missing file present.

A case is judged by its errors, so the runner asks for those alone
(`RejectionChecks::check_errors` and `check_file_errors`). That leaves out
the search for candidates that tie, which can only warn (GEN-6h). It also
leaves unread the body of each surviving function and test that the item
neither reaches nor changes, so a case costs about what its item does (#5260).
Names, signatures, constants, defaults and the bodies of candidates are read
in every case. `rejection_cases` of `hgl_analyser` says which bodies those
are and by which rules none of them can have an error. A case is read whole
where its item is, or changes:

- an item of core, an operator of core, a dispatch or a mesh
- a struct with a parent, or what reaches one in a program with a dispatch or
  a mesh (GEN-39d)
- an import, in a program with a dispatch or a mesh: it leads to structs that
  no name shows (GEN-39d.1)
- an interface, an adaptor, a part of a native declaration, a run statement,
  an application's file, or an `errors` block beside another
- a name that an import or a candidate of the same module has too
- a store key that the surviving source uses with another type in the same
  program (TIME-12): this case is read twice. Another application is another
  program (UNIT-14)

The runner reports a case's bracket warnings too (EXPR-9), which this check
keeps. `RejectionChecks::check` gives every diagnostic. The two are compared
on samples by the tests of `hgl_runner`, and on the cheat sheet and core's
conformance tree by its nightly ones. The sheet's test prints which of its
cases are read whole, and fails if they are a quarter of them.

## Case results

`hgl test --results-json FILE` writes a JSON array in report order, with
or without a target (TST-14, TST-15). The terminal report stays the same.
An empty selection writes `[]`. A run stopped before checking writes no
report. Use a new file for each run. An existing file or a write error
gives status 2. A debug build makes a launch plan and excludes this option.

Each object has `module`, `name` (the owner's label where unnamed),
`kind` (`rejection` or `executable`), `outcome` (`passed`, `failed` or
`not_run`), `reason` (the explanation, null on success) and `place`.
The place gives `file`, `line` and `column` at the rejection owner, test
name or example fence. Lines and Unicode scalar columns start at one.

`cause` distinguishes missing errors alone (`"missing"`), unequal traces
(`"difference"`) and a target refusal such as `{"unsupported":"an eval"}`.
Other cases have a null cause.

## The record of a run

`hgl test --target TARGET --record FILE` writes what each run of a test
published, so that two targets can be compared cell by cell. The help does
not show it: it is for the compiler's own checks. The outcomes, what is
printed and the exit status are those without it. `FILE` is made, or
emptied, before anything is read, and written once the outcomes are known: a
command that ends before then leaves it empty, which is no record. A record
that cannot be written makes the status 1. The writer takes an exclusive
lock before clearing the file and holds it through the write. A competing
writer fails without changing the record.

The driver keeps complete lines from the host's results file after an
interrupted run. Before clearing old results, it compares the results file
with the open record by file identity. If they are the same file, the driver
reports that host's cases as `not run` and writes the record.

The first line is `target NAME`, the word `--target` takes. Each executable
case follows, in the order `hgl test` prints them. Each line ends with a line
feed:

| Line | Meaning |
| --- | --- |
| `test NAME` | The case, by its full name (TST-15). Its runs follow, in the order they began, then its outcome |
| `eval LINE` | A run (CRUN-1) begins, made by the statement of the test's own body that starts at `LINE` of its source |
| `cell TIME TEXT` | The result published (TST-5). `TIME` is whole microseconds after the run's start |
| `ended` | The run stopped normally |
| `broke CODE` | The run failed, with its execution code, or `-` where it has none |
| `passed` | The test ran to its end |
| `failed LINE` | It failed, in the statement that starts at `LINE`; 0 where that is not known |
| `stopped` | Its process stopped while it ran |
| `not run` | The target did not run it |

- **The line of a run** is that of the outermost statement: an `eval` on line
  48, within an `assert raises` that starts on line 47, is `eval 47`. So is
  each run of an `if` or a `for`, by the line where that starts.
- **Runs.** Every `eval` in simulation, one inside `assert raises` too. An
  eval with no result has no cell. A run in real time is left out: its times
  differ from run to run. A run whose graph is not built, for its bounds or
  a failure of its wiring, is an `eval` and a `broke`. Where one run is made
  as another's graph is built, its lines come whole before the other's.
- **A run that broke** keeps the cells it published before that, the ones of
  the cycle that failed among them where the target still has them. The hgraph
  target has: hgraph stops a failed graph's nodes, core's `record` puts its
  entries in the store as it stops, and the host reads the store after that.
  The Rust test host also observes the result through a dependent node.
  It keeps a cell on a failed cycle if that node ran before the failure.
- **A run cut short**, as its process stopped or its test reached its time
  limit (TST-17), has no `ended` or `broke`.
- **A failure's message** is in no line: it names a target's nodes.

`TEXT` is the value published, the delta, or the delta, `, holding ` and the
value the result holds after its cycle. The result's type says which:

| Result | `TEXT` | Example |
| --- | --- | --- |
| A type that is its own delta (TYPE-16): a scalar, an enum, a `result`, an `error`, a native type, an `any` | The value | `7`, `ok(7)` |
| `P?`, where P is such a type | The value or `null`, not the delta | `7`, `null` |
| `atomic<V>`, V not nullable | The value, once | `[1, 2]` |
| `atomic<W?>`, where W is such a type | As `W?` | `7`, `null` |
| `atomic<W?>`, any other W | The delta and the value held | `delta<atomic<list<i64>?>>(value: [2]), holding [2]`, `delta<atomic<list<i64>?>>(), holding null` |
| A struct, a tuple, a list, a set, a dictionary, or a nullable one | The delta and the value held | `delta<tuple<i64, str>>(updated: (2, "a")), holding (2, "a")`, `delta<set<i64>>(added: {3,}), holding {1, 3}` |
| `rolling_window<V, ...>` | What arrived, as an `atomic<V>` has it, and never a value held | `7` |

- A value held whose parts are not all valid is left out, `, holding ` with it:
  `delta<demo::Quote>(bid: 2)`.
- Within a delta each changed part is its own delta: a nullable one is
  `delta<i64?>(value: 3)`, or `delta<i64?>()` for a null, and not `3`. An
  atomic one is its value.
- A window within a composite is named with no bounds, `rolling_window<i64, ...>`,
  and held as the list of its samples:
  `delta<tuple<rolling_window<i64, ...>, i64>>(updated: (1, 1)), holding ([2, 1], 1)`.

A failed trace comparison prints the same, but for an `atomic<V>`, whose value
it may print twice. In every text:

- A value is written as the language writes it, at any depth: a `date`, a `time`
  and a `datetime` are literals, `@2026-11-22T09:30Z`, also in a set, and not the
  text of `convert<str>` (FMT-5). An `f64` has the shortest
  digits that read back as it; `-0.0` and `0.0` differ; every NaN is `nan`.
  From 1e16 and below 1e-4 it has an exponent: `1e16`, `5e-324`.
- The members of a set and the entries of a dictionary are in the order of the
  bytes of their text, unsigned, at any depth, so 10 comes before 9. An entry's
  text is the whole of `KEY: VALUE`: `10: "a"` comes before `1: "b"`, as `0`
  comes before `:`. The positions a list's
  or a tuple's delta names are in the order of their numbers, and the fields of
  a struct in the order of its declaration.
- A backslash, a line feed and a carriage return are `\\`, `\n` and `\r`. That is
  done to the whole text, after a `str` is written as its literal: the `str` of the
  three characters `"a"` is `"\\"a\\""`.
- A `requestor_id` and a `request_id` are decimal numbers: the clients of a
  run are 1, 2 and so on, and so are its requests, in the order they are made.
  The rules give an id's text no form (CSVC-23): this one is the record's.
- An `any` is the text of the value it holds, and `any()` where it holds none.
  A value of an abstract struct is that of the struct it holds.
- A native type's text is its author's (NATIVE-6). The one value with no text is
  an error's context (ERR-4). A result whose type has a part with no text gives
  one cell, `?`, where it first published. Where only the value has one, in an
  `any` or an abstract struct, the cell of that publication is `?` and the
  others are written.

The test host writes the lines of the runs into its results file, between
`start N` and the outcome, with the test's number after the first word and the
line of the generated file in `eval` (`hglrt/host.h`, `hglrt/record.h`). The
driver writes the names and the lines of the source
(`crates/hgl_driver/src/record.rs`). The host of the hgl-rust target
(`runtime/rust/test_host`) has the same command line and results file, but its
lines are those of the HGL source, and it writes cells of scalars, of enums, of sets and
dictionaries of scalars, of structs, tuples and fixed lists, of dictionaries of these,
and of an `atomic` struct, tuple or list, of a fixed length or not, whose parts have a
text here.
A test with a result of another type is `not run`.

### A trace on the hgl-rust target

A trace written out is given to an input by the engine's own `replay`
(`Wiring::replay`, `runtime/rust/src/replay.rs`), not by core's, which needs
`yield`. The generated code gives it a list of times since the run's start, in
microseconds, and values:

| Trace | List |
| --- | --- |
| `[1, _, 2]` (TST-6) | `(0, 1), (2, 2)` |
| `[2us: 5, 7us: 6]` (TST-7) | `(2, 5), (7, 6)` |
| `[]`, `[_, _]` | empty |

- It is a source that wakes itself for one value after another and publishes each as
  it is, an equal one too (CEVAL-3). An empty list makes no cycle.
- Two traces with a value at one time make one cycle.
- The trace of a struct is one list for each field that its declared type has, down
  to the scalars. A cell gives a value to each field that it names (TST-5). A whole
  value gives null to an optional field that it leaves out (TYPE-5), and a null in a
  delta is no update (TYPE-16).
- That of an `atomic` struct, tuple or list, of a fixed length or not, is one list of
  whole values (TYPE-9).
- The trace of a set or a dictionary of scalars is given to `Wiring::replay_edits`.
  Each cell is an edit: a whole value or a change (TST-5, TYPE-16). It publishes the
  net change of what the source holds (TIME-7). So a set given the members that it
  has, or a change of nothing, is no tick once the source is valid. An entry that is
  given again is one.
- That of a dictionary of structs, tuples or fixed lists is given to
  `Wiring::replay_entries`. A change of an entry publishes the parts that it names, and
  the others keep their value and their time (TYPE-16).
- No cycle runs at the run's end or after it, so the values from there on are not
  published (CRUN-2).
- A value or a key that is no literal is bound to a name before the cells are made, in
  the order written (EXPR-2). For an input that is in the closure that wires the run.
- `Running::keep` makes a run whose recording the test reads later: a `let` of an
  `eval`, one compared with such values, or one with a key that counts from a start
  known only then. So is one that is compared with another or after options (EXPR-13).
  `Recording` is compared, replayed at its instants or given to a
  `const fn` (TST-16).
- Declined, so that the test is `not run`: a trace taken from another `eval` in the
  call, a kept one of a type that is no scalar, an enum, a nullable of one or a window
  of any of these, a change that is not written out, a delta of a scalar, one that takes a
  struct's field away, or a literal key past the year 9999.
- An input key before the resolved start fails construction with
  `trace.before_start` (TST-7, ERR-19). An expectation can compare a key
  before the start (TST-4).

The target accepts any ordinary value as a `start`, an `end` or a `length` and reads
datetime keys relative to that start. The test host compares the publications
of a scalar, of a set or a dictionary of scalars, or of a dictionary of structs,
tuples or fixed lists, with those written out (TST-4). Of a collection, a cell written whole is compared with what the result holds after
its cycle, and one written as a delta with its change, neither by an order (TST-5).
A `Recording` that is made for a comparison with another has the changes alone. Any other
has what the result held after each too.
What it holds is copied only for the cycles of whole cells, or for each one where
runs are recorded, so a failure at a delta may name the change alone. The host reports
the first differing offset and both values after a successful run. A run that
fails retains its partial record. An `assert raises` block accepts a matching
execution failure only after successful cleanup (TST-10, TST-11). Its runs
share the enclosing statement's location, as on hgraph.

`crates/hgl_rust_driver/tests/goldens/traces` has a program of such traces and
hgraph's record of it. A test that needs Cargo compares the two targets.

`hgl_build_tool compare-records LEFT RIGHT [--accepted FILE]` compares two:

```text
demo.recorded::a_lost_key: line 43, at 1us
    left:  cell 1 delta<dict<str, i64>>(updated: {"c": 3}, removed: {"b",})
    right: cell 1 delta<dict<str, i64>>(updated: {"c": 4}, removed: {"b",})
tests: 6 compared, 1 different, 0 only on the left, 0 only on the right, 0 accepted, 0 pending
```

It prints the first difference of each test, then the counts. A test that ran
on one side alone differs too, unless the other side's target lists it as not
run yet (its `unsupported_cases.toml`). A test that ran on neither side needs
an entry in both targets' lists. A listed test that did run must be taken off
its target's list. Record comparisons account for cases present in at least one
record, including when the run was filtered. The Rust baseline checks every
entry in its list against the full kept HGraph record. A case can occur only
once in a target's list. The Rust list accepts only the top-level executable
entries.
`pending` counts the tests whose skips were all listed.
Status 0 requires at least one comparison and no unresolved differences.
Status 1 reports a failed comparison. Status 2 reports unreadable or invalid
input, including a record with only a target header.

`--accepted` names a list of the differences that are right, each with its
test, its kind (`failure-order`: no rule orders the two failures, ERR-17;
`hgraph-wrong`: hgraph is wrong by a rule), a reason and an issue:
`crates/hgl_hgraph/ci/accepted_differences.toml`, which is empty. An entry can
excuse a difference between two runs of the same test. The entry fails the
comparison if it excuses no difference and either record has a test of the
same module.

### The judge

`hgl_build_tool judge --target NAME [--folder F] [--write-expected]` holds one
target to records that belong to no target. Run it at the workspace's root, or
give that with `--root`. `--hgl` names the compiler, by default the `hgl` on
the `PATH`. `conformance/pack.toml` says what it runs. No pack is checked in
yet. Its paths start at the workspace's root:

```toml
[[folder]]
name = "baseline"
root = "runtime/rust/tests/baseline"
expected = "conformance/expected/baseline.txt"

[pending]
hgl-rust = "conformance/pending/hgl-rust.toml"
```

- **An expected record** has the form above, with `expected` as its first line.
  Every case in it ends with `passed`. A folder of rejection cases alone has
  that line and no more. `--write-expected` writes the records of the selected
  folders from a run on hgraph, and refuses any other target. It writes only if
  every case of them passed. Take a record once. After that, change it only in
  a change that cites the rule.
- **A pending list** has the form `"REASON" = ["module::case"]`, without tables.
  The reason is the form that the target reports as unsupported. A case that
  fails is not pending, so a list with the tables `rejections` and
  `differences`, which `check-core` reads, is refused. Each target of the pack
  has a list, which may be empty. A listed case needs an expected record, and
  is pending only in the folder that has it.

Every path of the pack starts at the root and has no `..`. The `root` of a
folder is a directory inside the workspace, also through its links, or `.` for
all of it. No two of the records and lists may be one file, also through a
symbolic or hard link or by names that differ only in case. `--write-expected`
writes only a regular file inside the root that is no source of the pack, or
makes a new one there that neither becomes one nor gives one, as by a link from
the sources that leads to a source once the file and its directories are there.
Outside the directories of the sources it can have any name, also `*.hgl`. It
follows a link, and refuses one by or to a directory that is not there. Nor may
a new file break a link from the sources, as one that goes through the file as
if it were a directory. It checks this before the run, and again under the
lock. There it also reads `pack.toml` again, and refuses one that says
something else than before the run. It makes every new file beside its place
before it replaces the first, each by a rename. A file keeps its permissions,
and a link to one stays.
If a file cannot be replaced, the command puts those before it back. For one
that it cannot put back, it names the copy of the old file, which it keeps. So
each file is whole at any time, but the files together are not one step: a
command that is killed between two renames leaves some old and some new. Run it
again. Writers of one pack wait for each other by a lock on
`conformance/.judge.lock`, which stays. The rules for a new record hold for the
lock too, and it may not be a link. No two folders may have a case of one
name, and nothing is written that would give a pack with two. Nor is anything
written that would leave a listed case without its record, or without one of
the lists, once every folder has a record: to rename a case, change the lists
first.

The judge refuses a link below a folder's root that leads outside the
workspace, and names the folder and the link. A source there is not part of the
commit, so a result that rests on it says nothing about the commit. It looks at
the links of the selected folders before it runs any, and at those of each
folder again after its run. A link that leads to another place inside the
workspace is followed, and one that leads to nothing is skipped. Only the judge
refuses: `hgl test` and `check-core` follow a link wherever it leads.

Each folder is one `hgl test`. The judge reads its results and its record, and
ignores which target the record names. Each of these is a fault:

| Fault | Meaning |
| --- | --- |
| Failed | The case failed, listed or not |
| Differs | It passed, and its record is not the expected one. The first difference is shown |
| Pending, and passes | Take it off the list |
| Not listed | It did not run, and the list does not give that reason for it |
| Missing | It has an expected record, and the run has no result or record of it |
| No expected record | It passed, or is listed as pending, and its folder has no record of it |
| Disagree | The run's results and its record do not say the same of it: the results lack it or have it twice, or the outcomes differ |

A case of the sources that the run does not report by its name and place is a
fault too, as is an exit status that does not fit the results. Status 0 means
no fault, 1 a fault, and 2 input that cannot be read or is refused, such as a
pack without a list for the target, a root or link that leads outside the workspace or a
record that is cut short, also with `--write-expected`.

### The baseline programs

The engine's baseline programs use hand-wired graphs and compare their records
with hgraph in every `cargo test`. The Rust driver also checks records from
generated scalar nodes in `crates/hgl_rust_driver/tests/goldens/nodes`.

| File | Holds |
| --- | --- |
| `runtime/rust/tests/baseline/*.hgl` | The programs, each test on one line |
| `runtime/rust/tests/baseline/hgraph.txt` | hgraph's record of them |
| `runtime/rust/tests/common/`, `crates/hgl_build_tool/tests/baseline/w107.rs` | Hand-written nodes. The engine's own tests also use the shared nodes in `tests/common/` |
| `crates/hgl_build_tool/tests/baseline.rs` | Wires each program, simulates it with the test host's `simulate`, or with the `start`, `end` and `length` in its `eval` and a clock that is a script, writes the record `target hgl-rust` and runs `compare-records` |
| `runtime/rust/ci/unsupported_cases.toml` | The tests that the engine does not run yet, by what is missing |

`check-core --target` does not offer `hgl-rust`: no suite runs on it.

To add a program:

1. Write it in a module of `baseline/`, with a line for each test:
   `test chain_10 { eval chain(n: 1000, length: 10) }`. One that fails stands
   in `assert raises("CODE") { ... }`.
2. Write hgraph's record again, with `HGL_HGRAPH_SDK` set, and read what
   changed in it:
   `hgl test runtime/rust/tests/baseline --target hgraph --record runtime/rust/tests/baseline/hgraph.txt`.
   An SDK test of `crates/hgl_cli/tests/hgraph/records.rs` makes the record too
   and fails where the file differs.
3. Write its nodes in `tests/common/` or beside `baseline.rs`, and register
   the case with the baseline harness. Where the engine cannot run it yet,
   name the test in the engine's
   `unsupported_cases.toml` instead. Once it runs, the comparison fails until
   the name is taken off.

The test writes results of type `i64`, and dictionaries of them, also in a
dictionary. The keys of `keys.hgl` are the texts and structs of the program. The
modules that the engine's own tests also run with numbers wire a number for a
`str` key, and the record has its letter. A node reads the dictionary and writes the
cell, as core's `record` does on hgraph. So where a `map` fails there is no cell
for that cycle, though its result holds what the other members wrote (MAP-12): a
node that fails wakes no reader.

A cell that differs is a fault of one side: `accepted_differences.toml` takes it
only with a rule and an issue.

`hgl_build_tool check-core ... --record DIR` keeps the record of each of core's
suites, `DIR/MODULE.txt`. No CI step does: a second run of the packs would
double the longest step.
