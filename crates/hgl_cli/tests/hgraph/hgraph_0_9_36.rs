//! Integration regressions for hgraph 0.9.36, run
//! through the C++ emitter and native runtime (hgl-compiler#1775).

use super::{hgl_in, scratch, sdk_named, text, write};

/// The runtime library's project takes the SDK of the pinned tag and commit
/// (`HGRAPH_TAG`, `HGRAPH_COMMIT`) built without Arrow, each on one line of
/// its stamp, and refuses a wrong commit before it looks for hgraph's
/// package. The package is the checked SDK's:
/// a build directory configured for another SDK, reconfigured for this one,
/// and a fresh one given another package directory, find it there, as one
/// does an SDK and dependencies whose paths hold `=`, and the libraries it
/// links are the checked SDK's own, even where another SDK is below it.
/// A library another configuration imports or maps to, NOCONFIG's where no
/// build type is given among them, is refused at configure, and a library
/// linked to another SDK's since the last build is refused when the runtime
/// links again; a versioned library's link in its own `lib` is selected
/// with a build type, without one, and by a multi-config generator.
/// A path is resolved as the system follows it: `..` after the link before
/// it, and a leading `~` as part of a name (hgl-compiler#1847).
/// Each SDK it configures from is a private copy, and the caller's SDK,
/// named through a symlink, is left as it was. Ninja is the dependency
/// prefix's, or else the one CMake finds (hgl-compiler#1775).
#[cfg(unix)]
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn the_runtime_takes_only_the_sdk_of_the_locked_commit() {
    if !sdk_named() {
        return;
    }
    let sdk = std::path::PathBuf::from(std::env::var_os("HGL_HGRAPH_SDK").unwrap());
    let deps = std::path::PathBuf::from(
        std::env::var_os("HGL_HGRAPH_DEPS").expect("HGL_HGRAPH_DEPS names the SDK's dependencies"),
    );
    // The dependency prefix's own CMake and Ninja where it has them, else
    // those on `PATH`: CMake is run by name, and finds Ninja itself, as an
    // absolute path (a bare `CMAKE_MAKE_PROGRAM=ninja` is not run from
    // `PATH`).
    let cmake = Some(deps.join("bin/cmake"))
        .filter(|own| own.exists())
        .unwrap_or_else(|| "cmake".into());
    let ninja = Some(deps.join("bin/ninja")).filter(|own| own.exists());
    let root = scratch("runtime-sdk-identity");
    // Each configure also writes, by a project include, for each build
    // configuration, the library file each hgraph target the runtime links
    // resolves to, one path a line, as CMake resolves it:
    // `$<TARGET_FILE:...>`; and the runtime library's own file.
    let probe = root.join("linked-probe.cmake");
    std::fs::write(
        &probe,
        "cmake_language(DEFER DIRECTORY \"${CMAKE_SOURCE_DIR}\" CALL file GENERATE\n\
         \x20   OUTPUT \"${CMAKE_BINARY_DIR}/hgraph-linked-$<CONFIG>.txt\"\n\
         \x20   CONTENT \"$<TARGET_FILE:hgraph::runtime>\\n$<TARGET_FILE:hgraph::wiring>\\n\")\n\
         cmake_language(DEFER DIRECTORY \"${CMAKE_SOURCE_DIR}\" CALL file GENERATE\n\
         \x20   OUTPUT \"${CMAKE_BINARY_DIR}/hglrt-file-$<CONFIG>.txt\"\n\
         \x20   CONTENT \"$<TARGET_FILE:hglrt>\")\n",
    )
    .unwrap();
    // A `-G` in `extra` takes the place of Ninja. The build type and the
    // configurations are those `extra` gives, none where it gives none:
    // CMake's own variables of those names in the environment, which it
    // would otherwise take, are not passed on.
    let configure =
        |name: &str, sdk: &std::path::Path, deps: &std::path::Path, extra: &[String]| {
            std::process::Command::new(&cmake)
                .arg("-S")
                .arg(crate::common::workspace().join("runtime/hgraph"))
                .arg("-B")
                .arg(root.join(format!("build-{name}")))
                .args(
                    (!extra.iter().any(|arg| arg.starts_with("-G")))
                        .then_some(["-G", "Ninja"])
                        .into_iter()
                        .flatten(),
                )
                .arg("-DBUILD_TESTING=OFF")
                .args(
                    ninja
                        .iter()
                        .map(|ninja| format!("-DCMAKE_MAKE_PROGRAM={}", ninja.display())),
                )
                .arg(format!("-DHGL_HGRAPH_SDK={}", sdk.display()))
                .arg(format!("-DHGL_HGRAPH_DEPS={}", deps.display()))
                .arg(format!("-DCMAKE_PROJECT_INCLUDE={}", probe.display()))
                .args(extra)
                .env_remove("CMAKE_BUILD_TYPE")
                .env_remove("CMAKE_CONFIGURATION_TYPES")
                .output()
                .expect("CMake runs")
        };

    // The resolver those checks use, given a source directory that is not
    // where CMake is launched: a link's target `~current` is a name and not
    // an absolute path, and a relative path is the source directory's, a
    // leading `~` in it or not (hgl-compiler#1847).
    let source = root.join("paths");
    std::fs::create_dir_all(source.join("actual")).unwrap();
    for (link, target) in [
        ("~current", "actual"),
        ("plain", "actual"),
        ("to-tilde", "~current"),
    ] {
        std::os::unix::fs::symlink(target, source.join(link)).unwrap();
    }
    let source = std::fs::canonicalize(&source).unwrap();
    let resolve = root.join("resolve.cmake");
    std::fs::write(
        &resolve,
        "include(\"${PATHS}\")\nset(CMAKE_CURRENT_SOURCE_DIR \"${SOURCE}\")\n\
         _hglrt_real_path(\"${GIVEN}\" resolved)\nmessage(\"${resolved}\")\n",
    )
    .unwrap();
    let paths = crate::common::workspace().join("runtime/hgraph/cmake/hglrtPaths.cmake");
    let absolute = source.join("to-tilde").display().to_string();
    for given in [absolute.as_str(), "~current", "plain"] {
        let output = std::process::Command::new(&cmake)
            .current_dir(&root)
            .arg(format!("-DPATHS={}", paths.display()))
            .arg(format!("-DSOURCE={}", source.display()))
            .arg(format!("-DGIVEN={given}"))
            .arg("-P")
            .arg(&resolve)
            .output()
            .expect("CMake runs");
        assert!(output.status.success(), "{given}: {}", text(&output.stderr));
        assert_eq!(
            text(&output.stderr).trim_end(),
            source.join("actual").display().to_string(),
            "{given}"
        );
    }

    let tag = crate::common::HGRAPH_TAG;
    let commit = crate::common::HGRAPH_COMMIT;
    let other = "07ec1072b4e9cd2ba3a74f4ebf93c3c286e2d274";
    let pinned = format!("tag={tag}\ncommit={commit}\narrow=off\n");

    // The caller's SDK is only read. It is named here, as a caller may name
    // it, through a symlink to a tree of symlinks: each of its entries an
    // absolute symlink to the SDK's own, its stamp and hgraph's package
    // files included, but the directories down to that package, `lib`,
    // `lib/cmake` and `lib/cmake/hgraph`, which are directories of such
    // symlinks; and `unused-links`, a directory of links nothing uses: one
    // leading nowhere and two to that directory itself. The links, and the files they lead to, must be
    // byte for byte as they were at the end.
    let referent = std::fs::canonicalize(&sdk).unwrap();
    let linked_tree = root.join("caller-links");
    let mut levels = vec![(referent.clone(), linked_tree.clone())];
    for part in ["lib", "cmake", "hgraph", ""] {
        let (from, to) = levels.pop().unwrap();
        std::fs::create_dir(&to).unwrap();
        for entry in std::fs::read_dir(&from).unwrap() {
            let entry = entry.unwrap().path();
            let name = entry.file_name().unwrap();
            if name == part {
                levels.push((entry.clone(), to.join(name)));
            } else {
                std::os::unix::fs::symlink(&entry, to.join(name)).unwrap();
            }
        }
        if part.is_empty() {
            break;
        }
    }
    let docs = linked_tree.join("unused-links");
    std::fs::create_dir(&docs).unwrap();
    std::os::unix::fs::symlink(root.join("no-such-doc"), docs.join("dangling")).unwrap();
    std::os::unix::fs::symlink(&docs, docs.join("self")).unwrap();
    std::os::unix::fs::symlink(".", docs.join("here")).unwrap();
    // The stamp, hgraph's targets file and each build type's part of it the
    // SDK has (`hgraphTargets-release.cmake`, `-debug`, ...) are links.
    let package = linked_tree.join("lib/cmake/hgraph");
    let mut linked = vec![
        linked_tree.join("hgl-sdk.txt"),
        package.join("hgraphTargets.cmake"),
    ];
    for entry in std::fs::read_dir(&package).unwrap() {
        let entry = entry.unwrap().path();
        let name = entry.file_name().unwrap().to_string_lossy().into_owned();
        if name.starts_with("hgraphTargets-") && name.ends_with(".cmake") {
            linked.push(entry);
        }
    }
    assert!(
        linked.len() > 2,
        "hgraph's package has no build type's targets"
    );
    for linked in linked {
        let link = std::fs::read_link(&linked).unwrap();
        assert!(link.is_absolute(), "{}", linked.display());
    }
    let caller = root.join("caller-sdk");
    std::os::unix::fs::symlink(&linked_tree, &caller).unwrap();
    let before = (tree_contents(&caller), tree_contents(&referent));
    // A private SDK in `to`, a new directory: a copy of each of the caller's
    // SDK's entries but its stamp, its links kept as they are, and a stamp
    // of `stamp` of its own, a new regular file. hgraph's two libraries the
    // runtime links are made the copy's own (`private_file`), as is each
    // file the test later writes, renames or touches, before it does.
    let private_sdk = |to: &std::path::Path, stamp: &str| {
        let from = std::fs::canonicalize(&caller).unwrap();
        std::fs::create_dir(to).unwrap();
        for entry in std::fs::read_dir(&from).unwrap() {
            let entry = entry.unwrap().path();
            let name = entry.file_name().unwrap();
            if name == "hgl-sdk.txt" {
                continue;
            }
            copy(&entry, to);
        }
        for library in ["libhgraph_runtime", "libhgraph_wiring"] {
            private_file(
                to,
                &format!("lib/{library}{}", std::env::consts::DLL_SUFFIX),
            );
        }
        std::fs::write(to.join("hgl-sdk.txt"), stamp).unwrap();
        assert!(
            std::fs::symlink_metadata(to.join("hgl-sdk.txt"))
                .unwrap()
                .is_file()
        );
        std::fs::canonicalize(to).unwrap()
    };

    // The project checks identity before trying to load any packages.
    let stub = root.join("wrong-commit");
    std::fs::create_dir(&stub).unwrap();
    std::fs::write(stub.join("hgl-sdk.txt"), pinned.replace(commit, other)).unwrap();
    let output = configure("wrong-commit", &stub, &deps, &[]);
    let said = text(&output.stderr);
    assert!(!output.status.success() && said.contains(commit), "{said}");

    // A build directory's cached build type.
    let cached_build_type = |name: &str| {
        let cache =
            std::fs::read_to_string(root.join(format!("build-{name}/CMakeCache.txt"))).unwrap();
        cache
            .lines()
            .find_map(|line| line.strip_prefix("CMAKE_BUILD_TYPE:STRING="))
            .expect("a cached build type")
            .to_string()
    };
    // The package a build directory's cache names, as its real path.
    let found_package = |name: &str, package: &str| {
        let cache =
            std::fs::read_to_string(root.join(format!("build-{name}/CMakeCache.txt"))).unwrap();
        let entry = format!("{package}_DIR:PATH=");
        let line = cache
            .lines()
            .find_map(|line| line.strip_prefix(entry.as_str()))
            .unwrap_or_default()
            .to_string();
        std::fs::canonicalize(&line).unwrap_or_else(|_| std::path::PathBuf::from(line))
    };
    // The directories of the hgraph library files a build directory links,
    // in any of its configurations, as CMake resolved them (each path
    // whole, spaces and all).
    let linked = |name: &str| {
        let mut directories = std::collections::BTreeSet::new();
        for entry in std::fs::read_dir(root.join(format!("build-{name}"))).unwrap() {
            let entry = entry.unwrap().path();
            let file = entry.file_name().unwrap().to_string_lossy().into_owned();
            if file.starts_with("hgraph-linked-") && file.ends_with(".txt") {
                directories.extend(
                    std::fs::read_to_string(&entry)
                        .unwrap()
                        .lines()
                        .map(|line| std::path::Path::new(line).parent().unwrap().to_path_buf()),
                );
            }
        }
        assert!(!directories.is_empty(), "{name} links no hgraph library");
        directories
    };
    // Only the relink check needs a real build. Leave parallelism to the
    // caller (Ninja jobserver or CMAKE_BUILD_PARALLEL_LEVEL).
    let build = || {
        std::process::Command::new(&cmake)
            .arg("--build")
            .arg(root.join("build-relinked"))
            .args(["--target", "hglrt"])
            .output()
            .expect("CMake runs")
    };
    // The runtime library a single-config build directory builds.
    let hglrt_file = |name: &str, build_type: &str| {
        std::path::PathBuf::from(
            std::fs::read_to_string(root.join(format!("build-{name}/hglrt-file-{build_type}.txt")))
                .unwrap(),
        )
    };

    // The checked SDK, and two others stamped as it is, as a build
    // directory may have been configured for or a package directory named:
    // one beside it and one below it. Each is found where it is named, and,
    // configured again for the checked SDK or given to a fresh configure of
    // it, gives way to the checked SDK's own package and libraries.
    // A space in its path is kept whole.
    let checked = private_sdk(&root.join("checked sdk"), &pinned);
    let own_package = checked.join("lib/cmake/hgraph");
    let own_libraries = std::collections::BTreeSet::from([checked.join("lib")]);
    for (name, stale) in [
        ("beside", private_sdk(&root.join("stale-sdk"), &pinned)),
        ("nested", private_sdk(&checked.join("old"), &pinned)),
    ] {
        let reconfigured = format!("{name}-reconfigured");
        let output = configure(&reconfigured, &stale, &deps, &[]);
        assert!(output.status.success(), "{name}: {}", text(&output.stderr));
        assert_eq!(
            found_package(&reconfigured, "hgraph"),
            stale.join("lib/cmake/hgraph")
        );
        assert_eq!(
            linked(&reconfigured),
            std::collections::BTreeSet::from([stale.join("lib")])
        );
        let output = configure(&reconfigured, &checked, &deps, &[]);
        assert!(output.status.success(), "{name}: {}", text(&output.stderr));
        assert_eq!(
            found_package(&reconfigured, "hgraph"),
            own_package,
            "{name}"
        );
        assert_eq!(linked(&reconfigured), own_libraries, "{name}");

        let given = format!("{name}-given");
        let output = configure(
            &given,
            &checked,
            &deps,
            &[format!(
                "-Dhgraph_DIR={}",
                stale.join("lib/cmake/hgraph").display()
            )],
        );
        assert!(output.status.success(), "{name}: {}", text(&output.stderr));
        assert_eq!(found_package(&given, "hgraph"), own_package, "{name}");
        assert_eq!(linked(&given), own_libraries, "{name}");
    }

    // The checked SDK's `lib` a symlink to another SDK's, nested or beside
    // it, is refused: the package and libraries found through it resolve
    // outside the checked SDK's own `lib`.
    let refused = |name: &str, sdk: &std::path::Path, extra: &[String]| {
        let output = configure(name, sdk, &deps, extra);
        let said = text(&output.stderr)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        assert!(!output.status.success(), "{name}: {said}");
        assert!(
            said.contains("not in") || said.contains("not a library in"),
            "{name}: {said}"
        );
    };
    for (name, target) in [
        ("lib-to-nested", "old/lib"),
        ("lib-to-beside", "../stale-sdk/lib"),
    ] {
        let linked_sdk = private_sdk(&root.join(name), &pinned);
        if target.starts_with("old/") {
            private_sdk(&linked_sdk.join("old"), &pinned);
        }
        std::fs::remove_dir_all(linked_sdk.join("lib")).unwrap();
        std::os::unix::fs::symlink(target, linked_sdk.join("lib")).unwrap();
        refused(name, &linked_sdk, &[]);
    }

    // A library imported for a build configuration the package does not
    // list, from another SDK below the checked one, is refused when that
    // configuration is configured, as it would be linked.
    let listed_elsewhere = private_sdk(&root.join("debug-elsewhere"), &pinned);
    private_sdk(&listed_elsewhere.join("old"), &pinned);
    let targets = private_file(&listed_elsewhere, "lib/cmake/hgraph/hgraphTargets.cmake");
    let mut config = std::fs::read_to_string(&targets).unwrap();
    config.push_str(&format!(
        "set_target_properties(hgraph::runtime PROPERTIES IMPORTED_LOCATION_DEBUG \"{}\")\n",
        listed_elsewhere
            .join("old/lib")
            .join(format!("libhgraph_runtime{}", std::env::consts::DLL_SUFFIX))
            .display()
    ));
    std::fs::write(&targets, config).unwrap();
    refused(
        "debug-elsewhere",
        &listed_elsewhere,
        &["-DCMAKE_BUILD_TYPE=Debug".to_string()],
    );
    // So is one NOCONFIG maps to, from a configuration the package does
    // not list, when no build type is given: CMake takes NOCONFIG then.
    let mapped_elsewhere = private_sdk(&root.join("noconfig-elsewhere"), &pinned);
    private_sdk(&mapped_elsewhere.join("old"), &pinned);
    let targets = private_file(&mapped_elsewhere, "lib/cmake/hgraph/hgraphTargets.cmake");
    let mut config = std::fs::read_to_string(&targets).unwrap();
    config.push_str(&format!(
        "set_target_properties(hgraph::runtime PROPERTIES MAP_IMPORTED_CONFIG_NOCONFIG SIDE\n\
         \x20   IMPORTED_LOCATION_SIDE \"{}\")\n",
        mapped_elsewhere
            .join("old/lib")
            .join(format!("libhgraph_runtime{}", std::env::consts::DLL_SUFFIX))
            .display()
    ));
    std::fs::write(&targets, config).unwrap();
    refused("noconfig-elsewhere", &mapped_elsewhere, &[]);

    // A versioned library's relative link in the checked SDK's own `lib`
    // is taken, and the link is what is linked.
    let suffix = std::env::consts::DLL_SUFFIX;
    // Each of hgraph's two libraries in `sdk`'s `lib` made a relative link
    // to a versioned file beside it.
    let version_links = |sdk: &std::path::Path| {
        for library in ["libhgraph_runtime", "libhgraph_wiring"] {
            let file = private_file(sdk, &format!("lib/{library}{suffix}"));
            let real = format!("{library}.0.9.36{suffix}");
            std::fs::rename(&file, sdk.join("lib").join(&real)).unwrap();
            std::os::unix::fs::symlink(&real, &file).unwrap();
        }
    };
    let versioned = private_sdk(&root.join("versioned"), &pinned);
    version_links(&versioned);
    // Check the exact files used by PRE_LINK, including the selected
    // configuration of the multi-config generator (#3259).
    let expected = format!(
        "{0}/lib/libhgraph_runtime{suffix}\n{0}/lib/libhgraph_wiring{suffix}\n",
        versioned.display()
    );
    for (name, extra, config) in [
        ("versioned-none", vec![], ""),
        (
            "versioned-Release",
            vec!["-DCMAKE_BUILD_TYPE=Release".to_string()],
            "Release",
        ),
        (
            "versioned-Debug",
            vec!["-DCMAKE_BUILD_TYPE=Debug".to_string()],
            "Debug",
        ),
        (
            "versioned-multi",
            vec!["-GNinja Multi-Config".to_string()],
            "Release",
        ),
    ] {
        let output = configure(name, &versioned, &deps, &extra);
        assert!(output.status.success(), "{name}: {}", text(&output.stderr));
        if extra.is_empty() {
            assert_eq!(cached_build_type(name), "", "{name}");
        }
        assert_eq!(
            linked(name),
            std::collections::BTreeSet::from([versioned.join("lib")]),
            "{name}"
        );
        let files = root.join(format!("build-{name}/hgraph-linked-{config}.txt"));
        assert_eq!(std::fs::read_to_string(files).unwrap(), expected, "{name}");
    }

    // A NOCONFIG mapping to a configuration whose name CMake's `if` takes as
    // false is followed as any other, with no build type: one of hgraph's
    // libraries imported for it from another SDK below the checked one is
    // refused, and both imported for it from the checked SDK's own `lib`,
    // each through its versioned link, are taken and linked.
    let false_like = private_sdk(&root.join("false-like"), &pinned);
    private_sdk(&false_like.join("old"), &pinned);
    version_links(&false_like);
    let targets = private_file(&false_like, "lib/cmake/hgraph/hgraphTargets.cmake");
    let original = std::fs::read_to_string(&targets).unwrap();
    for configuration in ["OFF", "FALSE", "NO", "N", "IGNORE", "NOTFOUND", "0"] {
        let name = format!("false-like-{configuration}");
        let mapping = |target: &str, location: &std::path::Path| {
            format!(
                "set_target_properties(hgraph::{target} PROPERTIES\n\
                 \x20   MAP_IMPORTED_CONFIG_NOCONFIG {configuration}\n\
                 \x20   IMPORTED_LOCATION_{configuration} \"{}\")\n",
                location.display()
            )
        };

        // Leave the foreign configuration unlisted. Only following the
        // NOCONFIG mapping can expose its library to the SDK check.
        let foreign = false_like.join(format!("old/lib/libhgraph_runtime{suffix}"));
        std::fs::write(&targets, original.clone() + &mapping("runtime", &foreign)).unwrap();
        refused(&name, &false_like, &[]);

        // With a Release export on macOS, CMake needs the mapped configuration
        // listed to generate the link (#1806). Give its links distinct names
        // so falling back to Release cannot pass the target-file probe.
        let mut config = original.clone();
        let mut expected = String::new();
        for target in ["runtime", "wiring"] {
            let link = false_like.join(format!("lib/libhgraph_{target}_{configuration}{suffix}"));
            std::os::unix::fs::symlink(format!("libhgraph_{target}{suffix}"), &link).unwrap();
            config.push_str(&format!(
                "set_property(TARGET hgraph::{target} APPEND PROPERTY IMPORTED_CONFIGURATIONS {configuration})\n"
            ));
            config.push_str(&mapping(target, &link));
            expected.push_str(&format!("{}\n", link.display()));
        }
        std::fs::write(&targets, config).unwrap();
        let output = configure(&name, &false_like, &deps, &[]);
        assert!(output.status.success(), "{name}: {}", text(&output.stderr));
        assert_eq!(cached_build_type(&name), "", "{name}");
        assert_eq!(
            std::fs::read_to_string(root.join(format!("build-{name}/hgraph-linked-.txt"))).unwrap(),
            expected,
            "{name}"
        );
    }
    // Refused too: a foreign library for a configuration listed in mixed
    // case, which nothing maps to and CMake reads in upper case; and one
    // reached by `lib/jump/..`, which is the foreign `lib` that `jump` leads
    // into, though as text it is the checked SDK's own.
    let runtime_file = format!("libhgraph_runtime{suffix}");
    std::fs::create_dir(false_like.join("old/lib/below")).unwrap();
    std::os::unix::fs::symlink("../old/lib/below", false_like.join("lib/jump")).unwrap();
    for (name, property, location) in [
        (
            "mixed-case",
            "APPEND PROPERTY IMPORTED_CONFIGURATIONS OtherCfg)\n\
             set_property(TARGET hgraph::runtime PROPERTY IMPORTED_LOCATION_OTHERCFG",
            false_like.join("old/lib").join(&runtime_file),
        ),
        (
            "link-and-parent",
            "PROPERTY IMPORTED_LOCATION_RELEASE",
            false_like.join("lib/jump/..").join(&runtime_file),
        ),
    ] {
        let given = format!(
            "set_property(TARGET hgraph::runtime {property} \"{}\")\n",
            location.display()
        );
        std::fs::write(&targets, original.clone() + &given).unwrap();
        refused(name, &false_like, &[]);
    }
    std::fs::write(&targets, &original).unwrap();

    // Built, then built again once its library is gone, the runtime links;
    // with a library linked since to an older one in another SDK below the
    // checked one, the runtime, linked again, is refused: the library is
    // checked each time it is linked, not only when it changes.
    let relinked = private_sdk(&root.join("relinked"), &pinned);
    private_sdk(&relinked.join("old"), &pinned);
    version_links(&relinked);
    let debug = ["-DCMAKE_BUILD_TYPE=Debug".to_string()];
    let output = configure("relinked", &relinked, &deps, &debug);
    assert!(output.status.success(), "{}", text(&output.stderr));
    let output = build();
    assert!(output.status.success(), "{}", text(&output.stdout));
    let runtime = hglrt_file("relinked", "Debug");
    std::fs::remove_file(&runtime).unwrap();
    let output = build();
    assert!(output.status.success(), "again: {}", text(&output.stdout));
    // The script each link runs takes the SDK's own library, and refuses
    // another SDK's that `lib/jump/..` leads to.
    std::fs::create_dir(relinked.join("old/lib/below")).unwrap();
    std::os::unix::fs::symlink("../old/lib/below", relinked.join("lib/jump")).unwrap();
    for (directory, own) in [("lib", true), ("lib/jump/..", false)] {
        let output = std::process::Command::new(&cmake)
            .arg(format!(
                "-DLIBRARIES={}",
                relinked.join(directory).join(&runtime_file).display()
            ))
            .arg(format!("-DDIRECTORY={}", relinked.join("lib").display()))
            .arg("-P")
            .arg(root.join("build-relinked/hglrt-check-linked.cmake"))
            .output()
            .expect("CMake runs");
        let said = text(&output.stderr);
        assert_eq!(output.status.success(), own, "{directory}: {said}");
        assert!(
            own || said.contains("the runtime links"),
            "{directory}: {said}"
        );
    }
    let library = relinked.join(format!("lib/libhgraph_runtime{suffix}"));
    std::fs::remove_file(&library).unwrap();
    std::os::unix::fs::symlink(format!("../old/lib/libhgraph_runtime{suffix}"), &library).unwrap();
    let older = std::process::Command::new("touch")
        .args(["-t", "200001010000"])
        .arg(private_file(
            &relinked,
            &format!("old/lib/libhgraph_runtime{suffix}"),
        ))
        .status()
        .unwrap();
    assert!(older.success());
    std::fs::remove_file(&runtime).unwrap();
    let output = build();
    let said = text(&output.stdout)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(!output.status.success(), "relinked: {said}");
    assert!(
        said.contains("the runtime links") && said.contains("not a library in"),
        "relinked: {said}"
    );

    // An SDK and dependencies under paths holding `=` are found there, whole,
    // configured fresh and again.
    let equals_sdk = private_sdk(&root.join("sdk=0.9.36"), &pinned);
    let equals_deps = root.join("deps=v1");
    std::fs::create_dir_all(&equals_deps).unwrap();
    for part in ["include", "lib"] {
        copy(
            &std::fs::canonicalize(deps.join(part)).unwrap(),
            &equals_deps,
        );
    }
    let equals_deps = std::fs::canonicalize(&equals_deps).unwrap();
    for round in ["fresh", "again"] {
        let output = configure("equals", &equals_sdk, &equals_deps, &[]);
        assert!(output.status.success(), "{round}: {}", text(&output.stderr));
        assert_eq!(
            found_package("equals", "hgraph"),
            equals_sdk.join("lib/cmake/hgraph"),
            "{round}"
        );
        assert_eq!(
            found_package("equals", "fmt"),
            equals_deps.join("lib/cmake/fmt"),
            "{round}"
        );
        assert_eq!(
            linked("equals"),
            std::collections::BTreeSet::from([equals_sdk.join("lib")]),
            "{round}"
        );
    }

    assert!(
        (tree_contents(&caller), tree_contents(&referent)) == before,
        "the caller's SDK changed"
    );
}

/// `path` in `root` made `root`'s own, a regular file in directories of
/// `root`'s own that its owner may write, so that writing it writes
/// nothing else: each part of it below `root` that is a symlink is
/// replaced by a copy of what it leads to, a directory by a new directory
/// of its entries copied as `copy` does, and a file by a new file of its
/// bytes. Only `path` is followed: links elsewhere in `root` are left as
/// they are, used or not (hgl-compiler#1775).
#[cfg(unix)]
pub(super) fn private_file(root: &std::path::Path, path: &str) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let mut at = root.to_path_buf();
    for part in std::path::Path::new(path).components() {
        at.push(part);
        if std::fs::symlink_metadata(&at)
            .unwrap()
            .file_type()
            .is_symlink()
        {
            let resolved = std::fs::canonicalize(&at).unwrap();
            std::fs::remove_file(&at).unwrap();
            if resolved.is_dir() {
                std::fs::create_dir(&at).unwrap();
                for entry in std::fs::read_dir(&resolved).unwrap() {
                    copy(&entry.unwrap().path(), &at);
                }
            } else {
                std::fs::copy(&resolved, &at).unwrap();
            }
        }
        let metadata = std::fs::metadata(&at).unwrap();
        let mut permissions = metadata.permissions();
        permissions.set_mode(permissions.mode() | if metadata.is_dir() { 0o700 } else { 0o600 });
        std::fs::set_permissions(&at, permissions).unwrap();
    }
    for part in at.ancestors().take_while(|part| part.starts_with(root)) {
        let kind = std::fs::symlink_metadata(part).unwrap().file_type();
        assert!(!kind.is_symlink(), "{} is a symlink", part.display());
    }
    assert!(std::fs::symlink_metadata(&at).unwrap().is_file());
    at
}

/// `cp -a FROM INTO/`: `from`, which is not followed where it is a
/// symlink, copied into the directory `into`.
#[cfg(unix)]
fn copy(from: &std::path::Path, into: &std::path::Path) {
    let status = std::process::Command::new("cp")
        .arg("-a")
        .arg(from)
        .arg(format!("{}/", into.display()))
        .status()
        .expect("cp runs");
    assert!(
        status.success(),
        "{} into {}",
        from.display(),
        into.display()
    );
}

/// Every entry below `directory`, which is followed where it is a symlink,
/// with its contents: a file's bytes, a symlink's target, or nothing for a
/// directory.
#[cfg(unix)]
fn tree_contents(directory: &std::path::Path) -> Vec<(std::path::PathBuf, Vec<u8>)> {
    let root = std::fs::canonicalize(directory).unwrap();
    let mut entries = Vec::new();
    let mut pending = vec![root.clone()];
    while let Some(next) = pending.pop() {
        for entry in std::fs::read_dir(&next).unwrap() {
            let path = entry.unwrap().path();
            let kind = std::fs::symlink_metadata(&path).unwrap().file_type();
            let contents = if kind.is_symlink() {
                std::fs::read_link(&path)
                    .unwrap()
                    .into_os_string()
                    .into_encoded_bytes()
            } else if kind.is_dir() {
                pending.push(path.clone());
                Vec::new()
            } else {
                std::fs::read(&path).unwrap()
            };
            entries.push((path.strip_prefix(&root).unwrap().to_path_buf(), contents));
        }
    }
    entries.sort();
    entries
}

#[cfg(feature = "nightly")]
const MAP_BOUNDARIES: &str = hgl_test_paths::fixture!(
    "crates/hgl_cli/tests/hgraph/fixtures/map_children/demo.map_boundaries.hgl"
);

/// MAP-7, MAP-8, MAP-10, TYPE-16c: a pass-through needs a writer if
/// the child can survive the loss of its input value. FN-3, FN-9: the child
/// is wired once, as the map is, and hgraph takes that graph.
#[cfg(feature = "nightly")]
#[test]
fn map_child_forwarding_depends_on_the_split() {
    let root = scratch("map-boundaries-emit");
    let file = write(&root, "demo.map_boundaries.hgl", MAP_BOUNDARIES);
    let out = root.join("cpp");
    let emitted = hgl_in(&["emit", &file, "--out", &super::argument(&out)], &[], &[]);
    assert!(emitted.status.success(), "{}", text(&emitted.stderr));
    let cpp = std::fs::read_to_string(out.join("modules/mod-demo-map_boundaries.cpp")).unwrap();
    // MAP-2, MAP-6, MAP-9: the SDK supplies the position. Only the three
    // list ports participate in the join, skipping the whole scale input.
    let (_, scores) = cpp.split_once("namespace n_::scores_hgl").unwrap();
    let (scores, _) = scores.split_once("}  // namespace n_::").unwrap();
    let (before_map, _) = scores
        .split_once("::hgraph::compiled::map_(")
        .expect(scores);
    assert!(before_map.contains("split_{0, 2, 3}"), "{scores}");
    assert_eq!(before_map.matches("::hglrt::position_entries<").count(), 3);
    assert!(before_map.contains("::hglrt::joined_map_keys("), "{scores}");
    for (graph, forwarded) in [
        ("by_entry", false),
        ("echoed", true),
        ("selected", true),
        ("outer_keys", true),
    ] {
        let start = format!("namespace n_::{graph}_hgl");
        let (_, body) = cpp.split_once(&start).unwrap();
        let (body, _) = body.split_once("}  // namespace n_::").unwrap();
        let (_, map) = body.split_once("::hgraph::compiled::map_(").expect(body);
        let (map, _) = map.split_once('\n').unwrap();
        assert!(
            map.contains("::hglrt::compile_child<keyed_map_00_>("),
            "{map}"
        );
        assert!(
            body.contains(&format!("::hglrt::keyed_map_child_result<{forwarded}>(")),
            "{body}"
        );
    }
}

const MAP_SWITCHES: &str = hgl_test_paths::fixture!(
    "crates/hgl_cli/tests/hgraph/fixtures/map_children/demo.map_switches.hgl"
);

/// MAP-2, MAP-5, TIME-10: stabilize only split ports. The explicit map
/// also has a whole pulse, and only the lifecycle reader takes stable keys.
#[test]
fn map_switches_wire_each_split_and_the_explicit_key_reader() {
    let root = scratch("map-switches-emit");
    let file = write(&root, "demo.map_switches.hgl", MAP_SWITCHES);
    let out = root.join("cpp");
    let emitted = hgl_in(&["emit", &file, "--out", &super::argument(&out)], &[], &[]);
    assert!(emitted.status.success(), "{}", text(&emitted.stderr));
    // The emitter can split a module over several translation units.
    let mut cpp = String::new();
    for entry in std::fs::read_dir(out.join("modules")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|ext| ext == "cpp") {
            cpp.push_str(&std::fs::read_to_string(path).unwrap());
        }
    }
    for (graph, splits, references, explicit) in [
        ("explicit", 1, 0, true),
        ("inferred", 1, 0, false),
        ("by_designation", 0, 1, false),
        ("by_forwarder", 0, 1, true),
        ("by_mixed", 0, 1, false),
        ("by_projection", 0, 1, false),
        ("by_tuple", 0, 1, false),
        ("by_node", 0, 1, false),
        ("by_deep_tuple", 0, 1, false),
        ("by_deep_node", 0, 1, false),
        ("by_deep_mixed", 0, 1, false),
        ("by_nested", 0, 1, false),
        ("inner", 0, 1, false),
        ("fixed_refs", 0, 1, true),
        ("check_presence", 0, 1, true),
        ("fixed_pair", 0, 1, true),
        ("fixed_deep", 0, 1, true),
        ("fixed_deep_presence", 0, 1, true),
        ("outer_deep", 1, 1, false),
        ("outer_deep_presence", 1, 1, false),
        ("fixed_returned", 0, 1, true),
        ("fixed_returned_count", 0, 1, true),
        ("fixed_returned_presence", 0, 1, true),
        ("outer_returned", 1, 1, false),
        ("outer_returned_count", 1, 1, false),
        ("outer_returned_presence", 1, 1, false),
        ("by_left", 2, 0, false),
        ("pair", 2, 0, true),
        ("shared", 1, 0, true),
    ] {
        let start = format!("namespace n_::{graph}_hgl");
        let (_, body) = cpp
            .split_once(&start)
            .unwrap_or_else(|| panic!("missing {graph}"));
        let (body, _) = body.split_once("}  // namespace n_::").unwrap();
        assert_eq!(
            body.matches("::hglrt::map_split(").count(),
            splits,
            "{graph}"
        );
        assert_eq!(
            body.matches("::hglrt::map_split_references(").count(),
            references,
            "{graph}"
        );
        assert_eq!(
            body.matches("::hglrt::split_reference<").count(),
            references,
            "{graph}"
        );
        assert_eq!(
            body.contains("::hglrt::explicit_map_keys("),
            explicit,
            "{graph}"
        );
    }
}

/// FN-3, RUN-4, CRUN-6: a failure in the wiring of a branch or of a mapped
/// function ends the run before its first cycle, whether or not a child is made.
/// It keeps its code and raise site, is reported as `construction` at the run's
/// start, and leaves no output. One in a node's `when` still reports `evaluate`.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn child_wiring_failures_report_construction_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("child-wiring");

    // 1. Successful controls and raising tests matching #2046.
    let controls = write(
        &root,
        "audit.construction.hgl",
        concat!(
            "module audit.construction\n",
            "\n",
            "fn scale(n: i64, const k: i64) -> i64 { when { return n * k } }\n",
            "const fn factor(d: i64) -> i64 => 6 // d\n",
            "fn late(b: bool, n: i64, const d: i64) -> i64 {\n",
            "    if b { scale(n, factor(d)) } else { n }\n",
            "}\n",
            "test unselected { assert raises(\"numeric.division_by_zero\") { eval late(b: [false], n: [7], d: 0) } }\n",
            "test valid { assert eval late(b: [false, true], n: [7, 8], d: 3) == [7, 16] }\n",
            "test selected { assert raises(\"numeric.division_by_zero\") { eval late(b: [false, true], n: [7, 8], d: 0) } }\n",
        ),
    );
    let tested = hgl_in(&["test", &controls, "--target", "hgraph"], &[], &[]);
    let stdout = text(&tested.stdout);
    assert!(tested.status.success(), "{stdout}{}", text(&tested.stderr));
    assert!(
        stdout.ends_with("executable cases: 3 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );

    // 2. A branch, a map and the evaluate control as applications:
    // verify exit 1, empty stdout (no published output), phase, identity, time,
    // code, and HGL raise site.
    let run_case = |dir: &str, name: &str, body: &str, line: usize| -> String {
        let case_root = root.join(dir);
        let file = write(&case_root, name, body);
        let output = hgl_in(
            &["run", &super::argument(&case_root), "--target", "hgraph"],
            &[],
            &[],
        );
        assert_eq!(
            output.status.code(),
            Some(1),
            "{dir}: {}{}",
            text(&output.stdout),
            text(&output.stderr)
        );
        assert!(output.stdout.is_empty(), "{dir}: {}", text(&output.stdout));
        let stderr = text(&output.stderr);
        let last = stderr.lines().last().unwrap_or("").to_string();
        assert!(last.contains("numeric.division_by_zero"), "{dir}: {stderr}");
        // ERR-17.3: both phases report the operator in factor.
        assert!(
            last.ends_with(&format!(", raised at {file}:{line}")),
            "{dir}: {stderr}"
        );
        last
    };

    let unselected = run_case(
        "app_unselected",
        "audit.unselected.hgl",
        concat!(
            "application audit.unselected\n",
            "\n",
            "fn scale(n: i64, const k: i64) -> i64 { when { return n * k } }\n",
            "const fn factor(d: i64) -> i64 => 6 // d\n",
            "fn late(b: bool, n: i64, const d: i64) -> i64 {\n",
            "    if b { scale(n, factor(d)) } else { n }\n",
            "}\n",
            "fn flags() -> bool {\n",
            "    yield 1us: false\n",
            "}\n",
            "fn nums() -> i64 {\n",
            "    yield 1us: 7\n",
            "    yield 1us: 8\n",
            "}\n",
            "fn entry() -> i64 => late(flags(), nums(), 0)\n",
            "eval entry()\n",
        ),
        4,
    );
    let at_start = "(in graph, construction, at 1970-01-01T00:00:00.000001)";
    assert!(unselected.contains(at_start), "{unselected}");

    let mapped = run_case(
        "app_map",
        "audit.mapped.hgl",
        concat!(
            "application audit.mapped\n",
            "\n",
            "fn scale(n: i64, const k: i64) -> i64 { when { return n * k } }\n",
            "const fn factor(d: i64) -> i64 => 6 // d\n",
            "fn item(n: i64) -> i64 => scale(n, factor(0))\n",
            "fn items() -> list<i64> {\n",
            "    yield 1us: []\n",
            "}\n",
            "fn entry() -> list<i64> => map(item, items())\n",
            "eval entry()\n",
        ),
        4,
    );
    assert!(mapped.contains(at_start), "{mapped}");

    let evaluated = run_case(
        "app_eval_phase",
        "audit.eval_phase.hgl",
        concat!(
            "application audit.eval_phase\n",
            "\n",
            "fn scale(n: i64, const d: i64) -> i64 { when { return n * factor(d) } }\n",
            "const fn factor(d: i64) -> i64 => 6 // d\n",
            "fn late(b: bool, n: i64, const d: i64) -> i64 {\n",
            "    if b { scale(n, d) } else { n }\n",
            "}\n",
            "fn flags() -> bool {\n",
            "    yield 1us: false\n",
            "    yield 1us: true\n",
            "}\n",
            "fn nums() -> i64 {\n",
            "    yield 1us: 7\n",
            "    yield 1us: 8\n",
            "}\n",
            "fn entry() -> i64 => late(flags(), nums(), 0)\n",
            "eval entry()\n",
        ),
        4,
    );
    assert!(
        evaluated.contains(", evaluate, at 1970-01-01T00:00:00.000003)"),
        "{evaluated}"
    );
    assert!(!evaluated.contains(", construction, at "), "{evaluated}");
}
