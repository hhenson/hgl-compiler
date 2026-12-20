//! The manifest (LIB-6, LIB-7; items 1 to 4).

use super::{commit, manifest, parse};
use crate::{Release, Requirement, Warning, find_manifest};

fn release(text: &str) -> Release {
    Release::parse(text).expect("a release")
}

/// The refusal of `text`, as a message with the file and key.
fn refused(text: &str) -> String {
    parse(text).expect_err("refused").to_string()
}

#[test]
fn the_manifest_has_source_tests_library_and_two_tables() {
    // LIB-6
    let m = manifest(
        r#"
source = ["src", "more"]
tests = ["tests"]

[library]
name = "pricing"
compiler = "2026.12.6"

[dependencies]
std = "2026.12.1"

[test-dependencies]
other = { path = "../other" }
"#,
    );
    assert_eq!(m.source.as_ref().map(Vec::len), Some(2));
    assert_eq!(m.tests.as_ref().map(Vec::len), Some(1));
    let library = m.library.expect("library");
    assert_eq!(library.name, "pricing");
    assert_eq!(library.compiler, Some(release("2026.12.6")));
    assert_eq!(m.dependencies.len(), 1);
    assert_eq!(m.test_dependencies.len(), 1);
}

#[test]
fn there_is_no_default_source() {
    // LIB-6
    let m = manifest("");
    assert_eq!(m.source, None);
    assert_eq!(m.tests, None);
}

#[test]
fn each_form_of_an_entry_is_read() {
    // LIB-7
    let m = manifest(&format!(
        r#"
[dependencies]
std = "2026.12.1"
a = {{ git = "https://example.org/a", release = "2026.11.2" }}
b = {{ git = "https://example.org/b", rev = "{}" }}
c = {{ path = "../c" }}
"#,
        commit('a')
    ));
    assert_eq!(
        m.dependencies["std"],
        Requirement::Release {
            git: None,
            release: release("2026.12.1")
        }
    );
    assert_eq!(
        m.dependencies["a"],
        Requirement::Release {
            git: Some("https://example.org/a".into()),
            release: release("2026.11.2")
        }
    );
    assert_eq!(
        m.dependencies["b"],
        Requirement::Rev {
            git: Some("https://example.org/b".into()),
            rev: commit('a')
        }
    );
    assert_eq!(
        m.dependencies["c"],
        Requirement::Path {
            path: "../c".into()
        }
    );
}

#[test]
fn std_may_be_given_an_address_or_a_path() {
    // LIB-14
    let m = manifest(
        r#"
[dependencies]
std = { release = "2026.12.1" }
"#,
    );
    assert!(matches!(
        m.dependencies["std"],
        Requirement::Release { git: None, .. }
    ));
    let m = manifest("[dependencies]\nstd = { path = \"../std\" }\n");
    assert!(matches!(m.dependencies["std"], Requirement::Path { .. }));
}

#[test]
fn a_file_that_is_not_toml_is_refused_naming_the_file() {
    // LIB-6
    let message = refused("source = [\n");
    assert!(
        message.starts_with("/p/hgl.toml: is not valid TOML"),
        "{message}"
    );
}

#[test]
fn a_release_that_is_not_three_numbers_is_refused_naming_the_key() {
    // LIB-8
    let message = refused("[dependencies]\nstd = \"2026.12\"\n");
    assert!(
        message.contains("/p/hgl.toml") && message.contains("`dependencies.std`"),
        "{message}"
    );
    let message = refused("[dependencies]\na = { git = \"https://e.org/a\", release = \"v1\" }\n");
    assert!(message.contains("`dependencies.a.release`"), "{message}");
    let message = refused("[library]\nname = \"a\"\ncompiler = \"2026.12\"\n");
    assert!(message.contains("`library.compiler`"), "{message}");
}

#[test]
fn an_entry_with_no_address_that_is_not_std_is_refused() {
    // LIB-4
    let message = refused("[dependencies]\npricing = \"2026.11.2\"\n");
    assert!(
        message.contains("`dependencies.pricing`") && message.contains("std"),
        "{message}"
    );
    let message = refused("[dependencies]\npricing = { release = \"2026.11.2\" }\n");
    assert!(message.contains("`dependencies.pricing`"), "{message}");
    let message = refused("[dependencies]\npricing = {}\n");
    assert!(message.contains("`dependencies.pricing`"), "{message}");
}

#[test]
fn an_entry_with_a_release_and_a_rev_is_refused() {
    // LIB-7
    let message = refused(&format!(
        "[dependencies]\na = {{ git = \"https://e.org/a\", release = \"2026.1.1\", rev = \"{}\" }}\n",
        commit('a')
    ));
    assert!(
        message.contains("`dependencies.a`") && message.contains("`release` and `rev`"),
        "{message}"
    );
}

#[test]
fn a_path_with_git_release_or_rev_is_refused() {
    // LIB-7
    for other in [
        "git = \"https://e.org/a\"".to_string(),
        "release = \"2026.1.1\"".to_string(),
        format!("rev = \"{}\"", commit('a')),
    ] {
        let message = refused(&format!(
            "[dependencies]\na = {{ path = \"../a\", {other} }}\n"
        ));
        assert!(
            message.contains("`dependencies.a`") && message.contains("`path`"),
            "{message}"
        );
    }
}

#[test]
fn source_and_tests_that_are_not_lists_of_strings_are_refused() {
    // LIB-6
    for text in [
        "source = \"src\"\n",
        "source = [1]\n",
        "tests = { a = 1 }\n",
        "tests = [\"a\", 2]\n",
    ] {
        let key = if text.starts_with("source") {
            "`source`"
        } else {
            "`tests`"
        };
        let message = refused(text);
        assert!(
            message.contains(key) && message.contains("list of strings"),
            "{message}"
        );
    }
}

#[test]
fn source_that_leaves_the_manifest_directory_is_refused() {
    // LIB-6
    for text in [
        "source = [\"/abs\"]\n",
        "source = [\"../x\"]\n",
        "tests = [\"a/../../x\"]\n",
    ] {
        assert!(parse(text).is_err(), "{text}");
    }
    assert!(parse("source = [\"a/../b\", \"./c\"]\n").is_ok());
}

#[test]
fn a_rev_is_a_whole_commit_and_an_address_does_not_begin_with_a_dash() {
    // LIB-7
    let message = refused("[dependencies]\na = { git = \"https://e.org/a\", rev = \"abc123\" }\n");
    assert!(message.contains("`dependencies.a.rev`"), "{message}");
    let message =
        refused("[dependencies]\na = { git = \"--upload-pack=x\", release = \"2026.1.1\" }\n");
    assert!(message.contains("`dependencies.a.git`"), "{message}");
}

#[test]
fn an_unknown_key_is_a_warning_that_names_it_and_is_ignored() {
    // LIB-6
    let parsed = parse(
        r#"
future = 1

[library]
name = "a"
extra = true

[dependencies]
b = { path = "../b" }
"#,
    )
    .expect("reads");
    let keys: Vec<&str> = parsed.warnings.iter().map(|w| w.key.as_str()).collect();
    assert_eq!(keys, ["future", "library.extra"]);
    let Warning { file, .. } = &parsed.warnings[0];
    assert_eq!(file.to_str(), Some("/p/hgl.toml"));
    assert_eq!(
        parsed.warnings[0].to_string(),
        "/p/hgl.toml: warning: unknown key `future` is ignored"
    );
}

#[test]
fn an_unknown_key_in_an_entry_is_used_with_a_warning() {
    // LIB-7
    let parsed =
        parse("[dependencies]\nlib = { path = \"../lib\", future = true }\n").expect("reads");
    assert_eq!(
        parsed.manifest.dependencies["lib"],
        Requirement::Path {
            path: "../lib".into()
        }
    );
    let keys: Vec<&str> = parsed.warnings.iter().map(|w| w.key.as_str()).collect();
    assert_eq!(keys, ["dependencies.lib.future"]);
}

#[test]
fn a_relative_path_is_taken_from_the_directory_of_its_manifest() {
    // LIB-7
    let m = manifest("[dependencies]\nlib = { path = \"../lib\" }\n");
    assert_eq!(m.directory().to_str(), Some("/p"));
    let wanted = m.dependencies["lib"].in_directory(m.directory());
    assert_eq!(
        wanted,
        Requirement::Path {
            path: "/p/../lib".into()
        }
    );
    // A non-path entry is as it was.
    let std = manifest("[dependencies]\nstd = \"2026.12.1\"\n");
    assert_eq!(
        std.dependencies["std"].in_directory(std.directory()),
        std.dependencies["std"]
    );
}

#[test]
fn the_two_tables_may_name_one_library_the_same_way() {
    // LIB-9
    let same = r#"
[dependencies]
a = { path = "../a" }
std = "2026.12.1"
[test-dependencies]
a = { path = "../a" }
std = { git = "https://github.com/hhenson/hgl_std", release = "2026.12.3" }
"#;
    // Two releases at one address, std's built-in address among them.
    assert!(parse(same).is_ok());
}

#[test]
fn the_two_tables_that_name_one_library_differently_are_refused_with_both_keys() {
    // LIB-9
    for (ordinary, test) in [
        ("{ path = \"../a\" }", "{ path = \"../b\" }"),
        (
            "{ git = \"https://e.org/a\", release = \"2026.1.1\" }",
            "{ path = \"../a\" }",
        ),
        (
            "{ git = \"https://e.org/a\", release = \"2026.1.1\" }",
            "{ git = \"https://e.org/other\", release = \"2026.1.1\" }",
        ),
    ] {
        let text = format!("[dependencies]\na = {ordinary}\n[test-dependencies]\na = {test}\n");
        let message = refused(&text);
        assert!(
            message.contains("/p/hgl.toml")
                && message.contains("`dependencies.a`")
                && message.contains("`test-dependencies.a`"),
            "{message}"
        );
    }
    let std =
        "[dependencies]\nstd = \"2026.12.1\"\n[test-dependencies]\nstd = { path = \"../std\" }\n";
    assert!(parse(std).is_err());
}

#[test]
fn the_upward_search_stops_at_the_first_file() {
    // LIB-12
    let dir = tempfile::tempdir().expect("temp dir");
    let top = dir.path();
    let middle = top.join("a");
    let deep = middle.join("b/c");
    std::fs::create_dir_all(&deep).expect("dirs");
    std::fs::write(top.join("hgl.toml"), "").expect("top");
    std::fs::write(middle.join("hgl.toml"), "").expect("middle");
    assert_eq!(find_manifest(&deep), Some(middle.join("hgl.toml")));
    assert_eq!(find_manifest(&middle), Some(middle.join("hgl.toml")));
    assert_eq!(find_manifest(top), Some(top.join("hgl.toml")));
    std::fs::remove_file(middle.join("hgl.toml")).expect("remove");
    assert_eq!(find_manifest(&deep), Some(top.join("hgl.toml")));
}

#[test]
fn a_manifest_is_read_from_a_file() {
    // LIB-2
    let dir = tempfile::tempdir().expect("temp dir");
    let file = dir.path().join("hgl.toml");
    std::fs::write(&file, "source = [\"src\"]\n").expect("write");
    let parsed = crate::Manifest::read(&file).expect("reads");
    assert_eq!(parsed.manifest.file, file);
    let missing = crate::Manifest::read(&dir.path().join("none.toml")).expect_err("missing");
    assert!(missing.message.contains("cannot be read"));
}
