//! Keep the CI file-length gate anchored on the workspace crates and edge cases.

use std::fs;
use std::path::{Path, PathBuf};

use super::*;

/// The limits the gate enforces by default.
const WORKSPACE_LIMITS: Limits = Limits {
    source: MAX_SOURCE_LINES,
    test: MAX_TEST_LINES,
};

#[test]
fn workspace_crates_fit_within_limit() -> Result<()> {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("crates");
    let report = scan(&crates, WORKSPACE_LIMITS)?;
    assert!(report.checked > 0);
    // One scan reports every failure: a file over its limit, and a limit that sits too
    // far above its worst file (each holds itself down: a change that shortens the
    // longest file lowers it).
    let mut failures: Vec<String> = report
        .violations
        .iter()
        .map(|violation| format!("{violation:?}"))
        .collect();
    failures.extend(report.loose_limits(WORKSPACE_LIMITS));
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    Ok(())
}

#[test]
fn file_at_limit_passes_and_over_limit_fails() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    let root = scratch.path();
    // A workspace root pins the classification to the scratch tree.
    make_workspace(root)?;
    fs::create_dir_all(root.join("pkg/src"))?;
    fs::write(root.join("pkg/src/at_limit.rs"), "line\n".repeat(5))?;
    fs::write(root.join("pkg/src/over_limit.rs"), "line\n".repeat(6))?;
    // Non-Rust files (such as vendored JS or fixtures) are ignored.
    fs::write(root.join("pkg/src/ignored.js"), "line\n".repeat(100))?;

    let limits = Limits { source: 5, test: 5 };
    let report = scan(root, limits)?;
    assert_eq!(report.checked, 2);
    assert_eq!(report.max_source, 6);
    assert_eq!(
        report.violations,
        vec![Violation {
            path: PathBuf::from("pkg/src/over_limit.rs"),
            kind: Kind::Source,
            lines: 6,
        }]
    );
    assert!(!check(root, limits)?);
    assert!(check(root, Limits { source: 6, test: 5 })?);
    Ok(())
}

#[test]
fn test_files_have_their_own_limit() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    let root = scratch.path();
    // A workspace root pins the classification to the scratch tree.
    make_workspace(root)?;
    fs::create_dir_all(root.join("pkg/tests/nested"))?;
    fs::create_dir_all(root.join("pkg/src/emit"))?;
    fs::write(root.join("pkg/tests/long.rs"), "line\n".repeat(8))?;
    fs::write(root.join("pkg/tests/nested/deep.rs"), "line\n".repeat(9))?;
    // A file named `tests.rs` is source: only a directory makes a file a test file.
    fs::write(root.join("pkg/src/emit/tests.rs"), "line\n".repeat(5))?;
    fs::write(root.join("pkg/src/lib.rs"), "line\n".repeat(4))?;

    let report = scan(root, Limits { source: 4, test: 8 })?;
    assert_eq!((report.max_source, report.max_test), (5, 9));
    assert_eq!(
        report.violations,
        vec![
            Violation {
                path: PathBuf::from("pkg/tests/nested/deep.rs"),
                kind: Kind::Test,
                lines: 9,
            },
            Violation {
                path: PathBuf::from("pkg/src/emit/tests.rs"),
                kind: Kind::Source,
                lines: 5,
            },
        ]
    );
    Ok(())
}

/// Write a `Cargo.toml` with a `[workspace]` table in `dir`, making it a workspace root.
fn make_workspace(dir: &Path) -> Result<()> {
    fs::create_dir_all(dir)?;
    fs::write(dir.join("Cargo.toml"), "[workspace]\nmembers = []\n")?;
    Ok(())
}

#[test]
fn a_scan_root_inside_a_tests_directory_still_classifies_its_files_as_tests() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    make_workspace(scratch.path())?;
    let root = scratch.path().join("crates/hgl_cli/tests");
    fs::create_dir_all(&root)?;
    fs::write(root.join("hgraph.rs"), "line\n".repeat(8))?;

    let report = scan(
        &root,
        Limits {
            source: 100,
            test: 5,
        },
    )?;
    assert_eq!(
        report.violations,
        vec![Violation {
            path: PathBuf::from("hgraph.rs"),
            kind: Kind::Test,
            lines: 8,
        }]
    );
    Ok(())
}

#[test]
fn narrowing_the_scan_root_keeps_the_same_classification() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    make_workspace(scratch.path())?;
    // A `crates` directory nested under a `tests` directory: the last `crates`
    // component must not hide the enclosing `tests`.
    let fixture = scratch.path().join("crates/hgl_cli/tests/crates/fixture");
    fs::create_dir_all(&fixture)?;
    fs::write(fixture.join("probe.rs"), "line\n".repeat(8))?;
    let limits = Limits {
        source: 5,
        test: 100,
    };

    assert!(
        scan(&scratch.path().join("crates"), limits)?
            .violations
            .is_empty()
    );
    assert!(scan(&fixture, limits)?.violations.is_empty());
    Ok(())
}

#[test]
fn a_fixture_with_its_own_workspace_keeps_the_enclosing_classification() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    make_workspace(scratch.path())?;
    let fixture = scratch.path().join("crates/hgl_cli/tests/fixture");
    make_workspace(&fixture)?;
    fs::create_dir_all(fixture.join("src"))?;
    fs::write(fixture.join("src/lib.rs"), "line\n".repeat(8))?;
    let limits = Limits {
        source: 5,
        test: 100,
    };

    assert!(
        scan(&scratch.path().join("crates"), limits)?
            .violations
            .is_empty()
    );
    assert!(scan(&fixture, limits)?.violations.is_empty());
    Ok(())
}

#[test]
fn a_workspace_header_with_a_trailing_comment_is_a_workspace() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    fs::write(
        scratch.path().join("Cargo.toml"),
        "[workspace] # compiler crates\nmembers = []\n",
    )?;
    // The scan root is `fixture`: only the workspace path supplies the `tests` component.
    let root = scratch.path().join("crates/hgl_cli/tests/fixture");
    fs::create_dir_all(&root)?;
    fs::write(root.join("probe.rs"), "line\n".repeat(8))?;

    let report = scan(
        &root,
        Limits {
            source: 5,
            test: 100,
        },
    )?;
    assert!(report.violations.is_empty());
    Ok(())
}

#[test]
fn a_string_valued_workspace_key_is_not_a_workspace_root() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    let project = scratch.path().join("project");
    fs::create_dir_all(project.join("tests"))?;
    // A top-level `workspace` key that is a string is valid TOML but not a `[workspace]` table.
    fs::write(
        project.join("tests/Cargo.toml"),
        "workspace = \"fixture\"\n",
    )?;
    fs::write(project.join("tests/probe.rs"), "line\n".repeat(8))?;
    let limits = Limits {
        source: 5,
        test: 100,
    };

    assert!(scan(&project, limits)?.violations.is_empty());
    assert!(scan(&project.join("tests"), limits)?.violations.is_empty());
    Ok(())
}

#[test]
fn a_loose_tests_root_outside_a_workspace_keeps_the_test_cap() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    let project = scratch.path().join("project");
    fs::create_dir_all(project.join("tests"))?;
    fs::write(project.join("tests/probe.rs"), "line\n".repeat(8))?;
    let limits = Limits {
        source: 5,
        test: 100,
    };

    assert!(scan(&project, limits)?.violations.is_empty());
    assert!(scan(&project.join("tests"), limits)?.violations.is_empty());
    Ok(())
}

#[test]
fn a_checkout_path_containing_tests_does_not_make_source_a_test() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    let checkout = scratch.path().join("crates/tests/hgl-compiler");
    make_workspace(&checkout)?;
    fs::create_dir_all(checkout.join("crates/pkg/src"))?;
    fs::write(checkout.join("crates/pkg/src/lib.rs"), "line\n".repeat(8))?;
    let limits = Limits {
        source: 5,
        test: 100,
    };

    for root in [checkout.clone(), checkout.join("crates")] {
        let report = scan(&root, limits)?;
        assert_eq!(report.violations.len(), 1, "{root:?}");
        assert_eq!(report.violations[0].kind, Kind::Source);
    }
    Ok(())
}

/// `text` as a TOML basic string, escaped.
fn toml_string(text: &str) -> String {
    toml::Value::String(text.to_owned()).to_string()
}

/// `base` with each of `parts` joined in turn. A canonical Windows path is verbatim
/// (`\\?\`), where `/` is not a separator, so a test never joins `a/b` onto one.
fn below(base: &Path, parts: &[&str]) -> PathBuf {
    parts
        .iter()
        .fold(base.to_path_buf(), |path, part| path.join(part))
}

/// A checkout at `outer/tests/hgl-compiler` whose manifest excludes its test fixture,
/// marked as a project root by the file `marker`, given as path components (`.git` is
/// made as a directory), under
/// an outer workspace manifest with `outer_exclude` (a TOML string). Returns the checkout
/// and the fixture, each holding one 8-line file.
fn excluded_checkout(
    outer: &Path,
    outer_exclude: &str,
    marker: &[&str],
) -> Result<(PathBuf, PathBuf)> {
    let manifest = format!("[workspace]\nmembers = []\nexclude = [{outer_exclude}]\n");
    // The scan ignores a manifest that does not parse, which would hide a bad exclusion.
    assert!(manifest.parse::<toml::Table>().is_ok(), "{manifest}");
    fs::write(outer.join("Cargo.toml"), manifest)?;
    let checkout = below(outer, &["tests", "hgl-compiler"]);
    fs::create_dir_all(&checkout)?;
    let marker_path = marker.iter().collect::<PathBuf>();
    if marker == [".git"] {
        fs::create_dir_all(checkout.join(marker_path))?;
    } else {
        fs::create_dir_all(checkout.join(&marker_path).parent().unwrap_or(&checkout))?;
        fs::write(checkout.join(marker_path), "")?;
    }
    fs::write(
        checkout.join("Cargo.toml"),
        "[workspace]\nmembers = []\nexclude = [\"crates/pkg/tests/fixture\"]\n",
    )?;
    let package = below(&checkout, &["crates", "pkg"]);
    fs::create_dir_all(package.join("src"))?;
    fs::write(package.join("src").join("lib.rs"), "line\n".repeat(8))?;
    // A submodule-style `.git` file marks `pkg` as a project, but the checkout excludes
    // only the fixture below it, so the marker and the exclusion name different directories.
    fs::write(package.join(".git"), "gitdir: ../../.git\n")?;
    let fixture = below(&package, &["tests", "fixture"]);
    make_workspace(&fixture)?;
    // A fixture may pin a toolchain; that does not make it a project root.
    fs::write(
        fixture.join("rust-toolchain.toml"),
        "[toolchain]\nchannel = \"stable\"\n",
    )?;
    fs::create_dir_all(fixture.join("src"))?;
    fs::write(fixture.join("src").join("lib.rs"), "line\n".repeat(8))?;
    Ok((checkout, fixture))
}

#[test]
fn an_outer_workspace_that_excludes_the_checkout_does_not_own_it() -> Result<()> {
    let limits = Limits {
        source: 5,
        test: 100,
    };
    // A git checkout and a source export, each excluded three ways.
    for marker in [&[".git"][..], &["crates", "hgl_build_tool", "Cargo.toml"]] {
        let scratch = tempfile::tempdir()?;
        let outer = scratch.path().canonicalize()?;
        let absolute = toml_string(&below(&outer, &["tests", "hgl-compiler"]).to_string_lossy());
        for exclusion in [
            toml_string("tests/hgl-compiler"),
            toml_string("./tests/hgl-compiler"),
            absolute,
        ] {
            let (checkout, fixture) = excluded_checkout(&outer, &exclusion, marker)?;
            for root in [checkout.clone(), below(&checkout, &["crates"])] {
                let report = scan(&root, limits)?;
                assert_eq!(
                    report.violations.len(),
                    1,
                    "{marker:?} {exclusion} {root:?}"
                );
                assert_eq!(report.violations[0].kind, Kind::Source);
            }
            // The checkout excludes its fixture, which is still a test fixture of it.
            assert!(
                scan(&fixture, limits)?.violations.is_empty(),
                "{marker:?} {exclusion}"
            );
        }
    }
    Ok(())
}

#[test]
fn an_excluded_tree_that_only_has_an_agents_file_is_not_a_project_root() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    let outer = scratch.path().canonicalize()?;
    let (checkout, _) =
        excluded_checkout(&outer, &toml_string("tests/hgl-compiler"), &["AGENTS.md"])?;
    // The outer workspace still owns the tree, so its `tests` directory counts.
    let report = scan(
        &checkout,
        Limits {
            source: 5,
            test: 100,
        },
    )?;
    assert!(report.violations.is_empty(), "{:?}", report.violations);
    Ok(())
}

#[test]
fn an_exclusion_path_with_quotes_and_backslashes_is_escaped() {
    let text = toml_string("a\"b\\c");
    let manifest = format!("exclude = [{text}]");
    assert_eq!(
        manifest.parse::<toml::Table>().unwrap()["exclude"][0].as_str(),
        Some("a\"b\\c")
    );
}

#[test]
fn a_subtree_scan_enforces_only_its_caps() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    let root = scratch.path();
    // A workspace root pins the classification to the scratch tree.
    make_workspace(root)?;
    fs::create_dir_all(root.join("src"))?;
    fs::write(root.join("src/lib.rs"), "line\n".repeat(3))?;
    // Caps far above the longest file (and no test files at all) are not stale here.
    assert!(check(
        root,
        Limits {
            source: 1000,
            test: 1000
        }
    )?);
    Ok(())
}

#[test]
fn limit_over_the_slack_above_the_worst_file_is_loose() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    let root = scratch.path();
    // A workspace root pins the classification to the scratch tree.
    make_workspace(root)?;
    fs::create_dir_all(root.join("pkg/src"))?;
    fs::create_dir_all(root.join("pkg/tests"))?;
    fs::write(root.join("pkg/src/lib.rs"), "line\n".repeat(200))?;
    fs::write(root.join("pkg/tests/it.rs"), "line\n".repeat(300))?;

    // Exactly SLACK_LINES above the worst file is allowed; one more is not.
    let tight = Limits {
        source: 200 + SLACK_LINES,
        test: 300,
    };
    let report = scan(root, tight)?;
    assert!(report.loose_limits(tight).is_empty());

    let loose = Limits {
        source: 200 + SLACK_LINES + 1,
        test: 300 + SLACK_LINES + 1,
    };
    let messages = scan(root, loose)?.loose_limits(loose);
    assert_eq!(messages.len(), 2);
    assert!(
        messages[0].contains("set MAX_SOURCE_LINES to 200"),
        "{messages:?}"
    );
    assert!(
        messages[1].contains("set MAX_TEST_LINES to 300"),
        "{messages:?}"
    );
    Ok(())
}

#[test]
fn missing_root_or_empty_dir_is_rejected() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    assert!(
        scan(
            &scratch.path().join("missing"),
            Limits {
                source: 10,
                test: 10
            }
        )
        .is_err()
    );
    assert!(
        scan(
            scratch.path(),
            Limits {
                source: 10,
                test: 10
            }
        )
        .is_err()
    );
    Ok(())
}

/// A workspace table whose `exclude` lists `entries`.
fn excluding(entries: &[&str]) -> toml::Table {
    let list: Vec<String> = entries.iter().map(|entry| toml_string(entry)).collect();
    format!("exclude = [{}]", list.join(", ")).parse().unwrap()
}

#[test]
fn an_exclusion_is_joined_to_the_workspace_by_components() {
    let dir = Path::new(if cfg!(windows) { r"C:\work" } else { "/work" });
    let root = below(dir, &["tests", "hgl-compiler", "crates"]);
    for entry in [
        "tests/hgl-compiler",
        "./tests/hgl-compiler",
        "tests/./hgl-compiler/",
    ] {
        assert!(excludes(&excluding(&[entry]), dir, &root), "{entry}");
    }
    assert!(!excludes(&excluding(&["tests/other"]), dir, &root));
    assert!(!excludes(&excluding(&["tests/hgl"]), dir, &root));
    let absolute = below(dir, &["tests", "hgl-compiler"]);
    assert!(excludes(
        &excluding(&[&absolute.to_string_lossy()]),
        dir,
        &root
    ));
}

/// An `exclude` entry is a literal path: `..` after a symbolic link names a different
/// tree from the one before the link, so it is not folded away (as Cargo compares it).
#[cfg(unix)]
#[test]
fn an_exclusion_with_a_parent_component_is_not_folded_across_a_symlink() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    let base = scratch.path().canonicalize()?;
    let outer = base.join("outer");
    let package = outer.join("tests/pkg");
    fs::create_dir_all(base.join("other/sub"))?;
    fs::create_dir_all(package.join("src"))?;
    fs::create_dir_all(package.join(".git"))?;
    std::os::unix::fs::symlink(base.join("other/sub"), outer.join("link"))?;
    // `link/../tests/pkg` is `other/tests/pkg`, not `outer/tests/pkg`.
    fs::write(
        outer.join("Cargo.toml"),
        "[workspace]\nmembers = []\nexclude = [\"link/../tests/pkg\"]\n",
    )?;
    make_workspace(&package)?;
    fs::write(package.join("src/lib.rs"), "line\n".repeat(8))?;
    assert!(!excludes(
        &workspace_table(&outer).unwrap(),
        &outer,
        &package
    ));
    // The outer workspace still owns the package, so both scans see a test file.
    let limits = Limits {
        source: 5,
        test: 100,
    };
    for root in [&outer, &package] {
        assert!(scan(root, limits)?.violations.is_empty(), "{root:?}");
    }
    Ok(())
}

/// hgl-compiler#1875: `canonicalize` gives a verbatim `\\?\` path on Windows, where `/`
/// is not a separator and `.` stays a component.
#[cfg(windows)]
#[test]
fn an_exclusion_matches_a_verbatim_windows_root() {
    let dir = Path::new(r"\\?\C:\work");
    let root = Path::new(r"\\?\C:\work\tests\hgl-compiler\crates");
    for entry in [
        "tests/hgl-compiler",
        "./tests/hgl-compiler",
        r"C:\work\tests\hgl-compiler",
        r"\\?\C:\work\tests\hgl-compiler",
    ] {
        assert!(excludes(&excluding(&[entry]), dir, root), "{entry}");
    }
    assert!(!excludes(&excluding(&["tests/other"]), dir, root));
}
