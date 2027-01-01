//! A runtime library kept ready-made in `HGL_NATIVE_LIBRARIES` (#4136): a
//! run with an empty cache takes it, and a program links and runs with it.

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;

use super::executable::publish_executable;
use super::{argument, hgl_in, scratch, sdk_named, text, write};

const SOURCE: &str = "module demo.kept\n\
    export fn pulse(const value: i64) -> i64 { yield 1s: value }\n\
    test publishes { assert eval pulse(value: 5) == [1s: 5] }\n";

/// Records each build that CMake is asked for. The runtime library's is
/// the only one: the description of a program is configured alone.
const CMAKE: &str = r#"#!/bin/sh
if [ "$1" = --build ]; then
    printf '%s\n' "$*" >>"$HGL_TEST_CMAKE_TRACE"
fi
exec "$HGL_TEST_REAL_TOOL" "$@"
"#;

/// The first run compiles the library with a poisoned CPATH and keeps it.
/// After removal, the same cache restores the library. A second cache also takes the copy
/// without compiling the library. The third cache has other
/// flags, and so another key. Where the directory is marked read-only, it
/// builds the library in its own cache and leaves none there. The records
/// for the log of a step tell what each run did (#4138).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_second_cache_takes_the_kept_runtime_library() {
    if !sdk_named() {
        return;
    }
    let root = scratch("kept-library");
    let source = write(&root, "kept.hgl", SOURCE);
    write(
        &root,
        "shadow/fmt/chrono.h",
        "#include <hgl_test_cpath_header_was_selected.h>\n",
    );
    let shadow = argument(&root.join("shadow"));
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
    let flags = std::env::var("HGL_CPP_FLAGS").unwrap_or_default();
    let others = format!("{flags} -DHGL_TEST_KEPT=1");
    let suite = std::env::var_os("HGL_PACKED_SDK_TIMING").filter(|path| !path.is_empty());
    // Each run, its flags, what it does for its library, and how many builds
    // there are after it. CMake quotes the run paths of a cache with a space
    // in its path.
    for (name, flags, did, built) in [
        ("first", &flags, "built", 1),
        ("repaired", &flags, "taken", 1),
        ("second cache", &flags, "taken", 1),
        ("third", &others, "built", 2),
    ] {
        if name == "third" {
            fs::write(store.join(".read-only"), "").unwrap();
        }
        let directory = if name == "repaired" {
            let first = root.join("first");
            let tool = fs::read_dir(first.join("toolchains"))
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .find(|path| path.join("runtime/lib").is_dir())
                .unwrap();
            fs::remove_file(
                tool.join("runtime/lib")
                    .join(format!("libhglrt{}", std::env::consts::DLL_SUFFIX)),
            )
            .unwrap();
            first
        } else {
            root.join(name)
        };
        let cache = argument(&directory);
        let records = root.join(format!("{name} records"));
        fs::create_dir(&records).unwrap();
        let timing = argument(&records);
        let mut environment = vec![
            ("PATH", path),
            ("HGL_TEST_REAL_TOOL", &real),
            ("HGL_TEST_CMAKE_TRACE", &traced),
            ("HGL_NATIVE_CACHE", &cache),
            ("HGL_NATIVE_LIBRARIES", &libraries),
            ("HGL_CPP_FLAGS", flags),
            ("HGL_PACKED_SDK_TIMING", &timing),
        ];
        if name == "first" {
            environment.push(("CPATH", &shadow));
        }
        let output = hgl_in(&["test", &source, "--target", "hgraph"], &environment, &[]);
        let said = format!("{}{}", text(&output.stdout), text(&output.stderr));
        assert_eq!(output.status.code(), Some(0), "{name}: {said}");
        assert!(
            said.contains("executable cases: 1 passed, 0 failed, 0 not run"),
            "{name}: {said}"
        );
        assert!(!said.contains("is not kept"), "{name}: {said}");
        let builds = fs::read_to_string(&trace).unwrap();
        assert_eq!(builds.lines().count(), built, "{name}: {builds}");
        let kept = fs::read_dir(&store)
            .unwrap()
            .filter(|entry| entry.as_ref().unwrap().file_name() != ".read-only");
        assert_eq!(kept.count(), 1, "{name}");
        let mut recorded = String::new();
        for record in fs::read_dir(&records).unwrap() {
            let record = record.unwrap();
            recorded += &fs::read_to_string(record.path()).unwrap();
            // The report of the whole suite counts these runs too.
            if let Some(suite) = &suite {
                let file = record.file_name();
                let file = format!("kept-library-{name}-{}", file.to_str().unwrap());
                fs::copy(record.path(), Path::new(suite).join(file)).unwrap();
            }
        }
        for kind in ["built", "taken"] {
            assert_eq!(
                recorded.contains(&format!("runtime-{kind}\t")),
                kind == did,
                "{name}: {recorded}"
            );
        }
    }
}
