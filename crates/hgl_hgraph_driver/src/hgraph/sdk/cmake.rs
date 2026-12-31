//! How CMake is run for a toolchain, confined to its two prefixes, and how
//! its description of a build is read ([`description_of`]).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

use super::compiler::Family;
use super::description::Description;
#[cfg(target_os = "macos")]
use crate::hgraph::build::write_if_changed;
use crate::hgraph::build::{Interrupt, native_command, quoted};

/// The flags that confine every CMake configure of a toolchain to the SDK
/// and the dependency prefix it names (`CMAKE_PREFIX_PATH`): no package is
/// looked for through `PATH`, the environment, the system's prefixes or a
/// package registry, and hgraph's package does not fetch one it misses.
/// One program can then never link fmt, spdlog or simdjson twice, the
/// prefix's and another's.
pub(super) const CONFINED: [&str; 7] = [
    "-DCMAKE_FIND_USE_PACKAGE_ROOT_PATH=OFF",
    "-DCMAKE_FIND_USE_CMAKE_ENVIRONMENT_PATH=OFF",
    "-DCMAKE_FIND_USE_SYSTEM_ENVIRONMENT_PATH=OFF",
    "-DCMAKE_FIND_USE_CMAKE_SYSTEM_PATH=OFF",
    "-DCMAKE_FIND_USE_PACKAGE_REGISTRY=OFF",
    "-DCMAKE_FIND_USE_SYSTEM_PACKAGE_REGISTRY=OFF",
    "-DHGRAPH_FETCH_MISSING_DEPENDENCIES=OFF",
];

/// The variables of the environment CMake reads for itself in finding
/// packages, choosing its generator, compilers and flags, and placing what
/// it installs, which are taken out of the environment of every CMake
/// `hgl` runs ([`cmake_command`]): what they would change is given on the command
/// line, or is not to change at all, and the toolchain's hash holds none
/// of them. `CMAKE_FIND_ROOT_PATH` and `CMAKE_MODULE_PATH` are no
/// variables of CMake's environment, and are taken out all the same. Kept:
/// `PATH`, which finds no package ([`CONFINED`]); `MACOSX_DEPLOYMENT_TARGET`
/// and `SDKROOT`, which the hash holds ([`Family::environment`]); and
/// `CMAKE_BUILD_PARALLEL_LEVEL`, how many jobs, which changes nothing made.
const CMAKE_READS: [&str; 33] = [
    "CMAKE_TOOLCHAIN_FILE",
    "CMAKE_PREFIX_PATH",
    "CMAKE_FRAMEWORK_PATH",
    "CMAKE_APPBUNDLE_PATH",
    "CMAKE_INCLUDE_PATH",
    "CMAKE_LIBRARY_PATH",
    "CMAKE_PROGRAM_PATH",
    "CMAKE_FIND_ROOT_PATH",
    "CMAKE_MODULE_PATH",
    "CMAKE_GENERATOR",
    "CMAKE_GENERATOR_INSTANCE",
    "CMAKE_GENERATOR_PLATFORM",
    "CMAKE_GENERATOR_TOOLSET",
    "CMAKE_BUILD_TYPE",
    "CMAKE_CONFIGURATION_TYPES",
    "CMAKE_CONFIG_TYPE",
    "CMAKE_CROSSCOMPILING_EMULATOR",
    "CMAKE_C_COMPILER_LAUNCHER",
    "CMAKE_CXX_COMPILER_LAUNCHER",
    "CMAKE_C_LINKER_LAUNCHER",
    "CMAKE_CXX_LINKER_LAUNCHER",
    "CMAKE_CXX_IMPLICIT_LINK_DIRECTORIES_EXCLUDE",
    "CMAKE_OSX_ARCHITECTURES",
    "CMAKE_APPLE_SILICON_PROCESSOR",
    "CMAKE_INSTALL_PREFIX",
    "CMAKE_INSTALL_MODE",
    "CMAKE_POLICY_VERSION_MINIMUM",
    "DESTDIR",
    "CC",
    "CXX",
    "CFLAGS",
    "CXXFLAGS",
    "LDFLAGS",
];

/// The packages a configure of a toolchain finds, whose `<Package>_DIR`,
/// `<Package>_ROOT` and `<PACKAGE>_ROOT` CMake reads from the environment
/// too, and which are taken out with [`CMAKE_READS`].
const FOUND_PACKAGES: [&str; 6] = ["hgraph", "fmt", "spdlog", "simdjson", "Threads", "doctest"];

/// `cmake`, to be run with none of what [`CMAKE_READS`] and
/// [`FOUND_PACKAGES`] name in its environment.
pub(super) fn cmake_command(program: &Path, held: &fs::File) -> Result<Command, String> {
    let mut command = native_command(program, held)?;
    for variable in CMAKE_READS {
        command.env_remove(variable);
    }
    for package in FOUND_PACKAGES {
        let upper = package.to_uppercase();
        for variable in [
            format!("{package}_DIR"),
            format!("{package}_ROOT"),
            format!("{upper}_DIR"),
            format!("{upper}_ROOT"),
        ] {
            command.env_remove(variable);
        }
    }
    Ok(command)
}

/// CMake on macOS passes stdin to Ninja but closes extra descriptors.
/// Duplicate the lock again before Ninja opens /dev/null over jobs' stdin.
#[cfg(target_os = "macos")]
pub(super) fn cmake_ninja(ninja: &Path, directory: &Path) -> Result<PathBuf, String> {
    use std::os::unix::fs::PermissionsExt as _;

    let launcher = directory.join("ninja-with-lock");
    let script = format!(
        "#!/bin/sh\nexec 3<&0\nexec {} \"$@\"\n",
        quoted(&ninja.display().to_string())
    );
    write_if_changed(&launcher, &script)?;
    fs::set_permissions(&launcher, fs::Permissions::from_mode(0o700)).map_err(|error| {
        format!(
            "{} could not be made executable: {error}",
            launcher.display()
        )
    })?;
    Ok(launcher)
}

/// Elsewhere Ninja needs no launcher: this gives the path of the selected
/// `ninja` as it is.
#[cfg(not(target_os = "macos"))]
pub(super) fn cmake_ninja(ninja: &Path, _: &Path) -> Result<PathBuf, String> {
    Ok(ninja.to_path_buf())
}

/// The project whose build CMake describes: a program that links the
/// runtime library, as an executable of generated tests does. The
/// library is an imported target over its installed files; it carries
/// hgraph's `runtime` and `wiring` libraries with their own
/// dependencies, and nothing of hgraph's standard library.
pub(super) const PROBE: &str = r#"# Written by hgl: a program linked as the hgraph target's are, which
# CMake's file API describes. It is configured and never built.
cmake_minimum_required(VERSION 3.28)
project(hgl_describe LANGUAGES CXX)
list(APPEND CMAKE_PREFIX_PATH "${HGL_HGRAPH_SDK}" "${HGL_HGRAPH_DEPS}")
find_package(hgraph CONFIG REQUIRED)
add_library(hglrt SHARED IMPORTED)
set_target_properties(hglrt PROPERTIES
  IMPORTED_LOCATION "${HGL_RUNTIME}/lib/${CMAKE_SHARED_LIBRARY_PREFIX}hglrt${CMAKE_SHARED_LIBRARY_SUFFIX}"
  INTERFACE_INCLUDE_DIRECTORIES "${HGL_RUNTIME}/include"
  INTERFACE_LINK_LIBRARIES "hgraph::runtime;hgraph::wiring")
add_executable(hgl_probe probe.cpp)
target_compile_features(hgl_probe PRIVATE cxx_std_23)
# Strict C++23, not GNU's dialect: generated code is written for any
# platform's compiler and headers.
set_target_properties(hgl_probe PROPERTIES CXX_EXTENSIONS OFF)
target_link_libraries(hgl_probe PRIVATE hglrt)
"#;

/// The dependency hgraph's CMake package found no package of, where a
/// configure's output says so: `Missing NAME; install its CMake package`.
pub(super) fn missing_package(printed: &str) -> Option<&str> {
    printed.lines().find_map(|line| {
        line.trim()
            .strip_prefix("Missing ")?
            .split_once("; install its CMake package")
            .map(|(name, _)| name)
    })
}

/// Runs `command` to its end; `what` names it in the reason it failed,
/// with the last lines it printed.
pub(super) fn run(what: &str, command: &mut Command, interrupt: &Interrupt) -> Result<(), String> {
    let output = interrupt.output(command);
    interrupt.check()?;
    let output = output.map_err(|error| format!("{what} could not be started: {error}"))?;
    if output.status.success() {
        return Ok(());
    }
    let mut printed = String::from_utf8_lossy(&output.stdout).into_owned();
    printed.push_str(&String::from_utf8_lossy(&output.stderr));
    Err(format!(
        "{what} failed ({}):\n{}",
        output.status,
        last_lines(&printed, 20)
    ))
}

/// The last `count` lines of `text` that are not empty.
pub(in crate::hgraph) fn last_lines(text: &str, count: usize) -> String {
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    lines[lines.len().saturating_sub(count)..].join("\n")
}

/// The file-API description of the probe's target, from the reply
/// directory `reply`: the newest index, its code model, and the target
/// `hgl_probe` in it.
pub(super) fn probe_target(reply: &Path) -> Result<Value, String> {
    let unreadable = |what: &str| format!("CMake's description of the build has no {what}");
    let read = |path: &Path| -> Result<Value, String> {
        let text = fs::read_to_string(path)
            .map_err(|error| format!("{} could not be read: {error}", path.display()))?;
        serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))
    };
    // Index files are named by when they were written: the last in
    // order is the newest.
    let mut indexes: Vec<PathBuf> = fs::read_dir(reply)
        .map_err(|_| unreadable("reply"))?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with("index-"))
        })
        .collect();
    indexes.sort();
    let index = read(indexes.last().ok_or_else(|| unreadable("index"))?)?;
    let model = index["reply"]["codemodel-v2"]["jsonFile"]
        .as_str()
        .ok_or_else(|| unreadable("code model"))?;
    let model = read(&reply.join(model))?;
    let targets = model["configurations"][0]["targets"]
        .as_array()
        .ok_or_else(|| unreadable("targets"))?;
    let file = targets
        .iter()
        .find(|target| target["name"] == "hgl_probe")
        .and_then(|target| target["jsonFile"].as_str())
        .ok_or_else(|| unreadable("program"))?;
    read(&reply.join(file))
}

/// The description a file-API target gives: its one group of compile
/// flags, defines and include directories, and its link's fragments.
pub(super) fn description_of(
    target: &Value,
    family: Family,
    compiler: &Path,
) -> Result<Description, String> {
    let missing = || "CMake's description of the build has no compile flags".to_string();
    let group = &target["compileGroups"][0];
    let mut compile: Vec<String> = Vec::new();
    for fragment in group["compileCommandFragments"]
        .as_array()
        .ok_or_else(missing)?
    {
        compile.extend(fragment["fragment"].as_str().map(str::to_string));
    }
    for define in group["defines"].as_array().into_iter().flatten() {
        if let Some(define) = define["define"].as_str() {
            compile.push(quoted(&format!("-D{define}")));
        }
    }
    for include in group["includes"].as_array().into_iter().flatten() {
        if let Some(path) = include["path"].as_str() {
            let flag = if include["isSystem"] == true {
                "-isystem"
            } else {
                "-I"
            };
            compile.push(format!("{flag} {}", quoted(path)));
        }
    }
    let link = target["link"]["commandFragments"]
        .as_array()
        .ok_or_else(|| "CMake's description of the build has no link".to_string())?
        .iter()
        .filter_map(|fragment| fragment["fragment"].as_str())
        .filter(|fragment| !fragment.is_empty())
        .map(str::to_string)
        .collect();
    Ok(Description {
        family,
        compiler: quoted(&compiler.display().to_string()),
        compile,
        link,
        header: None,
        libraries: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    #[cfg(target_os = "macos")]
    use std::fs;
    use std::path::Path;

    use super::cmake_command;

    #[cfg(target_os = "macos")]
    #[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
    #[test]
    fn cmake_ninja_launcher_passes_a_copy_of_stdin_to_jobs() {
        use std::os::unix::fs::PermissionsExt as _;
        use std::process::{Command, Stdio};

        let directory = tempfile::tempdir().unwrap();
        let ninja = directory.path().join("fake ninja");
        fs::write(
            &ninja,
            "#!/bin/sh\nexec </dev/null\nread -r line <&3\ntest \"$line\" = lock\n",
        )
        .unwrap();
        fs::set_permissions(&ninja, fs::Permissions::from_mode(0o700)).unwrap();
        let inherited = directory.path().join("lock");
        fs::write(&inherited, "lock\n").unwrap();
        let launcher = super::cmake_ninja(&ninja, directory.path()).unwrap();
        assert!(
            Command::new(launcher)
                .stdin(Stdio::from(fs::File::open(inherited).unwrap()))
                .status()
                .unwrap()
                .success()
        );
    }

    #[test]
    fn cmake_runs_with_none_of_its_own_variables_of_the_environment() {
        let held = tempfile::tempfile().unwrap();
        let command = cmake_command(Path::new("cmake"), &held).unwrap();
        let removed: Vec<String> = command
            .get_envs()
            .filter(|(_, value)| value.is_none())
            .map(|(name, _)| name.to_string_lossy().into_owned())
            .collect();
        // Windows knows a variable's name whatever its case, and keeps
        // one spelling of `spdlog_ROOT` and `SPDLOG_ROOT`.
        let same = |name: &str, variable: &str| {
            if cfg!(windows) {
                name.eq_ignore_ascii_case(variable)
            } else {
                name == variable
            }
        };
        for variable in [
            "CMAKE_TOOLCHAIN_FILE",
            "CMAKE_PREFIX_PATH",
            "CMAKE_GENERATOR",
            "CMAKE_BUILD_TYPE",
            "DESTDIR",
            "fmt_DIR",
            "spdlog_ROOT",
            "SPDLOG_ROOT",
            "hgraph_DIR",
        ] {
            assert!(
                removed.iter().any(|name| same(name, variable)),
                "{variable}: {removed:?}"
            );
        }
        assert!(
            !removed
                .iter()
                .any(|name| same(name, "PATH") || same(name, "SDKROOT"))
        );
    }
}
