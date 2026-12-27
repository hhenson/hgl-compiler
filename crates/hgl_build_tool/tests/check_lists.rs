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
