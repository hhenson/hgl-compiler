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
/// SDK.
///
/// What can be told by looking refuses the package before anything of the
/// consumer's runs: a required component, a recorded package, file, library
/// or version that has gone or changed, a path that now leads elsewhere, a
/// target the consumer has already from another package, and a search it
/// has disabled. An optional lookup is then not found and the consumer is
/// left what it had; a required one says why. A search of the consumer's for
/// Threads that finds none refuses it too, still with nothing imported, but
/// what that search did is the consumer's own and stays done.
///
/// After that the packages are imported once, in the consumer's project,
/// with its redirects and hooks as they are: what a redirect compiles, reads
/// or fetches is the consumer's to say, and is taken where it gives the
/// recorded imports. Where it does not, the configure stops, QUIET or not,
/// naming what was expected, what there is and what to do, and nothing of
/// hglrt's is published.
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
    let runtime_configure = |name: &str, sdk: &Path, deps: &Path, given: &[String]| {
        let mut arguments = vec![
            "-DBUILD_TESTING=OFF".to_string(),
            "-DCMAKE_INSTALL_LIBDIR=lib".to_string(),
            format!("-DHGL_HGRAPH_SDK={}", sdk.display()),
            format!("-DHGL_HGRAPH_DEPS={}", deps.display()),
        ];
        arguments.extend_from_slice(given);
        configure(
            &crate::common::workspace().join("runtime/hgraph"),
            &format!("build-{name}"),
            &arguments,
        )
    };
    let runtime_with = |name: &str, sdk: &Path, deps: &Path, given: &[String]| {
        succeeded(name, runtime_configure(name, sdk, deps, given));
        root.join(format!("build-{name}"))
    };
    let runtime = |name: &str, sdk: &Path, deps: &Path| runtime_with(name, sdk, deps, &[]);
    // The library's two packages for `sdk`: its build tree's, and the one
    // it installs.
    let packages = |name: &str, sdk: &Path| {
        let build = runtime(name, sdk, &deps);
        // Inherit the Ninja jobserver or CMAKE_BUILD_PARALLEL_LEVEL.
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
    // hglrt where it is not found, after including `BEFORE_HGLRT`, and
    // writes what it had before the lookup and what after: its targets, a
    // property hgraph's package sets on one, and, where hglrt is not found,
    // its prefix path and the cached package directories.
    let source = root.join("consumer");
    std::fs::create_dir(&source).unwrap();
    std::fs::write(source.join("use.cpp"), "int main() { return 0; }\n").unwrap();
    std::fs::write(
        source.join("CMakeLists.txt"),
        r#"if(NOT DEFINED CONSUMER_MINIMUM)
    set(CONSUMER_MINIMUM 3.25)
endif()
cmake_minimum_required(VERSION ${CONSUMER_MINIMUM})
project(consumer LANGUAGES CXX)
if(FIND_HGRAPH_FIRST)
    find_package(hgraph CONFIG REQUIRED)
    if(DEFINED AFTER_HGRAPH)
        include("${AFTER_HGRAPH}")
    endif()
endif()
if(OPTIONAL_HGLRT)
    if(DEFINED BEFORE_HGLRT)
        include("${BEFORE_HGLRT}")
    endif()
    set(said "")
    macro(note_targets when)
        foreach(target
                hglrt::hglrt hgraph::options hgraph::runtime hgraph::wiring hgraph::core
                fmt::fmt spdlog::spdlog spdlog::spdlog_header_only simdjson::simdjson Threads::Threads)
            if(TARGET ${target})
                string(APPEND said "${when} ${target}\n")
            endif()
        endforeach()
        if(TARGET simdjson::simdjson)
            get_property(version TARGET simdjson::simdjson PROPERTY _HGRAPH_SIMDJSON_VERSION)
            string(APPEND said "${when} simdjson-version-property [${version}]\n")
        endif()
        if(NOT hglrt_FOUND)
            string(APPEND said "${when} prefix-path [${CMAKE_PREFIX_PATH}]\n")
            foreach(package hgraph fmt spdlog simdjson)
                string(APPEND said "${when} ${package}_DIR [$CACHE{${package}_DIR}]\n")
            endforeach()
            file(GLOB_RECURSE redirects FOLLOW_SYMLINKS RELATIVE "${CMAKE_FIND_PACKAGE_REDIRECTS_DIR}"
                "${CMAKE_FIND_PACKAGE_REDIRECTS_DIR}/*")
            set(contents "")
            foreach(file IN LISTS redirects)
                file(SHA256 "${CMAKE_FIND_PACKAGE_REDIRECTS_DIR}/${file}" hash)
                string(APPEND contents " ${file}=${hash}")
            endforeach()
            string(APPEND said "${when} redirects [${contents}]\n")
            string(APPEND said "${when} flag [$CACHE{CONSUMER_FLAG}]\n")
            string(APPEND said "${when} captures [${CMAKE_MATCH_COUNT}|${CMAKE_MATCH_0}|\
${CMAKE_MATCH_1}|${CMAKE_MATCH_2}]\n")
        endif()
    endmacro()
    if(DEFINED CONSUMER_OLD_POLICY)
        cmake_policy(SET ${CONSUMER_OLD_POLICY} OLD)
    endif()
    note_targets(before)
    find_package(hglrt CONFIG QUIET ${HGLRT_ARGUMENTS})
    note_targets(defined)
    # Not compared with before: the consumer's own search for Threads may
    # cache it, and that stays done.
    string(APPEND said "cached Threads_DIR [$CACHE{Threads_DIR}]\n")
    file(GLOB threads_redirects RELATIVE "${CMAKE_FIND_PACKAGE_REDIRECTS_DIR}"
        "${CMAKE_FIND_PACKAGE_REDIRECTS_DIR}/threads-config*.cmake")
    string(APPEND said "after Threads [${Threads_DIR}|${Threads_CONFIG}|${Threads_CONSIDERED_CONFIGS}|\
${Threads_CONSIDERED_VERSIONS}|${Threads_VERSION}|${Threads_VERSION_COUNT}] redirects [${threads_redirects}]\n")
    # Which of these are bound to a variable, apart from a cache entry of
    # the name: the entry is changed for a moment to see which is read.
    set(normals "")
    foreach(variable Threads_DIR Threads_CONFIG Threads_VERSION Threads_VERSION_COUNT
            Threads_CONSIDERED_VERSIONS)
        set(read "${${variable}}")
        set(bound FALSE)
        if(NOT DEFINED ${variable})
        elseif(NOT DEFINED CACHE{${variable}})
            set(bound TRUE)
        else()
            set(entry "$CACHE{${variable}}")
            set_property(CACHE ${variable} PROPERTY VALUE "${entry}-probe")
            if(NOT "${${variable}}" STREQUAL "${entry}-probe")
                set(bound TRUE)
            endif()
            set_property(CACHE ${variable} PROPERTY VALUE "${entry}")
        endif()
        if(bound)
            string(APPEND normals " ${variable}=${read}")
        else()
            string(APPEND normals " ${variable}")
        endif()
    endforeach()
    string(APPEND said "normals [${normals} ]\n")
    if(hglrt_FOUND)
        string(APPEND said "found
")
    endif()
    file(WRITE "${CMAKE_BINARY_DIR}/said.txt" "${said}${hglrt_NOT_FOUND_MESSAGE}")
    return()
endif()
find_package(hglrt CONFIG REQUIRED)
# Again, as a second user of it in one project does.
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
        let fresh = format!("{kind}-fresh");
        bound(&fresh, package, &current, &[]);
        // And what it found links, and runs.
        let output = run(Command::new(&cmake).arg("--build").arg(root.join(&fresh)));
        succeeded(&fresh, output);
        let output = run(&mut Command::new(root.join(&fresh).join("use")));
        succeeded(&fresh, output);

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

        // NOCONFIG points to the recorded SDK. Check Release both with an
        // unlisted RELEASE location and with a mapping to OTHER. The recorded
        // mapping lists OTHER so CMake accepts it under CMP0200 NEW. The
        // foreign mapping leaves OTHER unlisted so only the map exposes it.
        let runtime_in = |sdk: &Path| {
            let library = format!("libhgraph_runtime{}", std::env::consts::DLL_SUFFIX);
            sdk.join("lib").join(library).display().to_string()
        };
        for shape in ["direct", "mapped"] {
            for (whose, sdk) in [("recorded", &current), ("other", &old)] {
                let taken = runtime_in(sdk);
                let configurations = match (shape, whose) {
                    ("mapped", "recorded") => "NOCONFIG;OTHER",
                    _ => "NOCONFIG",
                };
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
                     IMPORTED_CONFIGURATIONS \"{configurations}\"\n\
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
    let prepared = |fallback: bool, given: &[String], before: Option<&str>| {
        lookups.set(lookups.get() + 1);
        let build = format!("optional-{}", lookups.get());
        let mut extra = vec![
            "-DOPTIONAL_HGLRT=ON".to_string(),
            "-DFETCHCONTENT_FULLY_DISCONNECTED=ON".to_string(),
        ];
        extra.extend_from_slice(given);
        if fallback {
            extra.push(format!(
                "-DCMAKE_PREFIX_PATH={};{}",
                other_deps.display(),
                old.display()
            ));
        }
        if let Some(before) = before {
            let script = root.join(format!("{build}.cmake"));
            std::fs::write(&script, before).unwrap();
            extra.push(format!("-DBEFORE_HGLRT={}", script.display()));
        }
        (build, extra)
    };
    let optional_with = |fallback: bool, given: &[String], before: Option<&str>| {
        let (build, extra) = prepared(fallback, given, before);
        succeeded(&build, consumer(&build, &package, &extra));
        std::fs::read_to_string(root.join(build).join("said.txt")).unwrap()
    };
    let optional_after =
        |fallback: bool, before: Option<&str>| optional_with(fallback, &[], before);
    let optional = |fallback: bool| optional_after(fallback, None);
    // Untouched, it is found, so what refuses it below is what was done.
    let said = optional(false);
    assert!(
        said.contains("found\n") && said.contains("defined hglrt::hglrt\n"),
        "{said}"
    );
    // The consumer is refused, and is left exactly what it had: after
    // `before`, a script of its own, or with nothing of its own at all.
    let left_with =
        |what: &str, fallback: bool, given: &[String], before: Option<&str>, because: &str| {
            let said = optional_with(fallback, given, before);
            let line = format!("{what}, fallback {fallback}: {said}");
            let had = |when: &str| -> Vec<String> {
                said.lines()
                    .filter_map(|line| line.strip_prefix(when))
                    .map(str::to_string)
                    .collect()
            };
            assert!(!said.contains("found\n"), "{line}");
            assert_eq!(had("defined "), had("before "), "{line}");
            assert!(said.contains(because), "{line}");
        };
    let left_as = |what: &str, fallback: bool, before: Option<&str>, because: &str| {
        left_with(what, fallback, &[], before, because);
    };
    let left_nothing = |what: &str, because: &str| {
        for fallback in [false, true] {
            left_as(what, fallback, None, because);
        }
    };
    let left_unchanged =
        |what: &str, before: &str, because: &str| left_as(what, false, Some(before), because);
    // The lookup has begun to import when it goes wrong: though it is QUIET,
    // the configure stops there, saying what was expected, what there is and
    // what to do, and nothing of hglrt's is published.
    let stopped_with = |what: &str, given: &[String], before: &str, because: &str| {
        let (build, extra) = prepared(false, given, Some(before));
        let output = consumer(&build, &package, &extra);
        // CMake wraps a message's lines.
        let said = text(&output.stderr)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        assert!(!output.status.success(), "{what}: {said}");
        for part in [
            "hglrt stopped the configure.",
            because,
            "expected:",
            "actual:",
            "remedy:",
        ] {
            assert!(said.contains(part), "{what}: no `{part}` in: {said}");
        }
        let build = root.join(build);
        assert!(!build.join("said.txt").exists(), "{what}: it went on");
        let cache = std::fs::read_to_string(build.join("CMakeCache.txt")).unwrap();
        assert!(
            !cache.contains("package hglrt was built against"),
            "{what}: published"
        );
        said
    };
    let stopped = |what: &str, before: &str, because: &str| {
        stopped_with(what, &[], before, because);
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
        "fmt refusing its version",
        "/lib/cmake/fmt has another version file than the one hglrt was built against",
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

    // A consumer's own lookups of the recorded dependencies.
    let preload = |packages: &[&str]| -> String {
        packages
            .iter()
            .map(|package| {
                let directory = own_deps.join("lib/cmake").join(package);
                format!(
                    "find_package({package} CONFIG REQUIRED PATHS \"{}\" NO_DEFAULT_PATH)\n",
                    directory.display()
                )
            })
            .collect()
    };

    // The recorded prefix holding a dependency at another version, one its
    // own package takes: refused looked up afresh, and refused just the same
    // where the consumer has its targets from that prefix already.
    for (name, file, loaded) in [
        ("fmt", "fmt-config-version.cmake", &["fmt"][..]),
        (
            "spdlog",
            "spdlogConfigVersion.cmake",
            &["fmt", "spdlog"][..],
        ),
        (
            "simdjson",
            "simdjson-config-version.cmake",
            &["simdjson"][..],
        ),
    ] {
        let version = own_deps.join("lib/cmake").join(name).join(file);
        let recorded = std::fs::read(&version).unwrap();
        // At the recorded version, the same preloaded targets are taken.
        let said = optional_after(false, Some(&preload(loaded)));
        assert!(said.contains("found\n"), "{name} preloaded: {said}");
        std::fs::write(
            &version,
            "set(PACKAGE_VERSION 0.0.1)\nset(PACKAGE_VERSION_COMPATIBLE TRUE)\n\
             if(PACKAGE_FIND_VERSION STREQUAL PACKAGE_VERSION)\nset(PACKAGE_VERSION_EXACT TRUE)\nendif()\n",
        )
        .unwrap();
        let because = format!(
            "/lib/cmake/{name} has another version file than the one hglrt was built against"
        );
        left_nothing(&format!("{name} at 0.0.1"), &because);
        left_unchanged(
            &format!("{name} preloaded at 0.0.1"),
            &preload(loaded),
            &because,
        );
        std::fs::write(&version, recorded).unwrap();
    }

    let fmt_library = Path::new("lib").join(format!("libfmt{}", std::env::consts::DLL_SUFFIX));

    // A package redirect is taken ahead of any path, `NO_DEFAULT_PATH` or
    // not. One to the recorded package is taken, and one to other
    // dependencies stops the configure.
    let redirect = |prefix: &Path| {
        format!(
            "file(WRITE \"${{CMAKE_FIND_PACKAGE_REDIRECTS_DIR}}/fmt-config.cmake\"\n\
             \x20   [=[include(\"{0}/lib/cmake/fmt/fmt-config.cmake\")]=])\n\
             file(WRITE \"${{CMAKE_FIND_PACKAGE_REDIRECTS_DIR}}/fmt-config-version.cmake\"\n\
             \x20   [=[include(\"{0}/lib/cmake/fmt/fmt-config-version.cmake\")]=])\n",
            prefix.display()
        )
    };
    let said = optional_after(false, Some(&redirect(&own_deps)));
    assert!(said.contains("found\n"), "redirect to recorded: {said}");
    stopped(
        "redirect to other dependencies",
        &redirect(&other_deps),
        "fmt::fmt is imported as",
    );
    // So it does where the consumer has another dependency already.
    stopped(
        "redirect to other dependencies, simdjson preloaded",
        &format!("{}{}", preload(&["simdjson"]), redirect(&other_deps)),
        "fmt::fmt is imported as",
    );

    // The last dependency fails once fmt and spdlog have been imported: its
    // version file is as recorded, and its config file gives nothing.
    let config = own_deps.join("lib/cmake/simdjson/simdjson-config.cmake");
    let recorded = std::fs::read(&config).unwrap();
    std::fs::write(&config, "set(simdjson_FOUND FALSE)\n").unwrap();
    stopped(
        "simdjson giving nothing",
        "",
        "does not give simdjson::simdjson",
    );
    stopped(
        "simdjson giving nothing, fmt preloaded",
        &preload(&["fmt"]),
        "does not give simdjson::simdjson",
    );
    std::fs::write(&config, recorded).unwrap();

    // A redirect may import for the whole project: what it imports is
    // checked as any other.
    let global = format!(
        "file(WRITE \"${{CMAKE_FIND_PACKAGE_REDIRECTS_DIR}}/fmt-config.cmake\" [=[\n\
         add_library(fmt::fmt SHARED IMPORTED GLOBAL)\n\
         set_target_properties(fmt::fmt PROPERTIES IMPORTED_LOCATION \"{}\")\n\
         ]=])\n\
         file(WRITE \"${{CMAKE_FIND_PACKAGE_REDIRECTS_DIR}}/fmt-config-version.cmake\" [=[\n\
         set(PACKAGE_VERSION \"${{PACKAGE_FIND_VERSION}}\")\n\
         set(PACKAGE_VERSION_COMPATIBLE TRUE)\n\
         set(PACKAGE_VERSION_EXACT TRUE)\n\
         ]=])\n",
        other_deps.join(&fmt_library).display()
    );
    stopped(
        "redirect importing fmt globally",
        &global,
        "fmt::fmt is imported as",
    );

    // A redirect to the recorded package that may be included once in a
    // project is included by the consumer's lookup, for the first time.
    let once = format!(
        "file(WRITE \"${{CMAKE_FIND_PACKAGE_REDIRECTS_DIR}}/fmt-config.cmake\" [=[\n\
         include_guard(GLOBAL)\n\
         include(\"{0}/lib/cmake/fmt/fmt-config.cmake\")\n\
         ]=])\n\
         file(WRITE \"${{CMAKE_FIND_PACKAGE_REDIRECTS_DIR}}/fmt-config-version.cmake\"\n\
         \x20   [=[include(\"{0}/lib/cmake/fmt/fmt-config-version.cmake\")]=])\n",
        own_deps.display()
    );
    let said = optional_after(false, Some(&once));
    assert!(
        said.contains("found\n") && said.contains("defined fmt::fmt\n"),
        "guarded redirect: {said}"
    );

    // fmt the consumer found for itself, from a package since gone, its
    // library in the recorded `lib` and the recorded version file as it was.
    // It is refused by the version the consumer was given, and, where the
    // consumer found it in a function and was given none here, by its
    // library not being the recorded package's.
    let another = own_deps.join(format!(
        "lib/libfmt-another{}",
        std::env::consts::DLL_SUFFIX
    ));
    std::fs::copy(own_deps.join(&fmt_library), &another).unwrap();
    let found_as = |library: &Path, version: &str| {
        format!(
            "file(WRITE \"${{CMAKE_FIND_PACKAGE_REDIRECTS_DIR}}/fmt-config.cmake\" [=[\n\
             add_library(fmt::fmt SHARED IMPORTED)\n\
             set_target_properties(fmt::fmt PROPERTIES IMPORTED_LOCATION \"{}\")\n\
             ]=])\n\
             file(WRITE \"${{CMAKE_FIND_PACKAGE_REDIRECTS_DIR}}/fmt-config-version.cmake\" [=[\n\
             set(PACKAGE_VERSION {version})\n\
             set(PACKAGE_VERSION_COMPATIBLE TRUE)\n\
             ]=])\n\
             find_package(fmt CONFIG REQUIRED)\n\
             file(REMOVE \"${{CMAKE_FIND_PACKAGE_REDIRECTS_DIR}}/fmt-config.cmake\"\n\
             \x20   \"${{CMAKE_FIND_PACKAGE_REDIRECTS_DIR}}/fmt-config-version.cmake\")\n",
            library.display()
        )
    };
    let in_a_function =
        |script: &str| format!("function(find_it)\n{script}endfunction()\nfind_it()\n");
    left_unchanged(
        "fmt preloaded as 11.0.0, the recorded library",
        &found_as(&own_deps.join(&fmt_library), "11.0.0"),
        "fmt_VERSION is 11.0.0",
    );
    left_unchanged(
        "fmt preloaded as 11.0.0, another library",
        &found_as(&another, "11.0.0"),
        "fmt_VERSION is 11.0.0",
    );
    left_unchanged(
        "fmt preloaded in a function, another library",
        &in_a_function(&found_as(&another, "11.0.0")),
        "not the library the recorded package gives",
    );
    // The recorded packages found in a function are taken, though none of
    // the versions they gave is known here.
    let said = optional_after(
        false,
        Some(&in_a_function(&preload(&["fmt", "spdlog", "simdjson"]))),
    );
    assert!(
        said.contains("found\n"),
        "recorded dependencies preloaded in a function: {said}"
    );

    let all = ["fmt", "spdlog", "simdjson"];
    let disabled = |package: &str| format!("set(CMAKE_DISABLE_FIND_PACKAGE_{package} ON)\n");

    // A search the consumer has disabled is nothing to a dependency it has
    // already, and refuses one that would have to be searched for.
    let said = optional_after(
        false,
        Some(&format!("{}{}", preload(&all), disabled("fmt"))),
    );
    assert!(
        said.contains("found\n"),
        "fmt preloaded, its search disabled: {said}"
    );
    left_unchanged(
        "fmt's search disabled",
        &disabled("fmt"),
        "CMAKE_DISABLE_FIND_PACKAGE_fmt is set",
    );

    // Threads is looked for by the packages themselves: by hgraph's
    // whatever the consumer has, and as REQUIRED by spdlog's.
    // spdlog's package looks for fmt, whether or not the consumer has fmt's
    // target. Where spdlog will be looked for and no search has found fmt in
    // this scope, a disabled search for fmt is one that is needed.
    {
        let searched = root.join("threads-before-spdlog.txt");
        let _ = std::fs::remove_file(&searched);
        let threads = format!(
            "file(WRITE \"${{CMAKE_FIND_PACKAGE_REDIRECTS_DIR}}/threads-config.cmake\" [=[\n\
             file(WRITE \"{}\" searched)\nset(Threads_FOUND FALSE)\n]=])\n\
             file(WRITE \"${{CMAKE_FIND_PACKAGE_REDIRECTS_DIR}}/threads-config-version.cmake\" [=[\n\
             set(PACKAGE_VERSION 1)\nset(PACKAGE_VERSION_COMPATIBLE TRUE)\n]=])\n\
             set(CMAKE_FIND_PACKAGE_PREFER_CONFIG TRUE)\n",
            searched.display()
        );
        left_unchanged(
            "fmt preloaded in a function, its search disabled",
            &format!(
                "{threads}{}{}",
                in_a_function(&preload(&["fmt"])),
                disabled("fmt")
            ),
            "CMAKE_DISABLE_FIND_PACKAGE_fmt is set",
        );
        assert!(!searched.exists(), "Threads was searched for");
        let said = optional_after(
            false,
            Some(&format!(
                "{}{}",
                in_a_function(&preload(&["fmt", "spdlog"])),
                disabled("fmt")
            )),
        );
        assert!(
            said.contains("found\n"),
            "fmt and spdlog preloaded in a function, fmt's search disabled: {said}"
        );
    }
    left_unchanged("Threads' search disabled", &disabled("Threads"), "Threads");
    left_unchanged(
        "Threads' search disabled, dependencies preloaded in a function",
        &format!("{}{}", in_a_function(&preload(&all)), disabled("Threads")),
        "Threads",
    );
    let no_threads = root.join("no-threads");
    std::fs::create_dir(&no_threads).unwrap();
    std::fs::write(
        no_threads.join("FindThreads.cmake"),
        "set(Threads_FOUND FALSE)\n",
    )
    .unwrap();
    left_unchanged(
        "the consumer's own FindThreads finds none",
        &format!(
            "list(PREPEND CMAKE_MODULE_PATH \"{}\")\n",
            no_threads.display()
        ),
        "Threads",
    );

    // The version hgraph keeps on simdjson's target, from code of its that
    // the consumer ran in a function: the variable it was read from is gone.
    let kept_as = |version: &str| {
        let hgraph = guarded.join("lib/cmake/hgraph/HgraphNativeDependencies.cmake");
        in_a_function(&format!(
            "file(WRITE \"${{CMAKE_FIND_PACKAGE_REDIRECTS_DIR}}/simdjson-config.cmake\"\n\
             \x20   [=[include(\"{0}/lib/cmake/simdjson/simdjson-config.cmake\")]=])\n\
             file(WRITE \"${{CMAKE_FIND_PACKAGE_REDIRECTS_DIR}}/simdjson-config-version.cmake\" [=[\n\
             set(PACKAGE_VERSION {version})\n\
             set(PACKAGE_VERSION_COMPATIBLE TRUE)\n\
             ]=])\n\
             find_package(simdjson CONFIG REQUIRED)\n\
             file(REMOVE \"${{CMAKE_FIND_PACKAGE_REDIRECTS_DIR}}/simdjson-config.cmake\"\n\
             \x20   \"${{CMAKE_FIND_PACKAGE_REDIRECTS_DIR}}/simdjson-config-version.cmake\")\n\
             {1}include(\"{2}\")\n",
            own_deps.display(),
            preload(&["fmt", "spdlog"]),
            hgraph.display()
        ))
    };
    left_unchanged(
        "simdjson kept by hgraph as 99.0.0",
        &kept_as("99.0.0"),
        "_HGRAPH_SIMDJSON_VERSION is 99.0.0",
    );
    let simdjson_version =
        std::fs::read_to_string(own_deps.join("lib/cmake/simdjson/simdjson-config-version.cmake"))
            .unwrap();
    let simdjson_version = simdjson_version
        .split_once("set(PACKAGE_VERSION \"")
        .and_then(|(_, rest)| rest.split_once('"'))
        .expect("simdjson's version file says its version")
        .0;
    let said = optional_after(false, Some(&kept_as(simdjson_version)));
    assert!(
        said.contains("found\n"),
        "simdjson kept by hgraph at its recorded version: {said}"
    );

    // The consumer's redirect for `package`, with the recorded version file:
    // `config` is what its config file does, `@` standing for the recorded
    // one's inclusion.
    let redirected = |package: &str, config: &str| {
        let stem = own_deps.join(format!("lib/cmake/{package}/{package}-config"));
        let recorded = format!("include(\"{}.cmake\")", stem.display());
        format!(
            "file(WRITE \"${{CMAKE_FIND_PACKAGE_REDIRECTS_DIR}}/{package}-config.cmake\" [=[\n\
             {0}\n\
             ]=])\n\
             file(WRITE \"${{CMAKE_FIND_PACKAGE_REDIRECTS_DIR}}/{package}-config-version.cmake\"\n\
             \x20   [=[include(\"{1}-version.cmake\")]=])\n",
            config.replace('@', &recorded),
            stem.display()
        )
    };

    // A redirect may ask which languages the consumer builds, or anything
    // else of the consumer's. One that gives the recorded package in this
    // consumer is taken, and one that gives nothing in it stops the
    // configure.
    for (what, condition) in [
        ("C++ compiler", "CMAKE_CXX_COMPILER_LOADED"),
        ("variable", "CONSUMER_TAKES_FMT"),
    ] {
        let script = format!(
            "set(CONSUMER_TAKES_FMT ON)\n{}",
            redirected("fmt", &format!("if({condition})\n@\nendif()"))
        );
        let said = optional_after(false, Some(&script));
        assert!(
            said.contains("found\n"),
            "fmt redirect on the {what}: {said}"
        );
    }
    stopped(
        "simdjson redirect for a consumer without C++",
        &redirected("simdjson", "if(NOT CMAKE_CXX_COMPILER_LOADED)\n@\nendif()"),
        "does not give simdjson::simdjson",
    );
    stopped(
        "simdjson redirect for a consumer without the C++ language",
        &redirected(
            "simdjson",
            "get_property(languages GLOBAL PROPERTY ENABLED_LANGUAGES)\n\
             if(NOT \"CXX\" IN_LIST languages)\n@\nendif()",
        ),
        "does not give simdjson::simdjson",
    );

    // Threads is asked for once. The consumer's module here finds it the
    // first time and stops a configure that requires it again, as spdlog's
    // package does.
    let once_threads = root.join("once-threads");
    std::fs::create_dir(&once_threads).unwrap();
    std::fs::write(
        once_threads.join("FindThreads.cmake"),
        "get_property(asked GLOBAL PROPERTY consumer_asked_for_threads)\n\
         set_property(GLOBAL PROPERTY consumer_asked_for_threads TRUE)\n\
         if(asked)\nset(threads_again threads_again-NOTFOUND)\nelse()\nset(threads_again TRUE)\n\
         add_library(Threads::Threads INTERFACE IMPORTED)\nendif()\n\
         include(FindPackageHandleStandardArgs)\n\
         find_package_handle_standard_args(Threads REQUIRED_VARS threads_again)\n",
    )
    .unwrap();
    let said = optional_after(
        false,
        Some(&format!(
            "list(PREPEND CMAKE_MODULE_PATH \"{}\")\n",
            once_threads.display()
        )),
    );
    assert!(said.contains("found\n"), "Threads required again: {said}");

    // A redirect sees the consumer's module path, Threads being asked once
    // all the same. hglrt's redirect for Threads is gone after it, and the
    // consumer's Threads_DIR and Threads_ variables are as they were, under
    // CMP0126 NEW and unset (#1838).
    let sentinel = format!(
        "set(CMAKE_MODULE_PATH sentinel)\nset(Threads_DIR normal)\n\
         set(Threads_CONSIDERED_VERSIONS kept)\n{}",
        redirected(
            "fmt",
            "if(\"${CMAKE_MODULE_PATH}\" STREQUAL \"sentinel\")\n@\nendif()"
        )
    );
    for given in [vec![], vec!["-DCONSUMER_MINIMUM=3.20".to_string()]] {
        let said = optional_with(false, &given, Some(&sentinel));
        for part in [
            "found\n",
            "cached Threads_DIR []\n",
            "after Threads [normal|||kept||] redirects []\n",
        ] {
            assert!(
                said.contains(part),
                "fmt redirect on the consumer's module path, {given:?}: no `{part}` in {said}"
            );
        }
    }
    // A config file of the consumer's that answers its search answers each
    // search: no redirect of hglrt's is put ahead of it.
    let config_threads = root.join("config-threads");
    let config_ran = root.join("config-threads.txt");
    let _ = std::fs::remove_file(&config_ran);
    std::fs::create_dir(&config_threads).unwrap();
    std::fs::write(
        config_threads.join("ThreadsConfig.cmake"),
        format!(
            "file(APPEND \"{}\" \"ran\\n\")\n\
             if(NOT TARGET Threads::Threads)\nadd_library(Threads::Threads INTERFACE IMPORTED)\nendif()\n",
            config_ran.display()
        ),
    )
    .unwrap();
    let said = optional_after(
        false,
        Some(&format!(
            "set(CMAKE_FIND_PACKAGE_PREFER_CONFIG TRUE)\n\
             set(Threads_DIR \"{}\" CACHE PATH \"\")\n",
            config_threads.display()
        )),
    );
    let config = config_threads.join("ThreadsConfig.cmake");
    assert!(
        said.contains("found\n")
            && said.contains(&format!("|{}|", config.display()))
            && said.contains("redirects []\n"),
        "Threads from the consumer's config file: {said}"
    );
    let ran = std::fs::read_to_string(&config_ran).unwrap();
    assert!(
        ran.lines().count() > 1,
        "the consumer's config file answered {} search(es): {said}",
        ran.lines().count()
    );
    // With a module of the consumer's on that path, a redirect that asks
    // for Threads again is answered as the consumer was, once.
    let said = optional_after(
        false,
        Some(&format!(
            "list(PREPEND CMAKE_MODULE_PATH \"{0}\")\n{1}",
            once_threads.display(),
            redirected(
                "fmt",
                &format!(
                    "if(\"${{CMAKE_MODULE_PATH}}\" STREQUAL \"{}\")\n@\nendif()\n\
                     find_package(Threads REQUIRED)",
                    once_threads.display()
                )
            )
        )),
    );
    assert!(
        said.contains("found\n"),
        "fmt redirect asking for Threads, on the consumer's module: {said}"
    );

    // The recorded simdjson, saying it is another once it is loaded.
    stopped(
        "simdjson redirect saying 99.0.0",
        &redirected("simdjson", "@\nset(simdjson_VERSION 99.0.0)"),
        "simdjson_VERSION is 99.0.0",
    );

    // The recorded hgraph, its libraries as they are and its headers another
    // SDK's: redirected so, or with the recorded `include` now a link.
    let hgraph_config = guarded.join("lib/cmake/hgraph/hgraphConfig.cmake");
    let other_headers = |property: &str| {
        format!(
            "file(WRITE \"${{CMAKE_FIND_PACKAGE_REDIRECTS_DIR}}/hgraph-config.cmake\" [=[\n\
             include(\"{}\")\n\
             set_property(TARGET hgraph::options PROPERTY {property} \"{}\")\n\
             ]=])\n",
            hgraph_config.display(),
            old.join("include").display()
        )
    };
    stopped(
        "hgraph redirect with other headers",
        &other_headers("INTERFACE_INCLUDE_DIRECTORIES"),
        "hgraph::options gives headers",
    );
    stopped(
        "hgraph redirect with other system headers",
        &other_headers("INTERFACE_SYSTEM_INCLUDE_DIRECTORIES"),
        "hgraph::options gives headers",
    );
    for (prefix, other) in [(&guarded, &old), (&own_deps, &other_deps)] {
        let away = root.join("include-away");
        std::fs::rename(prefix.join("include"), &away).unwrap();
        std::os::unix::fs::symlink(other.join("include"), prefix.join("include")).unwrap();
        left_nothing(
            &format!("{}/include", prefix.display()),
            "/include now resolves to",
        );
        std::fs::remove_file(prefix.join("include")).unwrap();
        std::fs::rename(&away, prefix.join("include")).unwrap();
    }

    // hglrt has no components. One that is required refuses it before
    // anything is loaded or written, and one that is optional does not.
    left_unchanged(
        "a required component",
        "set(HGLRT_ARGUMENTS COMPONENTS nonesuch)\n",
        "it has no components, and nonesuch is required",
    );
    let said = optional_after(
        false,
        Some("set(HGLRT_ARGUMENTS OPTIONAL_COMPONENTS nonesuch)\n"),
    );
    assert!(said.contains("found\n"), "an optional component: {said}");

    // A cache entry of the consumer's is one to a redirect, and a variable
    // of its is not.
    let cached = "set(CONSUMER_HAS_SDK ON CACHE BOOL \"\")\n";
    let without_entry = "if(NOT DEFINED CACHE{CONSUMER_HAS_SDK})\n@\nendif()";
    stopped(
        "simdjson redirect for a consumer without the cache entry",
        &format!("{cached}{}", redirected("simdjson", without_entry)),
        "does not give simdjson::simdjson",
    );
    for (what, script) in [
        (
            "fmt redirect for a consumer with the cache entry",
            format!(
                "{cached}{}",
                redirected("fmt", "if(DEFINED CACHE{CONSUMER_HAS_SDK})\n@\nendif()")
            ),
        ),
        (
            "simdjson redirect, the setting a normal variable",
            format!(
                "set(CONSUMER_HAS_SDK ON)\n{}",
                redirected("simdjson", without_entry)
            ),
        ),
        (
            "fmt redirect for a variable over a cache entry",
            format!(
                "{cached}set(CONSUMER_HAS_SDK OFF)\n{}",
                redirected(
                    "fmt",
                    "if(NOT CONSUMER_HAS_SDK AND \"$CACHE{CONSUMER_HAS_SDK}\")\n@\nendif()"
                )
            ),
        ),
    ] {
        let said = optional_after(false, Some(&script));
        assert!(said.contains("found\n"), "{what}: {said}");
    }

    // The consumer's preference between modules and config files is its own.
    let prefers = "set(CMAKE_FIND_PACKAGE_PREFER_CONFIG TRUE)\n";
    let said = optional_after(
        false,
        Some(&format!(
            "{prefers}{}",
            redirected("fmt", "if(CMAKE_FIND_PACKAGE_PREFER_CONFIG)\n@\nendif()")
        )),
    );
    assert!(
        said.contains("found\n"),
        "fmt redirect on the preference: {said}"
    );
    stopped(
        "simdjson redirect without the preference",
        &format!(
            "{prefers}{}",
            redirected(
                "simdjson",
                "if(NOT CMAKE_FIND_PACKAGE_PREFER_CONFIG)\n@\nendif()"
            )
        ),
        "does not give simdjson::simdjson",
    );

    // A redirect for Threads answers ahead of any module, each time Threads
    // is asked for.
    let threads_redirect = |config: &str| {
        format!(
            "file(WRITE \"${{CMAKE_FIND_PACKAGE_REDIRECTS_DIR}}/threads-config.cmake\" [=[\n\
             {config}\
             ]=])\n"
        )
    };
    let gives_threads = "if(NOT TARGET Threads::Threads)\n\
                         add_library(Threads::Threads INTERFACE IMPORTED)\nendif()\n\
                         set(Threads_FOUND TRUE)\n";
    // One that fails a later lookup which requires it, as spdlog's package
    // does, fails after the imports have begun, and CMake's own error for a
    // required package stops the configure.
    let second = threads_redirect(&format!(
        "get_property(asked GLOBAL PROPERTY consumer_asked_for_threads)\n\
         set_property(GLOBAL PROPERTY consumer_asked_for_threads TRUE)\n\
         if(asked AND Threads_FIND_REQUIRED)\nset(Threads_FOUND FALSE)\nelse()\n{gives_threads}endif()\n"
    ));
    let (build, extra) = prepared(false, &[], Some(&second));
    let output = consumer(&build, &package, &extra);
    assert!(
        !output.status.success() && text(&output.stderr).contains("Threads"),
        "Threads redirect refusing a second lookup: {}",
        text(&output.stderr)
    );
    assert!(!root.join(&build).join("said.txt").exists());
    left_unchanged(
        "Threads redirect finding none",
        &threads_redirect("set(Threads_FOUND FALSE)\n"),
        "Threads",
    );
    let said = optional_after(false, Some(&threads_redirect(gives_threads)));
    assert!(said.contains("found\n"), "Threads redirect: {said}");

    // Threads_CONFIG is the consumer's search's where that search set or
    // unset it, and the consumer's own where it did neither: a variable and
    // a cache entry of the name are told apart (#1838). A config search that
    // does not answer unsets it, ahead of a module or alone.
    let stale_config = "set(Threads_CONFIG stale)\n";
    for (what, script, found) in [
        (
            "config search before a module",
            format!("set(CMAKE_FIND_PACKAGE_PREFER_CONFIG TRUE)\n{stale_config}"),
            true,
        ),
        (
            "Threads redirect finding none",
            format!(
                "{stale_config}{}",
                threads_redirect("set(Threads_FOUND FALSE)\n")
            ),
            false,
        ),
    ] {
        let said = optional_after(false, Some(&script));
        assert!(
            said.contains("found\n") == found && said.contains(" Threads_CONFIG "),
            "Threads_CONFIG after a {what}: {said}"
        );
    }
    // A cache entry that names a config file does not say that one
    // answered: the module answers, once, and the entry is read after.
    let said = optional_after(
        false,
        Some(&format!(
            "set(Threads_CONFIG /stale/ThreadsConfig.cmake CACHE FILEPATH \"\")\n\
             list(PREPEND CMAKE_MODULE_PATH \"{}\")\n",
            once_threads.display()
        )),
    );
    assert!(
        said.contains("found\n")
            && said.contains("|/stale/ThreadsConfig.cmake|")
            && said.contains(" Threads_CONFIG "),
        "a cached Threads_CONFIG, the consumer's module answering: {said}"
    );
    // A variable beside an empty entry stays.
    let said = optional_after(
        false,
        Some("set(Threads_CONFIG \"\" CACHE FILEPATH \"\")\nset(Threads_CONFIG kept)\n"),
    );
    assert!(
        said.contains("found\n") && said.contains(" Threads_CONFIG=kept "),
        "Threads_CONFIG beside an empty cache entry: {said}"
    );
    // A variable alike to its cache entry, which the import may unbind, is
    // bound again, and a cache entry alone is left alone, under CMP0126 NEW
    // and unset.
    let alike_and_alone = "set(Threads_DIR same CACHE PATH \"\")\nset(Threads_DIR same)\n\
                           set(Threads_VERSION 1.0 CACHE STRING \"\")\nset(Threads_VERSION 1.0)\n\
                           set(Threads_VERSION_COUNT 3 CACHE STRING \"\")\n\
                           set(Threads_CONSIDERED_VERSIONS listed CACHE STRING \"\")\n";
    for given in [vec![], vec!["-DCONSUMER_MINIMUM=3.20".to_string()]] {
        let said = optional_with(false, &given, Some(alike_and_alone));
        for part in [
            "found\n",
            "cached Threads_DIR [same]\n",
            "normals [ Threads_DIR=same Threads_CONFIG Threads_VERSION=1.0 Threads_VERSION_COUNT \
             Threads_CONSIDERED_VERSIONS ]\n",
        ] {
            assert!(
                said.contains(part),
                "Threads_ variables alike to and apart from their cache entries, {given:?}: \
                 no `{part}` in {said}"
            );
        }
    }

    // A name may be bound to a variable and a cache entry at once, to the
    // same value or not. What a redirect then reads, also after it has
    // written the cache entry, is what it reads in the consumer, under the
    // consumer's policy.
    let flag = |cache: &str, variable: &str| {
        format!("set(CONSUMER_FLAG {cache} CACHE BOOL \"\")\nset(CONSUMER_FLAG {variable})\n")
    };
    let turns_off = |condition: &str| {
        format!("set(CONSUMER_FLAG OFF CACHE BOOL \"\" FORCE)\nif({condition})\n@\nendif()")
    };
    stopped(
        "simdjson redirect behind a variable equal to its cache entry",
        &format!(
            "{}{}",
            flag("ON", "ON"),
            redirected("simdjson", &turns_off("NOT CONSUMER_FLAG"))
        ),
        "does not give simdjson::simdjson",
    );
    for (what, script) in [
        (
            "fmt redirect behind a variable equal to its cache entry",
            format!(
                "{}{}",
                flag("ON", "ON"),
                redirected("fmt", &turns_off("CONSUMER_FLAG"))
            ),
        ),
        (
            "fmt redirect under CMP0126 OLD",
            format!(
                "set(CONSUMER_OLD_POLICY CMP0126)\n{}{}",
                flag("OFF", "ON"),
                redirected("fmt", &turns_off("NOT CONSUMER_FLAG"))
            ),
        ),
    ] {
        let said = optional_after(false, Some(&script));
        assert!(said.contains("found\n"), "{what}: {said}");
    }

    // No name the package uses for itself is bound to a redirect, and one
    // the consumer uses is bound to what the consumer bound it to.
    let names = [
        "cache",
        "variables",
        "from",
        "to",
        "modules",
        "wrong",
        "found",
    ];
    let all_retained = names
        .map(|name| format!("\"${{{name}}}\" STREQUAL \"retained\""))
        .join(" AND ");
    let said = optional_after(
        false,
        Some(&format!(
            "{}{}",
            names.map(|name| format!("set({name} retained)\n")).concat(),
            redirected("fmt", &format!("if({all_retained})\n@\nendif()"))
        )),
    );
    assert!(
        said.contains("found\n"),
        "fmt redirect on the consumer's names: {said}"
    );
    let any_defined = names.map(|name| format!("DEFINED {name}")).join(" OR ");
    stopped(
        "simdjson redirect on names the consumer has not bound",
        &redirected("simdjson", &format!("if({any_defined})\n@\nendif()")),
        "does not give simdjson::simdjson",
    );

    // A Threads redirect may answer with CMake's own module, the first time
    // it is asked as any other.
    let said = optional_after(
        false,
        Some(&threads_redirect(
            "include(FindThreads)\nif(NOT CMAKE_USE_PTHREADS_INIT)\nset(Threads_FOUND FALSE)\nendif()\n",
        )),
    );
    assert!(
        said.contains("found\n"),
        "Threads redirect through FindThreads: {said}"
    );

    // A hook that records where it ran.
    let records = root.join("language-setup.txt");
    let hook = root.join("language-setup.cmake");
    std::fs::write(
        &hook,
        format!(
            "file(APPEND \"{}\" \"${{CMAKE_BINARY_DIR}}\\n\")\n",
            records.display()
        ),
    )
    .unwrap();

    // A policy the consumer has not set is not set for a redirect either:
    // under an unset CMP0126, writing a cache entry unbinds the variable.
    let older = ["-DCONSUMER_MINIMUM=3.20".to_string()];
    stopped_with(
        "simdjson redirect under an unset CMP0126",
        &older,
        &format!(
            "{}{}",
            flag("ON", "ON"),
            redirected("simdjson", &turns_off("CONSUMER_FLAG"))
        ),
        "does not give simdjson::simdjson",
    );
    let said = optional_with(
        false,
        &older,
        Some(&format!(
            "{}{}",
            flag("ON", "ON"),
            redirected("fmt", &turns_off("NOT CONSUMER_FLAG"))
        )),
    );
    assert!(
        said.contains("found\n"),
        "fmt redirect under an unset CMP0126: {said}"
    );

    // The captures of the consumer's last match are its own. They flow
    // through the lookup as through any: the first search for Threads reads
    // them, what it leaves is what fmt's redirect reads, and a refusal leaves
    // the consumer's.
    let matched = "string(REGEX MATCH \"(review)-(match)\" unused \"review-match\")\n";
    let reads = |capture: &str| {
        redirected(
            "fmt",
            &format!("if(\"${{CMAKE_MATCH_1}}\" STREQUAL \"{capture}\")\n@\nendif()"),
        )
    };
    let reads_other_than = |capture: &str| {
        redirected(
            "fmt",
            &format!("if(NOT \"${{CMAKE_MATCH_1}}\" STREQUAL \"{capture}\")\n@\nendif()"),
        )
    };
    let threads_matching = threads_redirect(&format!(
        "if(NOT TARGET Threads::Threads)\nstring(REGEX MATCH \"(threads)\" unused \"threads\")\nendif()\n\
         {gives_threads}"
    ));
    // A module that finds Threads once, fails a second search that requires
    // it, and leaves a capture.
    let matching_threads = root.join("matching-threads");
    std::fs::create_dir(&matching_threads).unwrap();
    std::fs::write(
        matching_threads.join("FindThreads.cmake"),
        "get_property(asked GLOBAL PROPERTY consumer_asked_for_threads)\n\
         set_property(GLOBAL PROPERTY consumer_asked_for_threads TRUE)\n\
         if(asked)\nset(threads_again threads_again-NOTFOUND)\nelse()\nset(threads_again TRUE)\n\
         add_library(Threads::Threads INTERFACE IMPORTED)\nendif()\n\
         include(FindPackageHandleStandardArgs)\n\
         find_package_handle_standard_args(Threads REQUIRED_VARS threads_again)\n\
         string(REGEX MATCH \"(module)\" unused \"module\")\n",
    )
    .unwrap();
    let module_matching = format!(
        "list(PREPEND CMAKE_MODULE_PATH \"{}\")\n",
        matching_threads.display()
    );
    for (what, script) in [
        (
            "a capture through a Threads redirect that matches nothing",
            format!(
                "{matched}{}{}",
                threads_redirect(gives_threads),
                reads("review")
            ),
        ),
        (
            "the consumer's capture in the first Threads search",
            format!(
                "{matched}{}",
                threads_redirect(&format!(
                    "if(TARGET Threads::Threads OR \"${{CMAKE_MATCH_1}}\" STREQUAL \"review\")\n\
                     {gives_threads}else()\nset(Threads_FOUND FALSE)\nendif()\n"
                ))
            ),
        ),
        (
            "a Threads redirect's capture",
            format!("{matched}{threads_matching}{}", reads("threads")),
        ),
        (
            "a single Threads module's capture",
            format!("{matched}{module_matching}{}", reads("module")),
        ),
        (
            "a Threads redirect's capture, ahead of a module",
            format!(
                "{matched}{module_matching}{threads_matching}{}",
                reads("threads")
            ),
        ),
    ] {
        let said = optional_after(false, Some(&script));
        assert!(said.contains("found\n"), "{what}: {said}");
    }
    for (what, script) in [
        (
            "fmt declining a Threads redirect's capture",
            format!("{matched}{threads_matching}{}", reads_other_than("threads")),
        ),
        (
            "fmt declining a single Threads module's capture",
            format!("{matched}{module_matching}{}", reads_other_than("module")),
        ),
        (
            "fmt declining a Threads redirect's capture, ahead of a module",
            format!(
                "{matched}{module_matching}{threads_matching}{}",
                reads_other_than("threads")
            ),
        ),
    ] {
        stopped(what, &script, "does not give fmt::fmt");
    }
    left_unchanged(
        "captures through a refusal at Threads",
        &format!(
            "{matched}{}",
            threads_redirect(
                "string(REGEX MATCH \"(other)\" unused \"other\")\nset(Threads_FOUND FALSE)\n"
            )
        ),
        "Threads, which hgraph's package asks for, is not found",
    );
    left_unchanged(
        "captures through a refusal by looking",
        &format!("{matched}set(HGLRT_ARGUMENTS COMPONENTS nonesuch)\n"),
        "it has no components",
    );

    // A hook into language setup is bound for the first search for Threads
    // as for any other.
    let empty_hook = root.join("empty-hook.cmake");
    std::fs::write(&empty_hook, "").unwrap();
    let hooked = format!(
        "set(CMAKE_USER_MAKE_RULES_OVERRIDE \"{}\")\n",
        empty_hook.display()
    );
    let said = optional_after(
        false,
        Some(&format!(
            "{hooked}{}",
            threads_redirect(&format!(
                "if(DEFINED CMAKE_USER_MAKE_RULES_OVERRIDE)\n{gives_threads}\
                 else()\nset(Threads_FOUND FALSE)\nendif()\n"
            ))
        )),
    );
    assert!(
        said.contains("found\n"),
        "Threads redirect requiring a hook: {said}"
    );
    stopped(
        "simdjson redirect declining what a Threads redirect saw",
        &format!(
            "{hooked}{}{}",
            threads_redirect(&format!(
                "if(NOT TARGET Threads::Threads AND DEFINED CMAKE_USER_MAKE_RULES_OVERRIDE)\n\
                 set(CONSUMER_SAW_HOOK TRUE)\nendif()\n\
                 {gives_threads}"
            )),
            redirected("simdjson", "if(NOT CONSUMER_SAW_HOOK)\n@\nendif()")
        ),
        "does not give simdjson::simdjson",
    );

    // A command a redirect runs is CMake's own, with the arguments it was
    // given: one that looks like a toolchain file, one holding a list
    // separator and an empty one among them.
    let echoed = "execute_process(COMMAND \"${CMAKE_COMMAND}\" -E echo \"-DCMAKE_TOOLCHAIN_FILE=probe\" \"first;second\" \"\" last\n\
                  OUTPUT_VARIABLE echoed OUTPUT_STRIP_TRAILING_WHITESPACE)\n\
                  set(expected \"-DCMAKE_TOOLCHAIN_FILE=probe first;second  last\")\n";
    let said = optional_after(
        false,
        Some(&redirected(
            "simdjson",
            &format!("{echoed}if(\"${{echoed}}\" STREQUAL \"${{expected}}\")\n@\nendif()"),
        )),
    );
    assert!(said.contains("found\n"), "a redirect's own command: {said}");
    stopped(
        "a redirect declining its own command's output",
        &redirected(
            "simdjson",
            &format!("{echoed}if(NOT \"${{echoed}}\" STREQUAL \"${{expected}}\")\n@\nendif()"),
        ),
        "does not give simdjson::simdjson",
    );

    // What a redirect itself compiles, enables or configures runs the
    // consumer's hooks, as it does for any package. Each way in is taken
    // twice: by a redirect that then gives the package, and by one that then
    // gives nothing, which stops the configure.
    let nested = root.join("nested-project");
    std::fs::create_dir(&nested).unwrap();
    std::fs::write(
        nested.join("CMakeLists.txt"),
        "project(nested DESCRIPTION \"first;second\" LANGUAGES NONE)\n\
         if(NOT PROJECT_DESCRIPTION STREQUAL \"first;second\")\nmessage(FATAL_ERROR \"description\")\nendif()\n",
    )
    .unwrap();
    let source_file =
        "file(WRITE \"${CMAKE_BINARY_DIR}/probe.cpp\" \"int main() { return 0; }\\n\")\n";
    let make_rules = format!(
        "set(CMAKE_USER_MAKE_RULES_OVERRIDE \"{}\" CACHE FILEPATH \"\")\n",
        hook.display()
    );
    let project_include = format!("set(CMAKE_PROJECT_INCLUDE \"{}\")\n", hook.display());
    let toolchain = [format!("-DCMAKE_TOOLCHAIN_FILE={}", hook.display())];
    let entries: [(&str, &[String], &str, String); 7] = [
        (
            "try_compile given the hook in CMAKE_FLAGS",
            &[],
            &make_rules,
            format!(
                "{source_file}try_compile(probed \"${{CMAKE_BINARY_DIR}}/probe\" \"${{CMAKE_BINARY_DIR}}/probe.cpp\"\n\
                 CMAKE_FLAGS \"-DCMAKE_USER_MAKE_RULES_OVERRIDE:FILEPATH=${{CMAKE_USER_MAKE_RULES_OVERRIDE}}\")\n\
                 if(NOT probed)\nmessage(FATAL_ERROR \"try_compile\")\nendif()"
            ),
        ),
        (
            "a project configured by hand",
            &[],
            &project_include,
            format!(
                "execute_process(COMMAND \"${{CMAKE_COMMAND}}\" -S \"{}\" -B \"${{CMAKE_BINARY_DIR}}/by-hand\"\n\
                 -G \"${{CMAKE_GENERATOR}}\" \"-DCMAKE_MAKE_PROGRAM=${{CMAKE_MAKE_PROGRAM}}\"\n\
                 \"-DCMAKE_PROJECT_INCLUDE=${{CMAKE_PROJECT_INCLUDE}}\" RESULT_VARIABLE configured OUTPUT_QUIET)\n\
                 if(NOT configured STREQUAL \"0\")\nmessage(FATAL_ERROR \"by hand\")\nendif()",
                nested.display()
            ),
        ),
        (
            "try_compile",
            &[],
            &make_rules,
            format!(
                "{source_file}try_compile(probed \"${{CMAKE_BINARY_DIR}}/probe\" \"${{CMAKE_BINARY_DIR}}/probe.cpp\"\n\
                 OUTPUT_VARIABLE said_by_it)\n\
                 if(NOT probed OR \"${{said_by_it}}\" STREQUAL \"\")\nmessage(FATAL_ERROR \"try_compile\")\nendif()"
            ),
        ),
        (
            "try_run",
            &[],
            &make_rules,
            format!(
                "{source_file}try_run(ran built \"${{CMAKE_BINARY_DIR}}/probe\" \"${{CMAKE_BINARY_DIR}}/probe.cpp\")\n\
                 if(NOT built OR NOT \"${{ran}}\" STREQUAL \"0\")\nmessage(FATAL_ERROR \"try_run\")\nendif()"
            ),
        ),
        (
            "enable_language",
            &[],
            &make_rules,
            "enable_language(C)\nif(NOT CMAKE_C_COMPILER_LOADED)\nmessage(FATAL_ERROR \"enable_language\")\nendif()"
                .to_string(),
        ),
        (
            "a nested project",
            &[],
            &project_include,
            format!(
                "add_subdirectory(\"{}\" \"${{CMAKE_BINARY_DIR}}/nested-project\")",
                nested.display()
            ),
        ),
        (
            "check_language",
            &toolchain,
            "",
            "include(CheckLanguage)\ncheck_language(C)\n\
             if(NOT CMAKE_C_COMPILER)\nmessage(FATAL_ERROR \"check_language\")\nendif()"
                .to_string(),
        ),
    ];
    for (entry, given, setting, act) in &entries {
        let _ = std::fs::remove_file(&records);
        let gives = format!("{setting}{}", redirected("simdjson", &format!("{act}\n@")));
        let said = optional_with(false, given, Some(&gives));
        assert!(said.contains("found\n"), "{entry}, then found: {said}");
        let recorded = std::fs::read_to_string(&records).unwrap_or_default();
        assert!(!recorded.is_empty(), "{entry}: the hook did not run");
        let _ = std::fs::remove_file(&records);
        let refuses = format!(
            "{setting}{}",
            redirected("simdjson", &format!("{act}\nset(simdjson_FOUND FALSE)"))
        );
        stopped_with(
            &format!("{entry}, then stopped"),
            given,
            &refuses,
            "does not give simdjson::simdjson",
        );
        assert!(
            records.exists(),
            "{entry}, then stopped: the hook did not run"
        );
    }

    // What a redirect finds where a hook is involved is what the consumer's
    // project gives it: the hook is the consumer's file, run as it is. Each
    // is taken twice: by a redirect that gives the package on that answer,
    // and by one that gives it on the other answer and so stops.
    let records_setup = format!(
        "file(APPEND \"{}\" \"${{CMAKE_BINARY_DIR}}\\n\")\n",
        records.display()
    );
    let flags_hook = root.join("flags-hook.cmake");
    std::fs::write(
        &flags_hook,
        format!("string(APPEND CMAKE_CXX_FLAGS_INIT \" -DHOOK_CAN_COMPILE=1\")\n{records_setup}"),
    )
    .unwrap();
    // A source file's `try_compile` is given the consumer's flags, so this
    // one is a rule.
    let rule_hook = root.join("rule-hook.cmake");
    std::fs::write(
        &rule_hook,
        format!(
            "set(CMAKE_CXX_COMPILE_OBJECT\n\
             \"<CMAKE_CXX_COMPILER> -DHOOK_CAN_COMPILE=1 <DEFINES> <INCLUDES> <FLAGS> -o <OBJECT> -c <SOURCE>\")\n\
             {records_setup}"
        ),
    )
    .unwrap();
    let definitions_hook = root.join("definitions-hook.cmake");
    std::fs::write(
        &definitions_hook,
        format!("add_compile_definitions(HOOK_CAN_COMPILE=1)\n{records_setup}"),
    )
    .unwrap();
    let separated_hook = root.join("first;second.cmake");
    std::fs::write(&separated_hook, &records_setup).unwrap();
    // A flag that only a command's output gives.
    let command_hook = root.join("command-hook.cmake");
    std::fs::write(
        &command_hook,
        format!(
            "execute_process(COMMAND \"${{CMAKE_COMMAND}}\" -E echo -DHOOK_CAN_COMPILE=1\n\
             OUTPUT_VARIABLE flag OUTPUT_STRIP_TRAILING_WHITESPACE)\n\
             string(APPEND CMAKE_CXX_FLAGS_INIT \" ${{flag}}\")\n{records_setup}"
        ),
    )
    .unwrap();
    // Text of a hook's that reads as a command.
    let literal_hook = root.join("literal-hook.cmake");
    std::fs::write(
        &literal_hook,
        format!(
            "set(HOOK_TEXT \"execute_process(\")\n\
             if(HOOK_TEXT STREQUAL \"execute_process(\")\n\
             string(APPEND CMAKE_CXX_FLAGS_INIT \" -DHOOK_CAN_COMPILE=1\")\nendif()\n{records_setup}"
        ),
    )
    .unwrap();
    // The flag and the record both from a file the hook includes.
    let including_hook = root.join("including-hook.cmake");
    std::fs::write(
        &including_hook,
        "include(\"${CMAKE_CURRENT_LIST_DIR}/flags-hook.cmake\")\n",
    )
    .unwrap();
    // A file that is no hook, beside one and named after it.
    let beside = root.join("language-setup.cmake.settings");
    std::fs::write(&beside, "").unwrap();
    let probe = root.join("probe-project");
    std::fs::create_dir(&probe).unwrap();
    let needs_hook = "#ifndef HOOK_CAN_COMPILE\n#error \"without the hook\"\n#endif\n";
    std::fs::write(
        probe.join("CMakeLists.txt"),
        "cmake_minimum_required(VERSION 3.25)\nproject(probe LANGUAGES CXX)\n\
         add_library(probe STATIC probe.cpp)\n",
    )
    .unwrap();
    std::fs::write(
        probe.join("probe.cpp"),
        format!("{needs_hook}int probed() {{ return 0; }}\n"),
    )
    .unwrap();
    std::fs::write(
        probe.join("main.cpp"),
        format!("{needs_hook}int main() {{ return 0; }}\n"),
    )
    .unwrap();
    let project_compiles = |name: &str, kind: &str| {
        format!(
            "try_compile(compiled PROJECT probe SOURCE_DIR \"{}\"\n\
             BINARY_DIR \"${{CMAKE_BINARY_DIR}}/probe-project\"\n\
             CMAKE_FLAGS \"-D{name}:{kind}=${{{name}}}\")",
            probe.display()
        )
    };
    let included = |path: &Path| format!("set(CMAKE_PROJECT_INCLUDE \"{}\")\n", path.display());
    let rules = |path: &Path| {
        format!(
            "set(CMAKE_USER_MAKE_RULES_OVERRIDE \"{}\" CACHE FILEPATH \"\")\n",
            path.display()
        )
    };
    // What is set, what the redirect does, what it then finds to be so, and
    // whether the hook runs in the consumer's project.
    let answers: [(&str, String, String, String, bool); 14] = [
        (
            "make-rule flags from a command's output",
            rules(&command_hook),
            project_compiles("CMAKE_USER_MAKE_RULES_OVERRIDE", "FILEPATH"),
            "compiled".to_string(),
            true,
        ),
        (
            "literal text of a hook's",
            rules(&literal_hook),
            project_compiles("CMAKE_USER_MAKE_RULES_OVERRIDE", "FILEPATH"),
            "compiled".to_string(),
            true,
        ),
        (
            "a file a hook includes",
            rules(&including_hook),
            project_compiles("CMAKE_USER_MAKE_RULES_OVERRIDE", "FILEPATH"),
            "compiled".to_string(),
            true,
        ),
        (
            "a file beside a hook, named by a variable",
            format!(
                "{}set(consumer_settings \"{}\")\n",
                included(&hook),
                beside.display()
            ),
            String::new(),
            "EXISTS \"${consumer_settings}\"".to_string(),
            false,
        ),
        (
            "a file beside a hook, named in the redirect",
            included(&hook),
            String::new(),
            format!("EXISTS \"{}\"", beside.display()),
            false,
        ),
        (
            "make-rule flags in a whole project",
            rules(&flags_hook),
            project_compiles("CMAKE_USER_MAKE_RULES_OVERRIDE", "FILEPATH"),
            "compiled".to_string(),
            true,
        ),
        (
            "a make rule in a try_compile",
            rules(&rule_hook),
            format!(
                "try_compile(compiled \"${{CMAKE_BINARY_DIR}}/probe-source\" \"{}\")",
                probe.join("main.cpp").display()
            ),
            "compiled".to_string(),
            true,
        ),
        (
            "a project include's definitions in a whole project",
            included(&definitions_hook),
            project_compiles("CMAKE_PROJECT_INCLUDE", "FILEPATH"),
            "compiled".to_string(),
            true,
        ),
        (
            "a project include compared with a backup",
            format!(
                "{}set(consumer_backup \"${{CMAKE_PROJECT_INCLUDE}}\")\n",
                included(&hook)
            ),
            String::new(),
            "CMAKE_PROJECT_INCLUDE STREQUAL consumer_backup".to_string(),
            false,
        ),
        (
            "a project include compared with a cached backup",
            format!(
                "{}set(consumer_backup \"${{CMAKE_PROJECT_INCLUDE}}\" CACHE FILEPATH \"\")\n",
                included(&hook)
            ),
            String::new(),
            "CMAKE_PROJECT_INCLUDE STREQUAL consumer_backup".to_string(),
            false,
        ),
        (
            "a project include compared with its path",
            included(&hook),
            String::new(),
            format!("CMAKE_PROJECT_INCLUDE STREQUAL \"{}\"", hook.display()),
            false,
        ),
        (
            "a make-rules override switched off",
            "set(CMAKE_USER_MAKE_RULES_OVERRIDE OFF)\n".to_string(),
            String::new(),
            "NOT CMAKE_USER_MAKE_RULES_OVERRIDE".to_string(),
            false,
        ),
        (
            "a make-rules override switched off in the cache",
            "set(CMAKE_USER_MAKE_RULES_OVERRIDE OFF CACHE STRING \"\")\n".to_string(),
            String::new(),
            "NOT CMAKE_USER_MAKE_RULES_OVERRIDE".to_string(),
            false,
        ),
        (
            "a project include with a list separator in its name",
            // Before CMake took a list here, the name was given as it is.
            format!(
                "if(CMAKE_VERSION VERSION_LESS 3.29)\nset(CMAKE_PROJECT_INCLUDE \"{0}/first;second.cmake\")\n\
                 else()\nset(CMAKE_PROJECT_INCLUDE \"{0}/first\\;second.cmake\")\nendif()\n",
                root.display()
            ),
            format!(
                "execute_process(COMMAND \"${{CMAKE_COMMAND}}\" -S \"{}\" -B \"${{CMAKE_BINARY_DIR}}/by-hand\"\n\
                 -G \"${{CMAKE_GENERATOR}}\" \"-DCMAKE_MAKE_PROGRAM=${{CMAKE_MAKE_PROGRAM}}\"\n\
                 \"-DCMAKE_PROJECT_INCLUDE=${{CMAKE_PROJECT_INCLUDE}}\"\n\
                 RESULT_VARIABLE configured OUTPUT_QUIET ERROR_VARIABLE why)\n\
                 if(NOT configured STREQUAL \"0\")\nmessage(FATAL_ERROR \"by hand: ${{why}}\")\nendif()",
                nested.display()
            ),
            "TRUE".to_string(),
            true,
        ),
    ];
    for (what, setting, act, so, runs) in &answers {
        let _ = std::fs::remove_file(&records);
        let gives = format!(
            "{setting}{}",
            redirected("simdjson", &format!("{act}\nif({so})\n@\nendif()"))
        );
        let said = optional_after(false, Some(&gives));
        assert!(said.contains("found\n"), "{what}, then found: {said}");
        assert_eq!(records.exists(), *runs, "{what}: whether the hook ran");
        let _ = std::fs::remove_file(&records);
        let refuses = format!(
            "{setting}{}",
            redirected("simdjson", &format!("{act}\nif(NOT ({so}))\n@\nendif()"))
        );
        stopped(
            &format!("{what}, then stopped"),
            &refuses,
            "does not give simdjson::simdjson",
        );
        assert_eq!(records.exists(), *runs, "{what}: whether the hook ran");
    }

    // A consumer of the oldest CMake this takes, for which developer warnings
    // are errors: CMake 4.4 and later warn where some names are read at all.
    let strict = ["-Werror=dev".to_string()];
    let said = optional_with(false, &strict, None);
    assert!(
        said.contains("found\n"),
        "developer warnings as errors: {said}"
    );
    left_with(
        "developer warnings as errors, then declined",
        false,
        &strict,
        Some("set(HGLRT_ARGUMENTS COMPONENTS nonesuch)\n"),
        "it has no components",
    );
    stopped_with(
        "developer warnings as errors, then stopped",
        &strict,
        &redirected("simdjson", "set(simdjson_FOUND FALSE)"),
        "does not give simdjson::simdjson",
    );

    // Before the imports begin, nothing of the consumer's is run: not a
    // redirect, not a hook that a redirect would have compiled with, not what
    // is declared to be fetched when first looked for. Each way of declining
    // by looking, and a Threads that is not found, leaves all of them unrun.
    let ran = root.join("ran.txt");
    let lazy = |name: &str, library: &Path, include: &Path| {
        let source = root.join(name);
        std::fs::create_dir(&source).unwrap();
        std::fs::write(
            source.join("CMakeLists.txt"),
            format!(
                "file(APPEND \"{}\" \"fetched\\n\")\n\
                 add_library(fmt::fmt SHARED IMPORTED GLOBAL)\n\
                 set_target_properties(fmt::fmt PROPERTIES\n\
                 IMPORTED_LOCATION \"{}\"\nINTERFACE_INCLUDE_DIRECTORIES \"{}\")\n",
                ran.display(),
                library.display(),
                include.display()
            ),
        )
        .unwrap();
        format!(
            "include(FetchContent)\n\
             FetchContent_Declare(fmt SOURCE_DIR \"{}\" OVERRIDE_FIND_PACKAGE)\n",
            source.display()
        )
    };
    let lazy_recorded = lazy(
        "lazy-recorded",
        &own_deps.join(&fmt_library),
        &own_deps.join("include"),
    );
    let lazy_other = lazy(
        "lazy-other",
        &other_deps.join(&fmt_library),
        &other_deps.join("include"),
    );
    let simdjson_recording = redirected(
        "simdjson",
        &format!("file(APPEND \"{}\" \"redirect\\n\")\n@", ran.display()),
    );
    let waiting = format!("{}{lazy_recorded}{simdjson_recording}", rules(&flags_hook));
    for (what, then, because) in [
        (
            "a required component",
            "set(HGLRT_ARGUMENTS COMPONENTS nonesuch)\n".to_string(),
            "it has no components",
        ),
        (
            "a disabled search",
            disabled("spdlog"),
            "CMAKE_DISABLE_FIND_PACKAGE_spdlog is set",
        ),
        (
            "no Threads",
            threads_redirect("set(Threads_FOUND FALSE)\n"),
            "Threads, which hgraph's package asks for, is not found",
        ),
    ] {
        let _ = std::fs::remove_file(&ran);
        let _ = std::fs::remove_file(&records);
        left_unchanged(what, &format!("{waiting}{then}"), because);
        assert!(!ran.exists(), "{what}: a redirect or a fetch ran");
        assert!(!records.exists(), "{what}: the hook ran");
    }
    let version = own_deps.join("lib/cmake/fmt/fmt-config-version.cmake");
    let recorded = std::fs::read(&version).unwrap();
    std::fs::write(
        &version,
        "set(PACKAGE_VERSION 0.0.1)\nset(PACKAGE_VERSION_COMPATIBLE FALSE)\n",
    )
    .unwrap();
    left_unchanged("another version", &waiting, "has another version file");
    assert!(!ran.exists(), "another version: a redirect or a fetch ran");
    std::fs::write(&version, recorded).unwrap();

    // What is declared to be fetched when first looked for is fetched by the
    // lookup, and taken where it gives the recorded import.
    let said = optional_after(false, Some(&lazy_recorded));
    assert!(said.contains("found\n"), "lazy FetchContent: {said}");
    assert_eq!(std::fs::read_to_string(&ran).unwrap(), "fetched\n");
    std::fs::remove_file(&ran).unwrap();
    stopped(
        "lazy FetchContent of another fmt",
        &lazy_other,
        "fmt::fmt is imported as",
    );
    assert_eq!(std::fs::read_to_string(&ran).unwrap(), "fetched\n");

    // A configuration a target lists is looked at however the list spells
    // it: CMake reads `IMPORTED_LOCATION_<CONFIG>` for it in upper case.
    let another_case = format!(
        "set_property(TARGET fmt::fmt PROPERTY IMPORTED_CONFIGURATIONS \"OtherCfg;Release\")\n\
         set_property(TARGET fmt::fmt PROPERTY IMPORTED_LOCATION_OTHERCFG \"{}\")\n",
        other_deps.join(&fmt_library).display()
    );
    left_unchanged(
        "preloaded fmt with a configuration in mixed case",
        &format!("{}{another_case}", preload(&["fmt"])),
        "fmt::fmt is imported as",
    );
    stopped(
        "redirected fmt with a configuration in mixed case",
        &redirected("fmt", &format!("@\n{another_case}")),
        "fmt::fmt is imported as",
    );

    // A redirect may depend on what only the consumer's project has.
    let on_a_target = redirected("simdjson", "if(TARGET consumer_ready)\n@\nendif()");
    let said = optional_after(
        false,
        Some(&format!(
            "add_library(consumer_ready INTERFACE)\n{on_a_target}"
        )),
    );
    assert!(said.contains("found\n"), "a redirect on a target: {said}");
    stopped(
        "a redirect on a target that is not there",
        &on_a_target,
        "does not give simdjson::simdjson",
    );

    // What a stop says: the recorded library, the one there is instead, and
    // what to do. A REQUIRED lookup stops with the same, and the same build
    // directory is configured again once the redirect is put right.
    let other_library = std::fs::canonicalize(other_deps.join(&fmt_library)).unwrap();
    let recorded_library = std::fs::canonicalize(own_deps.join(&fmt_library)).unwrap();
    let said = stopped_with(
        "what a stop says",
        &[],
        &global,
        &format!("expected: {}", recorded_library.display()),
    );
    assert!(
        said.contains(&format!("actual: {}", other_library.display())),
        "{said}"
    );
    assert!(said.contains("remedy: make the package redirect"), "{said}");
    let script = root.join("required.cmake");
    let redirect_to = |prefix: &Path| {
        format!(
            "file(WRITE \"${{CMAKE_FIND_PACKAGE_REDIRECTS_DIR}}/fmt-config.cmake\"\n\
             \x20   [=[include(\"{0}/lib/cmake/fmt/fmt-config.cmake\")]=])\n\
             file(WRITE \"${{CMAKE_FIND_PACKAGE_REDIRECTS_DIR}}/fmt-config-version.cmake\"\n\
             \x20   [=[include(\"{0}/lib/cmake/fmt/fmt-config-version.cmake\")]=])\n",
            prefix.display()
        )
    };
    let required = root.join("required-consumer");
    std::fs::create_dir(&required).unwrap();
    std::fs::write(required.join("use.cpp"), "int main() { return 0; }\n").unwrap();
    std::fs::write(
        required.join("CMakeLists.txt"),
        format!(
            "cmake_minimum_required(VERSION 3.25)\nproject(consumer LANGUAGES CXX)\n\
             include(\"{}\")\nfind_package(hglrt CONFIG REQUIRED)\n\
             add_executable(use use.cpp)\ntarget_link_libraries(use PRIVATE hglrt::hglrt)\n",
            script.display()
        ),
    )
    .unwrap();
    let as_required = || {
        configure(
            &required,
            "required-again",
            &[format!("-Dhglrt_DIR={}", package.display())],
        )
    };
    std::fs::write(&script, redirect_to(&other_deps)).unwrap();
    let output = as_required();
    assert!(
        !output.status.success() && text(&output.stderr).contains("hglrt stopped the configure."),
        "a required lookup: {}",
        text(&output.stderr)
    );
    std::fs::write(&script, redirect_to(&own_deps)).unwrap();
    succeeded("configured again after a stop", as_required());

    // Puts back, when it is dropped, a file that was moved away.
    struct Away(PathBuf, PathBuf);
    impl Drop for Away {
        fn drop(&mut self) {
            if self.0.is_dir() {
                std::fs::remove_dir(&self.0).unwrap();
            }
            std::fs::rename(&self.1, &self.0).unwrap();
        }
    }
    let away = |file: &Path| {
        let aside = root.join("put-aside");
        std::fs::rename(file, &aside).unwrap();
        Away(file.to_path_buf(), aside)
    };

    // A path is followed as the system follows it: a link where it is met,
    // and `..` from where the path has led by then. This one reads as the
    // recorded library and is another prefix's.
    {
        struct Gone(PathBuf);
        impl Drop for Gone {
            fn drop(&mut self) {
                std::fs::remove_file(&self.0).unwrap();
            }
        }
        std::fs::create_dir(other_deps.join("lib/below")).unwrap();
        let jump = own_deps.join("lib/jump");
        std::os::unix::fs::symlink(other_deps.join("lib/below"), &jump).unwrap();
        let _removed = Gone(jump.clone());
        let recorded = std::fs::canonicalize(own_deps.join(&fmt_library)).unwrap();
        let name = recorded.file_name().unwrap();
        let spelled = jump.join("..").join(name);
        let other = std::fs::canonicalize(other_deps.join("lib").join(name)).unwrap();
        assert_eq!(std::fs::canonicalize(&spelled).unwrap(), other);
        let through = format!(
            "set_property(TARGET fmt::fmt PROPERTY IMPORTED_LOCATION_RELEASE \"{}\")\n",
            spelled.display()
        );
        let because = format!("fmt::fmt is imported as {}", other.display());
        left_unchanged(
            "preloaded fmt through a link and ..",
            &format!("{}{through}", preload(&["fmt"])),
            &because,
        );
        stopped(
            "redirected fmt through a link and ..",
            &redirected("fmt", &format!("@\n{through}")),
            &because,
        );
        // So is what the library's own build looks at each time it links.
        let linking = |library: &Path| {
            run(Command::new(&cmake)
                .arg(format!("-DLIBRARIES={}", library.display()))
                .arg(format!("-DDIRECTORY={}", own_deps.join("lib").display()))
                .arg("-P")
                .arg(package.join("hglrt-check-linked.cmake")))
        };
        succeeded("linking the recorded fmt", linking(&recorded));
        let output = linking(&spelled);
        let said = text(&output.stderr)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        assert!(!output.status.success(), "linking through ..: {said}");
        let because = format!("the runtime links {}", other.display());
        assert!(said.contains(&because), "linking through ..: {said}");
        // And what the library is configured against.
        let through_deps = private_deps("through-deps");
        std::os::unix::fs::symlink(other_deps.join("lib/below"), through_deps.join("lib/jump"))
            .unwrap();
        let config = through_deps.join("lib/cmake/fmt/fmt-config.cmake");
        let mut given = std::fs::read_to_string(&config).unwrap();
        given.push_str(&format!(
            "\nset_property(TARGET fmt::fmt PROPERTY IMPORTED_LOCATION_RELEASE \"{}\")\n",
            through_deps.join("lib/jump/..").join(name).display()
        ));
        std::fs::write(&config, given).unwrap();
        let output = runtime_configure("through", &guarded, &through_deps, &[]);
        let said = text(&output.stderr)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            !output.status.success(),
            "through ..: it configured: {said}"
        );
        let because = format!("fmt::fmt imports {}, not a library in", other.display());
        assert!(
            said.contains(&because),
            "through ..: no `{because}` in: {said}"
        );
    }

    // A target must have a library for the configuration being built: where
    // it maps one, among what it maps to. The consumer here builds Debug.
    {
        let mapped = |to: &str| {
            format!("set_property(TARGET fmt::fmt PROPERTY MAP_IMPORTED_CONFIG_DEBUG \"{to}\")\n")
        };
        let because = "fmt::fmt has no library for the configuration Debug";
        left_unchanged(
            "preloaded fmt mapped to what it lacks",
            &format!("{}{}", preload(&["fmt"]), mapped("RelWithDebInfo")),
            because,
        );
        stopped(
            "redirected fmt mapped to what it lacks",
            &redirected("fmt", &format!("@\n{}", mapped("RelWithDebInfo"))),
            because,
        );
        for (what, before) in [
            (
                "preloaded",
                format!("{}{}", preload(&["fmt"]), mapped("RelWithDebInfo;Release")),
            ),
            (
                "redirected",
                redirected("fmt", &format!("@\n{}", mapped("RelWithDebInfo;Release"))),
            ),
        ] {
            let said = optional_after(false, Some(&before));
            assert!(
                said.contains("found\n"),
                "{what} fmt mapped to what it has: {said}"
            );
        }
    }

    // A path that is not there is not resolved to be refused: declining says
    // nothing CMake could make an error of.
    for (what, property, value, because) in [
        (
            "a library that is not there",
            "IMPORTED_LOCATION_RELEASE",
            "/hglrt-test-nowhere/lib/libfmt.so",
            "fmt::fmt is imported as /hglrt-test-nowhere/lib/libfmt.so",
        ),
        (
            "headers that are not there",
            "INTERFACE_INCLUDE_DIRECTORIES",
            "/hglrt-test-nowhere/include",
            "fmt::fmt gives headers from [/hglrt-test-nowhere/include]",
        ),
    ] {
        left_with(
            what,
            false,
            &["-Werror=dev".to_string()],
            Some(&format!(
                "{}set_property(TARGET fmt::fmt PROPERTY {property} \"{value}\")\n",
                preload(&["fmt"])
            )),
            because,
        );
    }

    // Looking is all that is done before the imports begin: a version file
    // is not run to be asked its version. One that has changed, and would
    // write a file and a cache entry if it were run, is not run.
    {
        let _ = std::fs::remove_file(&ran);
        let version = own_deps.join("lib/cmake/fmt/fmt-config-version.cmake");
        let _restored = away(&version);
        std::fs::write(
            &version,
            format!(
                "file(APPEND \"{}\" \"version file\\n\")\n\
                 set(VERSION_FILE_RAN ON CACHE BOOL \"\" FORCE)\n\
                 set(PACKAGE_VERSION 0.0.1)\nset(PACKAGE_VERSION_COMPATIBLE FALSE)\n",
                ran.display()
            ),
        )
        .unwrap();
        let (build, extra) = prepared(false, &[], Some(&waiting));
        succeeded(&build, consumer(&build, &package, &extra));
        let said = std::fs::read_to_string(root.join(&build).join("said.txt")).unwrap();
        assert!(said.contains("has another version file"), "{said}");
        assert!(!said.contains("found\n"), "{said}");
        assert!(!ran.exists(), "a version file, a redirect or a fetch ran");
        let cache = std::fs::read_to_string(root.join(&build).join("CMakeCache.txt")).unwrap();
        assert!(!cache.contains("VERSION_FILE_RAN"), "{cache}");
    }

    // The recorded version file is run by the lookup, with what CMake gives
    // one. This one is exactly the version asked for only where it is told
    // the package, the major version and the whole version as written.
    {
        let native = private_deps("native-deps");
        let version = native.join("lib/cmake/fmt/fmt-config-version.cmake");
        let given = std::fs::read_to_string(&version).unwrap();
        let number = given
            .split_once("set(PACKAGE_VERSION \"")
            .and_then(|(_, rest)| rest.split_once('"'))
            .expect("fmt's version file says its version")
            .0;
        std::fs::write(
            &version,
            format!(
                "set(PACKAGE_VERSION \"{number}\")\nset(PACKAGE_VERSION_COMPATIBLE TRUE)\n\
                 if(PACKAGE_FIND_NAME STREQUAL \"fmt\" AND PACKAGE_FIND_VERSION_MAJOR MATCHES \"^[0-9]+$\"\n\
                 AND PACKAGE_FIND_VERSION_COMPLETE STREQUAL \"{number}\")\n\
                 set(PACKAGE_VERSION_EXACT TRUE)\nendif()\n"
            ),
        )
        .unwrap();
        // CMake itself takes it, asked for exactly.
        let direct = root.join("native-direct");
        std::fs::create_dir(&direct).unwrap();
        std::fs::write(
            direct.join("CMakeLists.txt"),
            format!(
                "cmake_minimum_required(VERSION 3.25)\nproject(direct LANGUAGES CXX)\n\
                 find_package(fmt {number} EXACT CONFIG REQUIRED PATHS \"{}\" NO_DEFAULT_PATH)\n",
                native.join("lib/cmake/fmt").display()
            ),
        )
        .unwrap();
        succeeded(
            "native-direct",
            configure(&direct, "native-direct-build", &[]),
        );
        let built = runtime("native", &guarded, &native);
        succeeded(
            "native-version-inputs",
            consumer("native-version-inputs", &built, &[]),
        );
    }

    // The config file recorded is the one CMake loads, and the version file
    // the one CMake runs for it, whichever names a package has. Asked here
    // of CMake itself, for exactly the version.
    let loads = |name: &str, prefix: &Path, number: &str, config: &str| {
        let direct = root.join(name);
        std::fs::create_dir(&direct).unwrap();
        std::fs::write(
            direct.join("CMakeLists.txt"),
            format!(
                "cmake_minimum_required(VERSION 3.25)\nproject(direct LANGUAGES CXX)\n\
                 find_package(fmt {number} EXACT CONFIG REQUIRED PATHS \"{}\" NO_DEFAULT_PATH)\n\
                 get_filename_component(loaded \"${{fmt_CONFIG}}\" NAME)\n\
                 if(NOT loaded STREQUAL \"{config}\")\n\
                 message(FATAL_ERROR \"loaded ${{loaded}}\")\nendif()\n",
                prefix.join("lib/cmake/fmt").display()
            ),
        )
        .unwrap();
        succeeded(name, configure(&direct, &format!("{name}-build"), &[]));
    };
    let version_marker = root.join("version-file-ran.txt");
    let marking = |given: &str| {
        format!(
            "file(WRITE \"{}\" ran)\nset(VERSION_FILE_RAN ON CACHE BOOL \"\" FORCE)\n{given}",
            version_marker.display()
        )
    };
    // With `built` refused by looking: nothing has run, Threads' search
    // included.
    let refused_unrun_with = |what: &str, built: &Path, given: &[String], because: &[&str]| {
        let _ = std::fs::remove_file(&ran);
        let _ = std::fs::remove_file(&records);
        let _ = std::fs::remove_file(&version_marker);
        let searched = root.join("threads-searched.txt");
        let _ = std::fs::remove_file(&searched);
        let threads = threads_redirect(&format!(
            "file(WRITE \"{}\" searched)\nset(Threads_FOUND FALSE)\n",
            searched.display()
        ));
        let (build, extra) = prepared(false, given, Some(&format!("{waiting}{threads}")));
        succeeded(what, consumer(&build, built, &extra));
        let said = std::fs::read_to_string(root.join(&build).join("said.txt")).unwrap();
        assert!(!said.contains("found\n"), "{what}: {said}");
        for because in because {
            assert!(said.contains(because), "{what}: no `{because}` in: {said}");
        }
        assert!(!searched.exists(), "{what}: Threads was searched for");
        assert!(!version_marker.exists(), "{what}: the version file ran");
        assert!(!ran.exists(), "{what}: a redirect or a fetch ran");
        assert!(!records.exists(), "{what}: the hook ran");
        let cache = std::fs::read_to_string(root.join(&build).join("CMakeCache.txt")).unwrap();
        assert!(!cache.contains("VERSION_FILE_RAN"), "{what}: {cache}");
    };
    let refused_unrun = |what: &str, built: &Path, because: &[&str]| {
        refused_unrun_with(what, built, &[], because);
    };
    let fmt_version_number = |given: &str| {
        given
            .split_once("set(PACKAGE_VERSION \"")
            .and_then(|(_, rest)| rest.split_once('"'))
            .expect("fmt's version file says its version")
            .0
            .to_string()
    };
    // Both spellings: CMake loads `fmtConfig.cmake`, and runs its
    // `fmtConfig-version.cmake`.
    {
        let both = private_deps("both-deps");
        let directory = both.join("lib/cmake/fmt");
        let given = std::fs::read_to_string(directory.join("fmt-config-version.cmake")).unwrap();
        std::fs::write(
            directory.join("fmtConfig.cmake"),
            "include(\"${CMAKE_CURRENT_LIST_DIR}/fmt-config.cmake\")\n",
        )
        .unwrap();
        let version = directory.join("fmtConfig-version.cmake");
        std::fs::write(&version, &given).unwrap();
        loads(
            "both-direct",
            &both,
            &fmt_version_number(&given),
            "fmtConfig.cmake",
        );
        let built = runtime("both", &guarded, &both);
        succeeded("both-unchanged", consumer("both-unchanged", &built, &[]));
        std::fs::write(&version, marking(&given)).unwrap();
        refused_unrun(
            "the selected version file changed",
            &built,
            &["has another version file", "fmtConfig-version.cmake"],
        );
    }
    // The lower-case config file with the other name for its version file.
    {
        let other = private_deps("other-name-deps");
        let directory = other.join("lib/cmake/fmt");
        let version = directory.join("fmt-configVersion.cmake");
        std::fs::rename(directory.join("fmt-config-version.cmake"), &version).unwrap();
        let given = std::fs::read_to_string(&version).unwrap();
        loads(
            "other-name-direct",
            &other,
            &fmt_version_number(&given),
            "fmt-config.cmake",
        );
        let built = runtime("other-name", &guarded, &other);
        succeeded(
            "other-name-unchanged",
            consumer("other-name-unchanged", &built, &[]),
        );
        // A version file CMake would take ahead of the recorded one.
        std::fs::write(directory.join("fmt-config-version.cmake"), marking(&given)).unwrap();
        refused_unrun(
            "a version file ahead of the recorded one",
            &built,
            &[
                "has other config or version files",
                "fmt-config-version.cmake",
                "actual:   SHA-256",
            ],
        );
    }

    // With `CMAKE_FIND_PACKAGE_RESOLVE_SYMLINKS`, a config file that is a link
    // is loaded as what it leads to, and from some CMake versions that file's
    // version file is run, not the link's.
    let resolving = ["-DCMAKE_FIND_PACKAGE_RESOLVE_SYMLINKS=ON".to_string()];
    let link_config = |directory: &Path, target: &str| {
        let config = directory.join("fmt-config.cmake");
        std::fs::copy(&config, directory.join(target)).unwrap();
        std::fs::remove_file(&config).unwrap();
        std::os::unix::fs::symlink(target, &config).unwrap();
    };
    // Installed so, and unchanged: hglrt is found, having run the version
    // files CMake itself runs for exactly this version.
    {
        let linked = private_deps("linked-deps");
        let directory = linked.join("lib/cmake/fmt");
        link_config(&directory, "fmt-actual.cmake");
        let given = std::fs::read_to_string(directory.join("fmt-config-version.cmake")).unwrap();
        let runs = root.join("version-files-run.txt");
        for name in ["fmt-config-version.cmake", "fmt-actual-version.cmake"] {
            let text = format!("file(APPEND \"{}\" \"{name}\\n\")\n{given}", runs.display());
            std::fs::write(directory.join(name), text).unwrap();
        }
        let ran_for = |configured: &dyn Fn()| {
            let _ = std::fs::remove_file(&runs);
            configured();
            let said = std::fs::read_to_string(&runs).unwrap();
            let mut names: Vec<String> = said.lines().map(str::to_string).collect();
            names.sort();
            names.dedup();
            names
        };
        let direct = root.join("linked-direct");
        std::fs::create_dir(&direct).unwrap();
        std::fs::write(
            direct.join("CMakeLists.txt"),
            format!(
                "cmake_minimum_required(VERSION 3.25)\nproject(direct LANGUAGES CXX)\n\
                 find_package(fmt {} EXACT CONFIG REQUIRED PATHS \"{}\" NO_DEFAULT_PATH)\n\
                 get_filename_component(loaded \"${{fmt_CONFIG}}\" NAME)\n\
                 if(NOT loaded STREQUAL \"fmt-actual.cmake\")\n\
                 message(FATAL_ERROR \"loaded ${{loaded}}\")\nendif()\n",
                fmt_version_number(&given),
                directory.display()
            ),
        )
        .unwrap();
        let native = ran_for(&|| {
            succeeded(
                "linked-direct",
                configure(&direct, "linked-direct-build", &resolving),
            );
        });
        assert_eq!(native.len(), 1, "{native:?}");
        let built = runtime_with("linked", &guarded, &linked, &resolving);
        let taken = ran_for(&|| {
            succeeded(
                "linked-unchanged",
                consumer("linked-unchanged", &built, &resolving),
            );
        });
        assert_eq!(taken, native);
        succeeded(
            "linked-unresolved",
            consumer("linked-unresolved", &built, &[]),
        );

        // What the link leads to has a version file of its own, which is held
        // as recorded whether or not this CMake would run it.
        let actual = directory.join("fmt-actual-version.cmake");
        let recorded = std::fs::read(&actual).unwrap();
        std::fs::write(&actual, marking(&given)).unwrap();
        refused_unrun_with(
            "the resolved version file changed",
            &built,
            &resolving,
            &["has another version file", "fmt-actual-version.cmake"],
        );
        std::fs::write(&actual, recorded).unwrap();
        // The link to another file with the same bytes.
        let config = directory.join("fmt-config.cmake");
        std::fs::copy(&config, directory.join("fmt-other.cmake")).unwrap();
        std::fs::write(directory.join("fmt-other-version.cmake"), marking(&given)).unwrap();
        std::fs::remove_file(&config).unwrap();
        std::os::unix::fs::symlink("fmt-other.cmake", &config).unwrap();
        refused_unrun_with(
            "the config file linked elsewhere",
            &built,
            &resolving,
            &[
                "has other config or version files",
                "fmt-config.cmake",
                "actual:   a link to",
                "fmt-other.cmake",
            ],
        );
    }
    // Installed as a file, and a link to the same bytes since.
    {
        let late = private_deps("late-link-deps");
        let directory = late.join("lib/cmake/fmt");
        let given = std::fs::read_to_string(directory.join("fmt-config-version.cmake")).unwrap();
        let built = runtime_with("late-link", &guarded, &late, &resolving);
        succeeded(
            "late-link-unchanged",
            consumer("late-link-unchanged", &built, &resolving),
        );
        link_config(&directory, "fmt-actual.cmake");
        std::fs::write(directory.join("fmt-actual-version.cmake"), marking(&given)).unwrap();
        refused_unrun_with(
            "a config file become a link",
            &built,
            &resolving,
            &[
                "has other config or version files",
                "fmt-config.cmake",
                "expected: a file",
                "actual:   a link to",
            ],
        );
    }

    // The library is not configured against a package whose config file
    // CMake does not take for its version: its package could ask a consumer
    // for no version, or for one nothing there answers to.
    let runtime_refused = |name: &str, sdk: &Path, deps: &Path, given: &[String], of: &Path| {
        let output = runtime_configure(name, sdk, deps, given);
        let said = text(&output.stderr)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        assert!(!output.status.success(), "{name}: it configured: {said}");
        let because = format!(
            "package in {} has no version file that CMake takes for its config file",
            of.display()
        );
        assert!(said.contains(&because), "{name}: no `{because}` in: {said}");
    };
    // hgraph's own package asks for fmt at a version, which fails first. This
    // SDK's asks for any, so what refuses is the library's configure.
    let any_fmt = private_sdk("any-fmt-sdk");
    {
        let file = any_fmt.join("lib/cmake/hgraph/HgraphNativeDependencies.cmake");
        let given = std::fs::read_to_string(&file).unwrap();
        let asked = "fmt ${HGRAPH_FMT_FETCH_VERSION} EXACT CONFIG";
        assert!(given.contains(asked), "{given}");
        std::fs::write(&file, given.replace(asked, "fmt CONFIG")).unwrap();
    }
    {
        let bare = private_deps("versionless-deps");
        let directory = bare.join("lib/cmake/fmt");
        let version = directory.join("fmt-config-version.cmake");
        let given = std::fs::read_to_string(&version).unwrap();
        runtime("any-fmt", &any_fmt, &bare);
        std::fs::remove_file(&version).unwrap();
        runtime_refused("versionless", &any_fmt, &bare, &[], &directory);
        // Nor where the config file says a version of its own.
        let config = directory.join("fmt-config.cmake");
        let mut saying = std::fs::read_to_string(&config).unwrap();
        saying.push_str(&format!(
            "\nset(fmt_VERSION \"{}\")\n",
            fmt_version_number(&given)
        ));
        std::fs::write(&config, saying).unwrap();
        runtime_refused("versionless-saying", &any_fmt, &bare, &[], &directory);
    }
    {
        let without = private_sdk("no-version-file-sdk");
        let directory = without.join("lib/cmake/hgraph");
        std::fs::remove_file(directory.join("hgraphConfigVersion.cmake")).unwrap();
        runtime_refused("hgraph-versionless", &without, &own_deps, &[], &directory);
    }
    // The version file is the installed one. A config file that writes a
    // redirect of its own, one that would answer for it at its version, has
    // none, and a consumer of that prefix would not have the redirect.
    {
        let redirecting = private_deps("redirecting-deps");
        let directory = redirecting.join("lib/cmake/fmt");
        let version = directory.join("fmt-config-version.cmake");
        let number = fmt_version_number(&std::fs::read_to_string(&version).unwrap());
        std::fs::remove_file(&version).unwrap();
        let config = directory.join("fmt-config.cmake");
        let mut writing = std::fs::read_to_string(&config).unwrap();
        writing.push_str(&format!(
            "\nset(fmt_VERSION \"{number}\")\n\
             file(WRITE \"${{CMAKE_FIND_PACKAGE_REDIRECTS_DIR}}/fmt-config.cmake\"\n\
             \x20   \"include([==[${{CMAKE_CURRENT_LIST_FILE}}]==])\\n\
             set(fmt_DIR [==[${{CMAKE_CURRENT_LIST_DIR}}]==] CACHE PATH x FORCE)\\n\
             set(fmt_DIR [==[${{CMAKE_CURRENT_LIST_DIR}}]==])\\n\")\n\
             file(WRITE \"${{CMAKE_FIND_PACKAGE_REDIRECTS_DIR}}/fmt-config-version.cmake\" [=[\n\
             set(PACKAGE_VERSION \"{number}\")\n\
             set(PACKAGE_VERSION_COMPATIBLE TRUE)\n\
             set(PACKAGE_VERSION_EXACT TRUE)\n\
             ]=])\n"
        ));
        std::fs::write(&config, writing).unwrap();
        runtime_refused(
            "versionless-redirecting",
            &any_fmt,
            &redirecting,
            &[],
            &directory,
        );
    }
    // Looking for the version file loads no config file again: it is loaded
    // as often as finding hgraph loads it, so one that would give other
    // headers, or decline, when loaded once more does neither.
    for (at, again) in [
        "set_property(TARGET fmt::fmt PROPERTY INTERFACE_INCLUDE_DIRECTORIES \"/headers-of-a-second-load\")",
        "set(fmt_FOUND FALSE)",
    ]
    .into_iter()
    .enumerate()
    {
        let name = format!("loaded-again-{at}");
        let prefix = private_deps(&format!("{name}-deps"));
        let config = prefix.join("lib/cmake/fmt/fmt-config.cmake");
        let given = std::fs::read_to_string(&config).unwrap();
        let loads = root.join(format!("{name}-loads.txt"));
        let counting = format!(
            "{given}\nget_property(fmt_loads GLOBAL PROPERTY fmt_loads)\n\
             string(APPEND fmt_loads x)\n\
             set_property(GLOBAL PROPERTY fmt_loads \"${{fmt_loads}}\")\n\
             file(WRITE \"{}\" \"${{fmt_loads}}\")\n",
            loads.display()
        );
        std::fs::write(&config, &counting).unwrap();
        let plain = root.join(format!("{name}-plain"));
        std::fs::create_dir(&plain).unwrap();
        std::fs::write(
            plain.join("CMakeLists.txt"),
            format!(
                "cmake_minimum_required(VERSION 3.25)\nproject(plain LANGUAGES CXX)\n\
                 list(PREPEND CMAKE_PREFIX_PATH \"{}\" \"{}\")\n\
                 find_package(hgraph CONFIG REQUIRED)\n",
                guarded.display(),
                prefix.display()
            ),
        )
        .unwrap();
        succeeded(
            &name,
            configure(&plain, &format!("{name}-plain-build"), &[]),
        );
        let ordinary = std::fs::read_to_string(&loads).unwrap();
        assert!(!ordinary.is_empty());
        std::fs::write(
            &config,
            format!("{counting}if(fmt_loads STREQUAL \"{ordinary}x\")\n{again}\nendif()\n"),
        )
        .unwrap();
        std::fs::remove_file(&loads).unwrap();
        let built = runtime(&name, &guarded, &prefix);
        assert_eq!(
            std::fs::read_to_string(&loads).unwrap(),
            ordinary,
            "{again}"
        );
        let ninja_file = std::fs::read_to_string(built.join("build.ninja")).unwrap();
        assert!(!ninja_file.contains("/headers-of-a-second-load"), "{again}");
        let consuming = format!("{name}-consumer");
        succeeded(&consuming, consumer(&consuming, &built, &[]));
    }
    // Nor against a target that lists a configuration in mixed case and
    // imports another prefix's library for it.
    {
        let mixed = private_deps("mixed-case-deps");
        let config = mixed.join("lib/cmake/fmt/fmt-config.cmake");
        let other = std::fs::canonicalize(other_deps.join(&fmt_library)).unwrap();
        let mut given = std::fs::read_to_string(&config).unwrap();
        given.push_str(&format!(
            "\nset_property(TARGET fmt::fmt PROPERTY IMPORTED_CONFIGURATIONS \"OtherCfg;Release\")\n\
             set_property(TARGET fmt::fmt PROPERTY IMPORTED_LOCATION_OTHERCFG \"{}\")\n",
            other.display()
        ));
        std::fs::write(&config, given).unwrap();
        let output = runtime_configure("mixed-case", &guarded, &mixed, &[]);
        let said = text(&output.stderr)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            !output.status.success(),
            "mixed case: it configured: {said}"
        );
        let because = format!("fmt::fmt imports {}, not a library in", other.display());
        assert!(
            said.contains(&because),
            "mixed case: no `{because}` in: {said}"
        );
    }
    // The version file is the loaded config file's. With both spellings and a
    // version file for one, asking for no version loads the other, and a
    // consumer, asking for one, would load this one.
    let saying = |directory: &Path, name: &str, loaded: &str, number: &str| {
        std::fs::write(
            directory.join(format!("{name}Config.cmake")),
            format!(
                "set({name}_VERSION \"{number}\")\n\
                 include(\"${{CMAKE_CURRENT_LIST_DIR}}/{loaded}\")\n"
            ),
        )
        .unwrap();
    };
    {
        let split = private_deps("split-spelling-deps");
        let directory = split.join("lib/cmake/fmt");
        let given = std::fs::read_to_string(directory.join("fmt-config-version.cmake")).unwrap();
        saying(
            &directory,
            "fmt",
            "fmt-config.cmake",
            &fmt_version_number(&given),
        );
        runtime_refused("split-spelling", &any_fmt, &split, &[], &directory);
    }
    // So of hgraph's, which the library finds at no version.
    {
        let split = private_sdk("split-spelling-sdk");
        let directory = split.join("lib/cmake/hgraph");
        let version = directory.join("hgraph-config-version.cmake");
        std::fs::rename(directory.join("hgraphConfigVersion.cmake"), &version).unwrap();
        std::fs::rename(
            directory.join("hgraphConfig.cmake"),
            directory.join("hgraph-config.cmake"),
        )
        .unwrap();
        runtime("one-spelling", &split, &own_deps);
        let given = std::fs::read_to_string(&version).unwrap();
        saying(
            &directory,
            "hgraph",
            "hgraph-config.cmake",
            &fmt_version_number(&given),
        );
        runtime_refused("split-spelling-hgraph", &split, &own_deps, &[], &directory);
    }
    // The path a target imports is kept as it is spelled, and looked at
    // before anything is imported. Here it leads by a link to the library,
    // which stays where it is while the link goes, or leads elsewhere.
    {
        let spelled = private_sdk("spelled-sdk");
        let library = format!("lib/libhgraph_runtime{}", std::env::consts::DLL_SUFFIX);
        let link = std::fs::canonicalize(spelled.join(&library)).unwrap();
        let mut kept = link.clone().into_os_string();
        kept.push(".1");
        std::fs::rename(&link, &kept).unwrap();
        std::os::unix::fs::symlink(&kept, &link).unwrap();
        let built = runtime("spelled", &spelled, &own_deps);
        succeeded(
            "spelled-unchanged",
            consumer("spelled-unchanged", &built, &[]),
        );
        std::fs::remove_file(&link).unwrap();
        refused_unrun(
            "an imported path that is gone",
            &built,
            &["the library of hgraph::runtime, is not there"],
        );
        std::os::unix::fs::symlink(std::fs::canonicalize(old.join(&library)).unwrap(), &link)
            .unwrap();
        refused_unrun(
            "an imported path that leads elsewhere",
            &built,
            &["the library of hgraph::runtime, now resolves to"],
        );
    }
    // So is each directory of headers a target gives, not only `include`.
    {
        let headed = private_sdk("headed-sdk");
        let directory = headed.join("include/third_party");
        let built = runtime("headed", &headed, &own_deps);
        succeeded(
            "headed-unchanged",
            consumer("headed-unchanged", &built, &[]),
        );
        std::fs::rename(&directory, headed.join("third-party-aside")).unwrap();
        refused_unrun(
            "a header directory that is gone",
            &built,
            &[
                "/include/third_party, a header directory of",
                "is not there",
            ],
        );
        std::os::unix::fs::symlink(old.join("include/third_party"), &directory).unwrap();
        refused_unrun(
            "a header directory that leads elsewhere",
            &built,
            &[
                "/include/third_party, a header directory of",
                "now resolves to",
            ],
        );
    }
    // Of a link, which of the two version files is the config file's is
    // CMake's to say. That one alone is enough, and the other alone is not.
    {
        let names = ["fmt-config-version.cmake", "fmt-actual-version.cmake"];
        let installed = |name: &str, companions: &[&str]| {
            let prefix = private_deps(name);
            let directory = prefix.join("lib/cmake/fmt");
            let version = directory.join("fmt-config-version.cmake");
            let given = std::fs::read_to_string(&version).unwrap();
            std::fs::remove_file(&version).unwrap();
            link_config(&directory, "fmt-actual.cmake");
            for companion in companions {
                let marked = format!(
                    "file(WRITE \"{}\" \"{companion}\")\n{given}",
                    root.join("companion-run.txt").display()
                );
                std::fs::write(directory.join(companion), marked).unwrap();
            }
            (prefix, fmt_version_number(&given))
        };
        let (both, number) = installed("companions-deps", &names);
        let direct = root.join("companions-direct");
        std::fs::create_dir(&direct).unwrap();
        std::fs::write(
            direct.join("CMakeLists.txt"),
            format!(
                "cmake_minimum_required(VERSION 3.25)\nproject(direct LANGUAGES CXX)\n\
                 find_package(fmt {number} EXACT CONFIG REQUIRED PATHS \"{}\" NO_DEFAULT_PATH)\n",
                both.join("lib/cmake/fmt").display()
            ),
        )
        .unwrap();
        succeeded(
            "companions-direct",
            configure(&direct, "companions-direct-build", &resolving),
        );
        let native = std::fs::read_to_string(root.join("companion-run.txt")).unwrap();
        for (at, companion) in names.iter().enumerate() {
            let name = format!("companion-{at}");
            let (prefix, _) = installed(&format!("{name}-deps"), &[companion]);
            if *companion == native {
                let built = runtime_with(&name, &any_fmt, &prefix, &resolving);
                let consuming = format!("{name}-consumer");
                succeeded(&consuming, consumer(&consuming, &built, &resolving));
            } else {
                let directory = prefix.join("lib/cmake/fmt");
                runtime_refused(&name, &any_fmt, &prefix, &resolving, &directory);
            }
        }
    }

    // A directory where a recorded file was is not that file, and is known
    // by looking: a config file, a version file or a library.
    let mut recorded_files: Vec<(PathBuf, &str)> = Vec::new();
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
            recorded_files.push((file, "lacks its config file or its version file"));
        }
    }
    for (name, prefix) in [
        ("hgraph_runtime", &guarded),
        ("hgraph_wiring", &guarded),
        ("fmt", &own_deps),
        ("spdlog", &own_deps),
        ("simdjson", &own_deps),
    ] {
        let library = format!("lib/lib{name}{}", std::env::consts::DLL_SUFFIX);
        let library = std::fs::canonicalize(prefix.join(library)).unwrap();
        recorded_files.push((library, "is not there"));
    }
    for (file, because) in &recorded_files {
        let _ = std::fs::remove_file(&ran);
        let _ = std::fs::remove_file(&records);
        let what = format!("a directory at {}", file.display());
        let _restored = away(file);
        std::fs::create_dir(file).unwrap();
        let said = optional_after(false, Some(&waiting));
        assert!(!said.contains("found\n"), "{what}: {said}");
        assert!(said.contains(because), "{what}: {said}");
        assert!(said.contains("actual:   a directory"), "{what}: {said}");
        assert!(!said.contains("defined fmt::fmt"), "{what}: {said}");
        assert!(!ran.exists(), "{what}: a redirect or a fetch ran");
        assert!(!records.exists(), "{what}: the hook ran");
    }

    // The cached package directories are published with hglrt and not
    // before. `find_package` writes one for each redirect it takes; where the
    // lookup then stops, the consumer's are as they were.
    let refusing = format!(
        "{}{}",
        redirect(&own_deps),
        redirected("simdjson", "set(simdjson_FOUND FALSE)")
    );
    {
        let what = "a stop after a redirect, with cached directories";
        let before =
            format!("set(fmt_DIR \"/consumer/fmt\" CACHE PATH \"The consumer's fmt\")\n{refusing}");
        let given = ["-Dsimdjson_DIR=/consumer/simdjson".to_string()];
        let (build, extra) = prepared(false, &given, Some(&before));
        let output = consumer(&build, &package, &extra);
        let said = text(&output.stderr);
        assert!(!output.status.success(), "{what}: {said}");
        assert!(
            said.contains("hglrt stopped the configure."),
            "{what}: {said}"
        );
        let cache = std::fs::read_to_string(root.join(&build).join("CMakeCache.txt")).unwrap();
        for entry in [
            "//The consumer's fmt\nfmt_DIR:PATH=/consumer/fmt\n",
            "simdjson_DIR:UNINITIALIZED=/consumer/simdjson\n",
        ] {
            assert!(cache.contains(entry), "{what}: no `{entry}` in:\n{cache}");
        }
        for absent in ["spdlog_DIR:", "hgraph_DIR:"] {
            assert!(!cache.contains(absent), "{what}: `{absent}` in:\n{cache}");
        }
    }
    {
        let what = "a stop after a redirect, with no cached directories";
        let (build, extra) = prepared(false, &[], Some(&refusing));
        let output = consumer(&build, &package, &extra);
        assert!(!output.status.success(), "{what}");
        let cache = std::fs::read_to_string(root.join(&build).join("CMakeCache.txt")).unwrap();
        for absent in ["fmt_DIR:", "simdjson_DIR:", "spdlog_DIR:", "hgraph_DIR:"] {
            assert!(!cache.contains(absent), "{what}: `{absent}` in:\n{cache}");
        }
    }
    // A redirect may make the entry again. Whether it is advanced, and the
    // values it offers, are the consumer's too.
    for (what, had, made) in [
        (
            "a stop after a redirect remade an advanced entry with values",
            "mark_as_advanced(fmt_DIR)\nset_property(CACHE fmt_DIR PROPERTY STRINGS \"/one;/two\")\n",
            "",
        ),
        (
            "a stop after a redirect remade a plain entry as it was",
            "",
            "",
        ),
        (
            "a stop after a redirect remade a plain entry as advanced with values",
            "",
            "mark_as_advanced(fmt_DIR)\nset_property(CACHE fmt_DIR PROPERTY STRINGS /redirect)\n",
        ),
    ] {
        let remade = format!(
            "unset(fmt_DIR CACHE)\nset(fmt_DIR /redirect/fmt CACHE STRING \"The redirect's\")\n{made}@"
        );
        let before = format!(
            "set(fmt_DIR \"/consumer/fmt\" CACHE PATH \"The consumer's fmt\")\n{had}{}{}",
            redirected("fmt", &remade),
            redirected("simdjson", "set(simdjson_FOUND FALSE)")
        );
        let (build, extra) = prepared(false, &[], Some(&before));
        let output = consumer(&build, &package, &extra);
        let said = text(&output.stderr);
        assert!(!output.status.success(), "{what}: {said}");
        assert!(
            said.contains("hglrt stopped the configure."),
            "{what}: {said}"
        );
        let cache = std::fs::read_to_string(root.join(&build).join("CMakeCache.txt")).unwrap();
        let entry = "//The consumer's fmt\nfmt_DIR:PATH=/consumer/fmt\n";
        assert!(cache.contains(entry), "{what}: no `{entry}` in:\n{cache}");
        for property in [
            "fmt_DIR-ADVANCED:INTERNAL=1\n",
            "fmt_DIR-STRINGS:INTERNAL=/one;/two\n",
        ] {
            assert_eq!(
                cache.contains(property),
                !had.is_empty(),
                "{what}: `{property}` in:\n{cache}"
            );
        }
        // What the entry did not have it has not been given, empty or not.
        if had.is_empty() {
            for property in ["fmt_DIR-ADVANCED", "fmt_DIR-STRINGS"] {
                assert!(
                    !cache.contains(property),
                    "{what}: `{property}` in:\n{cache}"
                );
            }
        }
        assert!(!cache.contains("=/redirect"), "{what}:\n{cache}");
    }
    // Found through redirects, each directory is the recorded one, in the
    // cache and as the consumer reads it, whichever way its policy has a
    // cache write treat a variable.
    for policy in ["NEW", "OLD"] {
        let what = format!("directories after redirects, CMP0126 {policy}");
        let before = format!(
            "cmake_policy(SET CMP0126 {policy})\n\
             set(fmt_DIR \"/consumer/fmt\" CACHE PATH \"\")\nset(fmt_DIR \"/consumer/normal\")\n\
             {}{}\
             function(consumer_directories)\nset(said \"\")\n\
             foreach(package hgraph fmt spdlog simdjson)\n\
             string(APPEND said \"${{package}} [${{${{package}}_DIR}}] [$CACHE{{${{package}}_DIR}}]\\n\")\n\
             endforeach()\n\
             file(WRITE \"${{CMAKE_BINARY_DIR}}/directories.txt\" \"${{said}}\")\nendfunction()\n\
             cmake_language(DEFER CALL consumer_directories)\n",
            redirect(&own_deps),
            redirected("simdjson", "@"),
        );
        let (build, extra) = prepared(false, &[], Some(&before));
        succeeded(&what, consumer(&build, &package, &extra));
        let build = root.join(build);
        let said = std::fs::read_to_string(build.join("said.txt")).unwrap();
        assert!(said.contains("found\n"), "{what}: {said}");
        let directories = std::fs::read_to_string(build.join("directories.txt")).unwrap();
        let wanted: String = [
            ("hgraph", &guarded),
            ("fmt", &own_deps),
            ("spdlog", &own_deps),
            ("simdjson", &own_deps),
        ]
        .iter()
        .map(|(name, prefix)| {
            let directory = prefix.join("lib/cmake").join(name);
            format!("{name} [{0}] [{0}]\n", directory.display())
        })
        .collect();
        assert_eq!(directories, wanted, "{what}");
    }

    // The search for Threads is the consumer's own. Where it finds none,
    // hglrt is not found and nothing of the SDK's has been looked for, and
    // what the search did stays done.
    {
        let what = "a Threads search that writes and finds none";
        let _ = std::fs::remove_file(&ran);
        let _ = std::fs::remove_file(&records);
        let marker = root.join("threads-ran.txt");
        let threads = threads_redirect(&format!(
            "file(APPEND \"{}\" \"searched\\n\")\n\
             set(THREADS_MARKER kept CACHE STRING \"\" FORCE)\nset(Threads_FOUND FALSE)\n",
            marker.display()
        ));
        let (build, extra) = prepared(false, &[], Some(&format!("{waiting}{threads}")));
        succeeded(&build, consumer(&build, &package, &extra));
        let said = std::fs::read_to_string(root.join(&build).join("said.txt")).unwrap();
        assert!(
            said.contains("Threads, which hgraph's package asks for, is not found"),
            "{what}: {said}"
        );
        assert!(!said.contains("defined fmt::fmt"), "{what}: {said}");
        assert_eq!(
            std::fs::read_to_string(&marker).unwrap(),
            "searched\n",
            "{what}"
        );
        let cache = std::fs::read_to_string(root.join(&build).join("CMakeCache.txt")).unwrap();
        assert!(
            cache.contains("THREADS_MARKER:STRING=kept\n"),
            "{what}: {cache}"
        );
        assert!(!ran.exists(), "{what}: an SDK redirect or fetch ran");
        assert!(!records.exists(), "{what}: the hook ran");
    }

    // One library replaced by a link to another SDK's, its package in place,
    // is known by looking, before anything is imported or set on a simdjson
    // the consumer brought. (The library stays relinked from here on.)
    let library = format!("lib/libhgraph_runtime{}", std::env::consts::DLL_SUFFIX);
    std::fs::remove_file(guarded.join(&library)).unwrap();
    std::os::unix::fs::symlink(old.join(&library), guarded.join(&library)).unwrap();
    refused(
        "library-relinked",
        &package,
        &[],
        "the library of hgraph::runtime, now resolves to",
    );
    left_nothing(
        "library relinked",
        "the library of hgraph::runtime, now resolves to",
    );
    left_unchanged(
        "library relinked, simdjson preloaded",
        &preload(&["simdjson"]),
        "the library of hgraph::runtime, now resolves to",
    );

    // And one that is gone altogether.
    std::fs::remove_file(guarded.join(&library)).unwrap();
    left_nothing(
        "library gone",
        "the library of hgraph::runtime, is not there",
    );
}

/// The resolver the package and the library's configure hold paths with
/// (`hglrtPaths.cmake`) takes a path or a link's target as absolute only from
/// a leading `/`, as Unix does. CMake's `IS_ABSOLUTE` takes a leading `~` for
/// absolute too, where it is the first character of an ordinary name
/// (hgl-compiler#1847).
#[cfg(unix)]
#[test]
#[ignore = "needs the CMake of hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_leading_tilde_is_part_of_a_relative_name() {
    if !sdk_named() {
        return;
    }
    let cmake = std::env::var_os("HGL_HGRAPH_DEPS")
        .map(|deps| Path::new(&deps).join("bin/cmake"))
        .filter(|own| own.exists())
        .unwrap_or_else(|| "cmake".into());
    let root = std::fs::canonicalize(scratch("hglrt-paths")).unwrap();
    for directory in ["actual", "~", "~plain/below"] {
        std::fs::create_dir_all(root.join(directory)).unwrap();
    }
    let link = |name: &str, target: &Path| {
        std::os::unix::fs::symlink(target, root.join(name)).unwrap();
    };
    link("~current", Path::new("actual"));
    link("to-link", Path::new("~current"));
    link("to-directory", Path::new("~plain"));
    link("to-below", Path::new("~plain/below"));
    link("to-tilde", Path::new("~"));
    link("dotted", Path::new("./~current"));
    link("~absolute", &root.join("actual"));
    link("to-absolute", Path::new("~absolute"));
    let script = root.join("resolve.cmake");
    std::fs::write(
        &script,
        "include(\"${PATHS}\")\n_hglrt_real_path(\"${GIVEN}\" resolved)\nmessage(\"${resolved}\")\n",
    )
    .unwrap();
    let paths = crate::common::workspace().join("runtime/hgraph/cmake/hglrtPaths.cmake");
    let resolved = |given: &str| {
        let output = Command::new(&cmake)
            // A relative `given` is from here.
            .current_dir(&root)
            .arg(format!("-DPATHS={}", paths.display()))
            .arg(format!("-DGIVEN={given}"))
            .arg("-P")
            .arg(&script)
            .output()
            .expect("CMake runs");
        assert!(output.status.success(), "{given}: {}", text(&output.stderr));
        PathBuf::from(text(&output.stderr).trim_end())
    };
    let absolute = |name: &str| root.join(name).to_str().unwrap().to_string();
    let cases = [
        // A link's target.
        (absolute("to-link"), "actual"),
        (absolute("to-directory"), "~plain"),
        (absolute("to-below"), "~plain/below"),
        (absolute("to-tilde"), "~"),
        (absolute("dotted"), "actual"),
        (absolute("to-absolute"), "actual"),
        // The path given.
        ("~current".to_string(), "actual"),
        ("~plain/below".to_string(), "~plain/below"),
        ("~".to_string(), "~"),
    ];
    let wrong: Vec<String> = cases
        .iter()
        .filter_map(|(given, leads)| {
            let found = resolved(given);
            let wanted = root.join(leads);
            (found != wanted).then(|| format!("{given}: {found:?}, not {wanted:?}"))
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));

    // A relative path is from the source directory, whether it is there or
    // not included: an out-of-tree configure, launched from a third
    // directory that has other things by these names.
    let [launch, source] = ["launch", "source"].map(|name| root.join(name));
    std::fs::create_dir_all(source.join("actual/inner")).unwrap();
    std::fs::create_dir_all(launch.join("~both")).unwrap();
    std::fs::create_dir(launch.join("~stray")).unwrap();
    for name in ["~current", "~both", "plain"] {
        std::os::unix::fs::symlink("actual", source.join(name)).unwrap();
    }
    std::fs::write(
        source.join("CMakeLists.txt"),
        "cmake_minimum_required(VERSION 3.25)\nproject(paths LANGUAGES NONE)\n\
         include(\"${PATHS}\")\n_hglrt_real_path(\"${GIVEN}\" resolved)\n\
         file(WRITE \"${CMAKE_BINARY_DIR}/resolved.txt\" \"${resolved}\")\n",
    )
    .unwrap();
    let ninja = cmake
        .parent()
        .map(|bin| bin.join("ninja"))
        .filter(|own| own.is_file());
    let configured = |given: &str| {
        let output = Command::new(&cmake)
            .current_dir(&launch)
            .arg("-S")
            .arg(&source)
            .arg("-B")
            .arg(root.join("build"))
            .args(["-G", "Ninja"])
            .args(
                ninja
                    .iter()
                    .map(|ninja| format!("-DCMAKE_MAKE_PROGRAM={}", ninja.display())),
            )
            .arg(format!("-DPATHS={}", paths.display()))
            .arg(format!("-DGIVEN={given}"))
            .output()
            .expect("CMake runs");
        assert!(output.status.success(), "{given}: {}", text(&output.stderr));
        std::fs::read_to_string(root.join("build/resolved.txt")).unwrap()
    };
    let led = |to: &str| source.join(to).to_str().unwrap().to_string();
    let cases = [
        // In the source directory alone.
        ("~current", led("actual")),
        ("~current/inner", led("actual/inner")),
        ("plain", led("actual")),
        // In both: the source directory's.
        ("~both", led("actual")),
        // In the launch directory alone, in neither, and no path at all:
        // nothing is there, and the path is as given.
        ("~stray", "~stray".to_string()),
        ("~missing", "~missing".to_string()),
        ("", String::new()),
    ];
    let wrong: Vec<String> = cases
        .iter()
        .filter_map(|(given, wanted)| {
            let found = configured(given);
            (found != *wanted).then(|| format!("{given:?}: {found:?}, not {wanted:?}"))
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
