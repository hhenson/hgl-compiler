//! `hgl explain`: the text of a rule, or of a code of the diagnostic
//! catalogue, from the specification that this `hgl` was built with.
//!
//! It stands beside the compiler pipeline: it reads no source, and no stage
//! uses it. [`chapters`] has the specification's text and [`reference`]
//! finds the rules in it, and [`table`] the codes of the catalogue. `docs/architecture/cli.md`
//! describes both forms of the output.

mod chapters;
mod reference;
mod table;
// The one spelling of a rule's head, which the tests and the build tool use too.
#[path = "../tests/common/rule_head.rs"]
mod rule_head;

use std::io::{self, Write};
use std::process::ExitCode;

use clap::Args;
use hgl_diagnostics::{Code, Diagnostics, Severity, catalogue};
use serde_json::{Value, json};

use crate::project::failure;
use reference::{Found, Reference, Row, Rule, plain};
use table::Kind;

/// Arguments of `hgl explain`.
#[derive(Args)]
pub struct ExplainArgs {
    /// A rule, such as `EXPR-5`, or a code, such as `type.mismatch` or
    /// `type/type.mismatch`.
    #[arg(value_name = "RULE|CODE")]
    name: String,

    /// Write versioned JSON to standard output.
    #[arg(long)]
    json: bool,
}

/// Prints what the specification says of the rule or the code.
pub fn run(arguments: &ExplainArgs) -> ExitCode {
    let reference = Reference::read();
    let name = arguments.name.trim();
    let Some(found) = reference.find(name) else {
        let near = reference
            .nearest(name)
            .map(|near| format!("; did you mean `{near}`?"))
            .unwrap_or_default();
        return failure(format!(
            "the specification has no rule and no code `{name}`{near}"
        ));
    };
    let mut stdout = hgl_driver::stdout::lock();
    hgl_driver::stdout::record(if arguments.json {
        write_json(&mut stdout, &reference, &found)
    } else {
        write_text(&mut stdout, &reference, &found)
    });
    ExitCode::SUCCESS
}

/// Whether an error among the reports has a code of the catalogue, which
/// `hgl explain` knows. It knows no code local to this compiler. One that a
/// program lists is the program's own, also where it is spelled as one of the
/// catalogue (FN-20).
pub fn knows_an_error(diagnostics: &Diagnostics) -> bool {
    diagnostics.as_slice().iter().any(|diagnostic| {
        let code = diagnostic.code.as_str();
        diagnostic.severity == Severity::Error
            && matches!(diagnostic.code, Code::Catalogued(_))
            && (catalogue::category_of(code).is_some()
                || catalogue::is_execution(code)
                || catalogue::is_warning(code))
    })
}

/// The last line of a failed check, once for all its reports. The summary of
/// the progress goes before it, so the check has nothing more to print.
pub fn print_hint() {
    hgl_driver::progress::finish();
    eprintln!("`hgl explain CODE` shows the rule");
}

/// The rules that the rows of one code cite, each once.
fn cited<'a>(reference: &'a Reference, rows: &[&Row]) -> Vec<&'a Rule> {
    let mut rules: Vec<&Rule> = Vec::new();
    for id in rows.iter().flat_map(|row| &row.rules) {
        if !rules.iter().any(|rule| rule.id == *id) {
            rules.extend(reference.rule(id));
        }
    }
    rules
}

fn write_text(writer: &mut impl Write, reference: &Reference, found: &Found<'_>) -> io::Result<()> {
    let rows = match found {
        Found::Rule(rule) => return write_rule(writer, reference, rule),
        Found::Code(rows) => rows,
    };
    for row in rows {
        let what = match row.kind {
            Kind::Rejection => "the source is rejected",
            Kind::Failure => "a running program fails",
            Kind::Warning => "a warning",
        };
        writeln!(writer, "{}: {what}", row.written())?;
        if let Some(category) = &row.category {
            writeln!(writer, "Category: {category}")?;
        }
        if let Some(status) = &row.status {
            writeln!(writer, "Status: {}", plain(status))?;
        }
        if let Some(condition) = &row.condition {
            writeln!(writer, "{}", plain(condition))?;
        }
        writeln!(writer)?;
    }
    match cited(reference, rows)[..] {
        [] => writeln!(writer, "The catalogue cites no rule for it."),
        [rule] => write_rule(writer, reference, rule),
        ref rules => {
            writeln!(writer, "Rules, each shown by `hgl explain RULE`:")?;
            for rule in rules {
                writeln!(writer, "  {}", rule.heading())?;
            }
            Ok(())
        }
    }
}

fn write_rule(writer: &mut impl Write, reference: &Reference, rule: &Rule) -> io::Result<()> {
    writeln!(writer, "{}", rule.heading())?;
    writeln!(writer, "{}: {}", rule.source.repository, rule.source.path)?;
    writeln!(writer, "\n{}", plain(&rule.text))?;
    let rows = reference.rows_of(&rule.id);
    if rows.is_empty() {
        return Ok(());
    }
    writeln!(writer, "\nCodes:")?;
    for row in rows {
        let note = match row.kind {
            Kind::Rejection => "",
            Kind::Failure => " (a running program fails)",
            Kind::Warning => " (a warning)",
        };
        writeln!(writer, "  {}{note}", row.written())?;
    }
    Ok(())
}

/// `{"version": 1, "rule": {...}}` for a rule. For a code `code`, `catalogue`,
/// `rows` and `rules` come too, and `rule` is `null` unless the code has one rule.
fn write_json(writer: &mut impl Write, reference: &Reference, found: &Found<'_>) -> io::Result<()> {
    let report = match found {
        Found::Rule(rule) => json!({ "version": 1, "rule": rule_json(reference, rule) }),
        Found::Code(rows) => {
            let rules = cited(reference, rows);
            let only = match rules[..] {
                [rule] => rule_json(reference, rule),
                _ => Value::Null,
            };
            json!({
                "version": 1,
                "code": rows[0].code,
                "catalogue": {
                    "repository": reference.catalogue.repository,
                    "path": reference.catalogue.path,
                },
                "rows": rows.iter().map(|row| row_json(row)).collect::<Vec<_>>(),
                "rules": rules.into_iter().map(heading_json).collect::<Vec<_>>(),
                "rule": only,
            })
        }
    };
    serde_json::to_writer(&mut *writer, &report)?;
    writeln!(writer)
}

fn row_json(row: &Row) -> Value {
    json!({
        "kind": row.kind.name(),
        "category": row.category,
        "condition": row.condition,
        "status": row.status,
        "rules": row.rules,
    })
}

fn heading_json(rule: &Rule) -> Value {
    json!({
        "id": rule.id,
        "title": rule.title,
        "chapter": rule.chapter,
        "section": rule.section,
        "repository": rule.source.repository,
        "path": rule.source.path,
    })
}

fn rule_json(reference: &Reference, rule: &Rule) -> Value {
    let codes: Vec<Value> = reference
        .rows_of(&rule.id)
        .into_iter()
        .map(|row| json!({ "kind": row.kind.name(), "category": row.category, "code": row.code }))
        .collect();
    let mut value = heading_json(rule);
    value["text"] = json!(rule.text);
    value["codes"] = json!(codes);
    value
}
