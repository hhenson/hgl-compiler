//! The manifest (LIB-6, LIB-7; items 1 to 4).

use super::{commit, manifest, parse};
use crate::{Manifest, Release, Requirement, Warning, find_manifest};
use std::path::Path;

fn release(text: &str) -> Release {
    Release::parse(text).expect("a release")
}

/// The refusal of the project's manifest `text`.
fn refused_project(text: &str) -> String {
    Manifest::parse_project(Path::new("/p/hgl.toml"), text)
        .expect_err("refused")
        .to_string()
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
fn the_width_of_the_layout_is_read() {
    assert_eq!(manifest("[format]\nwidth = 40\n").format.width, Some(40));
    assert_eq!(manifest("[format]\nwidth = 400\n").format.width, Some(400));
    assert_eq!(manifest("[format]\n").format.width, None);
    assert_eq!(manifest("").format.width, None);

    // A later compiler may have more settings (LIB-6).
    let parsed = parse("[format]\nindent = 2\nwidth = 80\n").expect("reads");
    assert_eq!(parsed.manifest.format.width, Some(80));
    assert_eq!(parsed.warnings.len(), 1);
    assert_eq!(parsed.warnings[0].key, "format.indent");
}

#[test]
fn a_wrong_width_is_refused_naming_the_key() {
    for value in ["39", "401", "-80", "65616", "80.0", "\"80\"", "true"] {
        assert_eq!(
            refused(&format!("[format]\nwidth = {value}\n")),
            "/p/hgl.toml: `format.width`: must be a whole number from 40 to 400"
        );
    }
    assert_eq!(
        refused("format = 80\n"),
        "/p/hgl.toml: `format`: must be a table"
    );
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
            git: "https://example.org/b".into(),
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
fn only_a_bare_release_string_leaves_out_the_address() {
    // LIB-7: of the four forms, only `NAME = "RELEASE"` has no `git`.
    for text in [
        "[dependencies]\nstd = { release = \"2026.12.1\" }\n".to_string(),
        format!("[dependencies]\nstd = {{ rev = \"{}\" }}\n", commit('a')),
        "[dependencies]\nstd = {}\n".to_string(),
    ] {
        let message = refused(&text);
        assert!(
            message.contains("`dependencies.std`") && message.contains("address"),
            "{message}"
        );
    }
    // With an address or a path, std is as any library (LIB-14).
    let m = manifest(
        "[dependencies]\nstd = { git = \"https://e.org/std\", release = \"2026.12.1\" }\n",
    );
    assert!(matches!(
        m.dependencies["std"],
        Requirement::Release { git: Some(_), .. }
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
fn a_literal_dot_in_a_warning_is_distinct_from_a_table_separator() {
    // LIB-6: the root key "library.name" is ignored, the nested name is used.
    let file = Path::new("/p/hgl.toml");
    let parsed = Manifest::parse_project(
        file,
        r#"
"library.name" = "ignored"
"library.extra" = 1
[library]
name = "pricing"
extra = 2
[dependencies]
"a.b" = { path = "../lib", "x.y" = true }
"#,
    )
    .expect("reads");
    assert_eq!(parsed.manifest.library.unwrap().name, "pricing");
    let keys: Vec<_> = parsed
        .warnings
        .iter()
        .map(|warning| {
            assert_eq!(warning.file, file);
            warning.key.as_str()
        })
        .collect();
    assert_eq!(
        keys,
        [
            r#"dependencies."a.b"."x.y""#,
            "library.extra",
            r#""library.extra""#,
            r#""library.name""#,
        ]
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
    assert!(Manifest::parse_project(Path::new("/p/hgl.toml"), same).is_ok());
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
        let message = refused_project(&text);
        assert!(
            message.contains("/p/hgl.toml")
                && message.contains("`dependencies.a`")
                && message.contains("`test-dependencies.a`"),
            "{message}"
        );
    }
    let std =
        "[dependencies]\nstd = \"2026.12.1\"\n[test-dependencies]\nstd = { path = \"../std\" }\n";
    assert!(Manifest::parse_project(Path::new("/p/hgl.toml"), std).is_err());
}

/// A temporary directory, as its real path (a link in it is not followed twice).
fn real_temp() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().expect("temp dir");
    let real = std::fs::canonicalize(dir.path()).expect("real path");
    (dir, real)
}

#[test]
fn the_upward_search_stops_at_the_first_file() {
    // LIB-12
    let (_keep, top) = real_temp();
    let middle = top.join("a");
    let deep = middle.join("b/c");
    std::fs::create_dir_all(&deep).expect("dirs");
    std::fs::write(top.join("hgl.toml"), "").expect("top");
    std::fs::write(middle.join("hgl.toml"), "").expect("middle");
    let found = |start: &Path| find_manifest(start).expect("resolves");
    assert_eq!(found(&deep), Some(middle.join("hgl.toml")));
    assert_eq!(found(&middle), Some(middle.join("hgl.toml")));
    assert_eq!(found(&top), Some(top.join("hgl.toml")));
    std::fs::remove_file(middle.join("hgl.toml")).expect("remove");
    assert_eq!(found(&deep), Some(top.join("hgl.toml")));
    assert!(find_manifest(&top.join("missing")).is_err());
}

#[test]
fn the_search_from_a_relative_start_reaches_the_directories_above_the_working_one() {
    // LIB-12: `.` and `sub` are taken from the working directory first.
    let (_keep, top) = real_temp();
    let working = top.join("sub/work");
    std::fs::create_dir_all(working.join("deeper")).expect("dirs");
    std::fs::write(top.join("hgl.toml"), "").expect("top");
    let wanted = Some(top.join("hgl.toml"));
    let from = |start: &str| {
        crate::manifest::find_manifest_from(Path::new(start), &working).expect("resolves")
    };
    assert_eq!(from("."), wanted);
    assert_eq!(from(""), wanted);
    assert_eq!(from(".."), wanted);
    assert_eq!(from("deeper"), wanted);
    // A manifest in the working directory is found first.
    std::fs::write(working.join("hgl.toml"), "").expect("work");
    assert_eq!(from("."), Some(working.join("hgl.toml")));
    assert_eq!(from(".."), wanted);
    // An absolute start is as it is.
    assert_eq!(
        crate::manifest::find_manifest_from(&top, &working).expect("resolves"),
        wanted
    );
}

#[cfg(unix)]
#[test]
fn a_manifest_link_with_a_missing_target_stops_the_search() {
    // LIB-12: the link exists even when its target does not.
    let (_keep, top) = real_temp();
    let inner = top.join("inner");
    let link = inner.join("hgl.toml");
    std::fs::create_dir(&inner).unwrap();
    std::fs::write(top.join("hgl.toml"), "").unwrap();
    std::os::unix::fs::symlink("project.toml", &link).unwrap();

    let error = find_manifest(&inner).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
    assert!(error.to_string().contains(&link.display().to_string()));

    std::fs::write(inner.join("project.toml"), "").unwrap();
    assert_eq!(find_manifest(&inner).unwrap(), Some(link));
}

#[cfg(unix)]
#[test]
fn the_search_through_a_link_goes_up_from_the_real_directory() {
    // LIB-12: `work/link` is `project/sub`; `link/..` is `project`, not `work`.
    let (_keep, top) = real_temp();
    let project = top.join("project");
    let work = top.join("work");
    std::fs::create_dir_all(project.join("sub")).expect("dirs");
    std::fs::create_dir_all(&work).expect("work");
    std::fs::write(project.join("hgl.toml"), "").expect("project");
    std::fs::write(work.join("hgl.toml"), "").expect("work manifest");
    std::os::unix::fs::symlink(project.join("sub"), work.join("link")).expect("link");
    let from = |start: &str| {
        crate::manifest::find_manifest_from(Path::new(start), &work).expect("resolves")
    };
    assert_eq!(from("link/.."), Some(project.join("hgl.toml")));
    assert_eq!(from("link"), Some(project.join("hgl.toml")));
    assert_eq!(from("."), Some(work.join("hgl.toml")));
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

#[test]
fn a_rev_in_either_case_is_one_commit_held_in_lower_case() {
    // LIB-7, LIB-9
    let upper = "ABCDEFabcdef0123456789ABCDEFabcdef012345";
    let m = manifest(&format!(
        "[dependencies]\na = {{ git = \"https://e.org/a\", rev = \"{upper}\" }}\n"
    ));
    assert_eq!(
        m.dependencies["a"],
        Requirement::Rev {
            git: "https://e.org/a".into(),
            rev: upper.to_ascii_lowercase()
        }
    );
    // A 64-digit id is whole too; 39 or 41 digits are not.
    assert!(
        parse(&format!(
            "[dependencies]\na = {{ git = \"g\", rev = \"{}\" }}\n",
            "a".repeat(64)
        ))
        .is_ok()
    );
    for n in [39, 41, 63] {
        let text = format!(
            "[dependencies]\na = {{ git = \"g\", rev = \"{}\" }}\n",
            "a".repeat(n)
        );
        assert!(refused(&text).contains("`dependencies.a.rev`"));
    }
    let message = refused(
        "[dependencies]\na = { git = \"g\", rev = \"gggggggggggggggggggggggggggggggggggggggg\" }\n",
    );
    assert!(message.contains("`dependencies.a.rev`"), "{message}");
}

#[test]
fn the_tables_compare_revs_as_commits() {
    // LIB-9
    let both = |ordinary: &str, test: &str| {
        format!("[dependencies]\na = {ordinary}\n[test-dependencies]\na = {test}\n")
    };
    let rev = |address: &str, id: &str| format!("{{ git = \"{address}\", rev = \"{id}\" }}");
    let release = |address: &str| format!("{{ git = \"{address}\", release = \"2026.1.1\" }}");
    let project = |text: &str| Manifest::parse_project(Path::new("/p/hgl.toml"), text);
    let lower = commit('a');
    let mixed = commit('A');
    // Equal revisions, also in mixed case: taken.
    assert!(project(&both(&rev("g", &lower), &rev("g", &lower))).is_ok());
    assert!(project(&both(&rev("g", &lower), &rev("g", &mixed))).is_ok());
    // Different commits, one commit at two addresses, a release and a rev: refused with both keys.
    for (ordinary, test) in [
        (rev("g", &lower), rev("g", &commit('b'))),
        (rev("g", &lower), rev("h", &lower)),
        (release("g"), rev("g", &lower)),
        (rev("g", &lower), release("g")),
    ] {
        let message = refused_project(&both(&ordinary, &test));
        assert!(
            message.contains("`dependencies.a`") && message.contains("`test-dependencies.a`"),
            "{message}"
        );
    }
}

#[test]
fn a_librarys_tables_are_not_compared_when_it_is_read_as_a_library() {
    // LIB-9: the same text is refused as the project's and read as a library's.
    let text = "[library]\nname = \"a\"\n[dependencies]\nx = { path = \"../x\" }\n[test-dependencies]\nx = { path = \"../y\" }\n";
    assert!(parse(text).is_ok());
    let message = refused_project(text);
    assert!(
        message.contains("`dependencies.x`") && message.contains("`test-dependencies.x`"),
        "{message}"
    );
    // The check is also the one function, for a manifest already read.
    assert!(
        parse(text)
            .unwrap()
            .manifest
            .check_project_tables()
            .is_err()
    );
}

#[test]
fn warnings_come_in_key_order() {
    // The table is sorted: `a` is named before `z`, though `z` is first in the file.
    let parsed = parse("z = 1\na = 2\n").expect("reads");
    let keys: Vec<&str> = parsed.warnings.iter().map(|w| w.key.as_str()).collect();
    assert_eq!(keys, ["a", "z"]);
}

#[test]
fn a_librarys_name_is_an_identifier() {
    // LIB-16, LEX-1: its modules begin with it, the project's own too.
    for good in ["rates_2", "_rates", "native"] {
        assert!(super::parse(&format!("[library]\nname = \"{good}\"\n")).is_ok());
    }
    for bad in ["2rates", "my-rates", "a.b", "_", "fn", "i64"] {
        let text = format!("[library]\nname = \"{bad}\"\n");
        for message in [refused(&text), refused_project(&text)] {
            assert!(
                message.contains("`library.name`") && message.contains(&format!("`{bad}`")),
                "{message}"
            );
        }
    }
}

#[cfg(unix)]
#[test]
fn the_two_tables_may_name_one_directory_by_two_paths() {
    // LIB-9: as two libraries may.
    let (_held, dir) = real_temp();
    std::fs::create_dir(dir.join("a")).unwrap();
    std::os::unix::fs::symlink("a", dir.join("link")).unwrap();
    let read = |other: &str| {
        let text = format!(
            "[dependencies]\na = {{ path = \"a\" }}\n\
             [test-dependencies]\na = {{ path = \"{other}\" }}\n"
        );
        Manifest::parse_project(&dir.join("hgl.toml"), &text)
    };
    assert!(read("link").is_ok());
    assert!(read("elsewhere").is_err());
}
