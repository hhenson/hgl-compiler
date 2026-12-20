//! Edits to the project's release requirements for add and update (LIB-12).
//! The TOML parser gives byte ranges, so the rest of the file stays verbatim.

use std::collections::BTreeMap;
use std::path::Path;

use toml::de::DeTable;

use crate::{Entries, Error, Manifest, Release, Requirement, lock};

/// Releases chosen by the caller for one edit of `hgl.toml` (LIB-12, LIB-13).
pub enum Edit {
    /// Add one entry to `[dependencies]`, leaving any test entry alone.
    Add {
        /// The name from the library's manifest (LIB-7).
        name: String,
        /// The given address, or none for std by name (LIB-14).
        git: Option<String>,
        /// The newest release this compiler can use.
        release: Release,
    },
    /// Raise the named releases in both tables, keeping higher minima and pins.
    Update(BTreeMap<String, Release>),
}

/// Applies an edit to the text of a project manifest and checks the result
/// before the caller writes it. No other key, comment or ordering changes.
pub fn edit_project(file: &Path, text: &str, edit: Edit) -> Result<String, Error> {
    let project = Manifest::parse_project(file, text)?.manifest;
    let document =
        DeTable::parse(text).map_err(|error| Error::new(file, None, error.to_string()))?;
    let mut out = text.to_owned();
    match edit {
        Edit::Add { name, git, release } => {
            if let Some(existing) = project.dependencies.get(&name) {
                let message = match existing {
                    Requirement::Release { .. } => {
                        format!("already exists, use `hgl update {name}` to raise a release")
                    }
                    Requirement::Path { .. } => "is already pinned by `path`".to_owned(),
                    Requirement::Rev { .. } => "is already pinned by `rev`".to_owned(),
                };
                return Err(Error::new(
                    file,
                    Some(&format!("dependencies.{name}")),
                    message,
                ));
            }
            let entries = Entries::from([(name, Requirement::Release { git, release })]);
            let mut line = String::new();
            lock::write_entries(&mut line, &entries);
            insert(&mut out, document.get_ref(), line.trim_end());
        }
        Edit::Update(releases) => {
            let mut changes = Vec::new();
            for (table, entries) in [
                ("dependencies", project.dependencies),
                ("test-dependencies", project.test_dependencies),
            ] {
                for (name, requirement) in entries {
                    let (Requirement::Release { git, release }, Some(new)) =
                        (requirement, releases.get(&name))
                    else {
                        continue;
                    };
                    if *new <= release {
                        continue;
                    }
                    let entry = &document.get_ref()[table].get_ref()[&name];
                    let value = if git.is_some() {
                        &entry.get_ref()["release"]
                    } else {
                        entry
                    };
                    changes.push((value.span(), new));
                }
            }
            // Work backwards so each range still refers to the original bytes.
            changes.sort_by_key(|(span, _)| span.start);
            for (span, release) in changes.into_iter().rev() {
                let quote = if text[span.clone()].starts_with('\'') {
                    "'"
                } else {
                    "\""
                };
                out.replace_range(span, &format!("{quote}{release}{quote}"));
            }
        }
    }
    Manifest::parse_project(file, &out)?;
    Ok(out)
}

/// Inserts a new entry at the start of the table, or creates the table.
/// A table introduced by a dotted key or subtable has only a key span.
fn insert(out: &mut String, document: &DeTable, line: &str) {
    let newline = if out.contains("\r\n") { "\r\n" } else { "\n" };
    let Some(table) = document.get("dependencies") else {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push_str(newline);
        }
        out.push_str(&format!("[dependencies]{newline}{line}{newline}"));
        return;
    };
    let span = table.span();
    match out.as_bytes()[span.start] {
        b'[' => {
            // Keep a comment on the header line beside the header.
            if let Some(end) = out[span.end..].find('\n') {
                out.insert_str(span.end + end + 1, &format!("{line}{newline}"));
            } else {
                out.push_str(&format!("{newline}{line}{newline}"));
            }
        }
        b'{' => {
            let comma = if table.get_ref().as_table().is_some_and(|t| t.is_empty()) {
                ""
            } else {
                ","
            };
            out.insert_str(span.start + 1, &format!(" {line}{comma}"));
        }
        _ => {
            // A dotted key belongs at the root, before any table headers.
            let start = out.len() - out.trim_start_matches('\u{feff}').len();
            out.insert_str(start, &format!("dependencies.{line}{newline}"));
        }
    }
}
