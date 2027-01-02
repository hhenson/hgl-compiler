# Compiler rules

- For a person or a session that pushes from a clone of its own (a worker has no Git; its tool commits, pushes and opens the pull request):
  Before every push, check the branch's PR state on GitHub. If its previous PR
  is merged, fetch `origin/main`, start a fresh `codex/` branch from it, and carry
  forward only the new changes. Do not push follow-up commits to a merged PR's
  branch; open a new PR for the fresh branch.
- Keep documents, discussions, issues, and reviews terse. Avoid extended dialogue.
- The [language specification](https://github.com/hhenson/hgl_spec) and
  [core](https://github.com/hhenson/hgl_core) are the authority. Implement their
  rules; do not define language behaviour here. Report a gap or contradiction
  to the owning repository's issue tracker instead of deciding it in code.
- Behaviour of an earlier implementation is not a rule. Require no historical
  repository to understand this one.
- Keep the stages separate: lexer, parser, analyser, optimiser, transpiler.
  A stage reads only the previous stage's output and the diagnostics sink.
  Target knowledge lives only in a transpiler.
- Cite the specification rule (for example `LEX-8`) where code implements one
  and where a test checks one. A diagnostic uses the catalogued category and
  code when the specification has one, and is marked local when it has not.
- Keep `docs/rules.md` and the files under `docs/rules/` current: a rule is in
  `docs/rules/CHAPTER/RULE.md`, a core rule in `docs/rules/core/FAMILY.md`, and
  a rule of a chapter with no folder in `docs/rules/CHAPTER.md`.
  They list each rule of the pinned specification and core against the stage
  that implements it. Mark an entry `done` in the change that implements the
  rule and tests it, or `partial`, saying what is left, in one that
  implements some of it.
- A change that adds a capability adds an example under `examples/`, or
  extends one, where a practical one exists (#1216). An example's README
  and release notes are checked documents: keep the contract in
  `docs/examples.md`.
- A pull request that adds or changes something a user writes, or makes a
  "not yet" row work, updates its row in the topic's page,
  `docs/cheat-sheet/TOPIC.md`, and the row's tested source in
  `docs/cheat-sheet/` in the same pull request. A row holds the spelling, its
  result and its default. Behaviour belongs to the rule. A reviewer checks
  this; a missing or stale row is a finding.
- Document the code for a reader new to Rust: every crate and module says what
  it is for and where it sits in the pipeline; every public item has a doc
  comment; a non-obvious Rust idiom gets one explanatory line.
- Prefer an established, well-maintained tool or crate to hand-written code.
  Drop one that cannot do the job the way the design needs: the design
  decides, not the tool. List each dependency and its job in
  `docs/architecture.md`.
- Stay current. `rust-toolchain.toml` pins the latest stable Rust; merge the
  scheduled toolchain and dependency update pull requests promptly. Declare no
  minimum supported Rust version.
- **Until the open changes are in** (owner, 2 January 2027): the build of a
  single change and of a landing group only checks the format and compiles all
  code and tests with clippy. What compiles and is reviewed joins the next
  group. Each landed group is then tested in full on one fixed main, and what
  it breaks is mended in the next group. Still add or edit the test that shows
  your change, and do not wait for a test run: ask for none. In the Ready name
  the tests that the change can break. This takes the place of the test rules
  below for that time.
- For a change of the Rust target (`runtime/rust`, `hgl_rust`,
  `hgl_rust_driver` or `hgl_lower`), `pr-rust-cases` runs the target's Cargo
  tests and core cases that the change can reach and names those it leaves
  out: where it says that only the list is missing, paste its lines into
  `runtime/rust/ci/passing_cases.toml`. For a change of `hgl_lower` or
  `hgl_hgraph`, `pr-compare-emit` compares the C++ with the base: read its
  result and say in the Ready why C++ differs. Both steps are paused on
  `workflow-dispatch` during the 2 January 2027 compile-only pause (#6018)
  and return to `pull-request` with the other pull-request test steps.
- `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`
  and `cargo test --workspace` pass before a push.
- Before each Ready, run `cargo test --locked -p CRATE` for each changed
  crate except `hgl_analyser`. For analyser changes, run only the programs
  covering the change. Use `cargo test --locked -p hgl_analyser --lib` for
  unit tests and `cargo test --locked -p hgl_analyser --test PROGRAM` for
  each relevant integration program (for example `analyser_calls` for calls).
  See `crates/hgl_analyser/Cargo.toml` and `crates/hgl_analyser/tests/`.
- Run `cargo test -p hgl_source_checks` first: it only reads source and ends in
  seconds. Put a new check that only reads source there.
- Also run `cargo run -p hgl_build_tool -- check-source-lists` and the cases
  named in the issue before each Ready. The source checks need no Git store.
  Report unavailable checks and unrelated failures in Ready.
- For an author who may not build or test, a pass of the release tests on the
  exact version counts as each of these checks that the run executed, and as no
  other: its `check-lists` step runs the checks of `check-source-lists`, and its
  `test` step, where it has one, the tests of each crate (#3449). Ready names
  each check, and each case named in the issue, that the run left out.
- Before saying a change can join a train, run both
  `cargo test -p hgl_source_checks` and
  `cargo run -p hgl_build_tool -- check-lists`: together every check of a
  hand-kept count or list (#2694, #5594). Name a new such check in
  `crates/hgl_build_tool/src/list_checks.rs` only where it runs compiler code.
- Edit `docs/releases/` only in a release cut, which sets a new workspace version and collects the notes: put other text in the page of its rule or guide. To correct a published note, record the corrected version and reason in `docs/release-note-corrections.txt`.
- Report the exact tests run, skipped scope, and unsupported rules. Passing
  implementation tests is not conformance.
- Keep host details, credentials, local paths, and private projects out of commits.
