//! Check list policies in temporary Git checkouts (#2764, #3963).
#![cfg(unix)]

#[path = "../src/list_checks/checkout.rs"]
mod checkout;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

use std::fs;
use std::path::Path;
use std::process::Command;

fn git(root: &Path, args: &[&str]) {
    let status = Command::new("git")
        .current_dir(root)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(["-c", "user.name=test", "-c", "user.email=test@invalid"])
        .args(args)
        .status()
        .unwrap();
    assert!(status.success(), "{args:?}");
}

fn repository() -> Result<tempfile::TempDir> {
    let tree = tempfile::tempdir()?;
    git(tree.path(), &["init", "-q"]);
    Ok(tree)
}

#[test]
fn a_staged_pin_selects_the_checks_and_names_the_stale_checkout() -> Result<()> {
    let tree = repository()?;
    let root = tree.path();
    git(root, &["init", "-q", "lib"]);
    git(
        root,
        &["-C", "lib", "commit", "--allow-empty", "-qm", "one"],
    );
    git(
        root,
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            "-q",
            "./lib",
            "spec/lib",
        ],
    );
    git(root, &["commit", "-qm", "base"]);
    let (base, _) = checkout::base_file(root, "HEAD", ".gitmodules")?;
    assert!(!checkout::pins_differ(root, &base)?);
    assert!(checkout::unpinned(root).unwrap().is_empty());
    git(
        root,
        &["-C", "spec/lib", "commit", "--allow-empty", "-qm", "two"],
    );
    git(root, &["add", "spec/lib"]);
    git(root, &["-C", "spec/lib", "checkout", "-q", "HEAD^"]);
    assert!(checkout::pins_differ(root, &base)?);
    assert_eq!(checkout::unpinned(root).unwrap(), ["spec/lib"]);
    Ok(())
}

#[test]
fn release_notes_follow_the_version_and_corrections_need_a_new_reason() -> Result<()> {
    let tree = repository()?;
    let root = tree.path();
    let write_version = |version: &str| {
        fs::write(
            root.join("Cargo.toml"),
            format!("[workspace.package]\nversion = '{version}'\n"),
        )
    };
    let check = || hgl_release_notes::first_rejected_path(root, "base");
    let old_note = "docs/releases/2026.12.17.md";

    fs::create_dir_all(root.join("docs/releases"))?;
    let note = root.join(old_note);
    let earlier = root.join("docs/releases/2026.12.16.md");
    let list = root.join("docs/release-note-corrections.txt");
    let examples_only = "docs/releases/2026.12.15/example.hgl";
    let overview = "docs/releases/README.md";
    fs::create_dir(root.join("docs/releases/2026.12.15"))?;
    fs::write(root.join(examples_only), "Original text\n")?;
    fs::write(root.join(overview), "Original text\n")?;
    write_version("2026.12.17")?;
    fs::write(&note, "Published note\n")?;
    fs::write(&earlier, "Earlier published note\n")?;
    fs::write(&list, "2026.12.17 An earlier correction\n")?;
    git(root, &["add", "."]);
    git(root, &["commit", "-qm", "base"]);
    git(root, &["tag", "base"]);
    assert_eq!(check()?, None);

    fs::write(&note, "Edited note\n")?;
    assert_eq!(check()?.as_deref(), Some(old_note));
    git(root, &["add", old_note]);
    fs::write(&note, "Published note\n")?;
    assert_eq!(check()?.as_deref(), Some(old_note));
    git(root, &["commit", "-qm", "published note edit"]);
    git(root, &["add", old_note]);
    assert_eq!(check()?.as_deref(), Some(old_note));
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
    for (path, version) in [(overview, "README"), (examples_only, "2026.12.15")] {
        fs::write(root.join(path), "Edited text\n")?;
        fs::write(&list, format!("{version} Correction reason\n"))?;
        assert_eq!(check()?.as_deref(), Some(path));
        fs::write(root.join(path), "Original text\n")?;
    }
    write_version("2026.12.15")?;
    fs::write(root.join(examples_only), "Edited example\n")?;
    assert_eq!(check()?.as_deref(), Some(examples_only));
    Ok(())
}
