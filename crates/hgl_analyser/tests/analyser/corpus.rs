//! The analyser over the HGL of the pinned specification and core.
//!
//! The analyser reads modules, declarations, imports, names and written
//! types so far, so this checks that much of each example: its
//! declarations do not clash, its parts assemble, and its types are
//! formed as the rules require. It says nothing yet of what an
//! expression is.

use crate::common;

use std::collections::BTreeMap;

use common::{
    check_broken, check_broken_isolated, example_modules, expected_rejections, hgl_files, spec_hgl,
    split_lines,
};

/// The module path and part name on a sample's `module` line.
fn header(text: &str) -> (String, Option<String>) {
    let line = split_lines(text.trim_start_matches('\u{feff}').trim_start())
        .into_iter()
        .next()
        .unwrap_or("");
    let mut words = line.split_whitespace();
    assert_eq!(words.next(), Some("module"), "{line}");
    let path = words.next().unwrap_or("").to_string();
    let part = match (words.next(), words.next()) {
        (Some("part"), Some(part)) => Some(part.to_string()),
        _ => None,
    };
    (path, part)
}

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
    // GEN-16i: warnings, which the text says beside each.
    (
        "examples.generic_operator_option",
        &[(6, "warning/requires.incomplete")],
    ),
    (
        "examples.requirement_callable",
        &[(29, "warning/requires.unused")],
    ),
    ("examples.field_types", &[(29, "warning/requires.unused")]),
    (
        "examples.field_types_view",
        &[(22, "warning/requires.unused")],
    ),
    (
        "examples.requirement_repeat",
        &[(19, "warning/requires.unused")],
    ),
    (
        "examples.requirement_matches_body",
        &[
            (8, "warning/requires.unused"),
            (11, "warning/requires.incomplete"),
            (16, "warning/requires.excluded"),
        ],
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

/// Examples whose document shows them compiled together with applications:
/// the document, the module and the applications. UNIT-14's module declares
/// an operator, and each application gives it its candidate.
const APPLICATIONS_BESIDE: &[(&str, &str, &[&str])] = &[(
    "hgl_spec/spec/language/units-and-names.md",
    "examples.charges",
    &["examples.charges.retail", "examples.charges.wholesale"],
)];

/// Named specification examples that still need pending syntax or analysis.
const PENDING_MODULES: &[(&str, &str, &str)] = &[
    (
        "hgl_spec/explanations/services-and-adaptors.md",
        "market",
        "a sketch: it leaves out its types, four functions and a body (hgl_spec#607)",
    ),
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
        "hgl_core/spec/tenor-operations.md",
        "examples.fiscal",
        "TEN-10: Core does not declare `end_of_month` yet (hgl_core#744)",
    ),
    (
        "hgl_spec/spec/language/control-flow-and-sources.md",
        "examples.branch_sample",
        "CTRL-13: the option of an `if`, `if{tick_on_change: false}` (#2279)",
    ),
    (
        "hgl_spec/spec/language/control-flow-and-sources.md",
        "examples.branch_window",
        "CTRL-13: the option of an `if`, `if{tick_on_change: false}` (#2279)",
    ),
    (
        "hgl_spec/spec/language/control-flow-and-sources.md",
        "examples.choice",
        "CTRL-13: the option of an `if`, `if{tick_on_change: false}` (#2279)",
    ),
    (
        "hgl_spec/spec/language/errors-and-diagnostics.md",
        "examples.result_connections",
        "ERR-12, ERR-15: a graph's plain connection given as a `result<T, error>` (#2157)",
    ),
    (
        "hgl_spec/spec/language/errors-and-diagnostics.md",
        "examples.result_whole_payload",
        "ERR-12, ERR-15: a graph's plain connection given as a `result<T, error>` (#2157)",
    ),
    (
        "hgl_spec/spec/language/functions-and-phases.md",
        "examples.fixed_reads",
        "FN-1, UNIT-13: a call, an `if` or a constructor on constants given to a `const` parameter (#2414)",
    ),
    (
        "hgl_spec/spec/language/generics-and-operators.md",
        "examples.assignment_through",
        "GEN-20g, FN-15: a place reached through a `T?` given to a `var` parameter (#2589)",
    ),
    (
        "hgl_spec/spec/language/generics-and-operators.md",
        "examples.generic_requires_of_callee",
        "GEN-7c: reject a body that gives its function and pack on and does not state what the callee requires (#2367)",
    ),
    (
        "hgl_spec/spec/language/generics-and-operators.md",
        "examples.generic_value_given",
        "GEN-8c, UNIT-13: a call on constants given to a generic value parameter (#2414)",
    ),
    (
        "hgl_spec/spec/language/generics-and-operators.md",
        "examples.generic_whole_read",
        "TIME-7, GEN-7q: an input returned to a result of its type passes on its delta (#2417)",
    ),
    (
        "hgl_spec/spec/language/generics-and-operators.md",
        "examples.instantiate_requests",
        "GEN-8a: reject an `instantiate` request that nothing admits (#2385)",
    ),
    (
        "hgl_spec/spec/language/generics-and-operators.md",
        "examples.law_passed_on",
        "GEN-18b: reject a call that leaves a law the body does not state to its default (#2407)",
    ),
    (
        "hgl_spec/spec/language/generics-and-operators.md",
        "examples.pack_any_binds",
        "GEN-3c, GEN-10b: a binding must make every term of a `requires` true (#2415)",
    ),
    (
        "hgl_spec/spec/language/generics-and-operators.md",
        "examples.requires_bindings",
        "GEN-3c: a binding must make every term of a `requires` true (#2415), and one from a type that names the caller's parameter (#2398)",
    ),
    (
        "hgl_spec/spec/language/generics-and-operators.md",
        "examples.requires_membership",
        "GEN-3b, GEN-7: a listed type or value that the same `requires` rules out (#2404)",
    ),
    (
        "hgl_spec/spec/language/generics-and-operators.md",
        "examples.selection_exact_match",
        "GEN-5l: an `if` with a literal and a `.member` (#2328), and the entries of a tuple written out (#2438)",
    ),
    (
        "hgl_spec/spec/language/generics-and-operators.md",
        "examples.selection_integer_literals",
        "GEN-5h: literals the candidates agree on or that stand in a tuple (#2329), and in a constructor (#2277)",
    ),
    (
        "hgl_spec/spec/language/generics-and-operators.md",
        "examples.selection_specificity",
        "GEN-5's illustration writes `tuple<Ts>`, which GEN-10d condition 5 rejects (hgl_spec#503)",
    ),
    (
        "hgl_spec/spec/language/generics-and-operators.md",
        "examples.selection_type_condition",
        "GEN-5j: a condition on a size counts with the candidate's types (#2329)",
    ),
    (
        "hgl_spec/spec/language/generics-and-operators.md",
        "examples.selection_written_value",
        "GEN-5n: a value written in a type outranks a generic value parameter (#2416)",
    ),
    (
        "hgl_spec/spec/language/temporal-model.md",
        "examples.guard_paths",
        "TIME-4: a guard passed on every path holds where the paths meet (#2291)",
    ),
    (
        "hgl_spec/spec/language/temporal-model.md",
        "examples.write_after_invalidate",
        "TIME-7, END-4: reject definite writes after invalidation",
    ),
    (
        "hgl_spec/spec/language/temporal-model.md",
        "examples.own_tick",
        "TIME-9, FN-16: reject output tick reads and give lifecycle diagnostics precedence",
    ),
    (
        "hgl_spec/spec/language/tests-and-eval.md",
        "examples.trace_tolerance",
        "TST-4: the options `abs` and `rel` of a trace comparison (hgl_core#718)",
    ),
    (
        "hgl_spec/spec/language/tests-and-eval.md",
        "examples.signal_trace",
        "TST-5: a `signal` input takes a trace of `true` and `_` (#1286)",
    ),
    (
        "hgl_spec/spec/language/types-and-values.md",
        "examples.delta_struct_removed",
        "TYPE-16i, END-11: check removed fields in struct deltas and accept invalidate(out.b) (#2024)",
    ),
    (
        "hgl_spec/spec/language/types-and-values.md",
        "examples.delta_tuple_removed",
        "TYPE-16i, END-11: check updated and removed tuple positions and accept invalidate(out[1]) (#2024)",
    ),
    (
        "hgl_spec/spec/language/types-and-values.md",
        "examples.date_parts",
        "TYPE-2, GEN-19, IDX-8: the date and clock properties (#2499)",
    ),
    (
        "hgl_spec/spec/language/types-and-values.md",
        "examples.given_list_sizes",
        "TYPE-10: a fixed-size list connection given to a `list<T>` parameter of a value function (#1047) or a node (#1045)",
    ),
    (
        "hgl_spec/spec/language/types-and-values.md",
        "examples.ordinary_structs",
        "TYPE-12: a struct that holds a window is no ordinary value type, and one that holds a `delta` of an atomic is (#2066)",
    ),
    (
        "hgl_spec/spec/language/control-flow-and-sources.md",
        "examples.field_loops",
        "CTRL-7, CTRL-12, ERR-14: a loop over a struct input's fields in a node (#373, #2485)",
    ),
    (
        "hgl_spec/spec/language/control-flow-and-sources.md",
        "examples.result_paths",
        "CTRL-8, CTRL-14: a path that ends in an endless `while` or a full `switch` gives a result (hgl_spec#574)",
    ),
    (
        "hgl_spec/spec/language/errors-and-diagnostics.md",
        "examples.child_reads",
        "ERR-14, TIME-9: an optional child given where a `result<T, error>` is expected (#2648)",
    ),
    (
        "hgl_spec/spec/language/errors-and-diagnostics.md",
        "examples.held_endpoints",
        "ERR-14, FN-16: a `let` that holds a whole input or a child (#2380, #2463)",
    ),
    (
        "hgl_spec/spec/language/errors-and-diagnostics.md",
        "examples.proof_paths",
        "ERR-3, ERR-7: a test of a result proved on each path (hgl_spec#573)",
    ),
    (
        "hgl_spec/spec/language/expressions-and-bindings.md",
        "examples.is_test",
        "EXPR-34, CTRL-16: `is` in an expression (#2779)",
    ),
    (
        "hgl_spec/spec/language/functions-and-phases.md",
        "examples.loop_forms",
        "EXPR-16, EXPR-17: a loop form in a graph over a range with a `const` bound (#2605)",
    ),
    (
        "hgl_spec/spec/language/generics-and-operators.md",
        "examples.generic_requires_in_pass",
        "GEN-7c, GEN-7j: what a callee requires of a loop's name (#2787)",
    ),
    (
        "hgl_spec/spec/language/generics-and-operators.md",
        "examples.requires_parent",
        "GEN-3e: `requires T is Shape` (#2773)",
    ),
    (
        "hgl_spec/spec/language/generics-and-operators.md",
        "examples.selection_nullable_fits",
        "GEN-5c, GEN-5d: a `T?` argument read for an operator's candidate (hgl_spec#564)",
    ),
    (
        "hgl_spec/spec/language/generics-and-operators.md",
        "examples.selection_nullable_output",
        "GEN-5c, ERR-15: a candidate that gives the value of a nullable or `result` output (hgl_spec#564)",
    ),
    (
        "hgl_spec/spec/language/temporal-model.md",
        "examples.nullable_rows",
        "ERR-14, TIME-9: `all_valid` of a nullable struct input (hgl_spec#610)",
    ),
    (
        "hgl_spec/spec/language/temporal-model.md",
        "examples.shape_held",
        "TIME-9a: `valid` of an endpoint declared as an abstract struct (hgl_spec#617)",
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

/// One expected warning in Core's conformance packs (`#1572`), from
/// `crates/hgl_analyser/tests/conformance_warnings.toml`.
struct ExpectedWarning {
    file: String,
    declaration: String,
    code: String,
    count: usize,
}

fn expected_warnings() -> Vec<ExpectedWarning> {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/conformance_warnings.toml");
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

/// Whether `entry`, a `file:line category/code` of one of `files`, stands
/// in one of the declarations `names` of its file.
fn in_declarations(files: &[(&str, &str)], names: &[&str], entry: &str) -> bool {
    let Some((file, rest)) = entry.rsplit_once(':') else {
        return false;
    };
    let line: usize = rest.split_once(' ').unwrap().0.parse().unwrap();
    let (_, text) = files.iter().find(|(origin, _)| *origin == file).unwrap();
    names
        .iter()
        .any(|name| declaration_lines(text, name).contains(&line))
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

/// Checks that the `findings` reported on `files` (each named by `origin`)
/// match the expected warnings from `conformance_warnings.toml` for those
/// files, and nothing else (errors or unlisted warnings fail).
fn check_expected_warnings(files: &[(&str, &str)], findings: &[&common::Finding], report: &str) {
    let warnings = expected_warnings();
    let mut remaining: Vec<(&common::Finding, &str, usize, &str)> = findings
        .iter()
        .map(|finding| {
            let (at_file, rest) = finding.at.rsplit_once(':').unwrap();
            let (at_file, line_str) = at_file.rsplit_once(':').unwrap();
            let _ = rest;
            let line: usize = line_str.parse().unwrap();
            (*finding, at_file, line, finding.code.as_str())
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
        let beside = APPLICATIONS_BESIDE
            .iter()
            .filter(|(file, name, _)| *file == path && *name == module)
            .flat_map(|(_, _, names)| names.iter());
        for name in beside {
            let application = applications
                .iter()
                .find(|sample| {
                    sample
                        .origin
                        .rsplit_once(':')
                        .is_some_and(|(file, _)| file == path)
                        && sample.text.split_whitespace().nth(1) == Some(*name)
                })
                .unwrap_or_else(|| panic!("{module} is shown with the application {name}"));
            files.push((&application.origin, &application.text));
        }
        // The program is one module and each file shown beside it.
        let modules = 1 + files.len() - program.len();
        let checked = check_broken(&files);
        // What each file says is rejected, as `file:line category/code`.
        let mut expected: Vec<String> = files
            .iter()
            .flat_map(|(name, text)| {
                // The second word of a `module` or an `application` line.
                let path = text.split_whitespace().nth(1);
                let stated = STATED_IN_PROSE
                    .iter()
                    .filter(move |(module, _)| Some(*module) == path)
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
        // #1622: `examples.generic_argument_kinds` is checked except for `parameter` and `local`.
        if module == "examples.generic_argument_kinds" {
            let in_gap = |entry: &str| in_declarations(&files, &["parameter", "local"], entry);
            let mut omitted_expected = 0usize;
            expected.retain(|entry| {
                if in_gap(entry) {
                    omitted_expected += 1;
                    false
                } else {
                    true
                }
            });
            assert_eq!(
                omitted_expected, 2,
                "{module}: expected #1622 lines in parameter and local"
            );
            let mut gap_findings = Vec::new();
            found.retain(|entry| {
                if in_gap(entry) {
                    gap_findings.push(entry.clone());
                    false
                } else {
                    true
                }
            });
            assert!(
                gap_findings
                    .iter()
                    .any(|e| e.ends_with(" type/generic.argument_constant"))
                    && gap_findings
                        .iter()
                        .any(|e| e.ends_with(" type/type.not_a_type")),
                "{module}: #1622 gap changed: {gap_findings:?}"
            );
        }
        // FN-7, FN-17: `examples.function_parameters` is checked except for
        // two rejections not built yet, each the only one its declaration
        // states: the connection a direct call gives a `const` parameter
        // (#2448) and a `let` of an anonymous function (#2445).
        if module == "examples.function_parameters" {
            for (name, code, issue) in [
                ("graph_arg", "phase/connection.as_constant", "#2448"),
                ("held_anonymous", "type/function.value", "#2445"),
            ] {
                let in_gap = |entry: &String| in_declarations(&files, &[name], entry);
                let omitted: Vec<String> = expected.extract_if(.., |entry| in_gap(entry)).collect();
                assert!(
                    omitted.len() == 1 && omitted[0].ends_with(&format!(" {code}")),
                    "{module}: `{name}` no longer states {code} alone ({issue}): {omitted:?}"
                );
                let reported: Vec<&String> = found.iter().filter(|entry| in_gap(entry)).collect();
                assert!(
                    reported.is_empty(),
                    "{module}: `{name}` now reports {reported:?}: if {issue} is built, remove its exclusion"
                );
            }
        }
        // #1583: `examples.selectors` still warns `node.no_activation` in `later` only.
        if module == "examples.selectors" {
            let later = declaration_lines(first_text, "later");
            let warning_line = checked
                .findings
                .iter()
                .find_map(|finding| {
                    if finding.code != "warning/node.no_activation" {
                        return None;
                    }
                    let line_num: usize = finding.at.rsplit(':').nth(1)?.parse().ok()?;
                    later.contains(&line_num).then_some(line_num)
                })
                .expect("examples.selectors later should warn node.no_activation (#1583)");
            expected.push(format!(
                "{first_file}:{warning_line} warning/node.no_activation"
            ));
        }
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
        assert_eq!(checked.modules().len(), modules, "{}", files[0].0);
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
                    .map(move |(line, code)| format!("{name}:{line} {code}"))
            })
            .collect();
        let warnings: Vec<&common::Finding> = checked
            .findings
            .iter()
            .filter(|finding| finding.code.starts_with("warning/"))
            .collect();
        check_expected_warnings(&files, &warnings, &checked.report);
        let mut found: Vec<String> = checked
            .front_end_findings
            .iter()
            .chain(&checked.findings)
            .filter(|finding| !finding.code.starts_with("warning/"))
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
    });
}
