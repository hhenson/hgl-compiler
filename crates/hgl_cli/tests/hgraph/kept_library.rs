//! A runtime library kept ready-made in `HGL_NATIVE_LIBRARIES` (#4136): a
//! run with an empty cache takes it, and a program links and runs with it.

use std::fs;
use std::os::unix::fs::PermissionsExt as _;

use super::executable::publish_executable;
use super::{argument, hgl_in, scratch, sdk_named, text, write};

const SOURCE: &str = "module demo.kept\n\
    export fn pulse(const value: i64) -> i64 { yield 1s: value }\n\
    test sums { assert 2 + 3 == 5 }\n";

/// Records each build that CMake is asked for. The runtime library's is
/// the only one: the description of a program is configured alone.
const CMAKE: &str = r#"#!/bin/sh
if [ "$1" = --build ]; then
    printf '%s\n' "$*" >>"$HGL_TEST_CMAKE_TRACE"
fi
exec "$HGL_TEST_REAL_TOOL" "$@"
"#;

/// The first run compiles the library and keeps it. The second has another
/// cache, compiles no library, and its program runs. The records for the
/// log of a step tell the two apart (#4138).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_second_cache_takes_the_kept_runtime_library() {
    if !sdk_named() {
        return;
    }
    let root = scratch("kept-library");
    let source = write(&root, "kept.hgl", SOURCE);
    let bin = root.join("bin");
    publish_executable(
        &bin.join("cmake"),
        CMAKE.as_bytes(),
        fs::Permissions::from_mode(0o755),
    );
    let path = std::env::join_paths(
        std::iter::once(bin).chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
    )
    .unwrap();
    let path = path.to_str().unwrap();
    let real = argument(&which::which("cmake").expect("the SDK's build uses CMake"));
    let trace = root.join("cmake.log");
    let traced = argument(&trace);
    let store = root.join("libraries");
    let libraries = argument(&store);
    // CMake quotes the run paths of a cache with a space in its path.
    for name in ["first", "second cache"] {
        let cache = argument(&root.join(name));
        let records = root.join(format!("{name} records"));
        fs::create_dir(&records).unwrap();
        let timing = argument(&records);
        let output = hgl_in(
            &["test", &source, "--target", "hgraph"],
            &[
                ("PATH", path),
                ("HGL_TEST_REAL_TOOL", &real),
                ("HGL_TEST_CMAKE_TRACE", &traced),
                ("HGL_NATIVE_CACHE", &cache),
                ("HGL_NATIVE_LIBRARIES", &libraries),
                ("HGL_PACKED_SDK_TIMING", &timing),
            ],
            &[],
        );
        let said = format!("{}{}", text(&output.stdout), text(&output.stderr));
        assert_eq!(output.status.code(), Some(0), "{name}: {said}");
        assert!(
            said.contains("executable cases: 1 passed, 0 failed, 0 not run"),
            "{name}: {said}"
        );
        assert!(!said.contains("is not kept"), "{name}: {said}");
        // The second run adds no build to the first one's.
        let builds = fs::read_to_string(&trace).unwrap();
        assert_eq!(builds.lines().count(), 1, "{name}: {builds}");
        assert_eq!(fs::read_dir(&store).unwrap().count(), 1, "{name}");
        let recorded: String = fs::read_dir(&records)
            .unwrap()
            .map(|record| fs::read_to_string(record.unwrap().path()).unwrap())
            .collect();
        for (record, wanted) in [("built", name == "first"), ("taken", name != "first")] {
            assert_eq!(
                recorded.contains(&format!("runtime-{record}\t")),
                wanted,
                "{name}: {recorded}"
            );
        }
    }

    // Other flags have another key. Where the directory may only be read,
    // the run builds the library in its own cache and leaves none there.
    let writable = fs::metadata(&store).unwrap().permissions();
    fs::set_permissions(&store, fs::Permissions::from_mode(0o500)).unwrap();
    let flags = std::env::var("HGL_CPP_FLAGS").unwrap_or_default() + " -DHGL_TEST_KEPT=1";
    let cache = argument(&root.join("third"));
    let output = hgl_in(
        &["test", &source, "--target", "hgraph"],
        &[
            ("PATH", path),
            ("HGL_TEST_REAL_TOOL", &real),
            ("HGL_TEST_CMAKE_TRACE", &traced),
            ("HGL_NATIVE_CACHE", &cache),
            ("HGL_NATIVE_LIBRARIES", &libraries),
            ("HGL_CPP_FLAGS", &flags),
        ],
        &[],
    );
    fs::set_permissions(&store, writable).unwrap();
    let said = format!("{}{}", text(&output.stdout), text(&output.stderr));
    assert_eq!(output.status.code(), Some(0), "{said}");
    assert!(!said.contains("is not kept"), "{said}");
    let builds = fs::read_to_string(&trace).unwrap();
    assert_eq!(builds.lines().count(), 2, "{builds}");
    assert_eq!(fs::read_dir(&store).unwrap().count(), 1);
}
