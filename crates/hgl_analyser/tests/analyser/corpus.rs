//! The analyser over the HGL of the pinned specification and core.
//!
//! The example modules and the modules of core's conformance packs are
//! analysed, typed bodies included, and nothing is run. The packs' files
//! under `programs/` are left out. In three files of the rejected pack each
//! rejection owner is checked apart from the others (TST-13).
//!
//! What is reported must be what is expected:
//!
//! - of an example, what its text states, by an `# expect-error` or in its
//!   prose (`stated_in_prose`), and one warning of `examples.type_text`
//!   that the test itself names;
//! - of a pack, its `# expect-error` lines, and the warnings listed in
//!   `tests/conformance_warnings.toml`.
//!
//! What the analyser does not do yet is listed with its reason:
//! `pending_modules` for the examples, and the `[rejections]` of
//! `crates/hgl_hgraph/ci/unsupported_cases.toml` for core's cases.

use crate::common;

use std::collections::{BTreeMap, BTreeSet};

use common::{
    check_broken, check_broken_isolated, example_modules, expected_rejections, hgl_files, spec_hgl,
    split_lines,
};

use common::groups::{header, programs};

#[test]
fn expected_rejections_count_cr_and_crlf_line_breaks() {
    let text = "module m\r# expect-error(type, \"type.mismatch\")\rconst A: i64 = true\r\n# expect-error(name, \"name.unknown\")\rconst B: i64 = missing\r";
    assert_eq!(
        expected_rejections(text),
        [
            (3, "type/type.mismatch".to_string()),
            (5, "name/name.unknown".to_string()),
        ]
    );
}

/// TST-12: `expected_rejections` gives an annotation before a
/// declaration's documentation comment the declaration's first line,
/// even when spaces, tabs or comments precede it on its line, and gives
/// one before a comment that documents nothing the comment's own line.
#[test]
fn an_annotation_before_documentation_expects_the_declarations_line() {
    let text = concat!(
        "module m\n",
        "# expect-error(type, \"constant.failure\")\n",
        "/** A constant whose division has a zero divisor. */\n",
        "export const ZERO: i64 = 7 // 0\n",
        "# expect-error(type, \"constant.failure\")\n",
        "    /**\n",
        "     * Of several lines.\n",
        "     */\n",
        "\n",
        "    const ONE: i64 = 7 // 0\n",
        "# expect-error(type, \"constant.failure\")\n",
        "/** One line. */ const TWO: i64 = 7 // 0\n",
        "# expect-error(parse, \"doc.repeated\")\n",
        "/** The earlier. */\n",
        "/** The later. */\n",
        "const THREE: i64 = 3\n",
        "# expect-error(parse, \"doc.unattached\")\n",
        "/** Documents nothing. */\n",
        "# a comment\n",
        "const FOUR: i64 = 4\n",
        "# expect-error(type, \"constant.failure\")\n",
        "const FIVE: i64 = 7 // 0 /** Documents nothing. */\n",
        "# expect-error(name, \"doc.unknown_key\")\n",
        "/* note */ /** Summary.\n",
        "Args:\n",
        "    typo: Input.\n",
        "*/\n",
        "fn f(value: i64) -> i64 => value\n",
        "# expect-error(type, \"constant.failure\")\n",
        "/**/ /* first */ /** Summary. */\n",
        "const SIX: i64 = 7 // 0\n",
    );
    let lines: Vec<usize> = expected_rejections(text)
        .into_iter()
        .map(|(line, _)| line)
        .collect();
    assert_eq!(lines, [4, 10, 12, 14, 18, 22, 28, 31]);
}

/// The lists of `crates/hgl_analyser/tests/example_lists.toml`.
struct ExampleLists {
    /// The findings the specification states in its prose and not with an
    /// `expect-error` annotation: each one's module path, its line within
    /// the example and its `category/code`.
    stated_in_prose: Vec<(String, usize, String)>,
    /// Named specification examples that still need pending syntax or
    /// analysis, each as its document, its module's path and the reason.
    pending_modules: Vec<[String; 3]>,
}

impl ExampleLists {
    /// Reads the checked-in file.
    fn read() -> Self {
        let path = hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("tests/example_lists.toml");
        let text = std::fs::read_to_string(&path).expect("the lists of examples");
        Self::parse(&text).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
    }

    /// Reads `text`, which holds the two arrays and nothing else.
    fn parse(text: &str) -> Result<Self, String> {
        let mut arrays: Arrays = toml::from_str(text).map_err(|error| error.to_string())?;
        let stated_in_prose = example_list(text, &mut arrays, "stated_in_prose")?
            .into_iter()
            .map(|[module, line, code]| match line.parse::<usize>() {
                Ok(line) => Ok((module, line, code)),
                Err(_) => Err(format!("{module}: not a line number: {line}")),
            })
            .collect::<Result<_, _>>()?;
        let pending_modules = example_list(text, &mut arrays, "pending_modules")?;
        if let Some(name) = arrays.keys().next() {
            return Err(format!("unknown list {name}"));
        }
        Ok(Self {
            stated_in_prose,
            pending_modules,
        })
    }

    /// The pending entry of the program whose first sample, from `origin`
    /// (`document:line`), has the text `text`: its place in the list and its
    /// reason. An entry is of one document and one module.
    fn pending(&self, (origin, text): (&str, &str)) -> Option<(usize, &str)> {
        let (document, _) = origin.rsplit_once(':').expect("example origin");
        let (module, _) = header(text);
        self.pending_modules
            .iter()
            .enumerate()
            .find(|(_, [file, name, _])| *file == document && *name == module)
            .map(|(index, [_, _, reason])| (index, reason.as_str()))
    }
}

/// The arrays of a document by name, each entry with its place in the text.
type Arrays = BTreeMap<String, Vec<toml::Spanned<String>>>;

/// Takes the array `name` out of `arrays`, those of the document `text`, with
/// each entry split at its first two ` | `. An entry that is not on a line of its
/// own, or is out of order or repeated, is an error: in a sorted list two changes
/// seldom meet. A list may be empty.
fn example_list(text: &str, arrays: &mut Arrays, name: &str) -> Result<Vec<[String; 3]>, String> {
    let values = arrays
        .remove(name)
        .ok_or_else(|| format!("no array {name}"))?;
    let mut entries: Vec<[String; 3]> = Vec::new();
    let mut previous = None;
    let mut seen = BTreeSet::new();
    for value in &values {
        let entry = value.get_ref().as_str();
        // The place holds the quotes. Judge what is written there and around
        // it, not the value, in which an escape is already read.
        let place = value.span();
        let written = &text[place.clone()];
        let before = text[..place.start].rsplit('\n').next().unwrap_or("");
        let after = text[place.end..].lines().next().unwrap_or("");
        if !before.trim().is_empty() || after.trim() != "," || written.contains('\n') {
            return Err(format!("{name}: not on a line of its own: {entry}"));
        }
        // `sort` orders whole lines, with what stands around the entry. An entry
        // written in two ways, one with an escape, is still a repeat.
        let line = &text[place.start - before.len()..place.end + after.len()];
        if previous > Some(line) {
            return Err(format!("{name}: out of order: {entry}"));
        }
        if !seen.insert(entry) {
            return Err(format!("{name}: repeated: {entry}"));
        }
        previous = Some(line);
        let fields: Vec<String> = entry.splitn(3, " | ").map(str::to_string).collect();
        entries.push(
            fields
                .try_into()
                .map_err(|_| format!("{name}: not three fields: {entry}"))?,
        );
    }
    Ok(entries)
}

/// The checked-in lists of examples are sorted, one entry a line, and each entry reads.
#[test]
fn the_example_lists_are_sorted() {
    ExampleLists::read();
}

/// A list may be empty. Each fault of the file is an error.
#[test]
fn a_fault_in_the_example_lists_is_an_error() {
    let lists = |stated: &str, pending: &str| {
        ExampleLists::parse(&format!(
            "stated_in_prose = [\n{stated}]\npending_modules = [\n{pending}"
        ))
    };
    let read = lists(
        "\"m | 11 | a/b\",\n\"m | 8 | a/b\",\n",
        "\"d | m | x || y | z\",\n]",
    )
    .unwrap();
    assert_eq!(read.stated_in_prose[1], ("m".into(), 8, "a/b".into()));
    assert_eq!(read.pending_modules, [["d", "m", "x || y | z"]]);
    let escaped = lists("", "\"d | m | says \\\"no\\\"\",\n]").unwrap();
    assert_eq!(escaped.pending_modules, [["d", "m", "says \"no\""]]);
    // The order is that of the written lines, where `\` stands before `a`.
    let written = lists("", "\"d | m | \\u007a\",\n\"d | m | a\",\n]").unwrap();
    assert_eq!(written.pending_modules[0], ["d", "m", "z"]);
    let empty = ExampleLists::parse("stated_in_prose = []\npending_modules = []\n").unwrap();
    assert!(empty.stated_in_prose.is_empty() && empty.pending_modules.is_empty());
    for (stated, pending, fault) in [
        ("", "", "no closing bracket"),
        ("", "]\npending_modules = []", "a list given twice"),
        ("", "]\nothers = []", "an unknown list"),
        ("", "\"d | m | b\",\n\"d | m | a\",\n]", "out of order"),
        (
            "",
            " \"d | m | a\",\n  \"d | m | b\",\n]",
            "out of order by indent",
        ),
        ("", "\"d | m | a\",\n\"d | m | a\",\n]", "repeated"),
        (
            "",
            "\"d | m | \\u0061\",\n\"d | m | a\",\n]",
            "repeated with an escape",
        ),
        ("", "\"d | m | a\", \"d | m | b\",\n]", "two on a line"),
        ("", "\"d | m | a\"\n]", "no comma"),
        ("", "\"\"\"d | m | a\n b\"\"\",\n]", "an entry of two lines"),
        ("", "1,\n]", "not a string"),
        ("", "\"d | m\",\n]", "two fields"),
        ("\"m | x | a/b\",\n", "]", "no line number"),
    ] {
        assert!(lists(stated, pending).is_err(), "{fault}");
    }
    assert!(ExampleLists::parse("stated_in_prose = []\n").is_err());
    // The same entry well placed in one list does not excuse it in the other.
    let inline = "stated_in_prose = [\n\"m | 8 | a/b\",\n]\npending_modules = [\"m | 8 | a/b\"]\n";
    assert!(ExampleLists::parse(inline).is_err());
}

/// EXPR-34, TIME-9a: check both complete modules in the release suite,
/// including the moving and fixed end examples in the pinned text.
#[test]
fn struct_casts_and_graph_shapes_match_the_pinned_examples() {
    let samples = example_modules();
    for name in ["examples.is_test", "examples.shape_held"] {
        let sample = samples
            .iter()
            .find(|sample| header(&sample.text).0 == name)
            .unwrap_or_else(|| panic!("missing example {name}"));
        common::as_annotated(&format!("{name}.hgl"), &sample.text);
    }
}

/// What `files` say is reported, by annotation or in the specification's
/// prose, and what `checked` found, each as `file:line category/code`.
fn stated_and_found(
    files: &[(&str, &str)],
    checked: &common::Checked,
    lists: &ExampleLists,
) -> (Vec<String>, Vec<String>) {
    let expected = files
        .iter()
        .flat_map(|(name, text)| {
            // The second word of a `module` or an `application` line.
            let path = text.split_whitespace().nth(1);
            let stated = lists
                .stated_in_prose
                .iter()
                .filter(move |(module, _, _)| Some(module.as_str()) == path)
                .map(|(_, line, code)| (*line, code.clone()));
            expected_rejections(text)
                .into_iter()
                .chain(stated)
                .map(move |(line, code)| format!("{name}:{line} {code}"))
        })
        .collect();
    // A finding is at `file:line:column`; the column is dropped.
    let found = checked
        .findings
        .iter()
        .map(|finding| {
            let (line, _column) = finding.at.rsplit_once(':').unwrap();
            format!("{line} {}", finding.code)
        })
        .collect();
    (expected, found)
}

/// TYPE-1: the pinned example of whole abstract-struct keys has its one
/// rejection, and a warning at each written `set<Instrument>`.
#[test]
fn whole_abstract_keys_match_the_pinned_example() {
    let samples = example_modules();
    let sample = samples
        .iter()
        .find(|sample| header(&sample.text).0 == "examples.whole_keys")
        .expect("the example of whole keys");
    let files = [("m.hgl", sample.text.as_str())];
    let checked = check_broken(&files);
    let (mut expected, mut found) = stated_and_found(&files, &checked, &ExampleLists::read());
    expected.sort();
    found.sort();
    assert_eq!(found, expected, "{}", checked.report);
}

/// UNIT-14, UNIT-16: the text has the candidate that `examples.charges.retail`
/// declares rejected, with no annotation. The list states that at the candidate,
/// and has the module as pending for as long as the compiler does not report it.
#[test]
fn a_candidate_in_the_pinned_application_is_rejected_or_pending() {
    let applications: Vec<common::Sample> = spec_hgl()
        .into_iter()
        .filter(|sample| sample.text.trim_start().starts_with("application "))
        .collect();
    let samples = example_modules();
    let groups = programs(&samples, &applications);
    let (_, files) = groups
        .iter()
        .find(|(_, files)| header(files[0].1).0 == "examples.charges")
        .expect("the example of charges");
    let [_, (application, text)] = files.as_slice() else {
        panic!("the module and its application: {files:?}");
    };
    let line = split_lines(text)
        .iter()
        .position(|line| line.starts_with("impl const fn charge("))
        .expect("the candidate")
        + 1;
    let lists = ExampleLists::read();
    let checked = check_broken(files);
    let (expected, found) = stated_and_found(files, &checked, &lists);
    assert_eq!(
        expected,
        [format!(
            "{application}:{line} operator/application.implementation"
        )]
    );
    assert_eq!(checked.front_end_errors, 0, "{}", checked.report);
    if lists.pending(files[0]).is_some() {
        assert!(found.is_empty(), "{}", checked.report);
    } else {
        assert_eq!(found, expected, "{}", checked.report);
    }
}

/// The rejection cases of core the compiler does not yet reject, each as
/// `(file, declaration)`, the file under `tests/conformance/language/rejected/`: the
/// `[rejections]` of `crates/hgl_hgraph/ci/unsupported_cases.toml`, which
/// `hgl_build_tool check-core` reads too, so that the two agree. Each is
/// listed under a missing rule or the Core issue correcting the expectation.
fn unrejected() -> Vec<(String, String)> {
    let path =
        hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../hgl_hgraph/ci/unsupported_cases.toml");
    let text = std::fs::read_to_string(&path).expect("the list of unsupported cases");
    text.lines()
        // The table `[rejections]`, to the end of the file or the next.
        .skip_while(|line| line.trim() != "[rejections]")
        .skip(1)
        .take_while(|line| !line.trim_start().starts_with('['))
        .filter_map(|line| {
            let name = line.trim().strip_prefix('"')?.strip_suffix("\",")?;
            let rest = name.strip_prefix("conformance.language.rejected::")?;
            let (file, declaration) = rest.rsplit_once("::")?;
            Some((file.to_string(), declaration.to_string()))
        })
        .collect()
}

/// FN-15, END-11: hgl_core#1096 corrects these two pinned annotations to the
/// diagnostic the language catalogue gives a temporal input given to a `var`
/// endpoint parameter. Once the pin advances, its new annotations pass through.
fn corrected_core_rejection<'a>(name: &str, line: usize, code: &'a str) -> &'a str {
    if name.ends_with("conformance/language/rejected/endpoint_hooks.hgl")
        && matches!(line, 50 | 62)
        && code == "phase/endpoint.argument"
    {
        "name/binding.immutable"
    } else {
        code
    }
}

/// One expected warning in Core's conformance packs (`#1572`), from
/// `crates/hgl_analyser/tests/conformance_warnings.toml`.
struct ExpectedWarning {
    file: String,
    declaration: String,
    code: String,
    count: usize,
}

fn expected_warnings() -> Vec<ExpectedWarning> {
    let path = hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("tests/conformance_warnings.toml");
    let text = std::fs::read_to_string(&path).expect("the list of expected conformance warnings");
    text.lines()
        .filter_map(|line| {
            let entry = line.trim().strip_prefix('"')?.strip_suffix("\",")?;
            let mut parts = entry.split('|').map(str::trim);
            let file = parts.next()?.to_string();
            let declaration = parts.next()?.to_string();
            let code = parts.next()?.to_string();
            let count = parts.next()?.parse().expect("warning count");
            assert!(parts.next().is_none(), "unexpected extra field in {entry}");
            Some(ExpectedWarning {
                file,
                declaration,
                code,
                count,
            })
        })
        .collect()
}

/// Every 1-based line range of declarations or tests named `name` in `text`.
fn declaration_ranges(text: &str, name: &str) -> Vec<std::ops::Range<usize>> {
    let lines = split_lines(text);
    let starts = |line: &str| {
        let line = line.trim_start();
        let line = line.strip_prefix("export ").unwrap_or(line);
        [
            "fn ",
            "const fn ",
            "impl ",
            "struct ",
            "abstract struct ",
            "enum ",
            "native ",
            "operator ",
            "test ",
        ]
        .iter()
        .any(|word| line.starts_with(word))
    };
    let matches_name = |line: &str| {
        let Some((_, rest)) = line.split_once(&format!(" {name}")) else {
            return false;
        };
        rest.is_empty()
            || rest.starts_with('(')
            || rest.starts_with('<')
            || rest.starts_with('{')
            || rest.starts_with(':')
            || rest.starts_with(char::is_whitespace)
    };
    let mut ranges = Vec::new();
    let mut index = 0;
    while index < lines.len() {
        if starts(lines[index]) && matches_name(lines[index]) {
            let end = lines[index + 1..]
                .iter()
                .position(|line| starts(line) || line.starts_with("/**"))
                .map_or(lines.len(), |after| index + 1 + after);
            ranges.push(index + 1..end + 1);
            index = end;
        } else {
            index += 1;
        }
    }
    assert!(!ranges.is_empty(), "no declaration `{name}`");
    ranges
}

/// The lines of the declaration `name` of `text`, from the line that
/// declares it, counted from 1, to the line before the next declaration.
fn declaration_lines(text: &str, name: &str) -> std::ops::Range<usize> {
    declaration_ranges(text, name)
        .into_iter()
        .next()
        .expect("the declaration exists")
}

/// Runs `work` on a thread with [`hgl_analyser::stack_size`].
fn on_analyser_stack(work: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(hgl_analyser::stack_size(hgl_parser::Limits::default()))
        .spawn(work)
        .unwrap()
        .join()
        .unwrap();
}

/// The finding's `category/code`, without the mark of the compiler's own.
fn warning_code(finding: &common::Finding) -> &str {
    finding.code.trim_start_matches("local:")
}

/// Checks that the `findings` reported on `files` (each named by `origin`)
/// match the expected warnings from `conformance_warnings.toml` for those
/// files, and nothing else (errors or unlisted warnings fail). Core's packs
/// still write some sets and dictionaries in brackets, on purpose or until
/// hgl_core#931, so the warning of those is left out until #4064.
fn check_expected_warnings(files: &[(&str, &str)], findings: &[&common::Finding], report: &str) {
    let warnings = expected_warnings();
    let mut remaining: Vec<(&common::Finding, &str, usize, &str)> = findings
        .iter()
        .filter(|finding| warning_code(finding) != "warning/sequence.braces_expected")
        .map(|finding| {
            let (at_file, rest) = finding.at.rsplit_once(':').unwrap();
            let (at_file, line_str) = at_file.rsplit_once(':').unwrap();
            let _ = rest;
            let line: usize = line_str.parse().unwrap();
            (*finding, at_file, line, warning_code(finding))
        })
        .collect();
    for entry in &warnings {
        let Some(&(origin, text)) = files
            .iter()
            .find(|(origin, _)| origin.ends_with(&format!("conformance/{}", entry.file)))
        else {
            // Listed file is not in this pinned pack: skip (#1572).
            continue;
        };
        let ranges = declaration_ranges(text, &entry.declaration);
        let expected_code = format!("warning/{}", entry.code);
        let mut matched = 0usize;
        remaining.retain(|&(_, at_file, line, code)| {
            let hits = at_file == origin
                && code == expected_code
                && ranges.iter().any(|range| range.contains(&line));
            if hits {
                matched += 1;
                false
            } else {
                true
            }
        });
        assert_eq!(
            matched, entry.count,
            "expected {} `{}` warning(s) in `{}` of `{}`, found {matched}\n{report}",
            entry.count, entry.code, entry.declaration, entry.file
        );
    }
    assert!(
        remaining.is_empty(),
        "unexpected findings in conformance pack:\n{report}"
    );
}

/// Every complete module among the specification's examples is accepted,
/// except for named pending examples and the example's own rejections: the analyser
/// reports each `expect-error` annotation's code on the line it applies
/// to, and nothing else.
///
/// An example is analysed on its own, as a program of one file. Where a
/// document shows a module as several files, as the native chapter shows
/// an interface and the part that implements it, they are one program.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn every_example_module_is_accepted_but_for_its_stated_rejections() {
    let samples = example_modules();
    let applications: Vec<common::Sample> = spec_hgl()
        .into_iter()
        .filter(|sample| sample.text.trim_start().starts_with("application "))
        .collect();
    let programs = programs(&samples, &applications);
    let mut failures = Vec::new();
    let lists = ExampleLists::read();
    let pending = &lists.pending_modules;
    let mut met = vec![0; pending.len()];
    let mut assembled = 0;
    let mut rejections = 0;
    for (parts, files) in &programs {
        let (first_file, first_text) = files[0];
        let path = first_file.rsplit_once(':').expect("example origin").0;
        let (module, _) = header(first_text);
        // The program is one module and each file shown beside it.
        let modules = 1 + files.len() - parts;
        let checked = check_broken(files);
        let (mut expected, mut found) = stated_and_found(files, &checked, &lists);
        // GEN-7c.5: the annotation marks the declaration. The diagnostic
        // points to the call inside it, as it does outside a loop.
        if module == "examples.generic_requires_in_pass" {
            let unstated = declaration_lines(first_text, "unstated");
            let lines = split_lines(first_text);
            let call = unstated
                .clone()
                .find(|&line| lines[line - 1].contains("scaled<k>"))
                .unwrap();
            let at = |line| format!("{first_file}:{line} constraint/requires.unmet");
            if let Some(entry) = expected.iter_mut().find(|e| **e == at(unstated.start)) {
                *entry = at(call);
            }
        }
        // UNIT-12: this example's local `keys` hides the prelude's, and the
        // specification has no annotation for a warning (hgl_spec#369).
        if module == "examples.type_text" {
            let hiding = split_lines(first_text)
                .iter()
                .position(|line| line.contains("let keys: set<Type>"))
                .expect("`examples.type_text` still has the local `keys`");
            expected.push(format!(
                "{first_file}:{} warning/name.hides_declaration",
                hiding + 1
            ));
        }
        expected.sort();
        found.sort();
        let accepted = checked.front_end_errors == 0 && found == expected;
        if let Some((index, reason)) = lists.pending(files[0]) {
            met[index] += 1;
            if accepted {
                failures.push(format!(
                    "{path}: {module} now passes: remove its pending entry ({reason})"
                ));
            }
            continue;
        }
        rejections += expected.len();
        if !accepted {
            failures.push(format!(
                "{}: expected {expected:?}, found {found:?}\n{}",
                files[0].0, checked.report
            ));
        }
        assert_eq!(checked.modules().len(), modules, "{}", files[0].0);
        assembled += usize::from(*parts > 1);
    }
    assert!(
        failures.is_empty(),
        "{} of {} example programs are not as they say:\n{}",
        failures.len(),
        programs.len(),
        failures.join("\n")
    );
    for ([file, module, reason], count) in pending.iter().zip(&met) {
        assert_eq!(*count, 1, "pending sample {file}: {module} ({reason})");
    }
    println!(
        "{} of {} example programs pending",
        met.len(),
        programs.len()
    );
    assert!(assembled > 0, "no example shows a module in several files");
    // TYPE-11's `rolling_window.size_kind` illustration, for one.
    assert!(rejections > 0, "no example states a rejection");
}

/// The modules of core's conformance packs other than the rejected root,
/// each with the directory under `tests/conformance/` its parts are in.
const PACK_MODULES: [(&str, &str); 3] = [
    ("conformance.language.accepted", "language/accepted/"),
    ("conformance.runtime", "runtime/"),
    ("conformance.runtime.realtime", "runtime/realtime/"),
];

/// The language pack's rejected root, under `tests/conformance/`.
const REJECTED_ROOT: &str = "language/rejected/";

/// Whether a conformance sample's file is under `tests/conformance/root`.
fn under(sample: &common::Sample, root: &str) -> bool {
    sample.origin.contains(&format!("conformance/{root}"))
}

/// UNIT-1, CONF-3: each module of core's conformance packs, the accepted
/// language cases, the runtime cases and the real-time tier, is the named
/// parts in its own directory, and assembles alone with no name declared
/// twice. The language pack's rejections are a module of their own,
/// `conformance.language.rejected`.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn each_conformance_pack_module_assembles_from_its_parts() {
    on_analyser_stack(|| {
        let samples = hgl_files("hgl_core/tests/conformance");
        let mut modules: BTreeMap<String, Vec<&common::Sample>> = BTreeMap::new();
        for sample in samples
            .iter()
            .filter(|sample| !under(sample, REJECTED_ROOT) && !sample.origin.contains("/programs/"))
        {
            modules
                .entry(header(&sample.text).0)
                .or_default()
                .push(sample);
        }
        assert_eq!(
            modules.keys().map(String::as_str).collect::<Vec<_>>(),
            PACK_MODULES.map(|(module, _)| module),
        );
        for (path, root) in PACK_MODULES {
            let parts = &modules[path];
            let files: Vec<(&str, &str)> = parts
                .iter()
                .map(|sample| (sample.origin.as_str(), sample.text.as_str()))
                .collect();
            let checked = check_broken(&files);
            assert_eq!(
                checked.front_end_errors, 0,
                "{path}: lexer/parser errors:\n{}",
                checked.report
            );
            let findings: Vec<&common::Finding> = checked.findings.iter().collect();
            check_expected_warnings(&files, &findings, &checked.report);
            assert_eq!(checked.modules().len(), 1, "{path}");
            let module = checked.modules()[0];
            assert_eq!(module.path, path);
            assert_eq!(module.files.len(), parts.len(), "{path}");
            assert!(
                module.files.iter().all(|file| file.part.is_some()),
                "each case file of {path} is a named part"
            );
            // The module's parts are in its directory, and not below it.
            assert!(
                parts.iter().all(|sample| {
                    sample
                        .origin
                        .split_once("conformance/")
                        .and_then(|(_, file)| file.strip_prefix(root))
                        .is_some_and(|file| !file.contains('/'))
                }),
                "each part of {path} is a file of {root}"
            );
            assert!(!module.tests.is_empty(), "{path} holds cases");
        }
    });
}

/// TST-12, CONF-3: core's source rejections, `conformance.language.rejected`,
/// are each rejected with the code their `# expect-error` annotation
/// names, on the line it applies to, and with nothing else.
/// The mapping cases include a call without a split argument (MAP-3)
/// and a dictionary reduction whose callback lacks the laws (RED-4).
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn the_conformance_rejections_are_rejected_as_annotated() {
    on_analyser_stack(|| {
        let samples: Vec<common::Sample> = hgl_files("hgl_core/tests/conformance")
            .into_iter()
            .filter(|sample| under(sample, REJECTED_ROOT) && !sample.origin.contains("/programs/"))
            .collect();
        assert!(!samples.is_empty(), "core states source rejections");
        let files: Vec<(&str, &str)> = samples
            .iter()
            .map(|sample| (sample.origin.as_str(), sample.text.as_str()))
            .collect();
        // Files whose rejection owners interact across declarations when not
        // isolated against surviving source per TST-13.
        let checked = check_broken_isolated(
            &files,
            &[
                "conformance/language/rejected/rejection_owners.hgl",
                "conformance/language/rejected/error_codes.hgl",
                "conformance/language/rejected/comprehension_phases.hgl",
            ],
        );
        // Each listed case the compiler does not yet reject, as the lines its
        // expectations stand on: none is reported, and none is expected.
        let listed: Vec<(String, std::ops::Range<usize>)> = unrejected()
            .into_iter()
            .map(|(file, declaration)| {
                let (name, text) = files
                    .iter()
                    .find(|(name, _)| name.ends_with(&format!("conformance/{REJECTED_ROOT}{file}")))
                    .unwrap_or_else(|| panic!("no rejection file {file}"));
                (name.to_string(), declaration_lines(text, &declaration))
            })
            .collect();
        let is_listed = |name: &str, line: usize| {
            listed
                .iter()
                .any(|(file, lines)| file == name && lines.contains(&line))
        };
        let mut expected: Vec<String> = files
            .iter()
            .flat_map(|(name, text)| {
                expected_rejections(text)
                    .into_iter()
                    .filter(|(line, _)| !is_listed(name, *line))
                    .map(move |(line, code)| {
                        let code = corrected_core_rejection(name, line, &code);
                        format!("{name}:{line} {code}")
                    })
            })
            .collect();
        let warnings: Vec<&common::Finding> = checked
            .findings
            .iter()
            .filter(|finding| warning_code(finding).starts_with("warning/"))
            .collect();
        check_expected_warnings(&files, &warnings, &checked.report);
        let mut found: Vec<String> = checked
            .front_end_findings
            .iter()
            .chain(&checked.findings)
            .filter(|finding| !warning_code(finding).starts_with("warning/"))
            .map(|finding| {
                let mut at = finding.at.rsplitn(3, ':');
                let column = at.next().unwrap().parse().unwrap();
                let line = at.next().unwrap().parse().unwrap();
                let name = at.next().unwrap();
                let (_, text) = files.iter().find(|(file, _)| *file == name).unwrap();
                let line = common::matched_line(text, line, column);
                format!("{name}:{line} {}", finding.code)
            })
            .collect();
        expected.sort();
        found.sort();
        assert!(!expected.is_empty());
        assert_eq!(found, expected, "{}", checked.report);
        assert_eq!(checked.modules().len(), 1);
        assert_eq!(checked.modules()[0].path, "conformance.language.rejected");
    });
}
