//! A real pin staged without updating the checkout (#2764).
#![cfg(unix)]

#[path = "../src/list_checks/checkout.rs"]
mod checkout;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[test]
fn a_staged_pin_selects_the_checks_and_names_the_stale_checkout() -> Result<()> {
    let tree = tempfile::tempdir()?;
    let root = tree.path();
    let git = |args: &[&str]| {
        let status = std::process::Command::new("git")
            .current_dir(root)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args([
                "-c",
                "user.name=test",
                "-c",
                "user.email=test@invalid",
                "-c",
                "protocol.file.allow=always",
            ])
            .args(args)
            .status()
            .unwrap();
        assert!(status.success(), "{args:?}");
    };
    git(&["init", "-q"]);
    git(&["init", "-q", "lib"]);
    git(&["-C", "lib", "commit", "--allow-empty", "-qm", "one"]);
    git(&["submodule", "add", "-q", "./lib", "spec/lib"]);
    git(&["commit", "-qm", "base"]);
    let (base, _) = checkout::base_file(root, "HEAD", ".gitmodules")?;
    assert!(!checkout::pins_differ(root, &base)?);
    assert!(checkout::unpinned(root).unwrap().is_empty());
    git(&["-C", "spec/lib", "commit", "--allow-empty", "-qm", "two"]);
    git(&["add", "spec/lib"]);
    git(&["-C", "spec/lib", "checkout", "-q", "HEAD^"]);
    assert!(checkout::pins_differ(root, &base)?);
    assert_eq!(checkout::unpinned(root).unwrap(), ["spec/lib"]);
    Ok(())
}

#[test]
fn release_notes_follow_the_version_and_corrections_need_a_new_reason() -> Result<()> {
    use std::fs;
    use std::path::Path;
    use std::process::Command;

    let tree = tempfile::tempdir()?;
    let root = tree.path();
    let git = |args: &[&str]| {
        let status = Command::new("git")
            .current_dir(root)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(["-c", "user.name=test", "-c", "user.email=test@invalid"])
            .args(args)
            .status()
            .unwrap();
        assert!(status.success(), "{args:?}");
    };
    let write_version = |version: &str| {
        fs::write(
            root.join("Cargo.toml"),
            format!("[workspace.package]\nversion = \"{version}\"\n"),
        )
    };
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/check-release-notes.sh");
    let check = || {
        Command::new("bash")
            .arg(&script)
            .arg("HEAD")
            .current_dir(root)
            .output()
            .unwrap()
    };

    git(&["init", "-q"]);
    fs::create_dir_all(root.join("docs/releases"))?;
    let note = root.join("docs/releases/2026.12.17.md");
    let list = root.join("docs/release-note-corrections.txt");
    write_version("2026.12.17")?;
    fs::write(&note, "Published note\n")?;
    fs::write(&list, "2026.12.17 An earlier correction\n")?;
    git(&["add", "."]);
    git(&["commit", "-qm", "base"]);
    assert!(check().status.success());

    fs::write(&note, "Edited note\n")?;
    let rejected = check();
    assert!(!rejected.status.success());
    let message = String::from_utf8(rejected.stderr)?;
    assert!(message.contains("next release"));
    assert!(message.contains("docs/releases/2026.12.17.md"));
    assert_eq!(message.lines().count(), 1);

    write_version("2026.12.18")?;
    fs::write(root.join("docs/releases/2026.12.18.md"), "New note\n")?;
    let examples = root.join("docs/releases/2026.12.18");
    fs::create_dir(&examples)?;
    fs::write(examples.join("example.hgl"), "New example\n")?;
    assert!(!check().status.success());

    fs::write(&note, "Published note\n")?;
    assert!(check().status.success());
    write_version("2026.12.17")?;
    assert!(!check().status.success());

    fs::remove_dir_all(examples)?;
    fs::remove_file(root.join("docs/releases/2026.12.18.md"))?;
    fs::remove_file(&note)?;
    fs::write(&list, "2026.12.17   \n")?;
    assert!(!check().status.success());
    fs::write(
        &list,
        "2026.12.17 An earlier correction\n2026.12.17 Correct the published command\n",
    )?;
    assert!(check().status.success());
    Ok(())
}
