//! The HGL file and line that each statement written names with `#line`.

use super::emit_named;

/// Where the driver gives the files' names, each statement written outside
/// a test, a constant's value and a handler's condition are preceded by
/// the `#line` of their HGL file and line, so that a failure raised there
/// names it; after each piece the unit numbers its lines as its own again,
/// which a test's statements are told to the test host by.
#[test]
fn a_statement_names_its_hgl_file_and_line() {
    let emitted = emit_named(
        &[
            ("demo.apps.hgl", include_str!("../fixtures/demo.apps.hgl")),
            (
                "demo.apps.backtest.hgl",
                include_str!("../fixtures/demo.apps.backtest.hgl"),
            ),
        ],
        &hgl_hgraph::runtime::provides,
        true,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    let text = |path: &str| {
        &emitted
            .output
            .files
            .iter()
            .find(|file| file.path == path)
            .unwrap()
            .text
    };
    let module = text("modules/mod-demo-apps.cpp");
    let lines: Vec<&str> = module.lines().collect();
    // The graph `seeded`: its `put`, on line 26 of its file, set where it is
    // built (FN-9).
    let put = lines
        .iter()
        .position(|line| line.contains("put_GlobalState_str_V<::hgraph::Int>("))
        .expect("the graph's put is written");
    assert_eq!(lines[put - 1], "#line 26 \"demo.apps.hgl\"");
    // After each piece the unit's own numbering again, the line after the
    // directive numbered as it is in the unit.
    for (index, line) in lines.iter().enumerate() {
        if let Some(number) = line
            .strip_prefix("#line ")
            .and_then(|rest| rest.strip_suffix(" \"modules/mod-demo-apps.cpp\""))
        {
            assert_eq!(number.parse::<usize>().unwrap(), index + 2, "{line}");
        }
    }
    assert!(module.contains("\"modules/mod-demo-apps.cpp\""));
    // The host uses the unit's lines for test statements. Calls set their
    // own HGL lines, for failures in wiring too (ERR-17).
    let test_unit = text("modules/test-mod-demo-apps.cpp");
    let test = test_unit
        .split("void the_store_is_set_where_the_graph_is_built_hgl()")
        .nth(1)
        .unwrap();
    let body = &test[..test.find("\n}\n").unwrap()];
    assert!(body.contains("#line 48 \"demo.apps.hgl\""), "{body}");
    assert!(
        body.contains("return ::std::source_location::current();"),
        "{body}"
    );
    for &(line, _) in emitted.output.tests[0].statements() {
        assert!(
            test_unit
                .lines()
                .nth(line - 1)
                .unwrap()
                .contains("statement"),
            "line {line} in {test_unit}"
        );
    }
    // An application's store statements and its run statement.
    let application = text("modules/mod-demo-apps-backtest.cpp");
    let lines: Vec<&str> = application.lines().collect();
    let stored = lines
        .iter()
        .position(|line| line.contains("put_GlobalState_str_V"))
        .unwrap();
    assert_eq!(lines[stored - 1], "#line 9 \"demo.apps.backtest.hgl\"");
    let recorded = lines
        .iter()
        .position(|line| line.contains("record_hgl::of_i64_hgl(wiring_"))
        .unwrap();
    assert_eq!(lines[recorded - 1], "#line 12 \"demo.apps.backtest.hgl\"");
    // A constant's value.
    let constant = lines
        .iter()
        .position(|line| line.contains("static const ::hgraph::Int value_ = 2;"))
        .unwrap();
    assert_eq!(lines[constant - 1], "#line 5 \"demo.apps.backtest.hgl\"");
    // A nested operation can set another HGL line before the unit resumes.
    for mapped in [constant, recorded, stored] {
        let restore = lines
            .iter()
            .enumerate()
            .skip(mapped + 1)
            .find(|(_, line)| line.ends_with("\"modules/mod-demo-apps-backtest.cpp\""))
            .map(|(index, _)| index)
            .unwrap();
        assert_eq!(
            lines[restore],
            format!(
                "#line {} \"modules/mod-demo-apps-backtest.cpp\"",
                restore + 2
            )
        );
    }
}

/// A node a test writes ahead of itself, an eval's lifted call of a value
/// function (TST-8), sets the HGL lines of its statements; the test's own
/// statements, which it tells the test host by their lines in the unit,
/// are numbered as the unit's again after it.
#[test]
fn a_tests_lines_are_the_units_after_a_node_written_ahead_of_it() {
    let emitted = emit_named(
        &[(
            "demo.ahead.hgl",
            concat!(
                "module demo.ahead\n",
                "const fn scale(value: i64) -> i64 => value * 2\n",
                "test a_failure_after_an_eval_of_a_value_function {\n",
                "    assert eval scale(value: [1]) == [2]\n",
                "    assert scale(1) == 3\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
        true,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-demo-ahead.cpp")
        .unwrap()
        .text;
    let lines: Vec<&str> = unit.lines().collect();
    let test = lines
        .iter()
        .position(|line| *line == "void a_failure_after_an_eval_of_a_value_function_hgl()")
        .unwrap();
    // The node ahead of the test sets an HGL line; the last directive
    // before the test numbers the unit's own lines again, so that the line
    // each statement of the test tells the test host is its line in the
    // unit, which the target recorded the statement at.
    assert!(lines[..test].contains(&"#line 4 \"demo.ahead.hgl\""));
    let last = lines[..test]
        .iter()
        .rposition(|line| line.starts_with("#line "))
        .unwrap();
    assert_eq!(
        lines[last],
        format!("#line {} \"modules/mod-demo-ahead.cpp\"", last + 2)
    );
    assert!(lines[test..].contains(&"#line 5 \"demo.ahead.hgl\""));
    let restored = lines
        .iter()
        .rposition(|line| line.starts_with("#line "))
        .unwrap();
    assert_eq!(
        lines[restored],
        format!("#line {} \"modules/mod-demo-ahead.cpp\"", restored + 2)
    );
}

/// A node whose result is a window writes its handlers inside the
/// evaluation that holds what they publish (`windows`), indented, and they
/// set the HGL lines of their statements there too: the unit numbers its
/// own lines again after the node, though it is the module's last
/// declaration, so that a test written after it is told its lines in the
/// unit.
#[test]
fn a_units_lines_are_its_own_again_after_a_window_node() {
    let emitted = emit_named(
        &[(
            "demo.windowed.hgl",
            concat!(
                "module demo.windowed\n",
                "fn collect(reading: i64) -> rolling_window<i64, 3, 2> {\n",
                "    when { return reading }\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
        true,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-demo-windowed.cpp")
        .unwrap()
        .text;
    let lines: Vec<&str> = unit.lines().collect();
    assert!(
        lines
            .iter()
            .any(|line| line.trim_start() == "#line 3 \"demo.windowed.hgl\""),
        "{unit}"
    );
    let last = lines
        .iter()
        .rposition(|line| line.trim_start().starts_with("#line "))
        .unwrap();
    assert_eq!(
        lines[last],
        format!("#line {} \"modules/mod-demo-windowed.cpp\"", last + 2),
        "{unit}"
    );
}
