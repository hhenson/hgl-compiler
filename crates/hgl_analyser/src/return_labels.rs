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
//! ended has no error, each of them alone has none, unless ending another takes
//! away what this one conflicts with: a label of its `switch`, or a use that a
//! whole-program check compares with its own (TIME-12). Such a conflict is of
//! two places. So of any two `return`s of the program, each is judged at least
//! once where the other stands: the number of analyses grows with the digits of
//! their number, and what a label uses need not be known.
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
        for found in &body.label_returns {
            let code = codes::SWITCH_RETURN_VALUE;
            if program.acknowledges_warning_in(owner, found.name, code) {
                continue;
            }
            candidates.push(Candidate {
                at: Location::new(file, found.name),
                found,
                accepted: None,
            });
        }
    }
    if candidates.is_empty() {
        return;
    }
    candidates.sort_by_key(|found| (found.at.file, found.at.span.start));
    // The positions of two differ in a bit. In the rounds of that bit each is
    // ended where the other stands.
    let last = candidates.len() - 1;
    for bit in 0..(usize::BITS - last.leading_zeros()).max(1) {
        for side in 0..2 {
            let open = (0..candidates.len()).filter(|index| (index >> bit) & 1 == side);
            let group = open.filter(|&index| candidates[index].accepted.is_none());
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
        let mut text = String::from(
            "module m\nconst case: i64 = 7\nconst default: i64 = 3\nconst LIMIT: i64 = 2\n",
        );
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

    /// CTRL-6: the analyses for many `return`s grow with the digits of their
    /// number: two for each digit beside that of the program, and one more in
    /// a round that rejects some. So it is for many nodes, for many `switch`es
    /// of one node and for many labels of one `switch`, whatever a label uses.
    #[test]
    fn many_returns_are_judged_together() {
        let digits = |count: usize| (count - 1).ilog2() as usize + 1;
        let nodes_of = |hook: &str| vec![hook.to_string(); 12];
        let named = "switch x { case 1: return case case -LIMIT: return 5 default: return 0 }";
        // `case default:` would be the second label of 3.
        let repeated = "switch x { case 3: return 2 case 1: return case default: return 0 }";
        let mixed = [vec![TWO.to_string(); 6], vec![repeated.to_string(); 6]].concat();
        // `case - 100` and the like repeat no label.
        let arms: String = (1..=16)
            .map(|label| format!("case -{label}00: return case "))
            .collect();
        let arms = format!("switch x {{ {arms}default: return 0 }}");
        let switches = "switch x { case 1: return case default: {} }\n".repeat(16) + "return 0";
        for (hooks, count, warned, rounds_that_reject) in [
            (nodes_of(TWO), 12, 12, 0),
            (nodes_of(named), 12, 12, 0),
            (mixed, 12, 6, 2),
            (vec![arms], 16, 16, 0),
            (vec![switches], 16, 16, 0),
        ] {
            let hooks: Vec<&str> = hooks.iter().map(String::as_str).collect();
            let (bodies, warnings) = read(&hooks);
            let single: Vec<String> = (hooks.iter())
                .map(|hook| hook.replace("return case ", "return (case) "))
                .collect();
            let single: Vec<&str> = single.iter().map(String::as_str).collect();
            let (plain, none) = read(&single);
            assert!(plain >= hooks.len() && none == 0, "{none} warnings");
            assert_eq!(warnings, warned, "{}", hooks[0]);
            let analyses = 1 + 2 * digits(count) + rounds_that_reject;
            assert!(
                bodies <= analyses * plain,
                "{bodies} bodies, {plain} without: {}",
                hooks[0]
            );
        }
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
        // TIME-12: the key has one type where neither or both are ended.
        let agreed: Rejects =
            &|ended| (ended.contains(&first) != ended.contains(&second)).then_some((key, second));
        for rejects in [conflict, elsewhere, taken, both, agreed] {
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
