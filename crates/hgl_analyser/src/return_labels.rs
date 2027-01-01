//! CTRL-6: the warning `switch.return_value`, of a `return` that takes the name
//! `case` before a label on its line: layer 17, beside the entry points of
//! `pipeline`.
//!
//! ```text
//! the typed program --[warn]--> `return`s to end --(pipeline)--> errors of that program --> warnings
//! ```
//!
//! "Where the program would be accepted so too": the other reading is judged by
//! an analysis of the whole program, and each `return` with the others as they
//! stand. One analysis can still serve many. Where a program with several
//! ended has no error, each of them alone has none, unless ending one takes
//! away what another conflicts with. Two things can be taken away:
//!
//! * A label, which another of the same `switch` would repeat. Of any two in
//!   one `switch`, each is therefore judged without the other at least once.
//! * A use in a label, of what a whole-program check compares (TIME-12). A
//!   `return` before a label that uses anything declared is judged alone.
//!
//! An error of several shows nothing of each: two can conflict only with one
//! another. They are judged again in halves, down to one. Only an error that
//! one `return` alone explains, by its code and place, rejects that one.

use std::collections::HashMap;

use hgl_diagnostics::{Category, Diagnostic, Diagnostics, Location, Severity};
use hgl_source::{FileId, Span};

use crate::body::LabelReturn;
use crate::program::Program;
use crate::rejection_cases::owners;
use crate::{codes, warning};

/// A `return` with a second reading.
struct Candidate<'a> {
    /// The name it returns.
    at: Location,
    found: &'a LabelReturn,
    /// Its position among those of one outermost `switch`.
    number: usize,
    /// Whether the program with this one alone ended is accepted, once known.
    accepted: Option<bool>,
}

/// Warns of each `return` of `program`, which has no error, whose other reading
/// is accepted. `judge` gives what is reported of the program with the
/// `return`s that take the names at these places ended before them.
pub(crate) fn warn(
    program: &Program,
    diagnostics: &mut Diagnostics,
    judge: impl Fn(&[Location]) -> Diagnostics,
) {
    let store = &program.body_tree;
    let mut candidates: Vec<Candidate> = Vec::new();
    for owner in program.modules.iter().flat_map(owners) {
        let body = store.owner(owner);
        let file = store.files[body.key.file as usize].file;
        let mut numbers: HashMap<_, usize> = HashMap::new();
        for found in &body.label_returns {
            let code = codes::SWITCH_RETURN_VALUE;
            if program.acknowledges_warning_in(owner, found.name, code) {
                continue;
            }
            let next = numbers.entry(found.within).or_default();
            candidates.push(Candidate {
                at: Location::new(file, found.name),
                found,
                number: *next,
                accepted: None,
            });
            *next += 1;
        }
    }
    let Some(most) = candidates.iter().map(|found| found.number).max() else {
        return;
    };
    candidates.sort_by_key(|found| (found.at.file, found.at.span.start));
    for index in 0..candidates.len() {
        if !candidates[index].found.plain {
            settle(&mut candidates, vec![index], &judge);
        }
    }
    // The numbers of two in one `switch` differ in a bit. In the rounds of
    // that bit each is ended where the other stands.
    for bit in 0..(usize::BITS - most.leading_zeros()).max(1) {
        for side in 0..2 {
            let open =
                |found: &Candidate| found.accepted.is_none() && (found.number >> bit) & 1 == side;
            let group = (0..candidates.len()).filter(|&index| open(&candidates[index]));
            let group = group.collect();
            settle(&mut candidates, group, &judge);
        }
    }
    // What no round rejected is accepted.
    for found in &candidates {
        if found.accepted != Some(false) {
            diagnostics.emit(report(found));
        }
    }
}

/// Judges the candidates at the positions `group` until each is in a program
/// that is accepted, or is rejected.
fn settle(
    candidates: &mut [Candidate],
    group: Vec<usize>,
    judge: &impl Fn(&[Location]) -> Diagnostics,
) {
    let mut open = vec![group];
    while let Some(mut group) = open.pop() {
        if group.is_empty() {
            continue;
        }
        let ended: Vec<Location> = group.iter().map(|&index| candidates[index].at).collect();
        let found = judge(&ended);
        if let [only] = group[..] {
            candidates[only].accepted = Some(!found.has_errors());
            continue;
        }
        if !found.has_errors() {
            continue;
        }
        for index in explained(candidates, &group, &found) {
            candidates[index].accepted = Some(false);
        }
        let count = group.len();
        group.retain(|&index| candidates[index].accepted.is_none());
        if group.len() == count {
            open.push(group.split_off(count / 2));
        }
        open.push(group);
    }
}

/// Those of `group` that an error of `found` rejects whatever the others are.
/// Such an error is of the reading itself: of its bare `return` or its label
/// (FN-7, UNIT-10, CTRL-12), which no other body has a part in, or of two
/// labels of its `switch`, where the group has no other of that `switch`.
fn explained(candidates: &[Candidate], group: &[usize], found: &Diagnostics) -> Vec<usize> {
    let mut of_switch: HashMap<_, usize> = HashMap::new();
    for &index in group {
        let one = &candidates[index];
        *of_switch
            .entry((one.at.file, one.found.within))
            .or_default() += 1;
    }
    let errors = found.as_slice().iter();
    let mut errors: Vec<_> = errors
        .filter(|report| report.severity == Severity::Error)
        .map(|report| (report.primary.file, report.primary.span.start, report))
        .collect();
    errors.sort_by_key(|&(file, start, _)| (file, start));
    let any_in = |file: FileId, span: Span, listed: &[&str]| {
        let first = errors.partition_point(|&(at, start, _)| (at, start) < (file, span.start));
        errors[first..]
            .iter()
            .take_while(|&&(at, start, _)| at == file && start < span.end)
            .any(|(.., report)| listed.contains(&report.code.as_str()))
    };
    let own = [
        codes::TYPE_MISMATCH,
        codes::NAME_UNKNOWN,
        codes::SWITCH_LABEL_CONSTANT,
    ];
    let indices = group.iter().copied();
    indices
        .filter(|&index| {
            let Candidate { at, found, .. } = &candidates[index];
            any_in(at.file, found.read, &own)
                || of_switch[&(at.file, found.within)] == 1
                    && any_in(at.file, found.within, &[codes::SWITCH_DUPLICATE_LABEL])
        })
        .collect()
}

/// The warning: "that it returns `case`", and "that name in parentheses, with
/// the label as it stands".
fn report(candidate: &Candidate) -> Diagnostic {
    let label = &candidate.found.label;
    warning(
        Category::Type,
        codes::SWITCH_RETURN_VALUE,
        candidate.at,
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
    use std::cell::Cell;

    use hgl_diagnostics::{Category, Diagnostics, Location};
    use hgl_driver::source::{CoreBase, ProgramSources, parse_sources_with_core};

    use crate::program::Program;
    use crate::values::BODY_READS;
    use crate::{codes, error};

    const TWO: &str = "switch x { case 1: return case default: return 0 }";

    /// A module with a node for each of `hooks`.
    fn nodes(hooks: &[&str]) -> String {
        let mut text = String::from("module m\nconst case: i64 = 7\nconst default: i64 = 3\n");
        for (index, hook) in hooks.iter().enumerate() {
            text.push_str(&format!(
                "fn node{index}(x: i64) -> i64 {{\n    when {{ {hook} }}\n}}\n"
            ));
        }
        text
    }

    fn analysed(text: String) -> (Program, Diagnostics) {
        let inputs = ProgramSources {
            files: vec![("m.hgl".to_string(), text.into_bytes())],
            trees: Default::default(),
        };
        let parsed =
            parse_sources_with_core(&inputs, Default::default(), None, false, CoreBase::shared);
        let files = parsed.unwrap().files;
        let mut diagnostics = Diagnostics::new();
        let program = crate::analyse(&files, &mut diagnostics);
        assert!(!diagnostics.has_errors(), "{diagnostics:?}");
        (program, diagnostics)
    }

    /// The user's bodies read, and the warnings, for a node for each of `hooks`.
    fn read(hooks: &[&str]) -> (usize, usize) {
        BODY_READS.take();
        let (_, diagnostics) = analysed(nodes(hooks));
        let bodies = BODY_READS.take();
        let user = bodies.iter().filter(|body| body.starts_with("m::"));
        (user.count(), diagnostics.len())
    }

    /// CTRL-6: one analysis for each half of a round judges every node whose
    /// other reading is accepted, and those beside nodes whose is not.
    #[test]
    fn many_returns_are_judged_together() {
        let one = "switch x { case 1: return (case) default: return 0 }";
        // `case default:` would be the second label of 3.
        let repeated = "switch x { case 3: return 2 case 1: return case default: return 0 }";
        let (plain, none) = read(&[one; 12]);
        assert!(plain >= 12 && none == 0, "{plain} bodies, {none} warnings");
        let (bodies, warnings) = read(&[TWO; 12]);
        assert!(bodies <= 2 * plain, "{bodies} bodies, {plain} without");
        assert_eq!(warnings, 12);
        let (bodies, warnings) = read(&[[TWO; 6], [repeated; 6]].concat());
        assert!(bodies <= 3 * plain, "{bodies} bodies, {plain} without");
        assert_eq!(warnings, 6);
    }

    /// CTRL-6: the analyses for many `return`s in one `switch` grow with the
    /// digits of their number. Those of many `switch`es of one node do not grow.
    #[test]
    fn many_returns_of_one_node_are_judged_together() {
        // `case - 100` and the like repeat no label.
        let arms = |name: &str| {
            let arms: String = (1..=16)
                .map(|label| format!("case -{label}00: return {name} "))
                .collect();
            format!("switch x {{ {arms}default: return 0 }}")
        };
        let (plain, _) = read(&[&arms("(case)")]);
        let (bodies, warnings) = read(&[&arms("case")]);
        assert_eq!(warnings, 16);
        // The program itself, and two halves for each of four digits.
        assert!(bodies <= 9 * plain, "{bodies} bodies, {plain} without");

        let switches = |name: &str| {
            let one = format!("switch x {{ case 1: return {name} default: {{}} }}\n");
            one.repeat(16) + "return 0"
        };
        let (plain, _) = read(&[&switches("(case)")]);
        let (bodies, warnings) = read(&[&switches("case")]);
        assert_eq!(warnings, 16);
        assert!(bodies <= 2 * plain, "{bodies} bodies, {plain} without");
    }

    /// CTRL-6: each `return` has the verdict of the program with it alone
    /// ended, also where the readings of two nodes, or of two labels, reject
    /// or allow one another.
    #[test]
    fn a_verdict_is_that_of_one_return_alone() {
        let arms = "switch x { case 1: return case case -1: return case default: return 0 }";
        let (program, _) = analysed(nodes(&[TWO, TWO, arms]));
        let store = &program.body_tree;
        let file = store.files.iter().find(|file| !file.compiler_supplied);
        let file = file.unwrap().file;
        let mut all: Vec<Location> = (store.owners.iter())
            .flat_map(|body| &body.label_returns)
            .map(|found| Location::new(file, found.name))
            .collect();
        all.sort_by_key(|at| at.span.start);
        let [first, second, third, fourth] = all[..] else {
            panic!("{all:?}");
        };
        type Rejects<'a> = &'a dyn Fn(&[Location]) -> Option<(&'static str, Location)>;
        let key = codes::STORE_KEY_TYPE;
        let repeat = codes::SWITCH_DUPLICATE_LABEL;
        // TIME-12: two bodies use a key at two types, told at the later one.
        let conflict: Rejects =
            &|ended| (ended.contains(&first) && ended.contains(&second)).then_some((key, second));
        // One is rejected, and its error is told in another's body.
        let elsewhere: Rejects = &|ended| ended.contains(&first).then_some((key, second));
        // The third would repeat the label that ending the fourth takes away.
        let taken: Rejects = &|ended| {
            (ended.contains(&third) && !ended.contains(&fourth)).then_some((repeat, fourth))
        };
        let both: Rejects = &|ended| {
            (ended.contains(&third) && ended.contains(&fourth)).then_some((repeat, fourth))
        };
        for rejects in [conflict, elsewhere, taken, both] {
            let judged = Cell::new(0);
            let mut warned = Diagnostics::new();
            super::warn(&program, &mut warned, |ended| {
                judged.set(judged.get() + 1);
                let mut found = Diagnostics::new();
                if let Some((code, at)) = rejects(ended) {
                    found.emit(error(Category::Type, code, at, String::new(), "CTRL-6"));
                }
                found
            });
            let warned: Vec<_> = warned
                .as_slice()
                .iter()
                .map(|found| found.primary)
                .collect();
            let alone = all.iter().copied();
            let alone: Vec<_> = alone.filter(|&at| rejects(&[at]).is_none()).collect();
            assert_eq!(warned, alone);
            assert!(judged.get() <= 16, "{} analyses", judged.get());
        }
    }

    /// ERR-10: the two ways to ask whether a warning is acknowledged agree.
    #[test]
    fn a_known_owner_acknowledges_as_its_place_does() {
        let code = codes::SWITCH_RETURN_VALUE;
        let hook = nodes(&[TWO, TWO]).replace(
            "fn node1",
            "@suppress_warning(\"switch.return_value\")\nfn node1",
        );
        let text = hook
            + "test named {\n    fn local(x: i64) -> i64 {\n        when { "
            + TWO
            + " }\n    }\n    assert eval local([1]) == [7]\n}\n";
        let (program, diagnostics) = analysed(text);
        assert_eq!(diagnostics.len(), 2, "{diagnostics:?}");
        let store = &program.body_tree;
        let mut answers = Vec::new();
        for owner in program
            .modules
            .iter()
            .flat_map(crate::rejection_cases::owners)
        {
            let body = store.owner(owner);
            let file = store.files[body.key.file as usize].file;
            for found in &body.label_returns {
                let known = program.acknowledges_warning_in(owner, found.name, code);
                let at = Location::new(file, found.name);
                assert_eq!(known, program.acknowledges_warning_at(at, code));
                answers.push(known);
            }
        }
        answers.sort_unstable();
        assert_eq!(answers, [false, false, true]);
    }
}
