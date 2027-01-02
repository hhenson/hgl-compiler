//! Stubs of the native tools, for tests of the native commands without the C++ SDK.
//! A test file that includes this has `mod common;` too.

#[path = "../../../hgl_driver/tests/support/executable.rs"]
mod executable;

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::process::Command;

use super::common::stub_sdk;

/// Supply the compiler macros, CMake reply and Ninja outputs the driver
/// needs to build and then reuse a stamped workspace.
pub fn tools(root: &Path) {
    let install = |name: &str, script: &str| {
        executable::publish_executable(
            &root.join("tools").join(name),
            script.as_bytes(),
            fs::Permissions::from_mode(0o700),
        );
    };
    let macros = if cfg!(target_os = "macos") {
        "#define __apple_build_version__ 1\n#define __clang_major__ 21\n#define __clang_minor__ 0\n#define __clang_patchlevel__ 0"
    } else {
        "#define __GNUC__ 15\n#define __GNUC_MINOR__ 0\n#define __GNUC_PATCHLEVEL__ 0"
    };
    install("cxx", &format!("#!/bin/sh\necho '{macros}'\n"));
    install(
        "cmake",
        r#"#!/bin/sh
set -e
# The driver takes a digest of the installed runtime library: here it is empty.
if [ "$1" = --install ]; then mkdir "${2%-build}"; fi
case "$4" in
    */probe-build)
        cd "$4/.cmake/api/v1"
        mkdir reply
        echo '{"reply":{"codemodel-v2":{"jsonFile":"model"}}}' > reply/index-1
        echo '{"configurations":[{"targets":[{"name":"hgl_probe","jsonFile":"probe"}]}]}' > reply/model
        echo '{"compileGroups":[{"compileCommandFragments":[]}],"link":{"commandFragments":[]}}' > reply/probe
        ;;
esac
"#,
    );
    install(
        "ninja",
        r#"#!/bin/sh
set -e
# The dry run that counts the steps, where progress is shown: they stay unknown.
if [ "$1" = -n ]; then exit 1; fi
cd "$2"
# Says that it runs, and waits for `NINJA_HELD.release` for a minute at most.
if [ -n "$NINJA_HELD" ]; then
    : > "$NINJA_HELD"
    attempt=0
    while [ ! -f "$NINJA_HELD.release" ] && [ "$attempt" -lt 3000 ]; do
        attempt=$((attempt + 1))
        sleep 0.02
    done
fi
test -z "$EXPECT_REUSE" || exit 1
mkdir -p bin
sed -n 's/^build \([^:]*\): .*/\1/p' build.ninja | while read -r out; do
    case "$out" in
        obj/*) mkdir -p "${out%/*}"; : > "$out" ;;
        bin/*) cp "$HOST_SCRIPT" "$out" ;;
    esac
done
"#,
    );
    // `read` is the shell's own, so the host is one process. It has the
    // event pipe open for as long as it lives. A test named `held...` waits
    // until it is released, and any other passes at once.
    install(
        "host",
        r#"#!/bin/sh
if [ "$1" = --record ]; then shift; fi
echo "start 0" > "$1"
exec 3> "$EVENTS" 4< "$RELEASE"
echo "start $2" >&3
case "$2" in
    a::times_out@50000)
        echo "failed 0 0 timed out: it was still running after its limit of 50ms" >> "$1"
        exit 3
        ;;
    a::times_out|a::times_out@*|a::plain@*)
        exit 2
        ;;
    *::held*)
        read -r line <&4
        echo "released $2" >&3
        ;;
esac
echo "passed 0" >> "$1"
"#,
    );
}

/// `hgl test` of the sources under `src`, with the tools of [`tools`].
pub fn command(root: &Path) -> Command {
    let path = std::env::join_paths(
        std::iter::once(root.join("tools"))
            .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
    )
    .unwrap();
    let mut driver = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"));
    driver
        .args([
            "test",
            "--target",
            "hgraph",
            "--integration",
            "--jobs",
            "2",
            "--no-pch",
            "--keep",
        ])
        .arg(root.join("build"))
        .arg(root.join("src"))
        .envs(stub_sdk(root))
        .env("PATH", path)
        .env("CXX", "cxx")
        .env("HGL_PROGRESS", "off")
        .env("HGL_NATIVE_CACHE", root.join("cache"))
        .env("HOST_SCRIPT", root.join("tools/host"))
        .env_remove("HGL_NATIVE_LIBRARIES")
        .env_remove("EXPECT_REUSE")
        .env_remove("NINJA_HELD");
    driver
}
