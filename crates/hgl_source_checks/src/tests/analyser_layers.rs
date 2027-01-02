//! The analyser dependency guard (hgl-compiler#1957, stage 0 of #1951).
//!
//! It holds the analyser's module dependencies to a checked table, so the tangle
//! the review of #1951 measured can only shrink. The table is
//! `crates/hgl_analyser/layers.toml`: each unit (a file, or a family root with its private
//! children) and its layer, and each dependency of a unit on a unit in a higher
//! layer, with its number of uses. The test fails where a file has no unit, a unit
//! has no layer, a dependency against the order has no row, or a row or a count is
//! not exactly what was found. It changes no source.
//!
//! The command `check-analyser-layers` of `hgl_build_tool` holds the totals to fall
//! against the base's table. The page `docs/architecture/analyser-layers.md` says
//! what the layers are and how to lower a row.
//!
//! The work is split by step: `model` reads the files into modules and
//! definitions, `resolve` follows names, `walk` reads the function bodies, `measure`
//! makes the counts and `table` compares everything with the table. This file runs
//! them and tests them on small sources written in the test itself.
//!
//! `test_crates` is a guard of its own: it holds the crates that the tests of the
//! analyser and its neighbours build (#5591).
//!
//! To write a table after a change, run
//! `cargo test -p hgl_source_checks print_table -- --ignored --nocapture`.

mod measure;
mod model;
mod resolve;
mod table;
mod test_crates;
mod walk;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use model::{Crate, LOWER};
use table::{Found, Table};

/// What the guard made of a set of sources and a table.
struct Report {
    /// Each way the table and the sources disagree.
    problems: Vec<String>,
    found: Found,
    /// The uses that the table's doors allow, together.
    door_uses: u64,
    /// Uses by the names of the units, for every pair of units.
    uses: BTreeMap<(String, String), u64>,
    units: Vec<String>,
    /// What each unit uses by name: unit and function using, unit and definition used, uses.
    named: Vec<([String; 4], u64)>,
    /// Calls on a value of unknown type that more than one unit could define.
    left_out: u64,
}

/// What the real analyser reads that is not its own: other crates and their methods.
#[derive(Default)]
struct Foreign {
    crates: BTreeSet<String>,
    methods: BTreeSet<String>,
    /// The shared states whose writers are counted: count, type, unit.
    states: &'static [(&'static str, &'static str, &'static str)],
}

/// Parses every file; the paths are under `src`, with `/`.
fn parse(files: &BTreeMap<String, String>) -> BTreeMap<String, syn::File> {
    files
        .iter()
        .map(|(path, text)| {
            let file = syn::parse_file(text).unwrap_or_else(|e| panic!("{path}: {e}"));
            (path.clone(), file)
        })
        .collect()
}

/// Runs the guard over `files` against the table in `table_text`.
fn guard(files: &BTreeMap<String, String>, table_text: &str, foreign: &Foreign) -> Report {
    let table = Table::parse(table_text).unwrap_or_else(|e| panic!("{e}"));
    let parsed = parse(files);
    let mut krate = Crate::load(&parsed, &table.families);
    krate.externs.extend(foreign.crates.iter().cloned());
    krate
        .foreign_methods
        .extend(foreign.methods.iter().cloned());
    krate.register_impls();
    krate.resolve_signatures();
    let facts = krate.walk();
    let measured = measure::measure(&krate, &facts, foreign.states, &table.doors);
    let found = table::found(&krate, &facts, &table, &measured);
    let problems = table::check(&krate, &table, &found);
    let uses = facts
        .uses
        .iter()
        .map(|(&(a, b), &n)| ((krate.units[a].clone(), krate.units[b].clone()), n))
        .collect();
    let named = facts
        .named
        .iter()
        .map(|((from, function, def), &n)| {
            let (from, to) = (*from, krate.modules[krate.defs[*def].module].unit);
            let (from, to) = (krate.units[from].clone(), krate.units[to].clone());
            let call = measure::called(&krate, *def);
            ([from, function.clone(), to, call], n)
        })
        .collect();
    Report {
        problems,
        named,
        found,
        door_uses: table.doors.iter().map(|door| door.uses).sum(),
        uses,
        units: krate.units.clone(),
        left_out: facts.left_out,
    }
}

/// Every `.rs` file under `dir`, by path relative to it.
fn read_tree(dir: &Path) -> BTreeMap<String, String> {
    fn walk(dir: &Path, base: &Path, out: &mut BTreeMap<String, String>) {
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
            .map(|e| e.expect("a directory entry").path())
            .collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                walk(&path, base, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let rel = path.strip_prefix(base).expect("under the base");
                let rel: Vec<_> = rel.iter().map(|s| s.to_string_lossy()).collect();
                let text = std::fs::read_to_string(&path)
                    .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
                out.insert(rel.join("/"), text);
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

/// The names of the methods that take `self` in a crate's files, read as the analyser
/// is: what is under `#[cfg(test)]` is not part of the crate.
fn receiver_methods(files: &BTreeMap<String, String>) -> BTreeSet<String> {
    let parsed = parse(files);
    let mut krate = Crate::load(&parsed, &[]);
    krate.register_impls();
    krate
        .defs
        .iter()
        .filter(|d| d.receiver)
        .map(|d| d.name.clone())
        .collect()
}

/// The crates the analyser depends on, and the methods those of this workspace define.
fn foreign() -> Foreign {
    let manifest = crate::workspace("crates/hgl_analyser");
    let text = std::fs::read_to_string(manifest.join("Cargo.toml")).expect("Cargo.toml");
    let cargo: toml::Table = text.parse().expect("Cargo.toml is TOML");
    let mut foreign = Foreign {
        states: measure::STATES,
        ..Foreign::default()
    };
    for name in cargo["dependencies"]
        .as_table()
        .expect("[dependencies]")
        .keys()
    {
        if name == LOWER {
            continue;
        }
        foreign.crates.insert(name.replace('-', "_"));
        let src = manifest.join("..").join(name).join("src");
        if src.is_dir() {
            foreign.methods.extend(receiver_methods(&read_tree(&src)));
        }
    }
    foreign
}

/// The analyser's files, with those of [`LOWER`] as a module of that name.
fn both_crates(manifest: &Path) -> BTreeMap<String, String> {
    let mut files = read_tree(&manifest.join("src"));
    let root = files.get_mut("lib.rs").expect("lib.rs");
    root.push_str(&format!("\nmod {LOWER};\n"));
    for (path, text) in read_tree(&manifest.join("..").join(LOWER).join("src")) {
        let path = match path.as_str() {
            "lib.rs" => format!("{LOWER}.rs"),
            _ => format!("{LOWER}/{path}"),
        };
        files.insert(path, text.replace("crate::", &format!("crate::{LOWER}::")));
    }
    files
}

/// The real analyser against the real table.
fn real() -> Report {
    let manifest = crate::workspace("crates/hgl_analyser");
    let table = std::fs::read_to_string(manifest.join("layers.toml")).expect("layers.toml");
    guard(&both_crates(&manifest), &table, &foreign())
}

/// Each way the sources break the rule: where they and the table disagree, and an
/// upward use that is no door's call. Each upward use left is one that a recursion of
/// the language needs (#1951).
fn broken(report: &Report) -> Vec<String> {
    let mut broken = report.problems.clone();
    // The problems hold each door to its exact number of calls, and a function given
    // by name is no call.
    let upward = report.found.exceptions.values().sum::<u64>();
    if upward != report.door_uses {
        broken.push(format!(
            "a use of a higher layer is no door's call: {upward} upward uses, the doors \
             have {}: {:?}",
            report.door_uses, report.found.exceptions
        ));
    }
    broken
}

/// The whole rule.
#[test]
fn the_analyser_matches_its_layer_table() {
    let broken = broken(&real());
    assert!(
        broken.is_empty(),
        "crates/hgl_analyser/layers.toml ({} differences)\n{}\n\
         Lower a dependency, or write the fall down; a rise needs the owner. \
         `cargo test -p hgl_source_checks print_table -- --ignored --nocapture` \
         prints the sections to write.",
        broken.len(),
        broken.join("\n")
    );
}

/// Prints what the guard found, for writing `layers.toml` after a change.
#[test]
#[ignore = "prints the table's sections; run it by name"]
fn print_table() {
    let report = real();
    println!("units: {}", report.units.len());
    println!("rows: {}", report.found.exceptions.len());
    println!("uses: {}", report.found.exceptions.values().sum::<u64>());
    println!("left out: {}", report.left_out);
    println!("{}", table::render(&report.found));
    println!("# what each row uses");
    for ([from, function, to, call], n) in &report.named {
        let row = (from.clone(), to.clone());
        if report.found.exceptions.contains_key(&row) {
            println!("{from} -> {to}: {function} uses {call} {n}");
        }
    }
    println!("{}", report.units.join("\n"));
}

// What follows tests the guard itself, on sources small enough to read at a glance.

/// Sources from `(path, text)` pairs.
fn sources(files: &[(&str, &str)]) -> BTreeMap<String, String> {
    files
        .iter()
        .map(|(p, t)| ((*p).to_string(), (*t).to_string()))
        .collect()
}

/// A table: layers as `(unit, layer)`, rows as `(from, to, uses)`, and counts that
/// are not zero.
fn table_text(
    layers: &[(&str, u32)],
    rows: &[(&str, &str, u64)],
    counts: &[(&str, u64)],
) -> String {
    let mut text = String::from("families = []\ndoors = []\n[counts]\n");
    let given = |name: &str| counts.iter().find(|(c, _)| *c == name).map(|c| c.1);
    for name in measure::COUNTS {
        let n = given(name).unwrap_or_else(|| match *name {
            // A unit alone is a cycle of one.
            "largest_cycle" => 1,
            // With no door the two are one number.
            "largest_cycle_without_doors" => given("largest_cycle").unwrap_or(1),
            _ => 0,
        });
        text.push_str(&format!("{name} = {n}\n"));
    }
    text.push_str("[layers]\n");
    for (unit, layer) in layers {
        text.push_str(&format!("\"{unit}\" = {layer}\n"));
    }
    let mut rows = rows.to_vec();
    rows.sort();
    let mut last = "";
    for (from, to, n) in &rows {
        if from != &last {
            text.push_str(&format!("[exceptions.\"{from}\"]\n"));
            last = from;
        }
        text.push_str(&format!("\"{to}\" = {n}\n"));
    }
    text
}

/// `low` calls `high` once, against the order.
fn up_sources() -> BTreeMap<String, String> {
    sources(&[
        ("lib.rs", "mod low;\nmod high;\n"),
        ("low.rs", "pub fn up() {\n    crate::high::top();\n}\n"),
        ("high.rs", "pub fn top() {}\n"),
    ])
}

const UP_LAYERS: &[(&str, u32)] = &[("lib", 3), ("low", 1), ("high", 2)];

fn problems(files: &BTreeMap<String, String>, table: &str) -> Vec<String> {
    guard(files, table, &Foreign::default()).problems
}

fn has(problems: &[String], text: &str) -> bool {
    problems.iter().any(|p| p.contains(text))
}

#[test]
fn a_table_that_matches_passes() {
    let table = table_text(UP_LAYERS, &[("low", "high", 1)], &[]);
    assert_eq!(problems(&up_sources(), &table), Vec::<String>::new());
}

#[test]
fn a_dependency_against_the_order_with_no_row_fails() {
    let found = problems(&up_sources(), &table_text(UP_LAYERS, &[], &[]));
    assert!(
        has(&found, "`low` uses `high`") && has(&found, "no row"),
        "{found:?}"
    );
}

#[test]
fn a_dependency_with_the_order_needs_no_row() {
    let layers = [("lib", 3), ("low", 2), ("high", 1)];
    assert_eq!(
        problems(&up_sources(), &table_text(&layers, &[], &[])),
        Vec::<String>::new()
    );
}

#[test]
fn a_row_with_too_high_a_count_fails() {
    let found = problems(
        &up_sources(),
        &table_text(UP_LAYERS, &[("low", "high", 2)], &[]),
    );
    assert!(has(&found, "1 uses found, the row says 2"), "{found:?}");
}

#[test]
fn a_row_with_too_low_a_count_fails() {
    let mut files = up_sources();
    files.insert(
        "low.rs".into(),
        "pub fn up() {\n    crate::high::top();\n    crate::high::top();\n}\n".into(),
    );
    let found = problems(&files, &table_text(UP_LAYERS, &[("low", "high", 1)], &[]));
    assert!(has(&found, "2 uses found, the row says 1"), "{found:?}");
}

#[test]
fn a_row_for_a_dependency_no_longer_there_fails() {
    let mut files = up_sources();
    files.insert("low.rs".into(), "pub fn up() {}\n".into());
    let found = problems(&files, &table_text(UP_LAYERS, &[("low", "high", 1)], &[]));
    assert!(has(&found, "remove the row"), "{found:?}");
}

#[test]
fn a_file_no_declaration_reaches_has_no_unit() {
    let mut files = up_sources();
    files.insert("stray.rs".into(), "pub fn lost() {}\n".into());
    let found = problems(&files, &table_text(UP_LAYERS, &[("low", "high", 1)], &[]));
    assert!(has(&found, "stray.rs: no unit"), "{found:?}");
}

#[test]
fn a_unit_with_no_layer_fails() {
    let layers = [("lib", 3), ("low", 1)];
    let found = problems(&up_sources(), &table_text(&layers, &[], &[]));
    assert!(has(&found, "unit `high` has no layer"), "{found:?}");
}

#[test]
fn a_layer_for_no_unit_fails() {
    let layers = [("lib", 3), ("low", 1), ("high", 2), ("gone", 1)];
    let found = problems(
        &up_sources(),
        &table_text(&layers, &[("low", "high", 1)], &[]),
    );
    assert!(has(&found, "`gone` is no unit"), "{found:?}");
}

/// `low` and `high` call each other, `low` through `call`.
fn cycle_sources(low: &str) -> BTreeMap<String, String> {
    sources(&[
        ("lib.rs", "mod low;\nmod high;\n"),
        ("low.rs", low),
        (
            "high.rs",
            "pub struct T;\nimpl T {\n    pub fn back(&self) {}\n}\n\
             pub fn top() { crate::low::up(); }\npub fn other() {}\n",
        ),
    ])
}

/// [`table_text`] with the door `function` of `low` -> `call` of `high`, used once.
fn with_door(table: &str, function: &str, call: &str) -> String {
    let door = format!(
        "[[doors]]\nfrom = \"low\"\nfunction = \"{function}\"\nto = \"high\"\ncall = \"{call}\"\n\
         uses = 1\nreason = \"a recursion\"\n"
    );
    table.replace("doors = []\n", &door)
}

#[test]
fn a_door_leaves_only_the_second_cycle_and_keeps_its_row() {
    let files = cycle_sources("pub fn up() {\n    crate::high::top();\n}\n");
    let rows = [("low", "high", 1)];
    let no_door = table_text(UP_LAYERS, &rows, &[("largest_cycle", 2)]);
    assert_eq!(problems(&files, &no_door), Vec::<String>::new());
    let one = with_door(
        &table_text(
            UP_LAYERS,
            &rows,
            &[("largest_cycle", 2), ("largest_cycle_without_doors", 1)],
        ),
        "up",
        "top",
    );
    assert_eq!(problems(&files, &one), Vec::<String>::new());
    let no_row = with_door(
        &table_text(UP_LAYERS, &[], &[("largest_cycle", 2)]),
        "up",
        "top",
    );
    assert!(has(&problems(&files, &no_row), "no row"));
}

#[test]
fn a_door_does_not_hide_another_use_of_the_same_unit() {
    let files =
        cycle_sources("pub fn up() {\n    crate::high::top();\n    crate::high::other();\n}\n");
    let cycle = [("largest_cycle", 2)];
    let table = with_door(
        &table_text(UP_LAYERS, &[("low", "high", 2)], &cycle),
        "up",
        "top",
    );
    assert_eq!(problems(&files, &table), Vec::<String>::new());
}

/// A function given by name is a use the door does not cover: alone it leaves the door
/// without its call, and beside the call it keeps the units in a cycle.
#[test]
fn a_door_does_not_cover_a_function_given_by_name() {
    let given = cycle_sources("pub fn up() {\n    let _later = crate::high::top;\n}\n");
    let cycle = [("largest_cycle", 2)];
    let table = with_door(
        &table_text(UP_LAYERS, &[("low", "high", 1)], &cycle),
        "up",
        "top",
    );
    let found = problems(&given, &table);
    assert!(has(&found, "no such call"), "{found:?}");
    let both = cycle_sources(
        "pub fn up() {\n    let _later = crate::high::top;\n    crate::high::top();\n}\n",
    );
    let table = with_door(
        &table_text(UP_LAYERS, &[("low", "high", 2)], &cycle),
        "up",
        "top",
    );
    // The table matches, and the rule still refuses the use beside the call.
    let report = guard(&both, &table, &Foreign::default());
    assert_eq!(report.problems, Vec::<String>::new());
    let found = broken(&report);
    assert!(has(&found, "is no door's call: 2 upward uses"), "{found:?}");
}

#[test]
fn an_upward_use_that_is_a_doors_call_keeps_the_rule() {
    let table = table_text(UP_LAYERS, &[("low", "high", 1)], &[]);
    let report = guard(
        &up_sources(),
        &with_door(&table, "up", "top"),
        &Foreign::default(),
    );
    assert_eq!(broken(&report), Vec::<String>::new());
}

/// The guard reads a call the same in parentheses and among a macro's tokens; a name
/// given to a function there is still no call.
#[test]
fn a_door_covers_a_call_however_it_is_written() {
    let table = with_door(
        &table_text(
            UP_LAYERS,
            &[("low", "high", 1)],
            &[("largest_cycle", 2), ("largest_cycle_without_doors", 1)],
        ),
        "up",
        "top",
    );
    for call in [
        "(crate::high::top)()",
        "((crate::high::top))()",
        "m!(a => crate::high::top())",
        "m!(a => (crate::high::top)())",
        "m!(a => ((crate::high::top))())",
        "m!(a => crate::high::top::<i64>())",
        "m!(a => crate::high::top::<fn() -> Vec<i64>>())",
        "m!(a => (crate::high::top::<i64>)())",
        "m!(a => 0..crate::high::top::<i64>())",
        "m!(a => 0..crate::high::top())",
        "m!(a => 0..=crate::high::top())",
        "m!(a => ..crate::high::top())",
        "m!(a => x > (crate::high::top)())",
        "m!(a => x >> (crate::high::top)())",
        "m!(a => x < y, z > (crate::high::top)())",
        "m!(a => f::<T>(x) > (crate::high::top)())",
        "m!(a => !(crate::high::top)())",
        "m!(a => return (crate::high::top)())",
        "m!(a => while ready {} (crate::high::top)();)",
        "m!(a => if ready {} (crate::high::top)();)",
        "m!(a => let x = 1; if x { b } else { c } (crate::high::top)();)",
        "m!(a => { let y = 1; match x {} (crate::high::top)(); })",
    ] {
        let files = cycle_sources(&format!("pub fn up() {{\n    {call};\n}}\n"));
        assert_eq!(problems(&files, &table), Vec::<String>::new(), "{call}");
    }
    for name in [
        "m!(a => crate::high::top)",
        "m!(a => crate::high::top::<i64>)",
        "m!(a => 0..crate::high::top)",
        "m!(a => f(crate::high::top::<i64>)())",
        "m!(a => f(crate::high::top)())",
        "m!(a => f::<T>(crate::high::top)())",
        "m!(a => f::<fn() -> Vec<T>>(crate::high::top)())",
        "m!(a => n!(crate::high::top)())",
        "m!(a => let x = { f() }(crate::high::top)();)",
        "m!(a => { f() }(crate::high::top)())",
        "m!(a => { { f() }(crate::high::top)() })",
        "m!(a => n!{ { f() }(crate::high::top)() })",
        "m!(a => while { f() }(crate::high::top)() {})",
    ] {
        let files = cycle_sources(&format!("pub fn up() {{\n    {name};\n}}\n"));
        let found = problems(&files, &table);
        assert!(has(&found, "no such call"), "{name}: {found:?}");
    }
}

/// A function that `use` brings in is a use as well where a macro is given its name alone,
/// beside the one call that the door allows. What only looks like the name is none,
/// including a discarded macro tag and a local macro sharing the function's name.
#[test]
fn an_imported_function_given_by_name_in_a_macro_is_a_use() {
    let guarded = |extra_defs: &str, given: &str, uses: u64| {
        let files = cycle_sources(&format!(
            "use crate::high::top;\n\
             {extra_defs}\
             macro_rules! keep {{ ($f:expr => $tag:ident) => {{{{ let _ = $f; }}}}; }}\n\
             macro_rules! tagged {{ ($tag:ident => $e:expr) => {{{{ let _ = $e; }}}}; }}\n\
             pub fn up(own: u8) {{\n    top();\n    {given};\n}}\n"
        ));
        // A second use keeps the two units in a cycle without the door's call.
        let counts = [("largest_cycle", 2), ("largest_cycle_without_doors", uses)];
        let table = table_text(UP_LAYERS, &[("low", "high", uses)], &counts);
        let table = with_door(&table, "up", "top");
        let report = guard(&files, &table, &Foreign::default());
        assert_eq!(report.problems, Vec::<String>::new(), "{given}");
        broken(&report)
    };
    for given in [
        "keep!(top => tag)",
        "keep!(crate::high::top => tag)",
        "tagged!(a => top::<i64>)",
        "tagged!(a => top)",
        "m!(a => top::<i64>)",
        "m!(a => top)",
        "m!(top => tag)",
        "m!(a => f(top))",
        "m!(a => top == own)",
        "m!(a => top != own)",
        "m!(a => 0..top)",
    ] {
        let found = guarded("", given, 2);
        let refused = has(&found, "is no door's call: 2 upward uses");
        assert!(refused, "{given}: {found:?}");
    }
    for other in [
        "tagged!(top => own)",
        "tagged!(a => own)",
        "m!(a => own)",
        "m!(a => own.top)",
        "m!(a => S { top: own })",
        "m!(a => let top = own)",
        "m!(a => $top)",
        "{ let top = own; m!(a => top) }",
    ] {
        assert_eq!(guarded("", other, 1), Vec::<String>::new(), "{other}");
    }
    // A local `macro_rules! top` lives in the macro namespace: it does not shadow the
    // imported function `top`, and invoking `top!(...)` does not count as using the function.
    let shared_macro = "macro_rules! top { () => { () }; ($e:expr) => { $e }; }\n";
    for given in [
        "keep!(top => tag)",
        "m!(a => top)",
        "tagged!(a => top!(top))",
        "m!(a => top!(top))",
    ] {
        let found = guarded(shared_macro, given, 2);
        let refused = has(&found, "is no door's call: 2 upward uses");
        assert!(refused, "{given}: {found:?}");
    }
    for other in [
        "top!()",
        "tagged!(tag => top!())",
        "m!(tag => top!())",
        "m!(tag => top![])",
        "m!(tag => top!{})",
    ] {
        assert_eq!(
            guarded(shared_macro, other, 1),
            Vec::<String>::new(),
            "{other}"
        );
    }
    // An earlier repetition arm cannot be ruled out by the simple matcher, so the whole
    // call falls back and counts `top` rather than trusting a later discarding arm.
    let earlier_rep =
        "macro_rules! pick { ($($e:expr),+) => {{ $(let _ = $e;)+ }}; ($tag:ident) => { () }; }\n";
    let found = guarded(earlier_rep, "pick!(top)", 2);
    assert!(
        has(&found, "is no door's call: 2 upward uses"),
        "pick!(top): {found:?}"
    );
    // A second `macro_rules!` of the same name in one module shadows the first only
    // textually after it, so calls before the second definition still scan their arguments.
    let shadowed_files = cycle_sources(
        "use crate::high::top;\n\
         macro_rules! dup { ($e:expr) => {{ let _ = $e; }}; }\n\
         pub fn up() {\n    dup!(top());\n}\n\
         macro_rules! dup { ($e:expr) => { () }; }\n",
    );
    let counts = [("largest_cycle", 2), ("largest_cycle_without_doors", 1)];
    let table = with_door(
        &table_text(UP_LAYERS, &[("low", "high", 1)], &counts),
        "up",
        "top",
    );
    let report = guard(&shadowed_files, &table, &Foreign::default());
    assert_eq!(report.problems, Vec::<String>::new());
    assert_eq!(broken(&report), Vec::<String>::new());
    // Fallback token scanning routes nested `path!` tokens through the macro namespace.
    let nested_macro = uses(&[
        ("lib.rs", "mod low;\nmod high;\n"),
        (
            "low.rs",
            "pub fn up() { outer!(a => crate::high::helper!()); }\n",
        ),
        (
            "high.rs",
            "macro_rules! helper { () => { () }; }\npub(crate) use helper;\n",
        ),
    ]);
    assert_eq!(use_count(&nested_macro, "low", "high"), 1);
    // A block-local `macro_rules!` shadows an imported macro in both direct calls and
    // nested fallback token scans, while a qualified path still reaches the higher layer.
    let local_macro_shadow = uses(&[
        ("lib.rs", "mod low;\nmod high;\n"),
        (
            "low.rs",
            "use crate::high::helper;\n\
             macro_rules! outer { ($($t:tt)*) => { $($t)* }; }\n\
             pub fn up() {\n\
                 macro_rules! helper { () => { () }; }\n\
                 helper!();\n\
                 outer!(a => helper!());\n\
             }\n",
        ),
        (
            "high.rs",
            "macro_rules! helper { () => { () }; }\npub(crate) use helper;\n",
        ),
    ]);
    assert_eq!(use_count(&local_macro_shadow, "low", "high"), 0);
}

/// The generic arguments of a call among a macro's tokens are uses of their own.
#[test]
fn a_type_given_to_a_generic_call_in_a_macro_is_a_use() {
    let found = uses(&[
        ("lib.rs", "mod a;\nmod b;\nmod c;\n"),
        (
            "a.rs",
            "pub fn f() { m!(a => crate::b::g::<Vec<crate::c::T>>()); }\n",
        ),
        ("b.rs", "pub fn g<T>() {}\n"),
        ("c.rs", "pub struct T;\n"),
    ]);
    assert_eq!(use_count(&found, "a", "b"), 1);
    assert_eq!(use_count(&found, "a", "c"), 1);
}

/// After a range's dots `self` is the receiver, as at the start of an expression.
#[test]
fn a_method_on_self_after_a_range_in_a_macro_is_charged_to_its_impl() {
    let found = uses(&[
        ("lib.rs", "mod a;\nmod b;\nmod c;\npub struct Typer;\n"),
        (
            "a.rs",
            "use crate::Typer;\nimpl Typer { pub fn f(&self) { m!(a => 0..self.end()); } }\n",
        ),
        (
            "b.rs",
            "use crate::Typer;\nimpl Typer { pub fn end(&self) {} }\n",
        ),
        // A second `end`, so the name alone does not tell the unit.
        (
            "c.rs",
            "pub struct Other;\nimpl Other { pub fn end(&self) {} }\n",
        ),
    ]);
    assert_eq!(use_count(&found, "a", "b"), 1);
    assert_eq!(use_count(&found, "a", "c"), 0);
}

/// A door inside one unit is told as one that goes to no higher layer.
#[test]
fn a_door_within_a_unit_fails() {
    let files = cycle_sources("pub fn own() {}\npub fn up() {\n    own();\n}\n");
    let table = with_door(&table_text(UP_LAYERS, &[], &[]), "up", "own")
        .replace("to = \"high\"", "to = \"low\"");
    let found = problems(&files, &table);
    assert!(has(&found, "does not go to a higher layer"), "{found:?}");
}

#[test]
fn a_door_names_a_method_with_its_type() {
    let files = cycle_sources("pub fn up() {}\npub fn m(t: &crate::high::T) {\n    t.back();\n}\n");
    // The parameter's type is a use of its own, so the units stay in a cycle.
    let cycle = [("largest_cycle", 2)];
    let table = table_text(UP_LAYERS, &[("low", "high", 2)], &cycle);
    assert_eq!(
        problems(&files, &with_door(&table, "m", "T::back")),
        Vec::<String>::new()
    );
    assert!(has(
        &problems(&files, &with_door(&table, "m", "back")),
        "`m` in `low` -> `back` in `high`: no such call"
    ));
}

#[test]
fn a_door_is_one_function_and_an_exact_number_of_uses() {
    let twice = "pub fn up() {\n    crate::high::top();\n    crate::high::top();\n}\n";
    let table = table_text(UP_LAYERS, &[("low", "high", 2)], &[("largest_cycle", 2)]);
    let found = problems(&cycle_sources(twice), &with_door(&table, "up", "top"));
    assert!(has(&found, "2 uses found, the door says 1"), "{found:?}");
    let elsewhere = "pub fn up() { crate::high::top(); }\npub fn b() { crate::high::top(); }\n";
    let table = with_door(&table, "up", "top");
    // `b` makes the same call and is no door, so the units stay in a cycle.
    assert_eq!(
        problems(&cycle_sources(elsewhere), &table),
        Vec::<String>::new()
    );
    let table = table.replace("function = \"up\"", "function = \"c\"");
    assert!(has(
        &problems(&cycle_sources(elsewhere), &table),
        "no such call"
    ));
}

#[test]
fn a_door_to_no_unit_or_to_a_lower_layer_fails() {
    let table = with_door(
        &table_text(UP_LAYERS, &[("low", "high", 1)], &[]),
        "up",
        "top",
    );
    assert_eq!(problems(&up_sources(), &table), Vec::<String>::new());
    let found = problems(
        &up_sources(),
        &table.replace("to = \"high\"", "to = \"gone\""),
    );
    assert!(has(&found, "`gone` is no unit"), "{found:?}");
    let down = [("lib", 3), ("low", 2), ("high", 1)];
    let found = problems(
        &up_sources(),
        &with_door(&table_text(&down, &[], &[]), "up", "top"),
    );
    assert!(has(&found, "does not go to a higher layer"), "{found:?}");
}

#[test]
fn a_family_holds_its_private_children_in_one_unit() {
    let files = sources(&[
        ("lib.rs", "mod big;\nmod user;\n"),
        ("big.rs", "mod part;\npub fn whole() {}\n"),
        ("big/part.rs", "pub fn piece() { crate::user::up(); }\n"),
        ("user.rs", "pub fn up() { crate::big::whole(); }\n"),
    ]);
    let layers = [("lib", 3), ("big", 1), ("user", 2)];
    let table = table_text(&layers, &[("big", "user", 1)], &[("largest_cycle", 2)])
        .replace("families = []", "families = [\"big\"]");
    let report = guard(&files, &table, &Foreign::default());
    assert_eq!(report.problems, Vec::<String>::new());
    assert_eq!(report.units, ["lib", "big", "user"]);
}

/// A function of `n` lines from `fn` to its closing brace.
fn function_of(n: usize) -> String {
    format!("pub fn long() {{\n{}}}\n", "    let _ = 0;\n".repeat(n - 2))
}

#[test]
fn a_count_that_differs_fails_whether_too_high_or_too_low() {
    let files = sources(&[("lib.rs", &function_of(151))]);
    let layers = [("lib", 1)];
    assert_eq!(
        problems(
            &files,
            &table_text(&layers, &[], &[("functions_over_150", 1)])
        ),
        Vec::<String>::new()
    );
    let low = problems(&files, &table_text(&layers, &[], &[]));
    assert!(
        has(&low, "`functions_over_150` is 1, the table says 0"),
        "{low:?}"
    );
    let high = problems(
        &files,
        &table_text(&layers, &[], &[("functions_over_150", 2)]),
    );
    assert!(
        has(&high, "`functions_over_150` is 1, the table says 2"),
        "{high:?}"
    );
}

#[test]
fn a_function_is_long_above_150_and_400_lines() {
    let files = sources(&[(
        "lib.rs",
        &format!(
            "{}{}",
            function_of(150),
            function_of(401).replace("long", "longer")
        ),
    )]);
    let report = guard(
        &files,
        &table_text(&[("lib", 1)], &[], &[]),
        &Foreign::default(),
    );
    assert_eq!(report.found.counts["functions_over_150"], 1);
    assert_eq!(report.found.counts["functions_over_400"], 1);
}

#[test]
fn test_code_is_not_counted() {
    let files = sources(&[
        (
            "lib.rs",
            "mod other;\n#[cfg(test)]\nmod tests;\n#[cfg(test)]\nmod inline { pub fn f() { crate::other::g(); } }\n",
        ),
        ("other.rs", "pub fn g() {}\n"),
        ("tests.rs", "fn t() { crate::other::g(); }\n"),
    ]);
    let layers = [("lib", 1), ("other", 2)];
    let report = guard(&files, &table_text(&layers, &[], &[]), &Foreign::default());
    assert_eq!(report.problems, Vec::<String>::new());
    assert!(report.uses.is_empty(), "{:?}", report.uses);
}

/// The uses between units of some sources.
fn uses(files: &[(&str, &str)]) -> BTreeMap<(String, String), u64> {
    let layers: Vec<(String, u32)> = guard(
        &sources(files),
        &table_text(&[], &[], &[]),
        &Foreign::default(),
    )
    .units
    .into_iter()
    .map(|u| (u, 1))
    .collect();
    let layers: Vec<(&str, u32)> = layers.iter().map(|(u, n)| (u.as_str(), *n)).collect();
    guard(
        &sources(files),
        &table_text(&layers, &[], &[]),
        &Foreign::default(),
    )
    .uses
}

fn use_count(uses: &BTreeMap<(String, String), u64>, from: &str, to: &str) -> u64 {
    uses.get(&(from.to_string(), to.to_string()))
        .copied()
        .unwrap_or(0)
}

#[test]
fn a_path_is_followed_through_a_re_export_to_the_file_that_defines_it() {
    let found = uses(&[
        ("lib.rs", "mod a;\nmod b;\nmod c;\npub use c::Thing;\n"),
        ("a.rs", "use crate::Thing;\npub fn f(_: Thing) {}\n"),
        ("b.rs", "pub fn g() { let _ = crate::c::Thing::make(); }\n"),
        (
            "c.rs",
            "pub struct Thing;\nimpl Thing { pub fn make() -> Thing { Thing } }\n",
        ),
    ]);
    assert_eq!(use_count(&found, "a", "c"), 1);
    assert_eq!(use_count(&found, "b", "c"), 1);
    assert_eq!(use_count(&found, "a", "lib"), 0);
}

#[test]
fn a_method_called_on_self_is_charged_to_the_file_whose_impl_defines_it() {
    let found = uses(&[
        ("lib.rs", "mod a;\nmod b;\npub struct Typer;\n"),
        (
            "a.rs",
            "use crate::Typer;\nimpl Typer { pub fn read(&self) { self.write(); } }\n",
        ),
        (
            "b.rs",
            "use crate::Typer;\nimpl Typer { pub fn write(&self) {} }\n",
        ),
    ]);
    assert_eq!(use_count(&found, "a", "b"), 1);
}

#[test]
fn a_method_called_on_a_field_of_declared_type_is_charged_to_its_impl() {
    let found = uses(&[
        ("lib.rs", "mod a;\nmod b;\n"),
        (
            "a.rs",
            "pub struct Holder { pub state: crate::b::State }\nimpl Holder { pub fn go(&mut self) { self.state.advance(); } }\n",
        ),
        (
            "b.rs",
            "pub struct State;\nimpl State { pub fn advance(&mut self) {} }\n",
        ),
    ]);
    // The call, and the written type of the field.
    assert_eq!(use_count(&found, "a", "b"), 2);
}

#[test]
fn a_method_on_a_value_of_unknown_type_is_counted_only_if_one_unit_defines_the_name() {
    let found = uses(&[
        ("lib.rs", "mod a;\nmod b;\nmod c;\nmod d;\n"),
        (
            "a.rs",
            "pub fn f(v: &dyn std::fmt::Debug) { v.only_in_b(); v.in_b_and_c(); }\n",
        ),
        (
            "b.rs",
            "pub struct B;\nimpl B { pub fn only_in_b(&self) {} pub fn in_b_and_c(&self) {} }\n",
        ),
        (
            "c.rs",
            "pub struct C;\nimpl C { pub fn in_b_and_c(&self) {} }\n",
        ),
        (
            "d.rs",
            "pub struct D;\nimpl D { pub fn len(&self) {} }\npub fn z(v: Vec<u8>) { v.len(); }\n",
        ),
    ]);
    assert_eq!(use_count(&found, "a", "b"), 1);
    assert_eq!(use_count(&found, "a", "c"), 0);
    assert_eq!(use_count(&found, "d", "d"), 0);
}

#[test]
fn a_method_of_another_crate_is_not_matched_by_name() {
    let files = sources(&[
        ("lib.rs", "mod a;\nmod b;\n"),
        ("a.rs", "pub fn f(v: hgl_source::Thing) { v.describe(); }\n"),
        (
            "b.rs",
            "pub struct B;\nimpl B { pub fn describe(&self) {} }\n",
        ),
    ]);
    let mut foreign = Foreign::default();
    foreign.crates.insert("hgl_source".into());
    let layers = [("lib", 1), ("a", 1), ("b", 1)];
    let table = table_text(&layers, &[], &[]);
    assert!(guard(&files, &table, &foreign).uses.is_empty());
    foreign.methods.insert("describe".into());
    assert!(guard(&files, &table, &foreign).uses.is_empty());
    // Without being told, the name is matched, as the unit that defines it is the one.
    assert_eq!(guard(&files, &table, &Foreign::default()).uses.len(), 1);
}

/// A tracked state `Flow` in `values/read_flow`, as the real table tracks it.
fn flow_state() -> Foreign {
    Foreign {
        states: &[("flow_writers", "Flow", "values/read_flow")],
        ..Foreign::default()
    }
}

#[test]
fn a_field_assigned_or_changed_by_a_method_is_a_write() {
    // The count is of the units that write a field of `Flow`, defined in `values/read_flow`.
    let files = sources(&[
        ("lib.rs", "mod values;\nmod a;\nmod b;\nmod c;\n"),
        ("values.rs", "pub mod read_flow;\n"),
        (
            "values/read_flow.rs",
            "pub struct Flow { pub n: u32, pub items: Vec<u32> }\n",
        ),
        (
            "a.rs",
            "pub fn f(x: &mut crate::values::read_flow::Flow) { x.n = 1; }\n",
        ),
        (
            "b.rs",
            "pub fn g(x: &mut crate::values::read_flow::Flow) { x.items.push(2); let _ = x.n; }\n",
        ),
        (
            "c.rs",
            "pub fn h(x: &crate::values::read_flow::Flow) -> u32 { x.n }\n",
        ),
    ]);
    let layers = [
        ("lib", 4),
        ("values", 1),
        ("values/read_flow", 1),
        ("a", 2),
        ("b", 2),
        ("c", 2),
    ];
    let table = table_text(&layers, &[], &[("flow_writers", 2)]);
    let report = guard(&files, &table, &flow_state());
    assert_eq!(report.problems, Vec::<String>::new());
    assert_eq!(report.found.counts["flow_writers"], 2);
}

#[test]
fn each_file_of_the_lower_crate_is_a_writer_of_its_own() {
    // One unit for its dependencies, yet Cargo lets any of its files write the state. A
    // module above names the type by the root's re-export or by the crate, from any depth.
    let writes = |ty: &str| format!("pub fn f(x: &mut {ty}) {{ x.flag = false; }}\n");
    let files = |above: &str| {
        let above = writes(above);
        let lower = writes("crate::hgl_program::Program");
        sources(&[
            (
                "lib.rs",
                "mod hgl_program;\nmod a;\npub use hgl_program::Program;\n",
            ),
            (
                "hgl_program.rs",
                "mod program;\nmod canonical;\nmod imports;\nmod reader;\npub use program::Program;\n",
            ),
            (
                "hgl_program/program.rs",
                "pub struct Program { pub flag: bool }\n",
            ),
            ("hgl_program/canonical.rs", lower.as_str()),
            ("hgl_program/imports.rs", lower.as_str()),
            (
                "hgl_program/reader.rs",
                "pub fn g(x: &crate::hgl_program::Program) -> bool { x.flag }\n",
            ),
            ("a.rs", "mod inner;\n"),
            ("a/inner.rs", above.as_str()),
        ])
    };
    let foreign = Foreign {
        states: &[("program_writers", "Program", LOWER)],
        ..Foreign::default()
    };
    let layers = [("lib", 1), (LOWER, 1), ("a", 2), ("a/inner", 2)];
    let table = table_text(&layers, &[], &[("program_writers", 3)])
        .replace("families = []", "families = [\"hgl_program\"]");
    for spelling in ["crate::Program", "hgl_program::Program"] {
        let report = guard(&files(spelling), &table, &foreign);
        assert_eq!(report.problems, Vec::<String>::new(), "{spelling}");
        // Two below and one above.
        assert_eq!(report.found.counts["program_writers"], 3, "{spelling}");
    }
}

#[test]
fn a_tracked_state_that_is_gone_is_a_problem_not_a_fall_to_zero() {
    let files = sources(&[("lib.rs", "pub struct Other;\n")]);
    let found = guard(&files, &table_text(&[("lib", 1)], &[], &[]), &flow_state()).problems;
    assert!(
        has(&found, "`Flow` is not a struct of unit `values/read_flow`"),
        "{found:?}"
    );
}

/// The uses between `a` and `b` of `lib.rs` plus two files, `b` the one that defines.
fn pair_uses(a: &str, b: &str) -> u64 {
    let found = uses(&[("lib.rs", "mod a;\nmod b;\n"), ("a.rs", a), ("b.rs", b)]);
    use_count(&found, "a", "b")
}

#[test]
fn a_name_an_if_let_binds_does_not_outlive_it() {
    let thing = "pub fn name() {}\npub fn some() -> Option<u8> { None }\n";
    // `name` in the `else` and after is the imported function, not the binding.
    let leaky = "use crate::b::{name, some};\npub fn f() {\n    if let Some(name) = some() { let _ = name; } else { name(); }\n    name();\n}\n";
    assert_eq!(pair_uses(leaky, thing), 3);
    let looping = "use crate::b::{name, some};\npub fn f() {\n    while let Some(name) = some() { let _ = name; }\n    name();\n}\n";
    assert_eq!(pair_uses(looping, thing), 2);
}

#[test]
fn what_an_impl_and_a_trait_name_outside_their_methods_is_read() {
    let b = "pub struct T;\npub struct G<X>(X);\npub trait Tr {}\n";
    let assoc = "pub struct S;\nimpl std::ops::Deref for S { type Target = crate::b::T; fn deref(&self) -> &crate::b::T { loop {} } }\nimpl S { pub const C: Option<crate::b::T> = None; }\n";
    // The associated type, the method's return type, and the constant's type.
    assert_eq!(pair_uses(assoc, b), 3);
    let header = "pub trait U: crate::b::Tr { type A: crate::b::Tr; const K: Option<crate::b::T>; fn needs(&self, _: crate::b::T); }\n";
    assert_eq!(pair_uses(header, b), 4);
}

#[test]
fn a_struct_literals_generic_arguments_and_a_module_level_macro_are_read() {
    let b = "pub struct G<X>(pub X);\npub struct T;\n";
    let literal = "pub fn f() { let _ = crate::b::G::<crate::b::T> (crate::b::T); }\npub struct H { pub x: u8 }\npub fn g() { let _ = H { x: 1 }; let _ = <crate::b::T>::default; }\n";
    assert!(pair_uses(literal, b) >= 4);
    let brace = "pub struct Wrap<X> { pub x: X }\npub fn h() -> Wrap<crate::b::T> { Wrap::<crate::b::T> { x: crate::b::T } }\n";
    // `Wrap::<T> { .. }` names `T` in the literal's path, as well as in the return type.
    assert_eq!(pair_uses(brace, b), 3);
    let makes = "thread_local! { static CACHE: Option<crate::b::T> = None; }\n";
    assert_eq!(pair_uses(makes, b), 1);
}

#[test]
fn an_inherent_method_hides_a_trait_method_of_the_same_name() {
    let files = [
        ("lib.rs", "mod a;\nmod b;\nmod c;\npub struct T;\n"),
        ("a.rs", "use crate::T;\npub fn f(t: &T) { t.go(); }\n"),
        (
            "b.rs",
            "use crate::T;\npub trait Go { fn go(&self); }\nimpl Go for T { fn go(&self) {} }\n",
        ),
        ("c.rs", "use crate::T;\nimpl T { pub fn go(&self) {} }\n"),
    ];
    let found = uses(&files);
    assert_eq!(use_count(&found, "a", "c"), 1);
    assert_eq!(use_count(&found, "a", "b"), 0);
}

#[test]
fn only_a_cfg_that_needs_test_leaves_code_out() {
    let files = sources(&[
        (
            "lib.rs",
            "mod b;\n#[cfg(any(test, debug_assertions))]\npub fn kept() { crate::b::g(); }\n#[cfg(all(unix, test))]\npub fn left() { crate::b::g(); }\n#[cfg(not(test))]\npub fn also_kept() { crate::b::g(); }\n#[cfg(feature = \"testing\")]\npub fn gated() { crate::b::g(); }\n",
        ),
        ("b.rs", "pub fn g() {}\n"),
    ]);
    let layers = [("lib", 1), ("b", 1)];
    let report = guard(&files, &table_text(&layers, &[], &[]), &Foreign::default());
    assert_eq!(report.uses[&("lib".to_string(), "b".to_string())], 3);
}

#[test]
fn the_largest_cycle_counts_units_that_reach_each_other() {
    let files = sources(&[
        ("lib.rs", "mod a;\nmod b;\nmod c;\n"),
        ("a.rs", "pub fn f() { crate::b::g(); }\n"),
        ("b.rs", "pub fn g() { crate::a::f(); crate::c::h(); }\n"),
        ("c.rs", "pub fn h() {}\n"),
    ]);
    let layers = [("lib", 4), ("a", 3), ("b", 3), ("c", 1)];
    let report = guard(
        &files,
        &table_text(&layers, &[], &[("largest_cycle", 2)]),
        &Foreign::default(),
    );
    assert_eq!(report.problems, Vec::<String>::new());
}

#[test]
fn the_table_reads_back_what_it_was_written_as() {
    let table = Table::parse(&table_text(
        UP_LAYERS,
        &[("low", "high", 4)],
        &[("functions_over_150", 7)],
    ))
    .unwrap();
    assert_eq!(table.layers["high"], 2);
    assert_eq!(table.exceptions["low"]["high"], 4);
    assert_eq!(table.counts["functions_over_150"], 7);
    assert!(Table::parse("surprise = 1").is_err());
}

#[test]
fn a_sibling_crates_test_only_methods_are_not_its_methods() {
    let files = sources(&[
        (
            "lib.rs",
            "mod helpers;\npub struct S;\nimpl S { pub fn shown(&self) {} #[cfg(test)] pub fn hidden(&self) {} }\n#[cfg(test)]\nmod tests;\n",
        ),
        (
            "helpers.rs",
            "impl crate::S { pub fn also(&self) {} pub fn assoc() {} }\n",
        ),
        ("tests.rs", "impl crate::S { pub fn in_tests(&self) {} }\n"),
    ]);
    let names: Vec<_> = receiver_methods(&files).into_iter().collect();
    assert_eq!(names, ["also", "shown"]);
}

#[test]
fn a_function_or_impl_inside_a_block_has_a_scope_of_its_own() {
    let b = "pub struct T;\nimpl T { pub fn go(&self) {} }\npub fn make() -> T { T }\npub fn name() {}\n";
    // The nested `fn` types its parameter, so `t.go()` is `T`'s; its parameter `name`
    // does not hide the imported `name()` after it, and the outer `t` keeps its type.
    let nested = "use crate::b::{name, make, T};\npub fn f() {\n    let t = make();\n    fn inner(t: &T, name: u8) { t.go(); let _ = name; }\n    t.go();\n    name();\n}\n";
    // `make()` 1, `T` in `inner`'s signature 1, `t.go()` twice, `name()` 1.
    assert_eq!(pair_uses(nested, b), 5);
    let method = "use crate::b::{name, T};\npub fn f() {\n    struct W(T);\n    impl W { fn run(&self) { self.0.go(); } }\n    name();\n}\n";
    assert_eq!(pair_uses(method, b), 3);
}

#[test]
fn a_nested_function_is_counted_for_its_length() {
    let inner = function_of(151).replace("long", "inner");
    let files = sources(&[("lib.rs", &format!("pub fn outer() {{\n{inner}}}\n"))]);
    let report = guard(
        &files,
        &table_text(&[("lib", 1)], &[], &[]),
        &Foreign::default(),
    );
    assert_eq!(report.found.counts["functions_over_150"], 2);
}

#[test]
fn a_macro_rules_body_a_type_qualified_path_and_a_block_use_are_read() {
    let b = "pub struct T;\nimpl T { pub fn make() -> T { T } pub const N: u8 = 1; }\npub fn top() {}\npub enum E { V }\n";
    let rules = "macro_rules! up { () => { crate::b::top() }; }\n";
    assert_eq!(pair_uses(rules, b), 1);
    let qualified = "pub fn f() { let _ = <crate::b::T>::make(); let _ = <crate::b::T as Default>::default; }\n";
    // The type is named twice, and `make` is `T`'s method.
    assert_eq!(pair_uses(qualified, b), 3);
    let chained = "pub fn f() {\n    use crate::b;\n    use b::top;\n    top();\n}\n";
    assert_eq!(pair_uses(chained, b), 1);
    let test_use =
        "pub fn f() {\n    #[cfg(test)]\n    use crate::b::top;\n    fn top() {}\n    top();\n}\n";
    assert_eq!(pair_uses(test_use, b), 0);
}

#[test]
fn a_table_that_says_less_than_it_means_is_an_error_naming_the_key() {
    let cases = [
        ("surprise = 1\n", "unknown section `surprise`"),
        (
            "[constant_reader]\n\"a.rs\" = -1\n",
            "`constant_reader.a.rs` is not a count",
        ),
        ("[layers]\n\"a\" = 18\n", "`layers.a`"),
        ("[layers]\n\"a\" = 0\n", "`layers.a`"),
        (
            "[exceptions.\"a\"]\n\"b\" = 0\n",
            "`exceptions.a.b` has no uses",
        ),
        ("[exceptions.\"a\"]\n", "`exceptions.a` has no row"),
        ("families = [\"a\", \"a\"]\n", "`families` names `a` twice"),
        ("doors = [\"a\"]\n", "`doors` holds a non-table"),
        (
            "[[doors]]\nfrom = \"a\"\nfunction = \"g\"\nto = \"b\"\ncall = \"f\"\nuses = 1\n",
            "has no `reason`",
        ),
        (
            "[[doors]]\nfrom = \"a\"\nfunction = \"g\"\nto = \"b\"\ncall = \"f\"\nuses = 0\nreason = \"r\"\n",
            "has no `uses`",
        ),
        (
            "[[doors]]\nfrom = \"a\"\nunits = \"b\"\n",
            "unknown key `units`",
        ),
        (
            "[[doors]]\nfrom = \"a\"\nfunction = \"g\"\nto = \"b\"\ncall = \"f\"\nuses = 1\nreason = \"r\"\n\
             [[doors]]\nfrom = \"a\"\nfunction = \"g\"\nto = \"b\"\ncall = \"f\"\nuses = 2\nreason = \"s\"\n",
            "names `g` in `a` -> `f` in `b` twice",
        ),
    ];
    for (text, wanted) in cases {
        let error = Table::parse(text).expect_err(text);
        assert!(error.contains(wanted), "{text:?}: {error}");
    }
}

#[test]
fn sibling_globs_in_a_block_are_resolved_in_linear_work() {
    let files = sources(&[
        ("lib.rs", "mod a;\nmod b;\nmod c;\nmod d;\n"),
        (
            "a.rs",
            "use crate::b;\nuse crate::c;\nuse crate::d;\npub fn f() {\n    use b::*;\n    use c::*;\n    use d::*;\n    top();\n    other();\n}\n",
        ),
        ("b.rs", "pub fn nothing() {}\n"),
        ("c.rs", "pub fn other() {}\n"),
        ("d.rs", "pub fn top() {}\n"),
    ]);
    let parsed = parse(&files);
    let mut krate = Crate::load(&parsed, &[]);
    krate.register_impls();
    krate.resolve_signatures();
    let facts = krate.walk();
    let by_unit = |from: &str, to: &str| {
        let at = |name: &str| krate.units.iter().position(|u| u == name).unwrap();
        facts.uses.get(&(at(from), at(to))).copied().unwrap_or(0)
    };
    assert_eq!(
        (by_unit("a", "d"), by_unit("a", "c"), by_unit("a", "b")),
        (1, 1, 0)
    );
    // A few paths per name, not one per combination of globs.
    assert!(krate.resolutions.get() < 200, "{}", krate.resolutions.get());
}

#[test]
fn a_glob_sees_the_imports_made_before_it_in_its_block() {
    let files = [
        ("lib.rs", "mod a;\nmod high;\n"),
        (
            "a.rs",
            "pub fn f() {\n    use crate::high;\n    use high::*;\n    top();\n}\n",
        ),
        ("high.rs", "pub fn top() {}\n"),
    ];
    assert_eq!(use_count(&uses(&files), "a", "high"), 1);
}

#[test]
fn a_glob_of_an_imported_enum_gives_its_variants() {
    let files = [
        ("lib.rs", "mod a;\nmod high;\n"),
        (
            "a.rs",
            "pub fn f() {\n    use crate::high::E;\n    use E::*;\n    let _ = V;\n}\n",
        ),
        ("high.rs", "pub enum E {\n    V,\n}\n"),
    ];
    assert_eq!(use_count(&uses(&files), "a", "high"), 1);
}

#[test]
fn a_use_in_an_inner_block_does_not_change_an_outer_blocks_use() {
    let files = [
        ("lib.rs", "mod a;\nmod b;\nmod c;\n"),
        (
            "a.rs",
            "pub fn f() {\n    use crate::b;\n    use b::top;\n    {\n        use crate::c as b;\n        top();\n        let _ = b::other;\n    }\n}\n",
        ),
        ("b.rs", "pub fn top() {}\n"),
        ("c.rs", "pub fn top() {}\npub fn other() {}\n"),
    ];
    let found = uses(&files);
    // `top` is `b::top` as the outer block wrote it; `b::other` is `c`'s.
    assert_eq!(use_count(&found, "a", "b"), 1);
    assert_eq!(use_count(&found, "a", "c"), 1);
}
