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

Each case is checked beside its surviving module (TST-13). Modules linked
by a `use`, either way round, form a group (UNIT-2, GEN-4b). A group with
a module that gives a core operator a candidate (`impl` or `native impl`)
is global: it is with every case, as core is (UNIT-11, GEN-6, NATIVE-1).
The other groups that use the global store are one group (TIME-8). A
case is checked with its own group, core and the global groups; a case
of core or of a global group, with the whole program. Tests and
documentation examples of the other modules are left out, as they are
private to their module (TST-1). A test or example that may use the
store or gives a candidate stays (TIME-8, GEN-6); a file's examples are
one tree to the analyser, and stay together when one of them does. The links
are read from the syntax, and more is taken than is needed. The surviving
source of each scope is analysed once, in the tests' view; a scope that is
the whole program reuses the surviving source's analysis. Its cases are
checked on up to eight threads. Where that analysis is rejected, no case
is checked: `test` runs nothing, `check` reports the errors, and a
production `build` or `run`, which reads no test, is not rejected by them
(TST-1, TST-14).

`hgl check`, `doc`, `emit`, `build` and `run` read a program the same
way, through `hgl_runner::check_program` and the same selection (owner
report on #1940; hgl_spec#504 asks TST-14 to say so): every rejection
owner is left out of the program, and every case is checked, integration
tests' among them. An error an annotation met rejects nothing: `check`
counts it (`rejection cases: N passed, M failed; K errors expected`) and
`check --json` lists it with `expected: true`. An annotation no error
met (`annotation.unmet`), an error in an owner no annotation expects,
and invalid metadata (`annotation.invalid`) are errors. A production
`build` or `run` analyses the surviving source without its tests, and
checks the cases in the tests' view. The instrumentation commands
`dump-typed-bodies` and `dump-body-tree` read annotations as comments.

The runner knows no target. It hands the selected tests, each named
`module.path::name`, and the surviving source's analysed program to an
`Executor`, which says what became of each. `hgl test --target hgraph`
gives it one made of the hgraph target and its build driver; without
`--target` it is given none, and every test is `not run`.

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
