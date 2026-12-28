//! Checkout checks (#2764) and the Git-free source command (#4015).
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
