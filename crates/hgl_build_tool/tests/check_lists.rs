//! Pin checks in Git checkouts (#2764) and source checks without Git (#4015).
#![cfg(unix)]

#[path = "../src/list_checks/checkout.rs"]
mod checkout;
#[path = "support/repository.rs"]
mod repository;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

use repository::{git, repository};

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

/// #1264: a change may take a name off the list of long rule entries, and add none.
#[test]
fn the_list_of_long_rule_entries_only_shrinks() -> Result<()> {
    let script =
        hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../../scripts/check-rule-exceptions.sh");
    let tree = repository()?;
    let root = tree.path();
    let list = root.join("docs/rule-length-exceptions.txt");
    let check = || {
        std::process::Command::new("sh")
            .arg(&script)
            .arg("HEAD")
            .current_dir(root)
            .output()
    };
    git(root, &["commit", "--allow-empty", "-qm", "no list yet"]);
    std::fs::create_dir(root.join("docs"))?;
    std::fs::write(&list, "# a chapter\nLEX-1\nLEX-12\n")?;
    assert!(check()?.status.success());
    git(root, &["add", "docs"]);
    git(root, &["commit", "-qm", "base"]);
    assert!(check()?.status.success());
    std::fs::write(&list, "# another comment\n\nLEX-12\n")?;
    assert!(check()?.status.success());
    // `LEX-2` is a part of a listed name and still new.
    std::fs::write(&list, "LEX-12\nLEX-2\n")?;
    let output = check()?;
    assert!(!output.status.success());
    let message = String::from_utf8_lossy(&output.stderr);
    assert!(message.contains("LEX-2 is new"), "{message}");
    assert!(!message.contains("LEX-12"), "{message}");
    std::fs::remove_file(&list)?;
    assert!(!check()?.status.success(), "a missing list passed");
    Ok(())
}

/// #2847: even a readable base in the enclosing repository is unrelated.
#[test]
fn a_packed_tree_never_uses_the_parent_checkout() -> Result<()> {
    let parent = repository()?;
    let root = parent.path();
    std::fs::write(root.join("layers.toml"), "parent")?;
    git(root, &["add", "layers.toml"]);
    git(root, &["commit", "-qm", "base"]);
    git(root, &["branch", "-M", "main"]);
    assert_eq!(
        checkout::base_file(root, "main", "layers.toml")?.1,
        "parent"
    );
    let packed = tempfile::tempdir_in(root)?;
    let error = checkout::base_file(packed.path(), "main", "layers.toml").unwrap_err();
    assert!(error.contains("--pins or --no-pins"), "{error}");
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
        let tool = hgl_test_paths::path!("CARGO_BIN_EXE_hgl_build_tool");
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

    /// #2548: cargo run sets the tool's manifest directory. Each local
    /// prebuilt harness needs its own compiled fallback instead.
    #[test]
    fn prebuilt_checks_do_not_inherit_the_tools_manifest() {
        let tree = tempfile::tempdir().unwrap();
        let root = tree.path();
        let manifest = root.join("crates/hgl_build_tool");
        fs::create_dir_all(&manifest).unwrap();
        for (krate, target) in [
            ("hgl_analyser", "analyser_declarations"),
            ("hgl_cli", "check"),
        ] {
            fs::create_dir(root.join("crates").join(krate)).unwrap();
            script(
                &root.join(format!("{krate}-test-{target}")),
                &format!(
                    r#"test -z "${{CARGO_MANIFEST_DIR+x}}"
{PASS}"#
                ),
            );
        }
        let output = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl_build_tool"))
            .env_remove("HGL_TEST_ROOT")
            .env("CARGO_MANIFEST_DIR", manifest)
            .args(["check-lists", "--pins", "--programs"])
            .arg(root)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    }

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
