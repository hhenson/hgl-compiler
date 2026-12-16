//! Integration regressions for the CMake package `libhglrt` exports
//! (`runtime/hgraph/cmake/hglrtConfig.cmake.in`), as a project outside this
//! repository configures against it (hgl-compiler#1805).

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use super::hgraph_0_9_36::copy;
use super::{scratch, sdk_named, text};

/// A consumer of `hglrt::hglrt`, from the build tree and installed, takes
/// hgraph's package and its dependencies' from the SDK and the prefix the
/// library was built against: fresh, given another SDK's package or other
/// dependencies', configured again without what it was given, and in a
/// build directory first configured for a library built against another
/// SDK. A consumer that has already found another SDK's hgraph is refused,
/// as is a package whose recorded SDK has gone.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn the_exported_package_takes_only_its_recorded_sdk() {
    if !sdk_named() {
        return;
    }
    let named = |variable| PathBuf::from(std::env::var_os(variable).unwrap());
    let deps = std::fs::canonicalize(named("HGL_HGRAPH_DEPS")).unwrap();
    let cmake = Some(deps.join("bin/cmake"))
        .filter(|own| own.exists())
        .unwrap_or_else(|| "cmake".into());
    let ninja = Some(deps.join("bin/ninja")).filter(|own| own.exists());
    let root = std::fs::canonicalize(scratch("hglrt-package")).unwrap();

    // Two SDKs of the test's own, alike but for where they are.
    let private_sdk = |name: &str| {
        let to = root.join(name);
        let status = Command::new("cp")
            .arg("-RL")
            .arg(named("HGL_HGRAPH_SDK"))
            .arg(&to)
            .status()
            .expect("cp runs");
        assert!(status.success());
        let pinned = format!(
            "tag={}\ncommit={}\narrow=off\n",
            crate::common::HGRAPH_TAG,
            crate::common::HGRAPH_COMMIT
        );
        std::fs::write(to.join("hgl-sdk.txt"), pinned).unwrap();
        to
    };
    let current = private_sdk("current-sdk");
    let old = private_sdk("old-sdk");
    let other_deps = root.join("other-deps");
    std::fs::create_dir(&other_deps).unwrap();
    for part in ["include", "lib"] {
        copy(
            &std::fs::canonicalize(deps.join(part)).unwrap(),
            &other_deps,
        );
    }

    // CMake's own variables in the environment are not the test's.
    let run = |command: &mut Command| -> Output {
        for variable in [
            "CMAKE_BUILD_TYPE",
            "CMAKE_CONFIGURATION_TYPES",
            "CMAKE_PREFIX_PATH",
            "hgraph_DIR",
            "fmt_DIR",
            "spdlog_DIR",
            "simdjson_DIR",
            "hglrt_DIR",
        ] {
            command.env_remove(variable);
        }
        command.output().expect("CMake runs")
    };
    let configure = |source: &Path, build: &str, extra: &[String]| {
        run(Command::new(&cmake)
            .arg("-S")
            .arg(source)
            .arg("-B")
            .arg(root.join(build))
            .args(["-G", "Ninja", "-DCMAKE_BUILD_TYPE=Debug"])
            .args(
                ninja
                    .iter()
                    .map(|ninja| format!("-DCMAKE_MAKE_PROGRAM={}", ninja.display())),
            )
            .args(extra))
    };
    let succeeded = |what: &str, output: Output| {
        assert!(
            output.status.success(),
            "{what}: {}{}",
            text(&output.stdout),
            text(&output.stderr)
        );
    };
    // The runtime library's build for `sdk`, in `build-NAME`.
    let runtime = |name: &str, sdk: &Path| {
        let output = configure(
            &crate::common::workspace().join("runtime/hgraph"),
            &format!("build-{name}"),
            &[
                "-DBUILD_TESTING=OFF".to_string(),
                "-DCMAKE_INSTALL_LIBDIR=lib".to_string(),
                format!("-DHGL_HGRAPH_SDK={}", sdk.display()),
                format!("-DHGL_HGRAPH_DEPS={}", deps.display()),
            ],
        );
        succeeded(name, output);
        root.join(format!("build-{name}"))
    };
    // The library's two packages for `sdk`: its build tree's, and the one
    // it installs.
    let packages = |name: &str, sdk: &Path| {
        let build = runtime(name, sdk);
        let output = run(Command::new(&cmake).arg("--build").arg(&build).args([
            "--target",
            "hglrt",
            "--parallel",
        ]));
        succeeded(name, output);
        let prefix = root.join(format!("installed-{name}"));
        let output = run(Command::new(&cmake)
            .arg("--install")
            .arg(&build)
            .arg("--prefix")
            .arg(&prefix));
        succeeded(name, output);
        [
            ("build-tree", build),
            ("installed", prefix.join("lib/cmake/hglrt")),
        ]
    };

    // The consumer writes the library file each imported target resolves
    // to. With `FIND_HGRAPH_FIRST` it finds hgraph itself, before hglrt.
    let source = root.join("consumer");
    std::fs::create_dir(&source).unwrap();
    std::fs::write(source.join("use.cpp"), "int main() { return 0; }\n").unwrap();
    std::fs::write(
        source.join("CMakeLists.txt"),
        r#"cmake_minimum_required(VERSION 3.25)
project(consumer LANGUAGES CXX)
if(FIND_HGRAPH_FIRST)
    find_package(hgraph CONFIG REQUIRED)
endif()
find_package(hglrt CONFIG REQUIRED)
add_executable(use use.cpp)
target_link_libraries(use PRIVATE hglrt::hglrt)
set(linked "")
foreach(target hgraph::runtime hgraph::wiring fmt::fmt spdlog::spdlog simdjson::simdjson)
    string(APPEND linked "$<TARGET_FILE:${target}>\n")
endforeach()
file(GENERATE OUTPUT "${CMAKE_BINARY_DIR}/linked.txt" CONTENT "${linked}")
"#,
    )
    .unwrap();
    let consumer = |build: &str, hglrt: &Path, extra: &[String]| {
        let mut arguments = vec![format!("-Dhglrt_DIR={}", hglrt.display())];
        arguments.extend_from_slice(extra);
        configure(&source, build, &arguments)
    };
    // Configures the consumer in `build`, and checks that every package it
    // found and every library it links is `sdk`'s or the dependency
    // prefix's.
    let bound = |build: &str, hglrt: &Path, sdk: &Path, extra: &[String]| {
        succeeded(build, consumer(build, hglrt, extra));
        let cache = std::fs::read_to_string(root.join(build).join("CMakeCache.txt")).unwrap();
        for (package, prefix) in [
            ("hgraph", sdk),
            ("fmt", &deps),
            ("spdlog", &deps),
            ("simdjson", &deps),
        ] {
            // A cache line is `NAME:TYPE=VALUE`, whatever the type.
            let entry = format!("{package}_DIR:");
            let found = cache.lines().find_map(|line| {
                let (_, value) = line.strip_prefix(entry.as_str())?.split_once('=')?;
                Some(value)
            });
            let wanted = prefix.join("lib/cmake").join(package);
            assert_eq!(found.map(Path::new), Some(wanted.as_path()), "{build}");
        }
        let linked = std::fs::read_to_string(root.join(build).join("linked.txt")).unwrap();
        let directories: Vec<PathBuf> = linked
            .lines()
            .map(|line| std::fs::canonicalize(line).unwrap())
            .map(|library| library.parent().unwrap().to_path_buf())
            .collect();
        let [sdk_lib, deps_lib] = [sdk.join("lib"), deps.join("lib")];
        assert_eq!(
            directories,
            [&sdk_lib, &sdk_lib, &deps_lib, &deps_lib, &deps_lib].map(Clone::clone),
            "{build}"
        );
    };
    let refused = |build: &str, hglrt: &Path, extra: &[String], because: &str| {
        let output = consumer(build, hglrt, extra);
        // CMake wraps a message's lines.
        let said = text(&output.stderr)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        assert!(!output.status.success(), "{build}: {said}");
        assert!(said.contains(because), "{build}: {said}");
    };
    let hgraph_dir =
        |sdk: &Path| format!("-Dhgraph_DIR={}", sdk.join("lib/cmake/hgraph").display());

    let for_old = packages("old", &old);
    for ((kind, package), (_, old_package)) in packages("current", &current).iter().zip(&for_old) {
        bound(&format!("{kind}-fresh"), package, &current, &[]);

        let given = format!("{kind}-given");
        bound(&given, package, &current, &[hgraph_dir(&old)]);
        bound(&given, package, &current, &[]);

        let given_deps: Vec<String> = ["fmt", "spdlog", "simdjson"]
            .iter()
            .map(|package| {
                let directory = other_deps.join("lib/cmake").join(package);
                format!("-D{package}_DIR={}", directory.display())
            })
            .collect();
        bound(
            &format!("{kind}-given-deps"),
            package,
            &current,
            &given_deps,
        );

        let reused = format!("{kind}-reused");
        bound(&reused, old_package, &old, &[]);
        bound(&reused, package, &current, &[]);
        bound(&reused, old_package, &old, &[]);

        let first = "-DFIND_HGRAPH_FIRST=ON".to_string();
        bound(
            &format!("{kind}-found-first"),
            package,
            &current,
            &[first.clone(), hgraph_dir(&current)],
        );
        refused(
            &format!("{kind}-found-other-first"),
            package,
            &[first, hgraph_dir(&old)],
            "hgraph::runtime is already imported as",
        );
    }

    // With the recorded SDK's package gone, another is not taken in its
    // place, though one is where CMake would look.
    let gone = private_sdk("gone-sdk");
    let package = runtime("gone", &gone);
    std::fs::remove_dir_all(gone.join("lib/cmake/hgraph")).unwrap();
    refused(
        "recorded-gone",
        &package,
        &[format!("-DCMAKE_PREFIX_PATH={}", old.display())],
        "which is not there",
    );
}
