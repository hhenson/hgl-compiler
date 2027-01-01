//! CTRL-6: the warning `switch.return_value`, of a `return` that takes the name
//! `case` before a label on its line: layer 17, beside the entry points of
//! `pipeline`.
//!
//! ```text
//! the typed program --[warn]--> a `return` to end --(pipeline)--> is that program accepted --> warnings
//! ```
//!
//! "Where the program would be accepted so too": the other reading is judged by
//! an analysis of the whole program, and each `return` with the others as they
//! stand. None is judged together with another. A program with several ended
//! can be accepted where one alone is not: what this one conflicts with can be
//! taken away by any of the others, or by more than one of them. An analysis
//! reads only the bodies that the `return`'s own can change
//! (`rejection_cases`), so that many of them do not read the program as often.

use hgl_diagnostics::{Category, Diagnostic, Diagnostics, Location};

use crate::program::Program;
use crate::rejection_cases::owners;
use crate::{codes, warning};

/// Warns of each `return` of `program`, which has no error, whose other reading
/// is accepted. `accepted` says whether the program is without an error with
/// the `return` that takes the name at a place ended before it.
pub(crate) fn warn(
    program: &Program,
    diagnostics: &mut Diagnostics,
    accepted: impl Fn(Location) -> bool,
) {
    let store = &program.body_tree;
    let mut candidates = Vec::new();
    for owner in program.modules.iter().flat_map(owners) {
        let body = store.owner(owner);
        let file = store.files[body.key.file as usize].file;
        for found in &body.label_returns {
            let code = codes::SWITCH_RETURN_VALUE;
            if !program.acknowledges_warning_in(owner, found.name, code) {
                candidates.push((Location::new(file, found.name), found.label.as_str()));
            }
        }
    }
    candidates.sort_by_key(|&(at, _)| (at.file, at.span.start));
    for (at, label) in candidates {
        if accepted(at) {
            diagnostics.emit(report(at, label));
        }
    }
}

/// The warning: "that it returns `case`", and "that name in parentheses, with
/// the label as it stands".
fn report(at: Location, label: &str) -> Diagnostic {
    warning(
        Category::Type,
        codes::SWITCH_RETURN_VALUE,
        at,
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
    use hgl_diagnostics::{Diagnostics, Location};
    use hgl_driver::source::{CoreBase, ProgramSources, parse_sources_with_core};

    use crate::Kept;
    use crate::codes;
    use crate::program::Program;
    use crate::values::BODY_READS;

    /// Core resolved once for the programs of these tests (UNIT-11).
    static KEPT: Kept = Kept::new();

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
        analysed_files(vec![("m.hgl".to_string(), text.into_bytes())])
    }

    fn analysed_files(files: Vec<(String, Vec<u8>)>) -> (Program, Diagnostics) {
        let inputs = ProgramSources {
            files,
            trees: Default::default(),
        };
        let parsed =
            parse_sources_with_core(&inputs, Default::default(), None, false, CoreBase::shared);
        let files = parsed.unwrap().files;
        let mut diagnostics = Diagnostics::new();
        let program = crate::analyse_with(&files, &KEPT, &mut diagnostics);
        assert!(!diagnostics.has_errors(), "{diagnostics:?}");
        (program, diagnostics)
    }

    /// The nodes' bodies read, and the warnings, for a node for each of `hooks`.
    /// The constants beside them are read in every analysis, and not counted.
    fn read(hooks: &[&str]) -> (usize, usize) {
        BODY_READS.take();
        let (_, diagnostics) = analysed(nodes(hooks));
        let bodies = BODY_READS.take();
        let nodes = bodies.iter().filter(|body| body.starts_with("m::node"));
        (nodes.count(), diagnostics.len())
    }

    /// CTRL-6: each `return` is judged alone, and that reads the body it is in
    /// and no other node's. So it is for many nodes, for many `switch`es of one
    /// node and for many labels of one `switch`, accepted or not, whatever a
    /// label uses.
    #[test]
    fn a_return_is_judged_by_the_bodies_it_can_change() {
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
        for (hooks, count, warned) in [
            (nodes_of(TWO), 12, 12),
            (nodes_of(named), 12, 12),
            (mixed, 12, 6),
            (vec![arms], 16, 16),
            (vec![switches], 16, 16),
        ] {
            let hooks: Vec<&str> = hooks.iter().map(String::as_str).collect();
            let (bodies, warnings) = read(&hooks);
            let single: Vec<String> = (hooks.iter())
                .map(|hook| hook.replace("return case ", "return (case) "))
                .collect();
            let single: Vec<&str> = single.iter().map(String::as_str).collect();
            let (plain, none) = read(&single);
            assert_eq!((plain, none), (hooks.len(), 0), "{}", hooks[0]);
            assert_eq!(warnings, warned, "{}", hooks[0]);
            assert_eq!(bodies, plain + count, "{}", hooks[0]);
        }
    }

    /// CTRL-6, UNIT-14: a module's test reads the other reading with the
    /// candidates of the modules alone. `case - LIMIT` is 4 there, and another
    /// value with the application's candidate.
    #[test]
    fn a_return_is_judged_by_what_a_modules_test_calls_too() {
        for (label, warned) in [(4, 0), (5, 1)] {
            let module = format!(
                "module z\n\
                 export operator o<T>(x: T) -> i64\n\
                 impl const fn o(x: i64?) -> i64 => 3\n\
                 const case: i64 = 7\n\
                 const LIMIT: i64 = o(3)\n\
                 fn node(x: i64) -> i64 {{\n    when {{ switch x {{ case {label}: return 2 \
                 case 1: return case case -LIMIT: return 5 default: return 0 }} }}\n}}\n\
                 test calls {{ assert eval node([1]) == [7] }}\n"
            );
            let application = "application p\n\
                 use z::{o}\n\
                 impl const fn o(x: i64) -> i64 => x * 10\n\
                 fn g() -> i64 => 1\n\
                 eval g()\n";
            let (_, diagnostics) = analysed_files(vec![
                ("z.hgl".to_string(), module.into_bytes()),
                ("p.hgl".to_string(), application.into()),
            ]);
            let code = hgl_diagnostics::Code::Catalogued(codes::SWITCH_RETURN_VALUE);
            let found = diagnostics.as_slice().iter();
            let found = found.filter(|report| report.code == code).count();
            assert_eq!(found, warned, "case {label}: {diagnostics:?}");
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
