//! Manifest edits used by add and update (LIB-7, LIB-12).

use std::path::Path;

use crate::{Edit, Manifest, Release, edit_project};

fn add(text: &str) -> Result<String, crate::Error> {
    edit_project(
        Path::new("hgl.toml"),
        text,
        Edit::Add {
            name: "std".to_owned(),
            git: None,
            release: Release::parse("2026.11.3").unwrap(),
        },
    )
}

/// LIB-12: add to the existing table however TOML spells it. A comment
/// that looks like a header or a key is never an insertion point.
#[test]
fn add_preserves_comments_and_table_order() {
    for text in [
        "# [dependencies]\nsource = ['src']",
        "[dependencies] # header",
        "[ 'dependencies' ] # header\r\nx = {path = '.'}\r\n[future]\r\n",
        "dependencies = { x = { path = '.' } } # inline\n",
        "dependencies = {}",
        "dependencies.x.path = '.'\n",
        "[dependencies.x]\npath = '.'\n",
        "[dependencies.x]\npath = '.'\n[dependencies]\n",
    ] {
        let edited = add(text).unwrap();
        let parsed = Manifest::parse_project(Path::new("hgl.toml"), &edited).unwrap();
        assert!(parsed.manifest.dependencies.contains_key("std"), "{edited}");
        assert_eq!(
            parsed.manifest.dependencies.contains_key("x"),
            text.contains("path")
        );
        assert!(edited.split("std = \"2026.11.3\"").count() == 2, "{edited}");
        assert!(add(&edited).is_err());
    }
    assert_eq!(
        add("[dependencies] # header\r\n# next\r\nx={path='.'}\r\n").unwrap(),
        "[dependencies] # header\r\nstd = \"2026.11.3\"\r\n# next\r\nx={path='.'}\r\n"
    );
}

/// LIB-7, LIB-12: only an existing release can be raised by update.
#[test]
fn duplicate_add_identifies_pins_without_suggesting_update() {
    for (kind, entry) in [
        ("path", "{ path = '../std' }"),
        (
            "rev",
            "{ git = '../std', rev = 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' }",
        ),
    ] {
        let error = add(&format!("[dependencies]\nstd = {entry}\n")).unwrap_err();
        assert!(error.message.contains(&format!("`{kind}`")));
        assert!(!error.message.contains("hgl update"));
    }
    let error = add("[dependencies]\nstd = '2026.1.1'\n").unwrap_err();
    assert!(error.message.contains("hgl update std"));
}

/// LIB-12: change just the selected strings, even where several are the
/// same, where their lengths change, and where the entry has unknown keys.
#[test]
fn update_raises_only_release_values_in_both_tables() {
    let text = "# std = '2026.1.9'\n[dependencies]\nstd = '2026.1.9' # keep\n\
        other = {release=\"2026.1.9\", git='2026.1.9', future=true}\n\
        local = {path='.'}\n[test-dependencies]\nstd = '2026.1.12'\n\
        [test-dependencies.other]\ngit='2026.1.9'\nrelease = '2026.1.1'\n";
    let release = Release::parse("2026.1.10").unwrap();
    let edited = edit_project(
        Path::new("hgl.toml"),
        text,
        Edit::Update(
            ["std", "other", "local"]
                .map(|name| (name.to_owned(), release))
                .into(),
        ),
    )
    .unwrap();
    assert_eq!(
        edited,
        text.replace("'2026.1.9' # keep", "'2026.1.10' # keep")
            .replace("\"2026.1.9\"", "\"2026.1.10\"")
            .replace("'2026.1.1'", "'2026.1.10'")
    );
}
