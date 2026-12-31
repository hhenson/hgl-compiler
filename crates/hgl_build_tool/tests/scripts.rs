//! Publication provenance (#3975) and the shell helper `check_archive_checksums`, which
//! `scripts/check-debug-release.sh` checks the two archives with before it
//! unpacks either (hgl-compiler#1819). The function is taken from that script
//! as written, so the test runs the code the release check runs.

// The helper runs under Bash and a digest tool, which Windows need not provide
// (#1914), so the whole file is Unix-only, as hgraph_commit.rs is.
#![cfg(unix)]

use std::path::Path;
use std::process::{Command, Output};

#[path = "support/shell.rs"]
mod shell;

use shell::{shell, workspace};

/// The check script's text.
fn script() -> String {
    std::fs::read_to_string(workspace().join("scripts/check-debug-release.sh")).unwrap()
}

/// Whether `tool` runs: `shasum` and `sha256sum` are each on some systems
/// only.
fn runs(tool: &str) -> bool {
    Command::new(tool)
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success())
}

/// The digest tools a release is checked with, as the `checksum` array of
/// `scripts/check-debug-release.sh` names them, of those this system has.
fn checksum_tools() -> Vec<&'static str> {
    let tools: Vec<_> = [("sha256sum", "sha256sum"), ("shasum", "shasum -a 256")]
        .into_iter()
        .filter(|(tool, _)| runs(tool))
        .map(|(_, array)| array)
        .collect();
    assert!(!tools.is_empty(), "neither sha256sum nor shasum runs");
    tools
}

/// `check_archive_checksums DIRECTORY ARCHIVE...` with `checksum=(TOOL)`,
/// the function as the check script defines it, sourced from its own file.
fn check(tool: &str, directory: &Path, archives: &[&str]) -> Output {
    let text = script();
    let start = text
        .find("check_archive_checksums() {")
        .expect("the check script defines check_archive_checksums");
    let end = start + text[start..].find("\n}\n").expect("the function ends") + "\n}\n".len();
    let helper_dir = tempfile::tempdir().unwrap();
    let helper = helper_dir.path().join("check-archive-checksums.sh");
    std::fs::write(&helper, &text[start..end]).unwrap();
    shell()
        .arg("-c")
        .arg(format!(
            r#"set -euo pipefail; source "$1"; shift; checksum=({tool}); check_archive_checksums "$@""#
        ))
        .arg("bash")
        .arg(&helper)
        .arg(directory)
        .args(archives)
        .output()
        .expect("bash runs")
}

/// The SHA-256 digest of `bytes`, as `tool` gives it.
fn digest(tool: &str, bytes: &[u8]) -> String {
    use std::io::Write as _;
    let mut words = tool.split(' ');
    let mut child = Command::new(words.next().unwrap())
        .args(words)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("the digest tool runs");
    child.stdin.take().unwrap().write_all(bytes).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    String::from_utf8(output.stdout).unwrap()[..64].to_string()
}

/// #4138: what `scripts/pack/keep-runtime` leaves for the packed tests is the
/// one library that `hgl` kept, made with the flags of its mode.
#[test]
fn keep_runtime_leaves_the_one_library_that_hgl_kept() {
    use std::os::unix::fs::PermissionsExt as _;

    let root = tempfile::tempdir().unwrap();
    let at = |path: &str| root.path().join(path);
    for directory in ["bin", "deps/bin", "sdks/hgraph-sdk-test", "out/stale"] {
        std::fs::create_dir_all(at(directory)).unwrap();
    }
    std::fs::write(at("sdks/hgraph-sdk-test/hgl-sdk.txt"), "").unwrap();
    // Stand in for Cargo, which names the program it built, and for hgl.
    let cargo = format!(
        "#!/bin/sh\necho '{{\"executable\":null}}'\necho '{{\"executable\":\"{}\"}}'\n",
        at("hgl").display()
    );
    let hgl = r#"#!/bin/sh
set -eu
test "$1" = build
for source do :; done
test -f "$source"
if [ -n "$KEEPS_NOTHING" ]; then exit 0; fi
mkdir -p "$HGL_NATIVE_LIBRARIES/key/runtime/lib"
printf '%s' "$HGL_CPP_FLAGS" > "$HGL_NATIVE_LIBRARIES/key/digest"
"#;
    for (path, text) in [("bin/cargo", cargo.as_str()), ("hgl", hgl)] {
        std::fs::write(at(path), text).unwrap();
        std::fs::set_permissions(at(path), std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let mut path = at("bin").into_os_string();
    path.push(":");
    path.push(std::env::var_os("PATH").unwrap());
    let run = |mode: &str, keeps_nothing: &str| {
        shell()
            .arg(workspace().join("scripts/pack/keep-runtime"))
            .arg(mode)
            .arg(at("out"))
            .current_dir(root.path())
            .env("PATH", &path)
            .env("HGL_AI_HGRAPH_TAG", "test")
            .env("HGL_SDK_HGRAPH_SDKS", at("sdks"))
            .env("HGL_SDK_HGRAPH_DEPS", at("deps"))
            .env("KEEPS_NOTHING", keeps_nothing)
            .output()
            .unwrap()
    };
    for (mode, sanitized) in [("plain", false), ("sanitized", true)] {
        let output = run(mode, "");
        assert!(output.status.success(), "{mode}: {output:?}");
        let flags = std::fs::read_to_string(at("out/key/digest")).unwrap();
        assert_eq!(flags.contains("-fsanitize=address"), sanitized, "{flags}");
        assert_eq!(std::fs::read_dir(at("out")).unwrap().count(), 1, "{mode}");
        assert!(!at("out.work").exists(), "{mode}");
    }
    assert!(!run("plain", "yes").status.success());
    assert!(!run("other", "").status.success());
}

const RELEASE: &str = "hgl-9.9.9-linux-x86_64.tar.gz";
const DEBUG: &str = "hgl-debug-9.9.9-linux-x86_64.tar.gz";

#[test]
fn provenance_names_the_tag_and_build_commits_and_binds_all_four_archives() {
    // The publish job runs on Ubuntu and uses sha256sum.
    if !runs("sha256sum") {
        return;
    }
    let directory = tempfile::tempdir().unwrap();
    let archives = [
        "hgl-9.9.9-macos-arm64.tar.gz",
        RELEASE,
        "hgl-debug-9.9.9-macos-arm64.tar.gz",
        DEBUG,
    ];
    for archive in archives {
        std::fs::write(directory.path().join(archive), archive).unwrap();
    }
    let tag = "a".repeat(40);
    let merge = "b".repeat(40);
    let manifest = |build: &str| {
        shell()
            .current_dir(directory.path())
            .arg(workspace().join("scripts/release-provenance.sh"))
            .args([&tag, build])
            .args(archives)
            .output()
            .unwrap()
    };
    for build in [&tag, &merge] {
        let output = manifest(build);
        assert!(output.status.success(), "{output:?}");
        let mut expected = format!("# tag-commit={tag}\n# build-commit={build}\n");
        for archive in archives {
            let sum = digest("sha256sum", archive.as_bytes());
            expected.push_str(&format!("{sum}  {archive}\n"));
        }
        assert_eq!(output.stdout, expected.as_bytes());
    }
    assert!(!manifest("").status.success());
    std::fs::remove_file(directory.path().join(DEBUG)).unwrap();
    assert!(!manifest(&merge).status.success());
}

/// A release's two archives, each with the checksum file packaging writes
/// for it.
fn release_pair(directory: &Path, tool: &str) {
    for (archive, bytes) in [(RELEASE, &b"release"[..]), (DEBUG, &b"debug"[..])] {
        std::fs::write(directory.join(archive), bytes).unwrap();
        std::fs::write(
            directory.join(format!("{archive}.sha256")),
            format!("{}  {archive}\n", digest(tool, bytes)),
        )
        .unwrap();
    }
}

/// Matching pairs pass, an archive whose bytes are not its checksum file's
/// is refused, and so is each archive whose checksum file names the other,
/// in both directions, though every digest in it is right (hgl-compiler#1819).
#[test]
fn each_archive_is_checked_against_its_own_checksum_file() {
    for tool in checksum_tools() {
        let directory = tempfile::tempdir().unwrap();
        let directory = directory.path();
        release_pair(directory, tool);
        let output = check(tool, directory, &[RELEASE, DEBUG]);
        let said = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "{tool}: {output:?}");
        assert_eq!(said, format!("{RELEASE}: OK\n{DEBUG}: OK\n"), "{tool}");
        // The binary-mode form names the archive too.
        let release_sum = directory.join(format!("{RELEASE}.sha256"));
        let entry = std::fs::read_to_string(&release_sum).unwrap();
        std::fs::write(&release_sum, entry.replace("  ", " *")).unwrap();
        let output = check(tool, directory, &[RELEASE, DEBUG]);
        assert!(output.status.success(), "{tool} binary mode: {output:?}");
        release_pair(directory, tool);

        let refused = |what: &str, because: &str| {
            let output = check(tool, directory, &[RELEASE, DEBUG]);
            let said = String::from_utf8_lossy(&output.stderr);
            assert!(!output.status.success(), "{tool} {what}: {output:?}");
            assert!(said.contains(because), "{tool} {what}: {said}");
        };
        for (archive, other) in [(RELEASE, DEBUG), (DEBUG, RELEASE)] {
            let sidecar = directory.join(format!("{archive}.sha256"));
            let other_sidecar = directory.join(format!("{other}.sha256"));
            // A wrong digest.
            std::fs::write(directory.join(archive), "changed").unwrap();
            refused(&format!("{archive} changed"), "'s digest is");
            release_pair(directory, tool);
            // The checksum file a copy of the other's.
            std::fs::copy(&other_sidecar, &sidecar).unwrap();
            refused(
                &format!("{archive} with {other}'s checksum file"),
                &format!("{archive}.sha256 names {other}, not {archive}"),
            );
            // The checksum file holding both entries.
            let both = format!(
                "{}{}",
                std::fs::read_to_string(&other_sidecar).unwrap(),
                std::fs::read_to_string(&other_sidecar)
                    .unwrap()
                    .replace(other, archive)
            );
            std::fs::write(&sidecar, both).unwrap();
            refused(
                &format!("{archive} with two entries"),
                "does not hold one entry",
            );
            // No checksum file at all.
            std::fs::remove_file(&sidecar).unwrap();
            refused(&format!("{archive} without one"), "has no checksum file");
            release_pair(directory, tool);
        }
    }
}

/// `scripts/check-debug-release.sh` checks both archives with the function,
/// and no longer with `-c`, which follows the name inside a checksum file,
/// before it unpacks either.
#[test]
fn the_debug_release_check_binds_checksums_before_unpacking() {
    let script = script();
    assert!(script.contains("check_archive_checksums() {"));
    assert!(!script.contains("}\" -c "), "a checksum -c is back");
    let checked = script
        .find(r#"check_archive_checksums "$archives" "$name.tar.gz" "$debug_name.tar.gz""#)
        .expect("both archives are checked");
    let unpacked = script.find("tar -x").expect("the archives are unpacked");
    assert!(checked < unpacked);
}
