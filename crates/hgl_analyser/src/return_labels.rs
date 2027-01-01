//! CTRL-6: the warning `switch.return_value`, of a `return` that takes the name
//! `case` before a label on its line: layer 17, beside the entry points of
//! `pipeline`.
//!
//! ```text
//! the typed program --[warn]--> `return`s to end --(pipeline)--> errors of that program --> warnings
//! ```
//!
//! "Where the program would be accepted so too": the other reading is judged by
//! an analysis of the whole program. Each `return` is judged with the others as
//! they stand. One analysis still serves many, one of each owner at a time:
//! ending a `return` changes the body it is in and no signature. So where a
//! program with several ended is accepted, it is with each of them alone.

use std::collections::HashSet;

use hgl_diagnostics::{Category, Diagnostic, Diagnostics, Location, Severity};

use crate::body::OwnerId;
use crate::program::Program;
use crate::rejection_cases::{naming, owners};
use crate::{codes, warning};

/// A `return` with a second reading.
struct Candidate {
    owner: OwnerId,
    /// The name it returns.
    at: Location,
    /// The label after it, as it stands.
    label: String,
}

/// Warns of each `return` of `program`, which has no error, whose other reading
/// is accepted. `judge` gives what is reported of the program with the
/// `return`s that take the names at these places ended before them.
pub(crate) fn warn(
    program: &Program,
    diagnostics: &mut Diagnostics,
    judge: impl Fn(&[Location]) -> Diagnostics,
) {
    // The first of every owner, then the second of each that has two, ...
    let mut rounds: Vec<Vec<Candidate>> = Vec::new();
    let store = &program.body_tree;
    for owner in program.modules.iter().flat_map(owners) {
        let body = store.owner(owner);
        let file = store.files[body.key.file as usize].file;
        let returns = body
            .label_returns
            .iter()
            .map(|found| Candidate {
                owner,
                at: Location::new(file, found.name),
                label: found.label.clone(),
            })
            .filter(|found| !program.acknowledges_warning_at(found.at, codes::SWITCH_RETURN_VALUE));
        for (round, found) in returns.enumerate() {
            if round == rounds.len() {
                rounds.push(Vec::new());
            }
            rounds[round].push(found);
        }
    }
    let mut accepted: Vec<Candidate> = rounds
        .into_iter()
        .flat_map(|round| accepted_of(program, round, &judge))
        .collect();
    accepted.sort_by_key(|found| (found.at.file, found.at.span.start));
    for found in &accepted {
        diagnostics.emit(report(found));
    }
}

/// Those of `round`, one of an owner, whose other reading is accepted.
fn accepted_of(
    program: &Program,
    round: Vec<Candidate>,
    judge: &impl Fn(&[Location]) -> Diagnostics,
) -> Vec<Candidate> {
    let mut accepted = Vec::new();
    let mut open = vec![round];
    while let Some(mut group) = open.pop() {
        if group.is_empty() {
            continue;
        }
        let ended: Vec<Location> = group.iter().map(|found| found.at).collect();
        let found = judge(&ended);
        if !found.has_errors() {
            accepted.append(&mut group);
            continue;
        }
        let count = group.len();
        if count == 1 {
            continue;
        }
        let rejected = rejected_alone(program, &group, &found);
        group.retain(|found| !rejected.contains(&found.owner));
        if group.len() == count {
            // No error says whose it is.
            open.push(group.split_off(count / 2));
        }
        open.push(group);
    }
    accepted
}

/// The owners of `group` that have an error of `found` no other owner of the
/// group can have caused: each is rejected alone too.
fn rejected_alone(program: &Program, group: &[Candidate], found: &Diagnostics) -> HashSet<OwnerId> {
    let members: HashSet<OwnerId> = group.iter().map(|found| found.owner).collect();
    // GEN-5: a candidate is reached without its name, by a symbol.
    let mut declarations = program.modules.iter().flat_map(|unit| &unit.declarations);
    if declarations.any(|declaration| {
        declaration.kind.candidate().is_some()
            && declaration
                .owner
                .is_some_and(|owner| members.contains(&owner))
    }) {
        return HashSet::new();
    }
    let dependent = naming(program, &members);
    let mut errors: Vec<_> = (found.as_slice().iter())
        .filter(|report| report.severity == Severity::Error)
        .map(|report| (report.primary.file, report.primary.span.start))
        .collect();
    errors.sort_unstable();
    (group.iter())
        .filter(|found| {
            let body = program.body_tree.owner(found.owner);
            let span = body.span();
            let first = errors.partition_point(|&at| at < (found.at.file, span.start));
            let inside = errors
                .get(first)
                .is_some_and(|&(file, start)| file == found.at.file && start < span.end);
            // An error in a declaration of a test is in the test's span too.
            inside && body.children.is_empty() && !dependent.contains(&found.owner)
        })
        .map(|found| found.owner)
        .collect()
}

/// The warning: "that it returns `case`", and "that name in parentheses, with
/// the label as it stands".
fn report(found: &Candidate) -> Diagnostic {
    let label = &found.label;
    warning(
        Category::Type,
        codes::SWITCH_RETURN_VALUE,
        found.at,
        format!("this returns `case`, and `{label}` is the next label"),
        "CTRL-6",
    )
    .with_note(format!(
        "without that value, `case {label}` would be a label here: write \
         `return (case) {label}` to return `case`",
    ))
}

#[cfg(test)]
mod tests {
    use hgl_diagnostics::Diagnostics;
    use hgl_driver::source::{CoreBase, ProgramSources, parse_sources_with_core};

    use crate::values::BODY_READS;

    /// The user's bodies read, and the warnings, for a module of `switches`,
    /// each the hook of a node of its own.
    fn read(switches: &[&str]) -> (usize, usize) {
        let mut text = String::from("module m\nconst case: i64 = 7\nconst default: i64 = 3\n");
        for (index, switch) in switches.iter().enumerate() {
            text.push_str(&format!(
                "fn node{index}(x: i64) -> i64 {{\n    when {{ {switch} }}\n}}\n"
            ));
        }
        let inputs = ProgramSources {
            files: vec![("m.hgl".to_string(), text.into_bytes())],
            trees: Default::default(),
        };
        let parsed =
            parse_sources_with_core(&inputs, Default::default(), None, false, CoreBase::shared);
        let files = parsed.unwrap().files;
        BODY_READS.take();
        let mut diagnostics = Diagnostics::new();
        crate::analyse(&files, &mut diagnostics);
        let bodies = BODY_READS.take();
        assert!(!diagnostics.has_errors(), "{diagnostics:?}");
        let user = bodies.iter().filter(|body| body.starts_with("m::"));
        (user.count(), diagnostics.len())
    }

    /// CTRL-6: one analysis judges every node whose other reading is accepted,
    /// and one more those beside nodes whose is not.
    #[test]
    fn many_returns_are_judged_together() {
        let one = "switch x { case 1: return (case) default: return 0 }";
        let two = "switch x { case 1: return case default: return 0 }";
        // `case default:` would be the second label of 3.
        let repeated = "switch x { case 3: return 2 case 1: return case default: return 0 }";
        let (plain, none) = read(&[one; 12]);
        assert!(plain >= 12 && none == 0, "{plain} bodies, {none} warnings");
        let (bodies, warnings) = read(&[two; 12]);
        assert!(bodies <= 2 * plain, "{bodies} bodies, {plain} without");
        assert_eq!(warnings, 12);
        let (bodies, warnings) = read(&[[two; 6], [repeated; 6]].concat());
        assert!(bodies <= 3 * plain, "{bodies} bodies, {plain} without");
        assert_eq!(warnings, 6);
    }
}
