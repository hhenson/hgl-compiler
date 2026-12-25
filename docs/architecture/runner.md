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
way, through `hgl_runner::check_program` and the same selection (owner
report on #1940; hgl_spec#504 asks TST-14 to say so): every rejection
owner is left out of the program, and every case is checked, integration
tests' among them. An error an annotation met rejects nothing: `check`
counts it (`rejection cases: N passed, M failed; K errors expected`) and
`check --json` lists it with `expected: true`. An annotation no error
met (`annotation.unmet`), an error in an owner no annotation expects,
and invalid metadata (`annotation.invalid`) are errors. A production
`build` or `run` analyses the surviving source in the production view: it
checks test bodies, and leaves out what only tests see, their candidates
(GEN-6, TST-1), before it drops their artifacts. `emit` analyses it with
its tests and without its documentation examples. Either checks its cases
in the tests' view, examples among them (SDOC-9). The driver keeps what the
parser reports of the examples apart for them: an error in a rejection
owner's example is its case's, and any other neither rejects the command
nor stops a case (SDOC-6). Where that view rejects
the surviving source and the command's own view does not, the command is
not rejected by it: each case is still checked, and judged by its own
errors, not by the surviving source's. The instrumentation commands
`dump-typed-bodies`, `dump-body-tree` and `dump-lowered` read annotations as
comments.

The runner knows no target. `hgl_runner::run` hands the selected tests,
each named `module.path::name`, and the surviving source's analysed
program to an `Executor`, which says what became of each. No production
code implements `Executor`; one test does (`crates/hgl_runner/tests/rules.rs`).
Without `--target`, `hgl test` calls `run` with none, and every test is
`not run`. `hgl test --target hgraph` does not call `run`: the hgraph
build driver calls `hgl_runner::prepare_all` for the checked cases and
the surviving program, then writes, builds, launches and reports the
tests itself (`crates/hgl_hgraph_driver/src/hgraph.rs`).

An integration test is left out of a run (TST-17): it is no case of the
run, and is not listed. `--integration` asks for them all, and `--test`
with its name asks for that one. `--integration-only` selects integration
tests and their rejection cases. It excludes standalone rejection cases
and cannot be combined with `--integration`.

Repeat `--test-path PATH` to select cases in several files or directories.
A directory includes its subdirectories. Each path must exist within the
source roots. The path and name filters combine when both are supplied.
Declaration- and import-owned cases are independent of the name filter
and are subject to the path filter. `--rejections-only` checks the
rejection cases selected by the other filters.

The runner still checks all sources given as roots, including dependencies
outside the selected paths. A native build's inventory records the file of
every case. Changing the selection reuses the same workspace build. A path
selection with no cases reports that no case was selected and prints zero
counts for rejection and executable cases.

| Outcome of a test | When |
| --- | --- |
| `passed` | It ran to its end |
| `FAILED` | An assertion did not hold or an error escaped. The line under it says which statement of the test, and what the host said |
| `not run` | No target was named; the target does not write a form the test needs, which the line under it names; or the host did not run it to an end. Such a test shows nothing (TST-14) |

Only a catalogued category and code can be expected (TST-12).
`hgl_diagnostics::catalogue` lists them, and a test compares the list
with the pinned chapter. Every code of the lexer and the analyser is one,
so a case can expect a name or module rejection as it can a lexical one.
The parser's code for its own nesting limit is local and can be expected
by no case. Nor can an error that no owner covers, such as a repeated
documentation comment outside a file-owned case.

| Exit status of `hgl test` | When |
| --- | --- |
| 0 | Every selected case passed, or none was selected, which the output says |
| 1 | A case failed, or the run was stopped |
| 2 | Nothing failed and a selected test was not run. `--rejections-only` selects no test |

For TST-13 the analyser builds the untyped bodies once, including omitted
items. Each item check restores its import or declaration and the associated
documentation examples, then runs all semantic passes independently.
Whole-file cases (TST-18) rebuild the tree with the missing file present.

## The record of a run

`hgl test --target hgraph --record FILE` writes what each run of a test
published, so that two targets can be compared cell by cell. The help does
not show it: it is for the compiler's own checks. The outcomes, what is
printed and the exit status are those without it. `FILE` is made, or
emptied, before anything is read, and written once the outcomes are known: a
command that ends before then leaves it empty, which is no record. A record
that cannot be written makes the status 1.

The first line is `target NAME`, the word `--target` takes. Each executable
case follows, in the order `hgl test` prints them. Each line ends with a line
feed:

| Line | Meaning |
| --- | --- |
| `test NAME` | The case, by its full name (TST-15). Its runs follow, in the order they began, then its outcome |
| `eval LINE` | A run (CRUN-1) begins, made by the statement of the test that starts at `LINE` of its source |
| `cell TIME TEXT` | The result published (TST-5). `TIME` is whole microseconds after the run's start |
| `ended` | The run stopped normally |
| `broke CODE` | The run failed, with its execution code, or `-` where it has none |
| `passed` | The test ran to its end |
| `failed LINE` | It failed, in the statement that starts at `LINE`; 0 where that is not known |
| `stopped` | Its process stopped while it ran |
| `not run` | The target did not run it |

- **Runs.** Every `eval` in simulation, one inside `assert raises` too. An
  eval with no result has no cell. A run in real time is left out: its times
  differ from run to run. A run whose graph is not built, for its bounds or
  a failure of its wiring, is an `eval` and a `broke`. Where one run is made
  as another's graph is built, its lines come whole before the other's.
- **A run that broke** keeps the cells it published before that, the ones of
  the cycle that failed among them where the target still has them. The hgraph
  target has: hgraph stops a failed graph's nodes, core's `record` puts its
  entries in the store as it stops, and the host reads the store after that.
- **A run cut short**, as its process stopped or its test reached its time
  limit (TST-17), has no `ended` or `broke`.
- **A failure's message** is in no line: it names a target's nodes.

`TEXT` is what a failed trace comparison prints of a publication:

- The delta. Where the type's delta is another type than its own and the test
  reads the result whole, `, holding ` and the value held follow, if every
  part of it is valid.
- A value is written as the language writes it. An `f64` has the shortest
  digits that read back as it; `-0.0` and `0.0` differ; every NaN is `nan`.
  From 1e16 and below 1e-4 it has an exponent: `1e16`, `5e-324`.
- The members of a set and the entries of a dictionary are in the order of the
  bytes of their text, at any depth, so 10 comes before 9. The positions a list's
  or a tuple's delta names are in the order of their numbers, and the fields of
  a struct in the order of its declaration.
- A backslash, a line feed and a carriage return are `\\`, `\n` and `\r`.
- A result whose type, or a part of it, has no text gives one cell, `?`, where
  it first published.

The test host writes the lines of the runs into its results file, between
`start N` and the outcome, with the test's number after the first word and the
line of the generated file in `eval` (`hglrt/host.h`, `hglrt/record.h`). The
driver writes the names and the lines of the source
(`crates/hgl_hgraph_driver/src/hgraph/record.rs`). A target that writes a test
host of its own may do otherwise: the file is what is compared.

`hgl_build_tool compare-records LEFT RIGHT [--accepted FILE]` compares two:

```text
demo.recorded::a_lost_key: line 43, at 1us
    left:  cell 1 delta<dict<str, i64>>(updated: ["c": 3], removed: ["b"])
    right: cell 1 delta<dict<str, i64>>(updated: ["c": 4], removed: ["b"])
tests: 6 compared, 1 different, 0 only on the left, 0 only on the right, 0 accepted, 0 pending
```

It prints the first difference of each test, then the counts. A test that ran
on one side alone differs too, unless the other side's target lists it as not
written yet (`unsupported_cases.toml`): it is then `pending`. One that ran on
neither is not compared. The status is 0 where nothing differs, 1 where
something does, and 2 where a file cannot be read or is no record.

`--accepted` names a list of the differences that are right, each with its
test, its kind (`failure-order`: no rule orders the two failures, ERR-17;
`hgraph-wrong`: hgraph is wrong by a rule), a reason and an issue:
`crates/hgl_hgraph/ci/accepted_differences.toml`, which is empty. An entry for
a test that does not differ fails the comparison, where either record has a
test of the same module.

`hgl_build_tool check-core ... --record DIR` keeps the record of each of core's
suites, `DIR/MODULE.txt`. No CI step does: a second run of the packs would
double the longest step.
