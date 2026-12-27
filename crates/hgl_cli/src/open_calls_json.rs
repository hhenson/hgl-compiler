//! The list `hgl check --open-calls` writes for a library's own checks:
//! each operator call of its bodies that a program could redirect, or that
//! the analyser cannot tell of (core's CORE-11), as one JSON object on
//! standard output. `docs/architecture/cli.md` describes the format.
//!
//! It comes after the analyser ([`hgl_analyser::open_calls`]), and judges
//! nothing itself. Places are written as [`check_json`](super::check_json)
//! writes them.

use std::io::Write;

use hgl_analyser::open_calls::{Finding, OpenCall};
use hgl_analyser::selections::Origin;
use hgl_source::SourceMap;
use serde_json::{Value, json};

use super::check_json::location;

/// Writes `{"version": 1, "calls": [...]}` to `writer`, an entry for each of
/// `calls` in their order, the source's. A library whose calls are all
/// closed has an empty array. A failure to write, which a buffered `writer`
/// may hold back until it is flushed, is returned.
pub(super) fn write(
    mut writer: impl Write,
    sources: &SourceMap,
    calls: &[OpenCall],
) -> std::io::Result<()> {
    let mut report = json!({ "version": 1 });
    report["calls"] = calls.iter().map(|open| entry(sources, open)).collect();
    serde_json::to_writer(&mut writer, &report)?;
    writeln!(writer)?;
    writer.flush()
}

/// One call: where it is, its operator, the rule that makes it where no name
/// or symbol does, and the case the finding is of: what it gives the operator
/// and asks of it, and the candidate selected, `null` where none is.
fn entry(sources: &SourceMap, open: &OpenCall) -> Value {
    let (finding, reason) = match open.finding {
        Finding::Open(reason) => ("open", reason),
        Finding::Undecided(reason) => ("undecided", reason),
    };
    let selected = open.selected();
    let operands: Vec<String> = selected
        .iter()
        .flat_map(|selected| &selected.parameters)
        .flat_map(|parameter| &parameter.arguments)
        .map(|argument| argument.ty.to_string())
        .collect();
    json!({
        "finding": finding,
        "reason": reason,
        "operator": open.call.operator.name,
        "rule": match open.call.origin {
            Origin::Implied(rule) => Some(rule),
            Origin::Written => None,
        },
        "location": location(sources, open.call.call),
        "operands": operands,
        "requested": open.case.requested.as_ref().map(|requested| requested.ty.to_string()),
        "candidate": selected
            .map(|selected| location(sources, selected.candidate.identity.at)),
    })
}
