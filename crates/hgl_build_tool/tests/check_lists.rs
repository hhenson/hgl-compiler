//! Pin and release-note checks in Git checkouts (#2764, #3963) and source checks without Git (#4015).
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

/// A repository at version 2026.12.17 with that version's note, tagged `base`.
fn published() -> Result<tempfile::TempDir> {
    let tree = repository()?;
    let root = tree.path();
    fs::create_dir_all(root.join("docs/releases"))?;
    fs::write(root.join("docs/releases/2026.12.17.md"), "Published\n")?;
    set_version(root, "2026.12.17")?;
    git(root, &["add", "."]);
    git(root, &["commit", "-qm", "base"]);
    git(root, &["tag", "base"]);
    Ok(tree)
}

fn set_version(root: &Path, version: &str) -> Result<()> {
    let manifest = format!("[workspace.package]\nversion = '{version}'\n");
    Ok(fs::write(root.join("Cargo.toml"), manifest)?)
}

#[test]
fn a_release_cut_passes() -> Result<()> {
    let tree = published()?;
    let root = tree.path();
    set_version(root, "2026.12.18")?;
    fs::write(root.join("docs/releases/2026.12.18.md"), "New\n")?;
    git(root, &["add", "."]);
    git(root, &["commit", "-qm", "cut"]);
    assert!(hgl_release_notes::check(root, "base")?);
    Ok(())
}

#[test]
fn a_stray_release_note_change_fails_and_says_where_the_text_belongs() -> Result<()> {
    let tree = published()?;
    let root = tree.path();
    let note = "docs/releases/2026.12.17.md";
    fs::write(root.join(note), "Published\nOne more paragraph\n")?;
    git(root, &["commit", "-qam", "stray"]);
    assert!(!hgl_release_notes::check(root, "base")?);
    let advice = hgl_release_notes::advice(note);
    assert!(advice.starts_with(note), "{advice}");
    assert!(advice.contains("the page of the rule or guide"), "{advice}");
    Ok(())
}

#[test]
fn a_change_without_release_notes_passes() -> Result<()> {
    let tree = published()?;
    let root = tree.path();
    assert!(hgl_release_notes::check(root, "base")?);
    fs::write(root.join("docs/guide.md"), "A guide\n")?;
    fs::write(root.join("Cargo.lock"), "# changed\n")?;
    git(root, &["add", "."]);
    git(root, &["commit", "-qm", "guide"]);
    assert!(hgl_release_notes::check(root, "base")?);
    Ok(())
}

mod sources {
    //! Run the real tool in a source tree. Only Cargo and Git are stand-ins.

    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;
    use std::process::{Command, Output};

    fn script(path: &Path, body: &str) {
        fs::write(path, format!("#!/bin/sh\nset -eu\n{body}\n")).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn check(root: &Path, names: &[&str], cargo: &str) -> Output {
        script(&root.join("git"), r#"echo "$@" >> "$GIT_LOG"; exit 1"#);
        script(
            &root.join("cargo"),
            &format!("echo \"$@\" >> args\n{cargo}"),
        );
        // The tester puts the relocated tool one directory above the harness.
        let exe = std::env::current_exe().unwrap();
        let packed = exe.parent().unwrap().join("../hgl_build_tool");
        let tool = if packed.is_file() {
            packed
        } else {
            env!("CARGO_BIN_EXE_hgl_build_tool").into()
        };
        let git_log = root.join("git.calls");
        let output = Command::new(tool)
            .current_dir(root)
            .env("PATH", root)
            .env("GIT_LOG", &git_log)
            .env("CARGO", root.join("cargo"))
            .arg("check-source-lists")
            .args(names)
            .output()
            .unwrap();
        assert!(!git_log.exists(), "Git was called in {}", root.display());
        output
    }

    // Simulate a passing libtest line for each exact filter.
    const PASS: &str = r#"
        while [ "$1" != "--include-ignored" ]; do shift; done
        shift
        for name do echo "test $name ... ok"; done
    "#;

    #[test]
    fn without_git_mixed_targets_stay_with_their_packages() {
        let tree = tempfile::tempdir().unwrap();
        let names = [
            "the_specification_corpus_lexes_cleanly",
            "every_kind_of_node_is_reached",
            "body::tests::every_node_kind_has_one_tag",
        ];
        let output = check(tree.path(), &names, PASS);
        assert!(output.status.success(), "{output:?}");
        let args = fs::read_to_string(tree.path().join("args")).unwrap();
        let calls: Vec<_> = args.lines().collect();
        assert_eq!(calls.len(), 3, "{args}");
        for (target, name) in [
            ("hgl_lexer --test corpus", names[0]),
            ("hgl_parser --test grammar", names[1]),
            ("hgl_program --lib", names[2]),
        ] {
            let expected = format!(" -p {target} -- --exact --include-ignored {name}");
            assert!(calls.iter().any(|line| line.ends_with(&expected)), "{args}");
        }
    }

    #[test]
    fn a_dangling_git_file_does_not_prevent_all_source_checks() {
        let tree = tempfile::tempdir().unwrap();
        fs::write(tree.path().join(".git"), "gitdir: missing\n").unwrap();
        let output = check(tree.path(), &[], PASS);
        assert!(output.status.success(), "{output:?}");
        let args = fs::read_to_string(tree.path().join("args")).unwrap();
        assert!(args.contains("every_kind_of_node_is_reached"));
        assert!(!args.contains("--workspace"));
    }

    #[test]
    fn a_failed_or_missing_check_fails_the_run() {
        for script in [
            "echo 'test shared_value_pairs ... FAILED'\nexit 101",
            "exit 0",
        ] {
            let tree = tempfile::tempdir().unwrap();
            let output = check(tree.path(), &["shared_value_pairs"], script);
            assert!(!output.status.success());
            assert!(
                String::from_utf8_lossy(&output.stderr)
                    .contains("`shared_value_pairs` did not pass")
            );
        }
    }

    #[test]
    fn an_unknown_name_stops_before_cargo_even_with_a_known_name() {
        let tree = tempfile::tempdir().unwrap();
        let output = check(tree.path(), &["shared_value_pairs", "shared_value"], PASS);
        assert!(!output.status.success());
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("unknown source check `shared_value`")
        );
        assert!(!tree.path().join("args").exists());
    }
}
