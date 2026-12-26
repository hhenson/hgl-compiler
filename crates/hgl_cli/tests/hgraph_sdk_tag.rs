//! Checks SDK `hgl-sdk.txt` tag verification and stub-SDK CLI errors for
//! `hgl build`, `hgl test`, and `hgl run` with `--target hgraph`.

mod common;
#[cfg(unix)]
#[path = "../../hgl_driver/tests/support/executable.rs"]
mod executable;

use std::fs;
use std::path::Path;

use common::{HGRAPH_COMMIT, HGRAPH_TAG, argument, hgl_in, scratch, text, write};

/// Writes a stub executable in `root` that exits 0 and prints nothing, so
/// probing it as `CXX` finds neither GCC nor Apple clang on every host.
#[cfg(unix)]
fn stub_compiler(root: &Path) -> String {
    use std::os::unix::fs::PermissionsExt as _;

    let path = root.join("not-a-compiler");
    executable::publish_executable(
        &path,
        b"#!/bin/sh\nexit 0\n".as_slice(),
        fs::Permissions::from_mode(0o700),
    );
    argument(&path)
}

/// Writes a stub batch script in `root` that exits 0 and prints nothing,
/// so probing it as `CXX` finds neither GCC nor Apple clang on Windows.
#[cfg(windows)]
fn stub_compiler(root: &Path) -> String {
    let path = root.join("not-a-compiler.cmd");
    fs::write(&path, "@exit /b 0\r\n").expect("the scratch directory is writable");
    argument(&path)
}

/// A compiler is known by the macros it defines, not by its name, and
/// must be of the platform's family: one that is not says what was
/// found and what is needed, GCC on Linux and Apple clang on macOS. The
/// SDK named is only what the driver looks for before the compiler.
#[test]
fn a_compiler_not_of_the_platforms_family_is_named_and_refused() {
    let root = scratch("compiler");
    let file = write(
        &root,
        "flags.hgl",
        concat!(
            "module demo.flags\n",
            "const fn yes() -> bool => true\n",
            "test holds {\n",
            "    assert yes()\n",
            "}\n",
        ),
    );
    let sdk = root.join("sdk");
    fs::create_dir_all(sdk.join("lib/cmake/hgraph")).expect("the scratch directory is writable");
    fs::write(sdk.join("lib/cmake/hgraph/hgraphConfig.cmake"), "")
        .expect("the scratch directory is writable");
    fs::write(
        sdk.join("hgl-sdk.txt"),
        format!("tag={HGRAPH_TAG}\ncommit={HGRAPH_COMMIT}\n"),
    )
    .expect("the scratch directory is writable");
    for part in ["include", "lib"] {
        fs::create_dir_all(root.join("deps").join(part))
            .expect("the scratch directory is writable");
    }
    // The stub compiler runs and defines nothing.
    let cxx = stub_compiler(&root);
    let output = hgl_in(
        &["test", &file, "--target", "hgraph", "--test", "holds"],
        &[
            ("HGL_HGRAPH_SDK", &argument(&sdk)),
            ("HGL_HGRAPH_DEPS", &argument(&root.join("deps"))),
            ("CXX", &cxx),
        ],
        &[],
    );
    let said = text(&output.stdout);
    let needed = if cfg!(target_os = "macos") {
        "the hgraph target needs Apple clang 21 or later here, named by CXX or on the PATH as one of clang++"
    } else {
        "the hgraph target needs GCC 15 or later here, named by CXX or on the PATH as one of g++-17, g++-16, \
         g++-15, g++"
    };
    assert_eq!(output.status.code(), Some(2), "{said}");
    assert!(said.contains(needed), "{said}");
    assert!(said.contains("(neither GCC nor Apple clang)"), "{said}");
}

/// An SDK whose `hgl-sdk.txt` names another tag (or lacks `hgl-sdk.txt`
/// or `tag=`) stops `hgl test`, `hgl build` and `hgl run` before any
/// native build, naming both tags, the SDK path and
/// `HGL_HGRAPH_ALLOW_TAG_MISMATCH`. With `HGL_HGRAPH_ALLOW_TAG_MISMATCH=1`,
/// the command continues past the SDK check and prints one line saying
/// the tags differ; with the pinned tag nothing is printed.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn an_sdk_tag_mismatch_stops_until_overridden() {
    let hgraph_tag = HGRAPH_TAG;
    let other_tag = "0.0.1";
    let root = scratch("sdk_tag_mismatch");
    let test_file = write(
        &root,
        "calc.hgl",
        concat!(
            "module demo.calc\n",
            "test holds {\n",
            "    assert true\n",
            "}\n",
        ),
    );
    let app_dir = root.join("app");
    write(
        &app_dir,
        "ticks.hgl",
        "module demo.ticks\nexport fn pulse(const value: i64) -> i64 { yield 1s: value }\n",
    );
    write(
        &app_dir,
        "backtest.hgl",
        "application demo.ticks.backtest\nuse demo.ticks::{pulse}\neval pulse(value: 1)\n",
    );
    let app_arg = argument(&app_dir);
    let rejection_only = write(
        &root,
        "only_rejected/reject.hgl",
        concat!(
            "module demo.reject\n",
            "test bad {\n",
            "    # expect-error(type, \"type.mismatch\")\n",
            "    assert 1\n",
            "}\n",
        ),
    );

    // A stub SDK directory with `hgl-sdk.txt` alone reaches the check.
    let stub = root.join("stub-sdk");
    fs::create_dir_all(&stub).unwrap();
    fs::write(stub.join("hgl-sdk.txt"), format!("tag={other_tag}\n")).unwrap();
    let stub_arg = argument(&stub);
    let stub_real = argument(&fs::canonicalize(&stub).unwrap());

    let test_out = hgl_in(
        &["test", &test_file, "--target", "hgraph"],
        &[("HGL_HGRAPH_SDK", &stub_arg)],
        &["HGL_HGRAPH_DEPS", "HGL_HGRAPH_ALLOW_TAG_MISMATCH"],
    );
    assert_eq!(
        test_out.status.code(),
        Some(2),
        "{}",
        text(&test_out.stderr)
    );
    let test_stdout = text(&test_out.stdout);
    assert!(test_stdout.contains(other_tag), "{test_stdout}");
    assert!(test_stdout.contains(hgraph_tag), "{test_stdout}");
    assert!(test_stdout.contains(&stub_real), "{test_stdout}");
    assert!(
        test_stdout.contains("HGL_HGRAPH_ALLOW_TAG_MISMATCH"),
        "{test_stdout}"
    );

    for args in [
        vec!["build", &app_arg, "--target", "hgraph"],
        vec!["run", &app_arg, "--target", "hgraph"],
    ] {
        let out = hgl_in(
            &args,
            &[("HGL_HGRAPH_SDK", &stub_arg)],
            &["HGL_HGRAPH_DEPS", "HGL_HGRAPH_ALLOW_TAG_MISMATCH"],
        );
        assert_eq!(
            out.status.code(),
            Some(2),
            "{args:?}: {}",
            text(&out.stderr)
        );
        let stderr = text(&out.stderr);
        assert!(stderr.contains(other_tag), "{stderr}");
        assert!(stderr.contains(hgraph_tag), "{stderr}");
        assert!(stderr.contains(&stub_real), "{stderr}");
        assert!(stderr.contains("HGL_HGRAPH_ALLOW_TAG_MISMATCH"), "{stderr}");
    }

    // Missing `tag=` line stops the same way.
    fs::write(stub.join("hgl-sdk.txt"), "commit=abc\n").unwrap();
    let no_tag = hgl_in(
        &["test", &test_file, "--target", "hgraph"],
        &[("HGL_HGRAPH_SDK", &stub_arg)],
        &["HGL_HGRAPH_DEPS", "HGL_HGRAPH_ALLOW_TAG_MISMATCH"],
    );
    assert_eq!(no_tag.status.code(), Some(2));
    assert!(
        text(&no_tag.stdout).contains("has no one `tag` line in `hgl-sdk.txt`"),
        "{}",
        text(&no_tag.stdout)
    );

    // An SDK with `hgraphConfig.cmake` and no `hgl-sdk.txt` stops too.
    fs::remove_file(stub.join("hgl-sdk.txt")).unwrap();
    fs::create_dir_all(stub.join("lib/cmake/hgraph")).unwrap();
    fs::write(stub.join("lib/cmake/hgraph/hgraphConfig.cmake"), "").unwrap();
    let no_file = hgl_in(
        &["test", &test_file, "--target", "hgraph"],
        &[("HGL_HGRAPH_SDK", &stub_arg)],
        &["HGL_HGRAPH_DEPS", "HGL_HGRAPH_ALLOW_TAG_MISMATCH"],
    );
    assert_eq!(no_file.status.code(), Some(2));
    assert!(
        text(&no_file.stdout).contains("holds no `hgl-sdk.txt`"),
        "{}",
        text(&no_file.stdout)
    );

    // With a full stub (SDK + deps), `HGL_HGRAPH_ALLOW_TAG_MISMATCH=1`
    // prints one warning line and proceeds past the SDK check.
    fs::write(stub.join("hgl-sdk.txt"), format!("tag={other_tag}\n")).unwrap();
    let deps = root.join("deps");
    for part in ["include", "lib"] {
        fs::create_dir_all(deps.join(part)).unwrap();
    }
    let deps_arg = argument(&deps);
    let cxx = stub_compiler(&root);

    let overridden_exec = hgl_in(
        &["test", &test_file, "--target", "hgraph"],
        &[
            ("HGL_HGRAPH_SDK", &stub_arg),
            ("HGL_HGRAPH_DEPS", &deps_arg),
            ("HGL_HGRAPH_ALLOW_TAG_MISMATCH", "1"),
            ("CXX", &cxx),
        ],
        &[],
    );
    assert_eq!(overridden_exec.status.code(), Some(2));
    assert!(
        text(&overridden_exec.stdout).contains("neither GCC nor Apple clang"),
        "{}",
        text(&overridden_exec.stdout)
    );
    let exec_warn = text(&overridden_exec.stderr);
    assert_eq!(exec_warn.lines().count(), 1, "{exec_warn}");
    assert!(exec_warn.contains(other_tag), "{exec_warn}");
    assert!(exec_warn.contains(hgraph_tag), "{exec_warn}");

    let overridden = hgl_in(
        &["test", &rejection_only, "--target", "hgraph"],
        &[
            ("HGL_HGRAPH_SDK", &stub_arg),
            ("HGL_HGRAPH_DEPS", &deps_arg),
            ("HGL_HGRAPH_ALLOW_TAG_MISMATCH", "1"),
            ("CXX", &cxx),
        ],
        &[],
    );
    assert_eq!(
        overridden.status.code(),
        Some(0),
        "{}{}",
        text(&overridden.stdout),
        text(&overridden.stderr)
    );
    let warn_stderr = text(&overridden.stderr);
    assert_eq!(warn_stderr.lines().count(), 1, "{warn_stderr}");
    assert!(warn_stderr.contains(other_tag), "{warn_stderr}");
    assert!(warn_stderr.contains(hgraph_tag), "{warn_stderr}");
    assert!(warn_stderr.contains(&stub_real), "{warn_stderr}");

    // The pinned tag at another commit, that of the release before, stops:
    // the SDK is not the one HGRAPH_COMMIT locks the tag to.
    let other_commit = "07ec1072b4e9cd2ba3a74f4ebf93c3c286e2d274";
    fs::write(
        stub.join("hgl-sdk.txt"),
        format!("tag={hgraph_tag}\ncommit={other_commit}\narrow=off\n"),
    )
    .unwrap();
    let wrong_commit = hgl_in(
        &["test", &test_file, "--target", "hgraph"],
        &[
            ("HGL_HGRAPH_SDK", &stub_arg),
            ("HGL_HGRAPH_DEPS", &deps_arg),
            ("CXX", &cxx),
        ],
        &["HGL_HGRAPH_ALLOW_TAG_MISMATCH"],
    );
    assert_eq!(wrong_commit.status.code(), Some(2));
    let said = text(&wrong_commit.stdout);
    assert!(said.contains(other_commit), "{said}");
    assert!(said.contains(HGRAPH_COMMIT), "{said}");

    // With the pinned tag and commit, nothing is printed to stderr and it
    // proceeds.
    fs::write(
        stub.join("hgl-sdk.txt"),
        format!("tag={hgraph_tag}\ncommit={HGRAPH_COMMIT}\n"),
    )
    .unwrap();
    let pinned = hgl_in(
        &["test", &rejection_only, "--target", "hgraph"],
        &[
            ("HGL_HGRAPH_SDK", &stub_arg),
            ("HGL_HGRAPH_DEPS", &deps_arg),
            ("CXX", &cxx),
        ],
        &["HGL_HGRAPH_ALLOW_TAG_MISMATCH"],
    );
    assert_eq!(pinned.status.code(), Some(0), "{}", text(&pinned.stderr));
    assert_eq!(text(&pinned.stderr), "");
}
