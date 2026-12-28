//! The release-note policy in Git checkouts (#3963, #4046).
#![cfg(unix)]

#[path = "../../hgl_build_tool/tests/support/repository.rs"]
mod repository;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use repository::{git, repository};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const NOTE: &str = "docs/releases/2026.12.17.md";
const EXAMPLE: &str = "docs/releases/2026.12.15/example.hgl";
const OVERVIEW: &str = "docs/releases/README.md";
const CORRECTIONS: &str = "docs/release-note-corrections.txt";

fn set_version(root: &Path, version: &str) -> std::io::Result<()> {
    let manifest = format!("[workspace.package]\nversion = '{version}'\n");
    fs::write(root.join("Cargo.toml"), manifest)
}

/// A repository at version 2026.12.17 with its published notes, tagged `base`.
fn published() -> Result<tempfile::TempDir> {
    let tree = repository()?;
    let root = tree.path();
    fs::create_dir_all(root.join("docs/releases/2026.12.15"))?;
    set_version(root, "2026.12.17")?;
    for (path, text) in [
        (EXAMPLE, "Original text\n"),
        (OVERVIEW, "Original text\n"),
        (NOTE, "Published note\n"),
        ("docs/releases/2026.12.16.md", "Earlier published note\n"),
        (CORRECTIONS, "2026.12.17 An earlier correction\n"),
    ] {
        fs::write(root.join(path), text)?;
    }
    commit(root, "base");
    git(root, &["tag", "base"]);
    Ok(tree)
}

fn commit(root: &Path, message: &str) {
    git(root, &["add", "."]);
    git(root, &["commit", "-qm", message]);
}

/// Run the command as the builder's step does.
fn run(root: &Path) -> Result<Output> {
    // The tester puts the relocated command one directory above the harness.
    let packed = std::env::current_exe()?.with_file_name("../hgl_release_notes");
    let command = if packed.is_file() {
        packed
    } else {
        PathBuf::from(env!("CARGO_BIN_EXE_hgl_release_notes"))
    };
    Ok(Command::new(command)
        .current_dir(root)
        .arg("base")
        .output()?)
}

#[test]
fn a_release_cut_passes() -> Result<()> {
    let tree = published()?;
    let root = tree.path();
    set_version(root, "2026.12.18")?;
    fs::write(root.join("docs/releases/2026.12.18.md"), "New note\n")?;
    commit(root, "cut");
    let output = run(root)?;
    assert!(output.status.success(), "{output:?}");
    Ok(())
}

#[test]
fn a_stray_change_fails_and_says_where_the_text_belongs() -> Result<()> {
    let tree = published()?;
    let root = tree.path();
    fs::write(root.join(NOTE), "Published note\nOne more paragraph\n")?;
    commit(root, "stray");
    let output = run(root)?;
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{output:?}");
    assert!(errors.contains(NOTE), "{errors}");
    assert!(errors.contains("the page of the rule or guide"), "{errors}");
    Ok(())
}

#[test]
fn a_change_without_release_notes_passes() -> Result<()> {
    let tree = published()?;
    let root = tree.path();
    fs::write(root.join("docs/guide.md"), "A guide\n")?;
    fs::write(root.join("Cargo.lock"), "# changed\n")?;
    commit(root, "guide");
    let output = run(root)?;
    assert!(output.status.success(), "{output:?}");
    Ok(())
}

#[test]
fn release_notes_follow_the_version_and_corrections_need_a_new_reason() -> Result<()> {
    let tree = published()?;
    let root = tree.path();
    let write_version = |version| set_version(root, version);
    let check = || hgl_release_notes::first_rejected_path(root, "base");
    let note = root.join(NOTE);
    let earlier = root.join("docs/releases/2026.12.16.md");
    let list = root.join(CORRECTIONS);
    assert_eq!(check()?, None);

    fs::write(&note, "Edited note\n")?;
    assert_eq!(check()?.as_deref(), Some(NOTE));
    git(root, &["add", NOTE]);
    fs::write(&note, "Published note\n")?;
    assert_eq!(check()?.as_deref(), Some(NOTE));
    git(root, &["commit", "-qm", "published note edit"]);
    git(root, &["add", NOTE]);
    assert_eq!(check()?.as_deref(), Some(NOTE));
    git(root, &["reset", "-q", "--hard", "base"]);

    write_version("2026.12.16")?;
    fs::write(&earlier, "Edited earlier note\n")?;
    assert_eq!(check()?.as_deref(), Some("docs/releases/2026.12.16.md"));
    fs::write(&earlier, "Earlier published note\n")?;
    fs::write(&note, "Edited note\n")?;

    write_version("2026.12.18")?;
    fs::write(root.join("docs/releases/2026.12.18.md"), "New note\n")?;
    let examples = root.join("docs/releases/2026.12.18");
    fs::create_dir(&examples)?;
    fs::write(examples.join("example.hgl"), "New example\n")?;
    assert!(check()?.is_some());

    fs::write(&note, "Published note\n")?;
    assert_eq!(check()?, None);
    write_version("2026.12.17")?;
    assert!(check()?.is_some());

    fs::remove_dir_all(examples)?;
    fs::remove_file(root.join("docs/releases/2026.12.18.md"))?;
    fs::remove_file(&note)?;
    fs::write(&list, "2026.12.17   \n")?;
    assert!(check()?.is_some());
    fs::write(
        &list,
        "2026.12.17 An earlier correction\n2026.12.17 Correct the published command\n",
    )?;
    assert_eq!(check()?, None);
    fs::write(&note, "Published note\n")?;
    for (path, version) in [(OVERVIEW, "README"), (EXAMPLE, "2026.12.15")] {
        fs::write(root.join(path), "Edited text\n")?;
        fs::write(&list, format!("{version} Correction reason\n"))?;
        assert_eq!(check()?.as_deref(), Some(path));
        fs::write(root.join(path), "Original text\n")?;
    }
    write_version("2026.12.15")?;
    fs::write(root.join(EXAMPLE), "Edited example\n")?;
    assert_eq!(check()?.as_deref(), Some(EXAMPLE));
    Ok(())
}
