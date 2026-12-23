//! The checked table, `crates/hgl_analyser/layers.toml`, and the comparison of what the
//! walk found against it (hgl-compiler#1957).
//!
//! The table holds, in order: the families (a file with its private children makes
//! one unit), the doors (the upward calls that stay, each with its reason), the counts
//! held, each unit's layer, and the exceptions: each dependency of a unit on a unit in a higher
//! layer, with its number of uses. The guard fails where the table is not exactly
//! what the walk found, so a fall must be written down.

use std::collections::BTreeMap;
use std::fmt;

use super::measure::{COUNTS, Measured};
use super::model::Crate;
use super::walk::Facts;

/// The layers, numbered from the ground up; see `docs/architecture/analyser-layers.md`.
pub(crate) const LAYERS: u32 = 17;

/// A door: one call to a higher layer that a recursion of the language needs, so no
/// move can remove it. Its uses keep their row; `largest_cycle_without_doors` leaves
/// them out.
#[derive(Debug, Default, Clone, PartialEq)]
pub(crate) struct Door {
    /// The unit that calls.
    pub(crate) from: String,
    /// The unit that defines what is called.
    pub(crate) to: String,
    /// What is called: `Type::method`, or `function`.
    pub(crate) call: String,
    /// Why the call must go up.
    pub(crate) reason: String,
}

impl fmt::Display for Door {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "`{}` -> `{}` in `{}`", self.from, self.call, self.to)
    }
}

/// The table, as written.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Table {
    pub(crate) families: Vec<String>,
    pub(crate) doors: Vec<Door>,
    pub(crate) counts: BTreeMap<String, u64>,
    pub(crate) layers: BTreeMap<String, u32>,
    /// `from` unit, then `to` unit, then uses.
    pub(crate) exceptions: BTreeMap<String, BTreeMap<String, u64>>,
}

/// A list of strings, none twice.
fn strings(v: &toml::Value, what: &str) -> Result<Vec<String>, String> {
    let array = v.as_array().ok_or(format!("`{what}` is not a list"))?;
    let list: Vec<String> = array
        .iter()
        .map(|s| {
            s.as_str()
                .map(str::to_string)
                .ok_or(format!("`{what}` holds a non-string"))
        })
        .collect::<Result<_, _>>()?;
    for (i, name) in list.iter().enumerate() {
        if list[..i].contains(name) {
            return Err(format!("`{what}` names `{name}` twice"));
        }
    }
    Ok(list)
}

/// A table of counts.
fn numbers(v: &toml::Value, what: &str) -> Result<BTreeMap<String, u64>, String> {
    let table = v.as_table().ok_or(format!("`{what}` is not a table"))?;
    table
        .iter()
        .map(|(k, n)| {
            let n = n.as_integer().and_then(|n| u64::try_from(n).ok());
            n.map(|n| (k.clone(), n))
                .ok_or(format!("`{what}.{k}` is not a count"))
        })
        .collect()
}

impl Table {
    /// Reads the table's text. A key it does not know, a layer outside 1 to
    /// [`LAYERS`], a name listed twice, a row with no uses and a `from` with no row
    /// are errors, each naming the key.
    pub(crate) fn parse(text: &str) -> Result<Table, String> {
        let root: toml::Table = text.parse().map_err(|e| format!("layers.toml: {e}"))?;
        let mut table = Table::default();
        for (key, value) in &root {
            let parsed = match key.as_str() {
                "families" => strings(value, key).map(|v| table.families = v),
                "doors" => doors(value).map(|v| table.doors = v),
                "counts" => numbers(value, key).map(|v| table.counts = v),
                "layers" => numbers(value, key).and_then(|layers| {
                    for (unit, n) in layers {
                        match u32::try_from(n) {
                            Ok(n) if (1..=LAYERS).contains(&n) => table.layers.insert(unit, n),
                            _ => {
                                return Err(format!(
                                    "`layers.{unit}` is {n}: a layer is 1 to {LAYERS}"
                                ));
                            }
                        };
                    }
                    Ok(())
                }),
                "exceptions" => exceptions(value).map(|v| table.exceptions = v),
                other => Err(format!("unknown section `{other}`")),
            };
            parsed.map_err(|e| format!("layers.toml: {e}"))?;
        }
        Ok(table)
    }

    /// Each exception: from, to, uses.
    fn rows(&self) -> impl Iterator<Item = (&str, &str, u64)> {
        self.exceptions.iter().flat_map(|(from, tos)| {
            tos.iter()
                .map(move |(to, n)| (from.as_str(), to.as_str(), *n))
        })
    }
}

/// The doors: each a table of the four strings of a [`Door`], none empty, and no call
/// of a unit twice.
fn doors(value: &toml::Value) -> Result<Vec<Door>, String> {
    let array = value.as_array().ok_or("`doors` is not a list")?;
    let mut out: Vec<Door> = Vec::new();
    for item in array {
        let item = item.as_table().ok_or("`doors` holds a non-table")?;
        let mut door = Door::default();
        for (key, text) in item {
            let field = match key.as_str() {
                "from" => &mut door.from,
                "to" => &mut door.to,
                "call" => &mut door.call,
                "reason" => &mut door.reason,
                other => return Err(format!("`doors` has an unknown key `{other}`")),
            };
            *field = text
                .as_str()
                .ok_or(format!("`doors.{key}` is not a string"))?
                .trim()
                .to_string();
        }
        for (key, text) in [
            ("from", &door.from),
            ("to", &door.to),
            ("call", &door.call),
            ("reason", &door.reason),
        ] {
            if text.is_empty() {
                return Err(format!("`doors`: {door} has no `{key}`"));
            }
        }
        if out
            .iter()
            .any(|d| d.from == door.from && d.to == door.to && d.call == door.call)
        {
            return Err(format!("`doors` names {door} twice"));
        }
        out.push(door);
    }
    Ok(out)
}

/// The rows: each `from` holds at least one `to`, each with at least one use.
fn exceptions(value: &toml::Value) -> Result<BTreeMap<String, BTreeMap<String, u64>>, String> {
    let rows = value.as_table().ok_or("`exceptions` is not a table")?;
    let mut out = BTreeMap::new();
    for (from, tos) in rows {
        let name = format!("exceptions.{from}");
        let tos = numbers(tos, &name)?;
        if tos.is_empty() {
            return Err(format!("`{name}` has no row: remove it"));
        }
        if let Some((to, _)) = tos.iter().find(|(_, n)| **n == 0) {
            return Err(format!("`{name}.{to}` has no uses: remove the row"));
        }
        out.insert(from.clone(), tos);
    }
    Ok(out)
}

/// What the walk found, in the table's own terms.
#[derive(Debug, Default)]
pub(crate) struct Found {
    /// Each dependency against the order, with its uses.
    pub(crate) exceptions: BTreeMap<(String, String), u64>,
    /// The counts measured, by name.
    pub(crate) counts: BTreeMap<&'static str, u64>,
    /// Problems the measuring found.
    pub(crate) problems: Vec<String>,
}

/// The dependencies against the order: a unit using a unit in a higher layer, a door's
/// calls among them. A unit with no layer is left out; it is reported on its own.
pub(crate) fn found(krate: &Crate, facts: &Facts, table: &Table, measured: &Measured) -> Found {
    let mut out = Found {
        counts: measured.counts.clone(),
        problems: measured.problems.clone(),
        ..Found::default()
    };
    for (&(from, to), &n) in &facts.uses {
        let (from, to) = (&krate.units[from], &krate.units[to]);
        let (Some(a), Some(b)) = (table.layers.get(from), table.layers.get(to)) else {
            continue;
        };
        if a < b {
            out.exceptions.insert((from.clone(), to.clone()), n);
        }
    }
    out
}

/// Every way the table and the source disagree, each saying what to write.
pub(crate) fn check(krate: &Crate, table: &Table, found: &Found) -> Vec<String> {
    let mut problems = found.problems.clone();
    for file in &krate.orphans {
        problems.push(format!(
            "{file}: no unit: no `mod` declaration reaches the file"
        ));
    }
    let units: Vec<&String> = krate.units.iter().collect();
    for family in &table.families {
        if !units.contains(&family) {
            problems.push(format!("families: `{family}` is no file that is a unit"));
        }
    }
    for door in &table.doors {
        for unit in [&door.from, &door.to] {
            if !units.contains(&unit) {
                problems.push(format!("doors: {door}: `{unit}` is no unit"));
            }
        }
        if table.layers.get(&door.from) >= table.layers.get(&door.to) {
            problems.push(format!(
                "doors: {door} does not go to a higher layer: remove the door"
            ));
        }
    }
    for unit in &units {
        if !table.layers.contains_key(*unit) {
            problems.push(format!(
                "unit `{unit}` has no layer: add `\"{unit}\" = N` under [layers]"
            ));
        }
    }
    for (unit, layer) in &table.layers {
        if !units.contains(&unit) {
            problems.push(format!("layers: `{unit}` is no unit: remove it"));
        }
        if !(1..=LAYERS).contains(layer) {
            problems.push(format!(
                "layers: `{unit}` is in layer {layer}; the layers are 1 to {LAYERS}"
            ));
        }
    }
    problems.extend(compare_rows(table, found));
    for name in COUNTS {
        let written = table.counts.get(*name);
        let measured = found.counts.get(name).copied().unwrap_or(0);
        match written {
            Some(&w) if w == measured => {}
            Some(&w) => problems.push(format!(
                "counts: `{name}` is {measured}, the table says {w}: write {measured}"
            )),
            None => problems.push(format!("counts: `{name}` is missing: write {measured}")),
        }
    }
    for key in table.counts.keys() {
        if !COUNTS.contains(&key.as_str()) {
            problems.push(format!(
                "counts: `{key}` is no count the guard makes: remove it"
            ));
        }
    }
    problems
}

/// The rows against the dependencies found: none missing, none to spare, each exact.
fn compare_rows(table: &Table, found: &Found) -> Vec<String> {
    let mut problems = Vec::new();
    for ((from, to), &n) in &found.exceptions {
        match table.exceptions.get(from).and_then(|r| r.get(to)) {
            None => problems.push(format!(
                "`{from}` uses `{to}`, in a higher layer, {n} times, and has no row: \
                 lower the dependency, or write `\"{to}\" = {n}` under [exceptions.\"{from}\"]"
            )),
            Some(&w) if w != n => problems.push(format!(
                "`{from}` -> `{to}`: {n} uses found, the row says {w}: write {n}"
            )),
            Some(_) => {}
        }
    }
    for (from, to, n) in table.rows() {
        if !found
            .exceptions
            .contains_key(&(from.to_string(), to.to_string()))
        {
            problems.push(format!(
                "`{from}` -> `{to}`: the row says {n} uses; none is against the order: remove the row"
            ));
        }
    }
    problems
}

/// The `[counts]` and `[exceptions]` sections for what was found, to paste into the table.
pub(crate) fn render(found: &Found) -> String {
    let mut text = String::from("[counts]\n");
    for (name, n) in &found.counts {
        text.push_str(&format!("{name} = {n}\n"));
    }
    let mut last = "";
    for ((from, to), n) in &found.exceptions {
        if from != last {
            text.push_str(&format!("\n[exceptions.\"{from}\"]\n"));
            last = from;
        }
        text.push_str(&format!("\"{to}\" = {n}\n"));
    }
    text
}
