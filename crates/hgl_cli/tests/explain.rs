//! `hgl explain`: the rules and the catalogue it carries against the pins,
//! and the command as a user runs it.
//!
//! The command's own reader is compiled into this program, so that every
//! rule and code is looked up without a process for each.

mod common;

#[allow(dead_code)]
#[path = "../src/explain/chapters.rs"]
mod chapters;
#[allow(dead_code)]
#[path = "common/markdown.rs"]
mod markdown;
#[allow(dead_code)]
#[path = "../src/explain/reference.rs"]
mod reference;
#[allow(dead_code)]
#[path = "common/rules.rs"]
mod rules;
#[allow(dead_code)]
#[path = "../src/explain/table.rs"]
mod table;

use std::collections::BTreeSet;

use common::{PROGRESS, argument, hgl, hgl_with, scratch, text, workspace, write};
use hgl_diagnostics::catalogue;
use markdown::{markdown_in, read_text};
use reference::{Found, Reference, plain, rows_in};
use rules::{rule_head, rule_parts, rules_defined};
use serde_json::Value;
use table::Kind;

/// Runs `hgl explain` and gives its standard output.
fn explained(arguments: &[&str]) -> String {
    let output = hgl(&[&["explain"][..], arguments].concat());
    assert_eq!(
        output.status.code(),
        Some(0),
        "{arguments:?}: {}",
        text(&output.stderr)
    );
    assert_eq!(text(&output.stderr), "", "{arguments:?}");
    text(&output.stdout)
}

#[test]
fn the_program_carries_every_chapter_of_the_pins() {
    let mut pinned = BTreeSet::new();
    for (repository, folder) in [("hgl_spec", "spec/language"), ("hgl_core", "spec")] {
        let directory = match repository {
            "hgl_spec" => workspace().join("spec/hgl_spec/spec/language"),
            "hgl_core" => workspace().join("spec/hgl_core/spec"),
            _ => unreachable!("a specification pin"),
        };
        for path in markdown_in(&directory) {
            let name = path.file_name().unwrap().to_str().unwrap();
            if name != "README.md" {
                pinned.insert((repository, format!("{folder}/{name}"), read_text(&path)));
            }
        }
    }
    let carried: BTreeSet<_> = chapters::CHAPTERS
        .iter()
        .map(|chapter| {
            let text = chapter.text.replace("\r\n", "\n");
            (chapter.repository, chapter.path.to_owned(), text)
        })
        .collect();
    let names = |set: &BTreeSet<(&str, String, String)>| {
        set.iter()
            .map(|(repository, path, _)| format!("{repository}/{path}"))
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&carried), names(&pinned));
    assert!(carried == pinned, "a chapter's text is not the pin's");
}

#[test]
fn every_rule_of_the_pins_is_found() {
    let reference = Reference::read();
    let whole: BTreeSet<&str> = reference
        .rules
        .iter()
        .filter(|rule| rule.title.is_none())
        .map(|rule| rule.id.as_str())
        .collect();
    let defined: BTreeSet<&str> = rules_defined().keys().map(String::as_str).collect();
    assert_eq!(whole, defined);
    let mut ids = BTreeSet::new();
    for rule in &reference.rules {
        assert!(ids.insert(&rule.id), "{} is there twice", rule.id);
        assert!(!rule.text.is_empty(), "{}", rule.id);
        assert!(!rule.chapter.is_empty(), "{}", rule.id);
        assert!(rule.title.as_deref() != Some(""), "{}", rule.id);
        assert!(
            matches!(reference.find(&rule.id), Some(Found::Rule(found)) if found.id == rule.id)
        );
    }
}

/// The codes are those of `hgl_diagnostics::catalogue`, which has its own
/// test against the pin.
#[test]
fn every_code_and_each_rule_it_cites_is_found() {
    let reference = Reference::read();
    let of = |kind: Kind| {
        reference
            .rows
            .iter()
            .filter(move |row| row.kind == kind)
            .map(|row| (row.category.as_deref(), row.code.as_str()))
            .collect::<Vec<_>>()
    };
    let source: Vec<_> = catalogue::SOURCE_CODES
        .iter()
        .map(|(category, code)| (Some(category.as_str()), *code))
        .collect();
    let alone = |codes: &[&'static str]| codes.iter().map(|code| (None, *code)).collect::<Vec<_>>();
    assert_eq!(of(Kind::Rejection), source);
    assert_eq!(of(Kind::Failure), alone(catalogue::EXECUTION_CODES));
    assert_eq!(of(Kind::Warning), alone(catalogue::WARNING_CODES));

    for row in &reference.rows {
        for name in [&row.code, &row.written()] {
            assert!(
                matches!(reference.find(name), Some(Found::Code(rows)) if rows.iter().any(|found| std::ptr::eq(*found, row))),
                "{name}"
            );
        }
        // Each ID that the row writes is of a rule, and the rule names the code.
        let condition = row.condition.as_deref().unwrap_or_default();
        for id in rule_head::words(condition) {
            let whole = id.trim_end_matches(|c: char| c.is_ascii_lowercase());
            if rule_parts(whole).is_some() && !id.starts_with("UTF-") {
                assert!(
                    row.rules.iter().any(|rule| rule == id),
                    "{}: {id}",
                    row.code
                );
            }
        }
        for id in &row.rules {
            assert!(reference.rule(id).is_some(), "{}: {id}", row.code);
            assert!(reference.rows_of(id).iter().any(|of| of.code == row.code));
        }
    }
}

/// hgl_spec#331: the pinned chapter as it stands, with the columns of its
/// tables alone changed. Only a blank line parts the execution table from the
/// source table, and no heading or sentence says which it is.
#[test]
fn the_pinned_layout_with_the_new_columns_keeps_each_kind() {
    let heads = [
        "| Category | Code |",
        "| Execution code |",
        "| Warning code |",
        "| Code |",
    ];
    let reference = Reference::read();
    let mut expected = reference.rows.iter();
    let (mut tables, mut inside) = (0, false);
    let mut text = String::new();
    for line in reference.catalogue.text.lines() {
        if heads.iter().any(|head| line.starts_with(head)) {
            tables += 1;
            inside = true;
            text.push_str("| Code | Category | Rule | Status |\n");
            continue;
        }
        inside &= line.starts_with('|');
        if !inside {
            text.push_str(line);
        } else if line.starts_with("| ---") {
            text.push_str("| --- | --- | --- | --- |");
        } else {
            let row = expected.next().expect("each line of a table is a row");
            let category = row.category.as_deref().unwrap_or_default();
            let (code, rules) = (&row.code, row.rules.join(", "));
            text.push_str(&format!("| `{code}` | {category} | {rules} | agreed |"));
        }
        text.push('\n');
    }
    assert!(expected.next().is_none());
    assert_eq!(tables, 3);

    let read = |rows: &[reference::Row]| -> Vec<_> {
        rows.iter()
            .map(|row| (row.written(), row.kind, row.rules.clone()))
            .collect()
    };
    assert_eq!(
        read(&rows_in(&text, &reference.rules)),
        read(&reference.rows)
    );
}

/// hgl_spec#331: the columns are found by their headings. Where the codes'
/// heading does not say what they are given for, a source category says that
/// it is a rejection. Without one the section's heading or the paragraph
/// before the table tells a warning. The codes themselves do not:
/// `key.unstable` is in two tables, and `new.code` in no list of the compiler.
#[test]
fn a_catalogue_of_another_form_is_read_by_its_headings() {
    let rules = Reference::read().rules;
    let form = "| Code | Category | Rule | Status |\n| --- | --- | --- | --- |\n";
    let rows = rows_in(
        &format!(
            "## Diagnostic catalog\n\nSource categories: `type`.\n\n\
             {form}| `type.mismatch` | type | [EXPR-5](x.md), TYPE-16e | agreed |\n\n\
             {form}| `key.unstable` | | TYPE-1 | agreed |\n\
             | `tool.failed` | build | TYPE-1 | agreed |\n\n\
             The execution\ncodes are:\n\n\
             {form}| `new.code` | — | TYPE-1 | agreed |\n\n\
             ### Warning codes\n\nEach is at a place.\n\n\
             {form}| `new.code` | | ERR-10 | agreed |\n\n\
             ## Forms\n\n```hgl\n# warning\n```\n\n\
             {form}| `new.code` | type | ERR-12 | agreed |\n\n\
             | Form | Codes |\n| --- | --- |\n| `a.b` | `c.d` |\n"
        ),
        &rules,
    );
    let read: Vec<_> = rows.iter().map(|row| (row.written(), row.kind)).collect();
    assert_eq!(
        read,
        [
            ("type/type.mismatch".to_owned(), Kind::Rejection),
            ("key.unstable".to_owned(), Kind::Failure),
            // Not a source category, and still the row's own.
            ("build/tool.failed".to_owned(), Kind::Failure),
            ("new.code".to_owned(), Kind::Failure),
            ("new.code".to_owned(), Kind::Warning),
            ("type/new.code".to_owned(), Kind::Rejection),
        ]
    );
    assert_eq!(rows[0].status.as_deref(), Some("agreed"));
    assert_eq!(rows[0].condition, None);
    assert_eq!(rows[0].rules, ["EXPR-5", "TYPE-16e"]);
    assert_eq!(rows[1].rules, ["TYPE-1"]);
    let categories: Vec<_> = rows.iter().map(|row| row.category.as_deref()).collect();
    assert_eq!(
        categories,
        [Some("type"), None, Some("build"), None, None, Some("type")]
    );

    // The present form's headings say it alone.
    let named = rows_in(
        "| Execution code | Required condition |\n| --- | --- |\n| `new.code` | x |\n\n\
         | Warning code | Condition |\n| --- | --- |\n| `new.code` | x |\n",
        &rules,
    );
    let kinds: Vec<_> = named.iter().map(|row| row.kind).collect();
    assert_eq!(kinds, [Kind::Failure, Kind::Warning]);

    let old = rows_in(
        "| Category | Code | Condition / primary location |\n\
         | --- | --- | --- |\n\
         | parse | `a.b` | `x \\| y` is not UTF-8 (LEX-16); byte |\n",
        &rules,
    );
    assert_eq!(
        old[0].condition.as_deref(),
        Some("`x | y` is not UTF-8 (LEX-16); byte")
    );
    assert_eq!(old[0].rules, ["LEX-16"]);
}

#[test]
fn text_for_a_terminal_has_no_links_and_keeps_code() {
    let code = "```hgl\nlet a = [b](c) # **d**\n```";
    assert_eq!(
        plain(&format!(
            "**A**, [the `b`\ncontract](https://example.org/x) and `[c](d)`.\n\n{code}\n\n| a | b |\n| --- | --- |\n| [e](f) | *g* |"
        )),
        format!(
            "A, the `b`\ncontract and `[c](d)`.\n\n{code}\n\n| a | b |\n| --- | --- |\n| e | g |"
        )
    );
}

#[test]
fn a_rule_is_shown_with_its_heading_and_its_codes() {
    let shown = explained(&["EXPR-5"]);
    assert!(
        shown.starts_with(
            "EXPR-5 (Expressions and bindings)\n\
             hgl_spec: spec/language/expressions-and-bindings.md\n\n\
             An expected type contextualizes literals"
        ),
        "{shown}"
    );
    assert!(shown.contains("\nCodes:\n"), "{shown}");
    assert!(!shown.contains("EXPR-6."), "{shown}");
    // A rule of core, and a part of a rule.
    assert!(explained(&["CAP-8"]).contains("| `clock.now` |"));
    // A table that the rule introduces is its own, and no other is: after
    // OPS-17 the chapter's table of operators follows.
    assert!(explained(&["LIFT-2"]).contains("| Cycle |"));
    let window = explained(&["OPS-17"]);
    assert!(
        window.contains("7. The candidates are temporal"),
        "{window}"
    );
    assert!(!window.contains("| Operator |"), "{window}");
    let part = explained(&["TYPE-16e"]);
    assert!(
        part.starts_with("TYPE-16e: A list's delta: its size ("),
        "{part}"
    );
}

#[test]
fn a_code_is_shown_in_both_its_forms() {
    // `type.mismatch` can cite one rule or more as the pin moves.
    let alone = explained(&["type.mismatch"]);
    assert_eq!(alone, explained(&["type/type.mismatch"]));
    assert!(
        alone.starts_with("type/type.mismatch: the source is rejected\nCategory: type\n"),
        "{alone}"
    );
    // One rule is shown whole.
    let one = explained(&["string.invalid_escape"]);
    assert!(one.contains(&explained(&["LEX-24"])), "{one}");
    // A code of two tables is shown for each.
    let both = explained(&["key.unstable"]);
    assert!(both.contains("type/key.unstable: the source is rejected"));
    assert!(both.contains("\nkey.unstable: a running program fails"));
}

#[test]
fn an_unknown_name_is_an_error_that_names_the_nearest() {
    for (name, near) in [
        ("type.mismach", Some("type.mismatch")),
        ("name/type.mismatch", Some("type/type.mismatch")),
        // The limit holds for a wrong category too, and so does the order.
        ("xxxxxxxxxxxxxxxxxxxx/type.mismatch", None),
        ("x/key.unstable", Some("key.unstable")),
        // This code is in the source table alone, always with a category.
        ("x/type.mismatch", Some("type.mismatch")),
        ("expr-5", Some("EXPR-5")),
        ("nothing-like-this", None),
        // A third of the longer name may differ.
        ("EXP5", Some("EXPR-5")),
        // Of several as near as one another none is meant more than the others.
        ("LEX-0", None),
        // `TEN-12`, `TIME-12` and `TST-12`.
        ("TI-12", None),
    ] {
        let output = hgl(&["explain", name]);
        assert_eq!(output.status.code(), Some(2), "{name}");
        assert_eq!(text(&output.stdout), "", "{name}");
        let near = near.map_or(String::new(), |near| format!("; did you mean `{near}`?"));
        assert_eq!(
            text(&output.stderr),
            format!("hgl: the specification has no rule and no code `{name}`{near}\n")
        );
    }
}

#[test]
fn json_is_one_versioned_record() {
    let read = |name: &str| -> Value {
        serde_json::from_str(&explained(&[name, "--json"])).expect("the record is JSON")
    };
    let rule = read("LEX-24");
    assert_eq!(rule["version"], 1);
    assert_eq!(rule["rule"]["id"], "LEX-24");
    assert_eq!(rule["rule"]["repository"], "hgl_spec");
    assert_eq!(rule["rule"]["path"], "spec/language/source-text.md");
    assert!(rule["rule"]["title"].is_null());
    let codes = rule["rule"]["codes"].as_array().unwrap();
    assert!(
        codes
            .iter()
            .any(|code| code["code"] == "string.invalid_escape"
                && code["category"] == "parse"
                && code["kind"] == "rejection"),
        "{codes:?}"
    );

    let code = read("parse/string.invalid_escape");
    assert_eq!(code["version"], 1);
    assert_eq!(code["code"], "string.invalid_escape");
    // What a relative link of a row is relative to.
    assert_eq!(
        code["catalogue"],
        serde_json::json!({
            "repository": "hgl_spec",
            "path": "spec/language/errors-and-diagnostics.md",
        })
    );
    assert_eq!(code["rows"][0]["category"], "parse");
    assert_eq!(code["rows"][0]["rules"], serde_json::json!(["LEX-24"]));
    assert_eq!(code["rules"][0]["id"], "LEX-24");
    assert_eq!(code["rule"], rule["rule"]);
    // More than one rule: their headings alone.
    let several = read("string.unclosed");
    assert!(several["rules"].as_array().unwrap().len() > 1);
    assert!(several["rule"].is_null());
}

/// The line is the last of a failed check, once for all its reports, where
/// the command knows the code of one.
#[test]
fn a_failed_check_names_the_command_once() {
    const LINE: &str = "`hgl explain CODE` shows the rule";
    let root = scratch("hint");
    let wrong = write(
        &root,
        "wrong.hgl",
        "module m\nconst fn a() -> i64 => \"a\"\nconst fn b() -> i64 => \"b\"\n",
    );
    let failed = hgl(&["check", &wrong]);
    assert_eq!(failed.status.code(), Some(1));
    let said = text(&failed.stderr);
    assert_eq!(
        said.matches("error[type/type.mismatch]").count(),
        2,
        "{said}"
    );
    assert_eq!(said.matches(LINE).count(), 1, "{said}");
    assert_eq!(said.lines().last(), Some(LINE), "{said}");

    // The summary of the progress goes before it.
    let shown = hgl_with(&["check", &wrong], &[(PROGRESS, "plain")]);
    let said = text(&shown.stderr);
    let last: Vec<_> = said.lines().rev().take(2).collect();
    assert_eq!(last[0], LINE, "{said}");
    assert!(last[1].starts_with("hgl: done: "), "{said}");
    assert_eq!(said.matches("hgl: done").count(), 1, "{said}");

    // The command knows no code of the compiler's own.
    let print = write(
        &root,
        "print.hgl",
        "module p\nfn log(x: i64) {\n    when { debug_print(\"{}\", x) }\n}\n",
    );
    let denied = hgl(&["check", "--deny", "debug-print", &print]);
    assert_eq!(denied.status.code(), Some(1));
    let said = text(&denied.stderr);
    assert_eq!(said.matches("error[").count(), 1, "{said}");
    assert!(said.contains("denied.debug_print"), "{said}");
    assert!(!said.contains(LINE), "{said}");
    let unknown = hgl(&["explain", "denied.debug_print"]);
    assert_eq!(unknown.status.code(), Some(2));

    // FN-20: a program's own code is its own, also where the compiler has one
    // that is spelled the same.
    let own = write(
        &root,
        "own.hgl",
        "module q\n\nerrors { \"type.mismatch\" }\n\n\
         const fn ordered(x: i64) -> i64\n    expect (x > 0) raises \"type.mismatch\"\n=> x\n\n\
         const fn bad() -> i64 => ordered(0)\n",
    );
    let raised = hgl(&["check", &own]);
    assert_eq!(raised.status.code(), Some(1));
    let said = text(&raised.stderr);
    assert_eq!(said.matches("error[").count(), 1, "{said}");
    assert!(said.contains("error[constraint/type.mismatch]"), "{said}");
    assert!(!said.contains(LINE), "{said}");

    // CORE-11: a list with a call fails the check without a code.
    let open = write(
        &root,
        "open.hgl",
        "module o\nexport operator one<T>(value: T) -> i64\n\
         impl const fn one<T>(value: T) -> i64 => 1\n\
         export const fn use_it(x: i64) -> i64 => one(x)\n",
    );
    let listed = hgl(&["check", "--open-calls", &open]);
    assert_eq!(listed.status.code(), Some(1));
    assert_eq!(text(&listed.stderr), "");
    assert!(text(&listed.stdout).contains("\"finding\""));

    let json = hgl(&["check", "--json", &wrong]);
    assert!(!text(&json.stderr).contains(LINE));
    let right = write(&root, "right.hgl", "module n\nconst fn a() -> i64 => 1\n");
    assert_eq!(text(&hgl(&["check", &right]).stderr), "");
}

/// The program in an empty directory explains a rule.
/// `scripts/package-release.sh` asks the same of a release's own.
///
/// It is a hard link where one can be made. A program that another test starts
/// while this one writes a copy inherits the open file, and the copy cannot run
/// ("Text file busy", #5714).
#[test]
fn the_program_alone_explains_a_rule() {
    let root = scratch("alone");
    let name = if cfg!(windows) { "hgl.exe" } else { "hgl" };
    let alone = root.join(name);
    let program = hgl_test_paths::path!("CARGO_BIN_EXE_hgl")
        .canonicalize()
        .unwrap();
    if std::fs::hard_link(&program, &alone).is_err() {
        std::fs::copy(&program, &alone).unwrap();
    }
    let output = std::process::Command::new(argument(&alone))
        .args(["explain", "EXPR-5"])
        .current_dir(&root)
        .env_clear()
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", text(&output.stderr));
    assert!(text(&output.stdout).starts_with("EXPR-5 "));
}
