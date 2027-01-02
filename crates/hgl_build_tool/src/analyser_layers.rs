//! CI gate that lets the analyser's layer table only fall (hgl-compiler#1957, stage 0
//! of #1951).
//!
//! `crates/hgl_analyser/layers.toml` records each analyser unit's layer, each
//! dependency against the order with its number of uses, and some counts. The
//! analyser's own `layers` test holds the table to the source exactly. This command
//! holds a change to the base's table: the number of rows, the number of uses and
//! each held count may not rise. It compares totals, not rows: moving a thing down
//! turns its own upward uses into rows of its new file, so a rule of "no new row"
//! would refuse the clean-up itself. It prints each unit whose layer changed, for the
//! reviewer. The lines of the constant reader are compared row by row: each may only
//! fall or go, and none may be added (#5554).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use crate::Result;

/// The counts that may rise by as many units as the change adds: a split inside the
/// cycle adds its new file to it.
const CYCLES: &[&str] = &["largest_cycle", "largest_cycle_without_doors"];

/// What the comparison reads from one table.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Summary {
    /// Each unit's layer.
    layers: BTreeMap<String, i64>,
    /// The number of rows of the exceptions.
    rows: u64,
    /// The uses the rows add up to.
    uses: u64,
    counts: BTreeMap<String, u64>,
    /// The rows with a use that is no door's, and those uses.
    open_rows: u64,
    open_uses: u64,
    /// The upward calls that stay, each with its uses.
    doors: BTreeMap<String, u64>,
    /// Files that hold their private children, so make one unit.
    families: BTreeSet<String>,
    /// Each file of the constant reader and its lines; absent in a table without the
    /// section.
    pub(crate) constant_reader: Option<BTreeMap<String, u64>>,
}

/// An integer of `table[key]`, or an error naming `what`.
fn integer(value: &toml::Value, what: &str) -> Result<i64> {
    value
        .as_integer()
        .ok_or_else(|| format!("{what} is not an integer").into())
}

/// The section `key` as a table; absent is empty, and anything but a table is an error.
fn section<'t>(root: &'t toml::Table, key: &str) -> Result<Option<&'t toml::Table>> {
    match root.get(key) {
        None => Ok(None),
        Some(value) => value
            .as_table()
            .map(Some)
            .ok_or_else(|| format!("`{key}` is not a table").into()),
    }
}

/// A list of strings, `key`, none twice; absent is empty.
fn names(root: &toml::Table, key: &str) -> Result<BTreeSet<String>> {
    let Some(value) = root.get(key) else {
        return Ok(BTreeSet::new());
    };
    let list = value
        .as_array()
        .ok_or_else(|| format!("`{key}` is not a list"))?;
    let mut out = BTreeSet::new();
    for item in list {
        let name = item
            .as_str()
            .ok_or_else(|| format!("`{key}` holds a value that is not a string"))?;
        if !out.insert(name.to_string()) {
            return Err(format!("`{key}` names `{name}` twice").into());
        }
    }
    Ok(out)
}

/// The doors, each a table of the strings `from`, `function`, `to`, `call` and `reason`
/// and the count `uses`, none twice; absent is empty. Gives each door's uses by its name,
/// `function of from -> call of to`, and adds them to `rows` by `(from, to)`.
fn doors(
    root: &toml::Table,
    rows: &mut BTreeMap<(String, String), u64>,
) -> Result<BTreeMap<String, u64>> {
    let Some(value) = root.get("doors") else {
        return Ok(BTreeMap::new());
    };
    let mut out = BTreeMap::new();
    for item in value.as_array().ok_or("`doors` is not a list")? {
        let item = item.as_table().ok_or("`doors` holds a non-table")?;
        let text = |key: &str| {
            item.get(key)
                .and_then(toml::Value::as_str)
                .filter(|text| !text.trim().is_empty())
                .ok_or_else(|| format!("a door of `doors` has no `{key}`"))
        };
        text("reason")?;
        let (from, to) = (text("from")?, text("to")?);
        let name = format!(
            "{} of {from} -> {} of {to}",
            text("function")?,
            text("call")?
        );
        let uses = item.get("uses").ok_or("a door of `doors` has no `uses`")?;
        let uses = u64::try_from(integer(uses, "doors.uses")?)?;
        *rows.entry((from.into(), to.into())).or_default() += uses;
        if out.insert(name.clone(), uses).is_some() {
            return Err(format!("`doors` names `{name}` twice").into());
        }
    }
    Ok(out)
}

/// The sections of a table, and the lists. A key outside them is an error: a misspelt
/// section would otherwise read as empty and let the totals fall unseen.
const KEYS: &[&str] = &[
    "families",
    "doors",
    "counts",
    "constant_reader",
    "layers",
    "exceptions",
];

/// The layers a table has: the analyser's `LAYERS`.
const LAYERS: i64 = 17;

impl Summary {
    /// Reads a table's text. An unknown key, a layer outside 1 to 17, a name listed
    /// twice, a row with no uses, a `from` with no row and a total that overflows are
    /// errors, each naming the key.
    pub(crate) fn parse(text: &str) -> Result<Summary> {
        let root: toml::Table = text.parse()?;
        if let Some(key) = root.keys().find(|k| !KEYS.contains(&k.as_str())) {
            return Err(format!("unknown section `{key}`").into());
        }
        let mut by_door = BTreeMap::new();
        let mut summary = Summary {
            doors: doors(&root, &mut by_door)?,
            families: names(&root, "families")?,
            ..Summary::default()
        };
        for (unit, layer) in section(&root, "layers")?.into_iter().flatten() {
            let layer = integer(layer, &format!("layers.{unit}"))?;
            if !(1..=LAYERS).contains(&layer) {
                return Err(format!("`layers.{unit}` is {layer}: a layer is 1 to {LAYERS}").into());
            }
            summary.layers.insert(unit.clone(), layer);
        }
        for (name, n) in section(&root, "counts")?.into_iter().flatten() {
            let n = u64::try_from(integer(n, &format!("counts.{name}"))?)?;
            summary.counts.insert(name.clone(), n);
        }
        if let Some(files) = section(&root, "constant_reader")? {
            let mut rows = BTreeMap::new();
            for (file, n) in files {
                let n = u64::try_from(integer(n, &format!("constant_reader.{file}"))?)?;
                rows.insert(file.clone(), n);
            }
            summary.constant_reader = Some(rows);
        }
        for (from, row) in section(&root, "exceptions")?.into_iter().flatten() {
            let row = row
                .as_table()
                .ok_or_else(|| format!("exceptions.{from} is not a table"))?;
            if row.is_empty() {
                return Err(format!("`exceptions.{from}` has no row: remove it").into());
            }
            for (to, n) in row {
                let what = format!("exceptions.{from}.{to}");
                let n = u64::try_from(integer(n, &what)?)?;
                if n == 0 {
                    return Err(format!("`{what}` has no uses: remove the row").into());
                }
                summary.rows += 1;
                summary.uses = summary.uses.checked_add(n).ok_or_else(|| {
                    format!("`{what}`: the uses add up to more than a count holds")
                })?;
                let own = by_door.remove(&(from.clone(), to.clone())).unwrap_or(0);
                let open = n
                    .checked_sub(own)
                    .ok_or_else(|| format!("`{what}` is {n}, and its doors have {own} uses"))?;
                summary.open_rows += u64::from(open > 0);
                summary.open_uses += open;
            }
        }
        if let Some((from, to)) = by_door.keys().next() {
            return Err(format!("a door goes from `{from}` to `{to}`, which has no row").into());
        }
        Ok(summary)
    }
}

/// The result of comparing a table with the base's.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Comparison {
    /// What rose: each is a reason to refuse the change.
    pub(crate) rises: Vec<String>,
    /// What the reviewer is told: the totals, and each unit that moved layer.
    pub(crate) report: Vec<String>,
}

/// One line for a total: `name: base -> head`.
fn line(name: &str, base: u64, head: u64) -> String {
    format!("{name}: {base} -> {head}")
}

impl Comparison {
    /// Reports each name added to or removed from a list of the table.
    fn changed(&mut self, what: &str, base: &BTreeSet<String>, head: &BTreeSet<String>) {
        for name in head.difference(base) {
            self.report.push(format!("{what} added: {name}"));
        }
        for name in base.difference(head) {
            self.report.push(format!("{what} removed: {name}"));
        }
    }

    /// Reports a total, and refuses it if it rose.
    fn total(&mut self, name: &str, base: u64, head: u64) {
        self.report.push(line(name, base, head));
        if head > base {
            self.rises
                .push(format!("{name} rose from {base} to {head}"));
        }
    }

    /// Reports each changed row of the constant reader, and refuses one that rose or is
    /// new. A base without the section has nothing to compare with.
    fn constant_reader(&mut self, base: &Summary, head: &Summary) {
        let Some(base) = &base.constant_reader else {
            return;
        };
        let Some(head) = &head.constant_reader else {
            self.rises
                .push("the section `constant_reader` was removed: leave it empty".to_string());
            return;
        };
        for (file, &now) in head {
            match base.get(file) {
                Some(&was) if was != now => self.total(file, was, now),
                Some(_) => {}
                None => self
                    .rises
                    .push(format!("`{file}` is a new file of the constant reader")),
            }
        }
        for file in base.keys().filter(|file| !head.contains_key(*file)) {
            self.report.push(format!("{file}: removed"));
        }
    }

    /// Reports a largest cycle, and refuses it if it rose by more than the units `added`.
    /// A rise within them is for the reviewer: does each new unit belong in the cycle?
    fn cycle(&mut self, name: &str, base: u64, head: u64, added: &[&str]) {
        self.report.push(line(name, base, head));
        let rise = head.saturating_sub(base);
        if rise > added.len() as u64 {
            self.rises.push(format!(
                "{name} rose from {base} to {head}, by more than the {} units added",
                added.len()
            ));
        } else if rise > 0 {
            self.report.push(format!(
                "{name} rose by {rise}: the reviewer confirms that each new unit belongs in \
                 the cycle: {}",
                added.join(", ")
            ));
        }
    }
}

/// Compares `head` with `base`. A total that rises, or a held count the head no
/// longer has, is refused; one that falls or stays is accepted. A largest cycle may rise
/// by as many units as `head` adds. No row of the constant reader may rise or be added.
pub(crate) fn compare(base: &Summary, head: &Summary) -> Comparison {
    let mut out = Comparison::default();
    out.total("rows", base.rows, head.rows);
    out.total("uses", base.uses, head.uses);
    // What is left for the clean-up of #1951 to bring to 0.
    for (name, was, now) in [
        ("rows that are not doors", base.open_rows, head.open_rows),
        ("uses that are not doors", base.open_uses, head.open_uses),
    ] {
        out.report.push(line(name, was, now));
    }
    let added: Vec<&str> = (head.layers.keys())
        .filter(|unit| !base.layers.contains_key(*unit))
        .map(String::as_str)
        .collect();
    for (name, &was) in &base.counts {
        match head.counts.get(name) {
            Some(&now) if CYCLES.contains(&name.as_str()) => out.cycle(name, was, now, &added),
            Some(&now) => out.total(name, was, now),
            None => out
                .rises
                .push(format!("count `{name}` was removed from the table")),
        }
    }
    for (name, now) in &head.counts {
        if !base.counts.contains_key(name) {
            out.report.push(format!("{name}: new, {now}"));
        }
    }
    out.constant_reader(base, head);
    for (unit, &layer) in &head.layers {
        match base.layers.get(unit) {
            Some(&was) if was != layer => {
                out.report.push(format!("{unit}: layer {was} -> {layer}"))
            }
            Some(_) => {}
            None => out.report.push(format!("{unit}: new, layer {layer}")),
        }
    }
    for unit in base.layers.keys().filter(|u| !head.layers.contains_key(*u)) {
        out.report.push(format!("{unit}: removed"));
    }
    // A new door lowers `largest_cycle_without_doors` with no change of the code: say so.
    let names = |doors: &BTreeMap<String, u64>| -> BTreeSet<String> {
        doors
            .iter()
            .map(|(door, n)| format!("{door}, {n} uses"))
            .collect()
    };
    out.changed("door", &names(&base.doors), &names(&head.doors));
    out.changed("family", &base.families, &head.families);
    out
}

/// Compares the table at `table` with the one at `base`, prints the result, and says
/// whether the change is allowed.
pub(crate) fn check(table: &Path, base: &Path) -> Result<bool> {
    let read = |path: &Path| -> Result<Summary> {
        let text =
            fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
        Summary::parse(&text).map_err(|error| format!("{}: {error}", path.display()).into())
    };
    let result = compare(&read(base)?, &read(table)?);
    for line in &result.report {
        println!("{line}");
    }
    for rise in &result.rises {
        eprintln!("analyser layers: {rise}");
    }
    if !result.rises.is_empty() {
        eprintln!(
            "analyser layers: the totals of {} may only fall; lower a dependency instead \
             (docs/architecture/analyser-layers.md)",
            table.display()
        );
    }
    Ok(result.rises.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A table with layers `(unit, layer)`, rows `(from, to, uses)` and counts.
    fn table(
        layers: &[(&str, i64)],
        rows: &[(&str, &str, i64)],
        counts: &[(&str, i64)],
    ) -> Summary {
        let mut text = String::from("[counts]\n");
        for (name, n) in counts {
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
        Summary::parse(&text).expect("a table")
    }

    const LAYERS: &[(&str, i64)] = &[("a", 1), ("b", 2), ("c", 3)];

    #[test]
    fn totals_are_the_rows_and_the_uses() {
        let t = table(LAYERS, &[("a", "b", 3), ("a", "c", 4), ("b", "c", 1)], &[]);
        assert_eq!((t.rows, t.uses), (3, 8));
    }

    #[test]
    fn an_unchanged_table_is_accepted() {
        let t = table(LAYERS, &[("a", "b", 3)], &[("functions_over_150", 5)]);
        assert!(compare(&t, &t).rises.is_empty());
    }

    #[test]
    fn a_higher_total_of_rows_is_refused() {
        let base = table(LAYERS, &[("a", "b", 3)], &[]);
        let head = table(LAYERS, &[("a", "b", 2), ("a", "c", 1)], &[]);
        assert_eq!(compare(&base, &head).rises, ["rows rose from 1 to 2"]);
    }

    #[test]
    fn a_higher_total_of_uses_is_refused() {
        let base = table(LAYERS, &[("a", "b", 3)], &[]);
        let head = table(LAYERS, &[("a", "b", 4)], &[]);
        assert_eq!(compare(&base, &head).rises, ["uses rose from 3 to 4"]);
    }

    #[test]
    fn a_higher_held_count_is_refused() {
        let base = table(LAYERS, &[], &[("functions_over_400", 8)]);
        let head = table(LAYERS, &[], &[("functions_over_400", 9)]);
        assert_eq!(
            compare(&base, &head).rises,
            ["functions_over_400 rose from 8 to 9"]
        );
    }

    #[test]
    fn a_held_count_that_goes_missing_is_refused() {
        let base = table(LAYERS, &[], &[("flow_writers", 16)]);
        let head = table(LAYERS, &[], &[]);
        assert_eq!(
            compare(&base, &head).rises,
            ["count `flow_writers` was removed from the table"]
        );
    }

    #[test]
    fn lower_totals_and_counts_are_accepted() {
        let base = table(
            LAYERS,
            &[("a", "b", 3), ("a", "c", 4)],
            &[("flow_writers", 16)],
        );
        let head = table(LAYERS, &[("a", "b", 2)], &[("flow_writers", 15)]);
        assert!(compare(&base, &head).rises.is_empty());
    }

    #[test]
    fn a_new_row_is_accepted_when_the_totals_fall() {
        // Moving a thing down turns its own upward uses into rows of its new file.
        let base = table(LAYERS, &[("a", "b", 5), ("a", "c", 5)], &[]);
        let head = table(LAYERS, &[("b", "c", 2), ("a", "c", 2)], &[]);
        assert!(compare(&base, &head).rises.is_empty());
    }

    #[test]
    fn a_largest_cycle_may_rise_by_the_units_added_and_no_more() {
        let with_new = [("a", 1), ("b", 2), ("c", 3), ("new", 1)];
        for name in CYCLES {
            let base = table(LAYERS, &[], &[(name, 80)]);
            let one_more = compare(&base, &table(&with_new, &[], &[(name, 81)]));
            assert!(one_more.rises.is_empty(), "{:?}", one_more.rises);
            assert!(
                (one_more.report.iter())
                    .any(|l| l.contains(&format!("{name} rose by 1")) && l.ends_with(": new")),
                "{:?}",
                one_more.report
            );
            assert_eq!(
                compare(&base, &table(&with_new, &[], &[(name, 82)])).rises,
                [format!(
                    "{name} rose from 80 to 82, by more than the 1 units added"
                )]
            );
            assert_eq!(
                compare(&base, &table(LAYERS, &[], &[(name, 81)])).rises,
                [format!(
                    "{name} rose from 80 to 81, by more than the 0 units added"
                )]
            );
        }
    }

    /// A table with the rows `a -> b` and `a -> c`, and a door with `uses` of `a -> b`.
    fn with_door(uses: u64) -> Result<Summary> {
        Summary::parse(&format!(
            "[[doors]]\nfrom = \"a\"\nfunction = \"g\"\nto = \"b\"\ncall = \"f\"\nuses = {uses}\n\
             reason = \"r\"\n[exceptions.\"a\"]\n\"b\" = 2\n\"c\" = 3\n"
        ))
    }

    #[test]
    fn a_doors_uses_stay_in_the_totals_and_leave_the_open_ones() {
        let all = with_door(2).unwrap();
        assert_eq!((all.rows, all.uses), (2, 5));
        assert_eq!((all.open_rows, all.open_uses), (1, 3));
        let one = with_door(1).unwrap();
        assert_eq!((one.open_rows, one.open_uses), (2, 4));
        let error = with_door(3).unwrap_err().to_string();
        assert!(error.contains("is 2, and its doors have 3 uses"), "{error}");
    }

    #[test]
    fn a_count_the_base_does_not_have_is_reported() {
        let base = table(LAYERS, &[], &[]);
        let head = table(LAYERS, &[], &[("largest_cycle_without_doors", 81)]);
        let result = compare(&base, &head);
        assert!(result.rises.is_empty());
        assert!(
            result
                .report
                .contains(&"largest_cycle_without_doors: new, 81".to_string())
        );
    }

    #[test]
    fn a_row_of_the_constant_reader_only_falls_or_goes() {
        let rises = |base: &str, head: &str| {
            let [base, head] = [base, head].map(|text| Summary::parse(text).expect("a table"));
            compare(&base, &head).rises
        };
        let base = "[constant_reader]\n\"constant.rs\" = 9\n\"constant/parts.rs\" = 5\n";
        for accepted in [
            base,
            "[constant_reader]\n\"constant.rs\" = 8\n\"constant/parts.rs\" = 5\n",
            "[constant_reader]\n\"constant.rs\" = 9\n",
            "[constant_reader]\n",
        ] {
            assert_eq!(rises(base, accepted), Vec::<String>::new(), "{accepted}");
        }
        // A fall of one row pays for no rise of another.
        let raised = "[constant_reader]\n\"constant.rs\" = 3\n\"constant/parts.rs\" = 6\n";
        assert_eq!(rises(base, raised), ["constant/parts.rs rose from 5 to 6"]);
        let added = "[constant_reader]\n\"constant.rs\" = 3\n\"constant/new.rs\" = 1\n";
        assert_eq!(
            rises(base, added),
            ["`constant/new.rs` is a new file of the constant reader"]
        );
        assert_eq!(
            rises(base, ""),
            ["the section `constant_reader` was removed: leave it empty"]
        );
        assert_eq!(rises("", base), Vec::<String>::new());
    }

    #[test]
    fn each_unit_that_changed_layer_is_reported() {
        let base = table(&[("a", 1), ("b", 2), ("gone", 3)], &[], &[]);
        let head = table(&[("a", 1), ("b", 1), ("new", 4)], &[], &[]);
        let report = compare(&base, &head).report;
        assert!(report.contains(&"b: layer 2 -> 1".to_string()));
        assert!(report.contains(&"new: new, layer 4".to_string()));
        assert!(report.contains(&"gone: removed".to_string()));
        assert!(!report.iter().any(|l| l.starts_with("a:")));
    }

    #[test]
    fn a_door_or_a_family_added_or_removed_is_reported() {
        let table = |families: &str, call: &str| {
            Summary::parse(&format!(
                "families = {families}\n[[doors]]\nfrom = \"a\"\nfunction = \"h\"\nto = \"b\"\n\
                 call = \"{call}\"\nuses = 1\nreason = \"r\"\n[exceptions.\"a\"]\n\"b\" = 1\n"
            ))
            .unwrap()
        };
        let base = table("[\"x\"]", "f");
        let head = table("[\"x\", \"y\"]", "g");
        let report = compare(&base, &head).report;
        for line in [
            "door added: h of a -> g of b, 1 uses",
            "door removed: h of a -> f of b, 1 uses",
            "family added: y",
        ] {
            assert!(report.contains(&line.to_string()), "{report:?}");
        }
        assert!(!report.iter().any(|l| l.contains("family removed")));
    }

    #[test]
    fn a_section_that_is_not_a_table_is_an_error_not_an_empty_one() {
        for text in [
            "exceptions = 3\n",
            "counts = [1]\n",
            "constant_reader = 3\n",
            "layers = \"all\"\n",
            "doors = \"a\"\n",
            "families = [1]\n",
        ] {
            assert!(Summary::parse(text).is_err(), "{text}");
        }
    }

    #[test]
    fn a_table_that_says_less_than_it_means_is_an_error_naming_the_key() {
        let cases = [
            ("exception = 1\n", "unknown section `exception`"),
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
                "[[doors]]\nfrom = \"a\"\nfunction = \"g\"\nto = \"b\"\ncall = \"f\"\nuses = 1\nreason = \"r\"\n",
                "from `a` to `b`, which has no row",
            ),
            (
                "[[doors]]\nfrom = \"a\"\nfunction = \"g\"\nto = \"b\"\ncall = \"f\"\nuses = 1\nreason = \"r\"\n\
                 [[doors]]\nfrom = \"a\"\nfunction = \"g\"\nto = \"b\"\ncall = \"f\"\nuses = 1\nreason = \"r\"\n",
                "`doors` names `g of a -> f of b` twice",
            ),
            (
                "[exceptions.\"a\"]\n\"b\" = 9223372036854775807\n\"c\" = 9223372036854775807\n\"d\" = 9223372036854775807\n",
                "add up to more than a count holds",
            ),
        ];
        for (text, wanted) in cases {
            let error = Summary::parse(text).expect_err(text).to_string();
            assert!(error.contains(wanted), "{text:?}: {error}");
        }
    }

    #[test]
    fn a_table_that_is_not_one_is_an_error() {
        assert!(Summary::parse("[counts]\nflow_writers = \"many\"\n").is_err());
        assert!(Summary::parse("[counts\n").is_err());
    }

    #[test]
    fn the_checked_in_table_reads() {
        let path = hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../hgl_analyser/layers.toml");
        let summary =
            Summary::parse(&fs::read_to_string(path).expect("layers.toml")).expect("a table");
        assert!(summary.rows > 0 && summary.uses >= summary.rows);
        assert!(summary.counts.contains_key("functions_over_150"));
    }
}
