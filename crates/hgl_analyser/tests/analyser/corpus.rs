//! The analyser over the HGL of the pinned specification and core.
//!
//! The analyser reads modules, declarations, imports, names and written
//! types so far, so this checks that much of each example: its
//! declarations do not clash, its parts assemble, and its types are
//! formed as the rules require. It says nothing yet of what an
//! expression is.

use crate::common;

use std::collections::BTreeMap;

use common::{check, check_broken, example_modules, hgl_files};

/// The module path and part name on a sample's `module` line.
fn header(text: &str) -> (String, Option<String>) {
    let line = text.trim_start().lines().next().unwrap_or("");
    let mut words = line.split_whitespace();
    assert_eq!(words.next(), Some("module"), "{line}");
    let path = words.next().unwrap_or("").to_string();
    let part = match (words.next(), words.next()) {
        (Some("part"), Some(part)) => Some(part.to_string()),
        _ => None,
    };
    (path, part)
}

/// The rejections a sample says it has (TST-12): for each
/// `# expect-error(category, "code")` line, the number of the line it
/// applies to, counted from 1, and `category/code`.
fn expected_rejections(text: &str) -> Vec<(usize, String)> {
    let lines: Vec<&str> = text.lines().collect();
    let mut expected = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let Some(inside) = line
            .trim()
            .strip_prefix("# expect-error(")
            .and_then(|rest| rest.strip_suffix(')'))
        else {
            continue;
        };
        let (category, code) = inside.split_once(',').expect("a category, then a code");
        // The annotation is line `index` counted from 0; it applies to the
        // next, or to the declaration that line documents.
        expected.push((
            annotated_line(&lines, index + 1) + 1,
            format!("{}/{}", category.trim(), code.trim().trim_matches('"')),
        ));
    }
    expected
}

/// The line, counted from 0, that an annotation standing before line
/// `next` applies to. TST-12: "Where the documentation comment of a
/// declaration (SDOC-1) begins on that line with only spaces, tabs or
/// comments before it, the annotation applies to the line the
/// declaration begins on". The comment is a declaration's when only
/// whitespace follows it to code (SDOC-1); otherwise the annotation
/// applies to `next`.
fn annotated_line(lines: &[&str], next: usize) -> usize {
    let Some(mut rest) = lines.get(next).copied() else {
        return next;
    };
    // Walk past leading spaces, tabs and comments on `next` (TST-12).
    loop {
        rest = rest.trim_start_matches([' ', '\t']);
        if rest.starts_with("/**") && !rest.starts_with("/**/") {
            if let Some(declaration) = documentation_declaration_line(lines, next, &rest[3..]) {
                return declaration;
            }
            // Not attached (for example, an earlier repeated comment):
            // if it closes on this line, keep scanning for a following
            // attached documentation comment.
            let Some(end) = rest[3..].find("*/") else {
                return next;
            };
            rest = &rest[3 + end + 2..];
        } else if let Some(after_open) = rest.strip_prefix("/*") {
            let Some(end) = after_open.find("*/") else {
                return next;
            };
            rest = &after_open[end + 2..];
        } else {
            return next;
        }
    }
}

/// The declaration's line for a documentation comment whose body starts
/// with `rest` on `start_line`, or `None` when something other than
/// whitespace stands between the comment and code (SDOC-1).
fn documentation_declaration_line<'a>(
    lines: &[&'a str],
    start_line: usize,
    mut rest: &'a str,
) -> Option<usize> {
    let mut line = start_line;
    loop {
        if let Some(end) = rest.find("*/") {
            rest = &rest[end + 2..];
            break;
        }
        line += 1;
        rest = lines.get(line)?;
    }
    // The first code after it, over whitespace only.
    loop {
        let code = rest.trim();
        if !code.is_empty() {
            let declaration = !code.starts_with('#') && !code.starts_with("/*");
            return declaration.then_some(line);
        }
        line += 1;
        rest = lines.get(line)?;
    }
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

/// The examples whose rejection the specification states in its prose and
/// not with an `expect-error` annotation, each by its module's path, with
/// each finding's line within the example and its `category/code`. TST-3:
/// "Deliberate rejection, complete module, value code in a test ... In
/// `t`, outside an `eval`, `pass(1)` is a call of a graph in value code,
/// and rejects ... Proposed: both reject with `call.role`."
const STATED_IN_PROSE: &[(&str, &[(usize, &str)])] = &[
    (
        "examples.test_value_code",
        &[(8, "function-kind/call.role")],
    ),
    (
        "examples.eval_placement",
        &[(6, "phase/run.position"), (12, "phase/run.position")],
    ),
];

/// Examples that import another example of their own document: the
/// document, the importing module and the module it imports.
const IMPORTS_BESIDE: &[(&str, &str, &str)] = &[
    (
        "hgl_spec/spec/language/generics-and-operators.md",
        "examples.rooms",
        "examples.shapes",
    ),
    (
        "hgl_spec/spec/language/errors-and-diagnostics.md",
        "examples.desk",
        "examples.orders",
    ),
];

/// Named specification examples that still need pending syntax or analysis.
const PENDING_MODULES: &[(&str, &str, &str)] = &[
    (
        "hgl_core/spec/diagnostics.md",
        "examples.diagnostics",
        "DBG-1 to DBG-6 (#434, #435)",
    ),
    (
        "hgl_core/spec/collection-operations.md",
        "examples.collections",
        "COLL-1 to COLL-5, SET-3: declared by hgl_core#281 and hgl_core#282",
    ),
    (
        "hgl_core/spec/testing-and-eval.md",
        "examples.eval_signal",
        "CEVAL-2, TST-5: a `signal` input's `bool` replay in an eval (#1286)",
    ),
    (
        "hgl_spec/spec/language/generics-and-operators.md",
        "examples.categories",
        "GEN-10, GEN-29: a type pack written as an expansion (#1336)",
    ),
    (
        "hgl_spec/spec/language/generics-and-operators.md",
        "examples.tuple_specificity",
        "GEN-10, GEN-29: a type pack written as an expansion (#1336)",
    ),
    (
        "hgl_spec/spec/language/generics-and-operators.md",
        "examples.pack_expansion",
        "GEN-10, GEN-29: a type pack written as an expansion (#1336)",
    ),
    (
        "hgl_spec/spec/language/generics-and-operators.md",
        "examples.pack_patterns",
        "GEN-10, GEN-29: a type pack written as an expansion (#1336)",
    ),
    (
        "hgl_spec/spec/language/tests-and-eval.md",
        "examples.signal_trace",
        "TST-5: a `signal` input takes a trace of `true` and `_` (#1286)",
    ),
];

/// The rejection cases of core the compiler does not yet reject, each as
/// `(file, declaration)`, the file under `tests/conformance/language/rejected/`: the
/// `[rejections]` of `crates/hgl_hgraph/ci/unsupported_cases.toml`, which
/// `hgl_build_tool check-core` reads too, so that the two agree. Each is
/// listed under a reason that names the rule not yet built.
fn unrejected() -> Vec<(String, String)> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../hgl_hgraph/ci/unsupported_cases.toml");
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

/// The lines of the declaration `name` of `text`, from the line that
/// declares it, counted from 1, to the line before the next declaration.
fn declaration_lines(text: &str, name: &str) -> std::ops::Range<usize> {
    let lines: Vec<&str> = text.lines().collect();
    let starts = |line: &str| {
        ["fn ", "const fn ", "struct ", "enum ", "native "]
            .iter()
            .any(|word| line.starts_with(word))
    };
    let first = lines
        .iter()
        .position(|line| starts(line) && line.contains(&format!(" {name}")))
        .unwrap_or_else(|| panic!("no declaration `{name}`"));
    let end = lines[first + 1..]
        .iter()
        .position(|line| starts(line) || line.starts_with("/**"))
        .map_or(lines.len(), |after| first + 1 + after);
    first + 1..end + 1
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
    // The samples of each document's each module, together.
    let mut groups: BTreeMap<(String, String), Vec<&common::Sample>> = BTreeMap::new();
    for sample in &samples {
        // `origin` is `document:line`.
        let document = sample.origin.rsplit_once(':').unwrap().0.to_string();
        let (path, _) = header(&sample.text);
        groups.entry((document, path)).or_default().push(sample);
    }

    let mut programs: Vec<Vec<&common::Sample>> = Vec::new();
    for group in groups.into_values() {
        let parts: Vec<Option<String>> =
            group.iter().map(|sample| header(&sample.text).1).collect();
        let named = parts.iter().flatten().count();
        // Files of one module: at most one unnamed, the rest parts.
        if group.len() > 1 && named + 1 >= group.len() {
            programs.push(group);
        } else {
            // Separate examples that happen to use one module name.
            programs.extend(group.into_iter().map(|sample| vec![sample]));
        }
    }

    let mut failures = Vec::new();
    let mut met = vec![0; PENDING_MODULES.len()];
    let mut assembled = 0;
    let mut rejections = 0;
    for program in &programs {
        let mut files: Vec<(&str, &str)> = program
            .iter()
            .map(|sample| (sample.origin.as_str(), sample.text.as_str()))
            .collect();
        let (first_file, first_text) = files[0];
        let path = first_file.rsplit_once(':').expect("example origin").0;
        let (module, _) = header(first_text);
        // An example that imports another of its document's examples is
        // analysed beside it (UNIT-3, ERR-16).
        let imports: Vec<&str> = IMPORTS_BESIDE
            .iter()
            .filter(|(file, name, _)| *file == path && *name == module)
            .map(|(_, _, imported)| *imported)
            .collect();
        for name in &imports {
            let imported = samples
                .iter()
                .find(|sample| {
                    sample
                        .origin
                        .rsplit_once(':')
                        .is_some_and(|(file, _)| file == path)
                        && header(&sample.text).0 == *name
                })
                .unwrap_or_else(|| panic!("{module} imports the example {name}"));
            files.push((&imported.origin, &imported.text));
        }
        let checked = check_broken(&files);
        // What each file says is rejected, as `file:line category/code`.
        let mut expected: Vec<String> = files
            .iter()
            .flat_map(|(name, text)| {
                let (path, _) = header(text);
                let stated = STATED_IN_PROSE
                    .iter()
                    .filter(move |(module, _)| *module == path)
                    .flat_map(|(_, findings)| findings.iter())
                    .map(|&(line, code)| (line, code.to_string()));
                expected_rejections(text)
                    .into_iter()
                    .chain(stated)
                    .map(move |(line, code)| format!("{name}:{line} {code}"))
            })
            .collect();
        // A finding is at `file:line:column`; the column is dropped.
        let mut found: Vec<String> = checked
            .findings
            .iter()
            .map(|finding| {
                let (line, _column) = finding.at.rsplit_once(':').unwrap();
                format!("{line} {}", finding.code)
            })
            .collect();
        expected.sort();
        found.sort();
        let accepted = checked.front_end_errors == 0 && found == expected;
        if let Some((index, (_, _, reason))) = PENDING_MODULES
            .iter()
            .enumerate()
            .find(|(_, (file, name, _))| *file == path && *name == module)
        {
            met[index] += 1;
            assert!(
                !accepted,
                "{path}: {module} now passes: remove its pending entry ({reason})"
            );
            continue;
        }
        rejections += expected.len();
        if !accepted {
            failures.push(format!(
                "{}: expected {expected:?}, found {found:?}\n{}",
                files[0].0, checked.report
            ));
        }
        assert_eq!(checked.modules().len(), 1 + imports.len(), "{}", files[0].0);
        assembled += usize::from(program.len() > 1);
    }
    assert!(
        failures.is_empty(),
        "{} of {} example programs are not as they say:\n{}",
        failures.len(),
        programs.len(),
        failures.join("\n")
    );
    for ((file, module, reason), count) in PENDING_MODULES.iter().zip(&met) {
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
    let samples = hgl_files("hgl_core/tests/conformance");
    let mut modules: BTreeMap<String, Vec<&common::Sample>> = BTreeMap::new();
    for sample in samples
        .iter()
        .filter(|sample| !under(sample, REJECTED_ROOT))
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
        let checked = check(&files);
        assert!(checked.findings.is_empty(), "{path}: {}", checked.report);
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
}

/// TST-12, CONF-3: core's source rejections, `conformance.language.rejected`,
/// are each rejected with the code their `# expect-error` annotation
/// names, on the line it applies to, and with nothing else.
/// The mapping cases include a call without a split argument (MAP-3)
/// and a dictionary reduction whose callback lacks the laws (RED-4).
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn the_conformance_rejections_are_rejected_as_annotated() {
    let samples: Vec<common::Sample> = hgl_files("hgl_core/tests/conformance")
        .into_iter()
        .filter(|sample| under(sample, REJECTED_ROOT))
        .collect();
    assert!(!samples.is_empty(), "core states source rejections");
    let files: Vec<(&str, &str)> = samples
        .iter()
        .map(|sample| (sample.origin.as_str(), sample.text.as_str()))
        .collect();
    let checked = check(&files);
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
                .map(move |(line, code)| format!("{name}:{line} {code}"))
        })
        .collect();
    let mut found: Vec<String> = checked
        .findings
        .iter()
        .map(|finding| {
            let (line, _column) = finding.at.rsplit_once(':').unwrap();
            format!("{line} {}", finding.code)
        })
        .collect();
    expected.sort();
    found.sort();
    assert!(!expected.is_empty());
    assert_eq!(found, expected, "{}", checked.report);
    assert_eq!(checked.modules().len(), 1);
    assert_eq!(checked.modules()[0].path, "conformance.language.rejected");
}
