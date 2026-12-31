//! Each rule of the design page, shown by a file before and after.
//!
//! `layout/<section>/before.hgl` is formatted and must give `after.hgl`
//! beside it. The examples of the page are cut from these files, which this
//! checks too: so the page shows what the formatter does.

mod support;

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use support::formatted_once;
use walkdir::WalkDir;

/// The headings of the page that have a pair, and its directory. "Tables" has
/// none until the formatter aligns them (#4658).
const SECTIONS: [(&str, &str); 9] = [
    ("What it does to a program", "program"),
    ("Spaces", "spaces"),
    ("Lists", "lists"),
    ("Signatures", "signatures"),
    ("Blocks", "blocks"),
    ("Operators", "operators"),
    ("Blank lines", "blank_lines"),
    ("Comments", "comments"),
    ("What is left as written", "as_written"),
];

fn crate_directory() -> PathBuf {
    hgl_test_paths::path!("CARGO_MANIFEST_DIR").to_path_buf()
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

#[test]
fn each_file_gets_the_layout_beside_it() {
    // `check-changed-fixtures` leaves the files here to this test, so it
    // must read each of them.
    let root = crate_directory().join("tests/layout");
    let files: BTreeSet<PathBuf> = WalkDir::new(&root)
        .into_iter()
        .map(|entry| entry.unwrap_or_else(|error| panic!("{error}")))
        .filter(|entry| !entry.file_type().is_dir())
        .map(|entry| entry.path().strip_prefix(&root).unwrap().to_path_buf())
        .collect();
    let read_here = SECTIONS.iter().flat_map(|(_, section)| {
        ["before.hgl", "after.hgl"].map(|name| Path::new(section).join(name))
    });
    assert_eq!(files, read_here.collect(), "a file that no test reads");

    for (_, section) in SECTIONS {
        let directory = root.join(section);
        let [before, after] = ["before.hgl", "after.hgl"].map(|name| read(&directory.join(name)));
        assert_eq!(formatted_once(section, &before), after, "{section}");
        assert_eq!(formatted_once(section, &after), after, "{section} again");
    }
}

/// The `hgl` examples of a page, each with the heading it stands under.
fn examples(page: &str) -> Vec<(String, String)> {
    let mut examples = Vec::new();
    let mut heading = String::new();
    let mut lines = page.lines();
    while let Some(line) = lines.next() {
        if line == "```hgl" {
            let example: Vec<&str> = lines.by_ref().take_while(|line| *line != "```").collect();
            examples.push((heading.clone(), example.join("\n")));
        } else if line.starts_with('#') {
            heading = line.trim_start_matches(['#', ' ']).to_string();
        }
    }
    examples
}

/// True where the lines of `part` follow one another in `file`, all indented
/// by the same number of spaces more.
fn is_cut_from(part: &str, file: &str) -> bool {
    let part: Vec<&str> = part.lines().collect();
    let file: Vec<&str> = file.lines().collect();
    file.windows(part.len()).any(|lines| {
        let more = lines[0].len().saturating_sub(part[0].len());
        let indent = " ".repeat(more);
        part.iter().zip(lines).all(|(short, line)| {
            if short.is_empty() {
                line.is_empty()
            } else {
                line.strip_prefix(&indent) == Some(short)
            }
        })
    })
}

#[test]
fn the_examples_of_the_page_are_cut_from_these_files() {
    let page = read(&crate_directory().join("../../docs/design/formatter.md"));
    for (heading, section) in SECTIONS {
        assert!(
            page.lines()
                .any(|line| line.trim_start_matches(['#', ' ']) == heading),
            "no section {heading:?} for {section}/"
        );
    }
    let mut checked = 0;
    for (heading, example) in examples(&page) {
        let Some((_, section)) = SECTIONS.iter().find(|(name, _)| *name == heading) else {
            assert_eq!(heading, "Tables", "a section without a pair");
            continue;
        };
        let directory = crate_directory().join("tests/layout").join(section);
        let files = ["before.hgl", "after.hgl"].map(|name| read(&directory.join(name)));
        assert!(
            files.iter().any(|file| is_cut_from(&example, file)),
            "under {heading:?} the page has what no file of {section}/ has:\n{example}"
        );
        checked += 1;
    }
    assert!(checked >= SECTIONS.len(), "{checked} examples");
}
