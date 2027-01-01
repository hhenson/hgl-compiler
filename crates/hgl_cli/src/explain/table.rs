//! Reads the tables of the diagnostic catalogue.
//!
//! They are the tables of `errors-and-diagnostics.md` that have a column
//! of codes. Their columns are read by their headings, so a table may have
//! more or fewer of them, in any order. What a code is given for is said by
//! the heading of that column, "Execution code" or "Warning code" (ERR-16).
//! Under another heading a row with a source category is a source rejection,
//! and no other row is one: it is a warning where the section's heading or
//! the paragraph before the table says so, and otherwise an execution code.
//!
//! This is the one reader of those tables. `hgl_diagnostics`'s
//! `tests/catalogue.rs` compiles this file into itself to hold the
//! compiler's own list of codes to the pin.

use hgl_diagnostics::Category;

/// What a code of the catalogue is given for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The source is rejected.
    Rejection,
    /// A running program fails.
    Failure,
    /// The source is accepted, with a warning.
    Warning,
}

impl Kind {
    /// The kind that a heading or a sentence of the specification names.
    fn named(text: &str) -> Option<Kind> {
        let text = text.to_lowercase();
        if text.contains("execution") {
            Some(Kind::Failure)
        } else if text.contains("warning") {
            Some(Kind::Warning)
        } else {
            None
        }
    }

    /// The kind's name in the JSON record.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Rejection => "rejection",
            Kind::Failure => "failure",
            Kind::Warning => "warning",
        }
    }
}

/// A row of the catalogue as its table writes it.
pub struct Entry {
    /// The code, such as `type.mismatch`.
    pub code: String,
    /// What the code is given for.
    pub kind: Kind,
    /// Its category, where the table gives one.
    pub category: Option<String>,
    /// What the code says, where the table gives it.
    pub condition: Option<String>,
    /// Its status, where the table gives one.
    pub status: Option<String>,
    /// The text that cites the rules: the cell of the rules or, where the
    /// table has no column for them, of the condition.
    pub citing: Option<String>,
}

/// True for a line that opens or closes a fenced block.
pub fn is_fence(line: &str) -> bool {
    line.trim_start().starts_with("```")
}

/// Where a table of the catalogue has what, by its headings.
struct Columns {
    /// What the heading of the codes says they are given for.
    kind: Option<Kind>,
    code: usize,
    category: Option<usize>,
    condition: Option<usize>,
    status: Option<usize>,
    rule: Option<usize>,
}

impl Columns {
    /// Reads a table's first line, or gives `None` where it has no codes.
    fn read(line: &str) -> Option<Columns> {
        let names: Vec<String> = cells(line)?
            .iter()
            .map(|name| name.to_lowercase())
            .collect();
        let named = |is: &dyn Fn(&str) -> bool| names.iter().position(|name| is(name));
        let code = named(&|name| matches!(name, "code" | "execution code" | "warning code"))?;
        Some(Columns {
            kind: Kind::named(&names[code]),
            code,
            category: named(&|name| name == "category"),
            condition: named(&|name| name.contains("condition")),
            status: named(&|name| name == "status"),
            rule: named(&|name| matches!(name, "rule" | "rules")),
        })
    }
}

/// The cells of a table's line. A `\|` is a `|` of the cell's text.
fn cells(line: &str) -> Option<Vec<String>> {
    let line = line.trim().strip_prefix('|')?;
    let mut cells = vec![String::new()];
    let mut characters = line.chars().peekable();
    while let Some(character) = characters.next() {
        let cell = cells.last_mut().expect("there is always a cell");
        match character {
            '\\' if characters.next_if_eq(&'|').is_some() => cell.push('|'),
            '|' => cells.push(String::new()),
            _ => cell.push(character),
        }
    }
    // What follows the last `|` is no cell.
    if cells.last().is_some_and(|cell| cell.trim().is_empty()) {
        cells.pop();
    }
    Some(cells.iter().map(|cell| cell.trim().to_owned()).collect())
}

/// The rows of the catalogue's tables in `text`, in their order.
pub fn entries(text: &str) -> Vec<Entry> {
    let mut rows = Vec::new();
    // What stands before the line: its section's heading, and the last
    // paragraph since that heading or the last table or fenced block.
    let (mut heading, mut paragraph) = ("", String::new());
    let (mut ended, mut fenced) = (false, false);
    // The columns of the table that the line is in, with the kind of its rows
    // that have no source category: `None` outside a table, `Some(None)` in one
    // without codes.
    let mut table: Option<Option<(Columns, Kind)>> = None;
    for line in text.lines() {
        if fenced || !line.starts_with('|') {
            table = None;
            if is_fence(line) {
                fenced = !fenced;
                paragraph.clear();
            } else if fenced {
                // A `#` here is a comment of an example.
            } else if line.starts_with('#') {
                heading = line;
                paragraph.clear();
            } else if line.trim().is_empty() {
                ended = true;
            } else {
                if ended {
                    paragraph.clear();
                }
                ended = false;
                paragraph.push_str(line);
                paragraph.push(' ');
            }
            continue;
        }
        let Some(columns) = &table else {
            table = Some(Columns::read(line).map(|columns| {
                let kind = Kind::named(heading)
                    .or_else(|| Kind::named(&paragraph))
                    .unwrap_or(Kind::Failure);
                (columns, kind)
            }));
            paragraph.clear();
            continue;
        };
        let (Some((columns, without_source_category)), Some(cells)) = (columns, cells(line)) else {
            continue;
        };
        let cell = |at: Option<usize>| cells.get(at?).filter(|cell| !cell.is_empty()).cloned();
        // The line under the headings has no code in backquotes.
        let Some(code) = cell(Some(columns.code))
            .and_then(|code| Some(code.strip_prefix('`')?.strip_suffix('`')?.to_owned()))
        else {
            continue;
        };
        // A cell without a letter, such as a dash, marks that there is none.
        let category = cell(columns.category)
            .map(|name| name.trim_matches('`').to_owned())
            .filter(|name| name.contains(char::is_alphabetic));
        let of_source = category.as_deref().and_then(Category::from_name).is_some();
        let kind = columns.kind.unwrap_or(if of_source {
            Kind::Rejection
        } else {
            *without_source_category
        });
        let condition = cell(columns.condition);
        // Without a column for the rules the condition names them.
        let citing = if columns.rule.is_some() {
            cell(columns.rule)
        } else {
            condition.clone()
        };
        rows.push(Entry {
            code,
            kind,
            category,
            condition,
            status: cell(columns.status),
            citing,
        });
    }
    rows
}
