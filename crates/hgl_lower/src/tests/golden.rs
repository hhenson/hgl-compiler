//! Goldens of lowering's printed form (#1949): one for each fixture
//! under `fixtures/`, in `goldens/`.
//!
//! A golden holds the fixture's [`Lowered`](crate::Lowered) as
//! [`print::lowered`] writes it, the plan of each eval's run and each
//! application's run statement among it (`runs`, #1950), then the body of each
//! graph of module `m`, whole, and its written node headers (#1657, #3002).
//! The code fixture adds the guards and executable blocks (#3296), and those of
//! values and calls the lowered values (#3556, #3713). The function fixture
//! adds the value functions. Functions, and nodes with their values, are headed by a count
//! of what they keep typed (#3782), and `typed_forms` holds the sums by plan (#5559). Lowering's
//! checker runs on each fixture ([`crate::check`]).
//!
//! Renew them with
//!
//! ```text
//! HGL_UPDATE_GOLDENS=1 cargo test --locked -p hgl_lower -- golden_of_each_fixture golden_of_test_statements golden_of_typed_forms the_plan_of_
//! ```
//!
//! and read the diff: each changed line is a change to what lowering
//! gives a target. Core declaration references in debug payloads use names
//! and callable heads so a new core declaration does not renumber them.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use hgl_analyser::written::{WrittenSlice, WrittenUnclassified};
use hgl_analyser::{Detail, Module, Program, Role};
use hgl_diagnostics::Diagnostics;

use crate::instances::CallableLimits;
use crate::print;

use super::{PASSES, program};

/// The limits the fixtures are lowered under (FN-17), as the other
/// tests of this crate use.
const LIMITS: CallableLimits = CallableLimits {
    size: 128,
    total: usize::MAX,
    depth: 16,
    growth: 16,
};

/// Each fixture and the name of its golden.
const FIXTURES: [(&str, &str, &str); 18] = [
    (
        "bindings/m.hgl",
        include_str!("fixtures/bindings/m.hgl"),
        "bindings",
    ),
    (
        "children/m.hgl",
        include_str!("fixtures/children/m.hgl"),
        "children",
    ),
    (
        "comprehension/m.hgl",
        include_str!("fixtures/comprehension/m.hgl"),
        "comprehension",
    ),
    (
        "comprehension/refusals/m.hgl",
        include_str!("fixtures/comprehension/refusals/m.hgl"),
        "comprehension_refusals",
    ),
    (
        "comprehension/switch/m.hgl",
        include_str!("../../../hgl_cli/tests/hgraph/fixtures/elements/m.hgl"),
        "comprehension_switch",
    ),
    (
        "mapping/m.hgl",
        include_str!("fixtures/mapping/m.hgl"),
        "mapping",
    ),
    (
        "readers/m.hgl",
        include_str!("fixtures/readers/m.hgl"),
        "readers",
    ),
    // TIME-3 to TIME-6, FN-16, FN-20, GEN-2 and ERR-15 (#3002).
    ("nodes/m.hgl", include_str!("fixtures/nodes/m.hgl"), "nodes"),
    (
        "nodes/timers/m.hgl",
        include_str!("fixtures/nodes/timers/m.hgl"),
        "node_timers",
    ),
    (
        "nodes/instances/m.hgl",
        include_str!("fixtures/nodes/instances/m.hgl"),
        "node_instances",
    ),
    // TIME-3, TIME-4, EXPR-3, CTRL-10 and FN-7 (#3296).
    (
        "nodes/code/m.hgl",
        include_str!("fixtures/nodes/code/m.hgl"),
        "node_code",
    ),
    // EXPR-5, EXPR-6, ERR-12, ERR-15, TIME-9 and CTRL-10 (#3556).
    (
        "nodes/values/m.hgl",
        include_str!("fixtures/nodes/values/m.hgl"),
        "node_values",
    ),
    // EXPR-2, EXPR-13, FN-15 and UNIT-8 (#3713).
    (
        "nodes/calls/m.hgl",
        include_str!("fixtures/nodes/calls/m.hgl"),
        "node_calls",
    ),
    // FN-1, FN-7, FN-20, CTRL-10, ERR-5, GEN-2 and GEN-4 (#3782).
    (
        "functions/m.hgl",
        include_str!("fixtures/functions/m.hgl"),
        "functions",
    ),
    ("runs/m.hgl", include_str!("fixtures/runs/m.hgl"), "runs"),
    (
        "runs/app/m.hgl",
        include_str!("fixtures/runs/app/m.hgl"),
        "runs_application",
    ),
    (
        "service_calls/m.hgl",
        include_str!("fixtures/service_calls/m.hgl"),
        "service_calls",
    ),
    (
        "choices/m.hgl",
        include_str!("fixtures/choices/m.hgl"),
        "choices",
    ),
];

/// The printed form of each fixture is its golden's.
#[test]
fn golden_of_each_fixture() {
    let directory = hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("src/tests/goldens");
    let update = std::env::var_os("HGL_UPDATE_GOLDENS").is_some();
    let mut differ = Vec::new();
    for (path, text, golden) in FIXTURES {
        let printed = printed(path, text);
        let file = directory.join(format!("{golden}.lowered"));
        if update {
            std::fs::create_dir_all(&directory).expect("the goldens directory");
            std::fs::write(&file, &printed).expect("a golden written");
            continue;
        }
        let kept = std::fs::read_to_string(&file).unwrap_or_default();
        if kept != printed {
            let expected: Vec<_> = kept.split('\n').collect();
            let actual: Vec<_> = printed.split('\n').collect();
            let first = expected
                .iter()
                .zip(&actual)
                .position(|(left, right)| left != right)
                .unwrap_or(expected.len().min(actual.len()));
            differ.push(format!(
                "{golden}.lowered:{}\n  expected: {:?}\n    actual: {:?}",
                first + 1,
                expected.get(first),
                actual.get(first),
            ));
        }
    }
    assert!(
        differ.is_empty(),
        "first difference in each changed golden:\n{}",
        differ.join("\n")
    );
}

/// How many statements and values the nodes and value functions of all the fixtures keep
/// typed, by the plan beside each (#5559). A form that gets a kind of its own leaves the
/// table, and a count that grows is a new second reading of the program.
#[test]
fn golden_of_typed_forms() {
    let mut forms = BTreeMap::<String, usize>::new();
    for (path, text, _) in FIXTURES {
        let program = program(&[(path, text)]);
        let lowered = crate::lower(&program, LIMITS, PASSES, &mut Diagnostics::new());
        let module = program.module_index("m").expect("a fixture of module m");
        for (form, count) in print::typed_forms(&lowered, module) {
            *forms.entry(form).or_default() += count;
        }
    }
    let mut printed = String::new();
    for (form, count) in &forms {
        writeln!(printed, "{form}: {count}").expect("writing to a String");
    }
    let goldens = hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("src/tests/goldens");
    let file = goldens.join("typed_forms.lowered");
    if std::env::var_os("HGL_UPDATE_GOLDENS").is_some() {
        std::fs::write(&file, &printed).expect("a golden written");
    }
    let kept = std::fs::read_to_string(&file).unwrap_or_default();
    assert!(kept == printed, "expected:\n{kept}\nactual:\n{printed}");
}

/// A typed form in the plan of another is counted too (#5559): the initializer of a `var`,
/// what a loop runs, and the parts of a value. A key that the part and the member of one
/// value share is counted once.
#[test]
fn typed_forms_inside_a_plan_are_counted() {
    let program = program(&[(
        "m.hgl",
        "module m
fn nested(x: i64) -> i64 {
    when {
        var items: list<i64> = [x]
        for i in 0..<3 { items = [i] }
        return items[0]
    }
}
fn keyed(x: i64) -> i64 {
    when {
        let held = ({(1, 2): x}, 3)
        return held[0][(x, 2)]
    }
}
",
    )]);
    let mut diagnostics = Diagnostics::new();
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut diagnostics);
    assert!(!diagnostics.has_errors(), "{diagnostics:?}");
    let forms = print::typed_forms(&lowered, program.module_index("m").unwrap());
    let forms: Vec<_> = forms.iter().map(|(form, n)| (form.as_str(), *n)).collect();
    assert_eq!(
        forms,
        [
            ("statement for", 1),
            ("statement set", 1),
            ("statement var", 1),
            ("value collection", 1),
            // The two lists, the tuple of `held`, and a key where it is made and read.
            ("value make", 5),
            ("value member and part", 2),
        ]
    );
}

/// EXPR-3, FN-16, TIME-7. A typed key on the way to a place counts the same where the assignment
/// is typed with a plan and where it is lowered itself (#5559). Only the statement leaves.
#[test]
fn a_typed_key_of_a_place_counts_in_a_lowered_assignment_too() {
    use crate::nodes::Work;
    let program = program(&[(
        "m.hgl",
        "module m
fn assigned(x: i64) -> i64 {
    when {
        var held: dict<tuple<i64, i64>, i64> = {(1, 2): x}
        held[(x, 2)] = 4
        return held[(1, 2)]
    }
}
fn published(x: i64) -> dict<tuple<i64, i64>, i64> {
    inject out
    when { out[(x, 2)] = x }
}
fn named(x: i64, held: dict<tuple<i64, i64>, i64>) -> ref i64 {
    when { return held[(x, 2)] }
}
",
    )]);
    let mut diagnostics = Diagnostics::new();
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut diagnostics);
    assert!(!diagnostics.has_errors(), "{diagnostics:?}");
    let module = program.module_index("m").unwrap();
    // The keys: three of the local, where it is made, assigned and read, one of `out`,
    // and one of a designation (FN-16).
    for (name, place, form, keys) in [
        ("assigned", 1, "statement set part", 3),
        ("published", 0, "statement publish", 1),
        ("named", 0, "statement designate", 1),
    ] {
        let id = (module, super::declaration(&program.modules[module], name));
        let Work::Handlers(handlers) = &lowered.nodes.declared(id, None)[0].work else {
            panic!("a node with handlers")
        };
        let mut block = handlers[0].body.code.clone();
        let mut planned = print::typed_forms_of(&lowered, &block);
        assert!(
            planned.contains(&("value make".to_owned(), keys)),
            "{planned:?}"
        );
        assert!(planned.contains(&(form.to_owned(), 1)), "{planned:?}");
        let statement = &mut block.statements[place];
        statement.kind = *statement.plan.take().expect("a plan");
        planned.retain(|(name, _)| name != form);
        assert_eq!(print::typed_forms_of(&lowered, &block), planned);
    }
}

/// Printing a fixture twice gives the same text: nothing printed is an
/// address or a hash order.
#[test]
fn the_printed_form_is_stable() {
    let (path, text, _) = FIXTURES[5];
    assert_eq!(printed(path, text), printed(path, text));
}

/// All payload layouts name a core type while fixture IDs and strings stay intact.
#[test]
fn golden_names_only_core_declaration_references() {
    let program = program(&[("m.hgl", "module m\nstruct Fixture {}\n")]);
    let core = program.core().unwrap();
    let fixture = program.module_index("m").unwrap();
    let weekdays = super::declaration(&program.modules[core], "Weekdays");
    let literal = format!(r#""escaped \" declaration: ({core}, {weekdays})""#);
    let printed = format!(
        "  module: {core},\n  declaration: {weekdays},\n  declared: (\n    {core},\n    {weekdays},\n  ),\n  operator: ({core}, {weekdays}),\n  declaration: ({fixture}, 0),\n  value: {literal},\n"
    );
    let expected = format!(
        "  declaration: `core::Weekdays`,\n  declared: `core::Weekdays`,\n  operator: `core::Weekdays`,\n  declaration: ({fixture}, 0),\n  value: {literal},\n"
    );
    assert_eq!(name_core_declarations(&program, &printed), expected);
}

/// GEN-3, GEN-5, GEN-10: equal displayed signatures can select different candidates.
#[test]
fn golden_distinguishes_core_candidates_with_equal_signatures() {
    let program = program(&[("m.hgl", "module m\n")]);
    let module = program.core().unwrap();
    let core = &program.modules[module];
    let candidates = |name| {
        core.declarations
            .iter()
            .zip(&core.details)
            .enumerate()
            .filter_map(move |(index, (declaration, detail))| match detail {
                Detail::Callable(signature)
                    if declaration.name == name && !declaration.kind.binds_name() =>
                {
                    Some((index, signature))
                }
                _ => None,
            })
    };
    let label =
        |index| name_core_declarations(&program, &format!("declaration: ({module}, {index})"));

    let (bounded, signature) = candidates("format")
        .find(|(_, signature)| {
            signature
                .parameters
                .iter()
                .any(|parameter| parameter.name == "args" && parameter.pack_bounds == (0, Some(0)))
        })
        .expect("the zero-argument format candidate");
    let (unbounded, _) = candidates("format")
        .find(|(index, other)| *index != bounded && other.to_string() == signature.to_string())
        .expect("a format candidate with the same displayed signature");
    let bounded = label(bounded);
    assert!(bounded.contains("[args{0}] [kwargs{0}]"), "{bounded}");
    assert_ne!(bounded, label(unbounded));

    let labels: Vec<_> = candidates("delta_text_member")
        .filter(|(_, signature)| signature.to_string() == "<T>(value: T) -> str")
        .map(|(index, _)| label(index))
        .collect();
    let distinct: BTreeSet<_> = labels.iter().collect();
    assert_eq!(distinct.len(), labels.len(), "{labels:?}");
    assert!(labels.iter().any(|label| label.contains("requires T in ")));
    assert!(
        labels
            .iter()
            .any(|label| label.contains("requires !(T in "))
    );
}

/// The golden text of one fixture.
fn printed(path: &str, text: &str) -> String {
    let program = program(&[(path, text)]);
    let mut diagnostics = Diagnostics::new();
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut diagnostics);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let mut out = format!("=== fixture {path}\n");
    out.push_str(&print::lowered(&lowered));
    let module = program.modules.iter().position(|unit| unit.path == "m");
    assert!(module.is_some(), "a fixture of module m");
    out.push_str(&print::graphs(&lowered, module));
    // Record executable code independently of the earlier interface snapshots.
    if path.starts_with("nodes/code/") {
        out.push_str(&print::node_actions(&lowered, module));
    } else if path.starts_with("nodes/values/") || path.starts_with("nodes/calls/") {
        out.push_str(&print::nodes(&lowered, module));
    } else {
        out.push_str(&print::node_headers(&lowered, module));
    }
    if path.starts_with("functions/") {
        out.push_str(&print::functions(&lowered, module));
    }
    name_core_declarations(&program, &out)
}

/// Names core references in the printer's debug payloads for snapshot comparison.
pub(super) fn name_core_declarations(program: &Program, printed: &str) -> String {
    let Some(module) = program.core() else {
        return printed.to_string();
    };
    let core = &program.modules[module];
    let mut out = String::with_capacity(printed.len());
    let mut rest = printed;
    let mut quoted = false;
    let mut escaped = false;
    let mut field_start = true;
    while let Some(ch) = rest.chars().next() {
        if !quoted
            && field_start
            && let Some((field, index, after)) = core_reference(rest, module)
        {
            let name = core_declaration_name(program, core, index);
            write!(out, "{field}: `{name}`").expect("writing to a String");
            rest = after;
            field_start = false;
            continue;
        }
        // Debug strings escape embedded quotes and line breaks.
        match ch {
            '\n' => {
                quoted = false;
                escaped = false;
            }
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            _ => {}
        }
        out.push(ch);
        rest = &rest[ch.len_utf8()..];
        field_start = ch.is_whitespace();
    }
    out
}

/// Reads both debug layouts: a declaration ID tuple, or adjacent module and
/// declaration fields. Payload layout can put the fields on separate lines.
fn core_reference(text: &str, core: usize) -> Option<(&'static str, usize, &str)> {
    if let Some(text) = text.strip_prefix("module: ") {
        let (module, text) = text.split_once(',')?;
        if module.parse::<usize>().ok()? != core {
            return None;
        }
        let text = text.trim_start().strip_prefix("declaration: ")?;
        let digits = text.bytes().take_while(u8::is_ascii_digit).count();
        let (index, after) = text.split_at(digits);
        if after.starts_with([',', ' ']) {
            return Some(("declaration", index.parse().ok()?, after));
        }
        return None;
    }
    for (prefix, field) in [
        ("declaration: (", "declaration"),
        ("declared: (", "declared"),
        ("operator: (", "operator"),
    ] {
        if let Some(text) = text.strip_prefix(prefix) {
            let (tuple, after) = text.split_once(')')?;
            let (module, index) = tuple.trim().trim_end_matches(',').split_once(',')?;
            if module.trim().parse::<usize>().ok()? != core {
                return None;
            }
            return Some((field, index.trim().parse().ok()?, after));
        }
    }
    None
}

/// A core name with the declared head of each callable, including open types.
fn core_declaration_name(program: &Program, core: &Module, index: usize) -> String {
    let declaration = &core.declarations[index];
    let mut name = String::new();
    if !declaration.kind.binds_name() {
        name.push_str("impl ");
    }
    if declaration.kind.role() == Some(Role::Value) {
        name.push_str("const ");
    }
    write!(name, "{}::{}", core.path, declaration.name).expect("writing to a String");
    if let Detail::Callable(signature) = &core.details[index] {
        write!(name, "{signature}").expect("writing to a String");
        for parameter in &signature.parameters {
            if parameter.unwritten() || parameter.pack.is_none() {
                continue;
            }
            // GEN-10: Parameter's display omits the value pack's bounds.
            let (minimum, maximum) = parameter.pack_bounds;
            let bounds = match maximum {
                None if minimum == 0 => continue,
                None => format!("{minimum}:*"),
                Some(maximum) if minimum == maximum => minimum.to_string(),
                Some(maximum) => format!("{minimum}:{maximum}"),
            };
            write!(name, " [{}{{{bounds}}}]", parameter.name).expect("writing to a String");
        }
        // GEN-3, GEN-5: candidates with the same signature can differ in
        // their requirements.
        if let Some(span) = declaration.written_unclassified(program).requires
            && let Some(clause) = declaration.written_slice(program, span)
        {
            // Debug escapes keep a multiline clause on the label's line.
            write!(name, " {clause:?}").expect("writing to a String");
        }
    }
    name
}

/// GEN-2, CTRL-6, CTRL-12, FN-7. The concrete body keeps the original
/// collection alive when a pass replaces it. Both labels cover the bool.
#[test]
fn an_instance_iterates_a_snapshot_and_covers_both_labels() {
    let program = program(&[(
        "m.hgl",
        r#"module m
const fn observe(x: i64) {}
const fn visit<T>(items: list<T>, flag: bool) {
    var current = items
    for item in current {
        current = items
        switch flag {
            case true: observe(1)
            case false: return
        }
    }
}
const fn visit_numbers(items: list<i64>) { visit(items, true) }
"#,
    )]);
    let mut diagnostics = Diagnostics::new();
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut diagnostics);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let text = print::functions(&lowered, program.module_index("m"));
    for expected in [
        "typed statements 0",
        "function of `i64` `visit`",
        " Copy over ",
        "do Void ",
        "covered\n",
    ] {
        assert!(text.contains(expected), "missing {expected:?} in {text}");
    }
}

/// EXPR-18, TYPE-1. An uninitialized local may first be assigned by the
/// right operand. An append with a write on the right keeps it whole.
#[test]
fn compound_calls_read_the_destination_after_the_right_operand() {
    use crate::code::{Append, Effect, Hold, StatementKind as S, ValueKind as V};
    let program = program(&[(
        "m.hgl",
        r#"module m
const fn initialized() -> i64 {
    var count: i64
    count += {
        count = 10
        2
    }
    return count
}
const fn appended() -> str {
    var text = "old"
    text += {
        text = "new"
        "!"
    }
    return text
}
"#,
    )]);
    let mut diagnostics = Diagnostics::new();
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut diagnostics);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let module = program.module_index("m").unwrap();
    let body = |name: &str| {
        let index = super::declaration(&program.modules[module], name);
        &lowered
            .functions
            .get((module, index), None)
            .unwrap()
            .body
            .statements
    };
    let count = body("initialized");
    assert!(matches!(
        count[0].kind,
        S::Var {
            local: 0,
            value: None
        }
    ));
    let S::Do {
        effect: Effect::Store(0),
        value,
    } = &count[1].kind
    else {
        panic!("expected a compound assignment")
    };
    let V::Call(call) = &value.kind else {
        panic!("expected the operator call")
    };
    assert_eq!(call.hold(false), Hold::AsValue);
    assert!(call.arguments[0].last);
    assert!(!call.arguments[1].last);
    let S::Append {
        local: 0,
        kind: Append::Text,
        parts,
    } = &body("appended")[1].kind
    else {
        panic!("expected an in-place append")
    };
    assert_eq!(parts.len(), 1);
    for right in [&call.arguments[1].value, &parts[0]] {
        let V::Do(block, Some(_), _) = &right.kind else {
            panic!("expected a block")
        };
        assert!(matches!(block.statements[0].kind, S::Set { local: 0, .. }));
    }
}
