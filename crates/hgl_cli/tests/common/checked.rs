//! Checked documents: Markdown that shows HGL, and the commands that run
//! it with their output, kept true by the tests.
//!
//! A checked document is a Markdown file and the directory of `.hgl`
//! sources it explains, a [`Checked`] pair. The document is its own
//! declaration: there is no manifest and no file of expected output.
//! `docs/examples.md` gives the contract for authors; in short:
//!
//! * a `console` fence holds `$ hgl ARGS` lines, each followed by the
//!   standard output it prints, after a `? N` line where its exit status
//!   is N and not 0. It is run in a copy of the source directory
//!   ([`run_commands`]), and the place of each rejection case it lists is
//!   compared with the source ([`shown_places`]). An example leaves out the
//!   line number of a rejection case ([`Document::as_shown`]);
//! * an `hgl` fence is consecutive lines of one of the sources
//!   ([`shown_code`]);
//! * a fence marked `no-run` is shown only;
//! * a rule ID the text cites is defined in the pinned specification or
//!   core, and links to the chapter that defines it ([`links`]);
//! * an example's README has the sections `Problem`, `Features`, `How it
//!   works` and `Run it`, and shows a successful run on a target
//!   ([`example_sections`]);
//! * `examples/README.md` links each example once, under a feature-area
//!   heading ([`index`]);
//! * the code each table row of the cheat sheet's pages begins with is in
//!   its sources, and a row says "not yet" where it is only in what the
//!   release refuses ([`table_code`]).
//!
//! Every check gives the problems it found, each as `path:line: what`;
//! none is a pass. `documents.rs` runs all but [`run_commands`] for
//! every checked document, with `cargo test --workspace`;
//! `hgraph/documents.rs` runs that, which needs hgraph's C++ SDK, one test
//! for each document.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command as Process, ExitStatus};

use hgl_driver::case_outcome::Status;
use hgl_driver::case_results::{CaseResult, Cause};
use hgl_driver::source::parse_program_as_written;
use hgl_driver::tree::SourcePath;
use hgl_manifest::Manifest;
use hgl_parser::ast::{AstNode, TestDecl};
use hgl_runner::{CaseKind, CaseSelection, CaseSite, Place, WrittenCase};
use pulldown_cmark::{CodeBlockKind, Event, Tag, TagEnd};
use walkdir::WalkDir;

use super::common::{TestRun, copy_directory, test_paths, test_run, workspace};
use super::markdown::{markdown, markdown_in, read_text};
use super::rules::{rule_parts, rule_shaped, rules_defined};

/// The sections of an example's README, in order: each a level-two
/// heading.
pub const EXAMPLE_SECTIONS: [&str; 4] = ["Problem", "Features", "How it works", "Run it"];

/// A checked document: a Markdown file and the directory of `.hgl`
/// sources it explains.
///
/// An example is `examples/NAME/README.md` with `examples/NAME`
/// ([`Checked::example`]). A document elsewhere names its own
/// directory, as release notes do: `docs/releases/VERSION.md` with
/// `docs/releases/VERSION`.
#[derive(Clone, Debug)]
pub struct Checked {
    /// The Markdown file.
    pub document: PathBuf,
    /// The directory of the sources it shows and runs.
    pub sources: PathBuf,
}

impl Checked {
    /// The pair of `document` and `sources`, each a path relative to the
    /// workspace root or an absolute one.
    pub fn new(document: impl AsRef<Path>, sources: impl AsRef<Path>) -> Checked {
        // `join` keeps an absolute path as it is.
        Checked {
            document: workspace().join(document),
            sources: workspace().join(sources),
        }
    }

    /// The pair of an example directory: its `README.md` and itself.
    pub fn example(directory: impl AsRef<Path>) -> Checked {
        let directory = directory.as_ref();
        Checked::new(directory.join("README.md"), directory)
    }

    /// The document as a path relative to the workspace, with `/`:
    /// `examples/pricing/README.md`.
    pub fn name(&self) -> String {
        relative_name(&self.document)
    }
}

/// Every checked document of the workspace: each example's README, each
/// release note and the cheat sheet.
pub fn checked_documents() -> Vec<Checked> {
    let mut documents: Vec<Checked> = example_directories().iter().map(Checked::example).collect();
    documents.extend(release_notes());
    documents.push(cheat_sheet());
    documents
}

/// The cheat sheet, with the sources its tables take their code from.
pub fn cheat_sheet() -> Checked {
    Checked::new("docs/cheat-sheet.md", "docs/cheat-sheet")
}

/// The pages of the cheat sheet: its index, and the page of each topic.
/// [`checked_documents`] has the index alone, so that the sources, which
/// all pages share, run once.
pub fn cheat_sheet_pages() -> Vec<Checked> {
    pages(&cheat_sheet())
}

/// The document of `checked` and each `.md` in the directory of its
/// sources, in name order, each paired with those sources.
pub fn pages(checked: &Checked) -> Vec<Checked> {
    let topics = markdown_in(&checked.sources)
        .into_iter()
        .map(|page| Checked::new(page, &checked.sources));
    std::iter::once(checked.clone()).chain(topics).collect()
}

/// Each release note, `docs/releases/VERSION.md`, with its programs in
/// `docs/releases/VERSION/`, in name order (docs/releases.md).
pub fn release_notes() -> Vec<Checked> {
    let root = workspace().join("docs/releases");
    markdown_in(&root)
        .into_iter()
        .map(|note| {
            // `with_extension("")` drops `.md`: the note's directory.
            let sources = note.with_extension("");
            Checked::new(note, sources)
        })
        .collect()
}

/// The checked document whose [`Checked::name`] is `name`, with its
/// sources: none where no checked document has that name.
pub fn checked_document(name: &str) -> Option<Checked> {
    checked_documents()
        .into_iter()
        .find(|checked| checked.name() == name)
}

/// The problems with the SDK tests of `documents`: each needs a test in
/// `registered`, pairs of a test's name and the document it runs, and
/// that test must be ignored, for the SDK job runs only the ignored
/// tests. `ignored` is what the test program prints for `--list
/// --ignored --format terse`: a line `path::name: test` for each.
pub fn unregistered(
    documents: &[Checked],
    registered: &[(&str, &str)],
    ignored: &str,
) -> Vec<String> {
    let is_ignored = |test: &str| {
        ignored.lines().any(|line| {
            line.strip_suffix(": test")
                .is_some_and(|path| path == test || path.ends_with(&format!("::{test}")))
        })
    };
    let mut problems = Vec::new();
    for name in documents.iter().map(Checked::name) {
        match registered.iter().find(|(_, document)| *document == name) {
            None => problems.push(format!("{name}: no SDK test runs its commands")),
            Some((test, _)) if !is_ignored(test) => problems.push(format!(
                "{name}: its SDK test `{test}` is not ignored, and the SDK job runs only \
                 ignored tests"
            )),
            Some(_) => {}
        }
    }
    problems
}

/// The examples' index, `examples/README.md`.
pub fn examples_index() -> PathBuf {
    workspace().join("examples/README.md")
}

/// Each directory of `examples/`, in name order: one example each.
pub fn example_directories() -> Vec<PathBuf> {
    let root = workspace().join("examples");
    let entries = fs::read_dir(&root)
        .unwrap_or_else(|error| panic!("cannot list {}: {error}", root.display()));
    let mut directories: Vec<PathBuf> = entries
        .map(|entry| entry.expect("a directory entry").path())
        .filter(|path| path.is_dir())
        .collect();
    // read_dir promises no order; sorting keeps failure messages stable.
    directories.sort();
    directories
}

/// What a fence shows: its language, the first word of its info string.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Language {
    /// `hgl`: lines of a source file.
    Hgl,
    /// `console`: commands and their output.
    Console,
    /// Anything else, which is not checked.
    Other,
}

/// A fenced code block of a document.
#[derive(Debug)]
struct Fence {
    /// Its language.
    language: Language,
    /// The words of its info string after the language.
    words: Vec<String>,
    /// What it holds, a line break ending each line.
    text: String,
    /// The line of the document its first line is on.
    line: usize,
    /// The level-two heading it is under, if any.
    section: Option<String>,
}

impl Fence {
    /// Whether it is shown only: marked `no-run`.
    fn shown_only(&self) -> bool {
        self.words == ["no-run"]
    }
}

/// A heading of a document.
#[derive(Debug)]
struct Heading {
    /// 1 for `#`, 2 for `##`, and so on.
    level: usize,
    /// Its text.
    text: String,
    /// Its line.
    line: usize,
}

/// A link of a document.
#[derive(Debug)]
struct Link {
    /// Where it goes.
    destination: String,
    /// Its line.
    line: usize,
    /// The level-two heading it is under, if any.
    section: Option<String>,
}

/// A word of a document's prose that has the form of a rule ID.
#[derive(Debug)]
struct Citation {
    /// The word: `TYPE-11`.
    rule: String,
    /// Where the link it is part of goes, if it is part of one.
    link: Option<String>,
    /// Its line.
    line: usize,
}

/// A document, read and parsed.
#[derive(Debug)]
pub struct Document {
    /// The document as a path relative to the workspace, for messages.
    name: String,
    /// The file's path, against which fragment-only links resolve.
    path: PathBuf,
    /// The directory it is in, against which its links resolve.
    directory: PathBuf,
    /// The directory of its sources.
    sources: PathBuf,
    fences: Vec<Fence>,
    headings: Vec<Heading>,
    links: Vec<Link>,
    citations: Vec<Citation>,
    rows: Vec<Row>,
}

impl Document {
    /// Reads and parses the document of `checked`.
    pub fn read(checked: &Checked) -> Document {
        let text = read_text(&checked.document);
        let mut document = Document {
            name: relative_name(&checked.document),
            path: checked.document.clone(),
            directory: checked
                .document
                .parent()
                .expect("a document is in a directory")
                .to_path_buf(),
            sources: checked.sources.clone(),
            fences: Vec::new(),
            headings: Vec::new(),
            links: Vec::new(),
            citations: Vec::new(),
            rows: Vec::new(),
        };
        document.parse(&text);
        document
    }

    /// Whether it is an example's README, which stands among its sources
    /// ([`Checked::example`]). Release notes stand beside theirs.
    fn is_example(&self) -> bool {
        self.directory == self.sources
    }

    /// Compares shown output with output normalized by [`Self::as_shown`].
    /// Example READMEs can omit whole lines with `...`.
    pub fn matches_output(&self, shown: &str, printed: &str) -> bool {
        if self.is_example() {
            output_matches(shown, printed)
        } else {
            shown == printed
        }
    }

    /// What `hgl` printed, `output`, as this document is to show it: exactly,
    /// but for an example with no line number in a rejection case, so that
    /// moving a declaration leaves its README as it is.
    pub fn as_shown(&self, output: &str) -> String {
        output
            .split_inclusive('\n')
            .map(|line| {
                for status in ["passed   ", "FAILED   "] {
                    let kind = format!("{status}rejection   ");
                    if let Some(case) = line.strip_prefix(&kind) {
                        return kind + &self.shown_case(case);
                    }
                }
                line.to_owned()
            })
            .collect()
    }

    /// The identity `case` of a rejection case (TST-15) as this document is
    /// to show it: `FILE NAME` for `FILE:LINE NAME` in an example.
    fn shown_case(&self, case: &str) -> String {
        if self.is_example()
            && let Some((file, rest)) = case.split_once(".hgl:")
        {
            let name = rest.trim_start_matches(|digit: char| digit.is_ascii_digit());
            if name.len() < rest.len() && name.starts_with(' ') {
                return format!("{file}.hgl{name}");
            }
        }
        case.to_owned()
    }

    /// Destinations in source order, including the rule index's chapters.
    pub fn destinations(&self, section: &str) -> impl Iterator<Item = &str> {
        self.links
            .iter()
            .filter(move |link| link.section.as_deref() == Some(section))
            .map(|link| link.destination.as_str())
    }

    /// Collect the headings, fences, links, citations and table rows together.
    fn parse(&mut self, text: &str) {
        let mut cell = None;
        let mut section: Option<String> = None;
        // What is being read: a heading's text, a fence, a link's target.
        let mut heading: Option<(usize, String, usize)> = None;
        let mut fence: Option<Fence> = None;
        let mut link: Option<String> = None;
        for (event, range, line) in markdown(text) {
            match event {
                Event::Start(Tag::TableRow) => {
                    cell = Some(0);
                    self.rows.push(Row {
                        line,
                        ..Row::default()
                    });
                }
                Event::End(TagEnd::TableCell) => cell = cell.map(|n| n + 1),
                Event::End(TagEnd::TableRow) => cell = None,
                Event::Start(Tag::Heading { level, .. }) => {
                    heading = Some((level as usize, String::new(), line));
                }
                Event::End(TagEnd::Heading(_)) => {
                    let (level, text, line) = heading.take().expect("a heading ends once begun");
                    if level == 2 {
                        section = Some(text.clone());
                    }
                    self.headings.push(Heading { level, text, line });
                }
                Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))) => {
                    let mut words = info.split_whitespace().map(str::to_owned);
                    let language = match words.next().as_deref() {
                        Some("hgl") => Language::Hgl,
                        Some("console") => Language::Console,
                        _ => Language::Other,
                    };
                    fence = Some(Fence {
                        language,
                        words: words.collect(),
                        text: String::new(),
                        // The content starts on the line after the fence.
                        line: line + 1,
                        section: section.clone(),
                    });
                }
                Event::End(TagEnd::CodeBlock) => {
                    // An indented code block begins no fence and ends none.
                    if let Some(fence) = fence.take() {
                        self.fences.push(fence);
                    }
                }
                Event::Start(Tag::Link { dest_url, .. }) => {
                    self.links.push(Link {
                        destination: dest_url.to_string(),
                        line,
                        section: section.clone(),
                    });
                    link = Some(dest_url.to_string());
                }
                Event::End(TagEnd::Link) => link = None,
                Event::Text(words) | Event::Code(words) => {
                    if let Some(fence) = &mut fence {
                        fence.text.push_str(&words);
                        continue;
                    }
                    if let Some((_, text, _)) = &mut heading {
                        text.push_str(&words);
                    }
                    if let Some(column) = cell {
                        let row = self.rows.last_mut().unwrap();
                        if column == 0 && text[range].starts_with('`') {
                            row.code.push(words.to_string());
                        }
                        row.text.push_str(&words);
                    }
                    for rule in rule_shaped(&words) {
                        self.citations.push(Citation {
                            rule: rule.to_owned(),
                            link: link.clone(),
                            line,
                        });
                    }
                }
                _ => {}
            }
        }
    }

    /// The fences of a language that are checked: those with no word
    /// after the language. One marked `no-run` is shown only, and one
    /// with another word is a problem [`shown_code`] reports.
    fn checked_fences(&self, language: Language) -> impl Iterator<Item = &Fence> {
        self.fences
            .iter()
            .filter(move |fence| fence.language == language && fence.words.is_empty())
    }

    /// `name:line: message`.
    fn at(&self, line: usize, message: impl std::fmt::Display) -> String {
        format!("{}:{line}: {message}", self.name)
    }
}

/// `path` with `/` between its parts on every platform.
fn slash_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// A path as messages show it: relative to the workspace, with `/`.
fn relative_name(path: &Path) -> String {
    let Ok(relative) = path.strip_prefix(workspace()) else {
        return path.display().to_string();
    };
    slash_path(relative)
}

/// Lines without the indentation they all share, blank lines as empty.
fn without_common_indentation<'a>(lines: &[&'a str]) -> Vec<&'a str> {
    let indent = lines
        .iter()
        .filter(|line| !line.trim().is_empty())
        .map(|line| line.len() - line.trim_start().len())
        .min()
        .unwrap_or(0);
    lines
        .iter()
        .map(|line| {
            if line.trim().is_empty() {
                ""
            } else {
                &line[indent..]
            }
        })
        .collect()
}

/// Every `.hgl` file under `directory`, with its lines.
fn source_files(directory: &Path) -> Vec<(PathBuf, String)> {
    files_that(directory, |path| {
        path.extension().is_some_and(|found| found == "hgl")
    })
}

/// Each file under `directory` that `wanted` takes, with its lines.
fn files_that(directory: &Path, wanted: impl Fn(&Path) -> bool) -> Vec<(PathBuf, String)> {
    WalkDir::new(directory)
        .sort_by_file_name()
        .into_iter()
        .map(|entry| entry.expect("a directory entry").into_path())
        .filter(|path| wanted(path))
        .map(|path| {
            let text = read_text(&path);
            (path, text)
        })
        .collect()
}

/// Item 3, shown code, and the words of every fence: an `hgl` fence not
/// marked `no-run` is consecutive lines of one `.hgl` file of the
/// sources, compared without the indentation they share; a fence of
/// `hgl` or `console` has no word after its language but `no-run`.
pub fn shown_code(document: &Document) -> Vec<String> {
    let mut problems = Vec::new();
    for fence in &document.fences {
        if fence.language != Language::Other && !fence.words.is_empty() && !fence.shown_only() {
            problems.push(document.at(
                fence.line - 1,
                format!(
                    "a fence takes `no-run` and no other word after its language, not `{}`",
                    fence.words.join(" ")
                ),
            ));
        }
    }
    let sources = source_files(&document.sources);
    for fence in document.checked_fences(Language::Hgl) {
        let shown: Vec<&str> = fence.text.lines().collect();
        let shown = without_common_indentation(&shown);
        let found = sources.iter().any(|(_, text)| {
            let lines: Vec<&str> = text.lines().collect();
            lines
                .windows(shown.len().max(1))
                .any(|window| without_common_indentation(window) == shown)
        });
        if !found {
            problems.push(document.at(
                fence.line,
                format!(
                    "this `hgl` fence is not consecutive lines of a source in {}: put the \
                     code in the sources, or, where the text says it is rejected, mark the \
                     fence `hgl no-run`",
                    relative_name(&document.sources)
                ),
            ));
        }
    }
    problems
}

/// Item 1, places: each rejection case that a `console` fence lists as
/// `FILE:LINE NAME`, or in an example as `FILE NAME`, is one the runner
/// finds in the document's sources.
pub fn shown_places(document: &Document) -> Vec<String> {
    let roots = [SourcePath::given(document.sources.clone())];
    let parsed = parse_program_as_written(&roots, Default::default(), false).expect("sources");
    let found: Vec<String> =
        hgl_runner::rejection_identities(&parsed.sources, &parsed.files, &parsed.diagnostics)
            .iter()
            .map(|case| document.shown_case(case))
            .collect();
    let mut problems = Vec::new();
    for fence in document.checked_fences(Language::Console) {
        for (offset, line) in fence.text.lines().enumerate() {
            // A test's identity, `module.path::name`, has no space.
            if let Some(case) = line.strip_prefix("passed   rejection   ")
                && case.contains(' ')
                // Paths compare by component, so a `./` makes no difference.
                && !found.iter().any(|found| Path::new(found) == document.sources.join(case))
            {
                let problem = format!("`{case}` is no rejection case of the sources: {found:?}");
                problems.push(document.at(fence.line + offset, problem));
            }
        }
    }
    problems
}

/// A command of a `console` fence: what follows `$ hgl`, the status it
/// is to exit with, and what it is to print.
#[derive(Debug)]
pub struct Command {
    /// The command as the document writes it, after `$ `.
    pub text: String,
    /// The arguments after `hgl`, split as a POSIX shell splits them.
    pub arguments: Vec<String>,
    /// The exit status: 0, or the N of a `? N` line.
    pub status: i32,
    /// Its standard output, as [`Document::as_shown`] gives it.
    pub output: String,
    /// The line of the document its `$` is on.
    pub line: usize,
    /// The level-two heading its fence is under, if any.
    pub section: Option<String>,
}

impl Command {
    /// Whether it runs the program on a target and succeeds: `hgl run`,
    /// or `hgl test` with `--target` whose output shows at least one
    /// executable case passed, exiting with 0. A request for help and a
    /// debug build, which starts nothing, run no program, and a test run
    /// that selects no executable case runs none.
    pub fn runs_on_a_target(&self) -> bool {
        let has = |option: &str| {
            self.arguments
                .iter()
                .any(|argument| argument == option || argument.starts_with(&format!("{option}=")))
        };
        let runs = match self.arguments.first().map(String::as_str) {
            Some("run") => true,
            Some("test") => has("--target") && self.shows_passed_executable_case(),
            _ => false,
        };
        runs && self.status == 0 && !has("--help") && !has("-h") && !has("--debug-build")
    }

    /// A passing case line or a positive passed count shows a case ran.
    fn shows_passed_executable_case(&self) -> bool {
        if self
            .output
            .lines()
            .any(|line| line.starts_with("passed   executable  "))
        {
            return true;
        }
        self.output
            .lines()
            .filter_map(|line| line.strip_prefix("executable cases: "))
            .filter_map(|counts| counts.split_once(" passed"))
            .filter_map(|(passed, _)| passed.parse::<u64>().ok())
            .any(|passed| passed > 0)
    }
}

/// Item 1's commands, read from each `console` fence not marked
/// `no-run`, or the problems that make them unreadable: a line before
/// the first `$`, a command that is not `hgl`, a `? N` with no number.
pub fn commands(document: &Document) -> Result<Vec<Command>, Vec<String>> {
    let mut commands = Vec::new();
    let mut problems = Vec::new();
    for fence in document.checked_fences(Language::Console) {
        // The command whose output is being read.
        let mut current: Option<Command> = None;
        for (index, text) in fence.text.lines().enumerate() {
            let line = fence.line + index;
            if let Some(command) = text.strip_prefix("$ ") {
                // `extend` with an `Option` adds the command there is.
                commands.extend(current.take());
                let words = shlex::split(command).unwrap_or_default();
                let Some(("hgl", arguments)) = words
                    .split_first()
                    .map(|(program, arguments)| (program.as_str(), arguments))
                else {
                    problems
                        .push(document.at(line, format!("`{command}` is not a command of `hgl`")));
                    break;
                };
                current = Some(Command {
                    text: command.to_owned(),
                    arguments: arguments.to_vec(),
                    status: 0,
                    output: String::new(),
                    line,
                    section: fence.section.clone(),
                });
                continue;
            }
            let Some(command) = &mut current else {
                problems.push(document.at(line, "a `console` fence begins with `$ hgl`"));
                break;
            };
            if line == command.line + 1
                && let Some(status) = text.strip_prefix("? ")
            {
                match status.parse() {
                    Ok(status) => command.status = status,
                    Err(_) => problems
                        .push(document.at(line, format!("`? {status}` names no exit status"))),
                }
                continue;
            }
            command.output.push_str(text);
            command.output.push('\n');
        }
        commands.extend(current);
    }
    if problems.is_empty() {
        Ok(commands)
    } else {
        Err(problems)
    }
}

/// Formats a process exit status identically across hosts when it ended
/// with a status code, falling back to [`ExitStatus`]'s platform display
/// when it did not (for example, when a signal stopped it).
fn exit_status_text(status: ExitStatus) -> String {
    match status.code() {
        Some(code) => format!("status {code}"),
        None => status.to_string(),
    }
}

/// Matches shown output line for line, with each standalone `...`
/// standing for zero or more whole lines.
fn output_matches(shown: &str, printed: &str) -> bool {
    if !shown.lines().any(|line| line == "...") {
        return shown == printed;
    }

    let shown: Vec<_> = shown.lines().collect();
    let printed: Vec<_> = printed.lines().collect();
    let mut blocks = shown.split(|line| *line == "...");
    let first = blocks.next().expect("a block before the first ellipsis");
    let last = blocks.next_back().expect("a block after the last ellipsis");
    let Some(mut remaining) = printed
        .strip_prefix(first)
        .and_then(|lines| lines.strip_suffix(last))
    else {
        return false;
    };
    // Take the earliest match for each block, leaving as many lines as
    // possible for the blocks still to come.
    for block in blocks.filter(|block| !block.is_empty()) {
        let Some(start) = remaining
            .windows(block.len())
            .position(|lines| lines == block)
        else {
            return false;
        };
        remaining = &remaining[start + block.len()..];
    }
    true
}

/// Item 1: runs each command of the document's `console` fences with
/// the built `hgl`, in a copy of its sources made in `scratch`, which
/// should be empty: the sources themselves are not written. A command
/// that exits with another status or prints other output than the
/// document shows ([`Document::as_shown`]) is a problem.
pub fn run_commands(document: &Document, scratch: &Path) -> Vec<String> {
    let commands = match commands(document) {
        Ok(commands) => commands,
        Err(problems) => return problems,
    };
    copy_directory(&document.sources, scratch);
    let mut problems = Vec::new();
    for command in commands {
        let ran = Process::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"))
            .args(&command.arguments)
            .current_dir(scratch)
            .output()
            .expect("the hgl binary runs");
        let output = String::from_utf8_lossy(&ran.stdout).replace("\r\n", "\n");
        let output = document.as_shown(&output);
        if ran.status.code() != Some(command.status) {
            problems.push(document.at(
                command.line,
                format!(
                    "`{}` exited with {}, and the document shows {}\n{output}{}",
                    command.text,
                    exit_status_text(ran.status),
                    command.status,
                    String::from_utf8_lossy(&ran.stderr)
                ),
            ));
        }
        if !document.matches_output(&command.output, &output) {
            problems.push(document.at(
                command.line,
                format!(
                    "`{}` printed other output than the document shows\n\
                     printed:\n{output}shown:\n{}",
                    command.text, command.output
                ),
            ));
        }
    }
    problems
}

/// Item 4, and the document's own links: each word of its prose that has
/// the form of a rule ID of a family the pinned documents define is a
/// rule they define, and is the text of a link to the chapter that
/// defines it; each link to a path resolves.
pub fn links(document: &Document) -> Vec<String> {
    let defined = rules_defined();
    let families: BTreeSet<&str> = defined
        .keys()
        .filter_map(|rule| rule_parts(rule).map(|(family, _)| family))
        .collect();
    let mut problems = Vec::new();
    for citation in &document.citations {
        let rule = &citation.rule;
        let Some((family, _)) = rule_parts(rule) else {
            continue;
        };
        if !families.contains(family) {
            continue;
        }
        let Some(chapter) = defined.get(rule) else {
            problems.push(document.at(
                citation.line,
                format!("{rule} is not a rule of the pinned specification or core"),
            ));
            continue;
        };
        let url = chapter_url(chapter);
        match &citation.link {
            Some(link) if *link == url => {}
            Some(link) => problems.push(document.at(
                citation.line,
                format!("{rule} links to {link}, and is defined in {url}"),
            )),
            None => problems.push(document.at(
                citation.line,
                format!("{rule} is cited with no link: write [{rule}]({url})"),
            )),
        }
    }
    problems.extend(check_doc_links(document, &BTreeMap::new()));
    problems
}

/// Where the chapter `chapter`, a path under `spec/` of the workspace,
/// is read on GitHub: `spec/hgl_spec/spec/language/types-and-values.md`
/// is `https://github.com/hhenson/hgl_spec/blob/main/spec/language/types-and-values.md`.
fn chapter_url(chapter: &Path) -> String {
    let path = slash_path(chapter.strip_prefix("spec").unwrap());
    let (repository, rest) = path.split_once('/').unwrap();
    format!("https://github.com/hhenson/{repository}/blob/main/{rest}")
}

/// The path of a link to a file or a directory relative to the
/// document, without its `#fragment`; none for a URL or a fragment alone.
fn local_path(destination: &str) -> Option<&str> {
    let path = destination.split('#').next().unwrap_or_default();
    let remote = path.contains("://") || path.starts_with("mailto:");
    (!remote && !path.is_empty()).then_some(path)
}

/// Item 5: an example's README is a title, a level-one heading, and the
/// level-two sections [`EXAMPLE_SECTIONS`], in order and no others; its
/// `Run it` shows a command that runs on a target and succeeds
/// ([`Command::runs_on_a_target`]).
pub fn example_sections(document: &Document) -> Vec<String> {
    let mut problems = Vec::new();
    match document.headings.first() {
        Some(title) if title.level == 1 => {}
        _ => problems.push(document.at(1, "an example's README begins with its title, `# ...`")),
    }
    let sections: Vec<&str> = document
        .headings
        .iter()
        .filter(|heading| heading.level == 2)
        .map(|heading| heading.text.as_str())
        .collect();
    if sections != EXAMPLE_SECTIONS {
        problems.push(document.at(
            1,
            format!(
                "an example's sections are {EXAMPLE_SECTIONS:?}, and this one's are {sections:?}"
            ),
        ));
    }
    match commands(document) {
        Ok(commands) => {
            let shown = commands.iter().any(|command| {
                command.section.as_deref() == Some("Run it") && command.runs_on_a_target()
            });
            if !shown {
                problems.push(document.at(
                    1,
                    "`Run it` shows no command that runs on a target and succeeds: \
                     `hgl run` or `hgl test --target hgraph`, exiting with 0",
                ));
            }
        }
        Err(found) => problems.extend(found),
    }
    problems
}

/// Item 6: the index, `index`, links each of `examples`, the example
/// directories, once, under a level-two heading, a feature area; every
/// link it has to a path resolves.
pub fn index(index: &Path, examples: &[PathBuf]) -> Vec<String> {
    let directory = index.parent().expect("the index is in a directory");
    let document = Document::read(&Checked::new(index, directory));
    let mut problems = check_doc_links(&document, &BTreeMap::new());
    let mut listed: BTreeMap<PathBuf, usize> = BTreeMap::new();
    for link in &document.links {
        let Some(path) = local_path(&link.destination) else {
            continue;
        };
        let Ok(target) = directory.join(path).canonicalize() else {
            continue;
        };
        if !examples
            .iter()
            .any(|example| example.canonicalize().ok() == Some(target.clone()))
        {
            continue;
        }
        if link.section.is_none() {
            problems.push(document.at(
                link.line,
                format!(
                    "`{}` is not under a feature area's heading",
                    link.destination
                ),
            ));
        }
        *listed.entry(target).or_default() += 1;
    }
    for example in examples {
        let count = example
            .canonicalize()
            .ok()
            .and_then(|example| listed.get(&example).copied())
            .unwrap_or(0);
        if count != 1 {
            problems.push(document.at(
                1,
                format!(
                    "{} is linked {count} times, and is to be linked once",
                    relative_name(example)
                ),
            ));
        }
    }
    problems
}

/// Whether `hgl test` accepts the document's sources: it exits 0, or 2
/// where it ran no test, as with no target it runs none. A rejection
/// case, `# expect-error`, is part of what it accepts.
pub fn sources_accepted(checked: &Checked) -> Vec<String> {
    let sources = checked.sources.display().to_string();
    let ran = Process::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"))
        .args(["test", &sources])
        .output()
        .expect("the hgl binary runs");
    if matches!(ran.status.code(), Some(0 | 2)) {
        Vec::new()
    } else {
        vec![format!(
            "{}: `hgl test` rejects the sources ({})\n{}{}",
            relative_name(&checked.sources),
            exit_status_text(ran.status),
            String::from_utf8_lossy(&ran.stdout),
            String::from_utf8_lossy(&ran.stderr)
        )]
    }
}

/// How the name of a source begins that holds what the release refuses
/// or cannot run: `not_yet_checked.hgl`.
const NOT_YET: &str = "not_yet_";

/// A row of a table of a document.
#[derive(Default, Debug)]
struct Row {
    /// The code spans of its first cell.
    code: Vec<String>,
    /// All its text.
    text: String,
    /// Its line.
    line: usize,
}

/// Whether `code` stands in `source` as whole words, so that `day` is
/// not found in `days`.
fn stands_in(source: &str, code: &str) -> bool {
    let word = |character: Option<char>| {
        character.is_some_and(|character| character.is_alphanumeric() || character == '_')
    };
    source.match_indices(code).any(|(start, _)| {
        let before = source[..start].chars().next_back();
        let after = source[start + code.len()..].chars().next();
        !(word(before) && word(code.chars().next())
            || word(after) && word(code.chars().next_back()))
    })
}

/// The cheat sheet's own check: each code span in the first cell of a
/// table row is in a source, the line breaks and indentation of either
/// aside, and a row says "not yet" where, and only where, its code is in
/// no source but those named `not_yet_*.hgl`.
pub fn table_code(checked: &Checked) -> Vec<String> {
    let one_line = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let (not_yet, held): (Vec<_>, Vec<_>) = source_files(&checked.sources)
        .into_iter()
        // A row may show a setting of the manifest.
        .chain(files_that(&checked.sources, |path| {
            path.ends_with("hgl.toml")
        }))
        .map(|(path, text)| (path, one_line(&text)))
        .partition(|(path, _)| is_not_yet(path));
    let shown_in = |sources: &[(PathBuf, String)], code: &str| {
        sources.iter().any(|(_, text)| stands_in(text, code))
    };
    let mut problems = Vec::new();
    for row in Document::read(checked).rows {
        let says_not_yet = row.text.to_lowercase().contains("not yet");
        let mut refused = false;
        for code in row.code.iter().map(|code| one_line(code)) {
            let problem = if shown_in(&held, &code) {
                continue;
            } else if !shown_in(&not_yet, &code) {
                "is in no source"
            } else if says_not_yet {
                refused = true;
                continue;
            } else {
                "is refused, and its row does not say \"not yet\""
            };
            problems.push(format!(
                "{}:{}: `{code}` {problem}",
                checked.name(),
                row.line
            ));
        }
        if says_not_yet && !refused {
            problems.push(format!(
                "{}:{}: the row says \"not yet\", and none of its code is in a source named \
                 `{NOT_YET}*.hgl`",
                checked.name(),
                row.line
            ));
        }
    }
    problems
}

/// The tests of an example that none of the commands in its README runs, each as
/// its source and name. A change that edits one relies on the commands for it
/// (#5379).
pub fn tests_not_run(document: &Document) -> Vec<String> {
    let commands = match commands(document) {
        Ok(commands) => commands,
        Err(problems) => return problems,
    };
    let kinds: Vec<_> = commands
        .iter()
        .map(|command| tests_run_by(document, command))
        .collect();
    let run = [0, 1].map(|kind| kinds.iter().any(|kinds| kinds[kind]));
    let roots = [SourcePath::given(document.sources.clone())];
    let parsed = parse_program_as_written(&roots, Default::default(), false).expect("sources");
    let mut problems = Vec::new();
    for file in parsed.files.iter().filter(|file| !file.compiler_supplied) {
        for test in file.root.descendants().filter_map(TestDecl::cast) {
            if let Some(name) = test.name()
                && !run[usize::from(test.is_integration())]
            {
                problems.push(format!(
                    "{}: the test `{}` is run by no command of the document that takes all \
                     its sources",
                    parsed.sources.file(file.file).name(),
                    name.text()
                ));
            }
        }
    }
    problems
}

/// Whether `command` runs every unit test of the document, and whether it runs
/// every integration test. It is `hgl test` on a target over the whole folder: with
/// the root `.`, or with none where the document's `hgl.toml` names that root. An
/// option not known here may select fewer tests, so a command with one counts for
/// none.
fn tests_run_by(document: &Document, command: &Command) -> [bool; 2] {
    let mut arguments = command.arguments.iter().map(String::as_str);
    if arguments.next() != Some("test") || command.status != 0 {
        return [false; 2];
    }
    let mut roots = Vec::new();
    let mut target = false;
    let mut kinds = [true, false];
    while let Some(argument) = arguments.next() {
        match argument {
            "--target" => {
                target = true;
                arguments.next();
            }
            "--jobs" | "--optimise" | "--results-json" => {
                arguments.next();
            }
            "--integration" => kinds = [true, true],
            "--integration-only" => kinds = [false, true],
            option if option.starts_with('-') => return [false; 2],
            root => roots.push(PathBuf::from(root)),
        }
    }
    if roots.is_empty()
        && let Ok(project) = Manifest::read_project(&document.sources.join("hgl.toml"))
    {
        let Manifest { source, tests, .. } = project.manifest;
        roots.extend(source.into_iter().chain(tests).flatten());
    }
    let whole = roots.iter().any(|root| root == Path::new("."));
    if target && whole { kinds } else { [false; 2] }
}

/// Runs the tests of the sources of `checked` on hgraph, in a copy made
/// in `scratch`. Each passes, but those of a source named `not_yet_*.hgl`,
/// which the target declines: one that comes to run is a problem, so
/// that the document is corrected in the change that makes it run.
pub fn run_sources(checked: &Checked, scratch: &Path) -> Vec<String> {
    copy_directory(&checked.sources, scratch);
    let expected = match inventory_of(scratch, false, false) {
        Ok(inventory) => inventory
            .into_iter()
            .map(|(key, entry)| (key, entry.site))
            .collect(),
        Err(problem) => return vec![format!("{}: {problem}", checked.name())],
    };
    let ran = HglTest::of(
        test_run(scratch, Some("."), &["--target=hgraph".to_owned()]),
        scratch,
    );
    let mut problems = ran.problems(checked);
    problems.extend(ran.inventory_problems(expected, &[]));
    let passed =
        |row: &CaseResult| row.kind == CaseKind::Executable && row.outcome == Status::Passed;
    if !ran.rows.iter().any(passed) {
        problems.push("no test passed".to_owned());
    }
    ran.explain(checked, problems)
}

/// Runs `cases` of the sources of `checked` on hgraph, in a copy made in
/// `scratch`, and gives each that did not end as [`unexpected_results`] says.
/// A rejection case that a declaration owns has no name to select it by, and
/// each one in the files of `cases` runs (TST-14). The commands of the document
/// are not run. An example with a manifest runs as its project, so that its
/// natives have their providers (LIB-12, LIB-15).
pub fn run_cases(checked: &Checked, scratch: &Path, cases: &[WrittenCase]) -> Vec<String> {
    copy_directory(&checked.sources, scratch);
    // LIB-12: an example with a manifest keeps its providers beside `hgl.toml`,
    // so omit the source root for it. The cheat sheet's manifest is shown only.
    let manifest = checked.document != cheat_sheet().document && scratch.join("hgl.toml").is_file();
    let root = (!manifest).then_some(".");
    let inventory = match inventory_of(scratch, manifest, true) {
        Ok(inventory) => inventory,
        Err(problem) => return vec![format!("{}: {problem}", checked.name())],
    };
    let files: BTreeSet<_> = cases.iter().map(|case| case.place.file.clone()).collect();
    let files = Vec::from_iter(files);
    let mut arguments = test_paths(&files);
    let named: Vec<_> = cases
        .iter()
        .filter(|case| case.selection != CaseSelection::Always)
        .collect();
    let expected: HashMap<(CaseKind, Place), CaseSite> = if named.is_empty() {
        arguments.push("--rejections-only".to_owned());
        // TST-14, TST-17: `--rejections-only` runs every non-integration
        // rejection in the selected files (or in the whole project when none
        // are named).
        inventory
            .into_iter()
            .filter_map(|((kind, place), entry)| {
                let selected = kind == CaseKind::Rejection
                    && entry.selection != CaseSelection::Named { integration: true }
                    && (files.is_empty() || files.contains(&place.file));
                selected.then_some(((kind, place), entry.site))
            })
            .collect()
    } else {
        let names: BTreeSet<String> = named
            .iter()
            .filter_map(|case| inventory.get(&(case.kind, case.place.clone())))
            .map(|entry| format!("{}::{}", entry.site.module, entry.site.name))
            .collect();
        // Without a name, a run would select every test of the files.
        if names.is_empty() {
            let name = checked.name();
            return vec![format!("{name}: the sources list no such test")];
        }
        arguments.extend(names.iter().map(|name| format!("--test={name}")));
        // TST-14: declaration-owned cases always run in the selected files,
        // alongside the tests asked for by `--test`.
        inventory
            .into_iter()
            .filter_map(|((kind, place), entry)| {
                let selected = files.contains(&place.file)
                    && (entry.selection == CaseSelection::Always
                        || names.contains(&format!("{}::{}", entry.site.module, entry.site.name)));
                selected.then_some(((kind, place), entry.site))
            })
            .collect()
    };
    arguments.push("--target=hgraph".to_owned());
    let ran = HglTest::of(test_run(scratch, root, &arguments), scratch);
    let mut problems = ran.problems(checked);
    problems.extend(ran.inventory_problems(expected, cases));
    ran.explain(checked, problems)
}

/// `path` relative to `directory` (or its canonical path, or `.`), stripped of
/// any leading `.` and written with `/` on every platform.
fn relative_in(path: &Path, directory: &Path, canonical: Option<&Path>) -> Option<String> {
    let strip = |candidate: &Path| {
        let mut inside = canonical
            .and_then(|root| candidate.strip_prefix(root).ok())
            .or_else(|| candidate.strip_prefix(directory).ok())
            .or_else(|| candidate.strip_prefix(".").ok())?;
        while let Ok(trimmed) = inside.strip_prefix(".") {
            inside = trimmed;
        }
        Some(slash_path(inside))
    };
    strip(path).or_else(|| {
        if !path.is_absolute() {
            return None;
        }
        strip(&path.canonicalize().ok()?)
    })
}

/// A case found in a document's copied sources before `hgl test` runs.
struct InventoryCase {
    /// How `hgl test` selects the case (TST-14, TST-17).
    selection: CaseSelection,
    /// The case's module, name and normalized place (TST-15, SDOC-9).
    site: CaseSite,
}

/// The cases of the sources in `copy`, each with its selection and its site
/// relative to `copy`, using the same root resolution as `hgl test` (TST-14,
/// LIB-6, LIB-12, LIB-13). The name of a documentation example counts those of
/// its whole module (SDOC-9). No rejection case is checked for it (#5992).
fn inventory_of(
    copy: &Path,
    manifest: bool,
    integration: bool,
) -> Result<HashMap<(CaseKind, Place), InventoryCase>, String> {
    let roots = if manifest {
        hgl_cli::project_roots::test_roots(copy)?
    } else {
        vec![SourcePath::given(copy.to_owned())]
    };
    let parsed = parse_program_as_written(&roots, Default::default(), true)
        .map_err(|_| "the copied sources could not be read".to_owned())?;
    let selections: HashMap<(CaseKind, Place), CaseSelection> =
        hgl_runner::written_cases(&parsed.sources, &parsed.files, &parsed.diagnostics)
            .into_iter()
            .map(|case| ((case.kind, case.place), case.selection))
            .collect();
    let canonical = copy.canonicalize().ok();
    Ok(hgl_runner::inventory(
        &parsed.sources,
        &parsed.files,
        &parsed.diagnostics,
        integration,
    )
    .into_iter()
    .filter_map(|(kind, mut site)| {
        let selection = *selections.get(&(kind, site.place.clone()))?;
        let file = relative_in(Path::new(&site.place.file), copy, canonical.as_deref())?;
        site.place.file = file;
        Some((
            (kind, site.place.clone()),
            InventoryCase { selection, site },
        ))
    })
    .collect())
}

/// What one `hgl test` of a copy of a document's sources gave, to be judged by
/// the document.
struct HglTest {
    /// The results of `--results-json`. Empty where the run was stopped. The
    /// files are paths in the copy.
    rows: Vec<CaseResult>,
    /// Whether `--results-json` was written and read.
    has_results: bool,
    status: ExitStatus,
    /// What it printed, standard error last.
    printed: String,
}

impl HglTest {
    /// What `run` gave, a [`test_run`] in `directory`, with each file's path
    /// made relative to `directory`.
    fn of(run: TestRun, directory: &Path) -> HglTest {
        let TestRun { output, results } = run;
        let has_results = results.is_ok();
        let mut rows = results.unwrap_or_default();
        let canonical = directory.canonicalize().ok();
        for row in &mut rows {
            // `.` is the given root, and a manifest resolves from the canonical
            // directory (LIB-12).
            let file = &mut row.site.place.file;
            if let Some(relative) = relative_in(Path::new(&*file), directory, canonical.as_deref())
            {
                *file = relative;
            }
        }
        let printed = [&output.stdout, &output.stderr].map(|text| String::from_utf8_lossy(text));
        HglTest {
            rows,
            has_results,
            status: output.status,
            printed: printed.concat().replace("\r\n", "\n"),
        }
    }

    /// Each result, and a status, that the run of `checked` is not to give.
    fn problems(&self, checked: &Checked) -> Vec<String> {
        let mut problems = unexpected_results(checked, &self.rows);
        // A test that the target declines makes the status 2.
        let declined = self.rows.iter().any(|row| row.outcome == Status::NotRun);
        let expected = if declined { 2 } else { 0 };
        if self.status.code() != Some(expected) {
            problems.push(format!("{}, not exit status {expected}", self.status));
        } else if !self.has_results {
            problems.push("the run wrote no results".to_owned());
        }
        problems
    }

    /// TST-14, TST-15: account for each expected case once, under the module
    /// and the name that the source gives it (SDOC-9), and check that each
    /// requested case of `cases` ran under that identity.
    fn inventory_problems(
        &self,
        mut expected: HashMap<(CaseKind, Place), CaseSite>,
        cases: &[WrittenCase],
    ) -> Vec<String> {
        let mut problems = Vec::new();
        let mut accounted = HashSet::new();
        for row in &self.rows {
            let site = &row.site;
            let Place { file, line, column } = &site.place;
            let key = (row.kind, site.place.clone());
            match expected.remove(&key) {
                None => problems.push(format!(
                    "unexpected or duplicate case at {file}:{line}:{column}"
                )),
                Some(written) if written != *site => {
                    problems.push(format!(
                        "the case at {file}:{line}:{column} is {}::{}, and its result is of {}::{}",
                        written.module, written.name, site.module, site.name
                    ));
                    accounted.insert(key);
                }
                Some(_) => {
                    accounted.insert(key);
                }
            }
        }
        for case in cases {
            let key = (case.kind, case.place.clone());
            expected.remove(&key);
            if !accounted.contains(&key) {
                let Place { file, line, .. } = &case.place;
                problems.push(format!("the case at {file}:{line} did not run"));
            }
        }
        if self.has_results {
            let mut missing: Vec<_> = expected
                .into_keys()
                .map(|(kind, at)| {
                    format!(
                        "missing {kind:?} case at {}:{}:{}",
                        at.file, at.line, at.column
                    )
                })
                .collect();
            missing.sort();
            problems.extend(missing);
        }
        problems
    }

    /// `problems`, if there are any, with what the run printed.
    fn explain(&self, checked: &Checked, problems: Vec<String>) -> Vec<String> {
        if problems.is_empty() {
            return problems;
        }
        vec![format!(
            "{}: {}\n{}",
            checked.name(),
            problems.join("\n"),
            self.printed
        )]
    }
}

/// The name that `--test` takes for a case (TST-14).
fn identity(row: &CaseResult) -> String {
    format!("{}::{}", row.site.module, row.site.name)
}

/// Whether the file at `path` of a cheat sheet's sources holds what the release
/// refuses or cannot run. The name of the file says so, `not_yet_*.hgl`, and not
/// its module.
fn is_not_yet(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str()?.strip_suffix(".hgl"))
        .is_some_and(|stem| stem.starts_with(NOT_YET))
}

/// The results of a run of the sources of `checked` that are not as the
/// document has them. Each case is to pass, but an executable one in a source
/// of the cheat sheet named `not_yet_*.hgl`: the target is to refuse that for a
/// form that it does not write. A build that failed is no such refusal.
pub fn unexpected_results(checked: &Checked, rows: &[CaseResult]) -> Vec<String> {
    let cheat_sheet = checked.document == cheat_sheet().document;
    let mut problems = Vec::new();
    for row in rows {
        let name = identity(row);
        let not_yet = cheat_sheet
            && row.kind == CaseKind::Executable
            && is_not_yet(Path::new(&row.site.place.file));
        let refused =
            row.outcome == Status::NotRun && matches!(row.cause, Some(Cause::Unsupported(_)));
        match (not_yet, row.outcome) {
            (false, Status::Passed) => {}
            (true, _) if refused => {}
            (false, _) => problems.push(format!("`{name}`: it is to pass")),
            (true, Status::Passed) => problems.push(format!(
                "`{name}`: it runs now, and the page says \"not yet\""
            )),
            (true, _) => problems.push(format!(
                "`{name}`: the target is to refuse a form of it, and it ended otherwise"
            )),
        }
    }
    problems
}

/// Every Markdown file of the workspace's architecture and reference
/// documentation: `README.md`, `AGENTS.md`, and every `.md` under `docs/`.
pub fn documentation_files() -> Vec<PathBuf> {
    let root = workspace();
    let mut files = vec![root.join("README.md"), root.join("AGENTS.md")];
    let mut docs: Vec<PathBuf> = WalkDir::new(root.join("docs"))
        .sort_by_file_name()
        .into_iter()
        .map(|entry| entry.expect("a directory entry").into_path())
        .filter(|path| path.is_file() && path.extension().is_some_and(|ext| ext == "md"))
        .collect();
    docs.sort();
    files.extend(docs);
    files
}

/// GitHub-style heading anchor slug for `heading`.
fn heading_slug(heading: &str) -> String {
    heading
        .trim()
        .chars()
        .filter_map(|ch| {
            if ch == ' ' {
                Some('-')
            } else if ch == '-' || ch == '_' || ch.is_alphanumeric() {
                Some(ch.to_ascii_lowercase())
            } else {
                None
            }
        })
        .collect()
}

/// Unique heading anchor slugs in `headings`, adding `-1`, `-2`, ...
/// on duplicates just as GitHub Flavored Markdown does.
fn heading_anchors(headings: &[Heading]) -> BTreeSet<String> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut anchors = BTreeSet::new();
    for heading in headings {
        let base = heading_slug(&heading.text);
        let count = counts.entry(base.clone()).or_default();
        let slug = if *count == 0 {
            base
        } else {
            format!("{base}-{count}")
        };
        *count += 1;
        anchors.insert(slug);
    }
    anchors
}

/// Checks every local link and `#fragment` heading anchor across `files`,
/// returning `path:line: what` for each broken target or missing heading.
pub fn documentation_links(files: &[PathBuf]) -> Vec<String> {
    let documents: Vec<(PathBuf, Document)> = files
        .iter()
        .map(|path| {
            let dir = path.parent().expect("a document is in a directory");
            let doc = Document::read(&Checked::new(path, dir));
            let canonical = path.canonicalize().unwrap_or_else(|_| path.clone());
            (canonical, doc)
        })
        .collect();
    let anchors_by_file: BTreeMap<&PathBuf, BTreeSet<String>> = documents
        .iter()
        .map(|(canonical, doc)| (canonical, heading_anchors(&doc.headings)))
        .collect();
    let mut problems = Vec::new();
    for (_, doc) in &documents {
        problems.extend(check_doc_links(doc, &anchors_by_file));
    }
    problems
}

/// Checks the links of one parsed `doc` against `anchors_by_file`.
fn check_doc_links(
    doc: &Document,
    anchors_by_file: &BTreeMap<&PathBuf, BTreeSet<String>>,
) -> Vec<String> {
    let mut problems = Vec::new();
    for link in &doc.links {
        if link.destination.contains("://") || link.destination.starts_with("mailto:") {
            continue;
        }
        let (path_part, fragment) = match link.destination.split_once('#') {
            Some((path, frag)) => (path, Some(frag)),
            None => (link.destination.as_str(), None),
        };
        let target = if path_part.is_empty() {
            doc.path.clone()
        } else {
            doc.directory.join(path_part)
        };
        let Ok(canonical) = target.canonicalize() else {
            problems.push(doc.at(
                link.line,
                format!("the link `{}` names nothing", link.destination),
            ));
            continue;
        };
        if let Some(anchor) = fragment
            && !anchor.is_empty()
            && let Some(anchors) = anchors_by_file.get(&canonical)
            && !anchors.contains(anchor)
        {
            problems.push(doc.at(
                link.line,
                format!(
                    "the link `{}` names no heading `#{anchor}`",
                    link.destination
                ),
            ));
        }
    }
    problems
}

/// Checks that `index` links every `.md` in `parts`, the directory of the
/// pages it was split into, so that none is left unlinked.
pub fn part_links(index: &Path, parts: &Path) -> Vec<String> {
    let dir = index.parent().expect("an index is in a directory");
    let doc = Document::read(&Checked::new(index, dir));
    let linked: BTreeSet<PathBuf> = doc
        .links
        .iter()
        .filter_map(|link| local_path(&link.destination))
        .filter_map(|path| dir.join(path).canonicalize().ok())
        .collect();
    markdown_in(parts)
        .into_iter()
        .filter_map(|part| {
            let canonical = part.canonicalize().unwrap_or_else(|_| part.clone());
            (!linked.contains(&canonical)).then(|| {
                doc.at(
                    1,
                    format!(
                        "{} is not linked from {}",
                        relative_name(&part),
                        relative_name(index)
                    ),
                )
            })
        })
        .collect()
}
