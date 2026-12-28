//! #4015: exercise the source runner with a scripted Cargo in place of a build.

use super::{PINS, STATIC, run_sources};
use std::fs;
use std::path::Path;
use std::process::Command;

/// Record the package, target and libtest filters that would reach Cargo.
fn cargo(root: &Path, script: &str) -> Command {
    let mut command = Command::new("sh");
    command.current_dir(root).args([
        "-ec",
        &format!(
            r#"echo "$@" > args
{script}"#
        ),
        "cargo",
    ]);
    command
}

#[test]
fn without_git_only_the_named_checks_package_is_selected() {
    let tree = tempfile::tempdir().unwrap();
    let name = "every_kind_of_node_is_reached";
    let command = cargo(tree.path(), &format!("echo 'test {name} ... ok'"));
    assert!(run_sources(command, &[name.into()]).unwrap());
    assert_eq!(
        fs::read_to_string(tree.path().join("args")).unwrap().trim(),
        format!("-p hgl_parser --test grammar -- --exact --include-ignored {name}")
    );
}

#[test]
fn a_missing_git_store_does_not_prevent_all_static_checks() {
    let tree = tempfile::tempdir().unwrap();
    fs::write(tree.path().join(".git"), "gitdir: missing\n").unwrap();
    let mut script = String::new();
    for name in STATIC.iter().flat_map(|check| check.tests) {
        script.push_str(&format!("echo 'test {name} ... ok'\n"));
    }
    assert!(run_sources(cargo(tree.path(), &script), &[]).unwrap());
    let args = fs::read_to_string(tree.path().join("args")).unwrap();
    assert!(!args.contains("--workspace"));
    for check in STATIC {
        assert!(args.contains(&format!("-p {} ", check.krate)));
        for name in check.tests {
            assert!(args.split_whitespace().any(|arg| arg == *name));
        }
    }
    for name in PINS.iter().flat_map(|check| check.tests) {
        assert!(!args.contains(name));
    }
}

#[test]
fn a_failed_or_missing_check_fails_the_run() {
    let tree = tempfile::tempdir().unwrap();
    let names = ["shared_value_pairs".into()];
    for script in [
        "echo 'test shared_value_pairs ... FAILED'\nexit 101",
        "exit 0",
    ] {
        assert!(!run_sources(cargo(tree.path(), script), &names).unwrap());
    }
}

#[test]
fn an_unknown_name_stops_before_cargo_even_with_a_known_name() {
    let tree = tempfile::tempdir().unwrap();
    let names = ["shared_value_pairs".into(), "shared_value".into()];
    let error = run_sources(cargo(tree.path(), "exit 0"), &names).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("unknown source check `shared_value`")
    );
    assert!(!tree.path().join("args").exists());
}
