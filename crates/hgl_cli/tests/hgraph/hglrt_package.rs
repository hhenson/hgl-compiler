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
/// as is one whose hgraph target takes another SDK's library for Release,
/// directly or through a mapping. So is a package whose recorded SDK or
/// dependencies have lost a package or its files, or now lead through a
/// link to others: an optional lookup of it, offline, leaves no target.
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
    let private_deps = |name: &str| {
        let to = root.join(name);
        std::fs::create_dir(&to).unwrap();
        for part in ["include", "lib"] {
            copy(&std::fs::canonicalize(deps.join(part)).unwrap(), &to);
        }
        to
    };
    let other_deps = private_deps("other-deps");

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
    let runtime = |name: &str, sdk: &Path, deps: &Path| {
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
        let build = runtime(name, sdk, &deps);
        // How many jobs is the caller's to say: `CMAKE_BUILD_PARALLEL_LEVEL`.
        let output = run(Command::new(&cmake)
            .arg("--build")
            .arg(&build)
            .args(["--target", "hglrt"]));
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
    // to. With `FIND_HGRAPH_FIRST` it finds hgraph itself, before hglrt, and
    // then includes `AFTER_HGRAPH`. With `OPTIONAL_HGLRT` it does without
    // hglrt where it is not found, and writes what it was left with.
    let source = root.join("consumer");
    std::fs::create_dir(&source).unwrap();
    std::fs::write(source.join("use.cpp"), "int main() { return 0; }\n").unwrap();
    std::fs::write(
        source.join("CMakeLists.txt"),
        r#"cmake_minimum_required(VERSION 3.25)
project(consumer LANGUAGES CXX)
if(FIND_HGRAPH_FIRST)
    find_package(hgraph CONFIG REQUIRED)
    if(DEFINED AFTER_HGRAPH)
        include("${AFTER_HGRAPH}")
    endif()
endif()
if(OPTIONAL_HGLRT)
    find_package(hglrt CONFIG QUIET)
    set(said "")
    foreach(target hglrt::hglrt hgraph::runtime hgraph::wiring fmt::fmt spdlog::spdlog simdjson::simdjson)
        if(TARGET ${target})
            string(APPEND said "defined ${target}
")
        endif()
    endforeach()
    if(hglrt_FOUND)
        string(APPEND said "found
")
    endif()
    file(WRITE "${CMAKE_BINARY_DIR}/said.txt" "${said}${hglrt_NOT_FOUND_MESSAGE}")
    return()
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

        // hgraph's package finds its dependencies itself when the consumer
        // finds it, so the consumer says where they are.
        let first = |sdk: &Path| {
            vec![
                "-DFIND_HGRAPH_FIRST=ON".to_string(),
                format!("-DCMAKE_PREFIX_PATH={}", deps.display()),
                "-DFETCHCONTENT_FULLY_DISCONNECTED=ON".to_string(),
                hgraph_dir(sdk),
            ]
        };
        bound(
            &format!("{kind}-found-first"),
            package,
            &current,
            &first(&current),
        );
        refused(
            &format!("{kind}-found-other-first"),
            package,
            &first(&old),
            "hgraph::runtime is imported as",
        );

        // The target lists NOCONFIG alone, its library the recorded SDK's,
        // and a Release build takes its library from a property of a
        // configuration it does not list: Release's own, or one Release is
        // mapped to. Both are taken where that is the recorded SDK's too.
        let runtime_in = |sdk: &Path| {
            let library = format!("libhgraph_runtime{}", std::env::consts::DLL_SUFFIX);
            sdk.join("lib").join(library).display().to_string()
        };
        for shape in ["direct", "mapped"] {
            for (whose, sdk) in [("recorded", &current), ("other", &old)] {
                let taken = runtime_in(sdk);
                let release = match shape {
                    "direct" => format!("IMPORTED_LOCATION_RELEASE \"{taken}\""),
                    _ => format!(
                        "MAP_IMPORTED_CONFIG_RELEASE OTHER IMPORTED_LOCATION_OTHER \"{taken}\""
                    ),
                };
                let build = format!("{kind}-{shape}-release-{whose}");
                let after = root.join(format!("{build}.cmake"));
                let script = format!(
                    "set_property(TARGET hgraph::runtime PROPERTY IMPORTED_LOCATION_RELEASE)\n\
                     set_target_properties(hgraph::runtime PROPERTIES\n\
                     IMPORTED_CONFIGURATIONS NOCONFIG\n\
                     IMPORTED_LOCATION_NOCONFIG \"{}\"\n\
                     {release})\n",
                    runtime_in(&current)
                );
                std::fs::write(&after, script).unwrap();
                let mut extra = first(&current);
                extra.push("-DCMAKE_BUILD_TYPE=Release".to_string());
                extra.push(format!("-DAFTER_HGRAPH={}", after.display()));
                if whose == "recorded" {
                    bound(&build, package, &current, &extra);
                } else {
                    refused(&build, package, &extra, "hgraph::runtime is imported as");
                }
            }
        }
    }

    // With the recorded SDK's package gone, another is not taken in its
    // place, though one is where CMake would look.
    let gone = private_sdk("gone-sdk");
    let package = runtime("gone", &gone, &deps);
    std::fs::remove_dir_all(gone.join("lib/cmake/hgraph")).unwrap();
    refused(
        "recorded-gone",
        &package,
        &[format!("-DCMAKE_PREFIX_PATH={}", old.display())],
        "is not there",
    );

    // An SDK and dependencies to take things from, and a library configured
    // against them. Each optional lookup is offline, in a new build
    // directory, once with nowhere else to find a package and once with
    // another SDK and other dependencies where CMake would look.
    let guarded = private_sdk("guarded-sdk");
    let own_deps = private_deps("own-deps");
    let package = runtime("guarded", &guarded, &own_deps);
    let lookups = std::cell::Cell::new(0);
    let optional = |fallback: bool| {
        lookups.set(lookups.get() + 1);
        let build = format!("optional-{}", lookups.get());
        let mut extra = vec![
            "-DOPTIONAL_HGLRT=ON".to_string(),
            "-DFETCHCONTENT_FULLY_DISCONNECTED=ON".to_string(),
        ];
        if fallback {
            extra.push(format!(
                "-DCMAKE_PREFIX_PATH={};{}",
                other_deps.display(),
                old.display()
            ));
        }
        succeeded(&build, consumer(&build, &package, &extra));
        std::fs::read_to_string(root.join(build).join("said.txt")).unwrap()
    };
    // Untouched, it is found, so what refuses it below is what was done.
    let said = optional(false);
    assert!(
        said.contains("found\n") && said.contains("defined hglrt::hglrt\n"),
        "{said}"
    );
    let left_nothing = |what: &str, because: &str| {
        for fallback in [false, true] {
            let said = optional(fallback);
            let line = format!("{what}, fallback {fallback}: {said}");
            assert!(!said.contains("found\n"), "{line}");
            assert!(!said.contains("defined "), "{line}");
            assert!(said.contains(because), "{line}");
        }
    };

    for (name, prefix) in [
        ("hgraph", &guarded),
        ("fmt", &own_deps),
        ("spdlog", &own_deps),
        ("simdjson", &own_deps),
    ] {
        let directory = prefix.join("lib/cmake").join(name);
        for files in [
            ["Config.cmake", "-config.cmake"],
            ["ConfigVersion.cmake", "-config-version.cmake"],
        ] {
            let file = files
                .iter()
                .map(|file| directory.join(format!("{name}{file}")))
                .find(|file| file.exists())
                .unwrap();
            let away = root.join("away");
            std::fs::rename(&file, &away).unwrap();
            left_nothing(
                &file.display().to_string(),
                "lacks its config file or its version file",
            );
            std::fs::rename(&away, &file).unwrap();
        }
    }

    // A version file that is there and refuses is no reason to look on.
    let version = own_deps.join("lib/cmake/fmt/fmt-config-version.cmake");
    let recorded = std::fs::read(&version).unwrap();
    std::fs::write(
        &version,
        "set(PACKAGE_VERSION 0.0.1)\nset(PACKAGE_VERSION_COMPATIBLE FALSE)\n",
    )
    .unwrap();
    left_nothing(
        "fmt at another version",
        "does not give fmt::fmt at version",
    );
    std::fs::write(&version, recorded).unwrap();

    // A `lib` replaced by a link to another prefix's.
    for (name, prefix, other) in [("hgraph", &guarded, &old), ("fmt", &own_deps, &other_deps)] {
        let away = root.join("lib-away");
        std::fs::rename(prefix.join("lib"), &away).unwrap();
        std::os::unix::fs::symlink(other.join("lib"), prefix.join("lib")).unwrap();
        left_nothing(
            &format!("{}/lib", prefix.display()),
            &format!("/lib/cmake/{name} now resolves to"),
        );
        std::fs::remove_file(prefix.join("lib")).unwrap();
        std::fs::rename(&away, prefix.join("lib")).unwrap();
    }

    // One library replaced by a link to another SDK's, its package in place,
    // is known once the package names it, and refused then.
    let library = format!("lib/libhgraph_runtime{}", std::env::consts::DLL_SUFFIX);
    std::fs::remove_file(guarded.join(&library)).unwrap();
    std::os::unix::fs::symlink(old.join(&library), guarded.join(&library)).unwrap();
    refused(
        "library-relinked",
        &package,
        &[],
        "hgraph::runtime is imported as",
    );
}
