//! Use the compiler's libtest descriptors to map changed lines and files to compiled
//! cases. The pack includes every selected name before the test clock starts.

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Seek, Write};
use std::num::NonZeroU64;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus};
use std::time::{Duration, Instant};

use proc_macro2::{Delimiter, Ident, TokenStream, TokenTree};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use syn::visit::{self, Visit};
use tempfile::NamedTempFile;

use super::times::DEPRECATED;
use super::{
    Harness, HarnessResult, Pack, Program, Report, Result, children, documents, relocate, step_jobs,
};

mod crate_tests;
pub(super) mod embedded;
pub(crate) mod inputs;
mod runner;

pub(super) use crate_tests::case_limit;

/// The limit of the step, for a busy host too (#5877). Even with
/// [`DISCOVERY_BUDGET`] added it is within the ten minutes of `tests.toml`. It
/// chooses no tests: the plan does that by count, and a planned test that the
/// limit stops fails the step (#5598).
const LIMIT: Duration = Duration::from_secs(420);
const DISCOVERY_BUDGET: Duration = Duration::from_secs(120);
const DEFAULT_LIST_SECONDS: u64 = 20;
const CHANGED_PATHS: &str = "target/debug/changed-test-paths";
/// The same with the paths that are gone, by which documents are chosen (#5379).
const ALL_PATHS: &str = "target/debug/changed-and-removed-paths";
const PLAN: &str = "target/debug/changed-test-cases.json";

#[derive(Debug, Deserialize, PartialEq, Eq, Serialize)]
enum Plan {
    NoBase,
    Compared {
        cases: Vec<PlannedCase>,
        deferred_harnesses: Vec<String>,
        /// The programs that the discovery budget left no time to look at.
        unexamined_harnesses: Vec<String>,
        /// How many tests of changed crates the count left out.
        #[serde(default)]
        beyond_count: usize,
        /// The step runs none of these (#5821).
        #[serde(default)]
        ignored_edits: IgnoredEdits,
    },
}

/// The ignored tests that the change edits, each after its program.
#[derive(Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
struct IgnoredEdits {
    /// Those whose own lines the change edits.
    edited: Vec<String>,
    /// Those whose place is not known: it was not listed in time, or the ignore
    /// reasons leave it in doubt. The change edits a function of the name,
    /// which can be another one.
    possible: Vec<String>,
}

impl IgnoredEdits {
    fn is_empty(&self) -> bool {
        self.edited.is_empty() && self.possible.is_empty()
    }

    fn extend(&mut self, other: Self) {
        self.edited.extend(other.edited);
        self.possible.extend(other.possible);
    }

    fn write(&self, mut out: impl Write) -> io::Result<()> {
        write_tests(
            &mut out,
            "Edited tests not run here, as they are ignored",
            &self.edited,
        )?;
        write_tests(
            &mut out,
            "Ignored tests that may be edited, as an edited function has the name",
            &self.possible,
        )
    }
}

impl Plan {
    fn write(&self, tree: &Path) -> Result<()> {
        fs::write(tree.join(PLAN), serde_json::to_vec(self)?)?;
        Ok(())
    }

    fn read(tree: &Path) -> Result<Self> {
        let bytes = fs::read(tree.join(PLAN))
            .map_err(|error| format!("cannot read changed-test plan: {error}"))?;
        Ok(serde_json::from_slice(&bytes)?)
    }
}

#[derive(Debug, Deserialize, PartialEq, Eq, Serialize)]
struct PlannedCase {
    program: usize,
    name: String,
    group: Group,
}

/// Why a case is in the plan. The groups start in this order.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
enum Group {
    /// The change edits the test, or a program in HGL that it reads ([`embedded`],
    /// [`inputs`]).
    Edited,
    /// Another test of a changed file.
    File,
    /// A test of the crate whose source changed (#5287), with its distance
    /// from the change. It runs after the others, up to a count of tests.
    Crate(usize),
}

#[derive(Deserialize)]
struct Case {
    name: String,
    ignore: bool,
    source_path: PathBuf,
    start_line: usize,
}

fn cases(stdout: &[u8]) -> Result<Vec<Case>> {
    let mut cases = Vec::new();
    let mut complete = false;
    for line in std::str::from_utf8(stdout)?.lines() {
        let entry: Value = serde_json::from_str(line)?;
        if entry["type"] == "test" && entry["event"] == "discovered" {
            cases.push(serde_json::from_value(entry)?);
        } else if entry["type"] == "suite" && entry["event"] == "completed" {
            complete = true;
        }
    }
    if !complete {
        return Err("libtest did not complete discovery".into());
    }
    Ok(cases)
}

/// The tests of these `names` with their places from libtest's discovery JSON.
/// Libtest does not escape the ignore reason, which can hold any part of a
/// record. But a start with a test's name that is there once is the real one.
/// A record between two such starts is certain; leave each other one out.
fn ignored_cases(output: &str, names: &[&str]) -> Vec<Case> {
    let mut starts = Vec::new();
    for name in names {
        let start =
            format!(r#"{{ "type": "test", "event": "discovered", "name": "{name}", "ignore": "#);
        let found: Vec<_> = output.match_indices(&start).map(|(at, _)| at).collect();
        if found.is_empty() {
            // Its record could be taken for a part of another one.
            return Vec::new();
        }
        let certain = found.len() == 1;
        starts.extend(found.into_iter().map(|at| (at, certain)));
    }
    starts.sort_unstable();
    let ends = starts.iter().copied().skip(1).chain([(output.len(), true)]);
    starts
        .iter()
        .zip(ends)
        .filter(|((_, start_certain), (_, end_certain))| *start_certain && *end_certain)
        .filter_map(|((start, _), (end, _))| ignored_case(&output[*start..end]))
        .collect()
}

/// Read a record without its ignore reason. The place is after that, so it is
/// the last one in the text.
fn ignored_case(record: &str) -> Option<Case> {
    let (head, rest) = record.split_once(r#""ignore_message": ""#)?;
    let (_, place) = rest.rsplit_once(r#"", "source_path": "#)?;
    // The last record has the end of the suite after it.
    let place = place.lines().next()?;
    serde_json::from_str(&format!(r#"{head}"source_path": {place}"#)).ok()
}

pub(super) fn comparison_base(pull_request: bool) -> Result<Option<String>> {
    usable_base(pull_request, resolve_base())
}

fn usable_base(pull_request: bool, result: Result<Option<String>>) -> Result<Option<String>> {
    match result {
        Err(error) if pull_request => {
            eprintln!("Using full test pack without a comparison base: {error}");
            Ok(None)
        }
        result => result,
    }
}

fn resolve_base() -> Result<Option<String>> {
    let base = env::var_os("HGL_AI_BASE_SHA");
    let Some(base) = base.filter(|base| !base.is_empty() && base != "none") else {
        return Ok(None);
    };
    let base = crate::output(Command::new("git").args(["merge-base", "HEAD"]).arg(base))?;
    Ok(Some(
        std::str::from_utf8(&base.stdout)?.trim_end().to_owned(),
    ))
}

#[derive(Default)]
struct ChangedFile {
    hunks: Vec<Hunk>,
    /// Whether the change touches source of a crate beyond the file's tests.
    edits_source: bool,
    /// The names of the edited functions by the line that they stand on.
    edited_functions: OnceCell<EditedNames>,
    /// The lines of the names of its tests that embed a changed program in HGL.
    readers: BTreeSet<usize>,
    /// Whether it is here for those tests alone: the change does not touch the file.
    unchanged: bool,
}

/// A macro's line can hold more names than that of its test.
type EditedNames = BTreeMap<usize, BTreeSet<String>>;

impl ChangedFile {
    /// Whether the change writes or deletes a line of the function whose name
    /// stands on this line.
    fn edits_function(&self, path: &Path, line: usize) -> Result<bool> {
        Ok(self.edited_functions(path)?.contains_key(&line))
    }

    fn edited_functions(&self, path: &Path) -> Result<&EditedNames> {
        if self.hunks.is_empty() {
            return Ok(self.edited_functions.get_or_init(BTreeMap::new));
        }
        if let Some(starts) = self.edited_functions.get() {
            return Ok(starts);
        }
        let syntax = syn::parse_file(&fs::read_to_string(path)?).map_err(|error| {
            format!(
                "could not locate test functions in {}: {error}",
                path.display()
            )
        })?;
        Ok(self.edited_functions.get_or_init(|| {
            let mut starts = BTreeMap::new();
            EditedFunctions {
                hunks: &self.hunks,
                starts: &mut starts,
            }
            .visit_file(&syntax);
            starts
        }))
    }
}

type ChangedFiles = BTreeMap<PathBuf, ChangedFile>;

/// Whether the tests under `path` are run for a change to them: those of the workspace's
/// crates and of the engine (#5418).
fn has_cases(path: &Path) -> bool {
    path.starts_with("crates") || path.starts_with("runtime/rust")
}

/// The canonical source files compiled by programs in `pack`, including
/// literal `include!` targets (#6064).
fn included_files(source: &Path, pack: &Pack) -> BTreeSet<PathBuf> {
    let mut files = BTreeSet::new();
    for program in &pack.programs {
        if !has_cases(&program.crate_dir) {
            continue;
        }
        let root = match program.kind.as_str() {
            "test" => Some(program.label.as_str()),
            "lib" | "bin" => program.label.strip_prefix("unittests "),
            _ => None,
        };
        if let Some(root) = root {
            let root = source.join(&program.crate_dir).join(root);
            files.extend(
                super::selection::known_modules(source, &root)
                    .files
                    .into_keys(),
            );
        }
    }
    files
}

#[cfg(test)]
fn changed_files(
    paths: &[u8],
    source: &Path,
    patch: impl FnMut(&Path) -> Result<Vec<u8>>,
) -> Result<ChangedFiles> {
    changed_files_in(paths, source, &BTreeSet::new(), patch)
}

fn changed_files_in(
    paths: &[u8],
    source: &Path,
    included: &BTreeSet<PathBuf>,
    mut patch: impl FnMut(&Path) -> Result<Vec<u8>>,
) -> Result<ChangedFiles> {
    let mut files = ChangedFiles::new();
    let paths = paths
        .split(|&byte| byte == 0)
        .filter(|entry| !entry.is_empty())
        .map(|entry| Path::new(OsStr::from_bytes(entry)));
    for path in paths {
        let rust = has_cases(path) && path.extension() == Some(OsStr::new("rs"));
        if !rust && included.is_empty() {
            continue;
        }
        let source_path = source.join(path);
        let Ok(file) = source_path.canonicalize() else {
            continue;
        };
        if !rust && !included.contains(&file) {
            continue;
        }
        let changed = files.entry(file).or_default();
        // A symlink's patch describes the link text, not the target's lines.
        if source_path.is_symlink() {
            continue;
        }
        let hunks = hunks(&patch(path)?)?;
        let in_src = crate_tests::in_src(path) || (!rust && crate_tests::in_crate_src(path));
        changed.edits_source |=
            in_src && crate_tests::edits_source(&fs::read_to_string(&source_path)?, &hunks);
        changed.hunks.extend(hunks);
    }
    Ok(files)
}

/// Add the tests that embed a changed program, each at its place.
fn add_readers(files: &mut ChangedFiles, places: embedded::Places) {
    for (path, lines) in places {
        let file = files.entry(path).or_insert_with(|| ChangedFile {
            unchanged: true,
            ..ChangedFile::default()
        });
        file.readers = lines;
    }
}

/// One zero-context hunk. It describes exactly the lines written on the HEAD side.
#[derive(Debug)]
pub(super) struct Hunk {
    /// The first line written, or the line before the removed ones where
    /// `count` is zero.
    start: usize,
    count: usize,
    /// The bytes that the change removed here.
    removed: Vec<u8>,
}

impl Hunk {
    /// Whether it writes a line from `first` to `last`, or deletes one between.
    pub(super) fn changes(&self, first: usize, last: usize) -> bool {
        if self.count == 0 {
            first <= self.start && self.start < last
        } else {
            self.start <= last && first < self.start + self.count
        }
    }

    /// The tokens that it removed right before the line, if it did.
    fn removed_before(&self, line: usize) -> Option<Vec<TokenTree>> {
        let next = self.start + self.count.max(1);
        (next == line).then(|| self.removed_tokens())
    }

    /// The tokens that it removed after `first` and before `last`, if it did.
    /// Comments or empty lines can stand between `first` and the deleted lines.
    fn removed_between(&self, first: usize, last: usize) -> Option<Vec<TokenTree>> {
        (first < last && self.changes(first, last)).then(|| self.removed_tokens())
    }

    /// None for lines that are no whole tokens, as a part of a long literal.
    fn removed_tokens(&self) -> Vec<TokenTree> {
        let text = std::str::from_utf8(&self.removed).ok();
        let tokens = text.and_then(|text| text.parse::<TokenStream>().ok());
        tokens.map_or_else(Vec::new, |tokens| tokens.into_iter().collect())
    }
}

pub(super) fn hunks(patch: &[u8]) -> Result<Vec<Hunk>> {
    let mut hunks = Vec::<Hunk>::new();
    let mut after_removed = false;
    for line in patch.split(|&byte| byte == b'\n') {
        // `\ No newline at end of file` is of the line above it.
        if line.starts_with(b"\\")
            && after_removed
            && let Some(hunk) = hunks.last_mut()
        {
            hunk.removed.pop();
        }
        after_removed = line.starts_with(b"-");
        // The file's own `---` line comes before the first hunk.
        if let Some(text) = line.strip_prefix(b"-")
            && let Some(hunk) = hunks.last_mut()
        {
            hunk.removed.extend_from_slice(text);
            hunk.removed.push(b'\n');
        }
        if !line.starts_with(b"@@ ") {
            continue;
        }
        let range = line
            .split(|&byte| byte == b' ')
            .nth(2)
            .and_then(|range| range.strip_prefix(b"+"))
            .ok_or("missing new range in diff hunk")?;
        let range = std::str::from_utf8(range)?;
        let (start, count) = range.split_once(',').unwrap_or((range, "1"));
        let start = start.parse::<usize>()?;
        let count = count.parse::<usize>()?;
        hunks.push(Hunk {
            start,
            count,
            removed: Vec::new(),
        });
    }
    Ok(hunks)
}

/// The bytes of a file before `hunks` made `text` of it, and the number that
/// each line which they kept had there, by its number in `text`. None where the
/// hunks do not fit `text`.
pub(super) fn before(text: &[u8], hunks: &[Hunk]) -> Option<(Vec<u8>, BTreeMap<usize, usize>)> {
    let ends = |&byte: &u8| byte == b'\n';
    let lines: Vec<_> = text.split_inclusive(ends).collect();
    let (mut before, mut kept) = (Vec::new(), BTreeMap::new());
    // How many lines of `text` and of `before` are done.
    let (mut next, mut old) = (0, 0);
    for hunk in hunks.iter().map(Some).chain([None]) {
        let start = match hunk {
            // A hunk that wrote nothing names the line before it.
            Some(hunk) => hunk.start.checked_sub(usize::from(hunk.count != 0))?,
            None => lines.len(),
        };
        for (number, line) in (next + 1..).zip(lines.get(next..start)?) {
            before.extend_from_slice(line);
            old += 1;
            kept.insert(number, old);
        }
        let Some(hunk) = hunk else {
            break;
        };
        // The file's last line can lack its end.
        if before.last().is_some_and(|last| !ends(last)) {
            before.push(b'\n');
        }
        before.extend_from_slice(&hunk.removed);
        old += hunk.removed.split_inclusive(ends).count();
        next = start + hunk.count;
    }
    Some((before, kept))
}

// Rust's libtest reports the span of the function name. Use that line to
// join its discovered tests to function bodies, including tests in nested modules.
struct EditedFunctions<'a> {
    hunks: &'a [Hunk],
    starts: &'a mut EditedNames,
}

impl<'ast> Visit<'ast> for EditedFunctions<'_> {
    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        let start = item
            .attrs
            .first()
            .map_or(item.sig.fn_token.span, |attr| attr.pound_token.span);
        let start = start.start().line;
        let end = item.block.brace_token.span.close().end().line;
        self.take(&item.sig.ident, start, end, None);
        visit::visit_item_fn(self, item);
    }

    // A macro's tokens are not parsed. Where it makes a test of a name that
    // it is given, libtest reports the name's place among these tokens.
    fn visit_macro(&mut self, item: &'ast syn::Macro) {
        let close = item.delimiter.span().close().start().line;
        self.names(item.tokens.clone(), close);
    }
}

/// A part of a macro's tokens that can make a test.
#[derive(Default)]
struct Row {
    names: Vec<Ident>,
    /// The line of its first token, if it has any, and that of its last.
    first: Option<usize>,
    last: usize,
}

/// Whether a token right after a body in braces starts another row.
fn starts_row(token: &TokenTree) -> bool {
    match token {
        TokenTree::Ident(name) => name != "else",
        TokenTree::Punct(sign) => sign.as_char() == '#',
        TokenTree::Group(_) | TokenTree::Literal(_) => false,
    }
}

/// Whether the tokens end with an attribute, which is of what follows them.
fn end_with_attribute(tokens: &[TokenTree]) -> bool {
    matches!(tokens, [.., TokenTree::Punct(sign), TokenTree::Group(group)]
        if sign.as_char() == '#' && group.delimiter() == Delimiter::Bracket)
}

impl EditedFunctions<'_> {
    /// Take the name where the change edits a line from `first` to `last`. What
    /// it deletes right before them counts if that ends with an attribute. What it
    /// deletes after them counts if they end with a body in braces and it starts
    /// no other row. `body_until` is then the line of what follows the body: the
    /// next row or the closing delimiter. Comments or empty lines can stand
    /// between `last` and the deleted argument. Where `body_until` is on the line
    /// `last`, the deleted lines stood behind it, and so are no argument of this
    /// row.
    fn take(&mut self, name: &Ident, first: usize, last: usize, body_until: Option<usize>) {
        let edited = self.hunks.iter().any(|hunk| {
            let attribute = || {
                let removed = hunk.removed_before(first);
                removed.is_some_and(|tokens| end_with_attribute(&tokens))
            };
            let argument = |until| {
                let removed = hunk.removed_between(last, until).unwrap_or_default();
                removed.first().is_some_and(|token| !starts_row(token))
            };
            hunk.changes(first, last) || attribute() || body_until.is_some_and(argument)
        });
        if edited {
            let edited = self.starts.entry(name.span().start().line).or_default();
            edited.insert(name.to_string());
        }
    }

    /// Take the names in each changed row of a macro's tokens. Any name of a row
    /// can be that of its test, and the lines after it the test's body. A row
    /// ends at a `;`, or at a body in braces with a name or an attribute right
    /// after it. A comma ends none, as it also stands between a name and its body.
    /// A row that none of these ends goes on to the line `close` of the closing
    /// delimiter, as its last argument can be deleted.
    fn names(&mut self, tokens: TokenStream, close: usize) {
        let mut row = Row::default();
        let mut after_body = false;
        for token in tokens {
            let span = token.span();
            if after_body && starts_row(&token) {
                self.take_row(std::mem::take(&mut row), Some(span.start().line));
            }
            row.first = row.first.or(Some(span.start().line));
            row.last = span.end().line;
            after_body = false;
            match token {
                TokenTree::Group(group) => {
                    after_body = group.delimiter() == Delimiter::Brace;
                    self.names(group.stream(), group.span_close().start().line);
                }
                TokenTree::Ident(name) => row.names.push(name),
                TokenTree::Punct(sign) if sign.as_char() == ';' => {
                    self.take_row(std::mem::take(&mut row), None);
                }
                TokenTree::Punct(_) | TokenTree::Literal(_) => {}
            }
        }
        if !after_body {
            row.last = close;
        }
        self.take_row(row, after_body.then_some(close));
    }

    fn take_row(&mut self, row: Row, body_until: Option<usize>) {
        for name in &row.names {
            let first = row.first.unwrap_or(row.last);
            self.take(name, first, row.last, body_until);
        }
    }
}

impl Case {
    /// Whether a changed file holds the test, and then whether the change edits it.
    fn in_changed_file(
        &self,
        files: &ChangedFiles,
        source: &Path,
        krate: &Path,
    ) -> Result<Option<bool>> {
        let mut matched = None;
        for root in [source, krate] {
            if let Ok(path) = root.join(&self.source_path).canonicalize()
                && let Some(file) = files.get(&path)
            {
                if file.readers.contains(&self.start_line)
                    || file.edits_function(&path, self.start_line)?
                {
                    return Ok(Some(true));
                }
                if !file.unchanged {
                    matched = Some(false);
                }
            }
        }
        Ok(matched)
    }
}

/// Whether a changed file of the crate has an edited function of the test's
/// name. This is for a test whose place libtest did not give. A test of the
/// same name in another module matches too, so it is only a possible edit.
fn edited_by_name(name: &str, files: &ChangedFiles, krate: &Path) -> bool {
    let function = name.rsplit("::").next().unwrap_or(name);
    files.iter().any(|(path, file)| {
        // A file that does not parse is no source of a compiled test.
        path.starts_with(krate)
            && file
                .edited_functions(path)
                .is_ok_and(|edited| edited.values().any(|names| names.contains(function)))
    })
}

/// The program's edited tests among its `ignored` ones. None of them runs.
fn ignored_edits(
    tree: &Path,
    program: &Program,
    source: &Path,
    files: &ChangedFiles,
    ignored: &[&str],
    expired: impl Fn() -> bool,
) -> Result<IgnoredEdits> {
    let mut edits = IgnoredEdits::default();
    if ignored.is_empty() {
        return Ok(edits);
    }
    let krate = source.join(&program.crate_dir);
    let mut command = Command::new(tree.join(&program.path));
    command
        .current_dir(&krate)
        .env("RUSTC_BOOTSTRAP", "1")
        .args(["-Z", "unstable-options", "--list", "--ignored"])
        .arg("--format=json");
    // The name decides for a test without a place, as all are where time ran out.
    let output = discovery_output(&mut command, expired)?.unwrap_or_default();
    let places: BTreeMap<_, _> = ignored_cases(std::str::from_utf8(&output)?, ignored)
        .into_iter()
        .map(|case| (case.name.clone(), case))
        .collect();
    let krate_path = krate.canonicalize()?;
    for &name in ignored {
        let test = || format!("{} {name}", program.id());
        if let Some(case) = places.get(name) {
            if case.in_changed_file(files, source, &krate)? == Some(true) {
                edits.edited.push(test());
            }
        } else if edited_by_name(name, files, &krate_path) {
            edits.possible.push(test());
        }
    }
    Ok(edits)
}

/// What is asked of one program of the pack.
struct Wanted<'a> {
    /// Its index in the pack.
    program: usize,
    /// Its changed modules, where it has any: the cases of no changed file are then
    /// taken too, with their distance from those.
    near: Option<&'a Vec<Vec<String>>>,
    /// The cases that read a changed file.
    readers: BTreeSet<&'static str>,
}

/// List the program's cases that are [`Wanted`], those of changed files among them.
/// The edited tests that are ignored come second.
fn discover(
    tree: &Path,
    program: &Program,
    source: &Path,
    files: &ChangedFiles,
    wanted: &Wanted<'_>,
    deadline: Instant,
) -> Result<Option<(Vec<PlannedCase>, IgnoredEdits)>> {
    let expired = || Instant::now() >= deadline;
    let krate = source.join(&program.crate_dir);
    let mut command = Command::new(tree.join(&program.path));
    command.current_dir(&krate).arg("--list");
    let ignored = discovery_output(command.args(["--ignored", "--format=terse"]), expired)?;
    let Some(ignored) = ignored else {
        return Ok(None);
    };
    let ignored: Vec<_> = std::str::from_utf8(&ignored)?
        .lines()
        .filter_map(|line| {
            line.strip_suffix(": test")
                .or_else(|| line.strip_suffix(": benchmark"))
        })
        .collect();
    // Libtest's discovery JSON does not escape ignore reasons. Exclude
    // the ignored names before requesting source locations.
    let mut command = Command::new(tree.join(&program.path));
    // Only the compiled libtest executable sees the unstable-options
    // override. No compiler or test body runs during discovery.
    let output = discovery_output(
        command
            .current_dir(&krate)
            .env("RUSTC_BOOTSTRAP", "1")
            .args([
                "-Z",
                "unstable-options",
                "--list",
                "--format=json",
                "--exact",
            ])
            .args(ignored.iter().flat_map(|&name| ["--skip", name])),
        expired,
    )?;
    let Some(output) = output else {
        return Ok(None);
    };
    let mut selected = Vec::new();
    let mut unlisted = wanted.readers.clone();
    for case in cases(&output)? {
        if case.ignore {
            continue;
        }
        let reads = unlisted.remove(case.name.as_str());
        let edited = case.in_changed_file(files, source, &krate)?;
        let group = match (edited, wanted.near) {
            _ if reads => Group::Edited,
            (Some(true), _) => Group::Edited,
            (Some(false), _) => Group::File,
            (None, Some(near)) => Group::Crate(crate_tests::distance(&case.name, near)),
            (None, None) => continue,
        };
        selected.push(PlannedCase {
            program: wanted.program,
            name: case.name,
            group,
        });
    }
    // Without this a renamed test would leave its programs unchecked and say nothing.
    if !unlisted.is_empty() {
        return Err(format!("READERS names tests that are not there: {unlisted:?}").into());
    }
    let ignored = ignored_edits(tree, program, source, files, &ignored, expired)?;
    Ok(Some((selected, ignored)))
}

/// The output of a listing command, or None where it did not end before
/// `expired` said that its time is over.
pub(super) fn discovery_output(
    command: &mut Command,
    expired: impl Fn() -> bool,
) -> Result<Option<Vec<u8>>> {
    if expired() {
        return Ok(None);
    }
    let mut log = Report::capture(command)?;
    // The build's own listing is not watched, and `spawn` gives a group only
    // to a watched command. `wait_until` needs one in both.
    let child = children::spawn(command.process_group(0))?;
    let Some(status) = children::wait_until(child, expired)? else {
        return Ok(None);
    };
    log.rewind()?;
    let mut output = Vec::new();
    log.read_to_end(&mut output)?;
    if !status.success() {
        return Err(format!(
            "could not list {} ({status}): {}",
            command.get_program().to_string_lossy(),
            String::from_utf8_lossy(&output)
        )
        .into());
    }
    Ok(Some(output))
}

fn filename_filter(
    tree: &Path,
    source: &Path,
    files: &ChangedFiles,
) -> Result<Option<regex::bytes::Regex>> {
    if files.is_empty() {
        return Ok(None);
    }
    let mut spellings: BTreeSet<_> = files.keys().cloned().collect();
    for entry in walkdir::WalkDir::new(tree) {
        let entry = entry?;
        if entry.file_type().is_symlink() {
            let alias = source.join(entry.path().strip_prefix(tree)?);
            if alias
                .canonicalize()
                .is_ok_and(|file| files.contains_key(&file))
            {
                spellings.insert(alias);
            }
        }
    }
    let mut names = BTreeSet::new();
    for spelling in &spellings {
        let Some(name) = spelling.file_name().and_then(OsStr::to_str) else {
            return Ok(None);
        };
        names.insert(regex::escape(name));
    }
    Ok(Some(regex::bytes::Regex::new(
        &names.into_iter().collect::<Vec<_>>().join("|"),
    )?))
}

/// The changed paths of a comparison, each of which ends with a NUL.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct ChangedPaths {
    /// Those that the change leaves in the tree.
    pub(super) present: Vec<u8>,
    /// Those and the removed ones. A renamed file has both of its paths here.
    pub(super) all: Vec<u8>,
}

/// The paths of a raw diff, without those whose mode alone changed.
pub(super) fn content_paths(raw: &[u8]) -> Result<ChangedPaths> {
    let mut paths = ChangedPaths::default();
    let mut fields = raw
        .split(|&byte| byte == 0)
        .filter(|field| !field.is_empty());
    while let Some(entry) = fields.next() {
        let path = fields.next().ok_or("raw diff entry has no path")?;
        let entry: Vec<_> = entry.split(|&byte| byte == b' ').collect();
        let &[_, _, old, new, status] = entry.as_slice() else {
            return Err("unread raw diff entry".into());
        };
        if old == new && status != b"T" {
            continue;
        }
        let present = matches!(status, b"A" | b"M" | b"T");
        for list in [Some(&mut paths.all), present.then_some(&mut paths.present)]
            .into_iter()
            .flatten()
        {
            list.extend_from_slice(path);
            list.push(0);
        }
    }
    Ok(paths)
}

/// The change of one file, without context.
fn patch(base: &str, path: &Path) -> Result<Vec<u8>> {
    Ok(crate::output(&mut patch_command(base, path))?.stdout)
}

/// The command that prints [`patch`]. With `--text`, Git shows the lines of a file
/// that it takes for binary, as for a NUL byte, and not only that it differs.
fn patch_command(base: &str, path: &Path) -> Command {
    let mut command = Command::new("git");
    command
        .args([
            "--literal-pathspecs",
            "diff",
            "--text",
            "--no-renames",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            "--unified=0",
            "--inter-hunk-context=0",
            base,
            "HEAD",
            "--",
        ])
        .arg(path);
    command
}

/// Whether the change touches more of this source file than its tests. The
/// selection of a pull request's programs asks it too.
pub(super) fn edits_source(source: &Path, base: &str, file: &Path) -> Result<bool> {
    let patch = patch(base, file.strip_prefix(source)?)?;
    patch_edits_source(&fs::read_to_string(file)?, &patch)
}

/// The same for a file's text and its patch.
pub(super) fn patch_edits_source(text: &str, patch: &[u8]) -> Result<bool> {
    Ok(crate_tests::edits_source(text, &hunks(patch)?))
}

/// Pack the changed paths and corresponding cases while Git and the
/// unrelocated harnesses are available.
pub(super) fn pack_cases(
    tree: &Path,
    source: &Path,
    pack: &Pack,
    base: Option<&str>,
) -> Result<()> {
    let Some(base) = base else {
        return Plan::NoBase.write(tree);
    };
    let diff = crate::output(Command::new("git").args([
        "diff",
        "--raw",
        "--no-abbrev",
        "-z",
        "--no-renames",
        base,
        "HEAD",
    ]))?;
    let diff = content_paths(&diff.stdout)?;
    let has_other_paths = diff
        .present
        .split(|&byte| byte == 0)
        .filter(|entry| !entry.is_empty())
        .any(|entry| {
            let path = Path::new(OsStr::from_bytes(entry));
            !(has_cases(path) && path.extension() == Some(OsStr::new("rs")))
        });
    let included = if has_other_paths {
        included_files(source, pack)
    } else {
        BTreeSet::new()
    };
    let mut files = changed_files_in(&diff.present, source, &included, |path| patch(base, path))?;
    add_readers(&mut files, embedded::readers(source, &diff.present)?);
    documents::pack(tree, source, &diff.present, |path| patch(base, path))?;
    pack_cases_for_diff(tree, source, pack, &diff, &files, case_limit()?)
}

fn pack_cases_for_diff(
    tree: &Path,
    source: &Path,
    pack: &Pack,
    diff: &ChangedPaths,
    files: &ChangedFiles,
    crate_limit: usize,
) -> Result<()> {
    let start = Instant::now();
    let filter = filename_filter(tree, source, files)?;
    let list_seconds = match env::var("HGL_CHANGED_TEST_LIST_SECONDS") {
        Ok(value) => value.parse::<NonZeroU64>()?.get(),
        Err(env::VarError::NotPresent) => DEFAULT_LIST_SECONDS,
        Err(error) => return Err(error.into()),
    };
    let list_limit = Duration::from_secs(list_seconds);
    let discovery_end = start + DISCOVERY_BUDGET;
    let mut plan = Vec::<PlannedCase>::new();
    let mut ignored_edits = IgnoredEdits::default();
    let mut deferred_harnesses = Vec::new();
    let mut unexamined_harnesses = Vec::new();
    let near = if crate_limit == 0 {
        BTreeMap::new()
    } else {
        crate_tests::changed_modules(source, pack, files)
    };
    // A test that reads a program has to see that it is gone.
    let readers = inputs::tests(&diff.all, pack);
    let mut list = |index: usize, program: &Program| -> Result<()> {
        // Each harness gets a fresh allowance within the packer's budget.
        // Its listing commands share that allowance.
        let deadline = listing_deadline(Instant::now(), list_limit, discovery_end);
        let wanted = Wanted {
            program: index,
            near: near.get(&index),
            readers: readers.get(&index).cloned().unwrap_or_default(),
        };
        let listed = discover(tree, program, source, files, &wanted, deadline)
            .map_err(|error| format!("could not discover tests in {}: {error}", program.id()))?;
        if let Some((cases, ignored)) = listed {
            plan.extend(cases);
            ignored_edits.extend(ignored);
        } else {
            deferred_harnesses.push(program.id());
        }
        Ok(())
    };
    // Programs with no test of a changed file are listed last, so they take
    // no time from the others.
    let mut crate_only = Vec::new();
    for (index, program) in pack.programs.iter().enumerate() {
        // A bench has a `main` of its own, which lists nothing.
        let listed = !matches!(program.kind.as_str(), "doc" | "bench");
        let reads = readers.contains_key(&index);
        if (files.is_empty() && !reads) || !listed || !has_cases(&program.crate_dir) {
            continue;
        }
        if Instant::now() >= discovery_end {
            unexamined_harnesses.push(program.id());
            continue;
        }
        // A source path in a compiled descriptor must contain the file name.
        // This prefilter avoids listing unrelated harnesses, even across crates.
        if !reads && let Some(filter) = &filter {
            let binary = fs::read(tree.join(&program.path))
                .map_err(|error| format!("could not read {}: {error}", program.id()))?;
            if !filter.is_match(&binary) {
                if near.contains_key(&index) {
                    crate_only.push((index, program));
                }
                continue;
            }
        }
        list(index, program)?;
    }
    for (index, program) in crate_only {
        if Instant::now() >= discovery_end {
            unexamined_harnesses.push(program.id());
        } else {
            list(index, program)?;
        }
    }
    // A stable sort keeps the discovery order within each group and distance.
    plan.sort_by_key(|case| case.group);
    let changed = plan.partition_point(|case| case.group <= Group::File);
    let of_crates = plan.len() - changed;
    plan.truncate(changed.saturating_add(crate_limit));
    let beyond_count = changed + of_crates - plan.len();
    println!(
        "Packed {changed} changed Rust test cases and {} of {of_crates} others of the changed crates in {:.2?}",
        plan.len() - changed,
        start.elapsed()
    );
    fs::write(tree.join(CHANGED_PATHS), &diff.present)?;
    fs::write(tree.join(ALL_PATHS), &diff.all)?;
    Plan::Compared {
        cases: plan,
        deferred_harnesses,
        unexamined_harnesses,
        beyond_count,
        ignored_edits,
    }
    .write(tree)
}

fn listing_deadline(now: Instant, limit: Duration, discovery_end: Instant) -> Instant {
    now + limit.min(discovery_end.saturating_duration_since(now))
}

/// Read the same comparison as Rust test discovery, including its no-base fallback.
pub(super) fn fixture_paths(tree: &Path) -> Result<Option<ChangedPaths>> {
    match Plan::read(tree)? {
        Plan::NoBase => Ok(None),
        Plan::Compared { .. } => Ok(Some(ChangedPaths {
            present: fs::read(tree.join(CHANGED_PATHS))?,
            all: fs::read(tree.join(ALL_PATHS))?,
        })),
    }
}

/// A harness that runs exact cases, and the file of their results (#5874).
///
/// The exit code does not say that a case ran: no case at all is a success too.
/// Nor does the transcript say whose a result is, as a harness that a case
/// starts writes to it too, perhaps under the same names. So the results are
/// read from what libtest writes with `--logfile`, which only the launched
/// process is given. The option is deprecated, and `times` rests on it too:
/// where a later Rust has dropped it, every case fails.
struct Cases<'a, S> {
    harness: Harness<'a, S>,
    results: NamedTempFile,
}

/// Start a libtest process with exact filters and the worker's thread share.
/// Its transcript is JSON, which also says which cases began.
fn start_cases<'a>(
    tree: &Path,
    program: &'a Program,
    names: &[&str],
    threads: usize,
) -> HarnessResult<Cases<'a, Child>> {
    let results = NamedTempFile::new()?;
    let threads = threads.to_string();
    let single = (names.len() == 1).then_some(names[0]);
    let harness = Harness::start(tree, program, single, |command| {
        command
            .process_group(0)
            .env("RUST_TEST_THREADS", &threads)
            .env("CARGO_BUILD_JOBS", &threads)
            .env("RUSTC_BOOTSTRAP", "1")
            .args(["--exact", "--color=never"])
            .args(["-Z", "unstable-options", "--format=json", "--logfile"])
            .arg(results.path())
            .arg("--")
            .args(names);
    })?;
    Ok(Cases { harness, results })
}

/// The transcript without libtest's warning that `--logfile` is deprecated. The
/// tester would count one for each process.
fn without_warning(mut log: fs::File) -> io::Result<fs::File> {
    log.rewind()?;
    let mut start = Vec::new();
    (&mut log)
        .take(DEPRECATED.len() as u64)
        .read_to_end(&mut start)?;
    if start != DEPRECATED {
        return Ok(log);
    }
    let mut plain = tempfile::tempfile()?;
    io::copy(&mut log, &mut plain)?;
    Ok(plain)
}

/// The libtest events of a line, each paired with the slice it occupies. A
/// process that the case started can write to the same log, and leave its last
/// line open before an event, also within JSON of its own. The limit can stop a
/// process while it writes the output of a failed case: what comes before that
/// output still counts.
fn events(mut line: &[u8]) -> Vec<(Value, &[u8])> {
    // No output inside an event matches either, as its quotes are escaped there.
    const START: &[u8] = br#"{ "type": ""#;
    const OUTPUT: &[u8] = br#", "stdout": "#;
    let find = |line: &[u8], part: &[u8]| line.windows(part.len()).position(|at| at == part);
    let mut events = Vec::new();
    while let Some(start) = find(line, START) {
        line = &line[start..];
        // The stream reads one value and leaves what follows it.
        let mut values = serde_json::Deserializer::from_slice(line).into_iter::<Value>();
        if let Some(Ok(event)) = values.next() {
            let end = values.byte_offset();
            events.push((event, &line[..end]));
            line = &line[end..];
            continue;
        }
        // Look at bytes, as the cut can be inside a character.
        let next = find(&line[START.len()..], START).map_or(line.len(), |at| START.len() + at);
        let span = &line[..next];
        if let Some(event) = find(span, OUTPUT)
            .and_then(|end| serde_json::from_slice::<Value>(&[&span[..end], b"}"].concat()).ok())
        {
            events.push((event, span));
        }
        line = &line[next..];
    }
    events
}

/// The results in libtest's file, also of a process that did not finish, and
/// whether they are all there and agree with its exit code. A line is `ok NAME`
/// or `failed NAME`. Where a `should_panic` test fails, a message stands before
/// its name. It has one line, or several of which the last begins with
/// `expected substring:`. libtest escapes the program's own text in it, so that
/// no line of that text is one of the file. Only the last line can give the
/// name: another line of a message, or a message of a form that is not known
/// here, gives no case a result.
fn batch_results(
    written: &[u8],
    names: &[&str],
    status: Option<ExitStatus>,
) -> (Vec<Option<u8>>, bool) {
    let mut results = vec![None; names.len()];
    let mut valid = true;
    // Whether the lines are of a failure's message that has not ended.
    let mut message = false;
    for line in written.split_inclusive(|&byte| byte == b'\n') {
        // The process was stopped while it wrote a line without an end.
        let Some(line) = line.strip_suffix(b"\n") else {
            break;
        };
        if message && !line.trim_ascii_start().starts_with(b"expected substring: ") {
            continue;
        }
        let (code, named) = if message || line.starts_with(b"failed") {
            let named = names.iter().position(|name| {
                line.strip_suffix(name.as_bytes())
                    .is_some_and(|before| before.ends_with(b" "))
            });
            // The first line of a longer message has no name.
            message = !message && named.is_none();
            (101, named)
        } else {
            let passed = line.strip_prefix(b"ok ");
            let named = names
                .iter()
                .position(|name| passed == Some(name.as_bytes()));
            (0, named)
        };
        if let Some(index) = named {
            valid &= results[index].is_none();
            results[index] = Some(results[index].unwrap_or(0).max(code));
        }
    }
    let exit = if results.contains(&Some(101)) { 101 } else { 0 };
    let complete = valid
        && results.iter().all(Option::is_some)
        && status.and_then(|status| status.code()) == Some(exit);
    (results, complete)
}

/// Whether the log shows that the case began. A program can fail before its
/// first test, as where the loader does not find a library (#5874).
fn began(log: impl BufRead, name: &str) -> io::Result<bool> {
    for line in log.split(b'\n') {
        let began = events(&line?).iter().any(|(event, _)| {
            event["type"] == "test"
                && event["name"] == name
                && matches!(event["event"].as_str(), Some("started" | "ok" | "failed"))
        });
        if began {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Wait, using the same deadline for a batch and its individual retries.
fn wait_cases(
    started: Cases<'_, Child>,
    deadline: Instant,
) -> Cases<'_, Result<Option<ExitStatus>>> {
    let wait = |child| children::wait_until(child, || Instant::now() >= deadline);
    Cases {
        harness: started.harness.wait(wait),
        results: started.results,
    }
}

/// Record the transcript and let the scheduler launch any retries.
fn record_cases(
    ended: Cases<'_, Result<Option<ExitStatus>>>,
    names: &[&str],
    group: Group,
    out: &mut fs::File,
) -> HarnessResult<runner::BatchResult> {
    record_ended(ended, names, group, children::stopped(), out)
}

/// [`record_cases`], with whether the run was `stopped` as a value.
fn record_ended(
    ended: Cases<'_, Result<Option<ExitStatus>>>,
    names: &[&str],
    group: Group,
    stopped: bool,
    out: &mut fs::File,
) -> HarnessResult<runner::BatchResult> {
    let written = fs::read(ended.results.path())?;
    let mut ended = ended.harness;
    ended.log = without_warning(ended.log)?;
    let report = Report::default();
    if stopped || matches!(ended.state, Ok(Err(_))) {
        let _ = ended.record_with(&report, stopped, out)?;
        return Err("the run was stopped: tests interrupted".into());
    }
    // No status means that the limit stopped the process.
    if matches!(group, Group::Crate(_)) && matches!(ended.state, Ok(Ok(None))) {
        return record_stopped(ended, &written, names, out);
    }
    let status = ended
        .state
        .as_ref()
        .ok()
        .and_then(|state| state.as_ref().ok())
        .copied()
        .flatten();
    // A start that failed or a process that ended by itself is no timeout.
    let crash = match &ended.state {
        Ok(_) => status.map(|status| status.to_string()),
        Err(error) => Some(format!("could not start: {error}")),
    };
    let (mut codes, complete) = batch_results(&written, names, status);
    if names.len() == 1 {
        ended.log.rewind()?;
        // A case that the limit stopped has no result, and is counted as that.
        let mut ran =
            matches!(ended.state, Ok(Ok(None))) || began(BufReader::new(&ended.log), names[0])?;
        let code = ended.record(&report, &mut *out)?;
        if code == Some(0) && !complete {
            // It can have failed, and have ended its process with 0 after that.
            ran = codes[0].is_some();
            writeln!(
                out,
                "error: {} did not report a complete test result",
                names[0]
            )?;
            codes[0] = Some(1);
        } else if let Some(code) = code {
            codes[0] = Some(code);
        }
        return Ok(runner::BatchResult {
            codes,
            retry: !complete,
            crash: None,
            ran,
        });
    }
    if complete {
        ended.record(&report, out)?;
    } else {
        writeln!(
            out,
            "{}: incomplete batch for {}; retrying individual cases within the step limit",
            ended.program.label,
            names.join(", ")
        )?;
        ended.log.rewind()?;
        report.replay(BufReader::new(ended.log), out)?;
    }
    Ok(runner::BatchResult {
        codes,
        retry: !complete,
        crash: crash.filter(|_| !complete),
        ran: true,
    })
}

/// Record the cases of the third group that failed before the limit stopped
/// their process. The runner counts those left over, so name none of them, also
/// where a harness that a case started reports one under its name. No process
/// finished here, so a case that reported `ok` has not passed alone.
fn record_stopped(
    mut ended: Harness<'_, Result<Option<ExitStatus>>>,
    written: &[u8],
    names: &[&str],
    out: &mut fs::File,
) -> HarnessResult<runner::BatchResult> {
    let (codes, _) = batch_results(written, names, None);
    let failed: BTreeSet<&str> = names
        .iter()
        .zip(&codes)
        .filter_map(|(&name, code)| (*code == Some(101)).then_some(name))
        .collect();
    if !failed.is_empty() {
        // Each confirmed failure happened once in the outer harness. Track nested
        // `suite` events so a child harness failure with the same name neither
        // duplicates nor replaces the outer failure (#6064).
        let mut outer = BTreeMap::<&str, (usize, Vec<u8>)>::new();
        let mut nested = BTreeMap::<&str, (usize, Vec<u8>)>::new();
        let mut depth = 0usize;
        let mut seen = 0usize;
        ended.log.rewind()?;
        for line in BufReader::new(&ended.log).split(b'\n') {
            let line = line?;
            for (event, span) in events(&line) {
                if event["type"] == "suite" {
                    match event["event"].as_str() {
                        Some("started") => depth += 1,
                        Some("ok" | "failed") if depth > 1 => depth -= 1,
                        _ => {}
                    }
                    continue;
                }
                if event["type"] == "test"
                    && event["event"] == "failed"
                    && let Some(name) = event["name"].as_str()
                    && let Some(&key) = failed.get(name)
                {
                    let at = seen;
                    seen += 1;
                    if depth <= 1 {
                        outer.entry(key).or_insert_with(|| (at, span.to_vec()));
                    } else {
                        nested.insert(key, (at, span.to_vec()));
                    }
                }
            }
        }
        let mut chosen: Vec<_> = failed
            .iter()
            .filter_map(|name| outer.remove(name).or_else(|| nested.remove(name)))
            .collect();
        chosen.sort_unstable_by_key(|(at, _)| *at);
        writeln!(out, "{}", ended.header)?;
        for (_, span) in chosen {
            out.write_all(&span)?;
            writeln!(out)?;
        }
        writeln!(
            out,
            "error: {} of {} failed before the step limit",
            ended.program.label,
            ended.program.crate_dir.display()
        )?;
    }
    Ok(runner::BatchResult {
        codes,
        retry: true,
        crash: None,
        ran: true,
    })
}

/// Run exact cases from the plan. The step fails where there is no base, where
/// a program's tests are not known, and where a planned case has no result.
pub(super) fn run(root: &Path, pack: &Pack) -> Result<u8> {
    let (plan, unlisted, ignored_edits) = match Plan::read(&root.join("tree"))? {
        Plan::NoBase => {
            return Err("no base given: the change's own tests were not run".into());
        }
        Plan::Compared {
            cases,
            deferred_harnesses,
            unexamined_harnesses,
            beyond_count,
            ignored_edits,
        } => {
            for harness in &deferred_harnesses {
                println!(
                    "error: {harness}: its tests were not listed before the discovery deadline"
                );
            }
            for harness in &unexamined_harnesses {
                println!("error: {harness}: not examined, as the discovery budget was exhausted");
            }
            if beyond_count != 0 {
                println!("Left out by count: {beyond_count} tests of the changed crates");
            }
            let unlisted = !deferred_harnesses.is_empty() || !unexamined_harnesses.is_empty();
            if cases.is_empty() {
                if !unlisted && ignored_edits.is_empty() {
                    println!("No changed Rust tests");
                }
                ignored_edits.write(io::stdout())?;
                return Ok(u8::from(unlisted));
            }
            // The known cases still run, so that their failures show too.
            (cases, unlisted, ignored_edits)
        }
    };
    let jobs = step_jobs()?;
    let start = Instant::now();
    let deadline = start + LIMIT;
    let tree = relocate(root)?;
    children::watch()?;
    let tree = &tree;
    let scratch = tree.join("target/tmp");
    let (failed, deferred_edits) = runner::run_batches(
        &plan,
        pack,
        jobs,
        &scratch,
        io::stdout(),
        |program, names, threads, group| {
            if Instant::now() >= deadline {
                return Ok(None);
            }
            let harness = start_cases(tree, program, &names, threads)?;
            Ok(Some(move || {
                let ended = wait_cases(harness, deadline);
                // The runner needs an error of the wait before the record is written.
                let waited = match &ended.harness.state {
                    Ok(Err(error)) => Err(error.to_string().into()),
                    _ => Ok(()),
                };
                (waited, move |record: &mut fs::File| {
                    record_cases(ended, &names, group, record)
                })
            }))
        },
    )?;
    println!(
        "Changed Rust test check took {:.2?} with {jobs} jobs",
        start.elapsed()
    );
    write_tests(io::stdout(), "Edited tests deferred", &deferred_edits)?;
    ignored_edits.write(io::stdout())?;
    Ok(u8::from(failed || unlisted))
}

/// Count and name the tests without a result under a heading, if there are any.
fn write_tests(mut out: impl Write, heading: &str, tests: &[String]) -> io::Result<()> {
    if !tests.is_empty() {
        writeln!(out, "{heading}: {}", tests.len())?;
    }
    for test in tests {
        writeln!(out, "{test}")?;
    }
    Ok(())
}

#[cfg(test)]
mod fixture;
#[cfg(test)]
mod fixture_panic;
#[cfg(test)]
mod fixture_second;
#[cfg(test)]
#[path = "../../tests/support/repository.rs"]
mod repository;

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// #5992: Git takes a file with a NUL byte for a binary one.
    #[test]
    fn a_patch_shows_the_lines_of_a_file_with_a_nul_byte() -> Result<()> {
        let root = repository::repository()?;
        let root = root.path();
        let old = b"module m\n# \0\ntest smoke { assert true }\n";
        let new = b"module m\n# A comment.\ntest smoke { assert false }\n";
        for text in [&old[..], new] {
            fs::write(root.join("m.hgl"), text)?;
            repository::git(root, &["add", "m.hgl"]);
            repository::git(root, &["commit", "-q", "-m", "change"]);
        }
        let mut command = patch_command("HEAD^", Path::new("m.hgl"));
        let patch = crate::output(command.current_dir(root))?.stdout;
        let hunks = hunks(&patch)?;
        assert!(!hunks.is_empty());
        let (before, _) = before(new, &hunks).expect("it fits");
        assert_eq!(before, old);
        Ok(())
    }

    /// A change, a deletion and an addition: each kept line has its old number.
    #[test]
    fn a_patch_gives_the_text_before_it() -> Result<()> {
        let patch = "--- a/m\n+++ b/m\n@@ -1,2 +1 @@\n-one\n-two\n+ONE\n\
                     @@ -4 +2,0 @@\n-four\n@@ -5,0 +4,2 @@\n+six\n+seven\n";
        let text = b"ONE\nthree\nfive\nsix\nseven\n";
        let (old, kept) = before(text, &hunks(patch.as_bytes())?).expect("it fits");
        assert_eq!(old, b"one\ntwo\nthree\nfour\nfive\n");
        assert_eq!(kept, BTreeMap::from([(2, 3), (3, 5)]));

        // The bytes come back as they were, and so does a last line with no end.
        let marker = b"\n\\ No newline at end of file\n";
        let ended = [b"@@ -2 +2 @@\n-\xff".as_slice(), marker, b"+b\n"].concat();
        let (old, _) = before(b"a\nb\n", &hunks(&ended)?).expect("it fits");
        assert_eq!(old, b"a\n\xff");
        let unended = [b"@@ -2 +2 @@\n-b\n+c".as_slice(), marker].concat();
        let (old, _) = before(b"a\nc", &hunks(&unended)?).expect("it fits");
        assert_eq!(old, b"a\nb\n");

        assert!(before(b"a\n", &hunks(b"@@ -3 +3 @@\n-b\n+c\n")?).is_none());
        Ok(())
    }

    #[test]
    fn exact_batches_agree_with_single_runs_and_retry_missing_results() -> HarnessResult<()> {
        let directory = tempfile::tempdir()?;
        let tree = directory.path();
        let program = Program {
            crate_dir: PathBuf::new(),
            kind: "bin".into(),
            label: "changed-case comparison".into(),
            path: env::current_exe()?,
        };
        fs::write(tree.join("fail-changed-case"), "")?;
        let names = [
            "test_pack::changed::fixture::earlier_in_discovery_order",
            "test_pack::changed::fixture_second::new_case",
        ];
        let deadline = Instant::now() + LIMIT;
        let group = Group::Crate(0);
        let mut record = tempfile::tempfile()?;
        let run = |names: &[&str], record: &mut fs::File| {
            let child = start_cases(tree, &program, names, 1)?;
            record_cases(wait_cases(child, deadline), names, group, record)
        };
        let batch = run(&names, &mut record)?;
        let singles = names
            .iter()
            .map(|name| run(&[*name], &mut record).map(|result| result.codes[0]))
            .collect::<HarnessResult<Vec<_>>>()?;
        assert!(!batch.retry);
        assert_eq!(batch.codes, singles);
        assert_eq!(batch.codes, [Some(0), Some(101)]);
        let missing = "test_pack::changed::fixture::does_not_exist";
        let batch = run(&[names[0], missing], &mut record)?;
        assert!(batch.retry);
        assert_eq!(batch.codes, [Some(0), None]);
        let unknown = run(&[missing], &mut record)?;
        assert_eq!((unknown.codes, unknown.ran), (vec![Some(1)], false));
        // A case that failed has run, also where its process then ends with 0.
        let passing = &names[..1];
        let child = start_cases(tree, &program, passing, 1)?;
        let ended = wait_cases(child, deadline);
        fs::write(ended.results.path(), format!("failed {}\n", names[0]))?;
        let cut = record_cases(ended, passing, group, &mut record)?;
        assert_eq!((cut.codes, cut.ran, cut.retry), (vec![Some(1)], true, true));
        // A program that cannot start has run no case, and neither has one that
        // fails before its first test: the shell refuses the options.
        let absent = tree.join("absent");
        for (path, code) in [(absent, 1), (PathBuf::from("/bin/sh"), 2)] {
            let program = Program {
                crate_dir: PathBuf::new(),
                kind: "bin".into(),
                label: "no tests".into(),
                path,
            };
            for group in [Group::Crate(0), Group::Edited] {
                let child = start_cases(tree, &program, passing, 1)?;
                let ended = wait_cases(child, deadline);
                let result = record_cases(ended, passing, group, &mut record)?;
                assert_eq!((result.codes, result.ran), (vec![Some(code)], false));
            }
        }
        // The limit stops a single case after it failed and before its process ends.
        let failing = [names[1]];
        let child = start_cases(tree, &program, &failing, 1)?;
        let mut ended = wait_cases(child, deadline);
        ended.harness.state = Ok(Ok(None));
        let stopped = record_cases(ended, &failing, group, &mut record)?;
        assert_eq!(stopped.codes, [Some(101)]);
        for partial in [
            "failed early\n",
            "failed early\nok la",
            "failed: note: it did not panic as expected early\n",
            "failed: of text\n message: \"a\" late\n expected substring: \"b late\" early\n",
        ] {
            assert_eq!(
                batch_results(partial.as_bytes(), &["early", "late"], None),
                (vec![Some(101), None], false)
            );
        }

        // #5484: a crash is told from a stop at the deadline.
        fs::write(tree.join("crash-changed-case"), "")?;
        let batch = run(&names, &mut record)?;
        assert!(batch.retry);
        assert_eq!(batch.codes, [Some(0), None]);
        let crash = batch.crash.ok_or("expected a crash")?;
        assert!(crash.starts_with("signal: 6"), "{crash}");
        let analyser = Program {
            crate_dir: "crates/hgl_analyser".into(),
            kind: program.kind.clone(),
            label: program.label.clone(),
            path: program.path.clone(),
        };
        fs::create_dir_all(tree.join(&analyser.crate_dir))?;
        for (program, group) in [(&program, group), (&analyser, Group::Edited)] {
            let mut stopped = |names: &[&str]| {
                let Cases { harness, results } = start_cases(tree, program, names, 1)?;
                let harness = harness.wait(|child| children::wait(child).map(|_| None));
                record_cases(Cases { harness, results }, names, group, &mut record)
            };
            let batch = stopped(&names)?;
            assert!(batch.retry);
            assert_eq!(batch.crash, None);
            // An `ok` alone does not show that a single case passed.
            let single = stopped(&names[..1])?;
            assert_eq!(single.codes, [Some(0)]);
            assert!(single.retry);
        }
        Ok(())
    }

    /// #5959: a signal before the results of a batch are written. The run ends with that,
    /// and writes the stop to the transcript, rather than a count of results or a timeout.
    #[test]
    fn a_stopped_batch_says_that_the_run_was_stopped() -> HarnessResult<()> {
        let program = Program {
            crate_dir: "crates/sample".into(),
            kind: "lib".into(),
            label: "unittests src/lib.rs".into(),
            path: PathBuf::new(),
        };
        let states = [
            Ok(Ok(Some(ExitStatus::default()))),
            Ok(Ok(None)),
            Ok(Err("packed tests interrupted".into())),
            Err(io::Error::other("no such program")),
        ];
        for state in states {
            let harness = Harness {
                program: &program,
                path: PathBuf::new(),
                case: String::new(),
                header: "Running the batch".into(),
                log: tempfile::tempfile()?,
                state,
            };
            let results = NamedTempFile::new()?;
            fs::write(results.path(), "failed early\n")?;
            let ended = Cases { harness, results };
            let names = ["early", "late"];
            let mut record = tempfile::tempfile()?;
            let result = record_ended(ended, &names, Group::Crate(0), true, &mut record);
            let error = result.err().ok_or("expected an error")?;
            assert!(error.to_string().contains("the run was stopped"), "{error}");
            record.rewind()?;
            let mut transcript = String::new();
            record.read_to_string(&mut transcript)?;
            assert!(
                transcript.contains("unittests src/lib.rs interrupted by SIGTERM"),
                "{transcript}"
            );
            assert!(
                !transcript.contains("failed before the step limit"),
                "{transcript}"
            );
        }
        Ok(())
    }

    /// #5874: the exit code alone does not show that an edited test ran.
    #[test]
    fn an_edited_test_passes_only_with_a_result_under_its_name() -> HarnessResult<()> {
        let directory = tempfile::tempdir()?;
        let tree = directory.path();
        let (pack, _) = pack_of_this_program(tree).map_err(|error| error.to_string())?;
        let program = &pack.programs[0];
        let mut record = tempfile::tempfile()?;
        let mut run = |name: &str| {
            let child = start_cases(tree, program, &[name], 1)?;
            let ended = wait_cases(child, Instant::now() + LIMIT);
            let result = record_cases(ended, &[name], Group::Edited, &mut record)?;
            HarnessResult::Ok((result.codes[0], result.ran))
        };
        let case = "test_pack::changed::fixture_second::new_case";
        assert_eq!(run(case)?, (Some(0), true));
        let missing = "test_pack::changed::fixture::does_not_exist";
        assert_eq!(run(missing)?, (Some(1), false));
        let inputs = tree.join(&program.crate_dir);
        // The case ends its process with 0 before it reports.
        fs::write(inputs.join("exit-changed-case"), "")?;
        assert_eq!(run(case)?, (Some(1), false));
        fs::remove_file(inputs.join("exit-changed-case"))?;
        // A case that began and then crashed has run.
        fs::write(inputs.join("crash-changed-case"), "")?;
        let (code, ran) = run(case)?;
        assert!(ran && code.is_some_and(|code| code != 0), "{code:?}");
        fs::remove_file(inputs.join("crash-changed-case"))?;
        // The case runs itself in a harness of its own, which passes, fails or
        // stops with its suite open. Only the result of the outer one counts.
        let inner = inputs.join("inner");
        fs::create_dir(&inner)?;
        for input in ["none", "fail-changed-case", "crash-changed-case"] {
            fs::write(inner.join(input), "")?;
            fs::write(inputs.join("nested-changed-case"), "")?;
            assert_eq!(run(case)?, (Some(0), true), "{input}");
            fs::write(inputs.join("nested-changed-case"), "exit")?;
            assert_eq!(run(case)?, (Some(1), false), "{input}");
            fs::remove_file(inner.join(input))?;
        }
        Ok(())
    }

    /// #5874: the message of a failure that names another case of the batch does
    /// not give that case a result, also where the limit stops the batch.
    #[test]
    fn a_failure_that_names_another_case_is_its_own() -> HarnessResult<()> {
        let directory = tempfile::tempdir()?;
        let tree = directory.path();
        let (pack, _) = pack_of_this_program(tree).map_err(|error| error.to_string())?;
        let program = &pack.programs[0];
        fs::write(tree.join(&program.crate_dir).join("other-panic-text"), "")?;
        let names = [
            "test_pack::changed::fixture_panic::expected_text",
            "test_pack::changed::fixture_second::new_case",
        ];
        let mut record = tempfile::tempfile()?;
        for stopped in [false, true] {
            let child = start_cases(tree, program, &names, 1)?;
            let mut ended = wait_cases(child, Instant::now() + LIMIT);
            if stopped {
                // The limit came after the whole entry of the first case.
                let written = fs::read_to_string(ended.results.path())?;
                let first = written
                    .strip_suffix(&format!("ok {}\n", names[1]))
                    .expect("the second case passed last");
                fs::write(ended.results.path(), first)?;
                ended.harness.state = Ok(Ok(None));
            }
            let result = record_cases(ended, &names, Group::Crate(0), &mut record)?;
            let second = (!stopped).then_some(0);
            assert_eq!(result.codes, [Some(101), second]);
            assert_eq!(result.retry, stopped);
        }
        Ok(())
    }

    /// What a child of the case wrote last can stand before the event.
    #[test]
    fn an_event_is_read_after_an_open_line_of_output() {
        let event = r#"{ "type": "test", "name": "a", "event": "ok" }"#;
        for open in [
            "building... ",
            r#"{ "type": ""#,
            r#"{ "type": "artifact", "size": "#,
            r#"{ "type": "artifact", "stdout": "cut"#,
        ] {
            let line = format!("{open}{event}");
            let read = events(line.as_bytes());
            let (last, span) = read.last().expect("the event");
            assert!(last["name"] == "a" && last["event"] == "ok", "{open}");
            assert_eq!(*span, event.as_bytes(), "{open}");
        }
        // An event without an end of line does not hide the next one.
        assert_eq!(events(format!("{event}{event}").as_bytes()).len(), 2);
        assert!(events(b"test a ... ok").is_empty());
    }

    /// #5287: the log of a batch that the limit stopped while `late` ran.
    #[test]
    fn a_stopped_crate_batch_shows_its_failures_and_names_no_case_left_over() -> HarnessResult<()> {
        let program = Program {
            crate_dir: "crates/sample".into(),
            kind: "lib".into(),
            label: "unittests src/lib.rs".into(),
            path: PathBuf::new(),
        };
        let started = r#"{ "type": "test", "event": "started", "name": "late" }"#;
        let passed = r#"{ "type": "test", "event": "ok", "name": "early" }"#;
        let failed = r#"{ "type": "test", "event": "failed", "name": "early", "stdout": "why" }"#;
        // #5984: a harness that `late` started reports a case of the same name.
        let inner = r#"{ "type": "test", "event": "failed", "name": "late", "stdout": "inner" }"#;
        for (first, code) in [(passed, 0), (failed, 101)] {
            for names in [&["early", "late"][..], &["late"]] {
                for shared_line in [false, true] {
                    let mut log = tempfile::tempfile()?;
                    let results = NamedTempFile::new()?;
                    if names.len() > 1 {
                        let word = if code == 0 { "ok" } else { "failed" };
                        fs::write(results.path(), format!("{word} early\n"))?;
                        if shared_line {
                            // A child failure for `late` without a trailing newline stands on
                            // the same line as `early`'s outer event.
                            writeln!(log, "{started}\n{inner}{first}")?;
                        } else {
                            writeln!(log, "{first}\n{started}\n{inner}")?;
                        }
                    } else {
                        writeln!(log, "{started}\n{inner}")?;
                    }
                    let harness = Harness {
                        program: &program,
                        path: PathBuf::new(),
                        case: String::new(),
                        header: "Running the batch".into(),
                        log,
                        state: Ok(Ok(None)),
                    };
                    let mut record = tempfile::tempfile()?;
                    let ended = Cases { harness, results };
                    let result = record_cases(ended, names, Group::Crate(0), &mut record)?;
                    record.rewind()?;
                    let mut text = String::new();
                    record.read_to_string(&mut text)?;
                    assert!(result.retry);
                    assert_eq!(result.crash, None);
                    assert_eq!(result.codes.last(), Some(&None));
                    assert!(!text.contains("late"), "{text}");
                    if names.len() > 1 {
                        assert_eq!(result.codes[0], Some(code));
                    }
                    assert_eq!(text.contains(failed), names.len() > 1 && code != 0);
                    assert_eq!(text.is_empty(), names.len() == 1 || code == 0);
                }
            }
        }
        Ok(())
    }

    /// #6064: when outer `early` fails and a child harness also fails under
    /// `early`, a stopped batch prints only the outer failure.
    #[test]
    fn a_stopped_crate_batch_prints_only_the_outer_failure_for_a_reused_name() -> HarnessResult<()>
    {
        let program = Program {
            crate_dir: "crates/sample".into(),
            kind: "lib".into(),
            label: "unittests src/lib.rs".into(),
            path: PathBuf::new(),
        };
        let suite_start = r#"{ "type": "suite", "event": "started", "test_count": 2 }"#;
        let child_start = r#"{ "type": "suite", "event": "started", "test_count": 1 }"#;
        let child_end = r#"{ "type": "suite", "event": "failed", "passed": 0, "failed": 1 }"#;
        let started = r#"{ "type": "test", "event": "started", "name": "late" }"#;
        let outer = r#"{ "type": "test", "event": "failed", "name": "early", "stdout": "why" }"#;
        let inner = r#"{ "type": "test", "event": "failed", "name": "early", "stdout": "inner" }"#;
        let logs = [
            // Outer fails first, then `late`'s child harness fails with the same name.
            format!("{outer}\n{started}\n{inner}\n"),
            // Child suite finishes with a failure under `early` before outer `early` fails.
            format!("{suite_start}\n{child_start}\n{inner}\n{child_end}\n{outer}\n{started}\n"),
            // Child suite crashes with its suite open before outer `early` fails.
            format!("{suite_start}\n{child_start}\n{inner}\n{outer}\n{started}\n"),
        ];
        for contents in logs {
            let mut log = tempfile::tempfile()?;
            write!(log, "{contents}")?;
            let results = NamedTempFile::new()?;
            fs::write(results.path(), "failed early\n")?;
            let harness = Harness {
                program: &program,
                path: PathBuf::new(),
                case: String::new(),
                header: "Running the batch".into(),
                log,
                state: Ok(Ok(None)),
            };
            let mut record = tempfile::tempfile()?;
            let ended = Cases { harness, results };
            let result = record_cases(ended, &["early", "late"], Group::Crate(0), &mut record)?;
            record.rewind()?;
            let mut text = String::new();
            record.read_to_string(&mut text)?;
            assert_eq!(result.codes, [Some(101), None]);
            assert!(text.contains(outer), "{contents}\n---\n{text}");
            assert!(!text.contains("inner"), "{contents}\n---\n{text}");
            assert_eq!(text.matches(outer).count(), 1, "{contents}\n---\n{text}");
        }
        Ok(())
    }

    #[test]
    fn edits_without_a_result_are_counted_and_named() -> Result<()> {
        let mut out = Vec::new();
        write_tests(&mut out, "Edited tests deferred", &[])?;
        IgnoredEdits::default().write(&mut out)?;
        assert!(out.is_empty());
        let deferred = ["first".to_owned(), "second".to_owned()];
        write_tests(&mut out, "Edited tests deferred", &deferred)?;
        assert_eq!(out, b"Edited tests deferred: 2\nfirst\nsecond\n");
        // A possible edit is not counted as an edited test.
        out.clear();
        let ignored = IgnoredEdits {
            edited: vec!["third".into()],
            possible: vec!["fourth".into(), "fifth".into()],
        };
        ignored.write(&mut out)?;
        assert_eq!(
            String::from_utf8(out)?,
            "Edited tests not run here, as they are ignored: 1\nthird\n\
             Ignored tests that may be edited, as an edited function has the name: 2\n\
             fourth\nfifth\n"
        );
        Ok(())
    }

    #[test]
    fn a_program_gets_at_most_the_remaining_discovery_budget() {
        let start = Instant::now();
        let limit = Duration::from_secs(20);
        let end = start + DISCOVERY_BUDGET;
        assert_eq!(listing_deadline(start, limit, end), start + limit);
        let last = end - Duration::from_secs(2);
        assert_eq!(listing_deadline(last, limit, end), end);
        assert_eq!(listing_deadline(last, Duration::MAX, end), end);
    }

    #[test]
    fn listing_a_stalled_program_does_not_consume_the_next_programs_time() -> Result<()> {
        // The pipe stays open and empty, so `cat` cannot end by itself.
        let (reader, _writer) = io::pipe()?;
        let mut stalled = Command::new("cat");
        stalled.stdin(reader);
        // Its time is over at the first look after its start.
        let looks = Cell::new(0);
        let expired = || looks.replace(looks.get() + 1) > 0;
        assert!(discovery_output(&mut stalled, expired)?.is_none());
        assert_eq!(looks.get(), 2);

        let mut next = Command::new("sh");
        next.args(["-c", "printf listed"]);
        assert_eq!(discovery_output(&mut next, || false)?.unwrap(), b"listed");
        Ok(())
    }

    /// #4677: one row of a list from which a macro makes the tests.
    #[test]
    fn a_changed_row_of_a_macro_is_an_edited_test() -> Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("rows.rs");
        fs::write(
            &path,
            "macro_rules! rows {\n    ($row:ident) => {\n        $row!(one, \"one\");\n        \
             $row!(two, \"two\");\n    };\n}\nsuite!(three, \"three\");\nsuite!(four, \"four\");\n",
        )?;
        let file = ChangedFile {
            hunks: hunks(b"@@ -4 +4 @@\n@@ -7 +7 @@\n")?,
            ..ChangedFile::default()
        };
        for (line, edited) in [(3, false), (4, true), (7, true), (8, false)] {
            assert_eq!(file.edits_function(&path, line)?, edited, "line {line}");
        }
        Ok(())
    }

    /// #5943: the name of a macro's test can stand lines above the changed one.
    /// Each row ends before the next, and a deleted line counts as a written one.
    #[test]
    fn a_changed_body_in_a_macro_is_an_edited_test() -> Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("rows.rs");
        fs::write(
            &path,
            "ignored_case!(price, {\n    check(1);\n});\nignored_case!(other, 1);\n\
             rows! {\n    fn first() {\n        check(1);\n    }\n    #[ignore]\n    \
             fn second() {\n        check(2);\n    }\n    third: check(\n        3\n    );\n    \
             fourth: if yes() {\n        1\n    } else {\n        2\n    };\n}\n\
             ignored_case!(\n    fifth,\n    1,\n);\n\
             rows! {\n    (sixth,\n        1,\n    );\n    fn seventh() {\n    }\n}\n",
        )?;
        let tests = [
            (1, "price"),
            (4, "other"),
            (6, "first"),
            (10, "second"),
            (13, "third"),
            (16, "fourth"),
            (23, "fifth"),
            (27, "sixth"),
            (30, "seventh"),
        ];
        for (hunk, edited) in [
            ("@@ -2 +2 @@\n", "price"),
            ("@@ -2 +1,0 @@\n", "price"),
            ("@@ -4 +4 @@\n", "other"),
            ("@@ -7 +7 @@\n", "first"),
            ("@@ -9 +9 @@\n", "second"),
            ("@@ -11 +11 @@\n", "second"),
            ("@@ -14 +14 @@\n", "third"),
            ("@@ -19 +19 @@\n", "fourth"),
            // The last argument, before the closing delimiter.
            ("@@ -25 +24,0 @@\n", "fifth"),
            ("@@ -29 +28,0 @@\n", "sixth"),
            // Another row, after the last one that is left.
            ("@@ -32 +31,0 @@\n", ""),
        ] {
            let file = ChangedFile {
                hunks: hunks(hunk.as_bytes())?,
                ..ChangedFile::default()
            };
            for (line, name) in tests {
                let found = file.edits_function(&path, line)?;
                assert_eq!(found, name == edited, "{name}: {hunk}");
            }
            let files = ChangedFiles::from([(path.clone(), file)]);
            for (_, name) in tests {
                let found = edited_by_name(name, &files, root.path());
                assert_eq!(found, name == edited, "{name}: {hunk}");
            }
        }
        Ok(())
    }

    /// #5943, #6022: text deleted at the edge of a test is of the test, or of
    /// another one, also where a retained comment stands between a body and the
    /// deletion.
    #[test]
    fn a_deletion_beside_a_test_is_an_edit_where_it_was_of_the_test() -> Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("rows.rs");
        fs::write(
            &path,
            "#[test]\nfn plain() {\n}\nignored_case!(price, {\n    check(1);\n}\n);\n\
             ignored_case!(commented, {\n    check(1);\n}\n    // Repeat count\n);\n\
             ignored_case!(blanked, {\n    check(1);\n}\n    // Repeat count\n\n);\n\
             rows! {\n    fn first() {\n    }\n    fn second() {\n    }\n    // A note.\n    \
             fn third() {\n    }\n}\n",
        )?;
        let tests = [
            (2, "plain"),
            (4, "price"),
            (8, "commented"),
            (13, "blanked"),
            (20, "first"),
            (22, "second"),
            (25, "third"),
        ];
        for (hunk, edited) in [
            // An attribute, a whole test and a comment before a function.
            ("@@ -1 +0,0 @@\n-#[should_panic]\n", "plain"),
            ("@@ -1,2 +0,0 @@\n-#[test]\n-fn gone() {}\n", ""),
            ("@@ -1 +0,0 @@\n-// A note.\n", ""),
            // What stood between a body and the closing delimiter.
            ("@@ -7 +6,0 @@\n-    , 2\n", "price"),
            ("@@ -7,2 +6,0 @@\n-    // Twice.\n-    , 2\n", "price"),
            ("@@ -7 +6,0 @@\n-    // A note.\n", ""),
            ("@@ -7 +7 @@\n-    , 2\n+\n", "price"),
            // The same with a retained comment before the deletion, behind `);`,
            // and where the deleted argument left an empty line before `);`.
            ("@@ -12 +11,0 @@\n-    , 2\n", "commented"),
            ("@@ -12 +11,0 @@\n-    // More.\n", ""),
            ("@@ -13 +12,0 @@\n-::some_crate::register!();\n", ""),
            ("@@ -17 +17 @@\n-    , 2\n+\n", "blanked"),
            // The same between two rows, with and without a retained comment.
            ("@@ -22 +21,0 @@\n-    => 2\n", "first"),
            ("@@ -22 +21,0 @@\n-    #[ignore]\n", "second"),
            ("@@ -22 +21,0 @@\n-    fn gone() {}\n", ""),
            ("@@ -25 +24,0 @@\n-    => 2\n", "second"),
            ("@@ -25 +24,0 @@\n-    #[ignore]\n", "third"),
            ("@@ -25 +24,0 @@\n-    fn gone() {}\n", ""),
            ("@@ -27 +26,0 @@\n-    fn gone() {}\n", ""),
        ] {
            let file = ChangedFile {
                hunks: hunks(hunk.as_bytes())?,
                ..ChangedFile::default()
            };
            for (line, name) in tests {
                let found = file.edits_function(&path, line)?;
                assert_eq!(found, name == edited, "{name}: {hunk}");
            }
        }
        Ok(())
    }

    /// #5943: an argument ends at the closing delimiter of its macro, or at the next
    /// row. What was deleted behind that is of no test before it.
    #[test]
    fn a_deletion_behind_a_closed_macro_is_no_edit_of_its_test() -> Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("rows.rs");
        fs::write(
            &path,
            "ignored_case!(price, {\n    check(1);\n});\n\
             rows! {\n    fn first() {\n    } fn second() {\n    }}\n",
        )?;
        for hunk in [
            "@@ -4 +3,0 @@\n-::some_crate::register!();\n",
            "@@ -4 +4 @@\n-::some_crate::register!();\n+rows! {\n",
            "@@ -8 +7,0 @@\n-::some_crate::register!();\n",
        ] {
            let file = ChangedFile {
                hunks: hunks(hunk.as_bytes())?,
                ..ChangedFile::default()
            };
            for line in [1, 5, 6] {
                assert!(!file.edits_function(&path, line)?, "line {line}: {hunk}");
            }
        }
        // `, 2` stood in the second row, behind the start of it.
        let file = ChangedFile {
            hunks: hunks(b"@@ -7 +6,0 @@\n-    , 2\n")?,
            ..ChangedFile::default()
        };
        assert!(!file.edits_function(&path, 5)?);
        assert!(file.edits_function(&path, 6)?);
        Ok(())
    }

    /// The engine's tests are selected as those of `crates/` are (#5418).
    #[test]
    fn a_changed_test_of_the_engine_is_taken() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let source = directory.path();
        for file in ["runtime/rust/src/a.rs", "runtime/hgraph/b.rs"] {
            let file = source.join(file);
            fs::create_dir_all(file.parent().expect("a folder"))?;
            fs::write(file, "")?;
        }
        let paths = b"runtime/rust/src/a.rs\0runtime/rust/README.md\0runtime/hgraph/b.rs\0";
        let files = changed_files(paths, source, |_| Ok(b"@@ -0,0 +1,2 @@\n".to_vec()))?;
        let taken: Vec<_> = files.into_keys().collect();
        assert_eq!(
            taken,
            [source.join("runtime/rust/src/a.rs").canonicalize()?]
        );
        Ok(())
    }

    /// #6064: a changed non-`.rs` file pulled in by a literal `include!` is
    /// collected for changed-test planning, while unincluded files are dropped.
    #[test]
    fn a_changed_literal_include_is_collected_for_changed_tests() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let source = directory.path().canonicalize()?;
        let dir = source.join("crates/sample");
        fs::create_dir_all(dir.join("src/made"))?;
        fs::create_dir_all(dir.join("tests/made"))?;
        fs::write(dir.join("src/lib.rs"), "include!(\"made/code.inc\");\n")?;
        fs::write(dir.join("src/made/code.inc"), "pub fn f() -> i64 { 1 }\n")?;
        fs::write(
            dir.join("tests/root.rs"),
            "include!(\"made/checks.inc\");\n",
        )?;
        fs::write(
            dir.join("tests/made/checks.inc"),
            "#[test]\nfn edited() {}\n#[test]\nfn other() {}\n",
        )?;
        fs::write(dir.join("tests/made/notes.txt"), "not included\n")?;
        let pack = Pack {
            kind: crate::test_pack::Kind::Full,
            programs: vec![
                Program {
                    crate_dir: "crates/sample".into(),
                    kind: "lib".into(),
                    label: "unittests src/lib.rs".into(),
                    path: "target/debug/tests/sample-lib-sample".into(),
                },
                Program {
                    crate_dir: "crates/sample".into(),
                    kind: "test".into(),
                    label: "tests/root.rs".into(),
                    path: "target/debug/tests/sample-test-root".into(),
                },
            ],
        };
        let included = included_files(&source, &pack);
        let paths = b"crates/sample/tests/made/checks.inc\0\
                      crates/sample/tests/made/notes.txt\0\
                      crates/sample/src/made/code.inc\0";
        let files = changed_files_in(paths, &source, &included, |path| {
            Ok(if path.ends_with("checks.inc") {
                b"@@ -2 +2 @@\n".to_vec()
            } else {
                b"@@ -1 +1 @@\n-pub fn f() -> i64 { 0 }\n+pub fn f() -> i64 { 1 }\n".to_vec()
            })
        })?;
        let checks = dir.join("tests/made/checks.inc").canonicalize()?;
        let code = dir.join("src/made/code.inc").canonicalize()?;
        let taken: Vec<_> = files.keys().cloned().collect();
        assert_eq!(taken, [code.clone(), checks.clone()]);
        assert!(files[&code].edits_source);
        assert!(!files[&checks].edits_source);
        let edited = Case {
            name: "edited".into(),
            ignore: false,
            source_path: PathBuf::from("crates/sample/tests/made/checks.inc"),
            start_line: 2,
        };
        let other = Case {
            name: "other".into(),
            ignore: false,
            source_path: PathBuf::from("crates/sample/tests/made/checks.inc"),
            start_line: 4,
        };
        assert_eq!(edited.in_changed_file(&files, &source, &dir)?, Some(true));
        assert_eq!(other.in_changed_file(&files, &source, &dir)?, Some(false));
        Ok(())
    }

    #[test]
    fn a_mode_change_is_no_changed_content_and_a_removal_is_apart() -> Result<()> {
        let raw = b":100644 100755 aa aa M\0crates/mode.hgl\0\
                    :100644 100755 aa bb M\0crates/both.hgl\0\
                    :000000 100644 00 cc A\0crates/a new.hgl\0\
                    :100644 000000 ee 00 D\0examples/gone.hgl\0\
                    :100644 120000 dd dd T\0crates/link.hgl\0";
        assert_eq!(
            content_paths(raw)?,
            ChangedPaths {
                present: b"crates/both.hgl\0crates/a new.hgl\0crates/link.hgl\0".to_vec(),
                all: b"crates/both.hgl\0crates/a new.hgl\0examples/gone.hgl\0crates/link.hgl\0"
                    .to_vec(),
            }
        );
        assert_eq!(content_paths(b"")?, ChangedPaths::default());
        assert!(content_paths(b":100644 100644 aa bb M\0").is_err());
        Ok(())
    }

    #[test]
    fn listing_errors_are_failures() {
        let mut command = Command::new("sh");
        command.args(["-c", "exit 7"]);
        let error = discovery_output(&mut command, || false).unwrap_err();
        assert!(error.to_string().contains("could not list sh"));
    }

    #[test]
    fn filename_filter_keeps_the_spelling_of_a_source_alias() -> Result<()> {
        let tree = tempfile::tempdir()?;
        let original = tree.path().join("original.rs");
        fs::write(&original, "")?;
        std::os::unix::fs::symlink("original.rs", tree.path().join("alias.rs"))?;
        let files = ChangedFiles::from([(original.canonicalize()?, ChangedFile::default())]);
        let filter = filename_filter(tree.path(), tree.path(), &files)?.unwrap();
        assert!(filter.is_match(b"crates/other/tests/alias.rs"));
        assert!(filter.is_match(b"crates/sample/tests/original.rs"));
        assert!(!filter.is_match(b"crates/sample/tests/unrelated.rs"));
        Ok(())
    }

    /// A pack in `tree` of this program alone, and the sources that it is of.
    fn pack_of_this_program(tree: &Path) -> Result<(Pack, PathBuf)> {
        let crate_dir = PathBuf::from("crates/hgl_build_tool");
        fs::create_dir_all(tree.join(&crate_dir))?;
        fs::create_dir_all(tree.join("target/debug"))?;
        let binary = PathBuf::from("target/debug/fixture-harness");
        std::os::unix::fs::symlink(env::current_exe()?, tree.join(&binary))?;
        let pack = Pack {
            kind: crate::test_pack::Kind::Full,
            programs: vec![Program {
                crate_dir,
                kind: "bin".into(),
                label: "unittests src/main.rs".into(),
                path: binary,
            }],
        };
        let source = hgl_test_paths::path!("CARGO_MANIFEST_DIR")
            .join("../..")
            .canonicalize()?;
        Ok((pack, source))
    }

    /// A change that removes no file.
    fn surviving(paths: &[u8]) -> ChangedPaths {
        ChangedPaths {
            present: paths.to_vec(),
            all: paths.to_vec(),
        }
    }

    fn pack_without_harnesses() -> Pack {
        Pack {
            kind: crate::test_pack::Kind::Full,
            programs: Vec::new(),
        }
    }

    #[test]
    fn a_build_without_a_base_fails_the_step_with_its_reason() -> Result<()> {
        let root = tempfile::tempdir()?;
        let tree = root.path().join("tree");
        fs::create_dir_all(tree.join("target/debug"))?;
        let pack = pack_without_harnesses();
        let missing = || Err("git merge-base failed".into());
        assert!(usable_base(false, missing()).is_err());
        let base = usable_base(true, missing())?;
        assert!(base.is_none());
        pack_cases(&tree, root.path(), &pack, base.as_deref())?;
        assert_eq!(Plan::read(&tree)?, Plan::NoBase);
        let error = super::super::fixtures::run(&tree).unwrap_err().to_string();
        assert!(error.contains("no base given"), "{error}");
        let error = run(root.path(), &pack).unwrap_err().to_string();
        assert!(error.starts_with("no base given"), "{error}");
        Ok(())
    }

    /// #5598: a program whose tests are not known can hold a changed one.
    #[test]
    fn a_program_that_was_not_listed_fails_the_step() -> Result<()> {
        let root = tempfile::tempdir()?;
        let tree = root.path().join("tree");
        fs::create_dir_all(tree.join("target/debug"))?;
        let pack = pack_without_harnesses();
        let sample = || vec!["sample".to_owned()];
        for (deferred_harnesses, unexamined_harnesses, code) in [
            (Vec::new(), Vec::new(), 0),
            (sample(), Vec::new(), 1),
            (Vec::new(), sample(), 1),
        ] {
            Plan::Compared {
                cases: Vec::new(),
                deferred_harnesses,
                unexamined_harnesses,
                beyond_count: 0,
                ignored_edits: IgnoredEdits::default(),
            }
            .write(&tree)?;
            assert_eq!(run(root.path(), &pack)?, code);
        }
        Ok(())
    }

    #[test]
    fn a_comparison_without_edited_tests_writes_an_empty_case_list() -> Result<()> {
        let root = tempfile::tempdir()?;
        let tree = root.path().join("tree");
        fs::create_dir_all(tree.join("target/debug"))?;
        let pack = pack_without_harnesses();
        // HGL paths survive even when no Rust file needs hunk discovery.
        let paths = b"README.md\0crates/hgl_build_tool/tests/fixtures/changed/main.hgl\0";
        let files = changed_files(paths, root.path(), |_| unreachable!())?;
        let diff = ChangedPaths {
            present: paths.to_vec(),
            all: [paths.as_slice(), b"examples/gone.hgl\0"].concat(),
        };
        pack_cases_for_diff(&tree, root.path(), &pack, &diff, &files, 2_000)?;
        assert_eq!(fixture_paths(&tree)?, Some(diff));
        assert_eq!(
            Plan::read(&tree)?,
            Plan::Compared {
                cases: Vec::new(),
                deferred_harnesses: Vec::new(),
                unexamined_harnesses: Vec::new(),
                beyond_count: 0,
                ignored_edits: IgnoredEdits::default(),
            }
        );
        assert_eq!(run(root.path(), &pack)?, 0);
        Ok(())
    }

    #[test]
    fn a_compared_pack_runs_edits_across_both_files_before_the_budget_expires() -> Result<()> {
        let root = tempfile::tempdir()?;
        let root = root.path().canonicalize()?;
        let tree = root.join("tree");
        let (pack, source) = pack_of_this_program(&tree)?;
        let crate_dir = &pack.programs[0].crate_dir;
        fs::write(tree.join(crate_dir).join("changed-test-fixture-input"), "")?;
        let edited = concat!(
            "crates/hgl_build_tool/src/test_pack/changed/fixture.rs\0",
            "crates/hgl_build_tool/src/test_pack/changed/fixture_second.rs\0",
        )
        .as_bytes();
        let files = changed_files(edited, &source, |path| {
            Ok(if path.ends_with("fixture.rs") {
                // The body of selected, a line deleted between two items, and a helper.
                b"@@ -9 +9 @@\n@@ -25 +24,0 @@\n@@ -25 +25,2 @@\n".to_vec()
            } else {
                b"@@ -0,0 +1,6 @@\n".to_vec()
            })
        })?;
        let diff = surviving(edited);
        pack_cases_for_diff(&tree, &source, &pack, &diff, &files, 2_000)?;
        let Plan::Compared { cases, .. } = Plan::read(&tree)? else {
            panic!("expected a compared plan");
        };
        let ran = || (Ok(()), |_: &mut fs::File| Ok(Some(0)));
        let scratch = tempfile::tempdir()?;
        let mut finished = Vec::new();
        let (failed, deferred_edits) = runner::run_cases(
            &cases,
            &pack,
            1,
            scratch.path(),
            io::sink(),
            |_, name, _| {
                // Model a deadline reached after two cases without depending on wall time.
                Ok((finished.len() < 2).then(|| {
                    finished.push(name.to_owned());
                    ran
                }))
            },
        )?;
        assert_eq!(
            finished,
            [
                "test_pack::changed::fixture::selected",
                "test_pack::changed::fixture_second::new_case",
            ],
        );
        // The third case has no result.
        assert!(failed);
        assert!(deferred_edits.is_empty());

        let Plan::Compared { cases, .. } = Plan::read(&tree)? else {
            panic!("expected a compared plan");
        };
        assert_eq!(cases.len(), 3);
        let (failed, deferred_edits) =
            runner::run_cases(&cases, &pack, 1, scratch.path(), io::sink(), |_, _, _| {
                Ok(false.then_some(ran))
            })?;
        assert!(failed);
        assert_eq!(
            deferred_edits,
            [
                "Deferred (edited test): unittests src/main.rs test_pack::changed::fixture::selected",
                "Deferred (edited test): unittests src/main.rs test_pack::changed::fixture_second::new_case",
            ],
        );
        assert_eq!(run(&root, &pack)?, 0);
        let relocated = fs::read_dir(&root)?
            .next()
            .transpose()?
            .ok_or("expected a relocated tree")?;
        let result = relocated
            .path()
            .join(crate_dir)
            .join("changed-test-fixture-output");
        assert_eq!(fs::read_to_string(result)?, "selected");
        Ok(())
    }

    /// #5821: libtest writes the reason as it is. That of `a::b` has the end of
    /// a record and the start of one that is not there.
    #[test]
    fn the_place_of_an_ignored_test_is_read_past_its_reason() {
        let output = r#"{ "type": "suite", "event": "discovery" }
{ "type": "test", "event": "discovered", "name": "a::b", "ignore": false, "ignore_message": "a "quoted", "source_path": "other.rs", "start_line": 3 }
{ "type": "test", "event": "discovered", "name": "no", "ignore": false, "ignore_message": "reason", "source_path": "crates/a/src/b.rs", "start_line": 7, "start_col": 4, "end_line": 7, "end_col": 5 }
{ "type": "test", "event": "discovered", "name": "c", "ignore": false, "ignore_message": "", "source_path": "crates/a/src/c.rs", "start_line": 9, "start_col": 4, "end_line": 9, "end_col": 5 }
{ "type": "suite", "event": "completed", "tests": 2, "benchmarks": 0, "total": 2, "ignored": 2 }
"#;
        let places = |output: &str, names: &[&str]| -> Vec<_> {
            ignored_cases(output, names)
                .into_iter()
                .map(|case| (case.name, case.source_path, case.start_line))
                .collect()
        };
        let first = (String::from("a::b"), PathBuf::from("crates/a/src/b.rs"), 7);
        let last = (String::from("c"), PathBuf::from("crates/a/src/c.rs"), 9);
        assert_eq!(places(output, &["a::b", "c"]), [first, last.clone()]);
        // With a test `no` of its own, the reason of `a::b` has its start.
        let (records, end) = output
            .split_once("{ \"type\": \"test\", \"event\": \"discovered\", \"name\": \"c\"")
            .expect("the record of `c`");
        let no = r#"{ "type": "test", "event": "discovered", "name": "no", "ignore": false, "ignore_message": "", "source_path": "crates/a/src/no.rs", "start_line": 2 }"#;
        let doubtful = format!(
            "{records}{no}\n{{ \"type\": \"test\", \"event\": \"discovered\", \"name\": \"c\"{end}"
        );
        assert_eq!(places(&doubtful, &["a::b", "c", "no"]), [last]);
        // A test whose record is not found leaves all in doubt.
        assert!(places(output, &["a::b", "c", "d"]).is_empty());
    }

    /// #5821: each name on a macro's changed line can be that of its test.
    #[test]
    fn a_test_without_a_place_matches_each_name_on_a_macros_line() -> Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("rows.rs");
        fs::write(
            &path,
            "ignored_case!(check, helper);\nignored_case!(other);\n",
        )?;
        let file = ChangedFile {
            hunks: hunks(b"@@ -1 +1 @@\n")?,
            ..ChangedFile::default()
        };
        let files = ChangedFiles::from([(path, file)]);
        for (name, edited) in [("a::check", true), ("helper", true), ("a::other", false)] {
            assert_eq!(edited_by_name(name, &files, root.path()), edited, "{name}");
        }
        Ok(())
    }

    /// #5821: `ignored` has a twin of its name in another module. Only where
    /// time ran out before the places were listed are both named, as possible.
    #[test]
    fn an_edited_test_that_is_ignored_is_named_and_not_planned() -> Result<()> {
        let root = tempfile::tempdir()?;
        let tree = root.path().canonicalize()?.join("tree");
        let (pack, source) = pack_of_this_program(&tree)?;
        let path = "crates/hgl_build_tool/src/test_pack/changed/fixture.rs";
        let text = fs::read_to_string(source.join(path))?;
        let case = |name: &str| format!("fixture-harness test_pack::changed::fixture::{name}");
        let names = ["earlier_ignored", "ignored", "twin::ignored"]
            .map(|name| format!("test_pack::changed::fixture::{name}"));
        let names = names.each_ref().map(String::as_str);
        for (name, edited, possible) in [
            (
                "earlier_ignored",
                vec!["earlier_ignored"],
                vec!["earlier_ignored"],
            ),
            ("ignored", vec!["ignored"], vec!["ignored", "twin::ignored"]),
            ("selected", vec![], vec![]),
        ] {
            let listed = IgnoredEdits {
                edited: edited.into_iter().map(case).collect(),
                possible: Vec::new(),
            };
            let unlisted = IgnoredEdits {
                edited: Vec::new(),
                possible: possible.into_iter().map(case).collect(),
            };
            let function = format!("fn {name}()");
            let line = text
                .lines()
                .position(|line| line.starts_with(&function))
                .ok_or("expected the fixture")?
                + 1;
            let edit = format!("@@ -{line} +{line} @@\n");
            let cut = format!("@@ -{} +{line},0 @@\n", line + 1);
            for hunk in [edit, cut] {
                let files = changed_files(path.as_bytes(), &source, |_| Ok(hunk.clone().into()))?;
                pack_cases_for_diff(
                    &tree,
                    &source,
                    &pack,
                    &surviving(path.as_bytes()),
                    &files,
                    0,
                )?;
                let Plan::Compared {
                    cases,
                    ignored_edits,
                    ..
                } = Plan::read(&tree)?
                else {
                    panic!("expected a compared plan");
                };
                let planned = cases.iter().any(|case| case.group == Group::Edited);
                assert_eq!(planned, name == "selected", "{hunk}");
                assert_eq!(ignored_edits, listed, "{hunk}");
                let program = &pack.programs[0];
                let edits = super::ignored_edits(&tree, program, &source, &files, &names, || true)?;
                assert_eq!(edits, unlisted, "{hunk}");
            }
        }
        Ok(())
    }

    /// #5637: a change of HGL alone plans the test that reads it, which no changed Rust
    /// file leads to. A name that the program does not list fails the pack.
    #[test]
    fn a_reader_of_a_changed_program_is_planned_by_its_name() -> Result<()> {
        let root = tempfile::tempdir()?;
        let tree = root.path().canonicalize()?.join("tree");
        let (pack, source) = pack_of_this_program(&tree)?;
        let planned = |readers: &[&'static str]| {
            let wanted = Wanted {
                program: 0,
                near: None,
                readers: readers.iter().copied().collect(),
            };
            let files = ChangedFiles::new();
            let deadline = Instant::now() + LIMIT;
            discover(&tree, &pack.programs[0], &source, &files, &wanted, deadline)
        };
        let reader = "test_pack::changed::fixture::earlier_in_discovery_order";
        assert_eq!(
            planned(&[reader])?,
            Some((
                vec![PlannedCase {
                    program: 0,
                    name: reader.into(),
                    group: Group::Edited,
                }],
                IgnoredEdits::default(),
            ))
        );
        let error = planned(&[reader, "gone"]).unwrap_err().to_string();
        assert!(error.contains(r#"{"gone"}"#), "{error}");
        Ok(())
    }

    /// #5927: a test that embeds a changed program is planned as an edited one, and the
    /// others of its file are not.
    #[test]
    fn a_test_that_embeds_a_changed_program_is_planned_alone() -> Result<()> {
        let root = tempfile::tempdir()?;
        let tree = root.path().canonicalize()?.join("tree");
        let (pack, source) = pack_of_this_program(&tree)?;
        let path = source.join("crates/hgl_build_tool/src/test_pack/changed/fixture.rs");
        let text = fs::read_to_string(&path)?;
        let name = "earlier_in_discovery_order";
        let line = text
            .lines()
            .position(|line| line.starts_with(&format!("fn {name}()")))
            .ok_or("expected the fixture")?
            + 1;
        let mut files = ChangedFiles::new();
        let places = embedded::Places::from([(path, BTreeSet::from([line]))]);
        add_readers(&mut files, places);
        pack_cases_for_diff(&tree, &source, &pack, &surviving(b""), &files, usize::MAX)?;
        let Plan::Compared { cases, .. } = Plan::read(&tree)? else {
            panic!("expected a compared plan");
        };
        assert_eq!(
            cases,
            [PlannedCase {
                program: 0,
                name: format!("test_pack::changed::fixture::{name}"),
                group: Group::Edited,
            }]
        );
        Ok(())
    }

    /// #5637: a program that a change deletes, or moves and so deletes at its old path, has
    /// the planner ask for the test that reads it.
    #[test]
    fn a_removed_program_asks_for_the_test_that_reads_it() -> Result<()> {
        let reader = &inputs::READERS[0];
        let root = tempfile::tempdir()?;
        let tree = root.path().canonicalize()?.join("tree");
        let (mut pack, source) = pack_of_this_program(&tree)?;
        // This program has the name of the reader's, and does not list the reader.
        let named = Path::new("target/debug").join(reader.program);
        fs::rename(tree.join(&pack.programs[0].path), tree.join(&named))?;
        pack.programs[0].path = named;

        let old = ":100644 000000 aa 00 D\0\
                   crates/hgl_rust_driver/tests/goldens/recordings/recordings.hgl\0";
        let new = ":000000 100644 00 aa A\0crates/hgl_rust_driver/tests/moved.hgl\0";
        for raw in [old.to_owned(), format!("{old}{new}")] {
            let diff = content_paths(raw.as_bytes())?;
            let files = changed_files(&diff.present, &source, |_| unreachable!())?;
            let planned = pack_cases_for_diff(&tree, &source, &pack, &diff, &files, 0);
            let error = planned.unwrap_err().to_string();
            assert!(error.contains(&format!("{{{:?}}}", reader.test)), "{error}");
        }
        // Nothing else of such a change does.
        let diff = content_paths(new.as_bytes())?;
        pack_cases_for_diff(&tree, &source, &pack, &diff, &ChangedFiles::new(), 0)
    }

    /// #5287: a source file without tests, alone and with an edited test.
    #[test]
    fn a_source_change_plans_the_tests_of_its_crate_nearest_first() -> Result<()> {
        let root = tempfile::tempdir()?;
        let tree = root.path().canonicalize()?.join("tree");
        let (pack, source) = pack_of_this_program(&tree)?;
        let plan = |paths: &[u8], limit| {
            let files = changed_files(paths, &source, |_| Ok(b"@@ -0,0 +1,6 @@\n".to_vec()))?;
            pack_cases_for_diff(&tree, &source, &pack, &surviving(paths), &files, limit)?;
            let Plan::Compared {
                cases,
                beyond_count,
                ..
            } = Plan::read(&tree)?
            else {
                panic!("expected a compared plan");
            };
            Ok::<_, Box<dyn std::error::Error>>((cases, beyond_count))
        };
        let changed = b"crates/hgl_build_tool/src/release/audit/paths.rs\0";
        let (all, left_out) = plan(changed, usize::MAX)?;
        assert_eq!(left_out, 0);
        assert!(all.iter().all(|case| matches!(case.group, Group::Crate(_))));
        let near = |prefix: &str| {
            let (first, rest) =
                all.split_at(all.partition_point(|case| case.name.starts_with(prefix)));
            assert!(!first.is_empty());
            assert!(rest.iter().all(|case| !case.name.starts_with(prefix)));
            first.len()
        };
        let module = near("release::audit::paths::");
        let parent = near("release::audit::");
        let family = near("release::");
        assert!(module < parent && parent < family && family < all.len());
        assert!(
            !all.iter()
                .any(|case| case.name.ends_with("fixture::ignored"))
        );

        let (nearest, left_out) = plan(changed, 3)?;
        assert_eq!(nearest, all[..3]);
        assert_eq!(left_out, all.len() - 3);
        assert!(plan(changed, 0)?.0.is_empty());

        let edited = b"crates/hgl_build_tool/src/test_pack/changed/fixture_second.rs\0";
        let (tests_alone, _) = plan(edited, 0)?;
        assert_eq!(tests_alone.len(), 1);
        assert_eq!(plan(edited, usize::MAX)?.0, tests_alone);
        let (both, _) = plan(&[changed.as_slice(), edited].concat(), 2)?;
        assert_eq!(both[..1], tests_alone);
        assert_eq!(both[1..], all[..2]);
        Ok(())
    }

    #[test]
    fn a_compared_pack_with_a_missing_or_unreadable_plan_fails() -> Result<()> {
        let root = tempfile::tempdir()?;
        let tree = root.path().join("tree");
        fs::create_dir_all(tree.join("target/debug"))?;
        let pack = pack_without_harnesses();
        fs::write(
            tree.join(CHANGED_PATHS),
            b"crates/sample/tests/selected.rs\0",
        )?;
        assert!(run(root.path(), &pack).is_err());
        fs::write(tree.join(PLAN), b"invalid JSON")?;
        assert!(run(root.path(), &pack).is_err());
        Ok(())
    }
}
